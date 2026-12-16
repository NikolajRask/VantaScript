//! Native `compress` stdlib module.
//!
//! Import with:
//! ```vnt
//! import compress from "compress"
//! var blob = compress.gzip("hello hello hello")
//! print(compress.gunzip(blob))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::Compression;
use std::collections::HashSet;
use std::io::{Read, Write};

pub const COMPRESS_MODULE_KEY: &str = "vanta:stdlib:compress";

pub const COMPRESS_EXPORTS: &[&str] = &["gzip", "gunzip", "zlib", "unzlib", "ratio"];

pub fn compress_export_set() -> HashSet<String> {
    COMPRESS_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_compress_function(name: &str) -> bool {
    COMPRESS_EXPORTS.contains(&name)
}

pub fn call_compress(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "gzip" => compress_gzip(values),
        "gunzip" => compress_gunzip(values),
        "zlib" => compress_zlib(values),
        "unzlib" => compress_unzlib(values),
        "ratio" => compress_ratio(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `compress`"),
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

fn encode_b64(bytes: &[u8]) -> Value {
    Value::String(STANDARD.encode(bytes))
}

fn decode_b64(name: &str, blob: &str) -> Result<Vec<u8>> {
    STANDARD.decode(blob.as_bytes()).map_err(|e| {
        VantaError::new(format!("`{name}` invalid Base64: {e}"), 1, 1)
    })
}

fn bytes_to_utf8(name: &str, bytes: Vec<u8>) -> Result<Value> {
    String::from_utf8(bytes)
        .map(Value::String)
        .map_err(|e| VantaError::new(format!("`{name}`: invalid UTF-8: {e}"), 1, 1))
}

fn gzip_bytes(name: &str, input: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(input)
        .map_err(|e| VantaError::new(format!("`{name}` failed: {e}"), 1, 1))?;
    encoder
        .finish()
        .map_err(|e| VantaError::new(format!("`{name}` failed: {e}"), 1, 1))
}

fn gunzip_bytes(name: &str, input: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = GzDecoder::new(input);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| VantaError::new(format!("`{name}` failed: {e}"), 1, 1))?;
    Ok(out)
}

fn zlib_bytes(name: &str, input: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(input)
        .map_err(|e| VantaError::new(format!("`{name}` failed: {e}"), 1, 1))?;
    encoder
        .finish()
        .map_err(|e| VantaError::new(format!("`{name}` failed: {e}"), 1, 1))
}

fn unzlib_bytes(name: &str, input: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = ZlibDecoder::new(input);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| VantaError::new(format!("`{name}` failed: {e}"), 1, 1))?;
    Ok(out)
}

fn compress_gzip(values: &[Value]) -> Result<Value> {
    expect_arity("compress.gzip", values, 1, 1)?;
    let text = as_string("compress.gzip", &values[0])?;
    let compressed = gzip_bytes("compress.gzip", text.as_bytes())?;
    Ok(encode_b64(&compressed))
}

fn compress_gunzip(values: &[Value]) -> Result<Value> {
    expect_arity("compress.gunzip", values, 1, 1)?;
    let blob = as_string("compress.gunzip", &values[0])?;
    let raw = decode_b64("compress.gunzip", &blob)?;
    let plain = gunzip_bytes("compress.gunzip", &raw)?;
    bytes_to_utf8("compress.gunzip", plain)
}

fn compress_zlib(values: &[Value]) -> Result<Value> {
    expect_arity("compress.zlib", values, 1, 1)?;
    let text = as_string("compress.zlib", &values[0])?;
    let compressed = zlib_bytes("compress.zlib", text.as_bytes())?;
    Ok(encode_b64(&compressed))
}

fn compress_unzlib(values: &[Value]) -> Result<Value> {
    expect_arity("compress.unzlib", values, 1, 1)?;
    let blob = as_string("compress.unzlib", &values[0])?;
    let raw = decode_b64("compress.unzlib", &blob)?;
    let plain = unzlib_bytes("compress.unzlib", &raw)?;
    bytes_to_utf8("compress.unzlib", plain)
}

fn compress_ratio(values: &[Value]) -> Result<Value> {
    expect_arity("compress.ratio", values, 1, 1)?;
    let text = as_string("compress.ratio", &values[0])?;
    let original = text.as_bytes();
    if original.is_empty() {
        return Ok(Value::Float(0.0));
    }
    let compressed = gzip_bytes("compress.ratio", original)?;
    Ok(Value::Float(compressed.len() as f64 / original.len() as f64))
}
