//! Native `random` stdlib module.
//!
//! Import with:
//! ```vnt
//! import random from "random"
//! print(random.int(1, 10))
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RANDOM_MODULE_KEY: &str = "vanta:stdlib:random";

pub const RANDOM_EXPORTS: &[&str] = &[
    "seed", "int", "bool", "choice", "pick", "shuffle", "sample", "bytes", "index", "chance",
    "sign", "fill",
];

#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Default for Rng {
    fn default() -> Self {
        Self::from_entropy()
    }
}

impl Rng {
    pub fn from_entropy() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0xA5A5_A5A5_A5A5_A5A5);
        let mixed = nanos
            ^ ((std::process::id() as u64) << 32)
            ^ 0x9E37_79B9_7F4A_7C15;
        Self::from_seed(if mixed == 0 { 0xDEAD_BEEF_CAFE_BABE } else { mixed })
    }

    pub fn from_seed(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0xDEAD_BEEF_CAFE_BABE } else { seed },
        }
    }

    pub fn seed(&self) -> u64 {
        self.state
    }

    pub fn set_seed(&mut self, seed: i64) -> i64 {
        let bits = seed as u64;
        self.state = if bits == 0 {
            0xDEAD_BEEF_CAFE_BABE
        } else {
            bits
        };
        seed
    }

    pub fn reseed_entropy(&mut self) -> i64 {
        *self = Self::from_entropy();
        self.state as i64
    }

    fn next_u64(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = if x == 0 { 0xDEAD_BEEF_CAFE_BABE } else { x };
        self.state
    }

    /// Uniform in `[0, max)` for `max > 0`.
    pub fn next_bound(&mut self, max: u64) -> u64 {
        debug_assert!(max > 0);
        // Lemire-style rejection for small bias; fine for scripting use.
        let mut x = self.next_u64();
        let mut m = (x as u128) * (max as u128);
        let mut leftover = m as u64;
        if leftover < max {
            let threshold = max.wrapping_neg() % max;
            while leftover < threshold {
                x = self.next_u64();
                m = (x as u128) * (max as u128);
                leftover = m as u64;
            }
        }
        (m >> 64) as u64
    }

    pub fn next_bool(&mut self) -> bool {
        self.next_u64() & 1 == 1
    }

    /// Uniform float in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11; // top 53 bits
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    pub fn next_inclusive(&mut self, min: i64, max: i64) -> Result<i64> {
        if min > max {
            return Err(VantaError::new(
                format!("`random.int` expected min <= max, got {min} > {max}"),
                1,
                1,
            ));
        }
        let span = (max as i128) - (min as i128) + 1;
        let offset = self.next_bound(span as u64) as i128;
        Ok((min as i128 + offset) as i64)
    }
}

pub fn random_export_set() -> HashSet<String> {
    RANDOM_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn call_random(rng: &mut Rng, name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "seed" => random_seed(rng, values),
        "int" => random_int(rng, values),
        "bool" => {
            expect_arity("random.bool", values, 0, 0)?;
            Ok(Value::Bool(rng.next_bool()))
        }
        "choice" | "pick" => random_choice(rng, values, name),
        "shuffle" => random_shuffle(rng, values),
        "sample" => random_sample(rng, values),
        "bytes" => random_bytes(rng, values),
        "index" => random_index(rng, values),
        "chance" => random_chance(rng, values),
        "sign" => {
            expect_arity("random.sign", values, 0, 0)?;
            Ok(Value::Number(if rng.next_bool() { 1 } else { -1 }))
        }
        "fill" => random_fill(rng, values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `random`"),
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

fn as_int(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!("`{name}` expected `int`, got `{}`", other.type_name()),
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

fn random_seed(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("random.seed", values, 0, 1)?;
    if values.is_empty() {
        Ok(Value::Number(rng.reseed_entropy()))
    } else {
        let n = as_int("random.seed", &values[0])?;
        Ok(Value::Number(rng.set_seed(n)))
    }
}

fn random_int(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("random.int", values, 1, 2)?;
    if values.len() == 1 {
        let max = as_int("random.int", &values[0])?;
        if max <= 0 {
            return Err(VantaError::new(
                "`random.int(max)` expected max > 0",
                1,
                1,
            ));
        }
        // [0, max) — like a half-open range helper
        Ok(Value::Number(rng.next_bound(max as u64) as i64))
    } else {
        let min = as_int("random.int", &values[0])?;
        let max = as_int("random.int", &values[1])?;
        Ok(Value::Number(rng.next_inclusive(min, max)?))
    }
}

fn random_choice(rng: &mut Rng, values: &[Value], name: &str) -> Result<Value> {
    let full = format!("random.{name}");
    expect_arity(&full, values, 1, 1)?;
    let items = as_array(&full, &values[0])?;
    if items.is_empty() {
        return Err(VantaError::new(
            format!("`{full}` cannot choose from an empty array"),
            1,
            1,
        ));
    }
    let i = rng.next_bound(items.len() as u64) as usize;
    Ok(items[i].clone())
}

fn random_shuffle(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("random.shuffle", values, 1, 1)?;
    let mut items = as_array("random.shuffle", &values[0])?.to_vec();
    // Fisher–Yates
    for i in (1..items.len()).rev() {
        let j = rng.next_bound((i + 1) as u64) as usize;
        items.swap(i, j);
    }
    Ok(Value::Array(items))
}

fn random_sample(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("random.sample", values, 2, 2)?;
    let items = as_array("random.sample", &values[0])?;
    let k = as_int("random.sample", &values[1])?;
    if k < 0 {
        return Err(VantaError::new(
            "`random.sample` expected k >= 0",
            1,
            1,
        ));
    }
    let k = k as usize;
    if k > items.len() {
        return Err(VantaError::new(
            format!(
                "`random.sample` cannot sample {k} from array of length {}",
                items.len()
            ),
            1,
            1,
        ));
    }
    let mut pool: Vec<_> = items.iter().cloned().collect();
    let mut out = Vec::with_capacity(k);
    for i in 0..k {
        let j = rng.next_bound((pool.len() - i) as u64) as usize;
        let last = pool.len() - 1 - i;
        pool.swap(j, last);
        out.push(pool[last].clone());
    }
    Ok(Value::Array(out))
}

fn random_bytes(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("random.bytes", values, 1, 1)?;
    let n = as_int("random.bytes", &values[0])?;
    if n < 0 {
        return Err(VantaError::new(
            "`random.bytes` expected n >= 0",
            1,
            1,
        ));
    }
    let mut out = Vec::with_capacity(n as usize);
    for _ in 0..n {
        out.push(Value::Number(rng.next_bound(256) as i64));
    }
    Ok(Value::Array(out))
}

fn random_index(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("random.index", values, 1, 1)?;
    match &values[0] {
        Value::Number(n) => {
            if *n <= 0 {
                return Err(VantaError::new(
                    "`random.index(n)` expected n > 0",
                    1,
                    1,
                ));
            }
            Ok(Value::Number(rng.next_bound(*n as u64) as i64))
        }
        Value::Array(items) => {
            if items.is_empty() {
                return Err(VantaError::new(
                    "`random.index` cannot index an empty array",
                    1,
                    1,
                ));
            }
            Ok(Value::Number(
                rng.next_bound(items.len() as u64) as i64,
            ))
        }
        other => Err(VantaError::new(
            format!(
                "`random.index` expected `int` or array, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn random_chance(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("random.chance", values, 1, 1)?;
    let percent = as_int("random.chance", &values[0])?;
    if !(0..=100).contains(&percent) {
        return Err(VantaError::new(
            "`random.chance` expected percent in 0..=100",
            1,
            1,
        ));
    }
    if percent == 0 {
        return Ok(Value::Bool(false));
    }
    if percent == 100 {
        return Ok(Value::Bool(true));
    }
    Ok(Value::Bool(rng.next_bound(100) < percent as u64))
}

fn random_fill(rng: &mut Rng, values: &[Value]) -> Result<Value> {
    expect_arity("random.fill", values, 3, 3)?;
    let n = as_int("random.fill", &values[0])?;
    let min = as_int("random.fill", &values[1])?;
    let max = as_int("random.fill", &values[2])?;
    if n < 0 {
        return Err(VantaError::new("`random.fill` expected n >= 0", 1, 1));
    }
    let mut out = Vec::with_capacity(n as usize);
    for _ in 0..n {
        out.push(Value::Number(rng.next_inclusive(min, max)?));
    }
    Ok(Value::Array(out))
}
