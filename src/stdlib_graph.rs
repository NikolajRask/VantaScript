//! Native `graph` stdlib module — matplotlib-style plotting.
//!
//! Import with:
//! ```vnt
//! import graph from "graph"
//! graph.plot(xs, ys)
//! graph.title("Sine")
//! graph.show()
//! # or: graph.savefig("out.png")
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use minifb::{Key, Window, WindowOptions};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::path::Path;

pub const GRAPH_MODULE_KEY: &str = "vanta:stdlib:graph";

pub const GRAPH_EXPORTS: &[&str] = &[
    "figure",
    "clf",
    "subplot",
    "title",
    "xlabel",
    "ylabel",
    "xlim",
    "ylim",
    "legend",
    "grid",
    "plot",
    "scatter",
    "bar",
    "hist",
    "pie",
    "show",
    "savefig",
    "close",
];

pub fn graph_export_set() -> HashSet<String> {
    GRAPH_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_graph_function(name: &str) -> bool {
    GRAPH_EXPORTS.contains(&name)
}

pub fn call_graph(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "figure" => graph_figure(values),
        "clf" => graph_clf(values),
        "subplot" => graph_subplot(values),
        "title" => graph_title(values),
        "xlabel" => graph_xlabel(values),
        "ylabel" => graph_ylabel(values),
        "xlim" => graph_xlim(values),
        "ylim" => graph_ylim(values),
        "legend" => graph_legend(values),
        "grid" => graph_grid(values),
        "plot" => graph_plot(values),
        "scatter" => graph_scatter(values),
        "bar" => graph_bar(values),
        "hist" => graph_hist(values),
        "pie" => graph_pie(values),
        "show" => graph_show(values),
        "savefig" => graph_savefig(values),
        "close" => graph_close(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `graph`"),
            1,
            1,
        )),
    }
}

// ─── Defaults & palette ──────────────────────────────────────────────────────

const DEFAULT_WIDTH: usize = 800;
const DEFAULT_HEIGHT: usize = 600;
const DEFAULT_TITLE: &str = "Vanta Graph";
const BG: u32 = 0xFA_FA_FA;
const AXIS: u32 = 0x33_33_33;
const GRID_COLOR: u32 = 0xDD_DD_DD;
const TEXT_COLOR: u32 = 0x22_22_22;
const LEGEND_BG: u32 = 0xFF_FF_FF;
const LEGEND_BORDER: u32 = 0x88_88_88;

const CYCLE: &[u32] = &[
    0x1F_77_B4, // blue
    0xFF_7F_0E, // orange
    0x2C_A0_2C, // green
    0xD6_27_28, // red
    0x94_67_BD, // purple
    0x8C_56_4B, // brown
    0xE3_77_C2, // pink
    0x7F_7F_7F, // gray
    0xBC_BD_22, // olive
    0x17_BE_CF, // cyan
];

// ─── Figure state ────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum LineStyle {
    #[default]
    Solid,
    Dashed,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Marker {
    #[default]
    None,
    Circle,
}

#[derive(Clone, Debug)]
enum Series {
    Line {
        xs: Vec<f64>,
        ys: Vec<f64>,
        color: u32,
        linewidth: i64,
        style: LineStyle,
        marker: Marker,
        label: Option<String>,
    },
    Scatter {
        xs: Vec<f64>,
        ys: Vec<f64>,
        color: u32,
        size: i64,
        label: Option<String>,
    },
    Bar {
        xs: Vec<f64>,
        heights: Vec<f64>,
        color: u32,
        width: f64,
        label: Option<String>,
    },
    Hist {
        edges: Vec<f64>,
        counts: Vec<f64>,
        color: u32,
        label: Option<String>,
    },
    Pie {
        sizes: Vec<f64>,
        colors: Vec<u32>,
        labels: Vec<String>,
    },
}

#[derive(Clone, Debug)]
struct Axes {
    title: String,
    xlabel: String,
    ylabel: String,
    xlim: Option<(f64, f64)>,
    ylim: Option<(f64, f64)>,
    show_grid: bool,
    show_legend: bool,
    series: Vec<Series>,
    next_color: usize,
}

impl Axes {
    fn new() -> Self {
        Self {
            title: String::new(),
            xlabel: String::new(),
            ylabel: String::new(),
            xlim: None,
            ylim: None,
            show_grid: false,
            show_legend: false,
            series: Vec::new(),
            next_color: 0,
        }
    }

    fn take_color(&mut self) -> u32 {
        let c = CYCLE[self.next_color % CYCLE.len()];
        self.next_color += 1;
        c
    }
}

#[derive(Clone, Debug)]
struct Figure {
    title: String,
    width: usize,
    height: usize,
    rows: usize,
    cols: usize,
    current: usize,
    axes: Vec<Axes>,
}

impl Figure {
    fn new(title: String, width: usize, height: usize) -> Self {
        Self {
            title,
            width,
            height,
            rows: 1,
            cols: 1,
            current: 0,
            axes: vec![Axes::new()],
        }
    }

    fn current_axes_mut(&mut self) -> &mut Axes {
        &mut self.axes[self.current]
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Figure>> = const { RefCell::new(None) };
}

fn with_figure<F, T>(f: F) -> Result<T>
where
    F: FnOnce(&mut Figure) -> Result<T>,
{
    CURRENT.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(Figure::new(
                DEFAULT_TITLE.to_string(),
                DEFAULT_WIDTH,
                DEFAULT_HEIGHT,
            ));
        }
        f(slot.as_mut().unwrap())
    })
}

fn ensure_figure() -> Result<()> {
    with_figure(|_| Ok(()))
}

// ─── Value helpers ───────────────────────────────────────────────────────────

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
            format!("`{name}` expected number, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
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

fn as_f64_array(name: &str, value: &Value) -> Result<Vec<f64>> {
    let items = as_array(name, value)?;
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        out.push(as_f64(&format!("{name}[{i}]"), item)?);
    }
    Ok(out)
}

fn as_string_array(name: &str, value: &Value) -> Result<Vec<String>> {
    let items = as_array(name, value)?;
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        out.push(as_string(&format!("{name}[{i}]"), item)?.to_string());
    }
    Ok(out)
}

fn parse_color_string(name: &str, s: &str) -> Result<u32> {
    if s.len() == 1 {
        return letter_color(name, s.chars().next().unwrap());
    }
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 {
        return Err(VantaError::new(
            format!("`{name}` color string must be `#RRGGBB` or a letter"),
            1,
            1,
        ));
    }
    u32::from_str_radix(hex, 16).map_err(|_| {
        VantaError::new(format!("`{name}` invalid color string `{s}`"), 1, 1)
    })
}

fn letter_color(name: &str, ch: char) -> Result<u32> {
    Ok(match ch {
        'b' => 0x1F_77_B4,
        'g' => 0x2C_A0_2C,
        'r' => 0xD6_27_28,
        'c' => 0x17_BE_CF,
        'm' => 0xE3_77_C2,
        'y' => 0xBC_BD_22,
        'k' => 0x00_00_00,
        'w' => 0xFF_FF_FF,
        other => {
            return Err(VantaError::new(
                format!("`{name}` unknown color letter `{other}`"),
                1,
                1,
            ));
        }
    })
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

fn object_string(opts: &HashMap<String, Value>, key: &str, default: &str) -> Result<String> {
    match opts.get(key) {
        None => Ok(default.to_string()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(other) => Err(VantaError::new(
            format!(
                "option `{key}` expected string, got `{}`",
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
            format!("option `{key}` must be positive"),
            1,
            1,
        )),
        Some(other) => Err(VantaError::new(
            format!("option `{key}` expected int, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn object_f64(opts: &HashMap<String, Value>, key: &str, default: f64) -> Result<f64> {
    match opts.get(key) {
        None => Ok(default),
        Some(v) => as_f64(&format!("option `{key}`"), v),
    }
}

fn object_i64(opts: &HashMap<String, Value>, key: &str, default: i64) -> Result<i64> {
    match opts.get(key) {
        None => Ok(default),
        Some(v) => as_i64(&format!("option `{key}`"), v),
    }
}

fn object_optional_string(opts: &HashMap<String, Value>, key: &str) -> Result<Option<String>> {
    match opts.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => Err(VantaError::new(
            format!(
                "option `{key}` expected string, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn object_optional_color(opts: &HashMap<String, Value>, key: &str) -> Result<Option<u32>> {
    match opts.get(key) {
        None => Ok(None),
        Some(v) => Ok(Some(as_color(&format!("option `{key}`"), v)?)),
    }
}

#[derive(Default)]
struct StyleOpts {
    color: Option<u32>,
    label: Option<String>,
    linewidth: i64,
    style: LineStyle,
    marker: Marker,
    size: i64,
    width: f64,
}

fn parse_style_string(name: &str, s: &str) -> Result<(Option<u32>, LineStyle, Marker)> {
    let mut color = None;
    let mut style = LineStyle::Solid;
    let mut marker = Marker::None;
    let mut saw_line = false;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            'o' => marker = Marker::Circle,
            '-' => {
                if chars.peek() == Some(&'-') {
                    chars.next();
                    style = LineStyle::Dashed;
                } else {
                    style = LineStyle::Solid;
                }
                saw_line = true;
            }
            'b' | 'g' | 'r' | 'c' | 'm' | 'y' | 'k' | 'w' => {
                color = Some(letter_color(name, ch)?);
            }
            other => {
                return Err(VantaError::new(
                    format!("`{name}` unknown style character `{other}`"),
                    1,
                    1,
                ));
            }
        }
    }
    if marker != Marker::None && !saw_line {
        style = LineStyle::None;
    }
    if s.is_empty() {
        style = LineStyle::Solid;
    }
    Ok((color, style, marker))
}

fn parse_options(name: &str, value: &Value) -> Result<StyleOpts> {
    match value {
        Value::String(s) => {
            let (color, style, marker) = parse_style_string(name, s)?;
            Ok(StyleOpts {
                color,
                style,
                marker,
                linewidth: 2,
                size: 4,
                width: 0.8,
                label: None,
            })
        }
        Value::Object { fields, .. } => {
            let color = object_optional_color(fields, "color")?;
            let label = object_optional_string(fields, "label")?;
            let linewidth = object_i64(fields, "linewidth", 2)?.max(1);
            let size = object_i64(fields, "size", 4)?.max(1);
            let width = object_f64(fields, "width", 0.8)?;
            let mut style = LineStyle::Solid;
            let mut marker = Marker::None;
            if let Some(Value::String(s)) = fields.get("linestyle") {
                let (_, st, _) = parse_style_string(name, s)?;
                style = st;
            }
            if let Some(Value::String(s)) = fields.get("marker") {
                if s == "o" {
                    marker = Marker::Circle;
                } else if s.is_empty() || s == "None" || s == "none" {
                    marker = Marker::None;
                } else {
                    return Err(VantaError::new(
                        format!("`{name}` unsupported marker `{s}`"),
                        1,
                        1,
                    ));
                }
            }
            Ok(StyleOpts {
                color,
                label,
                linewidth,
                style,
                marker,
                size,
                width,
            })
        }
        other => Err(VantaError::new(
            format!(
                "`{name}` expected style string or options object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

// ─── API ─────────────────────────────────────────────────────────────────────

fn graph_figure(values: &[Value]) -> Result<Value> {
    expect_arity("graph.figure", values, 0, 1)?;
    let (title, width, height) = if values.is_empty() {
        (DEFAULT_TITLE.to_string(), DEFAULT_WIDTH, DEFAULT_HEIGHT)
    } else {
        let opts = as_object("graph.figure", &values[0])?;
        (
            object_string(opts, "title", DEFAULT_TITLE)?,
            object_usize(opts, "width", DEFAULT_WIDTH)?,
            object_usize(opts, "height", DEFAULT_HEIGHT)?,
        )
    };
    if width < 64 || height < 64 || width > 4096 || height > 4096 {
        return Err(VantaError::new(
            "`graph.figure` width/height must be between 64 and 4096",
            1,
            1,
        ));
    }
    CURRENT.with(|cell| {
        *cell.borrow_mut() = Some(Figure::new(title, width, height));
    });
    Ok(Value::Null)
}

fn graph_clf(values: &[Value]) -> Result<Value> {
    expect_arity("graph.clf", values, 0, 0)?;
    with_figure(|fig| {
        let title = fig.title.clone();
        let width = fig.width;
        let height = fig.height;
        *fig = Figure::new(title, width, height);
        Ok(Value::Null)
    })
}

fn graph_subplot(values: &[Value]) -> Result<Value> {
    expect_arity("graph.subplot", values, 3, 3)?;
    let rows = as_i64("graph.subplot", &values[0])?;
    let cols = as_i64("graph.subplot", &values[1])?;
    let index = as_i64("graph.subplot", &values[2])?;
    if rows < 1 || cols < 1 {
        return Err(VantaError::new(
            "`graph.subplot` rows and cols must be >= 1",
            1,
            1,
        ));
    }
    let n = (rows as usize).saturating_mul(cols as usize);
    if n == 0 || n > 64 {
        return Err(VantaError::new(
            "`graph.subplot` supports at most 64 axes",
            1,
            1,
        ));
    }
    if index < 1 || index as usize > n {
        return Err(VantaError::new(
            format!("`graph.subplot` index must be 1..={n}"),
            1,
            1,
        ));
    }
    with_figure(|fig| {
        if fig.rows != rows as usize || fig.cols != cols as usize || fig.axes.len() != n {
            fig.rows = rows as usize;
            fig.cols = cols as usize;
            let mut axes = Vec::with_capacity(n);
            for i in 0..n {
                if i < fig.axes.len() {
                    axes.push(fig.axes[i].clone());
                } else {
                    axes.push(Axes::new());
                }
            }
            fig.axes = axes;
        }
        fig.current = (index as usize) - 1;
        Ok(Value::Null)
    })
}

fn graph_title(values: &[Value]) -> Result<Value> {
    expect_arity("graph.title", values, 1, 1)?;
    let text = as_string("graph.title", &values[0])?.to_string();
    with_figure(|fig| {
        fig.current_axes_mut().title = text;
        Ok(Value::Null)
    })
}

fn graph_xlabel(values: &[Value]) -> Result<Value> {
    expect_arity("graph.xlabel", values, 1, 1)?;
    let text = as_string("graph.xlabel", &values[0])?.to_string();
    with_figure(|fig| {
        fig.current_axes_mut().xlabel = text;
        Ok(Value::Null)
    })
}

fn graph_ylabel(values: &[Value]) -> Result<Value> {
    expect_arity("graph.ylabel", values, 1, 1)?;
    let text = as_string("graph.ylabel", &values[0])?.to_string();
    with_figure(|fig| {
        fig.current_axes_mut().ylabel = text;
        Ok(Value::Null)
    })
}

fn graph_xlim(values: &[Value]) -> Result<Value> {
    expect_arity("graph.xlim", values, 2, 2)?;
    let lo = as_f64("graph.xlim", &values[0])?;
    let hi = as_f64("graph.xlim", &values[1])?;
    if !lo.is_finite() || !hi.is_finite() || lo == hi {
        return Err(VantaError::new(
            "`graph.xlim` requires two distinct finite numbers",
            1,
            1,
        ));
    }
    with_figure(|fig| {
        fig.current_axes_mut().xlim = Some((lo.min(hi), lo.max(hi)));
        Ok(Value::Null)
    })
}

fn graph_ylim(values: &[Value]) -> Result<Value> {
    expect_arity("graph.ylim", values, 2, 2)?;
    let lo = as_f64("graph.ylim", &values[0])?;
    let hi = as_f64("graph.ylim", &values[1])?;
    if !lo.is_finite() || !hi.is_finite() || lo == hi {
        return Err(VantaError::new(
            "`graph.ylim` requires two distinct finite numbers",
            1,
            1,
        ));
    }
    with_figure(|fig| {
        fig.current_axes_mut().ylim = Some((lo.min(hi), lo.max(hi)));
        Ok(Value::Null)
    })
}

fn graph_legend(values: &[Value]) -> Result<Value> {
    expect_arity("graph.legend", values, 0, 1)?;
    let show = if values.is_empty() {
        true
    } else {
        as_bool("graph.legend", &values[0])?
    };
    with_figure(|fig| {
        fig.current_axes_mut().show_legend = show;
        Ok(Value::Null)
    })
}

fn graph_grid(values: &[Value]) -> Result<Value> {
    expect_arity("graph.grid", values, 0, 1)?;
    let show = if values.is_empty() {
        true
    } else {
        as_bool("graph.grid", &values[0])?
    };
    with_figure(|fig| {
        fig.current_axes_mut().show_grid = show;
        Ok(Value::Null)
    })
}

fn graph_plot(values: &[Value]) -> Result<Value> {
    expect_arity("graph.plot", values, 1, 3)?;
    let (xs, ys, opts_val) = match values.len() {
        1 => {
            let ys = as_f64_array("graph.plot", &values[0])?;
            let xs: Vec<f64> = (0..ys.len()).map(|i| i as f64).collect();
            (xs, ys, None)
        }
        2 => {
            if matches!(values[1], Value::String(_) | Value::Object { .. }) {
                let ys = as_f64_array("graph.plot", &values[0])?;
                let xs: Vec<f64> = (0..ys.len()).map(|i| i as f64).collect();
                (xs, ys, Some(&values[1]))
            } else {
                let xs = as_f64_array("graph.plot", &values[0])?;
                let ys = as_f64_array("graph.plot", &values[1])?;
                (xs, ys, None)
            }
        }
        _ => {
            let xs = as_f64_array("graph.plot", &values[0])?;
            let ys = as_f64_array("graph.plot", &values[1])?;
            (xs, ys, Some(&values[2]))
        }
    };
    if xs.len() != ys.len() {
        return Err(VantaError::new(
            "`graph.plot` x and y must have the same length",
            1,
            1,
        ));
    }
    let opts = if let Some(v) = opts_val {
        parse_options("graph.plot", v)?
    } else {
        StyleOpts {
            linewidth: 2,
            style: LineStyle::Solid,
            size: 4,
            width: 0.8,
            ..Default::default()
        }
    };
    with_figure(|fig| {
        let ax = fig.current_axes_mut();
        let color = opts.color.unwrap_or_else(|| ax.take_color());
        ax.series.push(Series::Line {
            xs,
            ys,
            color,
            linewidth: opts.linewidth,
            style: opts.style,
            marker: opts.marker,
            label: opts.label,
        });
        Ok(Value::Null)
    })
}

fn graph_scatter(values: &[Value]) -> Result<Value> {
    expect_arity("graph.scatter", values, 2, 3)?;
    let xs = as_f64_array("graph.scatter", &values[0])?;
    let ys = as_f64_array("graph.scatter", &values[1])?;
    if xs.len() != ys.len() {
        return Err(VantaError::new(
            "`graph.scatter` x and y must have the same length",
            1,
            1,
        ));
    }
    let opts = if values.len() == 3 {
        parse_options("graph.scatter", &values[2])?
    } else {
        StyleOpts {
            size: 4,
            linewidth: 2,
            width: 0.8,
            ..Default::default()
        }
    };
    with_figure(|fig| {
        let ax = fig.current_axes_mut();
        let color = opts.color.unwrap_or_else(|| ax.take_color());
        ax.series.push(Series::Scatter {
            xs,
            ys,
            color,
            size: opts.size,
            label: opts.label,
        });
        Ok(Value::Null)
    })
}

fn graph_bar(values: &[Value]) -> Result<Value> {
    expect_arity("graph.bar", values, 2, 3)?;
    let xs = as_f64_array("graph.bar", &values[0])?;
    let heights = as_f64_array("graph.bar", &values[1])?;
    if xs.len() != heights.len() {
        return Err(VantaError::new(
            "`graph.bar` x and height must have the same length",
            1,
            1,
        ));
    }
    let opts = if values.len() == 3 {
        parse_options("graph.bar", &values[2])?
    } else {
        StyleOpts {
            width: 0.8,
            linewidth: 2,
            size: 4,
            ..Default::default()
        }
    };
    with_figure(|fig| {
        let ax = fig.current_axes_mut();
        let color = opts.color.unwrap_or_else(|| ax.take_color());
        ax.series.push(Series::Bar {
            xs,
            heights,
            color,
            width: opts.width,
            label: opts.label,
        });
        Ok(Value::Null)
    })
}

fn graph_hist(values: &[Value]) -> Result<Value> {
    expect_arity("graph.hist", values, 1, 3)?;
    let data = as_f64_array("graph.hist", &values[0])?;
    let mut bins: Option<usize> = None;
    let mut opts_val: Option<&Value> = None;
    match values.len() {
        1 => {}
        2 => match &values[1] {
            Value::Number(n) => bins = Some((*n).max(1) as usize),
            Value::Float(n) => bins = Some((*n as i64).max(1) as usize),
            other => opts_val = Some(other),
        },
        _ => {
            bins = Some(as_i64("graph.hist bins", &values[1])?.max(1) as usize);
            opts_val = Some(&values[2]);
        }
    }
    let opts = if let Some(v) = opts_val {
        parse_options("graph.hist", v)?
    } else {
        StyleOpts {
            linewidth: 2,
            size: 4,
            width: 0.8,
            ..Default::default()
        }
    };
    let bin_count = bins.unwrap_or(10).clamp(1, 256);
    let (edges, counts) = compute_histogram(&data, bin_count);
    with_figure(|fig| {
        let ax = fig.current_axes_mut();
        let color = opts.color.unwrap_or_else(|| ax.take_color());
        ax.series.push(Series::Hist {
            edges,
            counts,
            color,
            label: opts.label,
        });
        Ok(Value::Null)
    })
}

fn compute_histogram(data: &[f64], bins: usize) -> (Vec<f64>, Vec<f64>) {
    let finite: Vec<f64> = data.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.is_empty() {
        let edges: Vec<f64> = (0..=bins).map(|i| i as f64).collect();
        return (edges, vec![0.0; bins]);
    }
    let mut min_v = finite[0];
    let mut max_v = finite[0];
    for &v in &finite {
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    if (max_v - min_v).abs() < 1e-12 {
        max_v = min_v + 1.0;
    }
    let width = (max_v - min_v) / bins as f64;
    let mut edges = Vec::with_capacity(bins + 1);
    for i in 0..=bins {
        edges.push(min_v + i as f64 * width);
    }
    let mut counts = vec![0.0; bins];
    for v in finite {
        let mut idx = ((v - min_v) / width).floor() as isize;
        if idx < 0 {
            idx = 0;
        }
        if idx as usize >= bins {
            idx = (bins - 1) as isize;
        }
        counts[idx as usize] += 1.0;
    }
    (edges, counts)
}

fn graph_pie(values: &[Value]) -> Result<Value> {
    expect_arity("graph.pie", values, 1, 2)?;
    let sizes = as_f64_array("graph.pie", &values[0])?;
    if sizes.is_empty() {
        return Err(VantaError::new(
            "`graph.pie` requires a non-empty sizes array",
            1,
            1,
        ));
    }
    if sizes.iter().any(|s| !s.is_finite() || *s < 0.0) {
        return Err(VantaError::new(
            "`graph.pie` sizes must be non-negative finite numbers",
            1,
            1,
        ));
    }
    let total: f64 = sizes.iter().sum();
    if total <= 0.0 {
        return Err(VantaError::new(
            "`graph.pie` total size must be > 0",
            1,
            1,
        ));
    }
    let mut labels = vec![String::new(); sizes.len()];
    let mut colors = Vec::with_capacity(sizes.len());
    if values.len() == 2 {
        let opts = as_object("graph.pie", &values[1])?;
        if let Some(v) = opts.get("labels") {
            let ls = as_string_array("graph.pie labels", v)?;
            if ls.len() != sizes.len() {
                return Err(VantaError::new(
                    "`graph.pie` labels length must match sizes",
                    1,
                    1,
                ));
            }
            labels = ls;
        }
        if let Some(v) = opts.get("colors") {
            let items = as_array("graph.pie colors", v)?;
            if items.len() != sizes.len() {
                return Err(VantaError::new(
                    "`graph.pie` colors length must match sizes",
                    1,
                    1,
                ));
            }
            for (i, item) in items.iter().enumerate() {
                colors.push(as_color(&format!("graph.pie colors[{i}]"), item)?);
            }
        }
    }
    with_figure(|fig| {
        let ax = fig.current_axes_mut();
        if colors.is_empty() {
            for _ in 0..sizes.len() {
                colors.push(ax.take_color());
            }
        }
        ax.series.push(Series::Pie {
            sizes,
            colors,
            labels,
        });
        Ok(Value::Null)
    })
}

fn graph_show(values: &[Value]) -> Result<Value> {
    expect_arity("graph.show", values, 0, 0)?;
    ensure_figure()?;
    let fig = CURRENT.with(|cell| cell.borrow().clone()).ok_or_else(|| {
        VantaError::new("no figure to show", 1, 1)
    })?;
    let buffer = rasterize(&fig);
    let mut window = Window::new(
        &fig.title,
        fig.width,
        fig.height,
        WindowOptions {
            resize: false,
            ..WindowOptions::default()
        },
    )
    .map_err(|e| VantaError::new(format!("`graph.show` failed to open window: {e}"), 1, 1))?;
    window.set_target_fps(60);
    while window.is_open() && !window.is_key_down(Key::Escape) {
        window
            .update_with_buffer(&buffer, fig.width, fig.height)
            .map_err(|e| VantaError::new(format!("`graph.show` present failed: {e}"), 1, 1))?;
    }
    Ok(Value::Null)
}

fn graph_savefig(values: &[Value]) -> Result<Value> {
    expect_arity("graph.savefig", values, 1, 1)?;
    let path = as_string("graph.savefig", &values[0])?;
    if !path.to_ascii_lowercase().ends_with(".png") {
        return Err(VantaError::new(
            "`graph.savefig` path must end with `.png`",
            1,
            1,
        ));
    }
    ensure_figure()?;
    let fig = CURRENT.with(|cell| cell.borrow().clone()).ok_or_else(|| {
        VantaError::new("no figure to save", 1, 1)
    })?;
    let buffer = rasterize(&fig);
    save_png(Path::new(path), &buffer, fig.width, fig.height)?;
    Ok(Value::Null)
}

fn graph_close(values: &[Value]) -> Result<Value> {
    expect_arity("graph.close", values, 0, 0)?;
    CURRENT.with(|cell| {
        *cell.borrow_mut() = None;
    });
    Ok(Value::Null)
}

fn save_png(path: &Path, buffer: &[u32], width: usize, height: usize) -> Result<()> {
    let mut rgb = Vec::with_capacity(width * height * 3);
    for px in buffer {
        rgb.push(((px >> 16) & 0xFF) as u8);
        rgb.push(((px >> 8) & 0xFF) as u8);
        rgb.push((px & 0xFF) as u8);
    }
    image::save_buffer(
        path,
        &rgb,
        width as u32,
        height as u32,
        image::ColorType::Rgb8,
    )
    .map_err(|e| VantaError::new(format!("`graph.savefig` failed: {e}"), 1, 1))?;
    Ok(())
}

// ─── Rasterizer ──────────────────────────────────────────────────────────────

fn rasterize(fig: &Figure) -> Vec<u32> {
    let mut buf = vec![BG; fig.width * fig.height];
    let cell_w = fig.width as f64 / fig.cols as f64;
    let cell_h = fig.height as f64 / fig.rows as f64;
    for (i, ax) in fig.axes.iter().enumerate() {
        let row = i / fig.cols;
        let col = i % fig.cols;
        let x0 = (col as f64 * cell_w) as i64;
        let y0 = (row as f64 * cell_h) as i64;
        let w = cell_w as i64;
        let h = cell_h as i64;
        draw_axes(&mut buf, fig.width, fig.height, x0, y0, w, h, ax);
    }
    buf
}

struct PlotRect {
    x: i64,
    y: i64,
    w: i64,
    h: i64,
    xmin: f64,
    xmax: f64,
    ymin: f64,
    ymax: f64,
}

impl PlotRect {
    fn map_x(&self, x: f64) -> i64 {
        if self.xmax == self.xmin {
            return self.x + self.w / 2;
        }
        let t = (x - self.xmin) / (self.xmax - self.xmin);
        self.x + (t * self.w as f64) as i64
    }

    fn map_y(&self, y: f64) -> i64 {
        if self.ymax == self.ymin {
            return self.y + self.h / 2;
        }
        let t = (y - self.ymin) / (self.ymax - self.ymin);
        self.y + self.h - (t * self.h as f64) as i64
    }
}

fn data_limits(ax: &Axes) -> (f64, f64, f64, f64) {
    let mut xmin = f64::INFINITY;
    let mut xmax = f64::NEG_INFINITY;
    let mut ymin = f64::INFINITY;
    let mut ymax = f64::NEG_INFINITY;
    let mut any = false;

    for s in &ax.series {
        match s {
            Series::Line { xs, ys, .. } | Series::Scatter { xs, ys, .. } => {
                for (&x, &y) in xs.iter().zip(ys.iter()) {
                    if x.is_finite() && y.is_finite() {
                        xmin = xmin.min(x);
                        xmax = xmax.max(x);
                        ymin = ymin.min(y);
                        ymax = ymax.max(y);
                        any = true;
                    }
                }
            }
            Series::Bar { xs, heights, width, .. } => {
                for (&x, &h) in xs.iter().zip(heights.iter()) {
                    if x.is_finite() && h.is_finite() {
                        xmin = xmin.min(x - width / 2.0);
                        xmax = xmax.max(x + width / 2.0);
                        ymin = ymin.min(h.min(0.0));
                        ymax = ymax.max(h.max(0.0));
                        any = true;
                    }
                }
            }
            Series::Hist { edges, counts, .. } => {
                if let (Some(&e0), Some(&e1)) = (edges.first(), edges.last()) {
                    xmin = xmin.min(e0);
                    xmax = xmax.max(e1);
                    any = true;
                }
                for &c in counts {
                    if c.is_finite() {
                        ymin = ymin.min(0.0);
                        ymax = ymax.max(c);
                        any = true;
                    }
                }
            }
            Series::Pie { .. } => {
                xmin = xmin.min(-1.2);
                xmax = xmax.max(1.2);
                ymin = ymin.min(-1.2);
                ymax = ymax.max(1.2);
                any = true;
            }
        }
    }

    if !any {
        return (0.0, 1.0, 0.0, 1.0);
    }
    if (xmax - xmin).abs() < 1e-12 {
        xmin -= 1.0;
        xmax += 1.0;
    }
    if (ymax - ymin).abs() < 1e-12 {
        ymin -= 1.0;
        ymax += 1.0;
    }
    let pad_x = (xmax - xmin) * 0.05;
    let pad_y = (ymax - ymin) * 0.05;
    (xmin - pad_x, xmax + pad_x, ymin - pad_y, ymax + pad_y)
}

fn draw_axes(
    buf: &mut [u32],
    width: usize,
    height: usize,
    ox: i64,
    oy: i64,
    ow: i64,
    oh: i64,
    ax: &Axes,
) {
    let margin_l = 48i64;
    let margin_r = 16i64;
    let margin_t = if ax.title.is_empty() { 16 } else { 28 };
    let margin_b = if ax.xlabel.is_empty() { 28 } else { 40 };

    let plot = PlotRect {
        x: ox + margin_l,
        y: oy + margin_t,
        w: (ow - margin_l - margin_r).max(10),
        h: (oh - margin_t - margin_b).max(10),
        xmin: 0.0,
        xmax: 1.0,
        ymin: 0.0,
        ymax: 1.0,
    };

    let (dx0, dx1, dy0, dy1) = data_limits(ax);
    let (xmin, xmax) = ax.xlim.unwrap_or((dx0, dx1));
    let (ymin, ymax) = ax.ylim.unwrap_or((dy0, dy1));
    let plot = PlotRect {
        xmin,
        xmax,
        ymin,
        ymax,
        ..plot
    };

    // Plot background
    fill_rect_buf(buf, width, height, plot.x, plot.y, plot.w, plot.h, 0xFF_FF_FF);

    if ax.show_grid {
        for t in nice_ticks(plot.xmin, plot.xmax, 5) {
            let x = plot.map_x(t);
            line_buf(buf, width, height, x, plot.y, x, plot.y + plot.h, GRID_COLOR);
        }
        for t in nice_ticks(plot.ymin, plot.ymax, 5) {
            let y = plot.map_y(t);
            line_buf(buf, width, height, plot.x, y, plot.x + plot.w, y, GRID_COLOR);
        }
    }

    // Axes border
    stroke_rect_buf(buf, width, height, plot.x, plot.y, plot.w, plot.h, AXIS);

    // Tick labels
    for t in nice_ticks(plot.xmin, plot.xmax, 5) {
        let x = plot.map_x(t);
        line_buf(
            buf,
            width,
            height,
            x,
            plot.y + plot.h,
            x,
            plot.y + plot.h + 4,
            AXIS,
        );
        let label = format_tick(t);
        let tw = (label.len() as i64) * 8;
        draw_text(
            buf,
            width,
            height,
            x - tw / 2,
            plot.y + plot.h + 8,
            &label,
            TEXT_COLOR,
        );
    }
    for t in nice_ticks(plot.ymin, plot.ymax, 5) {
        let y = plot.map_y(t);
        line_buf(buf, width, height, plot.x - 4, y, plot.x, y, AXIS);
        let label = format_tick(t);
        let tw = (label.len() as i64) * 8;
        draw_text(
            buf,
            width,
            height,
            plot.x - 8 - tw,
            y - 4,
            &label,
            TEXT_COLOR,
        );
    }

    // Series
    for s in &ax.series {
        match s {
            Series::Line {
                xs,
                ys,
                color,
                linewidth,
                style,
                marker,
                ..
            } => {
                if *style != LineStyle::None && xs.len() >= 2 {
                    draw_polyline(
                        buf,
                        width,
                        height,
                        &plot,
                        xs,
                        ys,
                        *color,
                        *linewidth,
                        *style,
                    );
                }
                if *marker == Marker::Circle {
                    for (&x, &y) in xs.iter().zip(ys.iter()) {
                        if x.is_finite() && y.is_finite() {
                            fill_circle_buf(
                                buf,
                                width,
                                height,
                                plot.map_x(x),
                                plot.map_y(y),
                                3,
                                *color,
                            );
                        }
                    }
                }
            }
            Series::Scatter {
                xs,
                ys,
                color,
                size,
                ..
            } => {
                for (&x, &y) in xs.iter().zip(ys.iter()) {
                    if x.is_finite() && y.is_finite() {
                        fill_circle_buf(
                            buf,
                            width,
                            height,
                            plot.map_x(x),
                            plot.map_y(y),
                            *size,
                            *color,
                        );
                    }
                }
            }
            Series::Bar {
                xs,
                heights,
                color,
                width: bar_w,
                ..
            } => {
                for (&x, &h) in xs.iter().zip(heights.iter()) {
                    if !x.is_finite() || !h.is_finite() {
                        continue;
                    }
                    let x0 = plot.map_x(x - bar_w / 2.0);
                    let x1 = plot.map_x(x + bar_w / 2.0);
                    let y0 = plot.map_y(h.max(0.0));
                    let y1 = plot.map_y(h.min(0.0));
                    let top = y0.min(y1);
                    let bot = y0.max(y1);
                    fill_rect_buf(
                        buf,
                        width,
                        height,
                        x0,
                        top,
                        (x1 - x0).max(1),
                        (bot - top).max(1),
                        *color,
                    );
                }
            }
            Series::Hist {
                edges,
                counts,
                color,
                ..
            } => {
                for i in 0..counts.len() {
                    if i + 1 >= edges.len() {
                        break;
                    }
                    let x0 = plot.map_x(edges[i]);
                    let x1 = plot.map_x(edges[i + 1]);
                    let y0 = plot.map_y(counts[i]);
                    let y1 = plot.map_y(0.0);
                    let top = y0.min(y1);
                    let bot = y0.max(y1);
                    fill_rect_buf(
                        buf,
                        width,
                        height,
                        x0,
                        top,
                        (x1 - x0).max(1),
                        (bot - top).max(1),
                        *color,
                    );
                    stroke_rect_buf(
                        buf,
                        width,
                        height,
                        x0,
                        top,
                        (x1 - x0).max(1),
                        (bot - top).max(1),
                        AXIS,
                    );
                }
            }
            Series::Pie {
                sizes,
                colors,
                labels,
            } => {
                draw_pie(buf, width, height, &plot, sizes, colors, labels);
            }
        }
    }

    // Title / axis labels
    if !ax.title.is_empty() {
        let tw = (ax.title.len() as i64) * 8;
        draw_text(
            buf,
            width,
            height,
            plot.x + (plot.w - tw) / 2,
            oy + 8,
            &ax.title,
            TEXT_COLOR,
        );
    }
    if !ax.xlabel.is_empty() {
        let tw = (ax.xlabel.len() as i64) * 8;
        draw_text(
            buf,
            width,
            height,
            plot.x + (plot.w - tw) / 2,
            oy + oh - 16,
            &ax.xlabel,
            TEXT_COLOR,
        );
    }
    if !ax.ylabel.is_empty() {
        // Draw vertically by stacking characters
        let start_y = plot.y + (plot.h - (ax.ylabel.len() as i64) * 10) / 2;
        for (i, ch) in ax.ylabel.chars().enumerate() {
            let mut tmp = [0u8; 4];
            let s = ch.encode_utf8(&mut tmp);
            draw_text(
                buf,
                width,
                height,
                ox + 8,
                start_y + i as i64 * 10,
                s,
                TEXT_COLOR,
            );
        }
    }

    if ax.show_legend {
        draw_legend(buf, width, height, &plot, ax);
    }
}

fn draw_polyline(
    buf: &mut [u32],
    width: usize,
    height: usize,
    plot: &PlotRect,
    xs: &[f64],
    ys: &[f64],
    color: u32,
    linewidth: i64,
    style: LineStyle,
) {
    let mut points: Vec<(i64, i64)> = Vec::new();
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        if x.is_finite() && y.is_finite() {
            points.push((plot.map_x(x), plot.map_y(y)));
        } else {
            points.push((i64::MIN, i64::MIN));
        }
    }
    for w in points.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if x0 == i64::MIN || x1 == i64::MIN {
            continue;
        }
        match style {
            LineStyle::Solid => {
                thick_line(buf, width, height, x0, y0, x1, y1, color, linewidth);
            }
            LineStyle::Dashed => {
                dashed_line(buf, width, height, x0, y0, x1, y1, color, linewidth);
            }
            LineStyle::None => {}
        }
    }
}

fn thick_line(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    color: u32,
    lw: i64,
) {
    let lw = lw.max(1);
    if lw == 1 {
        line_buf(buf, width, height, x0, y0, x1, y1, color);
        return;
    }
    let r = lw / 2;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r * r {
                line_buf(
                    buf,
                    width,
                    height,
                    x0 + dx,
                    y0 + dy,
                    x1 + dx,
                    y1 + dy,
                    color,
                );
            }
        }
    }
}

fn dashed_line(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    color: u32,
    lw: i64,
) {
    let dx = (x1 - x0) as f64;
    let dy = (y1 - y0) as f64;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        thick_line(buf, width, height, x0, y0, x1, y1, color, lw);
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let dash = 8.0;
    let gap = 6.0;
    let mut t = 0.0;
    let mut draw = true;
    while t < len {
        let seg = if draw { dash } else { gap };
        let t1 = (t + seg).min(len);
        if draw {
            let ax = x0 as f64 + ux * t;
            let ay = y0 as f64 + uy * t;
            let bx = x0 as f64 + ux * t1;
            let by = y0 as f64 + uy * t1;
            thick_line(
                buf,
                width,
                height,
                ax as i64,
                ay as i64,
                bx as i64,
                by as i64,
                color,
                lw,
            );
        }
        t = t1;
        draw = !draw;
    }
}

fn draw_pie(
    buf: &mut [u32],
    width: usize,
    height: usize,
    plot: &PlotRect,
    sizes: &[f64],
    colors: &[u32],
    labels: &[String],
) {
    let cx = plot.x + plot.w / 2;
    let cy = plot.y + plot.h / 2;
    let radius = (plot.w.min(plot.h) as f64 * 0.35) as i64;
    let total: f64 = sizes.iter().sum();
    let mut angle = -PI / 2.0;
    for (i, &size) in sizes.iter().enumerate() {
        let sweep = (size / total) * 2.0 * PI;
        let color = colors.get(i).copied().unwrap_or(CYCLE[i % CYCLE.len()]);
        fill_wedge(buf, width, height, cx, cy, radius, angle, angle + sweep, color);
        let mid = angle + sweep / 2.0;
        if let Some(label) = labels.get(i) {
            if !label.is_empty() {
                let lx = cx as f64 + (radius as f64 + 12.0) * mid.cos();
                let ly = cy as f64 + (radius as f64 + 12.0) * mid.sin();
                draw_text(
                    buf,
                    width,
                    height,
                    lx as i64,
                    ly as i64,
                    label,
                    TEXT_COLOR,
                );
            }
        }
        angle += sweep;
    }
    // Outline
    for a in 0..360 {
        let rad = (a as f64) * PI / 180.0;
        let x = cx as f64 + radius as f64 * rad.cos();
        let y = cy as f64 + radius as f64 * rad.sin();
        put_pixel(buf, width, height, x as i64, y as i64, AXIS);
    }
}

fn fill_wedge(
    buf: &mut [u32],
    width: usize,
    height: usize,
    cx: i64,
    cy: i64,
    radius: i64,
    a0: f64,
    a1: f64,
    color: u32,
) {
    let r2 = radius * radius;
    for y in -radius..=radius {
        for x in -radius..=radius {
            if x * x + y * y > r2 {
                continue;
            }
            let mut ang = (y as f64).atan2(x as f64);
            // Normalize into [a0, a0+2π)
            while ang < a0 {
                ang += 2.0 * PI;
            }
            while ang > a0 + 2.0 * PI {
                ang -= 2.0 * PI;
            }
            if ang <= a1 + 1e-9 {
                put_pixel(buf, width, height, cx + x, cy + y, color);
            }
        }
    }
}

fn draw_legend(buf: &mut [u32], width: usize, height: usize, plot: &PlotRect, ax: &Axes) {
    let mut entries: Vec<(u32, String)> = Vec::new();
    for s in &ax.series {
        let (color, label) = match s {
            Series::Line { color, label, .. }
            | Series::Scatter { color, label, .. }
            | Series::Bar { color, label, .. }
            | Series::Hist { color, label, .. } => (*color, label.clone()),
            Series::Pie { .. } => continue,
        };
        if let Some(l) = label {
            if !l.is_empty() {
                entries.push((color, l));
            }
        }
    }
    if entries.is_empty() {
        return;
    }
    let max_len = entries.iter().map(|(_, l)| l.len()).max().unwrap_or(0) as i64;
    let box_w = 24 + max_len * 8 + 12;
    let box_h = 8 + entries.len() as i64 * 14;
    let bx = plot.x + plot.w - box_w - 8;
    let by = plot.y + 8;
    fill_rect_buf(buf, width, height, bx, by, box_w, box_h, LEGEND_BG);
    stroke_rect_buf(buf, width, height, bx, by, box_w, box_h, LEGEND_BORDER);
    for (i, (color, label)) in entries.iter().enumerate() {
        let y = by + 6 + i as i64 * 14;
        fill_rect_buf(buf, width, height, bx + 6, y, 12, 8, *color);
        draw_text(buf, width, height, bx + 22, y, label, TEXT_COLOR);
    }
}

fn nice_ticks(min: f64, max: f64, target: usize) -> Vec<f64> {
    if !min.is_finite() || !max.is_finite() || min == max {
        return vec![min];
    }
    let range = max - min;
    let rough = range / target.max(1) as f64;
    let mag = 10f64.powf(rough.log10().floor());
    let norm = rough / mag;
    let step = if norm < 1.5 {
        1.0 * mag
    } else if norm < 3.0 {
        2.0 * mag
    } else if norm < 7.0 {
        5.0 * mag
    } else {
        10.0 * mag
    };
    let start = (min / step).ceil() * step;
    let mut ticks = Vec::new();
    let mut t = start;
    let mut guard = 0;
    while t <= max + step * 0.01 && guard < 64 {
        if t >= min - step * 0.01 {
            ticks.push(t);
        }
        t += step;
        guard += 1;
    }
    if ticks.is_empty() {
        ticks.push(min);
        ticks.push(max);
    }
    ticks
}

fn format_tick(v: f64) -> String {
    if !v.is_finite() {
        return "nan".into();
    }
    if v.abs() >= 1000.0 || (v.abs() > 0.0 && v.abs() < 0.01) {
        return format!("{v:.1e}");
    }
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// ─── Drawing primitives (local copies) ───────────────────────────────────────

const FONT8: [[u8; 8]; 95] = include!("font8x8_basic.rs");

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
    for dx in 0..w {
        put_pixel(buf, width, height, x + dx, y, color);
        put_pixel(buf, width, height, x + dx, y + h - 1, color);
    }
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

fn draw_char(buf: &mut [u32], width: usize, height: usize, x: i64, y: i64, ch: char, color: u32) {
    let idx = if ch.is_ascii() && (ch as u8) >= 32 && (ch as u8) <= 126 {
        (ch as u8 - 32) as usize
    } else {
        (b'?' - 32) as usize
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

fn draw_text(
    buf: &mut [u32],
    width: usize,
    height: usize,
    x: i64,
    y: i64,
    text: &str,
    color: u32,
) {
    let mut cx = x;
    for ch in text.chars() {
        draw_char(buf, width, height, cx, y, ch, color);
        cx += 8;
    }
}
