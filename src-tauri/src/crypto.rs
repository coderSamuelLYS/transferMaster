use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use hmac::{Hmac, Mac};
use rand::{seq::SliceRandom, Rng};
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};

use crate::models::EncryptedBlob;

type HmacSha256 = Hmac<Sha256>;

const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const LOWER: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
const DIGITS: &[u8] = b"23456789";
// Strictly shell-safe symbols (excludes $, ", ', `, &, |, ;, %, <, >, \)
const SYMBOLS: &[u8] = b"!@#^*_-+=?";

pub fn generate_pin() -> String {
    let mut rng = rand::thread_rng();
    let num: u32 = rng.gen_range(0..1_000_000);
    format!("{:06}", num)
}

pub fn generate_salt_hex() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill(&mut bytes);
    hex::encode(bytes)
}

pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill(&mut bytes);
    hex::encode(bytes)
}

pub fn generate_temp_username() -> String {
    let mut bytes = [0u8; 2];
    rand::thread_rng().fill(&mut bytes);
    format!("TM_Tmp_{}", hex::encode_upper(bytes))
}

pub fn generate_smb_password() -> String {
    let mut rng = rand::thread_rng();
    let mut chars: Vec<u8> = Vec::with_capacity(16);

    // Guarantee at least one from each character class for Windows password complexity
    chars.push(*UPPER.choose(&mut rng).unwrap());
    chars.push(*LOWER.choose(&mut rng).unwrap());
    chars.push(*DIGITS.choose(&mut rng).unwrap());
    chars.push(*SYMBOLS.choose(&mut rng).unwrap());

    let mut all: Vec<u8> = Vec::new();
    all.extend_from_slice(UPPER);
    all.extend_from_slice(LOWER);
    all.extend_from_slice(DIGITS);
    all.extend_from_slice(SYMBOLS);

    for _ in 4..16 {
        chars.push(*all.choose(&mut rng).unwrap());
    }
    chars.shuffle(&mut rng);
    String::from_utf8(chars).expect("ASCII password bytes")
}

fn derive_pin_mac_key(pin: &str, salt_hex: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(pin.as_bytes());
    hasher.update(b":");
    hasher.update(salt_hex.as_bytes());
    hasher.finalize().into()
}

pub fn compute_pin_proof(
    pin: &str,
    salt_hex: &str,
    pair_id: &str,
    receiver_device_id: &str,
) -> String {
    let key = derive_pin_mac_key(pin, salt_hex);
    let mut mac = <HmacSha256 as Mac>::new_from_slice(&key).expect("HMAC key length valid");
    mac.update(pair_id.as_bytes());
    mac.update(b":");
    mac.update(receiver_device_id.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn verify_pin_proof(
    pin: &str,
    salt_hex: &str,
    pair_id: &str,
    receiver_device_id: &str,
    proof_hex: &str,
) -> bool {
    let Ok(provided) = hex::decode(proof_hex.trim()) else {
        return false;
    };
    let key = derive_pin_mac_key(pin, salt_hex);
    let mut mac = <HmacSha256 as Mac>::new_from_slice(&key).expect("HMAC key length valid");
    mac.update(pair_id.as_bytes());
    mac.update(b":");
    mac.update(receiver_device_id.as_bytes());
    mac.verify_slice(&provided).is_ok()
}

pub fn derive_session_aes_key(pin: &str, salt_hex: &str, session_token: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"lanswift-aes256gcm-v1|");
    hasher.update(pin.as_bytes());
    hasher.update(b"|");
    hasher.update(salt_hex.as_bytes());
    hasher.update(b"|");
    hasher.update(session_token.as_bytes());
    hasher.finalize().into()
}

pub fn encrypt_json<T: Serialize>(key: &[u8; 32], value: &T) -> Result<EncryptedBlob, String> {
    let plaintext = serde_json::to_vec(value).map_err(|e| format!("序列化失败: {e}"))?;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("密钥初始化失败: {e}"))?;

    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_ref())
        .map_err(|e| format!("加密失败: {e}"))?;

    Ok(EncryptedBlob {
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: B64.encode(ciphertext),
    })
}

pub fn decrypt_json<T: DeserializeOwned>(
    key: &[u8; 32],
    blob: &EncryptedBlob,
) -> Result<T, String> {
    let nonce_bytes = B64
        .decode(&blob.nonce_b64)
        .map_err(|e| format!("Nonce 解码失败: {e}"))?;
    if nonce_bytes.len() != 12 {
        return Err("无效的加密 Nonce 长度".to_string());
    }
    let ciphertext = B64
        .decode(&blob.ciphertext_b64)
        .map_err(|e| format!("密文解码失败: {e}"))?;

    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| format!("密钥初始化失败: {e}"))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let plaintext = cipher
        .decrypt(nonce, ciphertext.as_ref())
        .map_err(|_| "解密凭据失败：会话密钥不匹配或数据被篡改".to_string())?;

    serde_json::from_slice(&plaintext).map_err(|e| format!("解析解密数据失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{SmbCredentials, SmbShareSpec};

    #[test]
    fn pin_proof_valid_and_rejects_tampering() {
        let pin = "482910";
        let salt = generate_salt_hex();
        let pair_id = "pair-001";
        let dev_id = "recv-xyz";

        let proof = compute_pin_proof(pin, &salt, pair_id, dev_id);
        assert!(verify_pin_proof(pin, &salt, pair_id, dev_id, &proof));
        assert!(!verify_pin_proof("482911", &salt, pair_id, dev_id, &proof));
        assert!(!verify_pin_proof(pin, &salt, "pair-002", dev_id, &proof));
        assert!(!verify_pin_proof(pin, &salt, pair_id, "other-dev", &proof));
        assert!(!verify_pin_proof(pin, &salt, pair_id, dev_id, "not-hex"));
    }

    #[test]
    fn aes_gcm_roundtrip_credentials() {
        let pin = "123456";
        let salt = generate_salt_hex();
        let token = generate_session_token();
        let key = derive_session_aes_key(pin, &salt, &token);

        let creds = SmbCredentials {
            username: generate_temp_username(),
            password: generate_smb_password(),
            host_ip: "192.168.1.25".to_string(),
            shares: vec![SmbShareSpec {
                share_name: "LANSwift_1".to_string(),
                folder_name: "Desktop".to_string(),
                source_path: r"C:\Users\Alice\Desktop".to_string(),
                file_count: 100,
                total_bytes: 2048,
            }],
            exclude_dirs: vec!["node_modules".to_string()],
        };

        let blob = encrypt_json(&key, &creds).expect("encrypt");
        let decrypted: SmbCredentials = decrypt_json(&key, &blob).expect("decrypt");
        assert_eq!(decrypted.username, creds.username);
        assert_eq!(decrypted.password, creds.password);
        assert_eq!(decrypted.shares.len(), 1);

        let wrong_key = derive_session_aes_key("654321", &salt, &token);
        assert!(decrypt_json::<SmbCredentials>(&wrong_key, &blob).is_err());
    }

    #[test]
    fn smb_password_and_username_constraints() {
        for _ in 0..20 {
            let user = generate_temp_username();
            assert!(user.starts_with("TM_Tmp_"));
            assert!(user.len() <= 20);

            let pwd = generate_smb_password();
            assert_eq!(pwd.len(), 16);
            assert!(pwd.bytes().any(|b| UPPER.contains(&b)));
            assert!(pwd.bytes().any(|b| LOWER.contains(&b)));
            assert!(pwd.bytes().any(|b| DIGITS.contains(&b)));
            assert!(pwd.bytes().any(|b| SYMBOLS.contains(&b)));
            for forbidden in ['$', '"', '\'', '`', '&', '|', ';', '%', '\\'] {
                assert!(!pwd.contains(forbidden), "forbidden char {forbidden} in {pwd}");
            }
        }
    }
}
