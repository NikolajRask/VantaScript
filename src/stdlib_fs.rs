//! Native `fs` stdlib module.
//!
//! Import with:
//! ```vnt
//! import fs from "fs"
//! fs.write("note.txt", "hello")
//! print(fs.read("note.txt"))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const FS_MODULE_KEY: &str = "vanta:stdlib:fs";

pub const FS_EXPORTS: &[&str] = &[
    "read",
    "create",
    "update",
    "write",
    "append",
    "delete",
    "delete_tree",
    "create_folder",
    "list",
    "count",
    "exists",
    "is_file",
    "is_folder",
];

pub fn fs_export_set() -> HashSet<String> {
    FS_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_fs_function(name: &str) -> bool {
    FS_EXPORTS.contains(&name)
}

pub fn call_fs(name: &str, values: &[Value], from_file: &Path) -> Result<Value> {
    match name {
        "read" => fs_read(values, from_file),
        "create" => fs_create(values, from_file),
        "update" => fs_update(values, from_file),
        "write" => fs_write(values, from_file),
        "append" => fs_append(values, from_file),
        "delete" => fs_delete(values, from_file),
        "delete_tree" => fs_delete_tree(values, from_file),
        "create_folder" => fs_create_folder(values, from_file),
        "list" => fs_list(values, from_file),
        "count" => fs_count(values, from_file),
        "exists" => fs_exists(values, from_file),
        "is_file" => fs_is_file(values, from_file),
        "is_folder" => fs_is_folder(values, from_file),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `fs`"),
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

/// Resolve a path relative to the script directory. Does not require the path to exist.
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

/// Like `resolve_path`, but canonicalize when the target already exists.
fn resolve_existing(name: &str, from_file: &Path, path: &str) -> Result<PathBuf> {
    let full = resolve_path(from_file, path);
    full.canonicalize()
        .map_err(|e| io_err(name, path, e))
}

fn fs_read(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.read", values, 1, 1)?;
    let path = as_string("fs.read", &values[0])?;
    let resolved = resolve_existing("fs.read", from_file, &path)?;
    let contents = fs::read_to_string(&resolved).map_err(|e| io_err("fs.read", &path, e))?;
    Ok(Value::String(contents))
}

fn fs_create(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.create", values, 1, 2)?;
    let path = as_string("fs.create", &values[0])?;
    let text = if values.len() == 2 {
        as_string("fs.create", &values[1])?
    } else {
        String::new()
    };
    let resolved = resolve_path(from_file, &path);
    if resolved.exists() {
        return Err(VantaError::new(
            format!("`fs.create` `{path}`: already exists"),
            1,
            1,
        ));
    }
    if let Some(parent) = resolved.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(VantaError::new(
                format!(
                    "`fs.create` `{path}`: parent directory does not exist"
                ),
                1,
                1,
            ));
        }
    }
    let mut file = fs::File::create_new(&resolved).map_err(|e| io_err("fs.create", &path, e))?;
    file.write_all(text.as_bytes())
        .map_err(|e| io_err("fs.create", &path, e))?;
    Ok(Value::Null)
}

fn fs_update(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.update", values, 2, 2)?;
    let path = as_string("fs.update", &values[0])?;
    let text = as_string("fs.update", &values[1])?;
    let resolved = resolve_existing("fs.update", from_file, &path)?;
    if !resolved.is_file() {
        return Err(VantaError::new(
            format!("`fs.update` `{path}`: not a file"),
            1,
            1,
        ));
    }
    fs::write(&resolved, text.as_bytes()).map_err(|e| io_err("fs.update", &path, e))?;
    Ok(Value::Null)
}

fn fs_write(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.write", values, 2, 2)?;
    let path = as_string("fs.write", &values[0])?;
    let text = as_string("fs.write", &values[1])?;
    let resolved = resolve_path(from_file, &path);
    if let Some(parent) = resolved.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(VantaError::new(
                format!(
                    "`fs.write` `{path}`: parent directory does not exist"
                ),
                1,
                1,
            ));
        }
    }
    if resolved.exists() && resolved.is_dir() {
        return Err(VantaError::new(
            format!("`fs.write` `{path}`: is a directory"),
            1,
            1,
        ));
    }
    fs::write(&resolved, text.as_bytes()).map_err(|e| io_err("fs.write", &path, e))?;
    Ok(Value::Null)
}

fn fs_append(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.append", values, 2, 2)?;
    let path = as_string("fs.append", &values[0])?;
    let text = as_string("fs.append", &values[1])?;
    let resolved = resolve_path(from_file, &path);
    if resolved.exists() && resolved.is_dir() {
        return Err(VantaError::new(
            format!("`fs.append` `{path}`: is a directory"),
            1,
            1,
        ));
    }
    if let Some(parent) = resolved.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(VantaError::new(
                format!(
                    "`fs.append` `{path}`: parent directory does not exist"
                ),
                1,
                1,
            ));
        }
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&resolved)
        .map_err(|e| io_err("fs.append", &path, e))?;
    file.write_all(text.as_bytes())
        .map_err(|e| io_err("fs.append", &path, e))?;
    Ok(Value::Null)
}

fn fs_delete(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.delete", values, 1, 1)?;
    let path = as_string("fs.delete", &values[0])?;
    let resolved = resolve_existing("fs.delete", from_file, &path)?;
    if resolved.is_dir() {
        fs::remove_dir(&resolved).map_err(|e| io_err("fs.delete", &path, e))?;
    } else {
        fs::remove_file(&resolved).map_err(|e| io_err("fs.delete", &path, e))?;
    }
    Ok(Value::Null)
}

fn fs_delete_tree(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.delete_tree", values, 1, 1)?;
    let path = as_string("fs.delete_tree", &values[0])?;
    let resolved = resolve_existing("fs.delete_tree", from_file, &path)?;
    if resolved.is_dir() {
        fs::remove_dir_all(&resolved).map_err(|e| io_err("fs.delete_tree", &path, e))?;
    } else {
        fs::remove_file(&resolved).map_err(|e| io_err("fs.delete_tree", &path, e))?;
    }
    Ok(Value::Null)
}

fn fs_create_folder(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.create_folder", values, 1, 1)?;
    let path = as_string("fs.create_folder", &values[0])?;
    let resolved = resolve_path(from_file, &path);
    if resolved.exists() {
        return Err(VantaError::new(
            format!("`fs.create_folder` `{path}`: already exists"),
            1,
            1,
        ));
    }
    if let Some(parent) = resolved.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            return Err(VantaError::new(
                format!(
                    "`fs.create_folder` `{path}`: parent directory does not exist"
                ),
                1,
                1,
            ));
        }
    }
    fs::create_dir(&resolved).map_err(|e| io_err("fs.create_folder", &path, e))?;
    Ok(Value::Null)
}

fn fs_list(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.list", values, 1, 1)?;
    let path = as_string("fs.list", &values[0])?;
    let resolved = resolve_existing("fs.list", from_file, &path)?;
    if !resolved.is_dir() {
        return Err(VantaError::new(
            format!("`fs.list` `{path}`: not a folder"),
            1,
            1,
        ));
    }
    let mut names = Vec::new();
    let entries = fs::read_dir(&resolved).map_err(|e| io_err("fs.list", &path, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io_err("fs.list", &path, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        names.push(Value::String(name));
    }
    names.sort_by(|a, b| match (a, b) {
        (Value::String(x), Value::String(y)) => x.cmp(y),
        _ => std::cmp::Ordering::Equal,
    });
    Ok(Value::Array(names))
}

fn fs_count(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.count", values, 1, 1)?;
    let path = as_string("fs.count", &values[0])?;
    let resolved = resolve_existing("fs.count", from_file, &path)?;
    if !resolved.is_dir() {
        return Err(VantaError::new(
            format!("`fs.count` `{path}`: not a folder"),
            1,
            1,
        ));
    }
    let mut count = 0i64;
    let entries = fs::read_dir(&resolved).map_err(|e| io_err("fs.count", &path, e))?;
    for entry in entries {
        entry.map_err(|e| io_err("fs.count", &path, e))?;
        count += 1;
    }
    Ok(Value::Number(count))
}

fn fs_exists(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.exists", values, 1, 1)?;
    let path = as_string("fs.exists", &values[0])?;
    Ok(Value::Bool(resolve_path(from_file, &path).exists()))
}

fn fs_is_file(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.is_file", values, 1, 1)?;
    let path = as_string("fs.is_file", &values[0])?;
    Ok(Value::Bool(resolve_path(from_file, &path).is_file()))
}

fn fs_is_folder(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("fs.is_folder", values, 1, 1)?;
    let path = as_string("fs.is_folder", &values[0])?;
    Ok(Value::Bool(resolve_path(from_file, &path).is_dir()))
}
