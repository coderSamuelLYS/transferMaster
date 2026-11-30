use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket},
    sync::Arc,
    time::Duration,
};

use chrono::Utc;
use if_addrs::IfAddr;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};

use crate::{
    models::{AppRole, PeerInfo},
    state::AppState,
};

pub const DEFAULT_UDP_PORT: u16 = 48555;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscoveryBeacon {
    device_id: String,
    hostname: String,
    ip: String,
    control_port: u16,
    role: AppRole,
    version: String,
    os: String,
}

fn is_virtual_interface(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with("utun")
        || lower.starts_with("awdl")
        || lower.starts_with("llw")
        || lower.starts_with("docker")
        || lower.starts_with("veth")
        || lower.starts_with("br-")
        || lower.starts_with("vmnet")
        || lower.starts_with("vboxnet")
        || lower.contains("virtual")
        || lower.contains("tailscale")
}

fn ip_priority(ip: Ipv4Addr) -> u8 {
    let oct = ip.octets();
    if oct[0] == 192 && oct[1] == 168 {
        3
    } else if oct[0] == 10 {
        2
    } else if oct[0] == 172 && (16..=31).contains(&oct[1]) {
        1
    } else {
        0
    }
}

/// Detects the primary LAN IPv4 address and subnet broadcast addresses.
pub fn detect_lan_ipv4_and_broadcasts() -> (String, Vec<Ipv4Addr>) {
    let mut best_ip: Option<(u8, Ipv4Addr)> = None;
    let mut broadcasts = Vec::new();

    if let Ok(ifaces) = if_addrs::get_if_addrs() {
        for iface in ifaces {
            if iface.is_loopback() || is_virtual_interface(&iface.name) {
                continue;
            }
            if let IfAddr::V4(v4) = iface.addr {
                let ip = v4.ip;
                if ip.is_link_local() || ip.is_loopback() || ip.is_unspecified() {
                    continue;
                }
                let prio = ip_priority(ip);
                if best_ip.is_none_or(|(best_p, _)| prio > best_p) {
                    best_ip = Some((prio, ip));
                }
                if let Some(bcast) = v4.broadcast {
                    if !broadcasts.contains(&bcast) {
                        broadcasts.push(bcast);
                    }
                } else {
                    let ip_u32 = u32::from(ip);
                    let mask_u32 = u32::from(v4.netmask);
                    let bcast = Ipv4Addr::from(ip_u32 | !mask_u32);
                    if !broadcasts.contains(&bcast) {
                        broadcasts.push(bcast);
                    }
                }
            }
        }
    }

    let global_bcast = Ipv4Addr::new(255, 255, 255, 255);
    if !broadcasts.contains(&global_bcast) {
        broadcasts.push(global_bcast);
    }

    let chosen_ip = best_ip
        .map(|(_, ip)| ip.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());

    (chosen_ip, broadcasts)
}

fn create_reusable_udp_socket(port: u16) -> Result<tokio::net::UdpSocket, String> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| format!("创建 UDP Socket 失败: {e}"))?;
    socket
        .set_reuse_address(true)
        .map_err(|e| format!("设置 SO_REUSEADDR 失败: {e}"))?;

    #[cfg(unix)]
    {
        let _ = socket.set_reuse_port(true);
    }

    socket
        .set_broadcast(true)
        .map_err(|e| format!("设置 UDP 广播权限失败: {e}"))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("设置非阻塞失败: {e}"))?;

    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port));
    socket
        .bind(&addr.into())
        .map_err(|e| format!("绑定 UDP 端口 {port} 失败: {e}"))?;

    let std_sock: UdpSocket = socket.into();
    tokio::net::UdpSocket::from_std(std_sock).map_err(|e| format!("转换 Tokio UDP 失败: {e}"))
}

pub fn mock_peer_entry() -> PeerInfo {
    PeerInfo {
        device_id: "mock-win11-sender-01".to_string(),
        hostname: "WIN11-WORKSTATION-OLD".to_string(),
        ip: "192.168.1.108".to_string(),
        control_port: 48556,
        role: AppRole::Sender,
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: "windows".to_string(),
        is_mock: true,
        last_seen_ms: Utc::now().timestamp_millis(),
    }
}

pub fn start_discovery(state: Arc<AppState>) {
    let udp_port = std::env::var("TRANSFER_MASTER_UDP_PORT")
        .or_else(|_| std::env::var("LANSWIFT_UDP_PORT"))
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(DEFAULT_UDP_PORT);

    tokio::spawn(async move {
        let socket = match create_reusable_udp_socket(udp_port) {
            Ok(s) => Arc::new(s),
            Err(e) => {
                eprintln!("[transferMaster discovery] {e}");
                return;
            }
        };

        let recv_sock = socket.clone();
        let recv_state = state.clone();
        tokio::spawn(async move {
            let mut buf = vec![0u8; 4096];
            loop {
                match recv_sock.recv_from(&mut buf).await {
                    Ok((len, src_addr)) => {
                        if let Ok(beacon) = serde_json::from_slice::<DiscoveryBeacon>(&buf[..len]) {
                            if beacon.device_id == recv_state.device_id {
                                continue;
                            }
                            let resolved_ip = match src_addr.ip() {
                                IpAddr::V4(v4) if !v4.is_unspecified() && !v4.is_loopback() => {
                                    v4.to_string()
                                }
                                _ => beacon.ip.clone(),
                            };
                            let peer = PeerInfo {
                                device_id: beacon.device_id.clone(),
                                hostname: beacon.hostname,
                                ip: resolved_ip,
                                control_port: beacon.control_port,
                                role: beacon.role,
                                version: beacon.version,
                                os: beacon.os,
                                is_mock: false,
                                last_seen_ms: Utc::now().timestamp_millis(),
                            };
                            recv_state.peers.write().await.insert(beacon.device_id, peer);
                        }
                    }
                    Err(e) => {
                        eprintln!("[transferMaster discovery recv] {e}");
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                }
            }
        });

        let mut interval = tokio::time::interval(Duration::from_millis(1500));
        loop {
            interval.tick().await;
            let (ip, broadcasts) = detect_lan_ipv4_and_broadcasts();
            *state.local_ip.write().await = ip.clone();

            let role = *state.role.read().await;
            let control_port = *state.control_port.read().await;
            let beacon = DiscoveryBeacon {
                device_id: state.device_id.clone(),
                hostname: state.hostname.clone(),
                ip,
                control_port,
                role,
                version: env!("CARGO_PKG_VERSION").to_string(),
                os: std::env::consts::OS.to_string(),
            };

            if let Ok(payload) = serde_json::to_vec(&beacon) {
                for bcast in broadcasts {
                    let target = SocketAddr::V4(SocketAddrV4::new(bcast, udp_port));
                    let _ = socket.send_to(&payload, target).await;
                }
                // Also send to loopback so two local instances on the same machine discover each other immediately
                let local_target =
                    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, udp_port));
                let _ = socket.send_to(&payload, local_target).await;
            }

            // Prune peers unseen for > 7 seconds
            let now_ms = Utc::now().timestamp_millis();
            state
                .peers
                .write()
                .await
                .retain(|_, peer| now_ms - peer.last_seen_ms <= 7_000);
        }
    });
}
