//! Native `color` stdlib module.
//!
//! Import with:
//! ```vnt
//! import color from "color"
//! print(color.rgb(34, 197, 94))
//! print(color.to_hex(0x22c55e))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::collections::HashMap;
use std::collections::HashSet;

pub const COLOR_MODULE_KEY: &str = "vanta:stdlib:color";

pub const COLOR_EXPORTS: &[&str] = &[
    "rgb", "hex", "to_hex", "channels", "lerp", "letter", "cycle",
];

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

pub fn color_export_set() -> HashSet<String> {
    COLOR_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_color_function(name: &str) -> bool {
    COLOR_EXPORTS.contains(&name)
}

pub fn call_color(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "rgb" => color_rgb(values),
        "hex" => color_hex(values),
        "to_hex" => color_to_hex(values),
        "channels" => color_channels(values),
        "lerp" => color_lerp(values),
        "letter" => color_letter(values),
        "cycle" => color_cycle(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `color`"),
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

fn as_channel(name: &str, value: &Value) -> Result<u32> {
    let n = as_i64(name, value)?;
    if !(0..=255).contains(&n) {
        return Err(VantaError::new(
            format!("`{name}` channel expected 0..=255, got {n}"),
            1,
            1,
        ));
    }
    Ok(n as u32)
}

fn parse_hex_string(name: &str, s: &str) -> Result<u32> {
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
        Value::String(s) => parse_hex_string(name, s),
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

fn pack_rgb(r: u32, g: u32, b: u32) -> u32 {
    (r << 16) | (g << 8) | b
}

fn unpack_rgb(c: u32) -> (u32, u32, u32) {
    ((c >> 16) & 0xff, (c >> 8) & 0xff, c & 0xff)
}

fn format_hex(c: u32) -> String {
    format!("#{:06x}", c & 0x00FF_FFFF)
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

fn color_rgb(values: &[Value]) -> Result<Value> {
    expect_arity("color.rgb", values, 3, 3)?;
    let r = as_channel("color.rgb", &values[0])?;
    let g = as_channel("color.rgb", &values[1])?;
    let b = as_channel("color.rgb", &values[2])?;
    Ok(Value::Number(i64::from(pack_rgb(r, g, b))))
}

fn color_hex(values: &[Value]) -> Result<Value> {
    expect_arity("color.hex", values, 1, 1)?;
    let text = as_string("color.hex", &values[0])?;
    Ok(Value::Number(i64::from(parse_hex_string("color.hex", &text)?)))
}

fn color_to_hex(values: &[Value]) -> Result<Value> {
    expect_arity("color.to_hex", values, 1, 1)?;
    let c = as_color("color.to_hex", &values[0])?;
    Ok(Value::String(format_hex(c)))
}

fn color_channels(values: &[Value]) -> Result<Value> {
    expect_arity("color.channels", values, 1, 1)?;
    let c = as_color("color.channels", &values[0])?;
    let (r, g, b) = unpack_rgb(c);
    Ok(object_fields(&[
        ("r", Value::Number(i64::from(r))),
        ("g", Value::Number(i64::from(g))),
        ("b", Value::Number(i64::from(b))),
    ]))
}

fn lerp_channel(a: u32, b: u32, t: f64) -> u32 {
    let v = a as f64 + (b as f64 - a as f64) * t;
    v.round().clamp(0.0, 255.0) as u32
}

fn color_lerp(values: &[Value]) -> Result<Value> {
    expect_arity("color.lerp", values, 3, 3)?;
    let a = as_color("color.lerp", &values[0])?;
    let b = as_color("color.lerp", &values[1])?;
    let t = as_f64("color.lerp", &values[2])?;
    let (ar, ag, ab) = unpack_rgb(a);
    let (br, bg, bb) = unpack_rgb(b);
    let packed = pack_rgb(
        lerp_channel(ar, br, t),
        lerp_channel(ag, bg, t),
        lerp_channel(ab, bb, t),
    );
    Ok(Value::Number(i64::from(packed)))
}

fn color_letter(values: &[Value]) -> Result<Value> {
    expect_arity("color.letter", values, 1, 1)?;
    let text = as_string("color.letter", &values[0])?;
    let mut chars = text.chars();
    let Some(ch) = chars.next() else {
        return Err(VantaError::new(
            "`color.letter` expected a single character",
            1,
            1,
        ));
    };
    if chars.next().is_some() {
        return Err(VantaError::new(
            "`color.letter` expected a single character",
            1,
            1,
        ));
    }
    Ok(Value::Number(i64::from(letter_color("color.letter", ch)?)))
}

fn color_cycle(values: &[Value]) -> Result<Value> {
    expect_arity("color.cycle", values, 1, 1)?;
    let i = as_i64("color.cycle", &values[0])?;
    let len = CYCLE.len() as i64;
    let idx = i.rem_euclid(len) as usize;
    Ok(Value::Number(i64::from(CYCLE[idx])))
}
