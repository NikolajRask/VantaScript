//! Intrinsic string methods (`"hi".upper()`, `"a,b".split(",")`, …).
//!
//! These are not an importable module — they are dispatched when a member
//! call's receiver is a `string` value.

use crate::error::{Result, VantaError};
use crate::interpreter::Value;

pub fn call_string_method(receiver: &str, name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "split" => string_split(receiver, values),
        "replace" => string_replace(receiver, values),
        "upper" => string_upper(receiver, values),
        "lower" => string_lower(receiver, values),
        "trim" => string_trim(receiver, values),
        "contains" => string_contains(receiver, values),
        "starts_with" => string_starts_with(receiver, values),
        "ends_with" => string_ends_with(receiver, values),
        "list" => string_list(receiver, values),
        other => Err(VantaError::new(
            format!("`{other}` is not a method on `string`"),
            1,
            1,
        )),
    }
}

fn string_split(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("split", values, 1, 1)?;
    let sep = as_string("split", &values[0])?;
    if sep.is_empty() {
        return Err(VantaError::new(
            "`split` separator cannot be empty",
            1,
            1,
        ));
    }
    let parts: Vec<Value> = receiver
        .split(sep)
        .map(|s| Value::String(s.to_string()))
        .collect();
    Ok(Value::Array(parts))
}

fn string_replace(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("replace", values, 2, 2)?;
    let from = as_string("replace", &values[0])?;
    let to = as_string("replace", &values[1])?;
    Ok(Value::String(receiver.replace(from, to)))
}

fn string_upper(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("upper", values, 0, 0)?;
    Ok(Value::String(receiver.to_uppercase()))
}

fn string_lower(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("lower", values, 0, 0)?;
    Ok(Value::String(receiver.to_lowercase()))
}

fn string_trim(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("trim", values, 0, 0)?;
    Ok(Value::String(receiver.trim().to_string()))
}

fn string_contains(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("contains", values, 1, 1)?;
    let sub = as_string("contains", &values[0])?;
    Ok(Value::Bool(receiver.contains(sub)))
}

fn string_starts_with(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("starts_with", values, 1, 1)?;
    let prefix = as_string("starts_with", &values[0])?;
    Ok(Value::Bool(receiver.starts_with(prefix)))
}

fn string_ends_with(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("ends_with", values, 1, 1)?;
    let suffix = as_string("ends_with", &values[0])?;
    Ok(Value::Bool(receiver.ends_with(suffix)))
}

fn string_list(receiver: &str, values: &[Value]) -> Result<Value> {
    expect_arity("list", values, 0, 0)?;
    let chars: Vec<Value> = receiver
        .chars()
        .map(|ch| Value::String(ch.to_string()))
        .collect();
    Ok(Value::Array(chars))
}

fn as_string<'a>(name: &str, value: &'a Value) -> Result<&'a str> {
    match value {
        Value::String(s) => Ok(s),
        other => Err(VantaError::new(
            format!("`{name}` expected string, got `{}`", other.type_name()),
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
