//! Intrinsic array methods (`[1, 2].contains(1)`, `[1, 2].append(3)`, …).
//!
//! These are not an importable module — they are dispatched when a member
//! call's receiver is an `array` value. Methods return new values; the
//! receiver is never mutated.

use crate::error::{Result, VantaError};
use crate::interpreter::{values_equal, Value};

pub fn call_array_method(receiver: &[Value], name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "contains" => array_contains(receiver, values),
        "index" => array_index(receiver, values),
        "count" => array_count(receiver, values),
        "first" => array_first(receiver, values),
        "last" => array_last(receiver, values),
        "is_empty" => array_is_empty(receiver, values),
        "append" => array_append(receiver, values),
        "prepend" => array_prepend(receiver, values),
        "concat" => array_concat(receiver, values),
        "slice" => array_slice(receiver, values),
        "insert" => array_insert(receiver, values),
        "remove" => array_remove(receiver, values),
        "remove_at" => array_remove_at(receiver, values),
        "reverse" => array_reverse(receiver, values),
        "sort" => array_sort(receiver, values),
        "join" => array_join(receiver, values),
        other => Err(VantaError::new(
            format!("`{other}` is not a method on `array`"),
            1,
            1,
        )),
    }
}

fn array_contains(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("contains", values, 1, 1)?;
    let found = receiver.iter().any(|item| values_equal(item, &values[0]));
    Ok(Value::Bool(found))
}

fn array_index(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("index", values, 1, 1)?;
    for (i, item) in receiver.iter().enumerate() {
        if values_equal(item, &values[0]) {
            return Ok(Value::Number(i as i64));
        }
    }
    Err(VantaError::new("`index` value not found in array", 1, 1))
}

fn array_count(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("count", values, 1, 1)?;
    let n = receiver
        .iter()
        .filter(|item| values_equal(item, &values[0]))
        .count();
    Ok(Value::Number(n as i64))
}

fn array_first(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("first", values, 0, 0)?;
    receiver.first().cloned().ok_or_else(|| {
        VantaError::new("`first` called on empty array", 1, 1)
    })
}

fn array_last(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("last", values, 0, 0)?;
    receiver.last().cloned().ok_or_else(|| {
        VantaError::new("`last` called on empty array", 1, 1)
    })
}

fn array_is_empty(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("is_empty", values, 0, 0)?;
    Ok(Value::Bool(receiver.is_empty()))
}

fn array_append(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("append", values, 1, 1)?;
    let mut out = receiver.to_vec();
    out.push(values[0].clone());
    Ok(Value::Array(out))
}

fn array_prepend(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("prepend", values, 1, 1)?;
    let mut out = Vec::with_capacity(receiver.len() + 1);
    out.push(values[0].clone());
    out.extend_from_slice(receiver);
    Ok(Value::Array(out))
}

fn array_concat(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("concat", values, 1, 1)?;
    let other = as_array("concat", &values[0])?;
    let mut out = Vec::with_capacity(receiver.len() + other.len());
    out.extend_from_slice(receiver);
    out.extend_from_slice(other);
    Ok(Value::Array(out))
}

fn array_slice(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("slice", values, 1, 2)?;
    let start = as_nonneg_index("slice", &values[0])?;
    let end = if values.len() == 2 {
        as_nonneg_index("slice", &values[1])?
    } else {
        receiver.len()
    };
    if start > receiver.len() {
        return Err(VantaError::new(
            format!("`slice` start {start} out of range for length {}", receiver.len()),
            1,
            1,
        ));
    }
    let end = end.min(receiver.len());
    if start > end {
        return Err(VantaError::new(
            format!("`slice` start {start} is greater than end {end}"),
            1,
            1,
        ));
    }
    Ok(Value::Array(receiver[start..end].to_vec()))
}

fn array_insert(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("insert", values, 2, 2)?;
    let index = as_nonneg_index("insert", &values[0])?;
    if index > receiver.len() {
        return Err(VantaError::new(
            format!(
                "`insert` index {index} out of range for length {}",
                receiver.len()
            ),
            1,
            1,
        ));
    }
    let mut out = receiver.to_vec();
    out.insert(index, values[1].clone());
    Ok(Value::Array(out))
}

fn array_remove(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("remove", values, 1, 1)?;
    let mut out = receiver.to_vec();
    let pos = out
        .iter()
        .position(|item| values_equal(item, &values[0]))
        .ok_or_else(|| VantaError::new("`remove` value not found in array", 1, 1))?;
    out.remove(pos);
    Ok(Value::Array(out))
}

fn array_remove_at(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("remove_at", values, 1, 1)?;
    let index = as_nonneg_index("remove_at", &values[0])?;
    if index >= receiver.len() {
        return Err(VantaError::new(
            format!(
                "`remove_at` index {index} out of range for length {}",
                receiver.len()
            ),
            1,
            1,
        ));
    }
    let mut out = receiver.to_vec();
    out.remove(index);
    Ok(Value::Array(out))
}

fn array_reverse(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("reverse", values, 0, 0)?;
    let mut out = receiver.to_vec();
    out.reverse();
    Ok(Value::Array(out))
}

fn array_sort(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("sort", values, 0, 0)?;
    if receiver.is_empty() {
        return Ok(Value::Array(vec![]));
    }

    let mut kind: Option<SortKind> = None;
    for item in receiver {
        let item_kind = sort_kind(item)?;
        match kind {
            None => kind = Some(item_kind),
            Some(existing) => {
                kind = Some(merge_sort_kind(existing, item_kind)?);
            }
        }
    }

    let mut out = receiver.to_vec();
    match kind.unwrap() {
        SortKind::Int => {
            out.sort_by(|a, b| {
                let Value::Number(la) = a else { unreachable!() };
                let Value::Number(lb) = b else { unreachable!() };
                la.cmp(lb)
            });
        }
        SortKind::Float | SortKind::Number => {
            out.sort_by(|a, b| {
                let la = as_sort_f64(a);
                let lb = as_sort_f64(b);
                la.partial_cmp(&lb)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        SortKind::String => {
            out.sort_by(|a, b| {
                let Value::String(la) = a else { unreachable!() };
                let Value::String(lb) = b else { unreachable!() };
                la.cmp(lb)
            });
        }
    }
    Ok(Value::Array(out))
}

fn array_join(receiver: &[Value], values: &[Value]) -> Result<Value> {
    expect_arity("join", values, 1, 1)?;
    let sep = as_string("join", &values[0])?;
    let joined = receiver
        .iter()
        .map(Value::display)
        .collect::<Vec<_>>()
        .join(sep);
    Ok(Value::String(joined))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKind {
    Int,
    Float,
    Number,
    String,
}

fn sort_kind(value: &Value) -> Result<SortKind> {
    match value {
        Value::Number(_) => Ok(SortKind::Int),
        Value::Float(_) => Ok(SortKind::Float),
        Value::String(_) => Ok(SortKind::String),
        other => Err(VantaError::new(
            format!(
                "`sort` requires int, float, or string elements, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn merge_sort_kind(left: SortKind, right: SortKind) -> Result<SortKind> {
    use SortKind::*;
    match (left, right) {
        (Int, Int) => Ok(Int),
        (Float, Float) => Ok(Float),
        (String, String) => Ok(String),
        (Int, Float) | (Float, Int) | (Number, Int) | (Number, Float) | (Int, Number)
        | (Float, Number) | (Number, Number) => Ok(Number),
        _ => Err(VantaError::new(
            "`sort` cannot mix string and number elements",
            1,
            1,
        )),
    }
}

fn as_sort_f64(value: &Value) -> f64 {
    match value {
        Value::Number(n) => *n as f64,
        Value::Float(n) => *n,
        _ => unreachable!(),
    }
}

fn as_array<'a>(name: &str, value: &'a Value) -> Result<&'a [Value]> {
    match value {
        Value::Array(items) => Ok(items),
        other => Err(VantaError::new(
            format!("`{name}` expected array, got `{}`", other.type_name()),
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

fn as_nonneg_index(name: &str, value: &Value) -> Result<usize> {
    match value {
        Value::Number(n) if *n >= 0 => Ok(*n as usize),
        Value::Number(_) => Err(VantaError::new(
            format!("`{name}` index must be >= 0"),
            1,
            1,
        )),
        other => Err(VantaError::new(
            format!("`{name}` expected int, got `{}`", other.type_name()),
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
