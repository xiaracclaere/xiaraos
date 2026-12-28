use std::fs;
use std::path::Path;

use xiara_lang::{
    Color, ElementEventKind, ElementFunction, ResizeMode, UiElementBinary, UiIconBinary,
    PLACEHOLDER_ACCENT, PLACEHOLDER_ACCENT_BORDER, PLACEHOLDER_BACKGROUND, PLACEHOLDER_BORDER,
    PLACEHOLDER_SURFACE, PLACEHOLDER_TEXT, PLACEHOLDER_TITLEBAR,
};

fn set_px(buf: &mut [u8], w: usize, x: usize, y: usize, c: Color) {
    let i = (y * w + x) * 4;
    buf[i] = c.r;
    buf[i + 1] = c.g;
    buf[i + 2] = c.b;
    buf[i + 3] = 255; // 100% opaque, zero transparency
}

fn fill_rect(buf: &mut [u8], w: usize, h: usize, x0: usize, y0: usize, x1: usize, y1: usize, c: Color) {
    for y in y0..y1.min(h) {
        for x in x0..x1.min(w) {
            set_px(buf, w, x, y, c);
        }
    }
}

fn stroke_border(buf: &mut [u8], w: usize, h: usize, c: Color) {
    for x in 0..w {
        set_px(buf, w, x, 0, c);
        set_px(buf, w, x, h - 1, c);
    }
    for y in 0..h {
        set_px(buf, w, 0, y, c);
        set_px(buf, w, w - 1, y, c);
    }
}

fn blend_opaque(dst: Color, src: Color, cov: f32) -> Color {
    let a = cov.clamp(0.0, 1.0);
    Color::rgb(
        (dst.r as f32 * (1.0 - a) + src.r as f32 * a).round() as u8,
        (dst.g as f32 * (1.0 - a) + src.g as f32 * a).round() as u8,
        (dst.b as f32 * (1.0 - a) + src.b as f32 * a).round() as u8,
    )
}

fn make_window_skin() -> UiElementBinary {
    let (w, h) = (256usize, 192usize);
    let mut px = vec![0u8; w * h * 4];
    fill_rect(&mut px, w, h, 0, 0, w, 34, PLACEHOLDER_TITLEBAR);
    fill_rect(&mut px, w, h, 0, 34, w, 35, PLACEHOLDER_BORDER);
    fill_rect(&mut px, w, h, 0, 35, w, h, PLACEHOLDER_SURFACE);
    stroke_border(&mut px, w, h, PLACEHOLDER_BORDER);
    UiElementBinary {
        width: w as u32,
        height: h as u32,
        tile_size: 16,
        corner_radius: 15,
        vulkan_round: true,
        resize_mode: ResizeMode::Resizable,
        name: "window".to_string(),
        functions: vec![],
        pixels: px,
    }
}

fn make_card() -> UiElementBinary {
    let (w, h) = (240usize, 96usize);
    let mut px = vec![0u8; w * h * 4];
    fill_rect(&mut px, w, h, 0, 0, w, h, PLACEHOLDER_SURFACE);
    fill_rect(&mut px, w, h, 0, 0, w, 4, PLACEHOLDER_ACCENT);
    stroke_border(&mut px, w, h, PLACEHOLDER_BORDER);
    UiElementBinary {
        width: w as u32,
        height: h as u32,
        tile_size: 16,
        corner_radius: 12,
        vulkan_round: true,
        resize_mode: ResizeMode::Resizable,
        name: "card".to_string(),
        functions: vec![ElementFunction {
            event: ElementEventKind::OnClick,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            action: "dev_decide".to_string(),
        }],
        pixels: px,
    }
}

fn make_input_box() -> UiElementBinary {
    let (w, h) = (220usize, 38usize);
    let mut px = vec![0u8; w * h * 4];
    fill_rect(&mut px, w, h, 0, 0, w, h, PLACEHOLDER_BACKGROUND);
    stroke_border(&mut px, w, h, PLACEHOLDER_BORDER);
    UiElementBinary {
        width: w as u32,
        height: h as u32,
        tile_size: 16,
        corner_radius: 8,
        vulkan_round: true,
        resize_mode: ResizeMode::DevDecide,
        name: "input_box".to_string(),
        functions: vec![ElementFunction {
            event: ElementEventKind::OnClick,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            action: "dev_decide".to_string(),
        }],
        pixels: px,
    }
}

fn make_toggle(on: bool) -> UiElementBinary {
    let (w, h) = (56usize, 28usize);
    let bg = if on {
        PLACEHOLDER_ACCENT
    } else {
        PLACEHOLDER_BORDER
    };
    let mut px = vec![0u8; w * h * 4];
    fill_rect(&mut px, w, h, 0, 0, w, h, bg);
    let cx = if on { (w - 14) as f32 } else { 14.0 };
    let cy = (h as f32) * 0.5;
    let r = 10.0f32;
    let knob = Color::rgb(255, 255, 255);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy)) - r;
            let cov = (0.6 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                set_px(&mut px, w, x, y, blend_opaque(bg, knob, cov));
            }
        }
    }
    UiElementBinary {
        width: w as u32,
        height: h as u32,
        tile_size: 14,
        corner_radius: 14,
        vulkan_round: true,
        resize_mode: ResizeMode::Fixed,
        name: if on { "toggle_on" } else { "toggle_off" }.to_string(),
        functions: vec![ElementFunction {
            event: ElementEventKind::OnClick,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            action: "dev_decide".to_string(),
        }],
        pixels: px,
    }
}

fn make_badge() -> UiElementBinary {
    let (w, h) = (104usize, 28usize);
    let mut px = vec![0u8; w * h * 4];
    fill_rect(&mut px, w, h, 0, 0, w, h, PLACEHOLDER_ACCENT);
    stroke_border(&mut px, w, h, PLACEHOLDER_ACCENT_BORDER);
    UiElementBinary {
        width: w as u32,
        height: h as u32,
        tile_size: 14,
        corner_radius: 14,
        vulkan_round: true,
        resize_mode: ResizeMode::DevDecide,
        name: "badge".to_string(),
        functions: vec![ElementFunction {
            event: ElementEventKind::OnClick,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            action: "dev_decide".to_string(),
        }],
        pixels: px,
    }
}

fn make_progress_bar() -> UiElementBinary {
    let (w, h) = (220usize, 16usize);
    let mut px = vec![0u8; w * h * 4];
    fill_rect(&mut px, w, h, 0, 0, w, h, PLACEHOLDER_BACKGROUND);
    let fill_w = (w * 68) / 100;
    fill_rect(&mut px, w, h, 0, 0, fill_w, h, PLACEHOLDER_ACCENT);
    stroke_border(&mut px, w, h, PLACEHOLDER_BORDER);
    UiElementBinary {
        width: w as u32,
        height: h as u32,
        tile_size: 16,
        corner_radius: 8,
        vulkan_round: true,
        resize_mode: ResizeMode::Resizable,
        name: "progress_bar".to_string(),
        functions: vec![],
        pixels: px,
    }
}

fn set_px_rgba(buf: &mut [u8], w: usize, x: usize, y: usize, r: u8, g: u8, b: u8, a: u8) {
    let i = (y * w + x) * 4;
    buf[i] = r;
    buf[i + 1] = g;
    buf[i + 2] = b;
    buf[i + 3] = a;
}

fn sdf_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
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

fn make_settings_icon() -> UiIconBinary {
    let (w, h) = (16usize, 16usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        let ly = y as f32 + 0.5;
        for x in 0..w {
            let lx = x as f32 + 0.5;
            let mut d = (lx - 8.0).hypot(ly - 8.0) - 4.7;
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let tx = 8.0 + ang.cos() * 5.2;
                let ty = 8.0 + ang.sin() * 5.2;
                d = d.min((lx - tx).hypot(ly - ty) - 1.35);
            }
            let hole = 2.35 - (lx - 8.0).hypot(ly - 8.0);
            let final_d = d.max(hole);
            let cov = (0.55 - final_d).clamp(0.0, 1.0);
            if cov > 0.01 {
                let a = (cov * 255.0).round() as u8;
                set_px_rgba(&mut px, w, x, y, 203, 213, 225, a);
            }
        }
    }
    UiIconBinary {
        width: w as u32,
        height: h as u32,
        tile_size: 16,
        name: "settings".to_string(),
        pixels: px,
    }
}

fn make_arrow_right_icon() -> UiIconBinary {
    let (w, h) = (16usize, 16usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        let ly = y as f32 + 0.5;
        for x in 0..w {
            let lx = x as f32 + 0.5;
            let shaft = sdf_seg(lx, ly, 3.0, 8.0, 12.2, 8.0) - 1.05;
            let top = sdf_seg(lx, ly, 8.6, 4.0, 12.6, 8.0) - 1.05;
            let bot = sdf_seg(lx, ly, 8.6, 12.0, 12.6, 8.0) - 1.05;
            let d = shaft.min(top).min(bot);
            let cov = (0.55 - d).clamp(0.0, 1.0);
            if cov > 0.01 {
                let a = (cov * 255.0).round() as u8;
                set_px_rgba(&mut px, w, x, y, 226, 232, 240, a);
            }
        }
    }
    UiIconBinary {
        width: w as u32,
        height: h as u32,
        tile_size: 16,
        name: "arrow_right".to_string(),
        pixels: px,
    }
}

fn main() {
    let _ = PLACEHOLDER_TEXT; // exported for completeness
    let out_dir = Path::new("ui/assets");
    fs::create_dir_all(out_dir).expect("create ui/assets");

    let assets: &[(&str, UiElementBinary)] = &[
        ("window.xiarauielement", make_window_skin()),
        ("card.xiarauielement", make_card()),
        ("input_box.xiarauielement", make_input_box()),
        ("toggle_on.xiarauielement", make_toggle(true)),
        ("toggle_off.xiarauielement", make_toggle(false)),
        ("badge.xiarauielement", make_badge()),
        ("progress_bar.xiarauielement", make_progress_bar()),
    ];

    for (filename, el) in assets {
        let path = out_dir.join(filename);
        el.save_file(&path).expect("save asset");
        println!(
            "[mkassets] wrote {} ({}x{}, radius={}, resize={:?})",
            path.display(),
            el.width,
            el.height,
            el.corner_radius,
            el.resize_mode
        );
    }

    let icons: &[(&str, UiIconBinary)] = &[
        ("settings.xiarauiicon", make_settings_icon()),
        ("arrow_right.xiarauiicon", make_arrow_right_icon()),
    ];
    for (filename, ic) in icons {
        let path = out_dir.join(filename);
        ic.save_file(&path).expect("save icon");
        println!(
            "[mkassets] wrote {} ({}x{} smooth SDF icon)",
            path.display(),
            ic.width,
            ic.height
        );
    }
}
