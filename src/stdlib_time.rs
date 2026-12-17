//! Native `time` stdlib module.
//!
//! Import with:
//! ```vnt
//! import time from "time"
//! print(time.now())
//! print(time.format(time.now(), "%Y-%m-%d"))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::{PromiseRaw, Value};
use chrono::{Datelike, Local, NaiveDateTime, TimeZone, Timelike};
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const TIME_MODULE_KEY: &str = "vanta:stdlib:time";

pub const TIME_EXPORTS: &[&str] = &[
    "now",
    "time",
    "monotonic",
    "perf_counter",
    "sleep",
    "sleep_async",
    "format",
    "parse",
    "year",
    "month",
    "day",
    "hour",
    "minute",
    "second",
    "weekday",
    "yday",
    "local",
];

const DEFAULT_FMT: &str = "%Y-%m-%d %H:%M:%S";

pub fn time_export_set() -> HashSet<String> {
    TIME_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_time_function(name: &str) -> bool {
    TIME_EXPORTS.contains(&name)
}

fn mono_origin() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}

pub fn call_time(name: &str, values: &[Value]) -> Result<Value> {
    // Pin the monotonic origin on first use of any time API (including sleep).
    let _ = mono_origin();
    match name {
        "now" | "time" => {
            expect_arity(&format!("time.{name}"), values, 0, 0)?;
            Ok(Value::Float(unix_now()))
        }
        "monotonic" | "perf_counter" => {
            expect_arity(&format!("time.{name}"), values, 0, 0)?;
            Ok(Value::Float(monotonic_now()))
        }
        "sleep" => time_sleep(values),
        "sleep_async" => time_sleep_async(values),
        "format" => time_format(values),
        "parse" => time_parse(values),
        "year" => part_int(values, "year", |dt| dt.year() as i64),
        "month" => part_int(values, "month", |dt| dt.month() as i64),
        "day" => part_int(values, "day", |dt| dt.day() as i64),
        "hour" => part_int(values, "hour", |dt| dt.hour() as i64),
        "minute" => part_int(values, "minute", |dt| dt.minute() as i64),
        "second" => part_int(values, "second", |dt| dt.second() as i64),
        "weekday" => part_int(values, "weekday", |dt| {
            dt.weekday().num_days_from_monday() as i64
        }),
        "yday" => part_int(values, "yday", |dt| dt.ordinal() as i64),
        "local" => time_local(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `time`"),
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

fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn monotonic_now() -> f64 {
    mono_origin().elapsed().as_secs_f64()
}

fn datetime_from_ts(ts: f64) -> Result<chrono::DateTime<Local>> {
    if !ts.is_finite() {
        return Err(VantaError::new(
            "`time` timestamp must be finite",
            1,
            1,
        ));
    }
    let secs = ts.trunc() as i64;
    let nanos = ((ts.fract().abs()) * 1_000_000_000.0).round() as u32;
    let nanos = if ts.is_sign_negative() && nanos > 0 {
        // For negative fractional timestamps, chrono wants secs and nanos carefully;
        // keep it simple: use timestamp_nanos via millis.
        return Local
            .timestamp_millis_opt((ts * 1000.0).round() as i64)
            .single()
            .ok_or_else(|| VantaError::new("invalid timestamp", 1, 1));
    } else {
        nanos.min(999_999_999)
    };
    Local
        .timestamp_opt(secs, nanos)
        .single()
        .ok_or_else(|| VantaError::new("invalid timestamp", 1, 1))
}

fn optional_ts(name: &str, values: &[Value], index: usize) -> Result<f64> {
    if values.len() > index {
        as_f64(name, &values[index])
    } else {
        Ok(unix_now())
    }
}

fn time_sleep(values: &[Value]) -> Result<Value> {
    expect_arity("time.sleep", values, 1, 1)?;
    let secs = parse_sleep_secs("time.sleep", &values[0])?;
    if secs > 0.0 {
        thread::sleep(Duration::from_secs_f64(secs));
    }
    Ok(Value::Null)
}

fn time_sleep_async(values: &[Value]) -> Result<Value> {
    expect_arity("time.sleep_async", values, 1, 1)?;
    let secs = parse_sleep_secs("time.sleep_async", &values[0])?;
    Ok(spawn_sleep_promise(secs))
}

/// Spawn a sleep worker and return its promise (used by `gui.sleep` too).
pub fn spawn_sleep_promise(secs: f64) -> Value {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        if secs > 0.0 {
            thread::sleep(Duration::from_secs_f64(secs));
        }
        let _ = tx.send(Ok(PromiseRaw::Null));
    });
    Value::promise_from_receiver(rx)
}

fn parse_sleep_secs(name: &str, value: &Value) -> Result<f64> {
    let secs = as_f64(name, value)?;
    if secs < 0.0 {
        return Err(VantaError::new(
            format!("`{name}` expected seconds >= 0"),
            1,
            1,
        ));
    }
    if secs > (u64::MAX as f64) {
        return Err(VantaError::new(
            format!("`{name}` duration too large"),
            1,
            1,
        ));
    }
    Ok(secs)
}

fn time_format(values: &[Value]) -> Result<Value> {
    expect_arity("time.format", values, 0, 2)?;
    let (ts, fmt) = match values.len() {
        0 => (unix_now(), DEFAULT_FMT.to_string()),
        1 => match &values[0] {
            Value::String(s) => (unix_now(), s.clone()),
            other => (as_f64("time.format", other)?, DEFAULT_FMT.to_string()),
        },
        _ => (
            as_f64("time.format", &values[0])?,
            as_string("time.format", &values[1])?,
        ),
    };
    let dt = datetime_from_ts(ts)?;
    Ok(Value::String(dt.format(&fmt).to_string()))
}

fn time_parse(values: &[Value]) -> Result<Value> {
    expect_arity("time.parse", values, 1, 2)?;
    let s = as_string("time.parse", &values[0])?;
    let fmt = if values.len() == 2 {
        as_string("time.parse", &values[1])?
    } else {
        DEFAULT_FMT.to_string()
    };
    let naive = NaiveDateTime::parse_from_str(&s, &fmt).map_err(|e| {
        VantaError::new(
            format!("`time.parse` could not parse `{s}` with `{fmt}`: {e}"),
            1,
            1,
        )
    })?;
    let local = Local
        .from_local_datetime(&naive)
        .single()
        .ok_or_else(|| {
            VantaError::new(
                format!("`time.parse` ambiguous or invalid local datetime `{s}`"),
                1,
                1,
            )
        })?;
    Ok(Value::Float(local.timestamp() as f64 + f64::from(local.timestamp_subsec_nanos()) / 1e9))
}

fn part_int(
    values: &[Value],
    name: &str,
    f: impl FnOnce(chrono::DateTime<Local>) -> i64,
) -> Result<Value> {
    let full = format!("time.{name}");
    expect_arity(&full, values, 0, 1)?;
    let ts = optional_ts(&full, values, 0)?;
    let dt = datetime_from_ts(ts)?;
    Ok(Value::Number(f(dt)))
}

fn time_local(values: &[Value]) -> Result<Value> {
    expect_arity("time.local", values, 0, 1)?;
    let ts = optional_ts("time.local", values, 0)?;
    let dt = datetime_from_ts(ts)?;
    let mut fields = HashMap::new();
    fields.insert("year".into(), Value::Number(dt.year() as i64));
    fields.insert("month".into(), Value::Number(dt.month() as i64));
    fields.insert("day".into(), Value::Number(dt.day() as i64));
    fields.insert("hour".into(), Value::Number(dt.hour() as i64));
    fields.insert("minute".into(), Value::Number(dt.minute() as i64));
    fields.insert("second".into(), Value::Number(dt.second() as i64));
    fields.insert(
        "weekday".into(),
        Value::Number(dt.weekday().num_days_from_monday() as i64),
    );
    fields.insert("yday".into(), Value::Number(dt.ordinal() as i64));
    Ok(Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    })
}
