//! Native `fetch` stdlib module.
//!
//! Import with:
//! ```vnt
//! import fetch from "fetch"
//! var res = fetch.get("https://example.com")
//! print(res.status, res.body)
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::time::Duration;

pub const FETCH_MODULE_KEY: &str = "vanta:stdlib:fetch";

pub const FETCH_EXPORTS: &[&str] = &["get", "post", "put", "patch", "delete", "request"];

const DEFAULT_TIMEOUT_SECS: f64 = 30.0;

pub fn fetch_export_set() -> HashSet<String> {
    FETCH_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_fetch_function(name: &str) -> bool {
    FETCH_EXPORTS.contains(&name)
}

pub fn call_fetch(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "get" => verb_request("GET", values),
        "post" => verb_request("POST", values),
        "put" => verb_request("PUT", values),
        "patch" => verb_request("PATCH", values),
        "delete" => verb_request("DELETE", values),
        "request" => fetch_request(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `fetch`"),
            1,
            1,
        )),
    }
}

fn verb_request(method: &str, values: &[Value]) -> Result<Value> {
    expect_arity(&format!("fetch.{}", method.to_lowercase()), values, 1, 2)?;
    let url = as_string(&format!("fetch.{}", method.to_lowercase()), &values[0])?;
    let options = if values.len() == 2 {
        Some(as_object(&format!("fetch.{}", method.to_lowercase()), &values[1])?)
    } else {
        None
    };
    do_request(method, url, options)
}

fn fetch_request(values: &[Value]) -> Result<Value> {
    expect_arity("fetch.request", values, 1, 2)?;
    let url = as_string("fetch.request", &values[0])?;
    let options = if values.len() == 2 {
        Some(as_object("fetch.request", &values[1])?)
    } else {
        None
    };

    let method = match options.and_then(|o| o.get("method")) {
        Some(Value::String(s)) => s.clone(),
        Some(other) => {
            return Err(VantaError::new(
                format!(
                    "`fetch.request` option `method` expected string, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
        None => "GET".to_string(),
    };

    do_request(&method, url, options)
}

fn do_request(method: &str, url: &str, options: Option<&HashMap<String, Value>>) -> Result<Value> {
    let timeout_secs = match options.and_then(|o| o.get("timeout")) {
        Some(v) => as_f64("fetch timeout", v)?,
        None => DEFAULT_TIMEOUT_SECS,
    };
    if !(timeout_secs.is_finite() && timeout_secs > 0.0) {
        return Err(VantaError::new(
            "`fetch` option `timeout` must be a positive number",
            1,
            1,
        ));
    }

    let body = match options.and_then(|o| o.get("body")) {
        Some(Value::String(s)) => Some(s.as_str()),
        Some(other) => {
            return Err(VantaError::new(
                format!(
                    "`fetch` option `body` expected string, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
        None => None,
    };

    let headers = match options.and_then(|o| o.get("headers")) {
        Some(Value::Object { fields, .. }) => Some(fields),
        Some(other) => {
            return Err(VantaError::new(
                format!(
                    "`fetch` option `headers` expected object, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
        None => None,
    };

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs_f64(timeout_secs))
        .build();

    let method_upper = method.to_uppercase();
    let mut request = agent.request(&method_upper, url);

    if let Some(map) = headers {
        for (key, value) in map {
            let header_val = match value {
                Value::String(s) => s.as_str(),
                other => {
                    return Err(VantaError::new(
                        format!(
                            "`fetch` header `{key}` expected string, got `{}`",
                            other.type_name()
                        ),
                        1,
                        1,
                    ));
                }
            };
            request = request.set(key, header_val);
        }
    }

    let response = match body {
        Some(b) => request.send_string(b),
        None => request.call(),
    };

    match response {
        Ok(resp) => response_to_value(resp),
        Err(ureq::Error::Status(_, resp)) => response_to_value(resp),
        Err(ureq::Error::Transport(err)) => Err(VantaError::new(
            format!("`fetch` request failed: {err}"),
            1,
            1,
        )),
    }
}

fn response_to_value(resp: ureq::Response) -> Result<Value> {
    let status = resp.status() as i64;
    let ok = (200..300).contains(&status);
    let url = resp.get_url().to_string();

    let mut header_fields = HashMap::new();
    for name in resp.headers_names() {
        if let Some(value) = resp.header(&name) {
            header_fields.insert(name, Value::String(value.to_string()));
        }
    }

    let mut bytes = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|err| {
            VantaError::new(
                format!("`fetch` could not read response body: {err}"),
                1,
                1,
            )
        })?;
    let body = String::from_utf8_lossy(&bytes).into_owned();

    let mut fields = HashMap::new();
    fields.insert("status".into(), Value::Number(status));
    fields.insert("ok".into(), Value::Bool(ok));
    fields.insert("url".into(), Value::String(url));
    fields.insert(
        "headers".into(),
        Value::Object {
            fields: header_fields,
            interface_name: None,
            blueprint_name: None,
        },
    );
    fields.insert("body".into(), Value::String(body));

    Ok(Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    })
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

fn as_object<'a>(name: &str, value: &'a Value) -> Result<&'a HashMap<String, Value>> {
    match value {
        Value::Object { fields, .. } => Ok(fields),
        other => Err(VantaError::new(
            format!("`{name}` expected object, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn as_f64(name: &str, value: &Value) -> Result<f64> {
    match value {
        Value::Number(n) => Ok(*n as f64),
        Value::Float(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected `int` or `float`, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}
