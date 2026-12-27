use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use fontdue::{Font, FontSettings, Metrics};

const FONT_BYTES: &[u8] = include_bytes!("../assets/font.ttf");
const BASE_FONT_PX: f32 = 14.5;

static FONT: OnceLock<Font> = OnceLock::new();
static GLYPH_CACHE: OnceLock<Mutex<HashMap<(char, u32), (Metrics, Vec<u8>)>>> = OnceLock::new();

fn font() -> &'static Font {
    FONT.get_or_init(|| {
        Font::from_bytes(FONT_BYTES, FontSettings::default())
            .expect("embedded font.ttf failed to load")
    })
}

fn cache() -> &'static Mutex<HashMap<(char, u32), (Metrics, Vec<u8>)>> {
    GLYPH_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn px_size_for_scale(scale: usize) -> f32 {
    BASE_FONT_PX * (scale.max(1) as f32)
}

fn glyph_data(ch: char, px: f32) -> (Metrics, Vec<u8>) {
    let key = (ch, px.to_bits());
    let mut guard = cache().lock().unwrap();
    if let Some(entry) = guard.get(&key) {
        return entry.clone();
    }
    let data = font().rasterize(ch, px);
    guard.insert(key, data.clone());
    data
}

pub fn text_width(text: &str, scale: usize) -> i32 {
    let px = px_size_for_scale(scale);
    let f = font();
    let mut w = 0.0f32;
    for ch in text.chars() {
        w += f.metrics(ch, px).advance_width;
    }
    w.ceil() as i32
}

pub fn text_height(scale: usize) -> i32 {
    px_size_for_scale(scale).ceil() as i32
}

/// Rasterizes smooth anti-aliased TrueType text, calling `plot(x, y, coverage_u8)`.
pub fn rasterize_text<F>(origin_x: i32, origin_y: i32, text: &str, scale: usize, mut plot: F)
where
    F: FnMut(i32, i32, u8),
{
    let px = px_size_for_scale(scale);
    let line_metrics = font().horizontal_line_metrics(px);
    let ascent = line_metrics
        .map(|m| m.ascent)
        .unwrap_or(px * 0.8);
    let baseline_y = origin_y as f32 + ascent;

    let mut pen_x = origin_x as f32;
    for ch in text.chars() {
        let (metrics, bitmap) = glyph_data(ch, px);
        if metrics.width > 0 && metrics.height > 0 {
            let gx = (pen_x + metrics.xmin as f32).round() as i32;
            let gy = (baseline_y - metrics.height as f32 - metrics.ymin as f32).round() as i32;
            for row in 0..metrics.height {
                let row_off = row * metrics.width;
                for col in 0..metrics.width {
                    let cov = bitmap[row_off + col];
                    if cov > 0 {
                        plot(gx + col as i32, gy + row as i32, cov);
                    }
                }
            }
        }
        pen_x += metrics.advance_width;
    }
}
