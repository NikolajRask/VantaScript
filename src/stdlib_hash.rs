//! Native `hash` stdlib module.
//!
//! Import with:
//! ```vnt
//! import hash from "hash"
//! print(hash.sha256("hello"))
//! print(hash.md5("hello"))
//! print(hash.file_hash("note.txt"))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use md5::Md5;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const HASH_MODULE_KEY: &str = "vanta:stdlib:hash";

pub const HASH_EXPORTS: &[&str] = &["sha256", "md5", "file_hash"];

pub fn hash_export_set() -> HashSet<String> {
    HASH_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_hash_function(name: &str) -> bool {
    HASH_EXPORTS.contains(&name)
}

pub fn call_hash(name: &str, values: &[Value], from_file: &Path) -> Result<Value> {
    match name {
        "sha256" => hash_sha256(values),
        "md5" => hash_md5(values),
        "file_hash" => hash_file_hash(values, from_file),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `hash`"),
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

fn io_err(name: &str, path: &str, err: impl std::fmt::Display) -> VantaError {
    VantaError::new(format!("`{name}` `{path}`: {err}"), 1, 1)
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn resolve_path(from_file: &Path, path: &str) -> PathBuf {
    let p = PathBuf::from(path);
    if p.is_absolute() {
        return p;
    }
    let base = from_file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    base.join(p)
}

fn resolve_existing(name: &str, from_file: &Path, path: &str) -> Result<PathBuf> {
    let full = resolve_path(from_file, path);
    full.canonicalize()
        .map_err(|e| io_err(name, path, e))
}

enum Algo {
    Sha256,
    Md5,
}

fn parse_algo(name: &str, raw: &str) -> Result<Algo> {
    match raw {
        "sha256" => Ok(Algo::Sha256),
        "md5" => Ok(Algo::Md5),
        other => Err(VantaError::new(
            format!("`{name}` unknown algo `{other}`; expected `sha256` or `md5`"),
            1,
            1,
        )),
    }
}

fn hash_sha256(values: &[Value]) -> Result<Value> {
    expect_arity("hash.sha256", values, 1, 1)?;
    let text = as_string("hash.sha256", &values[0])?;
    let digest = Sha256::digest(text.as_bytes());
    Ok(Value::String(to_hex(&digest)))
}

fn hash_md5(values: &[Value]) -> Result<Value> {
    expect_arity("hash.md5", values, 1, 1)?;
    let text = as_string("hash.md5", &values[0])?;
    let digest = Md5::digest(text.as_bytes());
    Ok(Value::String(to_hex(&digest)))
}

fn hash_file_hash(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("hash.file_hash", values, 1, 2)?;
    let path = as_string("hash.file_hash", &values[0])?;
    let algo = if values.len() == 2 {
        let raw = as_string("hash.file_hash", &values[1])?;
        parse_algo("hash.file_hash", &raw)?
    } else {
        Algo::Sha256
    };

    let resolved = resolve_existing("hash.file_hash", from_file, &path)?;
    if !resolved.is_file() {
        return Err(io_err(
            "hash.file_hash",
            &path,
            "not a file",
        ));
    }

    let mut file = File::open(&resolved).map_err(|e| io_err("hash.file_hash", &path, e))?;
    let hex = match algo {
        Algo::Sha256 => {
            let mut hasher = Sha256::new();
            io::copy(&mut file, &mut DigestWriter(&mut hasher))
                .map_err(|e| io_err("hash.file_hash", &path, e))?;
            to_hex(&hasher.finalize())
        }
        Algo::Md5 => {
            let mut hasher = Md5::new();
            io::copy(&mut file, &mut DigestWriter(&mut hasher))
                .map_err(|e| io_err("hash.file_hash", &path, e))?;
            to_hex(&hasher.finalize())
        }
    };
    Ok(Value::String(hex))
}

/// Adapter so `io::copy` can feed a digest hasher.
struct DigestWriter<'a, D>(&'a mut D);

impl<D: Digest> Write for DigestWriter<'_, D> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
