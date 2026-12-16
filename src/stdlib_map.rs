//! Intrinsic map methods (`m.get("k")`, `m.set("k", v)`, …).
//!
//! These are not an importable module — they are dispatched when a member
//! call's receiver is a `map` value. Methods return new values; the
//! receiver is never mutated (use `m[k] = v` for in-place updates).

use crate::error::{Result, VantaError};
use crate::interpreter::{
    map_key_kind, map_key_to_value, value_to_map_key, MapKey, MapKeyKind, Value,
};
use std::collections::HashMap;

pub fn call_map_method(
    entries: &HashMap<MapKey, Value>,
    key_kind: Option<MapKeyKind>,
    name: &str,
    values: &[Value],
) -> Result<Value> {
    match name {
        "get" => map_get(entries, values),
        "set" => map_set(entries, key_kind, values),
        "has" | "contains" => map_has(entries, values),
        "remove" => map_remove(entries, key_kind, values),
        "keys" => map_keys(entries, values),
        "values" => map_values(entries, values),
        "entries" => map_entries(entries, values),
        "is_empty" => map_is_empty(entries, values),
        "clear" => map_clear(values),
        other => Err(VantaError::new(
            format!("`{other}` is not a method on `map`"),
            1,
            1,
        )),
    }
}

fn map_get(entries: &HashMap<MapKey, Value>, values: &[Value]) -> Result<Value> {
    expect_arity("get", values, 1, 2)?;
    let key = value_to_map_key(&values[0])?;
    match entries.get(&key) {
        Some(v) => Ok(v.clone()),
        None if values.len() == 2 => Ok(values[1].clone()),
        None => Ok(Value::Null),
    }
}

fn map_set(
    entries: &HashMap<MapKey, Value>,
    key_kind: Option<MapKeyKind>,
    values: &[Value],
) -> Result<Value> {
    expect_arity("set", values, 2, 2)?;
    let key = value_to_map_key(&values[0])?;
    let kind = map_key_kind(&key);
    let new_kind = match key_kind {
        None => Some(kind),
        Some(existing) if existing == kind => Some(existing),
        Some(existing) => {
            return Err(VantaError::new(
                format!(
                    "map key type mismatch: expected `{}`, got `{}`",
                    key_kind_name(existing),
                    key_kind_name(kind)
                ),
                1,
                1,
            ));
        }
    };
    let mut out = entries.clone();
    out.insert(key, values[1].clone());
    Ok(Value::Map {
        entries: out,
        key_kind: new_kind,
    })
}

fn map_has(entries: &HashMap<MapKey, Value>, values: &[Value]) -> Result<Value> {
    expect_arity("has", values, 1, 1)?;
    let key = value_to_map_key(&values[0])?;
    Ok(Value::Bool(entries.contains_key(&key)))
}

fn map_remove(
    entries: &HashMap<MapKey, Value>,
    key_kind: Option<MapKeyKind>,
    values: &[Value],
) -> Result<Value> {
    expect_arity("remove", values, 1, 1)?;
    let key = value_to_map_key(&values[0])?;
    let mut out = entries.clone();
    if out.remove(&key).is_none() {
        return Err(VantaError::new(
            format!("map has no key `{}`", values[0].display()),
            1,
            1,
        ));
    }
    let new_kind = if out.is_empty() { None } else { key_kind };
    Ok(Value::Map {
        entries: out,
        key_kind: new_kind,
    })
}

fn map_keys(entries: &HashMap<MapKey, Value>, values: &[Value]) -> Result<Value> {
    expect_arity("keys", values, 0, 0)?;
    let mut keys: Vec<_> = entries.keys().cloned().collect();
    keys.sort_by(cmp_map_keys);
    Ok(Value::Array(
        keys.into_iter().map(|k| map_key_to_value(&k)).collect(),
    ))
}

fn map_values(entries: &HashMap<MapKey, Value>, values: &[Value]) -> Result<Value> {
    expect_arity("values", values, 0, 0)?;
    let mut keys: Vec<_> = entries.keys().cloned().collect();
    keys.sort_by(cmp_map_keys);
    Ok(Value::Array(
        keys.into_iter()
            .map(|k| entries.get(&k).unwrap().clone())
            .collect(),
    ))
}

fn map_entries(entries: &HashMap<MapKey, Value>, values: &[Value]) -> Result<Value> {
    expect_arity("entries", values, 0, 0)?;
    let mut keys: Vec<_> = entries.keys().cloned().collect();
    keys.sort_by(cmp_map_keys);
    Ok(Value::Array(
        keys.into_iter()
            .map(|k| {
                let v = entries.get(&k).unwrap().clone();
                Value::Tuple(vec![map_key_to_value(&k), v])
            })
            .collect(),
    ))
}

fn map_is_empty(entries: &HashMap<MapKey, Value>, values: &[Value]) -> Result<Value> {
    expect_arity("is_empty", values, 0, 0)?;
    Ok(Value::Bool(entries.is_empty()))
}

fn map_clear(values: &[Value]) -> Result<Value> {
    expect_arity("clear", values, 0, 0)?;
    Ok(Value::Map {
        entries: HashMap::new(),
        key_kind: None,
    })
}

fn cmp_map_keys(a: &MapKey, b: &MapKey) -> std::cmp::Ordering {
    match (a, b) {
        (MapKey::Int(l), MapKey::Int(r)) => l.cmp(r),
        (MapKey::String(l), MapKey::String(r)) => l.cmp(r),
        (MapKey::Int(_), MapKey::String(_)) => std::cmp::Ordering::Less,
        (MapKey::String(_), MapKey::Int(_)) => std::cmp::Ordering::Greater,
    }
}

fn key_kind_name(kind: MapKeyKind) -> &'static str {
    match kind {
        MapKeyKind::String => "string",
        MapKeyKind::Int => "int",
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
