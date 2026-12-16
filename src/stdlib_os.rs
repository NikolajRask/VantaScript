//! Native `os` stdlib module.
//!
//! Import with:
//! ```vnt
//! import os from "os"
//! print(os.cwd())
//! print(os.platform())
//! print(os.args())
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::collections::HashSet;
use std::env;
use std::path::{MAIN_SEPARATOR, Path};
use std::process;

pub const OS_MODULE_KEY: &str = "vanta:stdlib:os";

pub const OS_EXPORTS: &[&str] = &[
    "cwd",
    "chdir",
    "env",
    "set_env",
    "unset_env",
    "args",
    "exit",
    "platform",
    "arch",
    "home",
    "temp_dir",
    "sep",
];

pub fn os_export_set() -> HashSet<String> {
    OS_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_os_function(name: &str) -> bool {
    OS_EXPORTS.contains(&name)
}

pub fn call_os(name: &str, values: &[Value], script_args: &[String]) -> Result<Value> {
    match name {
        "cwd" => os_cwd(values),
        "chdir" => os_chdir(values),
        "env" => os_env(values),
        "set_env" => os_set_env(values),
        "unset_env" => os_unset_env(values),
        "args" => os_args(values, script_args),
        "exit" => os_exit(values),
        "platform" => os_platform(values),
        "arch" => os_arch(values),
        "home" => os_home(values),
        "temp_dir" => os_temp_dir(values),
        "sep" => os_sep(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `os`"),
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

fn as_i64(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!("`{name}` expected `int`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn os_cwd(values: &[Value]) -> Result<Value> {
    expect_arity("os.cwd", values, 0, 0)?;
    let cwd = env::current_dir().map_err(|e| {
        VantaError::new(format!("`os.cwd` failed: {e}"), 1, 1)
    })?;
    Ok(Value::String(cwd.to_string_lossy().into_owned()))
}

fn os_chdir(values: &[Value]) -> Result<Value> {
    expect_arity("os.chdir", values, 1, 1)?;
    let path = as_string("os.chdir", &values[0])?;
    env::set_current_dir(Path::new(&path)).map_err(|e| {
        VantaError::new(format!("`os.chdir` `{path}`: {e}"), 1, 1)
    })?;
    Ok(Value::Null)
}

fn os_env(values: &[Value]) -> Result<Value> {
    expect_arity("os.env", values, 1, 2)?;
    let name = as_string("os.env", &values[0])?;
    match env::var(&name) {
        Ok(v) => Ok(Value::String(v)),
        Err(env::VarError::NotPresent) => {
            if values.len() == 2 {
                Ok(Value::String(as_string("os.env", &values[1])?))
            } else {
                Ok(Value::Null)
            }
        }
        Err(env::VarError::NotUnicode(_)) => Err(VantaError::new(
            format!("`os.env` `{name}` is not valid UTF-8"),
            1,
            1,
        )),
    }
}

fn os_set_env(values: &[Value]) -> Result<Value> {
    expect_arity("os.set_env", values, 2, 2)?;
    let name = as_string("os.set_env", &values[0])?;
    let value = as_string("os.set_env", &values[1])?;
    // SAFETY: set_var is process-global; VantaScript is single-threaded for scripts.
    unsafe { env::set_var(&name, &value) };
    Ok(Value::Null)
}

fn os_unset_env(values: &[Value]) -> Result<Value> {
    expect_arity("os.unset_env", values, 1, 1)?;
    let name = as_string("os.unset_env", &values[0])?;
    unsafe { env::remove_var(&name) };
    Ok(Value::Null)
}

fn os_args(values: &[Value], script_args: &[String]) -> Result<Value> {
    expect_arity("os.args", values, 0, 0)?;
    Ok(Value::Array(
        script_args
            .iter()
            .map(|s| Value::String(s.clone()))
            .collect(),
    ))
}

fn os_exit(values: &[Value]) -> Result<Value> {
    expect_arity("os.exit", values, 0, 1)?;
    let code = if values.is_empty() {
        0
    } else {
        as_i64("os.exit", &values[0])? as i32
    };
    process::exit(code);
}

fn os_platform(values: &[Value]) -> Result<Value> {
    expect_arity("os.platform", values, 0, 0)?;
    Ok(Value::String(env::consts::OS.to_string()))
}

fn os_arch(values: &[Value]) -> Result<Value> {
    expect_arity("os.arch", values, 0, 0)?;
    Ok(Value::String(env::consts::ARCH.to_string()))
}

fn os_home(values: &[Value]) -> Result<Value> {
    expect_arity("os.home", values, 0, 0)?;
    if let Ok(home) = env::var("HOME") {
        return Ok(Value::String(home));
    }
    if let Ok(home) = env::var("USERPROFILE") {
        return Ok(Value::String(home));
    }
    Err(VantaError::new(
        "`os.home` could not determine home directory (HOME / USERPROFILE unset)",
        1,
        1,
    ))
}

fn os_temp_dir(values: &[Value]) -> Result<Value> {
    expect_arity("os.temp_dir", values, 0, 0)?;
    Ok(Value::String(
        env::temp_dir().to_string_lossy().into_owned(),
    ))
}

fn os_sep(values: &[Value]) -> Result<Value> {
    expect_arity("os.sep", values, 0, 0)?;
    Ok(Value::String(MAIN_SEPARATOR.to_string()))
}
