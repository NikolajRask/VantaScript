//! Native `regex` stdlib module.
//!
//! Import with:
//! ```vnt
//! import regex from "regex"
//! print(regex.test("\\d+", "abc123"))
//! print(regex.find("(\\w+)", "hi there"))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use regex::{Captures, Regex};
use std::collections::{HashMap, HashSet};

pub const REGEX_MODULE_KEY: &str = "vanta:stdlib:regex";

pub const REGEX_EXPORTS: &[&str] = &[
    "test",
    "find",
    "findall",
    "finditer",
    "replace",
    "split",
    "escape",
];

pub fn regex_export_set() -> HashSet<String> {
    REGEX_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_regex_function(name: &str) -> bool {
    REGEX_EXPORTS.contains(&name)
}

pub fn call_regex(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "test" => regex_test(values),
        "find" => regex_find(values),
        "findall" => regex_findall(values),
        "finditer" => regex_finditer(values),
        "replace" => regex_replace(values),
        "split" => regex_split(values),
        "escape" => regex_escape(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `regex`"),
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

fn compile(fn_name: &str, pattern: &str) -> Result<Regex> {
    Regex::new(pattern).map_err(|e| {
        VantaError::new(format!("`{fn_name}` invalid pattern: {e}"), 1, 1)
    })
}

fn match_object(caps: &Captures<'_>) -> Value {
    let full = caps.get(0).expect("capture 0 always present on match");
    let mut groups = Vec::new();
    for i in 1..caps.len() {
        match caps.get(i) {
            Some(m) => groups.push(Value::String(m.as_str().to_string())),
            None => groups.push(Value::Null),
        }
    }

    let mut fields = HashMap::new();
    // Field is `matched` (not `match`) — `match` is a reserved keyword in VantaScript.
    fields.insert(
        "matched".to_string(),
        Value::String(full.as_str().to_string()),
    );
    fields.insert("start".to_string(), Value::Number(full.start() as i64));
    fields.insert("end".to_string(), Value::Number(full.end() as i64));
    fields.insert("groups".to_string(), Value::Array(groups));

    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn regex_test(values: &[Value]) -> Result<Value> {
    expect_arity("regex.test", values, 2, 2)?;
    let pattern = as_string("regex.test", &values[0])?;
    let text = as_string("regex.test", &values[1])?;
    let re = compile("regex.test", &pattern)?;
    Ok(Value::Bool(re.is_match(&text)))
}

fn regex_find(values: &[Value]) -> Result<Value> {
    expect_arity("regex.find", values, 2, 2)?;
    let pattern = as_string("regex.find", &values[0])?;
    let text = as_string("regex.find", &values[1])?;
    let re = compile("regex.find", &pattern)?;
    Ok(match re.captures(&text) {
        Some(caps) => match_object(&caps),
        None => Value::Null,
    })
}

fn regex_findall(values: &[Value]) -> Result<Value> {
    expect_arity("regex.findall", values, 2, 2)?;
    let pattern = as_string("regex.findall", &values[0])?;
    let text = as_string("regex.findall", &values[1])?;
    let re = compile("regex.findall", &pattern)?;
    let matches: Vec<Value> = re
        .find_iter(&text)
        .map(|m| Value::String(m.as_str().to_string()))
        .collect();
    Ok(Value::Array(matches))
}

fn regex_finditer(values: &[Value]) -> Result<Value> {
    expect_arity("regex.finditer", values, 2, 2)?;
    let pattern = as_string("regex.finditer", &values[0])?;
    let text = as_string("regex.finditer", &values[1])?;
    let re = compile("regex.finditer", &pattern)?;
    let matches: Vec<Value> = re
        .captures_iter(&text)
        .map(|caps| match_object(&caps))
        .collect();
    Ok(Value::Array(matches))
}

fn regex_replace(values: &[Value]) -> Result<Value> {
    expect_arity("regex.replace", values, 3, 4)?;
    let pattern = as_string("regex.replace", &values[0])?;
    let text = as_string("regex.replace", &values[1])?;
    let repl = as_string("regex.replace", &values[2])?;
    let re = compile("regex.replace", &pattern)?;

    let result = if values.len() == 4 {
        let count = as_i64("regex.replace", &values[3])?;
        if count <= 0 {
            re.replace_all(&text, repl.as_str()).into_owned()
        } else {
            re.replacen(&text, count as usize, repl.as_str())
                .into_owned()
        }
    } else {
        re.replace_all(&text, repl.as_str()).into_owned()
    };
    Ok(Value::String(result))
}

fn regex_split(values: &[Value]) -> Result<Value> {
    expect_arity("regex.split", values, 2, 3)?;
    let pattern = as_string("regex.split", &values[0])?;
    let text = as_string("regex.split", &values[1])?;
    let re = compile("regex.split", &pattern)?;

    let parts: Vec<Value> = if values.len() == 3 {
        let maxsplit = as_i64("regex.split", &values[2])?;
        if maxsplit <= 0 {
            re.split(&text)
                .map(|s| Value::String(s.to_string()))
                .collect()
        } else {
            // `splitn(n)` yields at most n parts → at most (n-1) splits.
            re.splitn(&text, (maxsplit as usize).saturating_add(1))
                .map(|s| Value::String(s.to_string()))
                .collect()
        }
    } else {
        re.split(&text)
            .map(|s| Value::String(s.to_string()))
            .collect()
    };
    Ok(Value::Array(parts))
}

fn regex_escape(values: &[Value]) -> Result<Value> {
    expect_arity("regex.escape", values, 1, 1)?;
    let text = as_string("regex.escape", &values[0])?;
    Ok(Value::String(regex::escape(&text)))
}
