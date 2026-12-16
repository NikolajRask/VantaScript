//! Native `test` stdlib module.
//!
//! Import with:
//! ```vnt
//! import test from "test"
//! test.assert(test.eq(1 + 1, 2))
//! var r = test.eq(actual, expected)
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::{values_equal, Value};
use std::collections::{HashMap, HashSet};

pub const TEST_MODULE_KEY: &str = "vanta:stdlib:test";

pub const TEST_EXPORTS: &[&str] = &[
    "eq",
    "neq",
    "is_true",
    "is_false",
    "is_null",
    "near",
    "contains",
    "type_is",
    "assert",
    "fail",
];

pub fn test_export_set() -> HashSet<String> {
    TEST_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_test_function(name: &str) -> bool {
    TEST_EXPORTS.contains(&name)
}

pub fn call_test(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "eq" => test_eq(values),
        "neq" => test_neq(values),
        "is_true" => test_is_true(values),
        "is_false" => test_is_false(values),
        "is_null" => test_is_null(values),
        "near" => test_near(values),
        "contains" => test_contains(values),
        "type_is" => test_type_is(values),
        "assert" => test_assert(values),
        "fail" => test_fail(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `test`"),
            1,
            1,
        )),
    }
}

fn test_eq(values: &[Value]) -> Result<Value> {
    expect_arity("test.eq", values, 2, 2)?;
    if values_equal(&values[0], &values[1]) {
        Ok(ok_result())
    } else {
        Ok(fail_result(format!(
            "expected {}, got {}",
            values[1].display(),
            values[0].display()
        )))
    }
}

fn test_neq(values: &[Value]) -> Result<Value> {
    expect_arity("test.neq", values, 2, 2)?;
    if !values_equal(&values[0], &values[1]) {
        Ok(ok_result())
    } else {
        Ok(fail_result(format!(
            "expected values to differ, both were {}",
            values[0].display()
        )))
    }
}

fn test_is_true(values: &[Value]) -> Result<Value> {
    expect_arity("test.is_true", values, 1, 1)?;
    if matches!(&values[0], Value::Bool(true)) {
        Ok(ok_result())
    } else {
        Ok(fail_result(format!(
            "expected True, got {}",
            values[0].display()
        )))
    }
}

fn test_is_false(values: &[Value]) -> Result<Value> {
    expect_arity("test.is_false", values, 1, 1)?;
    if matches!(&values[0], Value::Bool(false)) {
        Ok(ok_result())
    } else {
        Ok(fail_result(format!(
            "expected False, got {}",
            values[0].display()
        )))
    }
}

fn test_is_null(values: &[Value]) -> Result<Value> {
    expect_arity("test.is_null", values, 1, 1)?;
    if matches!(&values[0], Value::Null) {
        Ok(ok_result())
    } else {
        Ok(fail_result(format!(
            "expected null, got {}",
            values[0].display()
        )))
    }
}

fn test_near(values: &[Value]) -> Result<Value> {
    expect_arity("test.near", values, 3, 3)?;
    let actual = as_number("test.near", &values[0])?;
    let expected = as_number("test.near", &values[1])?;
    let tol = as_number("test.near", &values[2])?;
    if tol < 0.0 {
        return Err(VantaError::new(
            "`test.near` tolerance must be >= 0",
            1,
            1,
        ));
    }
    let diff = (actual - expected).abs();
    if diff <= tol {
        Ok(ok_result())
    } else {
        Ok(fail_result(format!(
            "expected {} ± {}, got {} (diff {})",
            values[1].display(),
            values[2].display(),
            values[0].display(),
            Value::Float(diff).display()
        )))
    }
}

fn test_contains(values: &[Value]) -> Result<Value> {
    expect_arity("test.contains", values, 2, 2)?;
    match &values[0] {
        Value::String(haystack) => {
            let needle = as_string("test.contains", &values[1])?;
            if haystack.contains(needle) {
                Ok(ok_result())
            } else {
                Ok(fail_result(format!(
                    "expected string to contain `{}`",
                    values[1].display()
                )))
            }
        }
        Value::Array(items) => {
            if items.iter().any(|item| values_equal(item, &values[1])) {
                Ok(ok_result())
            } else {
                Ok(fail_result(format!(
                    "expected array to contain {}",
                    values[1].display()
                )))
            }
        }
        other => Err(VantaError::new(
            format!(
                "`test.contains` expected string or array, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn test_type_is(values: &[Value]) -> Result<Value> {
    expect_arity("test.type_is", values, 2, 2)?;
    let expected = as_string("test.type_is", &values[1])?;
    let actual = values[0].type_name();
    if actual == expected {
        Ok(ok_result())
    } else {
        Ok(fail_result(format!(
            "expected type `{expected}`, got `{actual}`"
        )))
    }
}

fn test_assert(values: &[Value]) -> Result<Value> {
    expect_arity("test.assert", values, 1, 1)?;
    match &values[0] {
        Value::Bool(true) => Ok(Value::Null),
        Value::Bool(false) => Err(VantaError::new("assertion failed", 1, 1)),
        Value::Object { fields, .. } => {
            let ok = match fields.get("ok") {
                Some(Value::Bool(b)) => *b,
                Some(other) => {
                    return Err(VantaError::new(
                        format!(
                            "`test.assert` result.ok must be bool, got `{}`",
                            other.type_name()
                        ),
                        1,
                        1,
                    ));
                }
                None => {
                    return Err(VantaError::new(
                        "`test.assert` expected result object with `ok` field",
                        1,
                        1,
                    ));
                }
            };
            if ok {
                return Ok(Value::Null);
            }
            let message = match fields.get("message") {
                Some(Value::String(s)) if !s.is_empty() => s.clone(),
                Some(Value::String(_)) | None => "assertion failed".to_string(),
                Some(other) => other.display(),
            };
            Err(VantaError::new(format!("assertion failed: {message}"), 1, 1))
        }
        other => Err(VantaError::new(
            format!(
                "`test.assert` expected bool or result object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn test_fail(values: &[Value]) -> Result<Value> {
    expect_arity("test.fail", values, 1, 1)?;
    let message = as_string("test.fail", &values[0])?;
    Err(VantaError::new(
        format!("assertion failed: {message}"),
        1,
        1,
    ))
}

fn ok_result() -> Value {
    let mut fields = HashMap::new();
    fields.insert("ok".to_string(), Value::Bool(true));
    fields.insert("message".to_string(), Value::String(String::new()));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn fail_result(message: String) -> Value {
    let mut fields = HashMap::new();
    fields.insert("ok".to_string(), Value::Bool(false));
    fields.insert("message".to_string(), Value::String(message));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn as_number(name: &str, value: &Value) -> Result<f64> {
    match value {
        Value::Number(n) => Ok(*n as f64),
        Value::Float(n) => Ok(*n),
        other => Err(VantaError::new(
            format!("`{name}` expected number, got `{}`", other.type_name()),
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
