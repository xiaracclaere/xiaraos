use xiara_lang::Color;

use crate::font;
use crate::scene::{
    BarPanel, ButtonItem, ElementWidget, IconWidget, MenuPanel, Scene, TextItem, WindowItem,
};
use crate::scm::{Rect, RoundedRect, TILE_SIZE};

const TILE_PIXELS: usize = TILE_SIZE * TILE_SIZE;

#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStats {
    pub dirty_tiles: usize,
    pub total_tiles: usize,
    pub pixels_rendered: usize,
    pub pixels_skipped_scm: usize,
    pub pixels_skipped_llr: usize,
}

#[derive(Debug, Clone)]
pub struct FrameOutput {
    pub dirty_rects: Vec<Rect>,
    pub rounded_rects: Vec<RoundedRect>,
    pub stats: FrameStats,
}

/// Layer-by-Layer Rendering (LLR) + Screen Cleaning Method (SCM) framebuffer renderer.
pub struct LlrRenderer {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    /// Underlying pixels captured only in unoccluded corner boxes of Vulkan-rounded elements.
    /// Alpha channel carries 1-based `RoundedRect` index (`0` = not rounded).
    pub under_pixels: Vec<u8>,
}

impl LlrRenderer {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height * 4],
            under_pixels: vec![0; width * height * 4],
        }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width == width && self.height == height {
            return;
        }
        self.width = width;
        self.height = height;
        self.pixels = vec![0; width * height * 4];
        self.under_pixels = vec![0; width * height * 4];
    }

    /// Renders only SCM-dirty tiles, walking layers strictly front-to-back:
    /// 1. Mouse Pointer Layer
    /// 2. Menu Layer (right_click -> window_menus -> notifications -> popups)
    /// 3. Bar Layer (floating_bar -> app_bar)
    /// 4. Windows Layer (front-most Z to back-most Z, windows rendered as `.xiarauielement`s!)
    /// 5. Desktop Layer (wallpaper only)
    pub fn render_frame(&mut self, scene: &mut Scene) -> FrameOutput {
        self.resize(scene.width, scene.height);
        scene.windows.sort_front_to_back();

        let total_tiles = scene.dirty.total_tiles();
        let dirty_rects = scene.dirty.dirty_rects();
        let rounded_rects = collect_rounded_rects(scene);
        let mut stats = FrameStats {
            dirty_tiles: scene.dirty.dirty_tile_count(),
            total_tiles,
            ..Default::default()
        };

        if dirty_rects.is_empty() {
            stats.pixels_skipped_scm = self.width * self.height;
            return FrameOutput {
                dirty_rects,
                rounded_rects,
                stats,
            };
        }

        let cols = scene.dirty.cols();
        let rows = scene.dirty.rows();
        let focused_input = scene.focused_input.as_deref();
        let theme_accent = scene.theme.accent;
        let theme_muted = scene.theme.muted;
        let theme_text = scene.theme.text;
        let mut tile_buf = [0u8; TILE_PIXELS * 4];
        let mut rem_alpha = [255u8; TILE_PIXELS];
        let mut under_buf = [0u8; TILE_PIXELS * 4];
        let mut under_rem_alpha = [255u8; TILE_PIXELS];
        let mut needs_under = [false; TILE_PIXELS];
        let mut corner_id = [0u8; TILE_PIXELS];

        for ty in 0..rows {
            for tx in 0..cols {
                let trect = scene.dirty.tile_rect(tx, ty);
                let tile_px_count = (trect.w * trect.h) as usize;
                if !scene.dirty.is_tile_dirty(tx, ty) {
                    stats.pixels_skipped_scm += tile_px_count;
                    continue;
                }

                tile_buf.fill(0);
                rem_alpha.fill(255);
                under_buf.fill(0);
                under_rem_alpha.fill(255);
                needs_under.fill(false);
                corner_id.fill(0);

                let mut tile = TileCanvas {
                    rect: trect,
                    rgba: &mut tile_buf,
                    rem_alpha: &mut rem_alpha,
                    under_rgba: &mut under_buf,
                    under_rem_alpha: &mut under_rem_alpha,
                    needs_under: &mut needs_under,
                    corner_id: &mut corner_id,
                    rounded_rects: &rounded_rects,
                    open_pixels: tile_px_count,
                    skipped_llr: 0,
                };

                // 1. Mouse Pointer Layer
                draw_mouse(&mut tile, scene);

                // 2. Menu Layer (right_click -> apps -> power -> window_menus -> notifications -> popups)
                if tile.open_pixels > 0 {
                    if let Some(ref m) = scene.menu.right_click_menu {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    if let Some(ref m) = scene.menu.apps_menu {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    if let Some(ref m) = scene.menu.power_menu {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    for m in &scene.menu.window_menus {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_muted);
                        if tile.open_pixels == 0 {
                            break;
                        }
                    }
                }
                if tile.open_pixels > 0 {
                    for m in &scene.menu.notifications {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_muted);
                        if tile.open_pixels == 0 {
                            break;
                        }
                    }
                }
                if tile.open_pixels > 0 {
                    for m in &scene.menu.popups {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_muted);
                        if tile.open_pixels == 0 {
                            break;
                        }
                    }
                }

                // 3. Bar Layer (floating_bar -> app_bar)
                if tile.open_pixels > 0 {
                    if let Some(ref fb) = scene.bar.floating_bar {
                        draw_bar(&mut tile, fb, focused_input, theme_accent, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    if let Some(ref ab) = scene.bar.app_bar {
                        draw_bar(&mut tile, ab, focused_input, theme_accent, theme_muted);
                    }
                }

                // 4. Standalone binary elements & icons on the Windows Layer
                if tile.open_pixels > 0 {
                    for ic in &scene.windows.top_icons {
                        draw_icon(&mut tile, 0, 0, ic);
                    }
                    for el in &scene.windows.top_elements {
                        draw_element_sharp(&mut tile, 0, 0, el, focused_input, theme_accent, theme_muted);
                    }
                }

                // 4. Windows Layer (front-most Z to back-most Z, visible only)
                if tile.open_pixels > 0 {
                    for w in &scene.windows.windows {
                        if !w.is_visible() || w.rect.intersect(trect).is_none() {
                            continue;
                        }
                        if w.resizable {
                            draw_resize_grip(&mut tile, w.rect, theme_muted);
                        }
                        draw_window_controls(&mut tile, w, theme_text, theme_muted, scene.theme.border);
                        let title_text = TextItem {
                            x: 14,
                            y: 9,
                            orig_x: 14,
                            orig_y: 9,
                            responsive: false,
                            text: w.title.clone(),
                            color: w.text_color,
                            scale: 1,
                        };
                        draw_text(&mut tile, w.rect.x, w.rect.y, &title_text);
                        for ic in &w.icons {
                            draw_icon(&mut tile, w.rect.x, w.rect.y, ic);
                        }
                        for el in &w.elements {
                            draw_element_sharp(
                                &mut tile,
                                w.rect.x,
                                w.rect.y,
                                el,
                                focused_input,
                                theme_accent,
                                theme_muted,
                            );
                        }
                        for b in &w.buttons {
                            draw_button(&mut tile, w.rect.x, w.rect.y, b);
                        }
                        for t in &w.texts {
                            draw_text(&mut tile, w.rect.x, w.rect.y, t);
                        }
                        for p in &w.panels {
                            let pox = w.rect.x + p.rect.x;
                            let poy = w.rect.y + p.rect.y;
                            for ic in &p.icons {
                                draw_icon(&mut tile, pox, poy, ic);
                            }
                            for el in &p.elements {
                                draw_element_sharp(
                                    &mut tile,
                                    pox,
                                    poy,
                                    el,
                                    focused_input,
                                    theme_accent,
                                    theme_muted,
                                );
                            }
                            for b in &p.buttons {
                                draw_button(&mut tile, pox, poy, b);
                            }
                            for t in &p.texts {
                                draw_text(&mut tile, pox, poy, t);
                            }
                            let pr = Rect::new(pox, poy, p.rect.w, p.rect.h);
                            if let Some(bc) = p.border {
                                draw_rounded_border(&mut tile, pr, p.radius, bc);
                            }
                            draw_rounded_rect(&mut tile, pr, p.radius, p.color);
                        }

                        // Window frame itself: rendered as a `.xiarauielement` skin when available!
                        if let Some(ref skin) = w.skin {
                            draw_element_sharp(
                                &mut tile,
                                w.rect.x,
                                w.rect.y,
                                skin,
                                None,
                                theme_accent,
                                theme_muted,
                            );
                        } else {
                            let tb = w.titlebar_rect();
                            draw_rect(&mut tile, tb, w.title_color);
                            if let Some(bc) = w.border {
                                draw_rounded_border(&mut tile, w.rect, w.radius, bc);
                            }
                            draw_rounded_rect(&mut tile, w.rect, w.radius, w.color);
                        }

                        if tile.open_pixels == 0 {
                            break;
                        }
                    }
                }

                // 5. Desktop Layer (wallpaper only fills remaining uncovered pixels)
                if tile.open_pixels > 0 {
                    draw_desktop(&mut tile, scene);
                }

                // Optional SCM debug outline on dirty tile borders
                if scene.scm_debug {
                    let tw = trect.w as usize;
                    let th = trect.h as usize;
                    for ly in 0..th {
                        for lx in 0..tw {
                            if lx == 0 || ly == 0 {
                                let i = (ly * TILE_SIZE + lx) * 4;
                                tile.rgba[i] = 249;
                                tile.rgba[i + 1] = 115;
                                tile.rgba[i + 2] = 22;
                                tile.rgba[i + 3] = 255;
                            }
                        }
                    }
                }

                // Blit tile (and under_pixels for corner boxes) into main framebuffers
                let tw = trect.w as usize;
                let th = trect.h as usize;
                for ly in 0..th {
                    let dst_y = trect.y as usize + ly;
                    let dst_start = (dst_y * self.width + trect.x as usize) * 4;
                    let src_start = ly * TILE_SIZE * 4;
                    self.pixels[dst_start..dst_start + tw * 4]
                        .copy_from_slice(&tile.rgba[src_start..src_start + tw * 4]);
                    for lx in 0..tw {
                        let idx = ly * TILE_SIZE + lx;
                        let off = dst_start + lx * 4;
                        let soff = idx * 4;
                        if tile.needs_under[idx] {
                            self.under_pixels[off..off + 3]
                                .copy_from_slice(&tile.under_rgba[soff..soff + 3]);
                        } else {
                            self.under_pixels[off..off + 3]
                                .copy_from_slice(&tile.rgba[soff..soff + 3]);
                        }
                        self.under_pixels[off + 3] = tile.corner_id[idx];
                    }
                }

                stats.pixels_rendered += tile_px_count;
                stats.pixels_skipped_llr += tile.skipped_llr;
            }
        }

        scene.dirty.clear();
        FrameOutput {
            dirty_rects,
            rounded_rects,
            stats,
        }
    }
}

fn collect_rounded_rects(scene: &Scene) -> Vec<RoundedRect> {
    let mut list = Vec::new();
    let push_el = |list: &mut Vec<RoundedRect>, el: &ElementWidget, ox: i32, oy: i32| {
        if el.radius > 0 {
            let clamped_r = el.radius.min(el.rect.w / 2).min(el.rect.h / 2).max(0) as f32;
            let (bw, bc) = match el.border_color {
                Some(c) => (1.0, c.to_norm_f32()),
                None => (0.0, [0.0, 0.0, 0.0, 0.0]),
            };
            let r = RoundedRect {
                x: (ox + el.rect.x) as f32,
                y: (oy + el.rect.y) as f32,
                w: el.rect.w as f32,
                h: el.rect.h as f32,
                radius: clamped_r,
                border_width: bw,
                border_color: bc,
            };
            if !list.contains(&r) && list.len() < 64 {
                list.push(r);
            }
        }
    };

    for m in [
        &scene.menu.right_click_menu,
        &scene.menu.apps_menu,
        &scene.menu.power_menu,
    ] {
        if let Some(mp) = m {
            if mp.visible {
                for el in &mp.elements {
                    push_el(&mut list, el, mp.rect.x, mp.rect.y);
                }
            }
        }
    }
    for m in scene
        .menu
        .window_menus
        .iter()
        .chain(scene.menu.notifications.iter())
        .chain(scene.menu.popups.iter())
    {
        if m.visible {
            for el in &m.elements {
                push_el(&mut list, el, m.rect.x, m.rect.y);
            }
        }
    }
    if let Some(ref fb) = scene.bar.floating_bar {
        if fb.visible {
            for el in &fb.elements {
                push_el(&mut list, el, fb.rect.x, fb.rect.y);
            }
        }
    }
    if let Some(ref ab) = scene.bar.app_bar {
        if ab.visible {
            for el in &ab.elements {
                push_el(&mut list, el, ab.rect.x, ab.rect.y);
            }
        }
    }
    for el in &scene.windows.top_elements {
        push_el(&mut list, el, 0, 0);
    }
    for w in &scene.windows.windows {
        if !w.is_visible() {
            continue;
        }
        for el in &w.elements {
            push_el(&mut list, el, w.rect.x, w.rect.y);
        }
        for p in &w.panels {
            for el in &p.elements {
                push_el(&mut list, el, w.rect.x + p.rect.x, w.rect.y + p.rect.y);
            }
        }
        if let Some(ref skin) = w.skin {
            push_el(&mut list, skin, w.rect.x, w.rect.y);
        }
    }
    list
}

struct TileCanvas<'a> {
    rect: Rect,
    rgba: &'a mut [u8; TILE_PIXELS * 4],
    rem_alpha: &'a mut [u8; TILE_PIXELS],
    under_rgba: &'a mut [u8; TILE_PIXELS * 4],
    under_rem_alpha: &'a mut [u8; TILE_PIXELS],
    needs_under: &'a mut [bool; TILE_PIXELS],
    corner_id: &'a mut [u8; TILE_PIXELS],
    rounded_rects: &'a [RoundedRect],
    open_pixels: usize,
    skipped_llr: usize,
}

fn find_rounded_rect_id(rounded_rects: &[RoundedRect], abs: Rect) -> u8 {
    let x = abs.x as f32;
    let y = abs.y as f32;
    let w = abs.w as f32;
    let h = abs.h as f32;
    for (i, rr) in rounded_rects.iter().enumerate() {
        if rr.x == x && rr.y == y && rr.w == w && rr.h == h {
            return (i + 1) as u8;
        }
    }
    0
}

#[inline]
fn blend_into(buf: &mut [u8], rem_slot: &mut u8, color: Color) -> bool {
    let rem = *rem_slot;
    if rem == 0 {
        return false;
    }
    if rem == 255 && color.a == 255 {
        buf[0] = color.r;
        buf[1] = color.g;
        buf[2] = color.b;
        buf[3] = 255;
        *rem_slot = 0;
        return true;
    }
    let eff_a = ((rem as u32) * (color.a as u32) + 127) / 255;
    let nr = buf[0] as u32 + (color.r as u32 * eff_a + 127) / 255;
    let ng = buf[1] as u32 + (color.g as u32 * eff_a + 127) / 255;
    let nb = buf[2] as u32 + (color.b as u32 * eff_a + 127) / 255;
    buf[0] = nr.min(255) as u8;
    buf[1] = ng.min(255) as u8;
    buf[2] = nb.min(255) as u8;
    buf[3] = 255;
    *rem_slot = (rem as u32).saturating_sub(eff_a) as u8;
    *rem_slot == 0
}

impl<'a> TileCanvas<'a> {
    #[inline]
    fn blend_pixel(&mut self, px: i32, py: i32, color: Color) {
        if color.a == 0 || !self.rect.contains(px, py) {
            return;
        }
        let lx = (px - self.rect.x) as usize;
        let ly = (py - self.rect.y) as usize;
        let idx = ly * TILE_SIZE + lx;
        let off = idx * 4;

        let main_open = self.rem_alpha[idx] > 0;
        let under_open = self.needs_under[idx] && self.under_rem_alpha[idx] > 0;

        if !main_open && !under_open {
            self.skipped_llr += 1;
            return;
        }

        if main_open {
            let closed = blend_into(&mut self.rgba[off..off + 4], &mut self.rem_alpha[idx], color);
            if closed && !self.needs_under[idx] {
                self.open_pixels -= 1;
            }
        }

        if self.needs_under[idx] && self.under_rem_alpha[idx] > 0 {
            let closed_under = blend_into(
                &mut self.under_rgba[off..off + 4],
                &mut self.under_rem_alpha[idx],
                color,
            );
            if closed_under && self.rem_alpha[idx] == 0 {
                self.open_pixels -= 1;
            }
        }
    }

    #[inline]
    fn blend_corner_foreground(&mut self, px: i32, py: i32, color: Color, rect_id: u8) {
        if color.a == 0 || !self.rect.contains(px, py) {
            return;
        }
        let lx = (px - self.rect.x) as usize;
        let ly = (py - self.rect.y) as usize;
        let idx = ly * TILE_SIZE + lx;
        let off = idx * 4;

        if self.rem_alpha[idx] == 0 {
            self.skipped_llr += 1;
            return;
        }

        if self.rem_alpha[idx] == 255 && self.corner_id[idx] == 0 && rect_id > 0 {
            self.needs_under[idx] = true;
            self.corner_id[idx] = rect_id;
            blend_into(&mut self.rgba[off..off + 4], &mut self.rem_alpha[idx], color);
        } else {
            self.blend_pixel(px, py, color);
        }
    }
}

#[inline]
fn apply_tint(c: Color, tint: Option<Color>) -> Color {
    match tint {
        None => c,
        Some(t) => Color::rgba(
            ((c.r as u16 * t.r as u16 + 127) / 255) as u8,
            ((c.g as u16 * t.g as u16 + 127) / 255) as u8,
            ((c.b as u16 * t.b as u16 + 127) / 255) as u8,
            ((c.a as u16 * t.a as u16 + 127) / 255) as u8,
        ),
    }
}

#[inline]
fn map_9slice(d: usize, dst: usize, src: usize, start: usize, end: usize) -> f32 {
    if dst == src || src <= 1 || dst <= 1 {
        return d.min(src.saturating_sub(1)) as f32;
    }
    let s_m = start.min(src / 2).min(dst / 2);
    let e_m = end.min(src.saturating_sub(s_m)).min(dst.saturating_sub(s_m));
    if d < s_m {
        d as f32
    } else if d >= dst - e_m {
        let off = dst - 1 - d;
        (src - 1 - off) as f32
    } else {
        let dst_inner = (dst - s_m - e_m).max(1) as f32;
        let src_inner = (src - s_m - e_m).max(1) as f32;
        let t = (d - s_m) as f32 / dst_inner;
        (s_m as f32 + t * (src_inner - 1.0)).clamp(0.0, (src - 1) as f32)
    }
}

#[inline]
fn sample_bilinear(el: &ElementWidget, fx: f32, fy: f32) -> Color {
    let w = el.data.width as usize;
    let h = el.data.height as usize;
    let x0 = (fx.floor() as usize).min(w - 1);
    let y0 = (fy.floor() as usize).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;

    let read = |x: usize, y: usize| -> Color {
        let off = (y * w + x) * 4;
        let raw = Color::rgba(
            el.data.pixels[off],
            el.data.pixels[off + 1],
            el.data.pixels[off + 2],
            el.data.pixels[off + 3],
        );
        apply_tint(el.color_overrides.remap_placeholder(raw), el.tint)
    };

    let c00 = read(x0, y0);
    let c10 = read(x1, y0);
    let c01 = read(x0, y1);
    let c11 = read(x1, y1);

    let lerp = |a: u8, b: u8, t: f32| a as f32 + (b as f32 - a as f32) * t;
    let top_r = lerp(c00.r, c10.r, tx);
    let top_g = lerp(c00.g, c10.g, tx);
    let top_b = lerp(c00.b, c10.b, tx);
    let top_a = lerp(c00.a, c10.a, tx);
    let bot_r = lerp(c01.r, c11.r, tx);
    let bot_g = lerp(c01.g, c11.g, tx);
    let bot_b = lerp(c01.b, c11.b, tx);
    let bot_a = lerp(c01.a, c11.a, tx);

    Color::rgba(
        lerp(top_r as u8, bot_r as u8, ty).round() as u8,
        lerp(top_g as u8, bot_g as u8, ty).round() as u8,
        lerp(top_b as u8, bot_b as u8, ty).round() as u8,
        lerp(top_a as u8, bot_a as u8, ty).round() as u8,
    )
}

fn draw_element_sharp(
    tile: &mut TileCanvas<'_>,
    ox: i32,
    oy: i32,
    el: &ElementWidget,
    focused_input: Option<&str>,
    accent: Color,
    muted: Color,
) {
    let abs = Rect::new(ox + el.rect.x, oy + el.rect.y, el.rect.w, el.rect.h);
    let Some(inter) = abs.intersect(tile.rect) else {
        return;
    };
    let src_w = el.data.width as usize;
    let src_h = el.data.height as usize;
    if src_w == 0 || src_h == 0 {
        return;
    }

    let is_focused = el.editable && focused_input == Some(el.id.as_str());

    // Front-to-back LLR: draw grip, focus ring, caret, and label FIRST so they sit on top of the element body.
    if el.resizable && !el.is_window_skin {
        draw_resize_grip(tile, abs, if is_focused { accent } else { muted });
    }
    if is_focused {
        draw_rounded_border(tile, abs, el.radius, accent);
        let inset = Rect::new(abs.x + 1, abs.y + 1, (abs.w - 2).max(1), (abs.h - 2).max(1));
        draw_rounded_border(tile, inset, (el.radius - 1).max(0), accent);
    }

    if let Some(ref label) = el.label {
        let th = font::text_height(el.text_scale);
        let text_x = if el.editable {
            12
        } else {
            let tw = font::text_width(label, el.text_scale);
            (abs.w - tw) / 2
        };
        let text_y = (abs.h - th) / 2;

        if is_focused {
            let caret_x = if el.has_user_text {
                abs.x + text_x + font::text_width(label, el.text_scale) + 2
            } else {
                abs.x + text_x
            };
            let caret = Rect::new(caret_x, abs.y + text_y, 2, th.max(12));
            draw_rect(tile, caret, accent);
        }

        if !label.is_empty() {
            let item = TextItem {
                x: text_x,
                y: text_y,
                orig_x: text_x,
                orig_y: text_y,
                responsive: false,
                text: label.clone(),
                color: el.text_color,
                scale: el.text_scale,
            };
            draw_text(tile, abs.x, abs.y, &item);
        }
    } else if is_focused {
        let caret = Rect::new(abs.x + 12, abs.y + (abs.h - 14) / 2, 2, 14);
        draw_rect(tile, caret, accent);
    }

    let dst_w = abs.w.max(1) as usize;
    let dst_h = abs.h.max(1) as usize;
    let r = el.radius.min(abs.w / 2).min(abs.h / 2).max(0);
    let rect_id = if r > 0 {
        find_rounded_rect_id(tile.rounded_rects, abs)
    } else {
        0
    };
    let slice_x = 10.min(src_w / 3).min(dst_w / 3);
    let slice_top = if el.is_window_skin {
        36.min(src_h / 2)
    } else {
        10.min(src_h / 3).min(dst_h / 3)
    };
    let slice_bot = 10.min(src_h / 3).min(dst_h / 3);

    for py in inter.y..inter.bottom() {
        let dy = (py - abs.y) as usize;
        let fy = if el.resizable {
            map_9slice(dy, dst_h, src_h, slice_top, slice_bot)
        } else {
            dy.min(src_h - 1) as f32
        };
        let in_v_corner = r > 0 && (py < abs.y + r || py >= abs.bottom() - r);
        for px in inter.x..inter.right() {
            let dx = (px - abs.x) as usize;
            let fx = if el.resizable {
                map_9slice(dx, dst_w, src_w, slice_x, slice_x)
            } else {
                dx.min(src_w - 1) as f32
            };
            let c = sample_bilinear(el, fx, fy);
            if in_v_corner && (px < abs.x + r || px >= abs.right() - r) {
                tile.blend_corner_foreground(px, py, c, rect_id);
            } else {
                tile.blend_pixel(px, py, c);
            }
        }
    }
}

fn draw_icon(tile: &mut TileCanvas<'_>, ox: i32, oy: i32, ic: &IconWidget) {
    let abs = ic.rect_at(ox, oy);
    let Some(inter) = abs.intersect(tile.rect) else {
        return;
    };
    let src_w = ic.data.width as usize;
    let src_h = ic.data.height as usize;
    let s = ic.scale.max(1) as usize;
    if src_w == 0 || src_h == 0 {
        return;
    }

    for py in inter.y..inter.bottom() {
        let sy = ((py - abs.y) as usize) / s;
        if sy >= src_h {
            continue;
        }
        for px in inter.x..inter.right() {
            let sx = ((px - abs.x) as usize) / s;
            if sx >= src_w {
                continue;
            }
            let p_off = (sy * src_w + sx) * 4;
            let raw = Color::rgba(
                ic.data.pixels[p_off],
                ic.data.pixels[p_off + 1],
                ic.data.pixels[p_off + 2],
                ic.data.pixels[p_off + 3],
            );
            let c = apply_tint(raw, ic.tint);
            tile.blend_pixel(px, py, c);
        }
    }
}

fn draw_rect(tile: &mut TileCanvas<'_>, rect: Rect, color: Color) {
    let Some(inter) = rect.intersect(tile.rect) else {
        return;
    };
    for py in inter.y..inter.bottom() {
        for px in inter.x..inter.right() {
            tile.blend_pixel(px, py, color);
        }
    }
}

#[inline]
fn rounded_rect_sdf(rect: Rect, radius: i32, px: i32, py: i32) -> f32 {
    let r = radius.min(rect.w / 2).min(rect.h / 2).max(0) as f32;
    let cx = rect.x as f32 + rect.w as f32 * 0.5;
    let cy = rect.y as f32 + rect.h as f32 * 0.5;
    let hx = (rect.w as f32 * 0.5 - r).max(0.0);
    let hy = (rect.h as f32 * 0.5 - r).max(0.0);
    let qx = (px as f32 + 0.5 - cx).abs() - hx;
    let qy = (py as f32 + 0.5 - cy).abs() - hy;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn draw_rounded_rect(tile: &mut TileCanvas<'_>, rect: Rect, radius: i32, color: Color) {
    let Some(inter) = rect.intersect(tile.rect) else {
        return;
    };
    if radius <= 0 {
        draw_rect(tile, rect, color);
        return;
    }
    for py in inter.y..inter.bottom() {
        for px in inter.x..inter.right() {
            let sdf = rounded_rect_sdf(rect, radius, px, py);
            let cov = (0.6 - sdf).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = ((color.a as f32 * cov).round()) as u8;
                tile.blend_pixel(px, py, Color::rgba(color.r, color.g, color.b, a));
            }
        }
    }
}

fn draw_rounded_border(tile: &mut TileCanvas<'_>, rect: Rect, radius: i32, color: Color) {
    let Some(inter) = rect.intersect(tile.rect) else {
        return;
    };
    for py in inter.y..inter.bottom() {
        for px in inter.x..inter.right() {
            let sdf = rounded_rect_sdf(rect, radius, px, py);
            let outer = (0.6 - sdf).clamp(0.0, 1.0);
            let inner = (0.6 - (sdf + 1.0)).clamp(0.0, 1.0);
            let ring = (outer - inner).clamp(0.0, 1.0);
            if ring > 0.0 {
                let a = ((color.a as f32 * ring).round()) as u8;
                tile.blend_pixel(px, py, Color::rgba(color.r, color.g, color.b, a));
            }
        }
    }
}

fn draw_resize_grip(tile: &mut TileCanvas<'_>, rect: Rect, color: Color) {
    let grip = Rect::new(rect.right() - 16, rect.bottom() - 16, 14, 14);
    if grip.intersect(tile.rect).is_none() {
        return;
    }
    for offset in [4, 8, 12] {
        for t in 0..=offset {
            let px = rect.right() - 4 - t;
            let py = rect.bottom() - 4 - (offset - t);
            tile.blend_pixel(px, py, Color::rgba(color.r, color.g, color.b, 180));
        }
    }
}

fn draw_text(tile: &mut TileCanvas<'_>, ox: i32, oy: i32, item: &TextItem) {
    let w = font::text_width(&item.text, item.scale);
    let h = font::text_height(item.scale);
    let bounds = Rect::new(ox + item.x - 2, oy + item.y - 2, w + 4, h + 6);
    if bounds.intersect(tile.rect).is_none() {
        return;
    }

    font::rasterize_text(ox + item.x, oy + item.y, &item.text, item.scale, |px, py, cov| {
        if cov > 0 {
            let a = ((item.color.a as u32 * cov as u32 + 127) / 255) as u8;
            tile.blend_pixel(px, py, Color::rgba(item.color.r, item.color.g, item.color.b, a));
        }
    });
}

fn draw_window_controls(
    tile: &mut TileCanvas<'_>,
    w: &WindowItem,
    text_color: Color,
    muted: Color,
    border: Color,
) {
    let rects = w.control_rects();
    for (idx, r) in rects.iter().enumerate() {
        if r.intersect(tile.rect).is_none() {
            continue;
        }
        let hovered = w.hovered_ctrl == Some(idx as u8);
        let glyph_color = if idx == 2 && hovered {
            Color::rgb(255, 255, 255)
        } else if hovered {
            text_color
        } else {
            muted
        };

        let cx = r.x + r.w / 2;
        let cy = r.y + r.h / 2;
        match idx {
            0 => {
                // Minimize: crisp horizontal line
                draw_rect(tile, Rect::new(cx - 5, cy + 2, 10, 2), glyph_color);
            }
            1 => {
                // Maximize / Restore: crisp hollow rectangle
                let box_r = Rect::new(cx - 5, cy - 4, 10, 9);
                draw_rounded_border(tile, box_r, 1, glyph_color);
                if w.maximized {
                    draw_rect(tile, Rect::new(cx - 3, cy - 2, 6, 1), glyph_color);
                }
            }
            _ => {
                // Close: crisp diagonal X
                for d in -4..=4 {
                    tile.blend_pixel(cx + d, cy + d, glyph_color);
                    tile.blend_pixel(cx + d + 1, cy + d, glyph_color);
                    tile.blend_pixel(cx + d, cy - d, glyph_color);
                    tile.blend_pixel(cx + d + 1, cy - d, glyph_color);
                }
            }
        }

        if hovered {
            let bg = if idx == 2 {
                Color::rgb(239, 68, 68)
            } else {
                border
            };
            draw_rounded_rect(tile, *r, 5, bg);
        }
    }
}

fn draw_button(tile: &mut TileCanvas<'_>, ox: i32, oy: i32, b: &ButtonItem) {
    let abs = Rect::new(ox + b.rect.x, oy + b.rect.y, b.rect.w, b.rect.h);
    if abs.intersect(tile.rect).is_none() {
        return;
    }
    let tw = font::text_width(&b.label, 1);
    let th = font::text_height(1);
    let label = TextItem {
        x: (b.rect.w - tw) / 2,
        y: (b.rect.h - th) / 2,
        orig_x: (b.rect.w - tw) / 2,
        orig_y: (b.rect.h - th) / 2,
        responsive: false,
        text: b.label.clone(),
        color: b.text_color,
        scale: 1,
    };
    draw_text(tile, abs.x, abs.y, &label);
    let bg = if b.hovered { b.hover_color } else { b.color };
    draw_rounded_rect(tile, abs, b.radius, bg);
}

fn draw_menu(
    tile: &mut TileCanvas<'_>,
    m: &MenuPanel,
    focused_input: Option<&str>,
    accent: Color,
    muted: Color,
) {
    if !m.visible || m.rect.intersect(tile.rect).is_none() {
        return;
    }
    for (i, item) in m.items.iter().enumerate() {
        let ir = m.item_rect(i);
        let label = TextItem {
            x: 12,
            y: 7,
            orig_x: 12,
            orig_y: 7,
            responsive: false,
            text: item.label.clone(),
            color: if item.hovered {
                Color::rgb(255, 255, 255)
            } else {
                m.text_color
            },
            scale: 1,
        };
        draw_text(tile, ir.x, ir.y, &label);
        if item.hovered {
            draw_rounded_rect(tile, ir, 6, Color::rgb(85, 0, 255));
        }
    }
    for ic in &m.icons {
        draw_icon(tile, m.rect.x, m.rect.y, ic);
    }
    for el in &m.elements {
        draw_element_sharp(tile, m.rect.x, m.rect.y, el, focused_input, accent, muted);
    }
    for b in &m.buttons {
        draw_button(tile, m.rect.x, m.rect.y, b);
    }
    for t in &m.texts {
        draw_text(tile, m.rect.x, m.rect.y, t);
    }
    if let Some(bc) = m.border {
        draw_rounded_border(tile, m.rect, m.radius, bc);
    }
    draw_rounded_rect(tile, m.rect, m.radius, m.color);
}

fn draw_bar(
    tile: &mut TileCanvas<'_>,
    bar: &BarPanel,
    focused_input: Option<&str>,
    accent: Color,
    muted: Color,
) {
    if !bar.visible || bar.rect.intersect(tile.rect).is_none() {
        return;
    }
    for ic in &bar.icons {
        draw_icon(tile, bar.rect.x, bar.rect.y, ic);
    }
    for el in &bar.elements {
        draw_element_sharp(tile, bar.rect.x, bar.rect.y, el, focused_input, accent, muted);
    }
    for b in &bar.buttons {
        draw_button(tile, bar.rect.x, bar.rect.y, b);
    }
    for t in &bar.texts {
        draw_text(tile, bar.rect.x, bar.rect.y, t);
    }
    if let Some(margin) = bar.clock_right_margin {
        let tw = font::text_width(&bar.clock_text, 1);
        let clock = TextItem {
            x: bar.rect.w - tw - margin,
            y: bar.clock_y,
            orig_x: bar.rect.w - tw - margin,
            orig_y: bar.clock_y,
            responsive: false,
            text: bar.clock_text.clone(),
            color: bar.clock_color,
            scale: 1,
        };
        draw_text(tile, bar.rect.x, bar.rect.y, &clock);
    }
    if let Some(bc) = bar.border {
        draw_rounded_border(tile, bar.rect, bar.radius, bc);
    }
    draw_rounded_rect(tile, bar.rect, bar.radius, bar.color);
}

fn point_to_seg_dist(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 {
        (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - (ax + abx * t)).hypot(py - (ay + aby * t))
}

fn point_in_poly(px: f32, py: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersect = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / (yj - yi + 1e-6) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Sleek anti-aliased SDF arrow pointer (zero jagged stair-stepping).
fn draw_mouse(tile: &mut TileCanvas<'_>, scene: &Scene) {
    let m = &scene.mouse;
    let Some(inter) = m.bounds().intersect(tile.rect) else {
        return;
    };
    let s = m.size.max(12) as f32;
    let poly: [(f32, f32); 6] = [
        (0.0, 0.0),
        (0.0, s * 0.92),
        (s * 0.28, s * 0.68),
        (s * 0.45, s * 1.02),
        (s * 0.60, s * 0.94),
        (s * 0.42, s * 0.62),
    ];
    let outline_w = 1.25f32;
    let ox = m.x as f32;
    let oy = m.y as f32;

    for py in inter.y..inter.bottom() {
        for px in inter.x..inter.right() {
            let lx = px as f32 + 0.5 - ox;
            let ly = py as f32 + 0.5 - oy;
            let mut min_d = f32::MAX;
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                min_d = min_d.min(point_to_seg_dist(lx, ly, a.0, a.1, b.0, b.1));
            }
            let signed = if point_in_poly(lx, ly, &poly) {
                -min_d
            } else {
                min_d
            };
            let outer = (0.7 - (signed - outline_w)).clamp(0.0, 1.0);
            if outer <= 0.0 {
                continue;
            }
            let inner = (0.7 - signed).clamp(0.0, 1.0);
            let r = (m.outline.r as f32 * (1.0 - inner) + m.color.r as f32 * inner).round() as u8;
            let g = (m.outline.g as f32 * (1.0 - inner) + m.color.g as f32 * inner).round() as u8;
            let b = (m.outline.b as f32 * (1.0 - inner) + m.color.b as f32 * inner).round() as u8;
            let a = (outer * 255.0).round() as u8;
            tile.blend_pixel(px, py, Color::rgba(r, g, b, a));
        }
    }
}

/// Renders the sleek SDF arrow pointer into a small premultiplied RGBA sprite
/// so wlroots can composite it cleanly above embedded Wayland client windows.
pub fn render_cursor_sprite(scene: &Scene) -> (i32, i32, u32, u32, Vec<u8>) {
    let m = &scene.mouse;
    let bounds = m.bounds();
    let w = bounds.w.max(1) as usize;
    let h = bounds.h.max(1) as usize;
    let mut rgba = vec![0u8; w * h * 4];
    let s = m.size.max(12) as f32;
    let poly: [(f32, f32); 6] = [
        (0.0, 0.0),
        (0.0, s * 0.92),
        (s * 0.28, s * 0.68),
        (s * 0.45, s * 1.02),
        (s * 0.60, s * 0.94),
        (s * 0.42, s * 0.62),
    ];
    let outline_w = 1.25f32;
    let ox = m.x as f32 - bounds.x as f32;
    let oy = m.y as f32 - bounds.y as f32;

    for py in 0..h {
        for px in 0..w {
            let lx = px as f32 + 0.5 - ox;
            let ly = py as f32 + 0.5 - oy;
            let mut min_d = f32::MAX;
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                min_d = min_d.min(point_to_seg_dist(lx, ly, a.0, a.1, b.0, b.1));
            }
            let signed = if point_in_poly(lx, ly, &poly) {
                -min_d
            } else {
                min_d
            };
            let outer = (0.7 - (signed - outline_w)).clamp(0.0, 1.0);
            if outer <= 0.0 {
                continue;
            }
            let inner = (0.7 - signed).clamp(0.0, 1.0);
            let r = m.outline.r as f32 * (1.0 - inner) + m.color.r as f32 * inner;
            let g = m.outline.g as f32 * (1.0 - inner) + m.color.g as f32 * inner;
            let b = m.outline.b as f32 * (1.0 - inner) + m.color.b as f32 * inner;
            let i = (py * w + px) * 4;
            rgba[i] = (r * outer).round().clamp(0.0, 255.0) as u8;
            rgba[i + 1] = (g * outer).round().clamp(0.0, 255.0) as u8;
            rgba[i + 2] = (b * outer).round().clamp(0.0, 255.0) as u8;
            rgba[i + 3] = (outer * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    (bounds.x, bounds.y, w as u32, h as u32, rgba)
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
}

fn sample_gradient(stops: &[Color], t: f32) -> Color {
    if stops.is_empty() {
        return Color::rgb(0x1c, 0x1c, 0x1e);
    }
    if stops.len() == 1 {
        return stops[0];
    }
    let scaled = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let idx = (scaled.floor() as usize).min(stops.len() - 2);
    let local = scaled - idx as f32;
    let a = stops[idx];
    let b = stops[idx + 1];
    Color::rgb(
        lerp_u8(a.r, b.r, local),
        lerp_u8(a.g, b.g, local),
        lerp_u8(a.b, b.b, local),
    )
}

fn draw_desktop(tile: &mut TileCanvas<'_>, scene: &Scene) {
    let h = scene.height.max(1) as f32;
    let w = scene.width.max(1) as f32;
    let rect = tile.rect;
    for py in rect.y..rect.bottom() {
        for px in rect.x..rect.right() {
            let lx = (px - rect.x) as usize;
            let ly = (py - rect.y) as usize;
            let idx = ly * TILE_SIZE + lx;
            if tile.rem_alpha[idx] == 0
                && !(tile.needs_under[idx] && tile.under_rem_alpha[idx] > 0)
            {
                tile.skipped_llr += 1;
                continue;
            }
            let t = ((py as f32 / h) * 0.72 + (px as f32 / w) * 0.28).clamp(0.0, 1.0);
            let bg = sample_gradient(&scene.desktop.gradient, t);
            tile.blend_pixel(px, py, bg);
        }
    }
}
