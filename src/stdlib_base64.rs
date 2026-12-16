//! Native `base64` stdlib module.
//!
//! Import with:
//! ```vnt
//! import base64 from "base64"
//! print(base64.encode("hello"))
//! print(base64.decode("aGVsbG8="))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use std::collections::HashSet;

pub const BASE64_MODULE_KEY: &str = "vanta:stdlib:base64";

pub const BASE64_EXPORTS: &[&str] = &["encode", "decode", "url_encode", "url_decode"];

pub fn base64_export_set() -> HashSet<String> {
    BASE64_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_base64_function(name: &str) -> bool {
    BASE64_EXPORTS.contains(&name)
}

pub fn call_base64(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "encode" => base64_encode(values),
        "decode" => base64_decode(values),
        "url_encode" => base64_url_encode(values),
        "url_decode" => base64_url_decode(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `base64`"),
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

fn bytes_to_utf8(name: &str, bytes: Vec<u8>) -> Result<Value> {
    String::from_utf8(bytes)
        .map(Value::String)
        .map_err(|e| VantaError::new(format!("`{name}`: invalid UTF-8: {e}"), 1, 1))
}

fn base64_encode(values: &[Value]) -> Result<Value> {
    expect_arity("base64.encode", values, 1, 1)?;
    let text = as_string("base64.encode", &values[0])?;
    Ok(Value::String(STANDARD.encode(text.as_bytes())))
}

fn base64_decode(values: &[Value]) -> Result<Value> {
    expect_arity("base64.decode", values, 1, 1)?;
    let text = as_string("base64.decode", &values[0])?;
    let bytes = STANDARD.decode(text.as_bytes()).map_err(|e| {
        VantaError::new(format!("base64.decode: {e}"), 1, 1)
    })?;
    bytes_to_utf8("base64.decode", bytes)
}

fn base64_url_encode(values: &[Value]) -> Result<Value> {
    expect_arity("base64.url_encode", values, 1, 1)?;
    let text = as_string("base64.url_encode", &values[0])?;
    Ok(Value::String(URL_SAFE_NO_PAD.encode(text.as_bytes())))
}

fn base64_url_decode(values: &[Value]) -> Result<Value> {
    expect_arity("base64.url_decode", values, 1, 1)?;
    let text = as_string("base64.url_decode", &values[0])?;
    let bytes = URL_SAFE_NO_PAD.decode(text.as_bytes()).map_err(|e| {
        VantaError::new(format!("base64.url_decode: {e}"), 1, 1)
    })?;
    bytes_to_utf8("base64.url_decode", bytes)
}
