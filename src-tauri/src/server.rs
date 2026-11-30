use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Instant,
};

use axum::{
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::Emitter;
use uuid::Uuid;

use crate::{
    crypto::{
        derive_session_aes_key, encrypt_json, generate_pin, generate_salt_hex,
        generate_session_token, verify_pin_proof,
    },
    models::{
        AppRole, FinishPayload, FinishResponse, PairRequestPayload, PairRequestResponse,
        PairRequestedEvent, PairVerifyPayload, PairVerifyResponse, PairedEvent,
        TransferManifestResponse, TransferProgressEvent,
    },
    state::{ActivePairChallenge, ActiveSession, AppState},
};

pub const DEFAULT_CONTROL_PORT: u16 = 48556;
const MAX_PAIR_ATTEMPTS: u8 = 5;
const PAIR_TTL_SECS: u64 = 300;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub ok: bool,
    pub device_id: String,
    pub hostname: String,
    pub role: AppRole,
    pub version: String,
    pub os: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub error: String,
}

fn err_resp(status: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<ApiError>) {
    (status, Json(ApiError { error: msg.into() }))
}

fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::trim)
}

async fn health_handler(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    let role = *state.role.read().await;
    Json(HealthResponse {
        ok: true,
        device_id: state.device_id.clone(),
        hostname: state.hostname.clone(),
        role,
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
    })
}

async fn pair_request_handler(
    State(state): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(payload): Json<PairRequestPayload>,
) -> Result<Json<PairRequestResponse>, (StatusCode, Json<ApiError>)> {
    let role = *state.role.read().await;
    if role != AppRole::Sender {
        return Err(err_resp(
            StatusCode::CONFLICT,
            "对方当前未处于“发送端”模式",
        ));
    }

    let pair_id = Uuid::new_v4().to_string();
    let salt_hex = generate_salt_hex();
    let peer_ip = normalize_ip(addr.ip());

    let pin = {
        let mut sender = state.sender.write().await;
        let pin = sender.standby_pin.clone().unwrap_or_else(generate_pin);
        sender.standby_pin = Some(pin.clone());
        sender.phase = "pairing".to_string();
        sender.challenge = Some(ActivePairChallenge {
            pair_id: pair_id.clone(),
            pin: pin.clone(),
            salt_hex: salt_hex.clone(),
            receiver_device_id: payload.receiver_device_id,
            receiver_hostname: payload.receiver_hostname.clone(),
            receiver_ip: peer_ip.clone(),
            attempts: 0,
            created_at: Instant::now(),
        });
        pin
    };

    if let Some(app) = state.app_handle.read().await.as_ref() {
        let _ = app.emit(
            "sender:pair_requested",
            PairRequestedEvent {
                pair_id: pair_id.clone(),
                pin,
                peer_hostname: payload.receiver_hostname,
                peer_ip,
            },
        );
    }

    Ok(Json(PairRequestResponse {
        pair_id,
        salt_hex,
        sender_hostname: state.hostname.clone(),
        expires_in_secs: PAIR_TTL_SECS,
    }))
}

async fn pair_verify_handler(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<PairVerifyPayload>,
) -> Result<Json<PairVerifyResponse>, (StatusCode, Json<ApiError>)> {
    let mut sender = state.sender.write().await;
    let Some(challenge) = sender.challenge.as_mut() else {
        return Err(err_resp(StatusCode::NOT_FOUND, "无有效配对会话，请重新发起连接"));
    };

    if challenge.pair_id != payload.pair_id {
        return Err(err_resp(StatusCode::BAD_REQUEST, "配对 ID 不匹配"));
    }

    if challenge.created_at.elapsed().as_secs() > PAIR_TTL_SECS {
        sender.challenge = None;
        return Err(err_resp(StatusCode::GONE, "配对码已过期，请重新发起配对"));
    }

    if challenge.receiver_device_id != payload.receiver_device_id {
        return Err(err_resp(StatusCode::FORBIDDEN, "设备标识不匹配"));
    }

    let valid = verify_pin_proof(
        &challenge.pin,
        &challenge.salt_hex,
        &challenge.pair_id,
        &challenge.receiver_device_id,
        &payload.proof_hex,
    );

    if !valid {
        challenge.attempts = challenge.attempts.saturating_add(1);
        let remaining = MAX_PAIR_ATTEMPTS.saturating_sub(challenge.attempts);
        if challenge.attempts >= MAX_PAIR_ATTEMPTS {
            let rotated_pin = generate_pin();
            sender.challenge = None;
            sender.standby_pin = Some(rotated_pin.clone());
            sender.phase = "sharing".to_string();
            drop(sender);
            if let Some(app) = state.app_handle.read().await.as_ref() {
                let _ = app.emit("sender:pin_updated", rotated_pin);
            }
            return Err(err_resp(
                StatusCode::TOO_MANY_REQUESTS,
                "错误次数过多，当前配对码已作废，请重新发起连接",
            ));
        }
        return Err(err_resp(
            StatusCode::UNAUTHORIZED,
            format!("配对码错误，还可尝试 {remaining} 次"),
        ));
    }

    let pin = challenge.pin.clone();
    let salt_hex = challenge.salt_hex.clone();
    let peer_hostname = challenge.receiver_hostname.clone();
    let peer_ip = challenge.receiver_ip.clone();
    let session_token = generate_session_token();
    let aes_key = derive_session_aes_key(&pin, &salt_hex, &session_token);
    let expires_at_ms = Utc::now().timestamp_millis() + 3_600_000;

    sender.challenge = None;
    sender.standby_pin = None;
    sender.phase = "paired".to_string();
    sender.session = Some(ActiveSession {
        session_token: session_token.clone(),
        aes_key,
        peer_hostname: peer_hostname.clone(),
        peer_ip: peer_ip.clone(),
        expires_at_ms,
    });
    drop(sender);

    if let Some(app) = state.app_handle.read().await.as_ref() {
        let _ = app.emit(
            "sender:paired",
            PairedEvent {
                peer_hostname,
                peer_ip,
            },
        );
    }

    Ok(Json(PairVerifyResponse {
        session_token,
        sender_hostname: state.hostname.clone(),
        expires_at_ms,
    }))
}

async fn authorize_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<[u8; 32], (StatusCode, Json<ApiError>)> {
    let Some(token) = extract_bearer(headers) else {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "缺少 Bearer 会话令牌"));
    };
    let sender = state.sender.read().await;
    let Some(session) = sender.session.as_ref() else {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "会话未建立或已销毁"));
    };
    if session.session_token != token || Utc::now().timestamp_millis() > session.expires_at_ms {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "会话令牌无效或已过期"));
    }
    Ok(session.aes_key)
}

async fn manifest_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<TransferManifestResponse>, (StatusCode, Json<ApiError>)> {
    let aes_key = authorize_session(&state, &headers).await?;
    let sender = state.sender.read().await;

    let (folders, encrypted_credentials) = if let Some(creds) = sender.smb_creds.as_ref() {
        let blob = encrypt_json(&aes_key, creds)
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
        (creds.shares.clone(), Some(blob))
    } else {
        (Vec::new(), None)
    };

    Ok(Json(TransferManifestResponse {
        ready: sender.active && encrypted_credentials.is_some(),
        sender_hostname: state.hostname.clone(),
        folders,
        total_files: sender.total_files,
        total_bytes: sender.total_bytes,
        exclude_dirs: sender.exclude_dirs.clone(),
        encrypted_credentials,
    }))
}

async fn progress_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(progress): Json<TransferProgressEvent>,
) -> Result<StatusCode, (StatusCode, Json<ApiError>)> {
    let _ = authorize_session(&state, &headers).await?;
    {
        let mut sender = state.sender.write().await;
        sender.phase = "transferring".to_string();
        sender.receiver_progress = Some(progress.clone());
    }
    if let Some(app) = state.app_handle.read().await.as_ref() {
        let _ = app.emit("sender:receiver_progress", &progress);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn finish_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<FinishPayload>,
) -> Result<Json<FinishResponse>, (StatusCode, Json<ApiError>)> {
    let _ = authorize_session(&state, &headers).await?;

    let steps = state
        .smb_manager
        .cleanup()
        .await
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    {
        let mut sender = state.sender.write().await;
        sender.active = false;
        sender.phase = if payload.cancelled {
            "cancelled_cleaned".to_string()
        } else {
            "completed_cleaned".to_string()
        };
        sender.smb_creds = None;
        sender.session = None;
        sender.challenge = None;
        sender.cleanup_steps = steps.clone();
    }

    if let Some(app) = state.app_handle.read().await.as_ref() {
        let _ = app.emit("sender:finished", &steps);
    }

    Ok(Json(FinishResponse {
        cleaned: true,
        steps,
    }))
}

fn normalize_ip(ip: IpAddr) -> String {
    match ip {
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(|v4| v4.to_string())
            .unwrap_or_else(|| v6.to_string()),
        IpAddr::V4(v4) => v4.to_string(),
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/pair/request", post(pair_request_handler))
        .route("/api/pair/verify", post(pair_verify_handler))
        .route("/api/transfer/manifest", get(manifest_handler))
        .route("/api/transfer/progress", post(progress_handler))
        .route("/api/transfer/finish", post(finish_handler))
        .with_state(state)
}

pub async fn start_server(state: Arc<AppState>) -> Result<u16, String> {
    let preferred_port = std::env::var("TRANSFER_MASTER_PORT")
        .or_else(|_| std::env::var("LANSWIFT_PORT"))
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(DEFAULT_CONTROL_PORT);

    let listener = match tokio::net::TcpListener::bind(("0.0.0.0", preferred_port)).await {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(("0.0.0.0", 0))
            .await
            .map_err(|e| format!("绑定控制面端口失败: {e}"))?,
    };

    let port = listener
        .local_addr()
        .map_err(|e| format!("获取绑定端口失败: {e}"))?
        .port();
    *state.control_port.write().await = port;

    let app = build_router(state);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        {
            eprintln!("[transferMaster server] {e}");
        }
    });

    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        crypto::{compute_pin_proof, decrypt_json},
        models::{SmbCredentials, SmbShareSpec},
        platform::{create_smb_manager, create_transfer_engine},
    };
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    async fn call_json<B: Serialize>(
        app: &Router,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<&B>,
    ) -> (StatusCode, serde_json::Value) {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            builder = builder.header("Authorization", format!("Bearer {t}"));
        }
        let req = if let Some(b) = body {
            builder
                .header("Content-Type", "application/json")
                .body(Body::from(serde_json::to_vec(b).unwrap()))
                .unwrap()
        } else {
            builder.body(Body::empty()).unwrap()
        };

        let mut req = req;
        req.extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([192, 168, 1, 50], 50000))));

        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let val = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, val)
    }

    #[tokio::test]
    async fn full_pairing_lockout_and_encrypted_manifest_flow() {
        let state = Arc::new(AppState::new(
            "sender-1".into(),
            "OLD-PC".into(),
            "192.168.1.10".into(),
            48556,
            create_smb_manager(),
            create_transfer_engine(),
        ));
        *state.role.write().await = AppRole::Sender;
        {
            let mut s = state.sender.write().await;
            s.active = true;
            s.standby_pin = Some("739204".to_string());
            s.total_files = 42;
            s.total_bytes = 1_048_576;
            s.smb_creds = Some(SmbCredentials {
                username: "LANSwift_TEST".into(),
                password: "Strong!Password2".into(),
                host_ip: "192.168.1.10".into(),
                shares: vec![SmbShareSpec {
                    share_name: "LANSwift_0".into(),
                    folder_name: "Desktop".into(),
                    source_path: r"C:\Users\Alice\Desktop".into(),
                    file_count: 42,
                    total_bytes: 1_048_576,
                }],
                exclude_dirs: vec!["node_modules".into()],
            });
        }

        let app = build_router(state.clone());

        // 1. Health check
        let (st, health) = call_json::<()>(&app, "GET", "/api/health", None, None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(health["hostname"], "OLD-PC");

        // 2. Pair request + 5 failed attempts lockout
        let req_payload = PairRequestPayload {
            receiver_device_id: "recv-1".into(),
            receiver_hostname: "NEW-PC".into(),
        };
        let (st, pr) = call_json(&app, "POST", "/api/pair/request", None, Some(&req_payload)).await;
        assert_eq!(st, StatusCode::OK);
        let pair_id = pr["pairId"].as_str().unwrap().to_string();
        let salt_hex = pr["saltHex"].as_str().unwrap().to_string();

        for attempt in 1..=5 {
            let bad_proof = compute_pin_proof("000000", &salt_hex, &pair_id, "recv-1");
            let verify_payload = PairVerifyPayload {
                pair_id: pair_id.clone(),
                receiver_device_id: "recv-1".into(),
                proof_hex: bad_proof,
            };
            let (st, _) =
                call_json(&app, "POST", "/api/pair/verify", None, Some(&verify_payload)).await;
            if attempt < 5 {
                assert_eq!(st, StatusCode::UNAUTHORIZED);
            } else {
                assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
            }
        }

        // 3. Verify standby PIN was rotated after lockout, then do fresh pair request + valid PIN
        let rotated_pin = state.sender.read().await.standby_pin.clone().unwrap();
        assert_ne!(rotated_pin, "739204");

        let (st, pr2) = call_json(&app, "POST", "/api/pair/request", None, Some(&req_payload)).await;
        assert_eq!(st, StatusCode::OK);
        let pair_id2 = pr2["pairId"].as_str().unwrap().to_string();
        let salt2 = pr2["saltHex"].as_str().unwrap().to_string();
        let real_pin = state.sender.read().await.challenge.as_ref().unwrap().pin.clone();
        assert_eq!(real_pin, rotated_pin);

        let good_proof = compute_pin_proof(&real_pin, &salt2, &pair_id2, "recv-1");
        let (st, vr) = call_json(
            &app,
            "POST",
            "/api/pair/verify",
            None,
            Some(&PairVerifyPayload {
                pair_id: pair_id2,
                receiver_device_id: "recv-1".into(),
                proof_hex: good_proof,
            }),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let token = vr["sessionToken"].as_str().unwrap().to_string();

        // 4. Fetch encrypted manifest and decrypt SMB credentials
        let (st, mf_val) =
            call_json::<()>(&app, "GET", "/api/transfer/manifest", Some(&token), None).await;
        assert_eq!(st, StatusCode::OK);
        let mf: TransferManifestResponse = serde_json::from_value(mf_val).unwrap();
        assert!(mf.ready);
        let aes_key = derive_session_aes_key(&real_pin, &salt2, &token);
        let creds: SmbCredentials =
            decrypt_json(&aes_key, mf.encrypted_credentials.as_ref().unwrap()).unwrap();
        assert_eq!(creds.username, "LANSwift_TEST");
        assert_eq!(creds.password, "Strong!Password2");

        // 5. Progress heartbeat + finish cleanup
        let (st, _) = call_json(
            &app,
            "POST",
            "/api/transfer/progress",
            Some(&token),
            Some(&TransferProgressEvent::default()),
        )
        .await;
        assert_eq!(st, StatusCode::NO_CONTENT);

        let (st, fin) = call_json(
            &app,
            "POST",
            "/api/transfer/finish",
            Some(&token),
            Some(&FinishPayload { cancelled: false }),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(fin["cleaned"], true);
        assert!(!state.sender.read().await.active);
    }
}
