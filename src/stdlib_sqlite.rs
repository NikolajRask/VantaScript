//! Native `sqlite` stdlib module.
//!
//! Import with:
//! ```vnt
//! import sqlite from "sqlite"
//! var db = sqlite.open(":memory:")
//! sqlite.execute(db, "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)")
//! sqlite.execute(db, "INSERT INTO users (name) VALUES (?)", ["Ada"])
//! var rows = sqlite.query(db, "SELECT * FROM users")
//! sqlite.close(db)
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use rusqlite::{params_from_iter, types::ValueRef, Connection};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

pub const SQLITE_MODULE_KEY: &str = "vanta:stdlib:sqlite";

pub const SQLITE_EXPORTS: &[&str] = &[
    "open",
    "close",
    "execute",
    "execute_script",
    "query",
    "query_one",
    "last_insert_rowid",
    "changes",
    "begin",
    "commit",
    "rollback",
];

pub fn sqlite_export_set() -> HashSet<String> {
    SQLITE_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_sqlite_function(name: &str) -> bool {
    SQLITE_EXPORTS.contains(&name)
}

pub fn call_sqlite(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "open" => sqlite_open(values),
        "close" => sqlite_close(values),
        "execute" => sqlite_execute(values),
        "execute_script" => sqlite_execute_script(values),
        "query" => sqlite_query(values),
        "query_one" => sqlite_query_one(values),
        "last_insert_rowid" => sqlite_last_insert_rowid(values),
        "changes" => sqlite_changes(values),
        "begin" => sqlite_begin(values),
        "commit" => sqlite_commit(values),
        "rollback" => sqlite_rollback(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `sqlite`"),
            1,
            1,
        )),
    }
}

// ─── Registry ────────────────────────────────────────────────────────────────

struct SqliteRegistry {
    next_id: i64,
    connections: HashMap<i64, Connection>,
}

impl SqliteRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            connections: HashMap::new(),
        }
    }
}

thread_local! {
    static REGISTRY: RefCell<SqliteRegistry> = RefCell::new(SqliteRegistry::new());
}

fn with_registry<F, T>(f: F) -> T
where
    F: FnOnce(&mut SqliteRegistry) -> T,
{
    REGISTRY.with(|reg| f(&mut reg.borrow_mut()))
}

fn db_handle(id: i64) -> Value {
    let mut fields = HashMap::new();
    fields.insert("id".into(), Value::Number(id));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn as_db_id(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Object { fields, .. } => match fields.get("id") {
            Some(Value::Number(n)) => Ok(*n),
            Some(other) => Err(VantaError::new(
                format!(
                    "`{name}` db handle field `id` expected int, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
            None => Err(VantaError::new(
                format!("`{name}` expected db handle with `id` field"),
                1,
                1,
            )),
        },
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected db handle object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn with_connection<F, T>(name: &str, id: i64, f: F) -> Result<T>
where
    F: FnOnce(&Connection) -> Result<T>,
{
    with_registry(|reg| {
        let conn = reg.connections.get(&id).ok_or_else(|| {
            VantaError::new(format!("`{name}`: unknown db id `{id}`"), 1, 1)
        })?;
        f(conn)
    })
}

fn sql_err(name: &str, err: rusqlite::Error) -> VantaError {
    VantaError::new(format!("`{name}`: {err}"), 1, 1)
}

// ─── API ─────────────────────────────────────────────────────────────────────

fn sqlite_open(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.open", values, 1, 1)?;
    let path = as_string("sqlite.open", &values[0])?;
    let conn = if path == ":memory:" {
        Connection::open_in_memory().map_err(|e| sql_err("sqlite.open", e))?
    } else {
        Connection::open(path).map_err(|e| sql_err("sqlite.open", e))?
    };

    let id = with_registry(|reg| {
        let id = reg.next_id;
        reg.next_id += 1;
        reg.connections.insert(id, conn);
        id
    });
    Ok(db_handle(id))
}

fn sqlite_close(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.close", values, 1, 1)?;
    let id = as_db_id("sqlite.close", &values[0])?;
    with_registry(|reg| {
        if reg.connections.remove(&id).is_some() {
            Ok(Value::Null)
        } else {
            Err(VantaError::new(
                format!("`sqlite`: unknown db id `{id}`"),
                1,
                1,
            ))
        }
    })
}

fn sqlite_execute(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.execute", values, 2, 3)?;
    let id = as_db_id("sqlite.execute", &values[0])?;
    let sql = as_string("sqlite.execute", &values[1])?.to_string();
    let params = if values.len() == 3 {
        as_params("sqlite.execute", &values[2])?
    } else {
        Vec::new()
    };

    with_connection("sqlite.execute", id, |conn| {
        conn.execute(&sql, params_from_iter(params.iter()))
            .map_err(|e| sql_err("sqlite.execute", e))?;
        Ok(execute_result(conn))
    })
}

fn sqlite_execute_script(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.execute_script", values, 2, 2)?;
    let id = as_db_id("sqlite.execute_script", &values[0])?;
    let sql = as_string("sqlite.execute_script", &values[1])?.to_string();

    with_connection("sqlite.execute_script", id, |conn| {
        conn.execute_batch(&sql)
            .map_err(|e| sql_err("sqlite.execute_script", e))?;
        Ok(Value::Null)
    })
}

fn sqlite_query(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.query", values, 2, 3)?;
    let id = as_db_id("sqlite.query", &values[0])?;
    let sql = as_string("sqlite.query", &values[1])?.to_string();
    let params = if values.len() == 3 {
        as_params("sqlite.query", &values[2])?
    } else {
        Vec::new()
    };

    with_connection("sqlite.query", id, |conn| {
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| sql_err("sqlite.query", e))?;
        let column_names: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
        let mut rows = stmt
            .query(params_from_iter(params.iter()))
            .map_err(|e| sql_err("sqlite.query", e))?;

        let mut results = Vec::new();
        while let Some(row) = rows.next().map_err(|e| sql_err("sqlite.query", e))? {
            results.push(row_to_object(row, &column_names, "sqlite.query")?);
        }
        Ok(Value::Array(results))
    })
}

fn sqlite_query_one(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.query_one", values, 2, 3)?;
    let id = as_db_id("sqlite.query_one", &values[0])?;
    let sql = as_string("sqlite.query_one", &values[1])?.to_string();
    let params = if values.len() == 3 {
        as_params("sqlite.query_one", &values[2])?
    } else {
        Vec::new()
    };

    with_connection("sqlite.query_one", id, |conn| {
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| sql_err("sqlite.query_one", e))?;
        let column_names: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
        let mut rows = stmt
            .query(params_from_iter(params.iter()))
            .map_err(|e| sql_err("sqlite.query_one", e))?;

        match rows.next().map_err(|e| sql_err("sqlite.query_one", e))? {
            Some(row) => Ok(row_to_object(row, &column_names, "sqlite.query_one")?),
            None => Ok(Value::Null),
        }
    })
}

fn sqlite_last_insert_rowid(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.last_insert_rowid", values, 1, 1)?;
    let id = as_db_id("sqlite.last_insert_rowid", &values[0])?;
    with_connection("sqlite.last_insert_rowid", id, |conn| {
        Ok(Value::Number(conn.last_insert_rowid()))
    })
}

fn sqlite_changes(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.changes", values, 1, 1)?;
    let id = as_db_id("sqlite.changes", &values[0])?;
    with_connection("sqlite.changes", id, |conn| {
        Ok(Value::Number(conn.changes() as i64))
    })
}

fn sqlite_begin(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.begin", values, 1, 1)?;
    let id = as_db_id("sqlite.begin", &values[0])?;
    with_connection("sqlite.begin", id, |conn| {
        conn.execute_batch("BEGIN")
            .map_err(|e| sql_err("sqlite.begin", e))?;
        Ok(Value::Null)
    })
}

fn sqlite_commit(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.commit", values, 1, 1)?;
    let id = as_db_id("sqlite.commit", &values[0])?;
    with_connection("sqlite.commit", id, |conn| {
        conn.execute_batch("COMMIT")
            .map_err(|e| sql_err("sqlite.commit", e))?;
        Ok(Value::Null)
    })
}

fn sqlite_rollback(values: &[Value]) -> Result<Value> {
    expect_arity("sqlite.rollback", values, 1, 1)?;
    let id = as_db_id("sqlite.rollback", &values[0])?;
    with_connection("sqlite.rollback", id, |conn| {
        conn.execute_batch("ROLLBACK")
            .map_err(|e| sql_err("sqlite.rollback", e))?;
        Ok(Value::Null)
    })
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

fn execute_result(conn: &Connection) -> Value {
    let mut fields = HashMap::new();
    fields.insert(
        "changes".into(),
        Value::Number(conn.changes() as i64),
    );
    fields.insert(
        "last_insert_rowid".into(),
        Value::Number(conn.last_insert_rowid()),
    );
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn row_to_object(
    row: &rusqlite::Row<'_>,
    column_names: &[String],
    name: &str,
) -> Result<Value> {
    let mut fields = HashMap::new();
    for (i, col) in column_names.iter().enumerate() {
        let value = match row.get_ref(i).map_err(|e| sql_err(name, e))? {
            ValueRef::Null => Value::Null,
            ValueRef::Integer(n) => Value::Number(n),
            ValueRef::Real(f) => Value::Float(f),
            ValueRef::Text(bytes) => {
                let s = std::str::from_utf8(bytes).map_err(|e| {
                    VantaError::new(format!("`{name}`: invalid UTF-8 text: {e}"), 1, 1)
                })?;
                Value::String(s.to_string())
            }
            ValueRef::Blob(bytes) => {
                let s = std::str::from_utf8(bytes).map_err(|_| {
                    VantaError::new(
                        format!(
                            "`{name}`: BLOB column `{col}` is not valid UTF-8; encode as text"
                        ),
                        1,
                        1,
                    )
                })?;
                Value::String(s.to_string())
            }
        };
        fields.insert(col.clone(), value);
    }
    Ok(Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    })
}

fn as_params(name: &str, value: &Value) -> Result<Vec<rusqlite::types::Value>> {
    match value {
        Value::Array(items) => {
            let mut params = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                params.push(value_to_sql(name, i, item)?);
            }
            Ok(params)
        }
        other => Err(VantaError::new(
            format!("`{name}` expected params array, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn value_to_sql(
    name: &str,
    index: usize,
    value: &Value,
) -> Result<rusqlite::types::Value> {
    match value {
        Value::Null => Ok(rusqlite::types::Value::Null),
        Value::Number(n) => Ok(rusqlite::types::Value::Integer(*n)),
        Value::Float(f) => Ok(rusqlite::types::Value::Real(*f)),
        Value::String(s) => Ok(rusqlite::types::Value::Text(s.clone())),
        Value::Bool(b) => Ok(rusqlite::types::Value::Integer(if *b { 1 } else { 0 })),
        other => Err(VantaError::new(
            format!(
                "`{name}` param[{index}] expected null, int, float, string, or bool, got `{}`",
                other.type_name()
            ),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_execute_query_roundtrip() {
        let db = sqlite_open(&[Value::String(":memory:".into())]).unwrap();
        sqlite_execute(&[
            db.clone(),
            Value::String(
                "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, age INTEGER)".into(),
            ),
        ])
        .unwrap();

        let insert = sqlite_execute(&[
            db.clone(),
            Value::String("INSERT INTO users (name, age) VALUES (?, ?)".into()),
            Value::Array(vec![Value::String("Ada".into()), Value::Number(36)]),
        ])
        .unwrap();
        match &insert {
            Value::Object { fields, .. } => {
                assert_eq!(fields.get("changes"), Some(&Value::Number(1)));
                assert_eq!(fields.get("last_insert_rowid"), Some(&Value::Number(1)));
            }
            other => panic!("expected object, got {other:?}"),
        }

        let rows = sqlite_query(&[
            db.clone(),
            Value::String("SELECT name, age FROM users WHERE id = ?".into()),
            Value::Array(vec![Value::Number(1)]),
        ])
        .unwrap();
        match rows {
            Value::Array(items) => {
                assert_eq!(items.len(), 1);
                match &items[0] {
                    Value::Object { fields, .. } => {
                        assert_eq!(fields.get("name"), Some(&Value::String("Ada".into())));
                        assert_eq!(fields.get("age"), Some(&Value::Number(36)));
                    }
                    other => panic!("expected row object, got {other:?}"),
                }
            }
            other => panic!("expected array, got {other:?}"),
        }

        let one = sqlite_query_one(&[
            db.clone(),
            Value::String("SELECT name FROM users WHERE name = ?".into()),
            Value::Array(vec![Value::String("missing".into())]),
        ])
        .unwrap();
        assert!(matches!(one, Value::Null));

        sqlite_close(&[db]).unwrap();
    }

    #[test]
    fn transaction_rollback() {
        let db = sqlite_open(&[Value::String(":memory:".into())]).unwrap();
        sqlite_execute_script(&[
            db.clone(),
            Value::String("CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT); INSERT INTO t (v) VALUES ('a');".into()),
        ])
        .unwrap();

        sqlite_begin(&[db.clone()]).unwrap();
        sqlite_execute(&[
            db.clone(),
            Value::String("INSERT INTO t (v) VALUES ('b')".into()),
        ])
        .unwrap();
        sqlite_rollback(&[db.clone()]).unwrap();

        let rows = sqlite_query(&[
            db.clone(),
            Value::String("SELECT v FROM t ORDER BY id".into()),
        ])
        .unwrap();
        match rows {
            Value::Array(items) => {
                assert_eq!(items.len(), 1);
                match &items[0] {
                    Value::Object { fields, .. } => {
                        assert_eq!(fields.get("v"), Some(&Value::String("a".into())));
                    }
                    other => panic!("expected row object, got {other:?}"),
                }
            }
            other => panic!("expected array, got {other:?}"),
        }

        sqlite_close(&[db]).unwrap();
    }
}
