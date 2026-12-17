//! Native `json` stdlib module.
//!
//! Import with:
//! ```vnt
//! import json from "json"
//! var payload = json.parse("{\"a\": 1}")
//! print(json.stringify(payload, 2))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use serde_json::Number;
use std::collections::{HashMap, HashSet};

pub const JSON_MODULE_KEY: &str = "vanta:stdlib:json";

pub const JSON_EXPORTS: &[&str] = &[
    "parse",
    "stringify",
    "valid",
    "keys",
    "values",
    "entries",
    "has",
    "get",
    "set",
    "is_object",
    "is_array",
    "is_null",
    "is_string",
    "is_number",
    "is_bool",
    "clone",
];

pub fn json_export_set() -> HashSet<String> {
    JSON_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_json_function(name: &str) -> bool {
    JSON_EXPORTS.contains(&name)
}

pub fn call_json(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "parse" => json_parse(values),
        "stringify" => json_stringify(values),
        "valid" => json_valid(values),
        "keys" => json_keys(values),
        "values" => json_values(values),
        "entries" => json_entries(values),
        "has" => json_has(values),
        "get" => json_get(values),
        "set" => json_set(values),
        "is_object" => Ok(Value::Bool(matches!(
            expect_one("json.is_object", values)?,
            Value::Object { .. }
        ))),
        "is_array" => Ok(Value::Bool(matches!(
            expect_one("json.is_array", values)?,
            Value::Array(_)
        ))),
        "is_null" => Ok(Value::Bool(matches!(
            expect_one("json.is_null", values)?,
            Value::Null
        ))),
        "is_string" => Ok(Value::Bool(matches!(
            expect_one("json.is_string", values)?,
            Value::String(_)
        ))),
        "is_number" => Ok(Value::Bool(matches!(
            expect_one("json.is_number", values)?,
            Value::Number(_) | Value::Float(_)
        ))),
        "is_bool" => Ok(Value::Bool(matches!(
            expect_one("json.is_bool", values)?,
            Value::Bool(_)
        ))),
        "clone" => {
            let value = expect_one("json.clone", values)?;
            to_json(value)?; // reject non-JSON values early
            Ok(from_json(to_json(value)?))
        }
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `json`"),
            1,
            1,
        )),
    }
}

fn json_parse(values: &[Value]) -> Result<Value> {
    expect_arity("json.parse", values, 1, 1)?;
    let text = as_string("json.parse", &values[0])?;
    let parsed: serde_json::Value = serde_json::from_str(text).map_err(|e| {
        VantaError::new(format!("json.parse: {e}"), 1, 1)
    })?;
    Ok(from_json(parsed))
}

fn json_stringify(values: &[Value]) -> Result<Value> {
    expect_arity("json.stringify", values, 1, 2)?;
    let json = to_json(&values[0])?;
    if values.len() == 1 {
        return Ok(Value::String(
            serde_json::to_string(&json).map_err(|e| {
                VantaError::new(format!("json.stringify: {e}"), 1, 1)
            })?,
        ));
    }

    let indent = as_nonneg_int("json.stringify", &values[1])?;
    let indent_str = " ".repeat(indent as usize);
    let mut buf = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent_str.as_bytes());
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    use serde::Serialize;
    json.serialize(&mut ser).map_err(|e| {
        VantaError::new(format!("json.stringify: {e}"), 1, 1)
    })?;
    let s = String::from_utf8(buf).map_err(|e| {
        VantaError::new(format!("json.stringify: {e}"), 1, 1)
    })?;
    Ok(Value::String(s))
}

fn json_valid(values: &[Value]) -> Result<Value> {
    expect_arity("json.valid", values, 1, 1)?;
    let text = as_string("json.valid", &values[0])?;
    Ok(Value::Bool(serde_json::from_str::<serde_json::Value>(text).is_ok()))
}

fn json_keys(values: &[Value]) -> Result<Value> {
    let fields = as_object("json.keys", values)?;
    let mut keys: Vec<_> = fields.keys().cloned().collect();
    keys.sort();
    Ok(Value::Array(
        keys.into_iter().map(Value::String).collect(),
    ))
}

fn json_values(values: &[Value]) -> Result<Value> {
    let fields = as_object("json.values", values)?;
    let mut keys: Vec<_> = fields.keys().cloned().collect();
    keys.sort();
    Ok(Value::Array(
        keys.into_iter()
            .map(|k| fields.get(&k).cloned().unwrap_or(Value::Null))
            .collect(),
    ))
}

fn json_entries(values: &[Value]) -> Result<Value> {
    let fields = as_object("json.entries", values)?;
    let mut keys: Vec<_> = fields.keys().cloned().collect();
    keys.sort();
    Ok(Value::Array(
        keys.into_iter()
            .map(|k| {
                let v = fields.get(&k).cloned().unwrap_or(Value::Null);
                Value::Array(vec![Value::String(k), v])
            })
            .collect(),
    ))
}

fn json_has(values: &[Value]) -> Result<Value> {
    expect_arity("json.has", values, 2, 2)?;
    let fields = match &values[0] {
        Value::Object { fields, .. } => fields,
        other => {
            return Err(VantaError::new(
                format!(
                    "`json.has` expected object, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
    };
    let key = as_string("json.has", &values[1])?;
    Ok(Value::Bool(fields.contains_key(key)))
}

fn json_get(values: &[Value]) -> Result<Value> {
    expect_arity("json.get", values, 2, 3)?;
    let fields = match &values[0] {
        Value::Object { fields, .. } => fields,
        other => {
            return Err(VantaError::new(
                format!(
                    "`json.get` expected object, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
    };
    let key = as_string("json.get", &values[1])?;
    if let Some(value) = fields.get(key) {
        return Ok(value.clone());
    }
    if values.len() == 3 {
        Ok(values[2].clone())
    } else {
        Ok(Value::Null)
    }
}

fn json_set(values: &[Value]) -> Result<Value> {
    expect_arity("json.set", values, 3, 3)?;
    let key = as_string("json.set", &values[1])?.to_string();
    let value = values[2].clone();
    // Reject non-JSON values early so set stays JSON-safe.
    to_json(&value)?;
    match values[0].clone() {
        Value::Object {
            mut fields,
            interface_name,
            blueprint_name,
        } => {
            fields.insert(key, value);
            Ok(Value::Object {
                fields,
                interface_name,
                blueprint_name,
            })
        }
        other => Err(VantaError::new(
            format!(
                "`json.set` expected object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

pub(crate) fn from_json(value: serde_json::Value) -> Value {
    match value {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Number(i)
            } else if let Some(f) = n.as_f64() {
                Value::Float(f)
            } else {
                Value::Float(f64::NAN)
            }
        }
        serde_json::Value::String(s) => Value::String(s),
        serde_json::Value::Array(items) => {
            Value::Array(items.into_iter().map(from_json).collect())
        }
        serde_json::Value::Object(map) => {
            let mut fields = HashMap::new();
            for (k, v) in map {
                fields.insert(k, from_json(v));
            }
            Value::Object {
                fields,
                interface_name: None,
                blueprint_name: None,
            }
        }
    }
}

pub(crate) fn to_json(value: &Value) -> Result<serde_json::Value> {
    match value {
        Value::Null => Ok(serde_json::Value::Null),
        Value::Bool(b) => Ok(serde_json::Value::Bool(*b)),
        Value::Number(n) => Ok(serde_json::Value::Number(Number::from(*n))),
        Value::Float(n) => {
            if let Some(num) = Number::from_f64(*n) {
                Ok(serde_json::Value::Number(num))
            } else {
                Err(VantaError::new(
                    "json.stringify: cannot encode non-finite float",
                    1,
                    1,
                ))
            }
        }
        Value::String(s) => Ok(serde_json::Value::String(s.clone())),
        Value::Array(items) | Value::Tuple(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(to_json(item)?);
            }
            Ok(serde_json::Value::Array(out))
        }
        Value::Object { fields, .. } => {
            let mut map = serde_json::Map::new();
            let mut keys: Vec<_> = fields.keys().cloned().collect();
            keys.sort();
            for k in keys {
                let v = fields.get(&k).unwrap();
                map.insert(k, to_json(v)?);
            }
            Ok(serde_json::Value::Object(map))
        }
        Value::Map { entries, .. } => {
            let mut map = serde_json::Map::new();
            let mut keys: Vec<_> = entries.keys().cloned().collect();
            keys.sort_by(|a, b| match (a, b) {
                (crate::interpreter::MapKey::Int(l), crate::interpreter::MapKey::Int(r)) => {
                    l.cmp(r)
                }
                (
                    crate::interpreter::MapKey::String(l),
                    crate::interpreter::MapKey::String(r),
                ) => l.cmp(r),
                (crate::interpreter::MapKey::Int(_), crate::interpreter::MapKey::String(_)) => {
                    std::cmp::Ordering::Less
                }
                (crate::interpreter::MapKey::String(_), crate::interpreter::MapKey::Int(_)) => {
                    std::cmp::Ordering::Greater
                }
            });
            for k in keys {
                let key_str = match &k {
                    crate::interpreter::MapKey::String(s) => s.clone(),
                    crate::interpreter::MapKey::Int(n) => n.to_string(),
                };
                let v = entries.get(&k).unwrap();
                map.insert(key_str, to_json(v)?);
            }
            Ok(serde_json::Value::Object(map))
        }
        Value::Module(_) => Err(VantaError::new(
            "json.stringify: cannot encode module value",
            1,
            1,
        )),
        Value::Function(_) => Err(VantaError::new(
            "json.stringify: cannot encode function value",
            1,
            1,
        )),
        Value::Promise(_) => Err(VantaError::new(
            "json.stringify: cannot encode promise value",
            1,
            1,
        )),
        Value::Unknown(_) => Err(VantaError::new(
            "json.stringify: cannot encode value of type `unknown`",
            1,
            1,
        )),
    }
}

fn expect_one<'a>(name: &str, values: &'a [Value]) -> Result<&'a Value> {
    expect_arity(name, values, 1, 1)?;
    Ok(&values[0])
}

fn as_object<'a>(name: &str, values: &'a [Value]) -> Result<&'a HashMap<String, Value>> {
    expect_arity(name, values, 1, 1)?;
    match &values[0] {
        Value::Object { fields, .. } => Ok(fields),
        other => Err(VantaError::new(
            format!("`{name}` expected object, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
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

fn as_nonneg_int(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) if *n >= 0 => Ok(*n),
        Value::Number(_) => Err(VantaError::new(
            format!("`{name}` indent must be >= 0"),
            1,
            1,
        )),
        other => Err(VantaError::new(
            format!("`{name}` expected int indent, got `{}`", other.type_name()),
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
