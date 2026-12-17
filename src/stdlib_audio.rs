//! Native `audio` stdlib module.
//!
//! Import with:
//! ```vnt
//! import audio from "audio"
//! audio.beep(440, 0.15)
//! var t = audio.tone(880, 0.3)
//! audio.stop(t)
//! var s = audio.play("sfx.wav")
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use rodio::source::{SineWave, Source};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const AUDIO_MODULE_KEY: &str = "vanta:stdlib:audio";

pub const AUDIO_EXPORTS: &[&str] = &[
    "play",
    "stop",
    "pause",
    "resume",
    "volume",
    "is_playing",
    "beep",
    "tone",
    "stop_all",
    "set_volume",
];

pub fn audio_export_set() -> HashSet<String> {
    AUDIO_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_audio_function(name: &str) -> bool {
    AUDIO_EXPORTS.contains(&name)
}

pub fn call_audio(name: &str, values: &[Value], from_file: &Path) -> Result<Value> {
    match name {
        "play" => audio_play(values, from_file),
        "stop" => audio_stop(values),
        "pause" => audio_pause(values),
        "resume" => audio_resume(values),
        "volume" => audio_volume(values),
        "is_playing" => audio_is_playing(values),
        "beep" => audio_beep(values),
        "tone" => audio_tone(values),
        "stop_all" => audio_stop_all(values),
        "set_volume" => audio_set_volume(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `audio`"),
            1,
            1,
        )),
    }
}

struct SoundEntry {
    sink: Sink,
    volume: f32,
}

struct AudioRegistry {
    stream: Option<OutputStream>,
    handle: Option<OutputStreamHandle>,
    next_id: i64,
    sounds: HashMap<i64, SoundEntry>,
    master_volume: f32,
}

impl AudioRegistry {
    fn new() -> Self {
        Self {
            stream: None,
            handle: None,
            next_id: 1,
            sounds: HashMap::new(),
            master_volume: 1.0,
        }
    }

    fn ensure_device(&mut self) -> Result<&OutputStreamHandle> {
        if self.handle.is_none() {
            let (stream, handle) = OutputStream::try_default().map_err(|e| {
                VantaError::new(format!("audio: no output device: {e}"), 1, 1)
            })?;
            self.stream = Some(stream);
            self.handle = Some(handle);
        }
        Ok(self.handle.as_ref().expect("handle set above"))
    }

    fn new_sink(&mut self) -> Result<(i64, Sink)> {
        let master = self.master_volume;
        let handle = self.ensure_device()?.clone();
        let sink = Sink::try_new(&handle).map_err(|e| {
            VantaError::new(format!("audio: could not open sink: {e}"), 1, 1)
        })?;
        sink.set_volume(master);
        let id = self.next_id;
        self.next_id += 1;
        Ok((id, sink))
    }

    fn apply_volume(&self, sink: &Sink, local: f32) {
        sink.set_volume((local * self.master_volume).clamp(0.0, 1.0));
    }
}

thread_local! {
    // OutputStream / Sink are !Send; interpreter is single-threaded so TLS is fine.
    static REGISTRY: RefCell<AudioRegistry> = RefCell::new(AudioRegistry::new());
}

fn with_registry<F, R>(f: F) -> Result<R>
where
    F: FnOnce(&mut AudioRegistry) -> Result<R>,
{
    REGISTRY.with(|cell| {
        let mut reg = cell.borrow_mut();
        f(&mut reg)
    })
}

fn sound_handle(id: i64) -> Value {
    let mut fields = HashMap::new();
    fields.insert("id".into(), Value::Number(id));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn as_sound_id(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Object { fields, .. } => match fields.get("id") {
            Some(Value::Number(n)) => Ok(*n),
            Some(other) => Err(VantaError::new(
                format!(
                    "`{name}` sound handle field `id` expected int, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
            None => Err(VantaError::new(
                format!("`{name}` expected sound handle with `id` field"),
                1,
                1,
            )),
        },
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected sound handle object, got `{}`",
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

fn as_number(name: &str, value: &Value) -> Result<f64> {
    match value {
        Value::Number(n) => Ok(*n as f64),
        Value::Float(n) => Ok(*n),
        other => Err(VantaError::new(
            format!("`{name}` expected `number`, got `{}`", other.type_name()),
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

fn as_object_fields<'a>(
    name: &str,
    value: &'a Value,
) -> Result<&'a HashMap<String, Value>> {
    match value {
        Value::Object { fields, .. } => Ok(fields),
        other => Err(VantaError::new(
            format!("`{name}` expected object, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn resolve_path(from_file: &Path, path: &str) -> PathBuf {
    let p = PathBuf::from(path);
    if p.is_absolute() {
        return p;
    }
    let base = from_file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    base.join(p)
}

fn resolve_existing(name: &str, from_file: &Path, path: &str) -> Result<PathBuf> {
    let full = resolve_path(from_file, path);
    full.canonicalize()
        .map_err(|e| VantaError::new(format!("`{name}` `{path}`: {e}"), 1, 1))
}

fn parse_play_options(name: &str, value: &Value) -> Result<(bool, f32)> {
    let fields = as_object_fields(name, value)?;
    let mut looping = false;
    let mut volume = 1.0_f32;
    if let Some(v) = fields.get("loop") {
        looping = as_bool(name, v)?;
    }
    if let Some(v) = fields.get("volume") {
        let n = as_number(name, v)?;
        if !(0.0..=1.0).contains(&n) {
            return Err(VantaError::new(
                format!("`{name}` volume must be between 0 and 1"),
                1,
                1,
            ));
        }
        volume = n as f32;
    }
    for key in fields.keys() {
        if key != "loop" && key != "volume" {
            return Err(VantaError::new(
                format!("`{name}` unknown option `{key}` (expected loop, volume)"),
                1,
                1,
            ));
        }
    }
    Ok((looping, volume))
}

fn parse_tone_options(name: &str, value: &Value) -> Result<f32> {
    let fields = as_object_fields(name, value)?;
    let mut volume = 0.2_f32;
    if let Some(v) = fields.get("volume") {
        let n = as_number(name, v)?;
        if !(0.0..=1.0).contains(&n) {
            return Err(VantaError::new(
                format!("`{name}` volume must be between 0 and 1"),
                1,
                1,
            ));
        }
        volume = n as f32;
    }
    for key in fields.keys() {
        if key != "volume" {
            return Err(VantaError::new(
                format!("`{name}` unknown option `{key}` (expected volume)"),
                1,
                1,
            ));
        }
    }
    Ok(volume)
}

fn sine_source(freq: f32, duration: f64, volume: f32) -> impl Source<Item = f32> {
    SineWave::new(freq)
        .take_duration(Duration::from_secs_f64(duration.max(0.0)))
        .amplify(volume.clamp(0.0, 1.0))
}

fn audio_play(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("audio.play", values, 1, 2)?;
    let path = as_string("audio.play", &values[0])?;
    let (looping, local_volume) = if values.len() == 2 {
        parse_play_options("audio.play", &values[1])?
    } else {
        (false, 1.0)
    };
    let resolved = resolve_existing("audio.play", from_file, &path)?;
    let file = File::open(&resolved).map_err(|e| {
        VantaError::new(format!("`audio.play` `{path}`: {e}"), 1, 1)
    })?;
    let decoder = Decoder::new(BufReader::new(file)).map_err(|e| {
        VantaError::new(format!("`audio.play` `{path}`: decode error: {e}"), 1, 1)
    })?;

    with_registry(|reg| {
        let (id, sink) = reg.new_sink()?;
        reg.apply_volume(&sink, local_volume);
        if looping {
            sink.append(decoder.repeat_infinite());
        } else {
            sink.append(decoder);
        }
        reg.sounds.insert(
            id,
            SoundEntry {
                sink,
                volume: local_volume,
            },
        );
        Ok(sound_handle(id))
    })
}

fn audio_stop(values: &[Value]) -> Result<Value> {
    expect_arity("audio.stop", values, 1, 1)?;
    let id = as_sound_id("audio.stop", &values[0])?;
    with_registry(|reg| {
        if let Some(entry) = reg.sounds.remove(&id) {
            entry.sink.stop();
        }
        Ok(Value::Null)
    })
}

fn audio_pause(values: &[Value]) -> Result<Value> {
    expect_arity("audio.pause", values, 1, 1)?;
    let id = as_sound_id("audio.pause", &values[0])?;
    with_registry(|reg| {
        let entry = reg.sounds.get(&id).ok_or_else(|| {
            VantaError::new(format!("audio: unknown sound id `{id}`"), 1, 1)
        })?;
        entry.sink.pause();
        Ok(Value::Null)
    })
}

fn audio_resume(values: &[Value]) -> Result<Value> {
    expect_arity("audio.resume", values, 1, 1)?;
    let id = as_sound_id("audio.resume", &values[0])?;
    with_registry(|reg| {
        let entry = reg.sounds.get(&id).ok_or_else(|| {
            VantaError::new(format!("audio: unknown sound id `{id}`"), 1, 1)
        })?;
        entry.sink.play();
        Ok(Value::Null)
    })
}

fn audio_volume(values: &[Value]) -> Result<Value> {
    expect_arity("audio.volume", values, 2, 2)?;
    let id = as_sound_id("audio.volume", &values[0])?;
    let level = as_number("audio.volume", &values[1])?;
    if !(0.0..=1.0).contains(&level) {
        return Err(VantaError::new(
            "`audio.volume` level must be between 0 and 1",
            1,
            1,
        ));
    }
    let local = level as f32;
    with_registry(|reg| {
        let master = reg.master_volume;
        let entry = reg.sounds.get_mut(&id).ok_or_else(|| {
            VantaError::new(format!("audio: unknown sound id `{id}`"), 1, 1)
        })?;
        entry.volume = local;
        entry
            .sink
            .set_volume((local * master).clamp(0.0, 1.0));
        Ok(Value::Null)
    })
}

fn audio_is_playing(values: &[Value]) -> Result<Value> {
    expect_arity("audio.is_playing", values, 1, 1)?;
    let id = as_sound_id("audio.is_playing", &values[0])?;
    with_registry(|reg| {
        let playing = match reg.sounds.get(&id) {
            Some(entry) => !entry.sink.empty() && !entry.sink.is_paused(),
            None => false,
        };
        Ok(Value::Bool(playing))
    })
}

fn audio_beep(values: &[Value]) -> Result<Value> {
    expect_arity("audio.beep", values, 2, 3)?;
    let freq = as_number("audio.beep", &values[0])?;
    let duration = as_number("audio.beep", &values[1])?;
    if freq <= 0.0 {
        return Err(VantaError::new(
            "`audio.beep` frequency must be positive",
            1,
            1,
        ));
    }
    if duration < 0.0 {
        return Err(VantaError::new(
            "`audio.beep` duration must be non-negative",
            1,
            1,
        ));
    }
    let volume = if values.len() == 3 {
        parse_tone_options("audio.beep", &values[2])?
    } else {
        0.2
    };

    with_registry(|reg| {
        let handle = reg.ensure_device()?.clone();
        let sink = Sink::try_new(&handle).map_err(|e| {
            VantaError::new(format!("audio: could not open sink: {e}"), 1, 1)
        })?;
        reg.apply_volume(&sink, 1.0);
        sink.append(sine_source(freq as f32, duration, volume));
        sink.sleep_until_end();
        Ok(Value::Null)
    })
}

fn audio_tone(values: &[Value]) -> Result<Value> {
    expect_arity("audio.tone", values, 2, 3)?;
    let freq = as_number("audio.tone", &values[0])?;
    let duration = as_number("audio.tone", &values[1])?;
    if freq <= 0.0 {
        return Err(VantaError::new(
            "`audio.tone` frequency must be positive",
            1,
            1,
        ));
    }
    if duration < 0.0 {
        return Err(VantaError::new(
            "`audio.tone` duration must be non-negative",
            1,
            1,
        ));
    }
    let volume = if values.len() == 3 {
        parse_tone_options("audio.tone", &values[2])?
    } else {
        0.2
    };

    with_registry(|reg| {
        let (id, sink) = reg.new_sink()?;
        reg.apply_volume(&sink, 1.0);
        sink.append(sine_source(freq as f32, duration, volume));
        reg.sounds.insert(
            id,
            SoundEntry {
                sink,
                volume: 1.0,
            },
        );
        Ok(sound_handle(id))
    })
}

fn audio_stop_all(values: &[Value]) -> Result<Value> {
    expect_arity("audio.stop_all", values, 0, 0)?;
    with_registry(|reg| {
        for (_, entry) in reg.sounds.drain() {
            entry.sink.stop();
        }
        Ok(Value::Null)
    })
}

fn audio_set_volume(values: &[Value]) -> Result<Value> {
    expect_arity("audio.set_volume", values, 1, 1)?;
    let level = as_number("audio.set_volume", &values[0])?;
    if !(0.0..=1.0).contains(&level) {
        return Err(VantaError::new(
            "`audio.set_volume` level must be between 0 and 1",
            1,
            1,
        ));
    }
    let master = level as f32;
    with_registry(|reg| {
        reg.master_volume = master;
        for entry in reg.sounds.values() {
            entry
                .sink
                .set_volume((entry.volume * master).clamp(0.0, 1.0));
        }
        Ok(Value::Null)
    })
}
