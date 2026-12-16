//! Native `csv` stdlib module.
//!
//! Import with:
//! ```vnt
//! import csv from "csv"
//! var rows = csv.parse("a,b\n1,2")
//! print(csv.stringify(rows))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use csv::{ReaderBuilder, WriterBuilder};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;

pub const CSV_MODULE_KEY: &str = "vanta:stdlib:csv";

pub const CSV_EXPORTS: &[&str] = &["parse", "stringify", "valid"];

pub fn csv_export_set() -> HashSet<String> {
    CSV_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_csv_function(name: &str) -> bool {
    CSV_EXPORTS.contains(&name)
}

pub fn call_csv(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "parse" => csv_parse(values),
        "stringify" => csv_stringify(values),
        "valid" => csv_valid(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `csv`"),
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

fn as_bool(name: &str, value: &Value) -> Result<bool> {
    match value {
        Value::Bool(b) => Ok(*b),
        other => Err(VantaError::new(
            format!("`{name}` expected `bool`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn read_rows(text: &str) -> Result<Vec<Vec<String>>> {
    let mut reader = ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(Cursor::new(text.as_bytes()));
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| {
            VantaError::new(format!("csv.parse: {e}"), 1, 1)
        })?;
        rows.push(record.iter().map(|s| s.to_string()).collect());
    }
    Ok(rows)
}

fn header_key(raw: &str, index: usize) -> String {
    if raw.is_empty() {
        format!("col_{index}")
    } else {
        raw.to_string()
    }
}

fn cell_to_string(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.display(),
    }
}

fn csv_parse(values: &[Value]) -> Result<Value> {
    expect_arity("csv.parse", values, 1, 2)?;
    let text = as_string("csv.parse", &values[0])?;
    let header = if values.len() == 2 {
        as_bool("csv.parse", &values[1])?
    } else {
        false
    };

    let rows = read_rows(&text)?;

    if !header {
        let out: Vec<Value> = rows
            .into_iter()
            .map(|row| {
                Value::Array(row.into_iter().map(Value::String).collect())
            })
            .collect();
        return Ok(Value::Array(out));
    }

    if rows.is_empty() {
        return Ok(Value::Array(vec![]));
    }

    let keys: Vec<String> = rows[0]
        .iter()
        .enumerate()
        .map(|(i, cell)| header_key(cell, i))
        .collect();

    let mut objects = Vec::new();
    for row in rows.into_iter().skip(1) {
        let mut fields = HashMap::new();
        for (i, key) in keys.iter().enumerate() {
            let cell = row.get(i).cloned().unwrap_or_default();
            fields.insert(key.clone(), Value::String(cell));
        }
        objects.push(Value::Object {
            fields,
            interface_name: None,
            blueprint_name: None,
        });
    }
    Ok(Value::Array(objects))
}

fn csv_stringify(values: &[Value]) -> Result<Value> {
    expect_arity("csv.stringify", values, 1, 1)?;
    let rows = match &values[0] {
        Value::Array(items) => items,
        other => {
            return Err(VantaError::new(
                format!(
                    "`csv.stringify` expected `array`, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
    };

    if rows.is_empty() {
        return Ok(Value::String(String::new()));
    }

    let mut writer = WriterBuilder::new()
        .flexible(true)
        .from_writer(Vec::<u8>::new());

    match &rows[0] {
        Value::Array(_) => {
            for (i, row) in rows.iter().enumerate() {
                let cells = match row {
                    Value::Array(items) => items,
                    other => {
                        return Err(VantaError::new(
                            format!(
                                "`csv.stringify` row {i} expected `array`, got `{}`",
                                other.type_name()
                            ),
                            1,
                            1,
                        ));
                    }
                };
                let record: Vec<String> = cells.iter().map(cell_to_string).collect();
                writer.write_record(&record).map_err(|e| {
                    VantaError::new(format!("csv.stringify: {e}"), 1, 1)
                })?;
            }
        }
        Value::Object { fields, .. } => {
            let mut keys: Vec<String> = fields.keys().cloned().collect();
            keys.sort();
            writer.write_record(&keys).map_err(|e| {
                VantaError::new(format!("csv.stringify: {e}"), 1, 1)
            })?;

            for (i, row) in rows.iter().enumerate() {
                let obj_fields = match row {
                    Value::Object { fields, .. } => fields,
                    other => {
                        return Err(VantaError::new(
                            format!(
                                "`csv.stringify` row {i} expected `object`, got `{}`",
                                other.type_name()
                            ),
                            1,
                            1,
                        ));
                    }
                };
                let record: Vec<String> = keys
                    .iter()
                    .map(|k| match obj_fields.get(k) {
                        Some(v) => cell_to_string(v),
                        None => String::new(),
                    })
                    .collect();
                writer.write_record(&record).map_err(|e| {
                    VantaError::new(format!("csv.stringify: {e}"), 1, 1)
                })?;
            }
        }
        other => {
            return Err(VantaError::new(
                format!(
                    "`csv.stringify` expected array of arrays or objects, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
    }

    let bytes = writer.into_inner().map_err(|e| {
        VantaError::new(format!("csv.stringify: {e}"), 1, 1)
    })?;
    let text = String::from_utf8(bytes).map_err(|e| {
        VantaError::new(format!("csv.stringify: {e}"), 1, 1)
    })?;
    Ok(Value::String(text))
}

fn csv_valid(values: &[Value]) -> Result<Value> {
    expect_arity("csv.valid", values, 1, 1)?;
    let text = as_string("csv.valid", &values[0])?;
    Ok(Value::Bool(read_rows(&text).is_ok()))
}
