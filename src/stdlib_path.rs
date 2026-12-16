//! Native `path` stdlib module.
//!
//! Import with:
//! ```vnt
//! import path from "path"
//! print(path.join("a", "b", "c.txt"))
//! print(path.basename("/tmp/c.txt"))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::collections::HashSet;
use std::env;
use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf};

pub const PATH_MODULE_KEY: &str = "vanta:stdlib:path";

pub const PATH_EXPORTS: &[&str] = &[
    "join",
    "basename",
    "dirname",
    "ext",
    "stem",
    "normalize",
    "is_abs",
    "abs",
    "relative",
    "split",
    "splitext",
    "sep",
];

pub fn path_export_set() -> HashSet<String> {
    PATH_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_path_function(name: &str) -> bool {
    PATH_EXPORTS.contains(&name)
}

pub fn call_path(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "join" => path_join(values),
        "basename" => path_basename(values),
        "dirname" => path_dirname(values),
        "ext" => path_ext(values),
        "stem" => path_stem(values),
        "normalize" => path_normalize(values),
        "is_abs" => path_is_abs(values),
        "abs" => path_abs(values),
        "relative" => path_relative(values),
        "split" => path_split(values),
        "splitext" => path_splitext(values),
        "sep" => path_sep(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `path`"),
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

fn path_to_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn normalize_path(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in p.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                _ => {
                    out.push("..");
                }
            },
            Component::Normal(part) => out.push(part),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

fn path_join(values: &[Value]) -> Result<Value> {
    if values.is_empty() {
        return Err(VantaError::new(
            "`path.join` expected at least 1 argument(s), got 0",
            1,
            1,
        ));
    }
    let mut buf = PathBuf::new();
    for (i, value) in values.iter().enumerate() {
        let part = as_string("path.join", value)?;
        if i == 0 {
            buf = PathBuf::from(part);
        } else if Path::new(&part).is_absolute() {
            buf = PathBuf::from(part);
        } else {
            buf.push(part);
        }
    }
    Ok(Value::String(path_to_string(&buf)))
}

fn path_basename(values: &[Value]) -> Result<Value> {
    expect_arity("path.basename", values, 1, 1)?;
    let p = as_string("path.basename", &values[0])?;
    let name = Path::new(&p)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Value::String(name))
}

fn path_dirname(values: &[Value]) -> Result<Value> {
    expect_arity("path.dirname", values, 1, 1)?;
    let p = as_string("path.dirname", &values[0])?;
    let parent = Path::new(&p)
        .parent()
        .map(path_to_string)
        .unwrap_or_else(|| ".".to_string());
    Ok(Value::String(if parent.is_empty() {
        ".".to_string()
    } else {
        parent
    }))
}

fn path_ext(values: &[Value]) -> Result<Value> {
    expect_arity("path.ext", values, 1, 1)?;
    let p = as_string("path.ext", &values[0])?;
    let ext = Path::new(&p)
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    Ok(Value::String(ext))
}

fn path_stem(values: &[Value]) -> Result<Value> {
    expect_arity("path.stem", values, 1, 1)?;
    let p = as_string("path.stem", &values[0])?;
    let stem = Path::new(&p)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Value::String(stem))
}

fn path_normalize(values: &[Value]) -> Result<Value> {
    expect_arity("path.normalize", values, 1, 1)?;
    let p = as_string("path.normalize", &values[0])?;
    Ok(Value::String(path_to_string(&normalize_path(Path::new(&p)))))
}

fn path_is_abs(values: &[Value]) -> Result<Value> {
    expect_arity("path.is_abs", values, 1, 1)?;
    let p = as_string("path.is_abs", &values[0])?;
    Ok(Value::Bool(Path::new(&p).is_absolute()))
}

fn path_abs(values: &[Value]) -> Result<Value> {
    expect_arity("path.abs", values, 1, 1)?;
    let p = as_string("path.abs", &values[0])?;
    let path = Path::new(&p);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        let cwd = env::current_dir().map_err(|e| {
            VantaError::new(format!("`path.abs` failed: {e}"), 1, 1)
        })?;
        cwd.join(path)
    };
    Ok(Value::String(path_to_string(&normalize_path(&absolute))))
}

fn path_relative(values: &[Value]) -> Result<Value> {
    expect_arity("path.relative", values, 2, 2)?;
    let from = as_string("path.relative", &values[0])?;
    let to = as_string("path.relative", &values[1])?;
    let from_n = normalize_path(Path::new(&from));
    let to_n = normalize_path(Path::new(&to));

    if let Ok(rel) = to_n.strip_prefix(&from_n) {
        let s = path_to_string(rel);
        return Ok(Value::String(if s.is_empty() {
            ".".to_string()
        } else {
            s
        }));
    }

    // Walk up from `from` until we find a common prefix with `to`.
    let from_comps: Vec<_> = from_n.components().collect();
    let to_comps: Vec<_> = to_n.components().collect();
    let mut common = 0;
    for (a, b) in from_comps.iter().zip(to_comps.iter()) {
        if a == b {
            common += 1;
        } else {
            break;
        }
    }

    let mut out = PathBuf::new();
    for _ in common..from_comps.len() {
        out.push("..");
    }
    for comp in to_comps.iter().skip(common) {
        out.push(comp.as_os_str());
    }
    let s = path_to_string(&out);
    Ok(Value::String(if s.is_empty() {
        ".".to_string()
    } else {
        s
    }))
}

fn path_split(values: &[Value]) -> Result<Value> {
    expect_arity("path.split", values, 1, 1)?;
    let p = as_string("path.split", &values[0])?;
    let path = Path::new(&p);
    let base = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = path
        .parent()
        .map(path_to_string)
        .unwrap_or_else(|| ".".to_string());
    let dir = if dir.is_empty() {
        ".".to_string()
    } else {
        dir
    };
    Ok(Value::Array(vec![Value::String(dir), Value::String(base)]))
}

fn path_splitext(values: &[Value]) -> Result<Value> {
    expect_arity("path.splitext", values, 1, 1)?;
    let p = as_string("path.splitext", &values[0])?;
    let path = Path::new(&p);
    let ext = path
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    let root = if ext.is_empty() {
        p
    } else {
        let end = p.len().saturating_sub(ext.len());
        p[..end].to_string()
    };
    Ok(Value::Array(vec![
        Value::String(root),
        Value::String(ext),
    ]))
}

fn path_sep(values: &[Value]) -> Result<Value> {
    expect_arity("path.sep", values, 0, 0)?;
    Ok(Value::String(MAIN_SEPARATOR.to_string()))
}
