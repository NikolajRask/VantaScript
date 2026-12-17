//! Native `gui` stdlib module — immediate-mode window UI via minifb.
//!
//! Import with:
//! ```vnt
//! import gui from "gui"
//! var win = gui.window({ title: "Hi", width: 640, height: 400 })
//! while gui.is_open(win) {
//!   gui.frame(win)
//!   gui.clear(win, 0x1a1a2e)
//!   gui.present(win)
//! }
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::{Interpreter, Value};
use minifb::{Key, MouseButton, MouseMode, Window, WindowOptions};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

pub const GUI_MODULE_KEY: &str = "vanta:stdlib:gui";

pub const GUI_EXPORTS: &[&str] = &[
    "window",
    "is_open",
    "close",
    "size",
    "frame",
    "present",
    "clear",
    "pixel",
    "fill_rect",
    "stroke_rect",
    "line",
    "fill_circle",
    "text",
    "mouse",
    "key_down",
    "button",
    "label",
    "checkbox",
    "slider",
    "sleep",
    "wait",
];

pub fn gui_export_set() -> HashSet<String> {
    GUI_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_gui_function(name: &str) -> bool {
    GUI_EXPORTS.contains(&name)
}

pub fn call_gui(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "window" => gui_window(values),
        "is_open" => gui_is_open(values),
        "close" => gui_close(values),
        "size" => gui_size(values),
        "frame" => gui_frame(values),
        "present" => gui_present(values),
        "clear" => gui_clear(values),
        "pixel" => gui_pixel(values),
        "fill_rect" => gui_fill_rect(values),
        "stroke_rect" => gui_stroke_rect(values),
        "line" => gui_line(values),
        "fill_circle" => gui_fill_circle(values),
        "text" => gui_text(values),
        "mouse" => gui_mouse(values),
        "key_down" => gui_key_down(values),
        "button" => gui_button(values),
        "label" => gui_label(values),
        "checkbox" => gui_checkbox(values),
        "slider" => gui_slider(values),
        "sleep" => gui_sleep(values),
        "wait" => gui_wait(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `gui`"),
            1,
            1,
        )),
    }
}

/// Pump OS events for every open window so `await` / sleeps don't freeze the UI.
pub fn pump_all_windows() {
    let _ = with_registry(|reg| {
        for w in reg.windows.values_mut() {
            if !w.open {
                continue;
            }
            if !w.window.is_open() {
                w.open = false;
                continue;
            }
            w.window.update();
            if !w.window.is_open() {
                w.open = false;
            }
        }
        Ok(())
    });
}

fn gui_sleep(values: &[Value]) -> Result<Value> {
    expect_arity("gui.sleep", values, 2, 2)?;
    let id = as_window_id("gui.sleep", &values[0])?;
    // Ensure the window exists (and stays pumped).
    with_window(id, |_| Ok(()))?;
    let secs = match &values[1] {
        Value::Number(n) => *n as f64,
        Value::Float(n) => *n,
        other => {
            return Err(VantaError::new(
                format!(
                    "`gui.sleep` expected seconds as int/float, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
    };
    if secs < 0.0 {
        return Err(VantaError::new(
            "`gui.sleep` expected seconds >= 0",
            1,
            1,
        ));
    }
    wait_promise(crate::stdlib_time::spawn_sleep_promise(secs))
}

fn gui_wait(values: &[Value]) -> Result<Value> {
    expect_arity("gui.wait", values, 2, 2)?;
    let id = as_window_id("gui.wait", &values[0])?;
    with_window(id, |_| Ok(()))?;
    wait_promise(values[1].clone())
}

fn wait_promise(value: Value) -> Result<Value> {
    let Value::Promise(cell) = value else {
        return Ok(value);
    };
    loop {
        if let Some(settled) = Interpreter::<std::io::Sink>::try_settle_promise_cell(&cell) {
            return match settled {
                Ok(v) => Ok(v),
                Err(msg) => Err(VantaError::new(msg, 1, 1)),
            };
        }
        pump_all_windows();
        std::thread::sleep(Duration::from_millis(1));
    }
}

// ─── Window registry ─────────────────────────────────────────────────────────

struct InputSnapshot {
    mouse_x: f32,
    mouse_y: f32,
    left_down: bool,
    right_down: bool,
    left_pressed: bool,
    left_released: bool,
}

impl Default for InputSnapshot {
    fn default() -> Self {
        Self {
            mouse_x: 0.0,
            mouse_y: 0.0,
            left_down: false,
            right_down: false,
            left_pressed: false,
            left_released: false,
        }
    }
}

struct WidgetUi {
    hot: Option<String>,
    active: Option<String>,
}

impl Default for WidgetUi {
    fn default() -> Self {
        Self {
            hot: None,
            active: None,
        }
    }
}

struct WindowState {
    window: Window,
    buffer: Vec<u32>,
    width: usize,
    height: usize,
    open: bool,
    input: InputSnapshot,
    prev_left: bool,
    ui: WidgetUi,
}

struct GuiRegistry {
    next_id: i64,
    windows: HashMap<i64, WindowState>,
}

impl GuiRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            windows: HashMap::new(),
        }
    }
}

thread_local! {
    // minifb::Window is !Send; interpreter is single-threaded so TLS is fine.
    static REGISTRY: RefCell<GuiRegistry> = RefCell::new(GuiRegistry::new());
}

fn with_registry<F, R>(f: F) -> Result<R>
where
    F: FnOnce(&mut GuiRegistry) -> Result<R>,
{
    REGISTRY.with(|cell| {
        let mut reg = cell.borrow_mut();
        f(&mut reg)
    })
}

fn with_window<F, R>(id: i64, f: F) -> Result<R>
where
    F: FnOnce(&mut WindowState) -> Result<R>,
{
    with_registry(|reg| {
        let win = reg.windows.get_mut(&id).ok_or_else(|| {
            VantaError::new(format!("gui: unknown window id `{id}`"), 1, 1)
        })?;
        f(win)
    })
}

/// Blit an RGB `0xRRGGBB` buffer into a gui window (used by `image.draw`).
/// Out-of-bounds source pixels are clipped.
pub fn blit_rgb(
    win_id: i64,
    dst_x: i64,
    dst_y: i64,
    pixels: &[u32],
    src_w: usize,
    src_h: usize,
) -> Result<()> {
    if src_w == 0 || src_h == 0 {
        return Ok(());
    }
    if pixels.len() < src_w.saturating_mul(src_h) {
        return Err(VantaError::new(
            "gui.blit_rgb: pixel buffer shorter than width * height",
            1,
            1,
        ));
    }
    with_window(win_id, |w| {
        for sy in 0..src_h {
            for sx in 0..src_w {
                let dx = dst_x + sx as i64;
                let dy = dst_y + sy as i64;
                put_pixel(
                    &mut w.buffer,
                    w.width,
                    w.height,
                    dx,
                    dy,
                    pixels[sy * src_w + sx],
                );
            }
        }
        Ok(())
    })
}

// ─── Handle helpers ──────────────────────────────────────────────────────────

fn window_handle(id: i64) -> Value {
    let mut fields = HashMap::new();
    fields.insert("id".into(), Value::Number(id));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn as_window_id(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Object { fields, .. } => match fields.get("id") {
            Some(Value::Number(n)) => Ok(*n),
            Some(other) => Err(VantaError::new(
                format!(
                    "`{name}` window handle field `id` expected int, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
            None => Err(VantaError::new(
                format!("`{name}` expected window handle with `id` field"),
                1,
                1,
            )),
        },
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected window handle object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn as_color(name: &str, value: &Value) -> Result<u32> {
    match value {
        Value::Number(n) => {
            if *n < 0 {
                return Err(VantaError::new(
                    format!("`{name}` color must be non-negative"),
                    1,
                    1,
                ));
            }
            Ok((*n as u64 & 0x00FF_FFFF) as u32)
        }
        Value::String(s) => parse_color_string(name, s),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected color int or string, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn parse_color_string(name: &str, s: &str) -> Result<u32> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 {
        return Err(VantaError::new(
            format!("`{name}` color string must be `#RRGGBB`"),
            1,
            1,
        ));
    }
    u32::from_str_radix(hex, 16).map_err(|_| {
        VantaError::new(format!("`{name}` invalid color string `{s}`"), 1, 1)
    })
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

fn as_bool(name: &str, value: &Value) -> Result<bool> {
    match value {
        Value::Bool(b) => Ok(*b),
        other => Err(VantaError::new(
            format!("`{name}` expected bool, got `{}`", other.type_name()),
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

fn object_string(opts: &HashMap<String, Value>, key: &str, default: &str) -> Result<String> {
    match opts.get(key) {
        None => Ok(default.to_string()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(other) => Err(VantaError::new(
            format!(
                "`gui.window` option `{key}` expected string, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn object_usize(opts: &HashMap<String, Value>, key: &str, default: usize) -> Result<usize> {
    match opts.get(key) {
        None => Ok(default),
        Some(Value::Number(n)) if *n > 0 => Ok(*n as usize),
        Some(Value::Number(_)) => Err(VantaError::new(
            format!("`gui.window` option `{key}` must be positive"),
            1,
            1,
        )),
        Some(other) => Err(VantaError::new(
            format!(
                "`gui.window` option `{key}` expected int, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

// ─── Drawing helpers ─────────────────────────────────────────────────────────

fn put_pixel(buf: &mut [u32], width: usize, height: usize, x: i64, y: i64, color: u32) {
    if x < 0 || y < 0 {
        return;
    }
    let x = x as usize;
    let y = y as usize;
    if x >= width || y >= height {
        return;
    }
    buf[y * width + x] = color;
}

fn fill_rect_buf(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    color: u32,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = ((x + w).min(width as i64)).max(0) as usize;
    let y1 = ((y + h).min(height as i64)).max(0) as usize;
    for py in y0..y1 {
        for px in x0..x1 {
            buf[py * width + px] = color;
        }
    }
}

fn stroke_rect_buf(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    color: u32,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    // Top & bottom
    for dx in 0..w {
        put_pixel(buf, width, height, x + dx, y, color);
        put_pixel(buf, width, height, x + dx, y + h - 1, color);
    }
    // Left & right
    for dy in 0..h {
        put_pixel(buf, width, height, x, y + dy, color);
        put_pixel(buf, width, height, x + w - 1, y + dy, color);
    }
}

fn line_buf(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    color: u32,
) {
    let mut x0 = x0;
    let mut y0 = y0;
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        put_pixel(buf, width, height, x0, y0, color);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

fn fill_circle_buf(
    buf: &mut [u32],
    width: usize,
    height: usize,
    cx: i64,
    cy: i64,
    radius: i64,
    color: u32,
) {
    if radius <= 0 {
        return;
    }
    let r2 = radius * radius;
    for y in -radius..=radius {
        for x in -radius..=radius {
            if x * x + y * y <= r2 {
                put_pixel(buf, width, height, cx + x, cy + y, color);
            }
        }
    }
}

/// 8×8 bitmap font for printable ASCII (32..=126).
/// Each row byte uses LSB = leftmost pixel (font8x8 convention).
const FONT8: [[u8; 8]; 95] = include!("font8x8_basic.rs");

fn draw_char(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    ch: char,
    color: u32,
) {
    let idx = if ch.is_ascii() && (ch as u8) >= 32 && (ch as u8) <= 126 {
        (ch as u8 - 32) as usize
    } else {
        ('?' as u8 - 32) as usize
    };
    let glyph = &FONT8[idx];
    for (row, bits) in glyph.iter().enumerate() {
        for col in 0..8 {
            if bits & (1 << col) != 0 {
                put_pixel(buf, width, height, x + col as i64, y + row as i64, color);
            }
        }
    }
}

fn draw_char_scaled(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    ch: char,
    color: u32,
    scale: i64,
) {
    if scale <= 1 {
        draw_char(buf, width, height, x, y, ch, color);
        return;
    }
    let idx = if ch.is_ascii() && (ch as u8) >= 32 && (ch as u8) <= 126 {
        (ch as u8 - 32) as usize
    } else {
        ('?' as u8 - 32) as usize
    };
    let glyph = &FONT8[idx];
    for (row, bits) in glyph.iter().enumerate() {
        for col in 0..8 {
            if bits & (1 << col) != 0 {
                fill_rect_buf(
                    buf,
                    width,
                    height,
                    x + col as i64 * scale,
                    y + row as i64 * scale,
                    scale,
                    scale,
                    color,
                );
            }
        }
    }
}

fn draw_text(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    text: &str,
    color: u32,
) {
    draw_text_scaled(buf, width, height, x, y, text, color, 1);
}

fn draw_text_scaled(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    text: &str,
    color: u32,
    scale: i64,
) {
    let scale = scale.clamp(1, 16);
    let advance = 8 * scale;
    let mut cx = x;
    let mut cy = y;
    for ch in text.chars() {
        if ch == '\n' {
            cx = x;
            cy += advance;
            continue;
        }
        draw_char_scaled(buf, width, height, cx, cy, ch, color, scale);
        cx += advance;
    }
}

fn point_in_rect(px: f32, py: f32, x: i64, y: i64, w: i64, h: i64) -> bool {
    let px = px as i64;
    let py = py as i64;
    px >= x && py >= y && px < x + w && py < y + h
}

// ─── API implementations ─────────────────────────────────────────────────────

fn gui_window(values: &[Value]) -> Result<Value> {
    expect_arity("gui.window", values, 0, 1)?;
    let (title, width, height) = if values.is_empty() {
        ("Vanta".to_string(), 640usize, 400usize)
    } else {
        let opts = as_object("gui.window", &values[0])?;
        (
            object_string(opts, "title", "Vanta")?,
            object_usize(opts, "width", 640)?,
            object_usize(opts, "height", 400)?,
        )
    };

    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(VantaError::new(
            "`gui.window` width/height must be in 1..=8192",
            1,
            1,
        ));
    }

    let mut options = WindowOptions::default();
    options.resize = false;
    options.scale_mode = minifb::ScaleMode::AspectRatioStretch;

    let window = Window::new(&title, width, height, options).map_err(|e| {
        VantaError::new(format!("gui.window: could not create window: {e}"), 1, 1)
    })?;

    let buffer = vec![0u32; width * height];
    let state = WindowState {
        window,
        buffer,
        width,
        height,
        open: true,
        input: InputSnapshot::default(),
        prev_left: false,
        ui: WidgetUi::default(),
    };

    with_registry(|reg| {
        let id = reg.next_id;
        reg.next_id += 1;
        reg.windows.insert(id, state);
        Ok(window_handle(id))
    })
}

fn gui_is_open(values: &[Value]) -> Result<Value> {
    expect_arity("gui.is_open", values, 1, 1)?;
    let id = as_window_id("gui.is_open", &values[0])?;
    with_registry(|reg| {
        let open = reg
            .windows
            .get(&id)
            .map(|w| w.open && w.window.is_open())
            .unwrap_or(false);
        Ok(Value::Bool(open))
    })
}

fn gui_close(values: &[Value]) -> Result<Value> {
    expect_arity("gui.close", values, 1, 1)?;
    let id = as_window_id("gui.close", &values[0])?;
    with_registry(|reg| {
        reg.windows.remove(&id);
        Ok(Value::Null)
    })
}

fn gui_size(values: &[Value]) -> Result<Value> {
    expect_arity("gui.size", values, 1, 1)?;
    let id = as_window_id("gui.size", &values[0])?;
    with_window(id, |w| {
        let mut fields = HashMap::new();
        fields.insert("width".into(), Value::Number(w.width as i64));
        fields.insert("height".into(), Value::Number(w.height as i64));
        Ok(Value::Object {
            fields,
            interface_name: None,
            blueprint_name: None,
        })
    })
}

fn gui_frame(values: &[Value]) -> Result<Value> {
    expect_arity("gui.frame", values, 1, 1)?;
    let id = as_window_id("gui.frame", &values[0])?;
    with_window(id, |w| {
        if !w.window.is_open() {
            w.open = false;
            return Ok(Value::Null);
        }

        // Pump events without presenting (present does the buffer upload).
        w.window.update();

        if !w.window.is_open() {
            w.open = false;
            return Ok(Value::Null);
        }

        let (mx, my) = w
            .window
            .get_mouse_pos(MouseMode::Clamp)
            .unwrap_or((0.0, 0.0));
        let left = w.window.get_mouse_down(MouseButton::Left);
        let right = w.window.get_mouse_down(MouseButton::Right);

        w.input.mouse_x = mx;
        w.input.mouse_y = my;
        w.input.left_down = left;
        w.input.right_down = right;
        w.input.left_pressed = left && !w.prev_left;
        w.input.left_released = !left && w.prev_left;
        w.prev_left = left;

        w.ui.hot = None;

        Ok(Value::Null)
    })
}

fn gui_present(values: &[Value]) -> Result<Value> {
    expect_arity("gui.present", values, 1, 1)?;
    let id = as_window_id("gui.present", &values[0])?;
    with_window(id, |w| {
        if !w.open || !w.window.is_open() {
            w.open = false;
            return Ok(Value::Null);
        }
        w.window
            .update_with_buffer(&w.buffer, w.width, w.height)
            .map_err(|e| VantaError::new(format!("gui.present: {e}"), 1, 1))?;
        if !w.window.is_open() {
            w.open = false;
        }
        Ok(Value::Null)
    })
}

fn gui_clear(values: &[Value]) -> Result<Value> {
    expect_arity("gui.clear", values, 2, 2)?;
    let id = as_window_id("gui.clear", &values[0])?;
    let color = as_color("gui.clear", &values[1])?;
    with_window(id, |w| {
        for px in w.buffer.iter_mut() {
            *px = color;
        }
        Ok(Value::Null)
    })
}

fn gui_pixel(values: &[Value]) -> Result<Value> {
    expect_arity("gui.pixel", values, 4, 4)?;
    let id = as_window_id("gui.pixel", &values[0])?;
    let x = as_i64("gui.pixel", &values[1])?;
    let y = as_i64("gui.pixel", &values[2])?;
    let color = as_color("gui.pixel", &values[3])?;
    with_window(id, |w| {
        put_pixel(&mut w.buffer, w.width, w.height, x, y, color);
        Ok(Value::Null)
    })
}

fn gui_fill_rect(values: &[Value]) -> Result<Value> {
    expect_arity("gui.fill_rect", values, 6, 6)?;
    let id = as_window_id("gui.fill_rect", &values[0])?;
    let x = as_i64("gui.fill_rect", &values[1])?;
    let y = as_i64("gui.fill_rect", &values[2])?;
    let ww = as_i64("gui.fill_rect", &values[3])?;
    let hh = as_i64("gui.fill_rect", &values[4])?;
    let color = as_color("gui.fill_rect", &values[5])?;
    with_window(id, |w| {
        fill_rect_buf(&mut w.buffer, w.width, w.height, x, y, ww, hh, color);
        Ok(Value::Null)
    })
}

fn gui_stroke_rect(values: &[Value]) -> Result<Value> {
    expect_arity("gui.stroke_rect", values, 6, 6)?;
    let id = as_window_id("gui.stroke_rect", &values[0])?;
    let x = as_i64("gui.stroke_rect", &values[1])?;
    let y = as_i64("gui.stroke_rect", &values[2])?;
    let ww = as_i64("gui.stroke_rect", &values[3])?;
    let hh = as_i64("gui.stroke_rect", &values[4])?;
    let color = as_color("gui.stroke_rect", &values[5])?;
    with_window(id, |w| {
        stroke_rect_buf(&mut w.buffer, w.width, w.height, x, y, ww, hh, color);
        Ok(Value::Null)
    })
}

fn gui_line(values: &[Value]) -> Result<Value> {
    expect_arity("gui.line", values, 6, 6)?;
    let id = as_window_id("gui.line", &values[0])?;
    let x0 = as_i64("gui.line", &values[1])?;
    let y0 = as_i64("gui.line", &values[2])?;
    let x1 = as_i64("gui.line", &values[3])?;
    let y1 = as_i64("gui.line", &values[4])?;
    let color = as_color("gui.line", &values[5])?;
    with_window(id, |w| {
        line_buf(&mut w.buffer, w.width, w.height, x0, y0, x1, y1, color);
        Ok(Value::Null)
    })
}

fn gui_fill_circle(values: &[Value]) -> Result<Value> {
    expect_arity("gui.fill_circle", values, 5, 5)?;
    let id = as_window_id("gui.fill_circle", &values[0])?;
    let cx = as_i64("gui.fill_circle", &values[1])?;
    let cy = as_i64("gui.fill_circle", &values[2])?;
    let r = as_i64("gui.fill_circle", &values[3])?;
    let color = as_color("gui.fill_circle", &values[4])?;
    with_window(id, |w| {
        fill_circle_buf(&mut w.buffer, w.width, w.height, cx, cy, r, color);
        Ok(Value::Null)
    })
}

fn gui_text(values: &[Value]) -> Result<Value> {
    expect_arity("gui.text", values, 5, 6)?;
    let id = as_window_id("gui.text", &values[0])?;
    let x = as_i64("gui.text", &values[1])?;
    let y = as_i64("gui.text", &values[2])?;
    let text = as_string("gui.text", &values[3])?.to_string();
    let color = as_color("gui.text", &values[4])?;
    let scale = if values.len() == 6 {
        as_i64("gui.text", &values[5])?
    } else {
        1
    };
    if scale < 1 {
        return Err(VantaError::new(
            "`gui.text` scale must be >= 1",
            1,
            1,
        ));
    }
    with_window(id, |w| {
        draw_text_scaled(
            &mut w.buffer,
            w.width,
            w.height,
            x,
            y,
            &text,
            color,
            scale,
        );
        Ok(Value::Null)
    })
}

fn gui_mouse(values: &[Value]) -> Result<Value> {
    expect_arity("gui.mouse", values, 1, 1)?;
    let id = as_window_id("gui.mouse", &values[0])?;
    with_window(id, |w| {
        let mut fields = HashMap::new();
        fields.insert("x".into(), Value::Number(w.input.mouse_x as i64));
        fields.insert("y".into(), Value::Number(w.input.mouse_y as i64));
        fields.insert("left".into(), Value::Bool(w.input.left_down));
        fields.insert("right".into(), Value::Bool(w.input.right_down));
        fields.insert("clicked".into(), Value::Bool(w.input.left_pressed));
        Ok(Value::Object {
            fields,
            interface_name: None,
            blueprint_name: None,
        })
    })
}

fn gui_key_down(values: &[Value]) -> Result<Value> {
    expect_arity("gui.key_down", values, 2, 2)?;
    let id = as_window_id("gui.key_down", &values[0])?;
    let name = as_string("gui.key_down", &values[1])?;
    let key = parse_key(name)?;
    with_window(id, |w| Ok(Value::Bool(w.window.is_key_down(key))))
}

fn parse_key(name: &str) -> Result<Key> {
    let key = match name.to_ascii_lowercase().as_str() {
        "a" => Key::A,
        "b" => Key::B,
        "c" => Key::C,
        "d" => Key::D,
        "e" => Key::E,
        "f" => Key::F,
        "g" => Key::G,
        "h" => Key::H,
        "i" => Key::I,
        "j" => Key::J,
        "k" => Key::K,
        "l" => Key::L,
        "m" => Key::M,
        "n" => Key::N,
        "o" => Key::O,
        "p" => Key::P,
        "q" => Key::Q,
        "r" => Key::R,
        "s" => Key::S,
        "t" => Key::T,
        "u" => Key::U,
        "v" => Key::V,
        "w" => Key::W,
        "x" => Key::X,
        "y" => Key::Y,
        "z" => Key::Z,
        "0" => Key::Key0,
        "1" => Key::Key1,
        "2" => Key::Key2,
        "3" => Key::Key3,
        "4" => Key::Key4,
        "5" => Key::Key5,
        "6" => Key::Key6,
        "7" => Key::Key7,
        "8" => Key::Key8,
        "9" => Key::Key9,
        "space" => Key::Space,
        "enter" | "return" => Key::Enter,
        "escape" | "esc" => Key::Escape,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "left_shift" | "shift" => Key::LeftShift,
        "right_shift" => Key::RightShift,
        "left_ctrl" | "ctrl" => Key::LeftCtrl,
        "right_ctrl" => Key::RightCtrl,
        "left_alt" | "alt" => Key::LeftAlt,
        "right_alt" => Key::RightAlt,
        other => {
            return Err(VantaError::new(
                format!("`gui.key_down` unknown key `{other}`"),
                1,
                1,
            ));
        }
    };
    Ok(key)
}

fn gui_button(values: &[Value]) -> Result<Value> {
    expect_arity("gui.button", values, 6, 6)?;
    let id = as_window_id("gui.button", &values[0])?;
    let label = as_string("gui.button", &values[1])?.to_string();
    let x = as_i64("gui.button", &values[2])?;
    let y = as_i64("gui.button", &values[3])?;
    let w = as_i64("gui.button", &values[4])?;
    let h = as_i64("gui.button", &values[5])?;
    let widget_id = format!("btn:{label}:{x}:{y}");

    with_window(id, |win| {
        let over = point_in_rect(win.input.mouse_x, win.input.mouse_y, x, y, w, h);
        if over {
            win.ui.hot = Some(widget_id.clone());
        }

        if win.input.left_pressed && over {
            win.ui.active = Some(widget_id.clone());
        }

        let mut clicked = false;
        if win.input.left_released {
            if win.ui.active.as_deref() == Some(widget_id.as_str()) && over {
                clicked = true;
            }
            if win.ui.active.as_deref() == Some(widget_id.as_str()) {
                win.ui.active = None;
            }
        }

        let active = win.ui.active.as_deref() == Some(widget_id.as_str());
        let hot = win.ui.hot.as_deref() == Some(widget_id.as_str());

        let bg = if active {
            0x2d6a4f
        } else if hot {
            0x40916c
        } else {
            0x52b788
        };
        let border = 0x1b4332;
        let text_color = 0xffffff;

        fill_rect_buf(&mut win.buffer, win.width, win.height, x, y, w, h, bg);
        stroke_rect_buf(
            &mut win.buffer,
            win.width,
            win.height,
            x,
            y,
            w,
            h,
            border,
        );

        let text_w = (label.chars().count() as i64) * 8;
        let tx = x + (w - text_w).max(0) / 2;
        let ty = y + (h - 8).max(0) / 2;
        draw_text(
            &mut win.buffer,
            win.width,
            win.height,
            tx,
            ty,
            &label,
            text_color,
        );

        Ok(Value::Bool(clicked))
    })
}

fn gui_label(values: &[Value]) -> Result<Value> {
    expect_arity("gui.label", values, 4, 5)?;
    let id = as_window_id("gui.label", &values[0])?;
    let text = as_string("gui.label", &values[1])?.to_string();
    let x = as_i64("gui.label", &values[2])?;
    let y = as_i64("gui.label", &values[3])?;
    let color = if values.len() == 5 {
        as_color("gui.label", &values[4])?
    } else {
        0xffffff
    };
    with_window(id, |w| {
        draw_text(&mut w.buffer, w.width, w.height, x, y, &text, color);
        Ok(Value::Null)
    })
}

fn gui_checkbox(values: &[Value]) -> Result<Value> {
    expect_arity("gui.checkbox", values, 6, 6)?;
    let id = as_window_id("gui.checkbox", &values[0])?;
    let widget_id = as_string("gui.checkbox", &values[1])?.to_string();
    let label = as_string("gui.checkbox", &values[2])?.to_string();
    let x = as_i64("gui.checkbox", &values[3])?;
    let y = as_i64("gui.checkbox", &values[4])?;
    let mut checked = as_bool("gui.checkbox", &values[5])?;

    let box_size = 16i64;
    let hit_w = box_size + 8 + (label.chars().count() as i64) * 8;
    let hit_h = box_size.max(10);

    with_window(id, |win| {
        let over = point_in_rect(win.input.mouse_x, win.input.mouse_y, x, y, hit_w, hit_h);
        if over {
            win.ui.hot = Some(widget_id.clone());
        }
        if win.input.left_pressed && over {
            win.ui.active = Some(widget_id.clone());
        }
        if win.input.left_released {
            if win.ui.active.as_deref() == Some(widget_id.as_str()) && over {
                checked = !checked;
            }
            if win.ui.active.as_deref() == Some(widget_id.as_str()) {
                win.ui.active = None;
            }
        }

        let border = 0xffffff;
        let fill = if checked { 0x52b788 } else { 0x222222 };
        fill_rect_buf(
            &mut win.buffer,
            win.width,
            win.height,
            x,
            y,
            box_size,
            box_size,
            fill,
        );
        stroke_rect_buf(
            &mut win.buffer,
            win.width,
            win.height,
            x,
            y,
            box_size,
            box_size,
            border,
        );
        if checked {
            // Simple check mark via two lines
            line_buf(
                &mut win.buffer,
                win.width,
                win.height,
                x + 3,
                y + 8,
                x + 7,
                y + 12,
                0xffffff,
            );
            line_buf(
                &mut win.buffer,
                win.width,
                win.height,
                x + 7,
                y + 12,
                x + 13,
                y + 4,
                0xffffff,
            );
        }
        draw_text(
            &mut win.buffer,
            win.width,
            win.height,
            x + box_size + 8,
            y + 4,
            &label,
            0xffffff,
        );

        Ok(Value::Bool(checked))
    })
}

fn gui_slider(values: &[Value]) -> Result<Value> {
    expect_arity("gui.slider", values, 8, 8)?;
    let id = as_window_id("gui.slider", &values[0])?;
    let widget_id = as_string("gui.slider", &values[1])?.to_string();
    let x = as_i64("gui.slider", &values[2])?;
    let y = as_i64("gui.slider", &values[3])?;
    let w = as_i64("gui.slider", &values[4])?;
    let mut value = as_f64("gui.slider", &values[5])?;
    let min = as_f64("gui.slider", &values[6])?;
    let max = as_f64("gui.slider", &values[7])?;

    if !(min < max) {
        return Err(VantaError::new(
            "`gui.slider` requires min < max",
            1,
            1,
        ));
    }
    if w <= 0 {
        return Err(VantaError::new(
            "`gui.slider` width must be positive",
            1,
            1,
        ));
    }

    let track_h = 8i64;
    let thumb_w = 12i64;
    let thumb_h = 18i64;
    let hit_h = thumb_h;

    with_window(id, |win| {
        let over = point_in_rect(win.input.mouse_x, win.input.mouse_y, x, y, w, hit_h);
        if over {
            win.ui.hot = Some(widget_id.clone());
        }
        if win.input.left_pressed && over {
            win.ui.active = Some(widget_id.clone());
        }

        let active = win.ui.active.as_deref() == Some(widget_id.as_str());
        if active && win.input.left_down {
            let t = ((win.input.mouse_x as f64) - x as f64) / w as f64;
            let t = t.clamp(0.0, 1.0);
            value = min + t * (max - min);
        }
        if win.input.left_released && active {
            win.ui.active = None;
        }

        value = value.clamp(min, max);
        let t = (value - min) / (max - min);
        let thumb_x = x + ((t * (w - thumb_w) as f64).round() as i64);

        // Track
        fill_rect_buf(
            &mut win.buffer,
            win.width,
            win.height,
            x,
            y + (hit_h - track_h) / 2,
            w,
            track_h,
            0x444444,
        );
        // Filled portion
        let filled_w = (thumb_x - x + thumb_w / 2).max(0);
        fill_rect_buf(
            &mut win.buffer,
            win.width,
            win.height,
            x,
            y + (hit_h - track_h) / 2,
            filled_w,
            track_h,
            0x52b788,
        );
        // Thumb
        fill_rect_buf(
            &mut win.buffer,
            win.width,
            win.height,
            thumb_x,
            y,
            thumb_w,
            thumb_h,
            0xffffff,
        );

        Ok(Value::Float(value))
    })
}
