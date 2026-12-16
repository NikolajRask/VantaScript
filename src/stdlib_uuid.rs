//! Native `uuid` stdlib module.
//!
//! Import with:
//! ```vnt
//! import uuid from "uuid"
//! print(uuid.v4())
//! print(uuid.nil())
//! print(uuid.valid("00000000-0000-0000-0000-000000000000"))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use crate::stdlib_random::Rng;
use std::collections::HashSet;

pub const UUID_MODULE_KEY: &str = "vanta:stdlib:uuid";

pub const UUID_EXPORTS: &[&str] = &["v4", "nil", "valid"];

pub fn uuid_export_set() -> HashSet<String> {
    UUID_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_uuid_function(name: &str) -> bool {
    UUID_EXPORTS.contains(&name)
}

pub fn call_uuid(rng: &mut Rng, name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "v4" => uuid_v4(rng, values),
        "nil" => uuid_nil(values),
        "valid" => uuid_valid(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `uuid`"),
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

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn format_uuid(bytes: &[u8; 16]) -> String {
    let hex = to_hex(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn uuid_v4(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("uuid.v4", values, 0, 0)?;
    let mut bytes = [0u8; 16];
    for b in &mut bytes {
        *b = rng.next_bound(256) as u8;
    }
    // Version 4
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    // RFC 4122 variant (10xx)
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(Value::String(format_uuid(&bytes)))
}

fn uuid_nil(values: &[Value]) -> Result<Value> {
    expect_arity("uuid.nil", values, 0, 0)?;
    Ok(Value::String(
        "00000000-0000-0000-0000-000000000000".to_string(),
    ))
}

fn is_hex_digit(c: u8) -> bool {
    matches!(c, b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F')
}

fn uuid_valid(values: &[Value]) -> Result<Value> {
    expect_arity("uuid.valid", values, 1, 1)?;
    let text = as_string("uuid.valid", &values[0])?;
    let bytes = text.as_bytes();
    if bytes.len() != 36 {
        return Ok(Value::Bool(false));
    }
    for (i, &b) in bytes.iter().enumerate() {
        match i {
            8 | 13 | 18 | 23 => {
                if b != b'-' {
                    return Ok(Value::Bool(false));
                }
            }
            _ => {
                if !is_hex_digit(b) {
                    return Ok(Value::Bool(false));
                }
            }
        }
    }
    Ok(Value::Bool(true))
}
