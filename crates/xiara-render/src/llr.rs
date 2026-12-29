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
        let theme_surface = scene.theme.surface;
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
                    alpha_scale: 255,
                    open_pixels: tile_px_count,
                    skipped_llr: 0,
                };

                // 1. Mouse Pointer Layer
                draw_mouse(&mut tile, scene);

                // 2. Menu Layer (right_click -> apps -> power -> window_menus -> notifications -> popups)
                if tile.open_pixels > 0 {
                    if let Some(ref m) = scene.menu.right_click_menu {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_surface, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    if let Some(ref m) = scene.menu.apps_menu {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_surface, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    if let Some(ref m) = scene.menu.power_menu {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_surface, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    if let Some(ref m) = scene.menu.display_menu {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_surface, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    for m in &scene.menu.window_menus {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_surface, theme_muted);
                        if tile.open_pixels == 0 {
                            break;
                        }
                    }
                }
                if tile.open_pixels > 0 {
                    for m in &scene.menu.notifications {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_surface, theme_muted);
                        if tile.open_pixels == 0 {
                            break;
                        }
                    }
                }
                if tile.open_pixels > 0 {
                    for m in &scene.menu.popups {
                        draw_menu(&mut tile, m, focused_input, theme_accent, theme_surface, theme_muted);
                        if tile.open_pixels == 0 {
                            break;
                        }
                    }
                }

                if tile.open_pixels > 0 {
                    if let Some((ref text, tr)) = scene.bar_tooltip {
                        if tr.intersect(trect).is_some() {
                            let label = TextItem {
                                x: 9,
                                y: 5,
                                orig_x: 9,
                                orig_y: 5,
                                responsive: false,
                                text: text.clone(),
                                color: scene.theme.text,
                                alpha: 255,
                                scale: 1,
                            };
                            draw_text(&mut tile, tr.x, tr.y, &label);
                            draw_rounded_border(&mut tile, tr, 7, theme_accent);
                            draw_rounded_rect(&mut tile, tr, 7, scene.theme.surface);
                        }
                    }
                }

                // 3. Bar Layer (floating_bar -> app_bar)
                if tile.open_pixels > 0 {
                    if let Some(ref fb) = scene.bar.floating_bar {
                        draw_bar(&mut tile, fb, focused_input, theme_accent, theme_surface, theme_muted);
                    }
                }
                if tile.open_pixels > 0 {
                    if let Some(ref ab) = scene.bar.app_bar {
                        draw_bar(&mut tile, ab, focused_input, theme_accent, theme_surface, theme_muted);
                    }
                }

                // 4. Standalone binary elements & icons on the Windows Layer
                if tile.open_pixels > 0 {
                    for ic in &scene.windows.top_icons {
                        draw_icon(&mut tile, 0, 0, ic);
                    }
                    for el in &scene.windows.top_elements {
                        draw_element_sharp(&mut tile, 0, 0, el, focused_input, theme_accent, theme_muted, 255);
                    }
                }

                // 4. Windows Layer (front-most Z to back-most Z, visible only)
                if tile.open_pixels > 0 {
                    for w in &scene.windows.windows {
                        if !w.is_visible() || w.rect.intersect(trect).is_none() {
                            continue;
                        }
                        draw_window_controls(&mut tile, w, theme_text, theme_muted, scene.theme.border);
                        let title_x = if let Some(ref icon_kind) = w.icon {
                            draw_menu_icon(
                                &mut tile,
                                w.rect.x + 11,
                                w.rect.y + 9,
                                icon_kind,
                                w.text_color,
                                theme_accent,
                            );
                            34
                        } else {
                            14
                        };
                        let title_text = TextItem {
                            x: title_x,
                            y: 9,
                            orig_x: title_x,
                            orig_y: 9,
                            responsive: false,
                            text: w.title.clone(),
                            color: w.text_color,
                            alpha: 255,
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
                                255,
                            );
                        }
                        for b in &w.buttons {
                            draw_button(&mut tile, w.rect.x, w.rect.y, b, theme_accent, theme_surface);
                        }
                        for t in &w.texts {
                            draw_text(&mut tile, w.rect.x, w.rect.y, t);
                        }
                        for p in &w.panels {
                            if !p.visible {
                                continue;
                            }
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
                                    255,
                                );
                            }
                            for b in &p.buttons {
                                draw_button(&mut tile, pox, poy, b, theme_accent, theme_surface);
                            }
                            for t in &p.texts {
                                draw_text(&mut tile, pox, poy, t);
                            }
                            if p.alpha > 0 {
                                let pr = Rect::new(pox, poy, p.rect.w, p.rect.h);
                                if let Some(bc) = p.border {
                                    draw_rounded_border(
                                        &mut tile,
                                        pr,
                                        p.radius,
                                        bc.with_alpha_mul(p.alpha),
                                    );
                                }
                                draw_rounded_rect(
                                    &mut tile,
                                    pr,
                                    p.radius,
                                    p.color.with_alpha_mul(p.alpha),
                                );
                            }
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
                                w.alpha,
                            );
                        } else if w.alpha > 0 {
                            let tb = w.titlebar_rect();
                            draw_rect(&mut tile, tb, w.title_color.with_alpha_mul(w.alpha));
                            if let Some(bc) = w.border {
                                draw_rounded_border(
                                    &mut tile,
                                    w.rect,
                                    w.radius,
                                    bc.with_alpha_mul(w.alpha),
                                );
                            }
                            draw_rounded_rect(
                                &mut tile,
                                w.rect,
                                w.radius,
                                w.color.with_alpha_mul(w.alpha),
                            );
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
    let push_el = |list: &mut Vec<RoundedRect>, el: &ElementWidget, ox: i32, oy: i32, alpha_mul: u8| {
        let eff_alpha = if alpha_mul == 255 {
            el.alpha
        } else {
            ((el.alpha as u16 * alpha_mul as u16 + 127) / 255) as u8
        };
        if el.radius > 0 && eff_alpha > 0 {
            let clamped_r = el.radius.min(el.rect.w / 2).min(el.rect.h / 2).max(0) as f32;
            let (bw, bc) = match el.border_color {
                Some(c) => (1.0, c.with_alpha_mul(eff_alpha).to_norm_f32()),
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
        &scene.menu.display_menu,
    ] {
        if let Some(mp) = m {
            if mp.visible {
                for el in &mp.elements {
                    push_el(&mut list, el, mp.rect.x, mp.rect.y, 255);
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
                push_el(&mut list, el, m.rect.x, m.rect.y, 255);
            }
        }
    }
    if let Some(ref fb) = scene.bar.floating_bar {
        if fb.visible {
            for el in &fb.elements {
                push_el(&mut list, el, fb.rect.x, fb.rect.y, 255);
            }
        }
    }
    if let Some(ref ab) = scene.bar.app_bar {
        if ab.visible {
            for el in &ab.elements {
                push_el(&mut list, el, ab.rect.x, ab.rect.y, 255);
            }
        }
    }
    for el in &scene.windows.top_elements {
        push_el(&mut list, el, 0, 0, 255);
    }
    for w in &scene.windows.windows {
        if !w.is_visible() {
            continue;
        }
        for el in &w.elements {
            push_el(&mut list, el, w.rect.x, w.rect.y, 255);
        }
        for p in &w.panels {
            if !p.visible {
                continue;
            }
            for el in &p.elements {
                push_el(&mut list, el, w.rect.x + p.rect.x, w.rect.y + p.rect.y, 255);
            }
        }
        if let Some(ref skin) = w.skin {
            push_el(&mut list, skin, w.rect.x, w.rect.y, w.alpha);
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
    alpha_scale: u8,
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
    alpha_mul: u8,
) {
    let eff_alpha = if alpha_mul == 255 {
        el.alpha
    } else {
        ((el.alpha as u16 * alpha_mul as u16 + 127) / 255) as u8
    };
    if eff_alpha == 0 {
        return;
    }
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
    if el.resizable && el.editable && !el.is_window_skin {
        let grip_c = if is_focused { accent } else { muted }.with_alpha_mul(eff_alpha);
        draw_resize_grip(tile, abs, grip_c);
    }
    if is_focused {
        let ring_c = accent.with_alpha_mul(eff_alpha);
        draw_rounded_border(tile, abs, el.radius, ring_c);
        let inset = Rect::new(abs.x + 1, abs.y + 1, (abs.w - 2).max(1), (abs.h - 2).max(1));
        draw_rounded_border(tile, inset, (el.radius - 1).max(0), ring_c);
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
            draw_rect(tile, caret, accent.with_alpha_mul(eff_alpha));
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
                alpha: eff_alpha,
                scale: el.text_scale,
            };
            draw_text(tile, abs.x, abs.y, &item);
        }
    } else if is_focused {
        let caret = Rect::new(abs.x + 12, abs.y + (abs.h - 14) / 2, 2, 14);
        draw_rect(tile, caret, accent.with_alpha_mul(eff_alpha));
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
            let mut c = sample_bilinear(el, fx, fy);
            if !el.is_window_skin && !el.editable {
                if el.pressed {
                    c = xiara_lang::ThemeColors::darken(c, 0.85);
                } else if el.hovered {
                    c = xiara_lang::ThemeColors::lighten(c, 0.14);
                }
            }
            c = c.with_alpha_mul(eff_alpha);
            if in_v_corner && (px < abs.x + r || px >= abs.right() - r) {
                tile.blend_corner_foreground(px, py, c, rect_id);
            } else {
                tile.blend_pixel(px, py, c);
            }
        }
    }
}

fn draw_icon(tile: &mut TileCanvas<'_>, ox: i32, oy: i32, ic: &IconWidget) {
    if ic.alpha == 0 {
        return;
    }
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
            let c = apply_tint(raw, ic.tint).with_alpha_mul(ic.alpha);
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
    let col = item.color.with_alpha_mul(item.alpha);
    if col.a == 0 {
        return;
    }
    let w = font::text_width(&item.text, item.scale);
    let h = font::text_height(item.scale);
    let bounds = Rect::new(ox + item.x - 2, oy + item.y - 2, w + 4, h + 6);
    if bounds.intersect(tile.rect).is_none() {
        return;
    }

    font::rasterize_text(ox + item.x, oy + item.y, &item.text, item.scale, |px, py, cov| {
        if cov > 0 {
            let a = ((col.a as u32 * cov as u32 + 127) / 255) as u8;
            tile.blend_pixel(px, py, Color::rgba(col.r, col.g, col.b, a));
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

fn draw_button(
    tile: &mut TileCanvas<'_>,
    ox: i32,
    oy: i32,
    b: &ButtonItem,
    accent: Color,
    surface: Color,
) {
    if b.alpha == 0 {
        return;
    }
    let abs = Rect::new(ox + b.rect.x, oy + b.rect.y, b.rect.w, b.rect.h);
    if abs.intersect(tile.rect).is_none() {
        return;
    }
    let is_icon_only = b.icon.is_some() && b.label.is_empty();
    let app_ind = if is_icon_only {
        b.app_indicator
    } else {
        crate::scene::AppIndicator::None
    };
    if app_ind != crate::scene::AppIndicator::None {
        let icon_kind = b.icon.as_deref().unwrap();
        let acc = accent.with_alpha_mul(b.alpha);
        match app_ind {
            crate::scene::AppIndicator::Focused => {
                let line_w = 14;
                let line_r = Rect::new(abs.x + (abs.w - line_w) / 2, abs.bottom() - 4, line_w, 3);
                draw_rounded_rect(tile, line_r, 1, acc);
            }
            crate::scene::AppIndicator::Visible => {
                let dot_r = Rect::new(abs.x + (abs.w - 4) / 2, abs.bottom() - 5, 4, 4);
                draw_rounded_rect(tile, dot_r, 2, acc);
            }
            crate::scene::AppIndicator::Running | crate::scene::AppIndicator::None => {}
        }
        let prev_alpha = tile.alpha_scale;
        tile.alpha_scale = ((prev_alpha as u16 * b.alpha as u16 + 127) / 255) as u8;
        let icon_y_shift = match app_ind {
            crate::scene::AppIndicator::Focused | crate::scene::AppIndicator::Visible => -2,
            _ => -1,
        };
        draw_menu_icon(
            tile,
            abs.x + (b.rect.w - 16) / 2,
            abs.y + (b.rect.h - 16) / 2 + icon_y_shift,
            icon_kind,
            b.text_color,
            accent,
        );
        tile.alpha_scale = prev_alpha;
        let bg_a = if b.pressed {
            60
        } else if b.hovered {
            102
        } else {
            77 // ~0.3 opacity white
        };
        draw_rounded_rect(
            tile,
            abs,
            b.radius,
            Color::rgba(255, 255, 255, bg_a).with_alpha_mul(b.alpha),
        );
        return;
    }
    let is_neutral = b.color.same_rgb(surface);
    let active_fill = b.active && !is_icon_only && is_neutral;
    let fg = if active_fill || ((b.hovered || b.pressed) && b.hover_color.same_rgb(accent)) {
        Color::rgb(255, 255, 255)
    } else {
        b.text_color
    };
    if let Some(ref icon_kind) = b.icon {
        let prev_alpha = tile.alpha_scale;
        tile.alpha_scale = ((prev_alpha as u16 * b.alpha as u16 + 127) / 255) as u8;
        if b.label.is_empty() {
            draw_menu_icon(
                tile,
                abs.x + (b.rect.w - 16) / 2,
                abs.y + (b.rect.h - 16) / 2,
                icon_kind,
                fg,
                accent,
            );
            tile.alpha_scale = prev_alpha;
        } else {
            tile.alpha_scale = prev_alpha;
            let tw = font::text_width(&b.label, 1);
            let th = font::text_height(1);
            let tx = 26 + ((b.rect.w - 28 - tw) / 2).max(0);
            let label = TextItem {
                x: tx,
                y: (b.rect.h - th) / 2,
                orig_x: tx,
                orig_y: (b.rect.h - th) / 2,
                responsive: false,
                text: b.label.clone(),
                color: fg,
                alpha: b.alpha,
                scale: 1,
            };
            draw_text(tile, abs.x, abs.y, &label);
            let prev_alpha = tile.alpha_scale;
            tile.alpha_scale = ((prev_alpha as u16 * b.alpha as u16 + 127) / 255) as u8;
            draw_menu_icon(
                tile,
                abs.x + 8,
                abs.y + (b.rect.h - 16) / 2,
                icon_kind,
                fg,
                accent,
            );
            tile.alpha_scale = prev_alpha;
        }
    } else {
        let tw = font::text_width(&b.label, 1);
        let th = font::text_height(1);
        let label = TextItem {
            x: (b.rect.w - tw) / 2,
            y: (b.rect.h - th) / 2,
            orig_x: (b.rect.w - tw) / 2,
            orig_y: (b.rect.h - th) / 2,
            responsive: false,
            text: b.label.clone(),
            color: fg,
            alpha: b.alpha,
            scale: 1,
        };
        draw_text(tile, abs.x, abs.y, &label);
    }
    if b.active && is_icon_only {
        let acc = accent.with_alpha_mul(b.alpha);
        let pill = Rect::new(abs.x + 8, abs.bottom() - 4, (abs.w - 16).max(6), 3);
        draw_rounded_rect(tile, pill, 1, acc);
        draw_rounded_border(tile, abs, b.radius, acc);
        let inset = Rect::new(abs.x + 1, abs.y + 1, (abs.w - 2).max(1), (abs.h - 2).max(1));
        draw_rounded_border(tile, inset, (b.radius - 1).max(0), acc);
    } else if b.active && !active_fill {
        let ring = if b.color.same_rgb(accent) {
            Color::rgb(255, 255, 255)
        } else {
            accent
        }
        .with_alpha_mul(b.alpha);
        draw_rounded_border(tile, abs, b.radius, ring);
        let inset = Rect::new(abs.x + 1, abs.y + 1, (abs.w - 2).max(1), (abs.h - 2).max(1));
        draw_rounded_border(tile, inset, (b.radius - 1).max(0), ring);
    }
    let bg = if active_fill {
        let hov = xiara_lang::ThemeColors::lighten(accent, 0.18);
        if b.pressed {
            xiara_lang::ThemeColors::darken(hov, 0.84)
        } else if b.hovered {
            hov
        } else {
            accent
        }
    } else if b.pressed {
        xiara_lang::ThemeColors::darken(b.hover_color, 0.84)
    } else if b.hovered {
        b.hover_color
    } else {
        b.color
    };
    draw_rounded_rect(tile, abs, b.radius, bg.with_alpha_mul(b.alpha));
}

fn sdf_round_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let out = (qx.max(0.0)).hypot(qy.max(0.0));
    let inside = qx.max(qy).min(0.0);
    out + inside - r
}

fn sdf_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (px - cx).hypot(py - cy) - r
}

fn sdf_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 0.0 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (pax - bax * h).hypot(pay - bay * h)
}

fn sdf_triangle(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    let e0x = bx - ax; let e0y = by - ay;
    let e1x = cx - bx; let e1y = cy - by;
    let e2x = ax - cx; let e2y = ay - cy;
    let v0x = px - ax; let v0y = py - ay;
    let v1x = px - bx; let v1y = py - by;
    let v2x = px - cx; let v2y = py - cy;

    let d0 = sdf_segment(px, py, ax, ay, bx, by);
    let d1 = sdf_segment(px, py, bx, by, cx, cy);
    let d2 = sdf_segment(px, py, cx, cy, ax, ay);
    let d = d0.min(d1).min(d2);

    let s = (e0x * e2y - e0y * e2x).signum();
    let c0 = s * (v0x * e0y - v0y * e0x);
    let c1 = s * (v1x * e1y - v1y * e1x);
    let c2 = s * (v2x * e2y - v2y * e2x);
    if c0 <= 0.0 && c1 <= 0.0 && c2 <= 0.0 { -d } else { d }
}

fn sdf_paint<F: Fn(f32, f32) -> f32>(tile: &mut TileCanvas<'_>, ox: i32, oy: i32, c: Color, f: F) {
    let bounds = Rect::new(ox, oy, 16, 16);
    let Some(inter) = bounds.intersect(tile.rect) else {
        return;
    };
    for py in inter.y..inter.bottom() {
        let ly = (py - oy) as f32 + 0.5;
        for px in inter.x..inter.right() {
            let lx = (px - ox) as f32 + 0.5;
            let d = f(lx, ly);
            let cov = (0.55 - d).clamp(0.0, 1.0);
            if cov > 0.01 {
                let col = c.with_alpha_mul(tile.alpha_scale);
                let a = (col.a as f32 * cov).round() as u8;
                tile.blend_pixel(px, py, Color::rgba(col.r, col.g, col.b, a));
            }
        }
    }
}

fn draw_menu_icon(
    tile: &mut TileCanvas<'_>,
    x: i32,
    y: i32,
    kind: &str,
    _fg: Color,
    accent: Color,
) {
    let white = Color::rgb(248, 250, 252);
    let dark = Color::rgb(24, 24, 27);
    // Strict front-to-back LLR order with smooth anti-aliased SDF coverage:
    // foreground vector shapes FIRST -> accents/borders -> base shape LAST.
    match kind {
        "welcome" => {
            let blue = Color::rgb(56, 189, 248);
            // Window dots + content lines
            sdf_paint(tile, x, y, white, |px, py| {
                sdf_circle(px, py, 3.6, 4.0, 0.9)
                    .min(sdf_circle(px, py, 6.2, 4.0, 0.9))
                    .min(sdf_round_box(px, py, 7.2, 8.8, 4.0, 0.85, 0.7))
            });
            sdf_paint(tile, x, y, Color::rgb(148, 163, 184), |px, py| {
                sdf_round_box(px, py, 6.2, 11.4, 3.0, 0.75, 0.6)
            });
            // Header bar & crisp border
            sdf_paint(tile, x, y, blue, |px, py| {
                let header = sdf_round_box(px, py, 8.0, 4.1, 6.8, 2.0, 1.8);
                let border = (sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.5)).abs() - 0.55;
                header.min(border)
            });
            // Dark body
            sdf_paint(tile, x, y, Color::rgb(30, 41, 59), |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.5)
            });
        }
        "gallery" => {
            // Subtle white center dots
            sdf_paint(tile, x, y, white, |px, py| {
                sdf_circle(px, py, 4.3, 4.3, 1.1)
                    .min(sdf_circle(px, py, 11.7, 4.3, 1.1))
                    .min(sdf_circle(px, py, 4.3, 11.7, 1.1))
                    .min(sdf_circle(px, py, 11.7, 11.7, 1.1))
            });
            // 4 smooth rounded tiles
            sdf_paint(tile, x, y, Color::rgb(139, 92, 246), |px, py| {
                sdf_round_box(px, py, 4.3, 4.3, 3.0, 3.0, 1.3)
            });
            sdf_paint(tile, x, y, Color::rgb(14, 165, 233), |px, py| {
                sdf_round_box(px, py, 11.7, 4.3, 3.0, 3.0, 1.3)
            });
            sdf_paint(tile, x, y, Color::rgb(16, 185, 129), |px, py| {
                sdf_round_box(px, py, 4.3, 11.7, 3.0, 3.0, 1.3)
            });
            sdf_paint(tile, x, y, Color::rgb(245, 158, 11), |px, py| {
                sdf_round_box(px, py, 11.7, 11.7, 3.0, 3.0, 1.3)
            });
        }
        "info" => {
            // Smooth stacked layers (3 rounded pills)
            sdf_paint(tile, x, y, white, |px, py| {
                sdf_round_box(px, py, 8.0, 3.5, 4.2, 0.45, 0.4)
                    .min(sdf_round_box(px, py, 8.0, 7.5, 4.2, 0.45, 0.4))
                    .min(sdf_round_box(px, py, 8.0, 11.5, 4.2, 0.45, 0.4))
            });
            sdf_paint(tile, x, y, Color::rgb(52, 211, 153), |px, py| {
                sdf_round_box(px, py, 8.0, 4.0, 6.2, 1.6, 1.2)
            });
            sdf_paint(tile, x, y, Color::rgb(16, 185, 129), |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.2, 1.6, 1.2)
            });
            sdf_paint(tile, x, y, Color::rgb(5, 150, 105), |px, py| {
                sdf_round_box(px, py, 8.0, 12.0, 6.2, 1.6, 1.2)
            });
        }
        "firefox" | "browser" => {
            // Highlight on globe
            sdf_paint(tile, x, y, Color::rgb(147, 197, 253), |px, py| {
                sdf_circle(px, py, 6.8, 6.6, 1.8)
            });
            // Blue globe core
            sdf_paint(tile, x, y, Color::rgb(59, 130, 246), |px, py| {
                sdf_circle(px, py, 8.0, 8.2, 4.1)
            });
            // Sweeping amber arc
            sdf_paint(tile, x, y, Color::rgb(251, 191, 36), |px, py| {
                let top = sdf_segment(px, py, 3.0, 5.2, 8.2, 2.2) - 1.5;
                let tail = sdf_segment(px, py, 9.8, 13.0, 13.4, 9.2) - 1.4;
                top.min(tail)
            });
            // Smooth orange outer ring
            sdf_paint(tile, x, y, Color::rgb(249, 115, 22), |px, py| {
                sdf_circle(px, py, 8.0, 8.0, 6.9)
            });
        }
        "thunar" | "files" => {
            // Subtle crease line
            sdf_paint(tile, x, y, Color::rgb(217, 119, 6), |px, py| {
                sdf_round_box(px, py, 8.0, 6.0, 5.6, 0.45, 0.35)
            });
            // Light amber front flap
            sdf_paint(tile, x, y, Color::rgb(251, 191, 36), |px, py| {
                sdf_round_box(px, py, 8.0, 9.6, 6.6, 4.2, 1.8)
            });
            // Darker amber folder body + tab
            sdf_paint(tile, x, y, Color::rgb(245, 158, 11), |px, py| {
                let tab = sdf_round_box(px, py, 4.6, 4.0, 3.2, 2.0, 1.2);
                let body = sdf_round_box(px, py, 8.0, 8.8, 6.8, 5.0, 1.9);
                tab.min(body)
            });
        }
        "geany" | "editor" => {
            let teal = Color::rgb(20, 184, 166);
            // Smooth code lines
            sdf_paint(tile, x, y, teal, |px, py| {
                sdf_round_box(px, py, 7.2, 4.8, 3.2, 0.85, 0.6)
            });
            sdf_paint(tile, x, y, Color::rgb(71, 85, 105), |px, py| {
                sdf_round_box(px, py, 6.6, 8.0, 2.6, 0.8, 0.6)
            });
            sdf_paint(tile, x, y, Color::rgb(100, 116, 139), |px, py| {
                sdf_round_box(px, py, 7.8, 11.2, 3.6, 0.8, 0.6)
            });
            // Teal rounded border
            sdf_paint(tile, x, y, teal, |px, py| {
                (sdf_round_box(px, py, 8.0, 8.0, 5.8, 6.8, 2.0)).abs() - 0.55
            });
            // Paper body
            sdf_paint(tile, x, y, Color::rgb(241, 245, 249), |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 5.8, 6.8, 2.0)
            });
        }
        "terminal" => {
            let green = Color::rgb(74, 222, 128);
            // Crisp smooth > _ prompt
            sdf_paint(tile, x, y, green, |px, py| {
                let top = sdf_segment(px, py, 4.2, 5.2, 7.2, 7.8) - 0.85;
                let bot = sdf_segment(px, py, 7.2, 7.8, 4.2, 10.4) - 0.85;
                let bar = sdf_round_box(px, py, 10.4, 10.6, 2.1, 0.75, 0.6);
                top.min(bot).min(bar)
            });
            // Subtle border
            sdf_paint(tile, x, y, Color::rgb(100, 116, 139), |px, py| {
                (sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.4)).abs() - 0.5
            });
            // Dark rounded terminal frame
            sdf_paint(tile, x, y, dark, |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.4)
            });
        }
        "htop" | "monitor" => {
            // Smooth pill CPU bars
            sdf_paint(tile, x, y, Color::rgb(34, 197, 94), |px, py| {
                sdf_round_box(px, py, 4.2, 9.8, 1.0, 2.6, 0.7)
            });
            sdf_paint(tile, x, y, Color::rgb(250, 204, 21), |px, py| {
                sdf_round_box(px, py, 6.9, 8.4, 1.0, 4.0, 0.7)
            });
            sdf_paint(tile, x, y, Color::rgb(239, 68, 68), |px, py| {
                sdf_round_box(px, py, 9.6, 7.5, 1.0, 4.9, 0.7)
            });
            sdf_paint(tile, x, y, Color::rgb(56, 189, 248), |px, py| {
                sdf_round_box(px, py, 12.2, 9.4, 0.9, 3.0, 0.7)
            });
            // Border
            sdf_paint(tile, x, y, Color::rgb(100, 116, 139), |px, py| {
                (sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.4)).abs() - 0.5
            });
            // Dark background
            sdf_paint(tile, x, y, dark, |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.4)
            });
        }
        "calculator" => {
            // Cyan LCD screen
            sdf_paint(tile, x, y, Color::rgb(34, 211, 238), |px, py| {
                sdf_round_box(px, py, 8.0, 4.6, 4.0, 1.7, 0.9)
            });
            // Smooth round keypad buttons
            sdf_paint(tile, x, y, white, |px, py| {
                let mut d = f32::MAX;
                for ry in [8.8, 11.9] {
                    for rx in [4.9, 8.0, 11.1] {
                        d = d.min(sdf_circle(px, py, rx, ry, 1.05));
                    }
                }
                d
            });
            // Slate body
            sdf_paint(tile, x, y, Color::rgb(71, 85, 105), |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.0, 6.8, 2.2)
            });
        }
        "ristretto" | "image" => {
            // Crisp white frame outline
            sdf_paint(tile, x, y, white, |px, py| {
                (sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.2)).abs() - 0.55
            });
            // Yellow sun
            sdf_paint(tile, x, y, Color::rgb(250, 204, 21), |px, py| {
                sdf_circle(px, py, 11.6, 5.2, 1.45)
            });
            // Smooth mountain peaks
            sdf_paint(tile, x, y, Color::rgb(34, 197, 94), |px, py| {
                sdf_triangle(px, py, 1.6, 13.4, 5.8, 7.6, 10.2, 13.4)
            });
            sdf_paint(tile, x, y, Color::rgb(21, 128, 61), |px, py| {
                sdf_triangle(px, py, 6.6, 13.4, 10.9, 8.2, 14.5, 13.4)
            });
            // Sky-blue rounded background
            sdf_paint(tile, x, y, Color::rgb(56, 189, 248), |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.2)
            });
        }
        "paint" => {
            // Brush ferrule & handle
            sdf_paint(tile, x, y, Color::rgb(120, 53, 15), |px, py| {
                sdf_segment(px, py, 12.6, 12.6, 7.8, 6.6) - 1.05
            });
            sdf_paint(tile, x, y, Color::rgb(203, 213, 225), |px, py| {
                sdf_segment(px, py, 8.2, 7.0, 6.8, 5.4) - 1.05
            });
            // Smooth color swatches on canvas
            sdf_paint(tile, x, y, Color::rgb(236, 72, 153), |px, py| {
                sdf_circle(px, py, 5.0, 5.6, 2.4)
            });
            sdf_paint(tile, x, y, Color::rgb(6, 182, 212), |px, py| {
                sdf_circle(px, py, 10.6, 5.6, 2.4)
            });
            sdf_paint(tile, x, y, Color::rgb(250, 204, 21), |px, py| {
                sdf_circle(px, py, 6.2, 10.6, 2.5)
            });
            // White rounded canvas
            sdf_paint(tile, x, y, white, |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.8, 5.9, 2.4)
            });
        }
        "code" => {
            // Clean white VS Code ribbon
            sdf_paint(tile, x, y, white, |px, py| {
                let s1 = sdf_segment(px, py, 3.6, 6.0, 11.4, 12.2) - 1.05;
                let s2 = sdf_segment(px, py, 3.6, 10.0, 11.4, 3.8) - 1.05;
                let bar = sdf_segment(px, py, 11.4, 3.8, 11.4, 12.2) - 1.1;
                s1.min(s2).min(bar)
            });
            // Light-blue side accent
            sdf_paint(tile, x, y, Color::rgb(59, 130, 246), |px, py| {
                sdf_round_box(px, py, 12.2, 8.0, 2.3, 6.6, 1.8)
            });
            // Smooth VS Code rounded square
            sdf_paint(tile, x, y, Color::rgb(0, 122, 204), |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.8, 6.8, 3.2)
            });
        }
        "power" => {
            let red = Color::rgb(239, 68, 68);
            sdf_paint(tile, x, y, red, |px, py| {
                let stem = sdf_segment(px, py, 8.0, 2.4, 8.0, 7.6) - 1.15;
                let ring_d = sdf_circle(px, py, 8.0, 8.8, 5.0).abs() - 1.15;
                // Open gap at top of ring for power symbol
                let gap = (px - 8.0).abs() < 2.2 && py < 6.4;
                if gap { stem } else { stem.min(ring_d) }
            });
        }
        "restart" => {
            let amber = Color::rgb(245, 158, 11);
            sdf_paint(tile, x, y, amber, |px, py| {
                let ring_d = sdf_circle(px, py, 8.0, 8.2, 5.0).abs() - 1.1;
                let cut = px > 9.0 && py < 7.2;
                let arrow = sdf_triangle(px, py, 10.6, 1.4, 14.0, 5.4, 8.6, 5.6);
                if cut { arrow } else { ring_d.min(arrow) }
            });
        }
        "settings" => {
            let slate = Color::rgb(148, 163, 184);
            sdf_paint(tile, x, y, dark, |px, py| {
                sdf_circle(px, py, 8.0, 8.0, 2.2)
            });
            sdf_paint(tile, x, y, slate, |px, py| {
                let mut d = sdf_circle(px, py, 8.0, 8.0, 4.6);
                for i in 0..8 {
                    let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                    let tx = 8.0 + ang.cos() * 5.2;
                    let ty = 8.0 + ang.sin() * 5.2;
                    d = d.min(sdf_circle(px, py, tx, ty, 1.35));
                }
                d
            });
        }
        "game" => {
            let purple = Color::rgb(168, 85, 247);
            sdf_paint(tile, x, y, white, |px, py| {
                sdf_round_box(px, py, 5.0, 8.0, 1.9, 0.65, 0.5)
                    .min(sdf_round_box(px, py, 5.0, 8.0, 0.65, 1.9, 0.5))
            });
            sdf_paint(tile, x, y, Color::rgb(250, 204, 21), |px, py| {
                sdf_circle(px, py, 10.8, 6.8, 1.0)
            });
            sdf_paint(tile, x, y, Color::rgb(74, 222, 128), |px, py| {
                sdf_circle(px, py, 12.2, 9.0, 1.0)
            });
            sdf_paint(tile, x, y, purple, |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.8, 4.4, 3.6)
            });
        }
        "media" => {
            let pink = Color::rgb(236, 72, 153);
            sdf_paint(tile, x, y, white, |px, py| {
                sdf_triangle(px, py, 6.2, 4.8, 11.4, 8.0, 6.2, 11.2)
            });
            sdf_paint(tile, x, y, pink, |px, py| {
                sdf_circle(px, py, 8.0, 8.0, 6.8)
            });
        }
        _ => {
            sdf_paint(tile, x, y, white, |px, py| {
                sdf_circle(px, py, 5.6, 5.6, 1.55)
                    .min(sdf_circle(px, py, 10.4, 5.6, 1.55))
                    .min(sdf_circle(px, py, 5.6, 10.4, 1.55))
                    .min(sdf_circle(px, py, 10.4, 10.4, 1.55))
            });
            sdf_paint(tile, x, y, accent, |px, py| {
                sdf_round_box(px, py, 8.0, 8.0, 6.8, 6.8, 3.2)
            });
        }
    }
}

fn draw_menu(
    tile: &mut TileCanvas<'_>,
    m: &MenuPanel,
    focused_input: Option<&str>,
    accent: Color,
    surface: Color,
    muted: Color,
) {
    if !m.visible || m.rect.intersect(tile.rect).is_none() {
        return;
    }
    for (i, item) in m.items.iter().enumerate() {
        let ir = m.item_rect(i);
        let text_color = if item.hovered {
            Color::rgb(255, 255, 255)
        } else {
            m.text_color
        };
        let text_x = if item.icon.is_some() { 32 } else { 12 };
        let label = TextItem {
            x: text_x,
            y: 7,
            orig_x: text_x,
            orig_y: 7,
            responsive: false,
            text: item.label.clone(),
            color: text_color,
            alpha: 255,
            scale: 1,
        };
        draw_text(tile, ir.x, ir.y, &label);
        if let Some(ref icon_kind) = item.icon {
            draw_menu_icon(tile, ir.x + 8, ir.y + 6, icon_kind, text_color, accent);
        }
        if item.hovered {
            draw_rounded_rect(tile, ir, 6, accent);
        } else if item.active {
            let bar_rect = Rect::new(ir.x + 2, ir.y + 5, 3, (ir.h - 10).max(4));
            draw_rounded_rect(tile, bar_rect, 1, accent);
            draw_rounded_border(tile, ir, 6, accent);
        }
    }
    for ic in &m.icons {
        draw_icon(tile, m.rect.x, m.rect.y, ic);
    }
    for el in &m.elements {
        draw_element_sharp(tile, m.rect.x, m.rect.y, el, focused_input, accent, muted, 255);
    }
    for b in &m.buttons {
        draw_button(tile, m.rect.x, m.rect.y, b, accent, surface);
    }
    for t in &m.texts {
        draw_text(tile, m.rect.x, m.rect.y, t);
    }
    if let Some(sep) = m.separator_rect() {
        draw_rect(
            tile,
            sep,
            Color::rgba(muted.r, muted.g, muted.b, 110).with_alpha_mul(m.alpha),
        );
    }
    if let Some((track, fill_w)) = m.progress_bar_layout() {
        if fill_w > 0 {
            draw_rounded_rect(
                tile,
                Rect::new(track.x, track.y, fill_w, track.h),
                1,
                accent.with_alpha_mul(m.alpha),
            );
        }
        draw_rounded_rect(
            tile,
            track,
            1,
            Color::rgba(muted.r, muted.g, muted.b, 88).with_alpha_mul(m.alpha),
        );
    }
    if m.alpha > 0 {
        if let Some(bc) = m.border {
            draw_rounded_border(tile, m.rect, m.radius, bc.with_alpha_mul(m.alpha));
        }
        draw_rounded_rect(tile, m.rect, m.radius, m.color.with_alpha_mul(m.alpha));
    }
}

fn draw_bar(
    tile: &mut TileCanvas<'_>,
    bar: &BarPanel,
    focused_input: Option<&str>,
    accent: Color,
    surface: Color,
    muted: Color,
) {
    if !bar.visible || bar.rect.intersect(tile.rect).is_none() {
        return;
    }
    for ic in &bar.icons {
        draw_icon(tile, bar.rect.x, bar.rect.y, ic);
    }
    for el in &bar.elements {
        draw_element_sharp(tile, bar.rect.x, bar.rect.y, el, focused_input, accent, muted, 255);
    }
    for b in &bar.buttons {
        draw_button(tile, bar.rect.x, bar.rect.y, b, accent, surface);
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
            alpha: 255,
            scale: 1,
        };
        draw_text(tile, bar.rect.x, bar.rect.y, &clock);
    }
    if bar.alpha > 0 {
        if let Some(bc) = bar.border {
            draw_rounded_border(tile, bar.rect, bar.radius, bc.with_alpha_mul(bar.alpha));
        }
        draw_rounded_rect(tile, bar.rect, bar.radius, bar.color.with_alpha_mul(bar.alpha));
    }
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

fn sd_arrow_poly(lx: f32, ly: f32, s: f32) -> f32 {
    let poly: [(f32, f32); 6] = [
        (0.0, 0.0),
        (0.0, s * 0.92),
        (s * 0.28, s * 0.68),
        (s * 0.45, s * 1.02),
        (s * 0.60, s * 0.94),
        (s * 0.42, s * 0.62),
    ];
    let mut min_d = f32::MAX;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        min_d = min_d.min(point_to_seg_dist(lx, ly, a.0, a.1, b.0, b.1));
    }
    if point_in_poly(lx, ly, &poly) {
        -min_d
    } else {
        min_d
    }
}

fn sd_double_arrow(lx: f32, ly: f32, half_len: f32) -> f32 {
    let shaft = sdf_segment(lx, ly, -half_len + 3.2, 0.0, half_len - 3.2, 0.0) - 1.15;
    let left_head = sdf_triangle(
        lx,
        ly,
        -half_len,
        0.0,
        -half_len + 4.4,
        -3.8,
        -half_len + 4.4,
        3.8,
    );
    let right_head = sdf_triangle(
        lx,
        ly,
        half_len,
        0.0,
        half_len - 4.4,
        -3.8,
        half_len - 4.4,
        3.8,
    );
    shaft.min(left_head).min(right_head)
}

fn sample_spinner(lx: f32, ly: f32, cx: f32, cy: f32, r: f32, thick: f32, phase: f32, accent: Color) -> Option<(u8, u8, u8, f32)> {
    let dx = lx - cx;
    let dy = ly - cy;
    let dist = dx.hypot(dy);
    let ring = (dist - r).abs() - thick;
    let outer = (0.7 - ring).clamp(0.0, 1.0);
    if outer <= 0.0 {
        return None;
    }
    let ang = dy.atan2(dx);
    let mut diff = ang - phase;
    while diff < 0.0 {
        diff += std::f32::consts::TAU;
    }
    while diff >= std::f32::consts::TAU {
        diff -= std::f32::consts::TAU;
    }
    let in_arc = diff < 2.2;
    let (cr, cg, cb) = if in_arc {
        (accent.r as f32, accent.g as f32, accent.b as f32)
    } else {
        (148.0, 163.0, 184.0)
    };
    let a = if in_arc { outer } else { outer * 0.55 };
    Some((cr.round() as u8, cg.round() as u8, cb.round() as u8, a))
}

fn sample_cursor_pixel(
    m: &crate::scene::MouseLayer,
    lx: f32,
    ly: f32,
    accent: Color,
) -> Option<(u8, u8, u8, f32)> {
    use crate::scene::CursorKind;
    let s = m.size.clamp(12, 48) as f32;
    let k = s / 20.0;
    let nx = lx / k;
    let ny = ly / k;
    let outline_w = (1.15 * k).clamp(0.9, 2.0);

    let shade_sdf = |signed: f32| -> Option<(u8, u8, u8, f32)> {
        let outer = (0.7 - (signed - outline_w)).clamp(0.0, 1.0);
        if outer <= 0.0 {
            return None;
        }
        let inner = (0.7 - signed).clamp(0.0, 1.0);
        let r = (m.outline.r as f32 * (1.0 - inner) + m.color.r as f32 * inner).round() as u8;
        let g = (m.outline.g as f32 * (1.0 - inner) + m.color.g as f32 * inner).round() as u8;
        let b = (m.outline.b as f32 * (1.0 - inner) + m.color.b as f32 * inner).round() as u8;
        Some((r, g, b, outer))
    };

    match m.kind {
        CursorKind::Default => shade_sdf(sd_arrow_poly(nx, ny, 20.0) * k),
        CursorKind::TextSelect => {
            let hh = 8.8;
            let stem = sdf_segment(nx, ny, 0.0, -hh + 1.0, 0.0, hh - 1.0) - 0.75;
            let top = sdf_segment(nx, ny, -3.8, -hh, 3.8, -hh) - 0.75;
            let bot = sdf_segment(nx, ny, -3.8, hh, 3.8, hh) - 0.75;
            shade_sdf(stem.min(top).min(bot) * k)
        }
        CursorKind::Click => {
            let index = sdf_segment(nx, ny, 0.0, 0.8, 0.0, 9.6) - 1.85;
            let palm = sdf_round_box(nx, ny, 3.6, 11.2, 4.6, 4.2, 3.2);
            let mid = sdf_segment(nx, ny, 3.0, 7.6, 3.0, 10.6) - 1.5;
            let ring = sdf_segment(nx, ny, 5.6, 8.2, 5.6, 11.0) - 1.45;
            let pinky = sdf_segment(nx, ny, 7.9, 9.3, 7.9, 11.8) - 1.3;
            let thumb = sdf_segment(nx, ny, -3.0, 9.6, 0.6, 12.6) - 1.65;
            shade_sdf(index.min(palm).min(mid).min(ring).min(pinky).min(thumb) * k)
        }
        CursorKind::Horizontal => shade_sdf(sd_double_arrow(nx, ny, 9.6) * k),
        CursorKind::Vertical => shade_sdf(sd_double_arrow(ny, nx, 9.6) * k),
        CursorKind::Diagonal => {
            let c = std::f32::consts::FRAC_1_SQRT_2;
            let rx = nx * c + ny * c;
            let ry = -nx * c + ny * c;
            shade_sdf(sd_double_arrow(rx, ry, 9.6) * k)
        }
        CursorKind::Diagonal2 => {
            let c = std::f32::consts::FRAC_1_SQRT_2;
            let rx = nx * c - ny * c;
            let ry = nx * c + ny * c;
            shade_sdf(sd_double_arrow(rx, ry, 9.6) * k)
        }
        CursorKind::Loading => {
            let bg_ring = ((nx.hypot(ny) - 6.6).abs() - 2.3) * k;
            if let Some(sp) =
                sample_spinner(lx, ly, 0.0, 0.0, 6.6 * k, 1.55 * k, m.anim_phase, accent)
            {
                Some(sp)
            } else {
                shade_sdf(bg_ring)
            }
        }
        CursorKind::LoadingBg => {
            if let Some(arrow) = shade_sdf(sd_arrow_poly(nx, ny, 18.0) * k) {
                Some(arrow)
            } else {
                sample_spinner(
                    lx,
                    ly,
                    13.5 * k,
                    14.5 * k,
                    4.4 * k,
                    1.25 * k,
                    m.anim_phase,
                    accent,
                )
            }
        }
    }
}

/// Sleek anti-aliased SDF pointer supporting all 9 XiaraOS cursor shapes.
fn draw_mouse(tile: &mut TileCanvas<'_>, scene: &Scene) {
    let m = &scene.mouse;
    let Some(inter) = m.bounds().intersect(tile.rect) else {
        return;
    };
    let ox = m.x as f32;
    let oy = m.y as f32;
    let accent = scene.theme.accent;

    for py in inter.y..inter.bottom() {
        for px in inter.x..inter.right() {
            let lx = px as f32 + 0.5 - ox;
            let ly = py as f32 + 0.5 - oy;
            if let Some((r, g, b, outer)) = sample_cursor_pixel(m, lx, ly, accent) {
                let a = (outer * 255.0).round() as u8;
                tile.blend_pixel(px, py, Color::rgba(r, g, b, a));
            }
        }
    }
}

/// Renders the active SDF cursor into a small premultiplied RGBA sprite
/// so wlroots can composite it cleanly above embedded Wayland client windows.
pub fn render_cursor_sprite(scene: &Scene) -> (i32, i32, u32, u32, Vec<u8>) {
    let m = &scene.mouse;
    let bounds = m.bounds();
    let w = bounds.w.max(1) as usize;
    let h = bounds.h.max(1) as usize;
    let mut rgba = vec![0u8; w * h * 4];
    let ox = m.x as f32 - bounds.x as f32;
    let oy = m.y as f32 - bounds.y as f32;
    let accent = scene.theme.accent;

    for py in 0..h {
        for px in 0..w {
            let lx = px as f32 + 0.5 - ox;
            let ly = py as f32 + 0.5 - oy;
            if let Some((r, g, b, outer)) = sample_cursor_pixel(m, lx, ly, accent) {
                let i = (py * w + px) * 4;
                rgba[i] = (r as f32 * outer).round().clamp(0.0, 255.0) as u8;
                rgba[i + 1] = (g as f32 * outer).round().clamp(0.0, 255.0) as u8;
                rgba[i + 2] = (b as f32 * outer).round().clamp(0.0, 255.0) as u8;
                rgba[i + 3] = (outer * 255.0).round().clamp(0.0, 255.0) as u8;
            }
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
