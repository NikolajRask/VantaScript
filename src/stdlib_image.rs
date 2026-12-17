//! Native `image` stdlib module.
//!
//! Import with:
//! ```vnt
//! import image from "image"
//! var img = image.create(64, 64, 0xff0000)
//! image.save(img, "out.png")
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use image::imageops::{self, FilterType};
use image::{Rgb, RgbImage};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const IMAGE_MODULE_KEY: &str = "vanta:stdlib:image";

pub const IMAGE_EXPORTS: &[&str] = &[
    "create", "open", "save", "close", "copy", "size", "get", "set", "fill", "blit", "resize",
    "crop", "flip", "rotate", "draw",
];

pub fn image_export_set() -> HashSet<String> {
    IMAGE_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_image_function(name: &str) -> bool {
    IMAGE_EXPORTS.contains(&name)
}

pub fn call_image(name: &str, values: &[Value], from_file: &Path) -> Result<Value> {
    match name {
        "create" => image_create(values),
        "open" => image_open(values, from_file),
        "save" => image_save(values, from_file),
        "close" => image_close(values),
        "copy" => image_copy(values),
        "size" => image_size(values),
        "get" => image_get(values),
        "set" => image_set(values),
        "fill" => image_fill(values),
        "blit" => image_blit(values),
        "resize" => image_resize(values),
        "crop" => image_crop(values),
        "flip" => image_flip(values),
        "rotate" => image_rotate(values),
        "draw" => image_draw(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `image`"),
            1,
            1,
        )),
    }
}

// ─── Registry ────────────────────────────────────────────────────────────────

struct ImageState {
    width: usize,
    height: usize,
    buffer: Vec<u32>,
}

struct ImageRegistry {
    next_id: i64,
    images: HashMap<i64, ImageState>,
}

impl ImageRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            images: HashMap::new(),
        }
    }
}

thread_local! {
    static REGISTRY: RefCell<ImageRegistry> = RefCell::new(ImageRegistry::new());
}

fn with_registry<F, R>(f: F) -> Result<R>
where
    F: FnOnce(&mut ImageRegistry) -> Result<R>,
{
    REGISTRY.with(|cell| {
        let mut reg = cell.borrow_mut();
        f(&mut reg)
    })
}

fn with_image<F, R>(id: i64, f: F) -> Result<R>
where
    F: FnOnce(&mut ImageState) -> Result<R>,
{
    with_registry(|reg| {
        let img = reg.images.get_mut(&id).ok_or_else(|| {
            VantaError::new(format!("image: unknown image id `{id}`"), 1, 1)
        })?;
        f(img)
    })
}

fn insert_image(width: usize, height: usize, buffer: Vec<u32>) -> Result<Value> {
    with_registry(|reg| {
        let id = reg.next_id;
        reg.next_id += 1;
        reg.images.insert(
            id,
            ImageState {
                width,
                height,
                buffer,
            },
        );
        Ok(image_handle(id))
    })
}

fn image_handle(id: i64) -> Value {
    let mut fields = HashMap::new();
    fields.insert("id".into(), Value::Number(id));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn as_image_id(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Object { fields, .. } => match fields.get("id") {
            Some(Value::Number(n)) => Ok(*n),
            Some(other) => Err(VantaError::new(
                format!(
                    "`{name}` image handle field `id` expected int, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
            None => Err(VantaError::new(
                format!("`{name}` expected image handle with `id` field"),
                1,
                1,
            )),
        },
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected image handle object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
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
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(VantaError::new(
            format!("`{name}` expected `#RRGGBB` color string, got `{s}`"),
            1,
            1,
        ));
    }
    u32::from_str_radix(hex, 16).map_err(|_| {
        VantaError::new(
            format!("`{name}` expected `#RRGGBB` color string, got `{s}`"),
            1,
            1,
        )
    })
}

fn as_positive_size(name: &str, value: &Value, label: &str) -> Result<usize> {
    let n = as_i64(name, value)?;
    if n <= 0 {
        return Err(VantaError::new(
            format!("`{name}` {label} must be > 0, got {n}"),
            1,
            1,
        ));
    }
    Ok(n as usize)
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

fn pixel_index(name: &str, img: &ImageState, x: i64, y: i64) -> Result<usize> {
    if x < 0 || y < 0 || x as usize >= img.width || y as usize >= img.height {
        return Err(VantaError::new(
            format!(
                "`{name}` pixel ({x}, {y}) out of bounds for {}x{}",
                img.width, img.height
            ),
            1,
            1,
        ));
    }
    Ok(y as usize * img.width + x as usize)
}

fn buffer_to_rgb(buffer: &[u32], width: usize, height: usize) -> RgbImage {
    let mut rgb = RgbImage::new(width as u32, height as u32);
    for y in 0..height {
        for x in 0..width {
            let px = buffer[y * width + x];
            let r = ((px >> 16) & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let b = (px & 0xFF) as u8;
            rgb.put_pixel(x as u32, y as u32, Rgb([r, g, b]));
        }
    }
    rgb
}

fn rgb_to_buffer(rgb: &RgbImage) -> (usize, usize, Vec<u32>) {
    let width = rgb.width() as usize;
    let height = rgb.height() as usize;
    let mut buffer = Vec::with_capacity(width * height);
    for pixel in rgb.pixels() {
        let [r, g, b] = pixel.0;
        buffer.push(((r as u32) << 16) | ((g as u32) << 8) | (b as u32));
    }
    (width, height, buffer)
}

fn blit_buffers(
    dst: &mut [u32],
    dst_w: usize,
    dst_h: usize,
    src: &[u32],
    src_w: usize,
    src_h: usize,
    dst_x: i64,
    dst_y: i64,
) {
    for sy in 0..src_h {
        for sx in 0..src_w {
            let dx = dst_x + sx as i64;
            let dy = dst_y + sy as i64;
            if dx < 0 || dy < 0 {
                continue;
            }
            let dx = dx as usize;
            let dy = dy as usize;
            if dx >= dst_w || dy >= dst_h {
                continue;
            }
            dst[dy * dst_w + dx] = src[sy * src_w + sx];
        }
    }
}

fn clone_image_state(img: &ImageState) -> ImageState {
    ImageState {
        width: img.width,
        height: img.height,
        buffer: img.buffer.clone(),
    }
}

// ─── Exports ─────────────────────────────────────────────────────────────────

fn image_create(values: &[Value]) -> Result<Value> {
    expect_arity("image.create", values, 2, 3)?;
    let width = as_positive_size("image.create", &values[0], "width")?;
    let height = as_positive_size("image.create", &values[1], "height")?;
    let color = if values.len() == 3 {
        as_color("image.create", &values[2])?
    } else {
        0x000000
    };
    let buffer = vec![color; width * height];
    insert_image(width, height, buffer)
}

fn image_open(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("image.open", values, 1, 1)?;
    let path = as_string("image.open", &values[0])?;
    let resolved = resolve_path(from_file, &path);
    let dyn_img = image::open(&resolved).map_err(|e| {
        VantaError::new(
            format!("`image.open` failed for `{}`: {e}", resolved.display()),
            1,
            1,
        )
    })?;
    let rgb = dyn_img.to_rgb8();
    let (width, height, buffer) = rgb_to_buffer(&rgb);
    insert_image(width, height, buffer)
}

fn image_save(values: &[Value], from_file: &Path) -> Result<Value> {
    expect_arity("image.save", values, 2, 2)?;
    let id = as_image_id("image.save", &values[0])?;
    let path = as_string("image.save", &values[1])?;
    let resolved = resolve_path(from_file, &path);
    let lower = path.to_ascii_lowercase();
    if !(lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg")) {
        return Err(VantaError::new(
            "`image.save` path must end with `.png`, `.jpg`, or `.jpeg`",
            1,
            1,
        ));
    }
    with_image(id, |img| {
        let rgb = buffer_to_rgb(&img.buffer, img.width, img.height);
        rgb.save(&resolved).map_err(|e| {
            VantaError::new(
                format!("`image.save` failed for `{}`: {e}", resolved.display()),
                1,
                1,
            )
        })?;
        Ok(Value::Null)
    })
}

fn image_close(values: &[Value]) -> Result<Value> {
    expect_arity("image.close", values, 1, 1)?;
    let id = as_image_id("image.close", &values[0])?;
    with_registry(|reg| {
        if reg.images.remove(&id).is_none() {
            return Err(VantaError::new(
                format!("image: unknown image id `{id}`"),
                1,
                1,
            ));
        }
        Ok(Value::Null)
    })
}

fn image_copy(values: &[Value]) -> Result<Value> {
    expect_arity("image.copy", values, 1, 1)?;
    let id = as_image_id("image.copy", &values[0])?;
    let cloned = with_image(id, |img| Ok(clone_image_state(img)))?;
    insert_image(cloned.width, cloned.height, cloned.buffer)
}

fn image_size(values: &[Value]) -> Result<Value> {
    expect_arity("image.size", values, 1, 1)?;
    let id = as_image_id("image.size", &values[0])?;
    with_image(id, |img| {
        let mut fields = HashMap::new();
        fields.insert("width".into(), Value::Number(img.width as i64));
        fields.insert("height".into(), Value::Number(img.height as i64));
        Ok(Value::Object {
            fields,
            interface_name: None,
            blueprint_name: None,
        })
    })
}

fn image_get(values: &[Value]) -> Result<Value> {
    expect_arity("image.get", values, 3, 3)?;
    let id = as_image_id("image.get", &values[0])?;
    let x = as_i64("image.get", &values[1])?;
    let y = as_i64("image.get", &values[2])?;
    with_image(id, |img| {
        let idx = pixel_index("image.get", img, x, y)?;
        Ok(Value::Number(img.buffer[idx] as i64))
    })
}

fn image_set(values: &[Value]) -> Result<Value> {
    expect_arity("image.set", values, 4, 4)?;
    let id = as_image_id("image.set", &values[0])?;
    let x = as_i64("image.set", &values[1])?;
    let y = as_i64("image.set", &values[2])?;
    let color = as_color("image.set", &values[3])?;
    with_image(id, |img| {
        let idx = pixel_index("image.set", img, x, y)?;
        img.buffer[idx] = color;
        Ok(Value::Null)
    })
}

fn image_fill(values: &[Value]) -> Result<Value> {
    expect_arity("image.fill", values, 2, 2)?;
    let id = as_image_id("image.fill", &values[0])?;
    let color = as_color("image.fill", &values[1])?;
    with_image(id, |img| {
        for px in img.buffer.iter_mut() {
            *px = color;
        }
        Ok(Value::Null)
    })
}

fn image_blit(values: &[Value]) -> Result<Value> {
    expect_arity("image.blit", values, 4, 4)?;
    let dst_id = as_image_id("image.blit", &values[0])?;
    let src_id = as_image_id("image.blit", &values[1])?;
    let x = as_i64("image.blit", &values[2])?;
    let y = as_i64("image.blit", &values[3])?;
    if dst_id == src_id {
        return Err(VantaError::new(
            "`image.blit` destination and source must be different images",
            1,
            1,
        ));
    }
    let (src_w, src_h, src_buf) = with_image(src_id, |src| {
        Ok((src.width, src.height, src.buffer.clone()))
    })?;
    with_image(dst_id, |dst| {
        blit_buffers(
            &mut dst.buffer,
            dst.width,
            dst.height,
            &src_buf,
            src_w,
            src_h,
            x,
            y,
        );
        Ok(Value::Null)
    })
}

fn image_resize(values: &[Value]) -> Result<Value> {
    expect_arity("image.resize", values, 3, 3)?;
    let id = as_image_id("image.resize", &values[0])?;
    let width = as_positive_size("image.resize", &values[1], "width")?;
    let height = as_positive_size("image.resize", &values[2], "height")?;
    let (src_w, src_h, src_buf) = with_image(id, |img| {
        Ok((img.width, img.height, img.buffer.clone()))
    })?;
    let rgb = buffer_to_rgb(&src_buf, src_w, src_h);
    let resized = imageops::resize(&rgb, width as u32, height as u32, FilterType::Nearest);
    let (w, h, buffer) = rgb_to_buffer(&resized);
    insert_image(w, h, buffer)
}

fn image_crop(values: &[Value]) -> Result<Value> {
    expect_arity("image.crop", values, 5, 5)?;
    let id = as_image_id("image.crop", &values[0])?;
    let x = as_i64("image.crop", &values[1])?;
    let y = as_i64("image.crop", &values[2])?;
    let width = as_positive_size("image.crop", &values[3], "width")?;
    let height = as_positive_size("image.crop", &values[4], "height")?;
    if x < 0 || y < 0 {
        return Err(VantaError::new(
            format!("`image.crop` origin must be non-negative, got ({x}, {y})"),
            1,
            1,
        ));
    }
    let (src_w, src_h, src_buf) = with_image(id, |img| {
        Ok((img.width, img.height, img.buffer.clone()))
    })?;
    let x = x as usize;
    let y = y as usize;
    if x.saturating_add(width) > src_w || y.saturating_add(height) > src_h {
        return Err(VantaError::new(
            format!(
                "`image.crop` rectangle ({x}, {y}, {width}, {height}) out of bounds for {src_w}x{src_h}"
            ),
            1,
            1,
        ));
    }
    let mut buffer = Vec::with_capacity(width * height);
    for row in y..(y + height) {
        let start = row * src_w + x;
        buffer.extend_from_slice(&src_buf[start..start + width]);
    }
    insert_image(width, height, buffer)
}

fn image_flip(values: &[Value]) -> Result<Value> {
    expect_arity("image.flip", values, 2, 2)?;
    let id = as_image_id("image.flip", &values[0])?;
    let axis = as_string("image.flip", &values[1])?;
    let (src_w, src_h, src_buf) = with_image(id, |img| {
        Ok((img.width, img.height, img.buffer.clone()))
    })?;
    let rgb = buffer_to_rgb(&src_buf, src_w, src_h);
    let flipped = match axis.as_str() {
        "h" => imageops::flip_horizontal(&rgb),
        "v" => imageops::flip_vertical(&rgb),
        "hv" | "vh" => {
            let h = imageops::flip_horizontal(&rgb);
            imageops::flip_vertical(&h)
        }
        other => {
            return Err(VantaError::new(
                format!("`image.flip` axis must be \"h\", \"v\", or \"hv\", got `{other}`"),
                1,
                1,
            ));
        }
    };
    let (w, h, buffer) = rgb_to_buffer(&flipped);
    insert_image(w, h, buffer)
}

fn image_rotate(values: &[Value]) -> Result<Value> {
    expect_arity("image.rotate", values, 2, 2)?;
    let id = as_image_id("image.rotate", &values[0])?;
    let degrees = as_i64("image.rotate", &values[1])?;
    let normalized = degrees.rem_euclid(360);
    if normalized % 90 != 0 {
        return Err(VantaError::new(
            format!(
                "`image.rotate` degrees must be a multiple of 90, got {degrees}"
            ),
            1,
            1,
        ));
    }
    let (src_w, src_h, src_buf) = with_image(id, |img| {
        Ok((img.width, img.height, img.buffer.clone()))
    })?;
    let rgb = buffer_to_rgb(&src_buf, src_w, src_h);
    let rotated = match normalized {
        0 => rgb,
        90 => imageops::rotate90(&rgb),
        180 => imageops::rotate180(&rgb),
        270 => imageops::rotate270(&rgb),
        _ => unreachable!("normalized to 0/90/180/270"),
    };
    let (w, h, buffer) = rgb_to_buffer(&rotated);
    insert_image(w, h, buffer)
}

fn image_draw(values: &[Value]) -> Result<Value> {
    expect_arity("image.draw", values, 4, 4)?;
    let win_id = as_window_id("image.draw", &values[0])?;
    let img_id = as_image_id("image.draw", &values[1])?;
    let x = as_i64("image.draw", &values[2])?;
    let y = as_i64("image.draw", &values[3])?;
    let (width, height, buffer) = with_image(img_id, |img| {
        Ok((img.width, img.height, img.buffer.clone()))
    })?;
    crate::stdlib_gui::blit_rgb(win_id, x, y, &buffer, width, height)?;
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn clear_registry() {
        let _ = with_registry(|reg| {
            reg.images.clear();
            reg.next_id = 1;
            Ok(())
        });
    }

    #[test]
    fn create_set_get_roundtrip() {
        clear_registry();
        let img = image_create(&[
            Value::Number(2),
            Value::Number(2),
            Value::Number(0x112233),
        ])
        .unwrap();
        image_set(&[
            img.clone(),
            Value::Number(1),
            Value::Number(0),
            Value::Number(0xaabbcc),
        ])
        .unwrap();
        let px = image_get(&[img.clone(), Value::Number(1), Value::Number(0)]).unwrap();
        assert_eq!(px, Value::Number(0xaabbcc));
        let size = image_size(&[img]).unwrap();
        match size {
            Value::Object { fields, .. } => {
                assert_eq!(fields.get("width"), Some(&Value::Number(2)));
                assert_eq!(fields.get("height"), Some(&Value::Number(2)));
            }
            other => panic!("expected size object, got {other:?}"),
        }
    }

    #[test]
    fn save_open_png_roundtrip() {
        clear_registry();
        let dir = std::env::temp_dir().join("vanta_image_test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("roundtrip.png");
        let path_str = path.to_string_lossy().to_string();

        let img = image_create(&[
            Value::Number(3),
            Value::Number(2),
            Value::Number(0x010203),
        ])
        .unwrap();
        image_set(&[
            img.clone(),
            Value::Number(2),
            Value::Number(1),
            Value::Number(0xfefefe),
        ])
        .unwrap();
        image_save(
            &[img, Value::String(path_str.clone())],
            Path::new("/tmp/script.vnt"),
        )
        .unwrap();

        let loaded = image_open(&[Value::String(path_str)], Path::new("/tmp/script.vnt")).unwrap();
        let px = image_get(&[loaded, Value::Number(2), Value::Number(1)]).unwrap();
        assert_eq!(px, Value::Number(0xfefefe));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn resize_crop_flip_rotate_blit() {
        clear_registry();
        let img = image_create(&[
            Value::Number(4),
            Value::Number(2),
            Value::Number(0x000000),
        ])
        .unwrap();
        image_set(&[
            img.clone(),
            Value::Number(0),
            Value::Number(0),
            Value::Number(0xff0000),
        ])
        .unwrap();
        image_set(&[
            img.clone(),
            Value::Number(3),
            Value::Number(1),
            Value::Number(0x00ff00),
        ])
        .unwrap();

        let resized = image_resize(&[img.clone(), Value::Number(2), Value::Number(1)]).unwrap();
        match image_size(&[resized.clone()]).unwrap() {
            Value::Object { fields, .. } => {
                assert_eq!(fields.get("width"), Some(&Value::Number(2)));
                assert_eq!(fields.get("height"), Some(&Value::Number(1)));
            }
            other => panic!("expected size object, got {other:?}"),
        }

        let cropped = image_crop(&[
            img.clone(),
            Value::Number(3),
            Value::Number(1),
            Value::Number(1),
            Value::Number(1),
        ])
        .unwrap();
        assert_eq!(
            image_get(&[cropped, Value::Number(0), Value::Number(0)]).unwrap(),
            Value::Number(0x00ff00)
        );

        let flipped = image_flip(&[img.clone(), Value::String("h".into())]).unwrap();
        assert_eq!(
            image_get(&[flipped, Value::Number(3), Value::Number(0)]).unwrap(),
            Value::Number(0xff0000)
        );

        let rotated = image_rotate(&[img.clone(), Value::Number(90)]).unwrap();
        match image_size(&[rotated]).unwrap() {
            Value::Object { fields, .. } => {
                assert_eq!(fields.get("width"), Some(&Value::Number(2)));
                assert_eq!(fields.get("height"), Some(&Value::Number(4)));
            }
            other => panic!("expected size object, got {other:?}"),
        }

        let dst = image_create(&[Value::Number(4), Value::Number(2), Value::Number(0)]).unwrap();
        let src = image_create(&[
            Value::Number(1),
            Value::Number(1),
            Value::Number(0xffffff),
        ])
        .unwrap();
        image_blit(&[
            dst.clone(),
            src,
            Value::Number(1),
            Value::Number(1),
        ])
        .unwrap();
        assert_eq!(
            image_get(&[dst, Value::Number(1), Value::Number(1)]).unwrap(),
            Value::Number(0xffffff)
        );
    }

    #[test]
    fn rotate_rejects_non_multiples() {
        clear_registry();
        let img = image_create(&[Value::Number(1), Value::Number(1)]).unwrap();
        let err = image_rotate(&[img, Value::Number(45)]).unwrap_err();
        assert!(err.to_string().contains("multiple of 90"));
    }
}
