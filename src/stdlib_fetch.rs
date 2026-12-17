//! Native `fetch` stdlib module.
//!
//! Import with:
//! ```vnt
//! import fetch from "fetch"
//! var res = fetch.get("https://example.com")
//! print(res.status, res.body)
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::{PromiseRaw, Value};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

pub const FETCH_MODULE_KEY: &str = "vanta:stdlib:fetch";

pub const FETCH_EXPORTS: &[&str] = &[
    "get",
    "post",
    "put",
    "patch",
    "delete",
    "request",
    "get_async",
    "post_async",
    "put_async",
    "patch_async",
    "delete_async",
    "request_async",
];

const DEFAULT_TIMEOUT_SECS: f64 = 30.0;

/// Send-safe request description built on the interpreter thread.
#[derive(Debug, Clone)]
pub struct FetchSpec {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub timeout_secs: f64,
}

/// Send-safe HTTP response before conversion to `Value`.
#[derive(Debug, Clone)]
pub struct FetchRaw {
    pub status: i64,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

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
        "get_async" => verb_request_async("GET", values),
        "post_async" => verb_request_async("POST", values),
        "put_async" => verb_request_async("PUT", values),
        "patch_async" => verb_request_async("PATCH", values),
        "delete_async" => verb_request_async("DELETE", values),
        "request_async" => fetch_request_async(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `fetch`"),
            1,
            1,
        )),
    }
}

pub fn fetch_raw_to_value(raw: FetchRaw) -> Value {
    let ok = (200..300).contains(&raw.status);
    let mut header_fields = HashMap::new();
    for (name, value) in raw.headers {
        header_fields.insert(name, Value::String(value));
    }
    let mut fields = HashMap::new();
    fields.insert("status".into(), Value::Number(raw.status));
    fields.insert("ok".into(), Value::Bool(ok));
    fields.insert("url".into(), Value::String(raw.url));
    fields.insert(
        "headers".into(),
        Value::Object {
            fields: header_fields,
            interface_name: None,
            blueprint_name: None,
        },
    );
    fields.insert("body".into(), Value::String(raw.body));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn verb_request(method: &str, values: &[Value]) -> Result<Value> {
    let spec = parse_verb_spec(method, values)?;
    execute_to_value(spec)
}

fn verb_request_async(method: &str, values: &[Value]) -> Result<Value> {
    let spec = parse_verb_spec(method, values)?;
    Ok(spawn_fetch_promise(spec))
}

fn fetch_request(values: &[Value]) -> Result<Value> {
    let spec = parse_request_spec(values)?;
    execute_to_value(spec)
}

fn fetch_request_async(values: &[Value]) -> Result<Value> {
    let spec = parse_request_spec(values)?;
    Ok(spawn_fetch_promise(spec))
}

fn parse_verb_spec(method: &str, values: &[Value]) -> Result<FetchSpec> {
    expect_arity(&format!("fetch.{}", method.to_lowercase()), values, 1, 2)?;
    let url = as_string(&format!("fetch.{}", method.to_lowercase()), &values[0])?;
    let options = if values.len() == 2 {
        Some(as_object(&format!("fetch.{}", method.to_lowercase()), &values[1])?)
    } else {
        None
    };
    parse_spec(method, url, options)
}

fn parse_request_spec(values: &[Value]) -> Result<FetchSpec> {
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

    parse_spec(&method, url, options)
}

fn parse_spec(
    method: &str,
    url: &str,
    options: Option<&HashMap<String, Value>>,
) -> Result<FetchSpec> {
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
        Some(Value::String(s)) => Some(s.clone()),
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

    let mut headers = Vec::new();
    if let Some(map) = options.and_then(|o| o.get("headers")) {
        match map {
            Value::Object { fields, .. } => {
                for (key, value) in fields {
                    let header_val = match value {
                        Value::String(s) => s.clone(),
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
                    headers.push((key.clone(), header_val));
                }
            }
            other => {
                return Err(VantaError::new(
                    format!(
                        "`fetch` option `headers` expected object, got `{}`",
                        other.type_name()
                    ),
                    1,
                    1,
                ));
            }
        }
    }

    Ok(FetchSpec {
        method: method.to_string(),
        url: url.to_string(),
        headers,
        body,
        timeout_secs,
    })
}

fn execute_to_value(spec: FetchSpec) -> Result<Value> {
    match execute_spec(spec) {
        Ok(raw) => Ok(fetch_raw_to_value(raw)),
        Err(msg) => Err(VantaError::new(msg, 1, 1)),
    }
}

fn spawn_fetch_promise(spec: FetchSpec) -> Value {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = execute_spec(spec).map(PromiseRaw::Fetch);
        let _ = tx.send(result);
    });
    Value::promise_from_receiver(rx)
}

fn execute_spec(spec: FetchSpec) -> std::result::Result<FetchRaw, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs_f64(spec.timeout_secs))
        .build();

    let method_upper = spec.method.to_uppercase();
    let mut request = agent.request(&method_upper, &spec.url);
    for (key, value) in &spec.headers {
        request = request.set(key, value);
    }

    let response = match &spec.body {
        Some(b) => request.send_string(b),
        None => request.call(),
    };

    match response {
        Ok(resp) => response_to_raw(resp),
        Err(ureq::Error::Status(_, resp)) => response_to_raw(resp),
        Err(ureq::Error::Transport(err)) => Err(format!("`fetch` request failed: {err}")),
    }
}

fn response_to_raw(resp: ureq::Response) -> std::result::Result<FetchRaw, String> {
    let status = resp.status() as i64;
    let url = resp.get_url().to_string();

    let mut headers = Vec::new();
    for name in resp.headers_names() {
        if let Some(value) = resp.header(&name) {
            headers.push((name, value.to_string()));
        }
    }

    let mut bytes = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|err| format!("`fetch` could not read response body: {err}"))?;
    let body = String::from_utf8_lossy(&bytes).into_owned();

    Ok(FetchRaw {
        status,
        url,
        headers,
        body,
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
