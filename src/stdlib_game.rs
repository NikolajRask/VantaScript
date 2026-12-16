//! Native `game` stdlib module — toolkit helpers for grid and free-form 2D games.
//!
//! Import with:
//! ```vnt
//! import game from "game"
//! var clock = game.clock()
//! var input = game.input(win)
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

pub const GAME_MODULE_KEY: &str = "vanta:stdlib:game";

pub const GAME_EXPORTS: &[&str] = &[
    // Timing
    "clock",
    "dt",
    "elapsed",
    "reset_clock",
    "format_time",
    // Input edges
    "input",
    "key_pressed",
    "key_released",
    // Grid
    "cell_index",
    "cell_col",
    "cell_row",
    "on_board",
    "neighbors",
    "neighbors4",
    "hit_cell",
    "fill",
    // Free-form 2D
    "point_in_rect",
    "rects_overlap",
    "circles_overlap",
    "lerp",
    "normalize",
    "move_toward",
];

pub fn game_export_set() -> HashSet<String> {
    GAME_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_game_function(name: &str) -> bool {
    GAME_EXPORTS.contains(&name)
}

pub fn call_game(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "clock" => game_clock(values),
        "dt" => game_dt(values),
        "elapsed" => game_elapsed(values),
        "reset_clock" => game_reset_clock(values),
        "format_time" => game_format_time(values),
        "input" => game_input(values),
        "key_pressed" => game_key_pressed(values),
        "key_released" => game_key_released(values),
        "cell_index" => game_cell_index(values),
        "cell_col" => game_cell_col(values),
        "cell_row" => game_cell_row(values),
        "on_board" => game_on_board(values),
        "neighbors" => game_neighbors(values, true),
        "neighbors4" => game_neighbors(values, false),
        "hit_cell" => game_hit_cell(values),
        "fill" => game_fill(values),
        "point_in_rect" => game_point_in_rect(values),
        "rects_overlap" => game_rects_overlap(values),
        "circles_overlap" => game_circles_overlap(values),
        "lerp" => game_lerp(values),
        "normalize" => game_normalize(values),
        "move_toward" => game_move_toward(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `game`"),
            1,
            1,
        )),
    }
}

// ─── Registries ──────────────────────────────────────────────────────────────

struct ClockState {
    created: Instant,
    last_dt: Option<Instant>,
}

struct WindowInputState {
    prev_left: bool,
    prev_right: bool,
    prev_keys: HashMap<String, bool>,
    initialized: bool,
}

impl Default for WindowInputState {
    fn default() -> Self {
        Self {
            prev_left: false,
            prev_right: false,
            prev_keys: HashMap::new(),
            initialized: false,
        }
    }
}

struct GameRegistry {
    next_clock_id: i64,
    clocks: HashMap<i64, ClockState>,
    windows: HashMap<i64, WindowInputState>,
}

impl GameRegistry {
    fn new() -> Self {
        Self {
            next_clock_id: 1,
            clocks: HashMap::new(),
            windows: HashMap::new(),
        }
    }
}

thread_local! {
    static REGISTRY: RefCell<GameRegistry> = RefCell::new(GameRegistry::new());
}

fn with_registry<F, R>(f: F) -> R
where
    F: FnOnce(&mut GameRegistry) -> R,
{
    REGISTRY.with(|reg| f(&mut reg.borrow_mut()))
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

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

fn as_i64(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Float(n) => Ok(*n as i64),
        other => Err(VantaError::new(
            format!("`{name}` expected number, got `{}`", other.type_name()),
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

fn as_handle_id(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Object { fields, .. } => match fields.get("id") {
            Some(Value::Number(n)) => Ok(*n),
            Some(other) => Err(VantaError::new(
                format!(
                    "`{name}` handle field `id` expected int, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
            None => Err(VantaError::new(
                format!("`{name}` expected handle with `id` field"),
                1,
                1,
            )),
        },
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected handle object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn object_fields(pairs: &[(&str, Value)]) -> Value {
    let mut fields = HashMap::new();
    for (k, v) in pairs {
        fields.insert((*k).to_string(), v.clone());
    }
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn handle_obj(id: i64) -> Value {
    object_fields(&[("id", Value::Number(id))])
}

fn field_bool(fields: &HashMap<String, Value>, key: &str) -> bool {
    matches!(fields.get(key), Some(Value::Bool(true)))
}

fn field_i64(fields: &HashMap<String, Value>, key: &str) -> i64 {
    match fields.get(key) {
        Some(Value::Number(n)) => *n,
        Some(Value::Float(n)) => *n as i64,
        _ => 0,
    }
}

// ─── Timing ──────────────────────────────────────────────────────────────────

fn game_clock(values: &[Value]) -> Result<Value> {
    expect_arity("game.clock", values, 0, 0)?;
    let id = with_registry(|reg| {
        let id = reg.next_clock_id;
        reg.next_clock_id += 1;
        let now = Instant::now();
        reg.clocks.insert(
            id,
            ClockState {
                created: now,
                last_dt: None,
            },
        );
        id
    });
    Ok(handle_obj(id))
}

fn game_dt(values: &[Value]) -> Result<Value> {
    expect_arity("game.dt", values, 1, 1)?;
    let id = as_handle_id("game.dt", &values[0])?;
    with_registry(|reg| {
        let clock = reg.clocks.get_mut(&id).ok_or_else(|| {
            VantaError::new(format!("game.dt: unknown clock id `{id}`"), 1, 1)
        })?;
        let now = Instant::now();
        let dt = match clock.last_dt {
            Some(prev) => now.duration_since(prev).as_secs_f64(),
            None => 0.0,
        };
        clock.last_dt = Some(now);
        Ok(Value::Float(dt))
    })
}

fn game_elapsed(values: &[Value]) -> Result<Value> {
    expect_arity("game.elapsed", values, 1, 1)?;
    let id = as_handle_id("game.elapsed", &values[0])?;
    with_registry(|reg| {
        let clock = reg.clocks.get(&id).ok_or_else(|| {
            VantaError::new(format!("game.elapsed: unknown clock id `{id}`"), 1, 1)
        })?;
        Ok(Value::Float(clock.created.elapsed().as_secs_f64()))
    })
}

fn game_reset_clock(values: &[Value]) -> Result<Value> {
    expect_arity("game.reset_clock", values, 1, 1)?;
    let id = as_handle_id("game.reset_clock", &values[0])?;
    with_registry(|reg| {
        let clock = reg.clocks.get_mut(&id).ok_or_else(|| {
            VantaError::new(
                format!("game.reset_clock: unknown clock id `{id}`"),
                1,
                1,
            )
        })?;
        let now = Instant::now();
        clock.created = now;
        clock.last_dt = None;
        Ok(Value::Null)
    })
}

fn game_format_time(values: &[Value]) -> Result<Value> {
    expect_arity("game.format_time", values, 1, 1)?;
    let mut secs = as_f64("game.format_time", &values[0])?.floor() as i64;
    if secs < 0 {
        secs = 0;
    }
    let m = secs / 60;
    let s = secs % 60;
    Ok(Value::String(format!("{m:02}:{s:02}")))
}

// ─── Input ───────────────────────────────────────────────────────────────────

fn game_input(values: &[Value]) -> Result<Value> {
    expect_arity("game.input", values, 1, 1)?;
    let win_id = as_handle_id("game.input", &values[0])?;
    let mouse = crate::stdlib_gui::call_gui("mouse", values)?;
    let Value::Object { fields, .. } = mouse else {
        return Err(VantaError::new(
            "game.input: gui.mouse did not return an object",
            1,
            1,
        ));
    };

    let left = field_bool(&fields, "left");
    let right = field_bool(&fields, "right");
    let x = field_i64(&fields, "x");
    let y = field_i64(&fields, "y");

    let (left_pressed, left_released, right_pressed, right_released) = with_registry(|reg| {
        let state = reg.windows.entry(win_id).or_default();
        let (lp, lr, rp, rr) = if !state.initialized {
            // First sample: no edges (avoids a false press if button already down).
            state.initialized = true;
            (false, false, false, false)
        } else {
            (
                left && !state.prev_left,
                !left && state.prev_left,
                right && !state.prev_right,
                !right && state.prev_right,
            )
        };
        state.prev_left = left;
        state.prev_right = right;
        (lp, lr, rp, rr)
    });

    Ok(object_fields(&[
        ("x", Value::Number(x)),
        ("y", Value::Number(y)),
        ("left", Value::Bool(left)),
        ("right", Value::Bool(right)),
        ("left_pressed", Value::Bool(left_pressed)),
        ("left_released", Value::Bool(left_released)),
        ("right_pressed", Value::Bool(right_pressed)),
        ("right_released", Value::Bool(right_released)),
    ]))
}

fn game_key_edge(values: &[Value], pressed: bool) -> Result<Value> {
    let fname = if pressed {
        "game.key_pressed"
    } else {
        "game.key_released"
    };
    expect_arity(fname, values, 2, 2)?;
    let win_id = as_handle_id(fname, &values[0])?;
    let name = as_string(fname, &values[1])?.to_string();

    let down = match crate::stdlib_gui::call_gui("key_down", values)? {
        Value::Bool(b) => b,
        other => {
            return Err(VantaError::new(
                format!("`{fname}`: gui.key_down returned `{}`", other.type_name()),
                1,
                1,
            ));
        }
    };

    let edge = with_registry(|reg| {
        let state = reg.windows.entry(win_id).or_default();
        let prev = state.prev_keys.get(&name).copied().unwrap_or(false);
        let result = if pressed {
            down && !prev
        } else {
            !down && prev
        };
        state.prev_keys.insert(name, down);
        result
    });

    Ok(Value::Bool(edge))
}

fn game_key_pressed(values: &[Value]) -> Result<Value> {
    game_key_edge(values, true)
}

fn game_key_released(values: &[Value]) -> Result<Value> {
    game_key_edge(values, false)
}

// ─── Grid ────────────────────────────────────────────────────────────────────

fn game_cell_index(values: &[Value]) -> Result<Value> {
    expect_arity("game.cell_index", values, 3, 3)?;
    let cols = as_i64("game.cell_index", &values[0])?;
    let c = as_i64("game.cell_index", &values[1])?;
    let r = as_i64("game.cell_index", &values[2])?;
    if cols <= 0 {
        return Err(VantaError::new(
            "`game.cell_index` cols must be > 0",
            1,
            1,
        ));
    }
    Ok(Value::Number(r * cols + c))
}

fn game_cell_col(values: &[Value]) -> Result<Value> {
    expect_arity("game.cell_col", values, 2, 2)?;
    let cols = as_i64("game.cell_col", &values[0])?;
    let i = as_i64("game.cell_col", &values[1])?;
    if cols <= 0 {
        return Err(VantaError::new("`game.cell_col` cols must be > 0", 1, 1));
    }
    Ok(Value::Number(i.rem_euclid(cols)))
}

fn game_cell_row(values: &[Value]) -> Result<Value> {
    expect_arity("game.cell_row", values, 2, 2)?;
    let cols = as_i64("game.cell_row", &values[0])?;
    let i = as_i64("game.cell_row", &values[1])?;
    if cols <= 0 {
        return Err(VantaError::new("`game.cell_row` cols must be > 0", 1, 1));
    }
    Ok(Value::Number(i.div_euclid(cols)))
}

fn game_on_board(values: &[Value]) -> Result<Value> {
    expect_arity("game.on_board", values, 4, 4)?;
    let cols = as_i64("game.on_board", &values[0])?;
    let rows = as_i64("game.on_board", &values[1])?;
    let c = as_i64("game.on_board", &values[2])?;
    let r = as_i64("game.on_board", &values[3])?;
    Ok(Value::Bool(c >= 0 && r >= 0 && c < cols && r < rows))
}

fn game_neighbors(values: &[Value], eight: bool) -> Result<Value> {
    let fname = if eight {
        "game.neighbors"
    } else {
        "game.neighbors4"
    };
    expect_arity(fname, values, 3, 3)?;
    let cols = as_i64(fname, &values[0])?;
    let rows = as_i64(fname, &values[1])?;
    let i = as_i64(fname, &values[2])?;
    if cols <= 0 || rows <= 0 {
        return Err(VantaError::new(
            format!("`{fname}` cols and rows must be > 0"),
            1,
            1,
        ));
    }
    let c = i.rem_euclid(cols);
    let r = i.div_euclid(cols);
    let mut out = Vec::new();
    let deltas: &[(i64, i64)] = if eight {
        &[
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ]
    } else {
        &[(-1, 0), (1, 0), (0, -1), (0, 1)]
    };
    for (dc, dr) in deltas {
        let nc = c + dc;
        let nr = r + dr;
        if nc >= 0 && nr >= 0 && nc < cols && nr < rows {
            out.push(Value::Number(nr * cols + nc));
        }
    }
    Ok(Value::Array(out))
}

fn game_hit_cell(values: &[Value]) -> Result<Value> {
    expect_arity("game.hit_cell", values, 8, 8)?;
    let mx = as_f64("game.hit_cell", &values[0])?;
    let my = as_f64("game.hit_cell", &values[1])?;
    let origin_x = as_f64("game.hit_cell", &values[2])?;
    let origin_y = as_f64("game.hit_cell", &values[3])?;
    let cell_w = as_f64("game.hit_cell", &values[4])?;
    let cell_h = as_f64("game.hit_cell", &values[5])?;
    let cols = as_i64("game.hit_cell", &values[6])?;
    let rows = as_i64("game.hit_cell", &values[7])?;
    if cell_w <= 0.0 || cell_h <= 0.0 || cols <= 0 || rows <= 0 {
        return Ok(Value::Null);
    }
    let lx = mx - origin_x;
    let ly = my - origin_y;
    if lx < 0.0 || ly < 0.0 {
        return Ok(Value::Null);
    }
    let col = (lx / cell_w).floor() as i64;
    let row = (ly / cell_h).floor() as i64;
    if col < 0 || row < 0 || col >= cols || row >= rows {
        return Ok(Value::Null);
    }
    Ok(object_fields(&[
        ("col", Value::Number(col)),
        ("row", Value::Number(row)),
    ]))
}

fn game_fill(values: &[Value]) -> Result<Value> {
    expect_arity("game.fill", values, 2, 2)?;
    let n = as_i64("game.fill", &values[0])?;
    if n < 0 {
        return Err(VantaError::new(
            "`game.fill` length must be non-negative",
            1,
            1,
        ));
    }
    let value = values[1].clone();
    Ok(Value::Array(vec![value; n as usize]))
}

// ─── Free-form 2D ────────────────────────────────────────────────────────────

fn game_point_in_rect(values: &[Value]) -> Result<Value> {
    expect_arity("game.point_in_rect", values, 6, 6)?;
    let px = as_f64("game.point_in_rect", &values[0])?;
    let py = as_f64("game.point_in_rect", &values[1])?;
    let x = as_f64("game.point_in_rect", &values[2])?;
    let y = as_f64("game.point_in_rect", &values[3])?;
    let w = as_f64("game.point_in_rect", &values[4])?;
    let h = as_f64("game.point_in_rect", &values[5])?;
    Ok(Value::Bool(px >= x && py >= y && px < x + w && py < y + h))
}

fn game_rects_overlap(values: &[Value]) -> Result<Value> {
    expect_arity("game.rects_overlap", values, 8, 8)?;
    let x1 = as_f64("game.rects_overlap", &values[0])?;
    let y1 = as_f64("game.rects_overlap", &values[1])?;
    let w1 = as_f64("game.rects_overlap", &values[2])?;
    let h1 = as_f64("game.rects_overlap", &values[3])?;
    let x2 = as_f64("game.rects_overlap", &values[4])?;
    let y2 = as_f64("game.rects_overlap", &values[5])?;
    let w2 = as_f64("game.rects_overlap", &values[6])?;
    let h2 = as_f64("game.rects_overlap", &values[7])?;
    let overlap = x1 < x2 + w2 && x1 + w1 > x2 && y1 < y2 + h2 && y1 + h1 > y2;
    Ok(Value::Bool(overlap))
}

fn game_circles_overlap(values: &[Value]) -> Result<Value> {
    expect_arity("game.circles_overlap", values, 6, 6)?;
    let x1 = as_f64("game.circles_overlap", &values[0])?;
    let y1 = as_f64("game.circles_overlap", &values[1])?;
    let r1 = as_f64("game.circles_overlap", &values[2])?;
    let x2 = as_f64("game.circles_overlap", &values[3])?;
    let y2 = as_f64("game.circles_overlap", &values[4])?;
    let r2 = as_f64("game.circles_overlap", &values[5])?;
    let dx = x2 - x1;
    let dy = y2 - y1;
    let rr = r1 + r2;
    Ok(Value::Bool(dx * dx + dy * dy <= rr * rr))
}

fn game_lerp(values: &[Value]) -> Result<Value> {
    expect_arity("game.lerp", values, 3, 3)?;
    let a = as_f64("game.lerp", &values[0])?;
    let b = as_f64("game.lerp", &values[1])?;
    let t = as_f64("game.lerp", &values[2])?;
    Ok(Value::Float(a + (b - a) * t))
}

fn game_normalize(values: &[Value]) -> Result<Value> {
    expect_arity("game.normalize", values, 2, 2)?;
    let x = as_f64("game.normalize", &values[0])?;
    let y = as_f64("game.normalize", &values[1])?;
    let len = (x * x + y * y).sqrt();
    if len == 0.0 {
        return Ok(object_fields(&[
            ("x", Value::Float(0.0)),
            ("y", Value::Float(0.0)),
        ]));
    }
    Ok(object_fields(&[
        ("x", Value::Float(x / len)),
        ("y", Value::Float(y / len)),
    ]))
}

fn game_move_toward(values: &[Value]) -> Result<Value> {
    expect_arity("game.move_toward", values, 5, 5)?;
    let x = as_f64("game.move_toward", &values[0])?;
    let y = as_f64("game.move_toward", &values[1])?;
    let tx = as_f64("game.move_toward", &values[2])?;
    let ty = as_f64("game.move_toward", &values[3])?;
    let max_dist = as_f64("game.move_toward", &values[4])?;
    let dx = tx - x;
    let dy = ty - y;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist <= max_dist || dist == 0.0 {
        return Ok(object_fields(&[
            ("x", Value::Float(tx)),
            ("y", Value::Float(ty)),
        ]));
    }
    let t = max_dist / dist;
    Ok(object_fields(&[
        ("x", Value::Float(x + dx * t)),
        ("y", Value::Float(y + dy * t)),
    ]))
}
