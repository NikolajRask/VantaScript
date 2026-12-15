//! Native `math` stdlib module.
//!
//! Import with:
//! ```vnt
//! import math from "math"
//! print(math.sin(math.PI / 2))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::collections::{HashMap, HashSet};

pub const MATH_MODULE_KEY: &str = "vanta:stdlib:math";

pub const MATH_CONSTANTS: &[(&str, f64)] = &[
    // Core (uppercase + lowercase aliases)
    ("PI", std::f64::consts::PI),
    ("pi", std::f64::consts::PI),
    ("E", std::f64::consts::E),
    ("e", std::f64::consts::E),
    ("TAU", std::f64::consts::TAU),
    ("tau", std::f64::consts::TAU),
    ("INF", f64::INFINITY),
    ("inf", f64::INFINITY),
    ("NAN", f64::NAN),
    ("nan", f64::NAN),
    // Useful derived / special constants
    ("PHI", 1.618_033_988_749_895), // golden ratio (1+√5)/2
    ("phi", 1.618_033_988_749_895),
    ("SQRT2", std::f64::consts::SQRT_2),
    ("sqrt2", std::f64::consts::SQRT_2),
    ("SQRT1_2", std::f64::consts::FRAC_1_SQRT_2),
    ("LN2", std::f64::consts::LN_2),
    ("LN10", std::f64::consts::LN_10),
    ("LOG2E", std::f64::consts::LOG2_E),
    ("LOG10E", std::f64::consts::LOG10_E),
    ("FRAC_PI_2", std::f64::consts::FRAC_PI_2),
    ("FRAC_PI_3", std::f64::consts::FRAC_PI_3),
    ("FRAC_PI_4", std::f64::consts::FRAC_PI_4),
    ("FRAC_1_PI", std::f64::consts::FRAC_1_PI),
];

pub const MATH_FUNCTIONS: &[&str] = &[
    "abs",
    "fabs",
    "ceil",
    "floor",
    "trunc",
    "round",
    "sign",
    "min",
    "max",
    "clamp",
    "copysign",
    "fmod",
    "sqrt",
    "cbrt",
    "pow",
    "hypot",
    "exp",
    "expm1",
    "log",
    "log10",
    "log2",
    "log1p",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "sinh",
    "cosh",
    "tanh",
    "asinh",
    "acosh",
    "atanh",
    "degrees",
    "radians",
    "isnan",
    "isinf",
    "isfinite",
    "gcd",
    "lcm",
    "factorial",
    "isqrt",
    "comb",
    "perm",
];

pub fn math_export_set() -> HashSet<String> {
    let mut set = HashSet::new();
    for (name, _) in MATH_CONSTANTS {
        set.insert((*name).to_string());
    }
    for name in MATH_FUNCTIONS {
        set.insert((*name).to_string());
    }
    set
}

pub fn math_constant_globals() -> HashMap<String, Value> {
    MATH_CONSTANTS
        .iter()
        .map(|(name, value)| ((*name).to_string(), Value::Float(*value)))
        .collect()
}

pub fn is_math_function(name: &str) -> bool {
    MATH_FUNCTIONS.contains(&name)
}

pub fn call_math(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "abs" => math_abs(values),
        "fabs" => unary_float("math.fabs", values, f64::abs),
        "ceil" => unary_float("math.ceil", values, f64::ceil),
        "floor" => unary_float("math.floor", values, f64::floor),
        "trunc" => unary_float("math.trunc", values, f64::trunc),
        "round" => unary_float("math.round", values, f64::round),
        "sign" => math_sign(values),
        "min" => math_min_max(values, true),
        "max" => math_min_max(values, false),
        "clamp" => math_clamp(values),
        "copysign" => binary_float("math.copysign", values, f64::copysign),
        "fmod" => binary_float("math.fmod", values, |a, b| a % b),
        "sqrt" => unary_float_domain("math.sqrt", values, |x| {
            if x < 0.0 {
                Err("domain error: argument must be >= 0")
            } else {
                Ok(x.sqrt())
            }
        }),
        "cbrt" => unary_float("math.cbrt", values, f64::cbrt),
        "pow" => binary_float("math.pow", values, f64::powf),
        "hypot" => binary_float("math.hypot", values, f64::hypot),
        "exp" => unary_float("math.exp", values, f64::exp),
        "expm1" => unary_float("math.expm1", values, f64::exp_m1),
        "log" => unary_float_domain("math.log", values, |x| {
            if x <= 0.0 {
                Err("domain error: argument must be > 0")
            } else {
                Ok(x.ln())
            }
        }),
        "log10" => unary_float_domain("math.log10", values, |x| {
            if x <= 0.0 {
                Err("domain error: argument must be > 0")
            } else {
                Ok(x.log10())
            }
        }),
        "log2" => unary_float_domain("math.log2", values, |x| {
            if x <= 0.0 {
                Err("domain error: argument must be > 0")
            } else {
                Ok(x.log2())
            }
        }),
        "log1p" => unary_float_domain("math.log1p", values, |x| {
            if x <= -1.0 {
                Err("domain error: argument must be > -1")
            } else {
                Ok(x.ln_1p())
            }
        }),
        "sin" => unary_float("math.sin", values, f64::sin),
        "cos" => unary_float("math.cos", values, f64::cos),
        "tan" => unary_float("math.tan", values, f64::tan),
        "asin" => unary_float_domain("math.asin", values, |x| {
            if !(-1.0..=1.0).contains(&x) {
                Err("domain error: argument must be in [-1, 1]")
            } else {
                Ok(x.asin())
            }
        }),
        "acos" => unary_float_domain("math.acos", values, |x| {
            if !(-1.0..=1.0).contains(&x) {
                Err("domain error: argument must be in [-1, 1]")
            } else {
                Ok(x.acos())
            }
        }),
        "atan" => unary_float("math.atan", values, f64::atan),
        "atan2" => binary_float("math.atan2", values, f64::atan2),
        "sinh" => unary_float("math.sinh", values, f64::sinh),
        "cosh" => unary_float("math.cosh", values, f64::cosh),
        "tanh" => unary_float("math.tanh", values, f64::tanh),
        "asinh" => unary_float("math.asinh", values, f64::asinh),
        "acosh" => unary_float_domain("math.acosh", values, |x| {
            if x < 1.0 {
                Err("domain error: argument must be >= 1")
            } else {
                Ok(x.acosh())
            }
        }),
        "atanh" => unary_float_domain("math.atanh", values, |x| {
            if !(-1.0..1.0).contains(&x) {
                Err("domain error: argument must be in (-1, 1)")
            } else {
                Ok(x.atanh())
            }
        }),
        "degrees" => unary_float("math.degrees", values, |x| x.to_degrees()),
        "radians" => unary_float("math.radians", values, |x| x.to_radians()),
        "isnan" => {
            expect_arity("math.isnan", values, 1, 1)?;
            Ok(Value::Bool(as_f64("math.isnan", &values[0])?.is_nan()))
        }
        "isinf" => {
            expect_arity("math.isinf", values, 1, 1)?;
            Ok(Value::Bool(as_f64("math.isinf", &values[0])?.is_infinite()))
        }
        "isfinite" => {
            expect_arity("math.isfinite", values, 1, 1)?;
            Ok(Value::Bool(as_f64("math.isfinite", &values[0])?.is_finite()))
        }
        "gcd" => math_gcd(values),
        "lcm" => math_lcm(values),
        "factorial" => math_factorial(values),
        "isqrt" => math_isqrt(values),
        "comb" => math_comb(values),
        "perm" => math_perm(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `math`"),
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
            format!("`{name}` expected `int` or `float`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn as_int(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Float(n) => {
            if !n.is_finite() || n.fract() != 0.0 {
                return Err(VantaError::new(
                    format!("`{name}` expected an integer value, got float"),
                    1,
                    1,
                ));
            }
            Ok(*n as i64)
        }
        other => Err(VantaError::new(
            format!("`{name}` expected `int`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn unary_float(name: &str, values: &[Value], f: fn(f64) -> f64) -> Result<Value> {
    expect_arity(name, values, 1, 1)?;
    Ok(Value::Float(f(as_f64(name, &values[0])?)))
}

fn unary_float_domain(
    name: &str,
    values: &[Value],
    f: impl FnOnce(f64) -> std::result::Result<f64, &'static str>,
) -> Result<Value> {
    expect_arity(name, values, 1, 1)?;
    let x = as_f64(name, &values[0])?;
    match f(x) {
        Ok(v) => Ok(Value::Float(v)),
        Err(msg) => Err(VantaError::new(format!("`{name}` {msg}"), 1, 1)),
    }
}

fn binary_float(name: &str, values: &[Value], f: fn(f64, f64) -> f64) -> Result<Value> {
    expect_arity(name, values, 2, 2)?;
    let a = as_f64(name, &values[0])?;
    let b = as_f64(name, &values[1])?;
    Ok(Value::Float(f(a, b)))
}

fn math_abs(values: &[Value]) -> Result<Value> {
    expect_arity("math.abs", values, 1, 1)?;
    match &values[0] {
        Value::Number(n) => Ok(Value::Number(n.saturating_abs())),
        Value::Float(n) => Ok(Value::Float(n.abs())),
        other => Err(VantaError::new(
            format!(
                "`math.abs` expected `int` or `float`, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn math_sign(values: &[Value]) -> Result<Value> {
    expect_arity("math.sign", values, 1, 1)?;
    match &values[0] {
        Value::Number(n) => Ok(Value::Number(match n.cmp(&0) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        })),
        Value::Float(n) => {
            if n.is_nan() {
                Ok(Value::Float(f64::NAN))
            } else if *n == 0.0 {
                Ok(Value::Float(0.0))
            } else if n.is_sign_negative() {
                Ok(Value::Float(-1.0))
            } else {
                Ok(Value::Float(1.0))
            }
        }
        other => Err(VantaError::new(
            format!(
                "`math.sign` expected `int` or `float`, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn math_min_max(values: &[Value], is_min: bool) -> Result<Value> {
    let name = if is_min { "math.min" } else { "math.max" };
    expect_arity(name, values, 2, 2)?;
    match (&values[0], &values[1]) {
        (Value::Number(a), Value::Number(b)) => Ok(Value::Number(if is_min {
            (*a).min(*b)
        } else {
            (*a).max(*b)
        })),
        (a, b) => {
            let af = as_f64(name, a)?;
            let bf = as_f64(name, b)?;
            Ok(Value::Float(if is_min { af.min(bf) } else { af.max(bf) }))
        }
    }
}

fn math_clamp(values: &[Value]) -> Result<Value> {
    expect_arity("math.clamp", values, 3, 3)?;
    match (&values[0], &values[1], &values[2]) {
        (Value::Number(v), Value::Number(lo), Value::Number(hi)) => {
            if lo > hi {
                return Err(VantaError::new(
                    "`math.clamp` expected lo <= hi",
                    1,
                    1,
                ));
            }
            Ok(Value::Number((*v).clamp(*lo, *hi)))
        }
        (v, lo, hi) => {
            let vf = as_f64("math.clamp", v)?;
            let lof = as_f64("math.clamp", lo)?;
            let hif = as_f64("math.clamp", hi)?;
            if lof > hif {
                return Err(VantaError::new(
                    "`math.clamp` expected lo <= hi",
                    1,
                    1,
                ));
            }
            Ok(Value::Float(vf.clamp(lof, hif)))
        }
    }
}

fn math_gcd(values: &[Value]) -> Result<Value> {
    expect_arity("math.gcd", values, 2, 2)?;
    let a = as_int("math.gcd", &values[0])?.unsigned_abs();
    let b = as_int("math.gcd", &values[1])?.unsigned_abs();
    Ok(Value::Number(gcd_u64(a, b) as i64))
}

fn math_lcm(values: &[Value]) -> Result<Value> {
    expect_arity("math.lcm", values, 2, 2)?;
    let a = as_int("math.lcm", &values[0])?.unsigned_abs();
    let b = as_int("math.lcm", &values[1])?.unsigned_abs();
    if a == 0 || b == 0 {
        return Ok(Value::Number(0));
    }
    let g = gcd_u64(a, b);
    let lcm = (a / g).checked_mul(b).ok_or_else(|| {
        VantaError::new("`math.lcm` result overflows int", 1, 1)
    })?;
    if lcm > i64::MAX as u64 {
        return Err(VantaError::new("`math.lcm` result overflows int", 1, 1));
    }
    Ok(Value::Number(lcm as i64))
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

fn math_factorial(values: &[Value]) -> Result<Value> {
    expect_arity("math.factorial", values, 1, 1)?;
    let n = as_int("math.factorial", &values[0])?;
    if n < 0 {
        return Err(VantaError::new(
            "`math.factorial` expected n >= 0",
            1,
            1,
        ));
    }
    let mut acc: i64 = 1;
    for i in 2..=n {
        acc = acc.checked_mul(i).ok_or_else(|| {
            VantaError::new("`math.factorial` result overflows int", 1, 1)
        })?;
    }
    Ok(Value::Number(acc))
}

fn math_isqrt(values: &[Value]) -> Result<Value> {
    expect_arity("math.isqrt", values, 1, 1)?;
    let n = as_int("math.isqrt", &values[0])?;
    if n < 0 {
        return Err(VantaError::new(
            "`math.isqrt` expected n >= 0",
            1,
            1,
        ));
    }
    Ok(Value::Number((n as u64).isqrt() as i64))
}

fn math_comb(values: &[Value]) -> Result<Value> {
    expect_arity("math.comb", values, 2, 2)?;
    let n = as_int("math.comb", &values[0])?;
    let k = as_int("math.comb", &values[1])?;
    if n < 0 || k < 0 {
        return Err(VantaError::new(
            "`math.comb` expected n >= 0 and k >= 0",
            1,
            1,
        ));
    }
    if k > n {
        return Ok(Value::Number(0));
    }
    Ok(Value::Number(binomial(n as u64, k as u64)? as i64))
}

fn math_perm(values: &[Value]) -> Result<Value> {
    expect_arity("math.perm", values, 1, 2)?;
    let n = as_int("math.perm", &values[0])?;
    if n < 0 {
        return Err(VantaError::new("`math.perm` expected n >= 0", 1, 1));
    }
    let k = if values.len() == 2 {
        let k = as_int("math.perm", &values[1])?;
        if k < 0 {
            return Err(VantaError::new("`math.perm` expected k >= 0", 1, 1));
        }
        k
    } else {
        n
    };
    if k > n {
        return Ok(Value::Number(0));
    }
    let mut acc: u64 = 1;
    for i in 0..k {
        acc = acc
            .checked_mul((n - i) as u64)
            .ok_or_else(|| VantaError::new("`math.perm` result overflows int", 1, 1))?;
    }
    if acc > i64::MAX as u64 {
        return Err(VantaError::new("`math.perm` result overflows int", 1, 1));
    }
    Ok(Value::Number(acc as i64))
}

fn binomial(n: u64, k: u64) -> Result<u64> {
    let k = k.min(n - k);
    let mut result: u64 = 1;
    for i in 0..k {
        result = result
            .checked_mul(n - i)
            .ok_or_else(|| VantaError::new("`math.comb` result overflows int", 1, 1))?;
        result /= i + 1;
    }
    if result > i64::MAX as u64 {
        return Err(VantaError::new("`math.comb` result overflows int", 1, 1));
    }
    Ok(result)
}
