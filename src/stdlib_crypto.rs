//! Native `crypto` stdlib module.
//!
//! Import with:
//! ```vnt
//! import crypto from "crypto"
//! var key = crypto.key()
//! var sealed = crypto.encrypt(key, "hello")
//! print(crypto.decrypt(key, sealed))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::collections::HashSet;

type HmacSha256 = Hmac<Sha256>;

pub const CRYPTO_MODULE_KEY: &str = "vanta:stdlib:crypto";

pub const CRYPTO_EXPORTS: &[&str] = &["random", "key", "hmac_sha256", "encrypt", "decrypt"];

const AES_KEY_BYTES: usize = 32;
const AES_NONCE_BYTES: usize = 12;
const MAX_RANDOM_BYTES: i64 = 1_048_576;

pub fn crypto_export_set() -> HashSet<String> {
    CRYPTO_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_crypto_function(name: &str) -> bool {
    CRYPTO_EXPORTS.contains(&name)
}

pub fn call_crypto(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "random" => crypto_random(values),
        "key" => crypto_key(values),
        "hmac_sha256" => crypto_hmac_sha256(values),
        "encrypt" => crypto_encrypt(values),
        "decrypt" => crypto_decrypt(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `crypto`"),
            1,
            1,
        )),
    }
}

fn expect_arity(name: &str, values: &[Value], min: usize, max: usize) -> Result<()> {
    if values.len() < min || values.len() > max {
        if min == max {
            return Err(VantaError::new(
                format!("`{name}` expected {min} argument(s), got {}", values.len()),
                1,
                1,
            ));
        }
        return Err(VantaError::new(
            format!(
                "`{name}` expected {min} to {max} argument(s), got {}",
                values.len()
            ),
            1,
            1,
        ));
    }
    Ok(())
}

fn as_string(name: &str, value: &Value) -> Result<String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        other => Err(VantaError::new(
            format!("`{name}` expected `string`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn as_int(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!("`{name}` expected `int`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn from_hex(name: &str, hex: &str) -> Result<Vec<u8>> {
    let hex = hex.trim();
    if hex.len() % 2 != 0 {
        return Err(VantaError::new(
            format!("`{name}` expected even-length hex string"),
            1,
            1,
        ));
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_nibble(name, bytes[i])?;
        let lo = hex_nibble(name, bytes[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

fn hex_nibble(name: &str, b: u8) -> Result<u8> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(VantaError::new(
            format!("`{name}` invalid hex character"),
            1,
            1,
        )),
    }
}

fn fill_random(name: &str, buf: &mut [u8]) -> Result<()> {
    getrandom::getrandom(buf).map_err(|e| {
        VantaError::new(format!("`{name}` failed to get random bytes: {e}"), 1, 1)
    })
}

fn parse_aes_key(name: &str, key_hex: &str) -> Result<[u8; AES_KEY_BYTES]> {
    let bytes = from_hex(name, key_hex)?;
    if bytes.len() != AES_KEY_BYTES {
        return Err(VantaError::new(
            format!(
                "`{name}` expected AES-256 key as 64 hex characters ({AES_KEY_BYTES} bytes), got {} bytes",
                bytes.len()
            ),
            1,
            1,
        ));
    }
    let mut key = [0u8; AES_KEY_BYTES];
    key.copy_from_slice(&bytes);
    Ok(key)
}

fn crypto_random(values: &[Value]) -> Result<Value> {
    expect_arity("crypto.random", values, 1, 1)?;
    let n = as_int("crypto.random", &values[0])?;
    if n < 0 {
        return Err(VantaError::new(
            "`crypto.random` expected n >= 0",
            1,
            1,
        ));
    }
    if n > MAX_RANDOM_BYTES {
        return Err(VantaError::new(
            format!("`crypto.random` expected n <= {MAX_RANDOM_BYTES}"),
            1,
            1,
        ));
    }
    let mut buf = vec![0u8; n as usize];
    fill_random("crypto.random", &mut buf)?;
    Ok(Value::String(to_hex(&buf)))
}

fn crypto_key(values: &[Value]) -> Result<Value> {
    expect_arity("crypto.key", values, 0, 0)?;
    let mut buf = [0u8; AES_KEY_BYTES];
    fill_random("crypto.key", &mut buf)?;
    Ok(Value::String(to_hex(&buf)))
}

fn crypto_hmac_sha256(values: &[Value]) -> Result<Value> {
    expect_arity("crypto.hmac_sha256", values, 2, 2)?;
    let key = as_string("crypto.hmac_sha256", &values[0])?;
    let message = as_string("crypto.hmac_sha256", &values[1])?;
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key.as_bytes()).map_err(|e| {
        VantaError::new(
            format!("`crypto.hmac_sha256` invalid key: {e}"),
            1,
            1,
        )
    })?;
    mac.update(message.as_bytes());
    let digest = mac.finalize().into_bytes();
    Ok(Value::String(to_hex(&digest)))
}

fn crypto_encrypt(values: &[Value]) -> Result<Value> {
    expect_arity("crypto.encrypt", values, 2, 2)?;
    let key_hex = as_string("crypto.encrypt", &values[0])?;
    let plaintext = as_string("crypto.encrypt", &values[1])?;
    let key = parse_aes_key("crypto.encrypt", &key_hex)?;

    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| {
        VantaError::new(format!("`crypto.encrypt` invalid key: {e}"), 1, 1)
    })?;

    let mut nonce_bytes = [0u8; AES_NONCE_BYTES];
    fill_random("crypto.encrypt", &mut nonce_bytes)?;
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| VantaError::new(format!("`crypto.encrypt` failed: {e}"), 1, 1))?;

    let mut blob = Vec::with_capacity(AES_NONCE_BYTES + ciphertext.len());
    blob.extend_from_slice(&nonce_bytes);
    blob.extend_from_slice(&ciphertext);
    Ok(Value::String(STANDARD.encode(blob)))
}

fn crypto_decrypt(values: &[Value]) -> Result<Value> {
    expect_arity("crypto.decrypt", values, 2, 2)?;
    let key_hex = as_string("crypto.decrypt", &values[0])?;
    let blob_b64 = as_string("crypto.decrypt", &values[1])?;
    let key = parse_aes_key("crypto.decrypt", &key_hex)?;

    let blob = STANDARD.decode(blob_b64.as_bytes()).map_err(|e| {
        VantaError::new(
            format!("`crypto.decrypt` invalid Base64: {e}"),
            1,
            1,
        )
    })?;
    if blob.len() < AES_NONCE_BYTES + 16 {
        return Err(VantaError::new(
            "`crypto.decrypt` ciphertext too short",
            1,
            1,
        ));
    }

    let (nonce_bytes, ciphertext) = blob.split_at(AES_NONCE_BYTES);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|e| {
        VantaError::new(format!("`crypto.decrypt` invalid key: {e}"), 1, 1)
    })?;
    let nonce = Nonce::from_slice(nonce_bytes);

    let plaintext = cipher.decrypt(nonce, ciphertext).map_err(|_| {
        VantaError::new(
            "`crypto.decrypt` authentication failed (wrong key or tampered data)",
            1,
            1,
        )
    })?;

    String::from_utf8(plaintext)
        .map(Value::String)
        .map_err(|e| {
            VantaError::new(
                format!("`crypto.decrypt`: invalid UTF-8: {e}"),
                1,
                1,
            )
        })
}
