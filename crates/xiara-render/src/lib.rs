pub mod font;
pub mod llr;
pub mod scene;
pub mod scm;

pub use llr::{render_cursor_sprite, FrameOutput, FrameStats, LlrRenderer};
pub use scene::{
    ActionResult, AppIndicator, ClientPlacement, CursorKind, ElementWidget, IconWidget,
    ResizeEdges, Scene,
};
pub use scm::{DirtyGrid, Rect, RoundedRect, TILE_SIZE};

#[cfg(test)]
mod tests {
    use super::*;
    use xiara_lang::parse_str;

    fn sample_scene() -> Scene {
        let src = r#"
desktop color=#112233
bar id=app_bar kind=app position=bottom height=40 color=#00ff00ff
window id=top title="Top" x=20 y=20 w=120 h=100 z=2 radius=0 color=#ff0000ff
window id=bot title="Bot" x=60 y=60 w=120 h=100 z=1 radius=0 color=#0000ffff
menu id=ctx kind=right_click x=40 y=40 w=100 h=60 radius=0 color=#ffff00ff visible=true
"#;
        let doc = parse_str(src).unwrap();
        Scene::from_document(&doc, 320, 240)
    }

    #[test]
    fn llr_respects_layer_order_and_skips_occluded_pixels() {
        let mut scene = sample_scene();
        scene.mouse.x = 300;
        scene.mouse.y = 20;
        let mut renderer = LlrRenderer::new(320, 240);
        let out = renderer.render_frame(&mut scene);

        assert!(out.stats.dirty_tiles > 0);
        assert!(out.stats.pixels_skipped_llr > 0, "LLR must skip covered pixels");

        // Pixel (50,50) is inside Menu (yellow) over Window top (red) -> yellow wins.
        let px = |x: usize, y: usize| {
            let i = (y * 320 + x) * 4;
            [
                renderer.pixels[i],
                renderer.pixels[i + 1],
                renderer.pixels[i + 2],
            ]
        };
        assert_eq!(px(50, 50), [255, 255, 0]);
        // Pixel (30,80) is inside Window top (red), outside Menu (x=40..140, y=40..100).
        assert_eq!(px(30, 80), [255, 0, 0]);
        // Pixel (110,110) is inside Window top (red) over Window bot (blue) -> red wins.
        assert_eq!(px(110, 110), [255, 0, 0]);
        // Pixel (150,130) is inside Window bot (blue) only -> blue wins.
        assert_eq!(px(150, 130), [0, 0, 255]);
        // Pixel (10,220) is inside App Bar (green).
        assert_eq!(px(10, 220), [0, 255, 0]);
    }

    #[test]
    fn scm_skips_clean_frames_and_only_repaints_moved_tiles() {
        let mut scene = sample_scene();
        let mut renderer = LlrRenderer::new(320, 240);

        let first = renderer.render_frame(&mut scene);
        assert_eq!(first.stats.dirty_tiles, first.stats.total_tiles);

        // Unchanged frame: 0 dirty tiles.
        let second = renderer.render_frame(&mut scene);
        assert_eq!(second.stats.dirty_tiles, 0);
        assert_eq!(second.stats.pixels_rendered, 0);
        assert_eq!(second.stats.pixels_skipped_scm, 320 * 240);

        // Move mouse slightly: only old+new tiles become dirty.
        scene.move_mouse(200, 100);
        let third = renderer.render_frame(&mut scene);
        assert!(third.stats.dirty_tiles > 0);
        assert!(third.stats.dirty_tiles < third.stats.total_tiles);
        assert!(third.stats.pixels_skipped_scm > 0);
    }

    #[test]
    fn binary_element_populates_corner_under_buffer_and_hitboxes() {
        use xiara_lang::{Color, ElementEventKind, ElementFunction, ThemeColors, UiElementBinary};

        let mut pixels = Vec::with_capacity(40 * 40 * 4);
        for _ in 0..40 * 40 {
            pixels.extend_from_slice(&[85, 0, 255, 255]); // canonical placeholder accent #5500ff
        }
        let el_data = UiElementBinary {
            width: 40,
            height: 40,
            tile_size: 16,
            corner_radius: 10,
            vulkan_round: true,
            resize_mode: xiara_lang::ResizeMode::Fixed,
            name: "accent_btn".to_string(),
            functions: vec![ElementFunction {
                event: ElementEventKind::OnClick,
                x: 0,
                y: 0,
                w: 0,
                h: 0,
                action: "dev_decide".to_string(),
            }],
            pixels,
        };

        let mut overrides = ThemeColors::default();
        overrides.accent = Color::rgb(16, 185, 129); // remap #5500ff -> emerald green
        overrides.accent_border = ThemeColors::darken(overrides.accent, 0.66);

        let doc = parse_str("desktop color=#0000ff").unwrap();
        let mut scene = Scene::from_document(&doc, 128, 128);
        scene.mouse.x = 120;
        scene.mouse.y = 120;
        scene.windows.top_elements.push(ElementWidget {
            id: "accent_btn".to_string(),
            rect: Rect::new(20, 20, 40, 40),
            orig_rect: Rect::new(20, 20, 40, 40),
            responsive: true,
            radius: 10,
            resizable: false,
            is_window_skin: false,
            editable: false,
            placeholder: String::new(),
            has_user_text: false,
            data: el_data,
            label: Some("OK".to_string()),
            text_color: Color::rgb(255, 255, 255),
            text_scale: 1,
            on_click: Some("my_dev_fn".to_string()),
            on_right_click: None,
            on_hover: None,
            color_overrides: overrides,
            border_color: None,
            tint: None,
            alpha: 255,
            hovered: false,
            pressed: false,
        });
        scene.dirty.mark_all_dirty();

        let mut renderer = LlrRenderer::new(128, 128);
        let out = renderer.render_frame(&mut scene);
        assert_eq!(out.rounded_rects.len(), 1);
        assert_eq!(out.rounded_rects[0].radius, 10.0);

        // Corner pixel (20, 20): main buffer has remapped emerald green, under buffer has desktop blue.
        let ci = (20 * 128 + 20) * 4;
        assert_eq!(&renderer.pixels[ci..ci + 3], &[16, 185, 129]);
        assert_eq!(&renderer.under_pixels[ci..ci + 3], &[0, 0, 255]);

        // Clicking inside resolves `dev_decide` -> ActionResult::Custom("my_dev_fn").
        scene.move_mouse(35, 35);
        assert_eq!(
            scene.left_click(),
            ActionResult::Custom("my_dev_fn".to_string())
        );
    }

    #[test]
    fn toggle_theme_switches_dark_gray_and_light_white_preserving_window_rect() {
        let src = r#"
theme dark default
theme light
desktop color=background
window id=w1 title="Demo" x=20 y=20 w=100 h=80 radius=0 color=surface title_color=titlebar
"#;
        let doc = parse_str(src).unwrap();
        let mut scene = Scene::from_document(&doc, 200, 160);
        scene.mouse.x = 190;
        scene.mouse.y = 150;
        // Simulate dragging window to a new position before switching theme.
        scene.windows.windows[0].rect.x = 50;
        scene.windows.windows[0].rect.y = 30;
        scene.dirty.mark_all_dirty();

        let mut renderer = LlrRenderer::new(200, 160);
        renderer.render_frame(&mut scene);
        let px = |r: &LlrRenderer, x: usize, y: usize| {
            let i = (y * 200 + x) * 4;
            [r.pixels[i], r.pixels[i + 1], r.pixels[i + 2]]
        };
        assert_eq!(scene.active_theme, "dark");
        assert_eq!(px(&renderer, 10, 10), [0x1c, 0x1c, 0x1e]); // dark gray background
        assert_eq!(px(&renderer, 80, 80), [0x2c, 0x2c, 0x2e]); // dark gray window surface

        scene.toggle_theme();
        assert_eq!(scene.active_theme, "light");
        assert_eq!(scene.windows.windows[0].rect.x, 50); // preserved!
        renderer.render_frame(&mut scene);
        assert_eq!(px(&renderer, 10, 10), [0xf4, 0xf4, 0xf5]); // light background
        assert_eq!(px(&renderer, 80, 80), [0xff, 0xff, 0xff]); // white window surface
    }

    #[test]
    fn occluded_rounded_element_corners_are_not_tagged_for_vulkan() {
        use xiara_lang::{Color, ThemeColors, UiElementBinary};

        let mut pixels = Vec::with_capacity(40 * 40 * 4);
        for _ in 0..40 * 40 {
            pixels.extend_from_slice(&[85, 0, 255, 255]);
        }
        let el_data = UiElementBinary {
            width: 40,
            height: 40,
            tile_size: 16,
            corner_radius: 10,
            vulkan_round: true,
            resize_mode: xiara_lang::ResizeMode::Fixed,
            name: "btn".to_string(),
            functions: vec![],
            pixels,
        };

        let doc = parse_str(
            r#"
desktop color=#0000ff
window id=back title="Back" x=10 y=10 w=100 h=100 z=1 radius=0 color=#222222ff
window id=front title="Front" x=45 y=10 w=80 h=100 z=2 radius=0 color=#00ff00ff
"#,
        )
        .unwrap();
        let mut scene = Scene::from_document(&doc, 160, 140);
        scene.mouse.x = 150;
        scene.mouse.y = 130;
        // Put the rounded element inside the back window (x=20..60, y=50..90).
        // Left corner (20,50) is uncovered; right corner (59,50) is covered by `front` window (x=45..125).
        let back_win = scene.windows.windows.iter_mut().find(|w| w.id == "back").unwrap();
        back_win.elements.push(ElementWidget {
            id: "btn".to_string(),
            rect: Rect::new(10, 40, 40, 40),
            orig_rect: Rect::new(10, 40, 40, 40),
            responsive: true,
            radius: 10,
            resizable: false,
            is_window_skin: false,
            editable: false,
            placeholder: String::new(),
            has_user_text: false,
            data: el_data,
            label: None,
            text_color: Color::rgb(255, 255, 255),
            text_scale: 1,
            on_click: None,
            on_right_click: None,
            on_hover: None,
            color_overrides: ThemeColors::dark_gray(),
            border_color: Some(Color::rgb(57, 1, 168)),
            tint: None,
            alpha: 255,
            hovered: false,
            pressed: false,
        });
        scene.dirty.mark_all_dirty();

        let mut renderer = LlrRenderer::new(160, 140);
        let out = renderer.render_frame(&mut scene);
        assert_eq!(out.rounded_rects.len(), 1);

        // Uncovered top-left corner (20,50) MUST be tagged with rect_id = 1.
        let uncov = (50 * 160 + 20) * 4;
        assert_eq!(renderer.under_pixels[uncov + 3], 1);

        // Covered top-right corner (59,50) under the front window MUST have tag = 0.
        let cov = (50 * 160 + 59) * 4;
        assert_eq!(renderer.under_pixels[cov + 3], 0);
        assert_eq!(&renderer.pixels[cov..cov + 3], &[0, 255, 0]);
    }

    #[test]
    fn menus_close_on_option_click_and_outside_click() {
        let doc = parse_str(
            r#"
desktop color=#1c1c1e
menu id=ctx kind=right_click x=20 y=20 w=140 visible=true
  item "Cycle" action=cycle_shader
menu id=wm kind=window x=180 y=20 w=140 visible=true
  item "Popup" action=toggle_popup
menu id=pop kind=popup x=20 y=120 w=140 h=80 visible=false
  button "Close" x=10 y=10 w=60 h=24 action=toggle_popup
"#,
        )
        .unwrap();
        let mut scene = Scene::from_document(&doc, 400, 300);

        // Clicking an option in right-click menu runs its action AND closes it.
        scene.move_mouse(40, 36);
        let res = scene.left_click();
        assert_eq!(res, ActionResult::CycleShader);
        assert!(!scene.menu.right_click_menu.as_ref().unwrap().visible);

        // Clicking outside open window menu closes it.
        assert!(scene.menu.window_menus[0].visible);
        scene.move_mouse(380, 280);
        scene.left_click();
        assert!(!scene.menu.window_menus[0].visible);
    }

    #[test]
    fn resize_mode_fixed_ignores_requested_size_while_resizable_honors_it() {
        use xiara_lang::{ResizeMode, UiElementBinary};

        let make = |name: &str, mode: ResizeMode| {
            let px = vec![255u8; 40 * 20 * 4];
            let el = UiElementBinary {
                width: 40,
                height: 20,
                tile_size: 16,
                corner_radius: 6,
                vulkan_round: true,
                resize_mode: mode,
                name: name.to_string(),
                functions: vec![],
                pixels: px,
            };
            let path = std::env::temp_dir().join(format!("{name}_xiara_test.xiarauielement"));
            el.save_file(&path).unwrap();
            path
        };

        let fixed_path = make("fixed_el", ResizeMode::Fixed);
        let res_path = make("res_el", ResizeMode::Resizable);
        let src = format!(
            r#"
desktop color=#1c1c1e
element id=f src="{}" x=10 y=10 w=200 h=100
element id=r src="{}" x=10 y=120 w=200 h=100
"#,
            fixed_path.display(),
            res_path.display()
        );
        let doc = parse_str(&src).unwrap();
        let scene = Scene::from_document(&doc, 320, 280);
        let f_el = scene.windows.top_elements.iter().find(|e| e.id == "f").unwrap();
        let r_el = scene.windows.top_elements.iter().find(|e| e.id == "r").unwrap();
        assert!(!f_el.resizable);
        assert_eq!((f_el.rect.w, f_el.rect.h), (40, 20));
        assert!(r_el.resizable);
        assert_eq!((r_el.rect.w, r_el.rect.h), (200, 100));

        let _ = std::fs::remove_file(fixed_path);
        let _ = std::fs::remove_file(res_path);
    }

    #[test]
    fn window_8_direction_resize_and_min_size_prevents_squeezing() {
        use xiara_lang::{ResizeMode, UiElementBinary};

        let px = vec![255u8; 40 * 20 * 4];
        let el = UiElementBinary {
            width: 40,
            height: 20,
            tile_size: 16,
            corner_radius: 6,
            vulkan_round: true,
            resize_mode: ResizeMode::Resizable,
            name: "card".to_string(),
            functions: vec![],
            pixels: px,
        };
        let path = std::env::temp_dir().join("card_resize_xiara_test.xiarauielement");
        el.save_file(&path).unwrap();

        let src = format!(
            r#"
desktop color=#1c1c1e
window id=w1 title="Resize Me" x=100 y=80 w=500 h=300 z=1 radius=8 resizable=true
  element "Wide Card" id=c1 src="{}" x=20 y=50 w=460 h=60
  button "OK" x=20 y=220 w=100 h=32
"#,
            path.display()
        );
        let doc = parse_str(&src).unwrap();
        let mut scene = Scene::from_document(&doc, 1000, 700);
        let (min_w, min_h) = scene.windows.windows[0].min_size();
        assert!(min_w >= 160 && min_h >= 270);

        // Grow via bottom-right corner (+80, +60).
        scene.move_mouse(596, 376);
        assert_eq!(scene.left_click(), ActionResult::None);
        scene.move_mouse(676, 436);
        scene.mouse_up();
        let w1 = &scene.windows.windows[0];
        assert_eq!(w1.rect.w, 580);
        assert_eq!(w1.rect.h, 360);
        // Responsive wide card grew with window!
        assert_eq!(w1.elements[0].rect.w, 540);

        // Try shrinking WAY past min_size via left edge: right edge stays pinned and width clamps at min_w.
        let right_before = w1.rect.right();
        let left_x = w1.rect.x + 2;
        let mid_y = w1.rect.y + 150;
        scene.move_mouse(left_x, mid_y);
        scene.left_click();
        scene.move_mouse(right_before - 10, mid_y);
        scene.mouse_up();
        let w1 = &scene.windows.windows[0];
        assert_eq!(w1.rect.right(), right_before);
        assert_eq!(w1.rect.w, min_w);

        // Try top edge resize (grow upward by 40 px).
        let bottom_before = w1.rect.bottom();
        let top_y = w1.rect.y + 2;
        let mid_x = w1.rect.x + w1.rect.w / 2;
        scene.move_mouse(mid_x, top_y);
        scene.left_click();
        scene.move_mouse(mid_x, top_y - 40);
        scene.mouse_up();
        let w1 = &scene.windows.windows[0];
        assert_eq!(w1.rect.bottom(), bottom_before);
        assert_eq!(w1.rect.h, 400);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn resizable_element_grip_resizes_element_live() {
        use xiara_lang::{ResizeMode, UiElementBinary};

        let px = vec![255u8; 40 * 20 * 4];
        let el = UiElementBinary {
            width: 40,
            height: 20,
            tile_size: 16,
            corner_radius: 6,
            vulkan_round: true,
            resize_mode: ResizeMode::Resizable,
            name: "card".to_string(),
            functions: vec![],
            pixels: px,
        };
        let path = std::env::temp_dir().join("el_grip_xiara_test.xiarauielement");
        el.save_file(&path).unwrap();

        let src = format!(
            r#"
desktop color=#1c1c1e
sizes box_w=160 box_h=60
window id=w1 title="Grip Test" x=20 y=20 w=500 h=300 z=1 radius=8
  element "Input" id=box1 src="{}" x=20 y=50 w=box_w h=box_h editable=true action=should_not_fire
  element "Card" id=card1 src="{}" x=20 y=130 w=box_w h=box_h action=card_click
"#,
            path.display(),
            path.display()
        );
        let doc = parse_str(&src).unwrap();
        let mut scene = Scene::from_document(&doc, 600, 400);

        // Grab bottom-right grip of editable box1 (abs rect: x=40..200, y=70..130).
        scene.move_mouse(196, 126);
        assert_eq!(scene.mouse.kind, CursorKind::Diagonal);
        assert_eq!(scene.left_click(), ActionResult::None);
        scene.move_mouse(276, 166);
        scene.mouse_up();
        let box1 = &scene.windows.windows[0].elements[0];
        assert_eq!((box1.rect.w, box1.rect.h), (240, 100));

        // Non-editable card1 uses size variables for initial w/h but must NOT drag-resize.
        let card1_init = scene.windows.windows[0].elements[1].rect;
        assert_eq!((card1_init.w, card1_init.h), (160, 60));
        scene.move_mouse(card1_init.right() + 16, card1_init.bottom() + 16);
        let _ = scene.left_click();
        scene.move_mouse(card1_init.right() + 60, card1_init.bottom() + 60);
        scene.mouse_up();
        let card1_after = scene.windows.windows[0].elements[1].rect;
        assert_eq!((card1_after.w, card1_after.h), (160, 60));

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn input_box_focus_typing_and_backspace() {
        use xiara_lang::{ResizeMode, UiElementBinary};

        let px = vec![255u8; 40 * 20 * 4];
        let el = UiElementBinary {
            width: 40,
            height: 20,
            tile_size: 16,
            corner_radius: 6,
            vulkan_round: true,
            resize_mode: ResizeMode::Resizable,
            name: "input_box".to_string(),
            functions: vec![],
            pixels: px,
        };
        let path = std::env::temp_dir().join("input_box_xiara_test.xiarauielement");
        el.save_file(&path).unwrap();

        let src = format!(
            r#"
desktop color=#1c1c1e
window id=w1 title="Input" x=20 y=20 w=400 h=200 z=1 radius=8
  element "Placeholder..." id=inp src="{}" x=20 y=60 w=260 h=36 editable=true
"#,
            path.display()
        );
        let doc = parse_str(&src).unwrap();
        let mut scene = Scene::from_document(&doc, 500, 300);

        // Click inside input box (not on resize grip).
        scene.move_mouse(60, 96);
        scene.left_click();
        assert_eq!(scene.focused_input.as_deref(), Some("inp"));

        // Type "Hi!"
        assert!(scene.handle_key_for_input('H' as u32));
        assert!(scene.handle_key_for_input('i' as u32));
        assert!(scene.handle_key_for_input('!' as u32));
        assert_eq!(
            scene.windows.windows[0].elements[0].label.as_deref(),
            Some("Hi!")
        );

        // Backspace -> "Hi"
        assert!(scene.handle_key_for_input(0xff08));
        assert_eq!(
            scene.windows.windows[0].elements[0].label.as_deref(),
            Some("Hi")
        );

        // Clicking outside unfocuses.
        scene.move_mouse(450, 260);
        scene.left_click();
        assert_eq!(scene.focused_input, None);

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn window_controls_minimize_maximize_close_and_apps_reopen() {
        let doc = parse_str(
            r#"
desktop color=#1c1c1e
window id=w1 title="Demo" x=40 y=40 w=400 h=260 z=1 radius=8
menu id=apps kind=apps x=12 y=100 w=200 visible=false
  item "Demo" action=open_window:w1
"#,
        )
        .unwrap();
        let mut scene = Scene::from_document(&doc, 800, 600);
        let ctrls = scene.windows.windows[0].control_rects();

        // Minimize
        scene.move_mouse(ctrls[0].x + 5, ctrls[0].y + 5);
        scene.left_click();
        assert!(scene.windows.windows[0].minimized);
        assert!(!scene.windows.windows[0].is_visible());

        // Reopen from Apps menu action
        scene.execute_action("open_window:w1");
        assert!(scene.windows.windows[0].is_visible());

        // Maximize & Restore
        let ctrls = scene.windows.windows[0].control_rects();
        scene.move_mouse(ctrls[1].x + 5, ctrls[1].y + 5);
        scene.left_click();
        assert!(scene.windows.windows[0].maximized);
        assert_eq!(scene.windows.windows[0].rect, Rect::new(0, 0, 800, 556));

        let ctrls = scene.windows.windows[0].control_rects();
        scene.move_mouse(ctrls[1].x + 5, ctrls[1].y + 5);
        scene.left_click();
        assert!(!scene.windows.windows[0].maximized);
        assert_eq!(scene.windows.windows[0].rect, Rect::new(40, 40, 400, 260));

        // Close
        let ctrls = scene.windows.windows[0].control_rects();
        scene.move_mouse(ctrls[2].x + 5, ctrls[2].y + 5);
        scene.left_click();
        assert!(!scene.windows.windows[0].open);

        // Reopen via Apps menu
        scene.execute_action("open_window:w1");
        assert!(scene.windows.windows[0].is_visible());
    }

    #[test]
    fn apps_and_power_menus_separate_from_right_click() {
        let doc = parse_str(
            r#"
desktop color=#1c1c1e
bar id=app_bar kind=app position=bottom height=44
  button "Apps" x=12 y=8 w=74 h=28 action=toggle_apps_menu
  button "Power" x=100 y=8 w=74 h=28 action=toggle_power_menu
menu id=ctx kind=right_click x=20 y=20 w=140 visible=false
  item "Theme" action=toggle_theme
menu id=apps kind=apps x=12 y=100 w=180 visible=false
  item "Firefox" action=launch_firefox
menu id=power kind=power x=100 y=100 w=180 visible=false
  item "Restart" action=restart
  item "Shut Down" action=power_off
"#,
        )
        .unwrap();
        let mut scene = Scene::from_document(&doc, 640, 480);

        scene.execute_action("toggle_apps_menu");
        assert!(scene.menu.apps_menu.as_ref().unwrap().visible);
        assert!(!scene.menu.right_click_menu.as_ref().unwrap().visible);
        assert!(!scene.menu.power_menu.as_ref().unwrap().visible);

        // Opening Power menu while Apps menu is open keeps Apps menu open beside it.
        scene.execute_action("toggle_power_menu");
        assert!(scene.menu.power_menu.as_ref().unwrap().visible);
        assert!(scene.menu.apps_menu.as_ref().unwrap().visible);
        let am = scene.menu.apps_menu.as_ref().unwrap();
        let pm = scene.menu.power_menu.as_ref().unwrap();
        assert!(pm.rect.x >= am.rect.right());

        // Power actions return dedicated ActionResults.
        assert_eq!(scene.execute_action("power_off"), ActionResult::PowerOff);
        assert_eq!(scene.execute_action("restart"), ActionResult::Restart);

        // Outside click auto-closes both Power and Apps menus.
        scene.move_mouse(550, 200);
        scene.left_click();
        assert!(!scene.menu.power_menu.as_ref().unwrap().visible);
        assert!(!scene.menu.apps_menu.as_ref().unwrap().visible);
    }

    #[test]
    fn real_ui_apps_menu_dispatches_firefox_and_paint() {
        let ui_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        for (idx, expected) in [
            (4, "firefox"),
            (5, "thunar"),
            (6, "geany"),
            (7, "terminal"),
            (8, "htop"),
            (9, "calculator"),
            (10, "ristretto"),
            (11, "paint"),
        ] {
            // Open Apps menu by clicking the "Apps" button on app_bar (x=12..86, y=684..712).
            scene.move_mouse(40, 698);
            assert_eq!(scene.left_click(), ActionResult::None);
            assert!(scene.menu.apps_menu.as_ref().unwrap().visible);

            let rect = scene.menu.apps_menu.as_ref().unwrap().item_rect(idx);
            scene.move_mouse(rect.x + 20, rect.y + 10);
            assert_eq!(
                scene.left_click(),
                ActionResult::LaunchApp(expected.to_string())
            );
            assert!(!scene.menu.apps_menu.as_ref().unwrap().visible);
        }
        // All built-in Apps menu items should carry an icon name.
        let apps = scene.menu.apps_menu.as_ref().unwrap();
        assert!(apps.items.iter().all(|it| it.icon.is_some()));
        let power = scene.menu.power_menu.as_ref().unwrap();
        assert!(power.items.iter().all(|it| it.icon.is_some()));
    }

    #[test]
    fn apps_menu_renders_icons_and_syncs_discovered_apps() {
        let ui_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        scene.sync_discovered_apps(&[(
            "Code - OSS".to_string(),
            "launch_desktop:code-oss".to_string(),
            "code".to_string(),
        )]);

        let apps = scene.menu.apps_menu.as_ref().unwrap();
        assert_eq!(apps.items.last().unwrap().action, "toggle_power_menu");
        let code_idx = apps
            .items
            .iter()
            .position(|it| it.action == "launch_desktop:code-oss")
            .expect("Code - OSS injected before Power Options");
        assert_eq!(code_idx + 1, apps.items.len() - 1);
        assert_eq!(apps.items[code_idx].icon.as_deref(), Some("code"));
        assert!(apps.rect.bottom() <= 720);
        let menu_bg = apps.color;
        let ir = apps.item_rect(code_idx);
        assert_eq!(
            scene.execute_action("launch_desktop:code-oss"),
            ActionResult::LaunchApp("desktop:code-oss".to_string())
        );

        // Render with Apps menu open and verify icon pixels differ from menu background.
        scene.menu.apps_menu.as_mut().unwrap().visible = true;
        scene.dirty.mark_all_dirty();
        let mut renderer = LlrRenderer::new(1280, 720);
        let _ = renderer.render_frame(&mut scene);

        let mut icon_diff_pixels = 0usize;
        let mut distinct_colors = std::collections::HashSet::new();
        for py in (ir.y + 6)..(ir.y + 22) {
            for px in (ir.x + 8)..(ir.x + 24) {
                let off = ((py as usize) * 1280 + (px as usize)) * 4;
                let r = renderer.pixels[off];
                let g = renderer.pixels[off + 1];
                let b = renderer.pixels[off + 2];
                if r != menu_bg.r || g != menu_bg.g || b != menu_bg.b {
                    icon_diff_pixels += 1;
                    distinct_colors.insert((r, g, b));
                }
            }
        }
        assert!(
            icon_diff_pixels > 40,
            "expected crisp 16x16 icon pixels inside Code - OSS menu item, got {icon_diff_pixels}"
        );
        assert!(
            distinct_colors.len() >= 2,
            "expected multi-color foreground details in Code - OSS icon (LLR front-to-back), got {distinct_colors:?}"
        );

        // Regression check: key app icons must each render >= 2 distinct non-background colors.
        for icon_name in ["firefox", "terminal", "htop", "calculator", "ristretto"] {
            let idx = scene
                .menu
                .apps_menu
                .as_ref()
                .unwrap()
                .items
                .iter()
                .position(|it| it.icon.as_deref() == Some(icon_name))
                .expect("icon present in Apps menu");
            let r_item = scene.menu.apps_menu.as_ref().unwrap().item_rect(idx);
            let mut cols = std::collections::HashSet::new();
            for py in (r_item.y + 6)..(r_item.y + 22) {
                for px in (r_item.x + 8)..(r_item.x + 24) {
                    let off = ((py as usize) * 1280 + (px as usize)) * 4;
                    let rgb = (
                        renderer.pixels[off],
                        renderer.pixels[off + 1],
                        renderer.pixels[off + 2],
                    );
                    if rgb != (menu_bg.r, menu_bg.g, menu_bg.b) {
                        cols.insert(rgb);
                    }
                }
            }
            assert!(
                cols.len() >= 2,
                "expected multi-color foreground details for '{icon_name}' icon, got {cols:?}"
            );
        }
    }

    #[test]
    fn windows_have_15px_radius_and_top_left_app_icons() {
        let ui_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        for w in &scene.windows.windows {
            assert_eq!(w.radius, 15, "window '{}' should have 15px border radius", w.id);
            assert!(w.icon.is_some(), "window '{}' should have a top-left app icon", w.id);
        }

        // External Wayland client windows should also get 15px radius + inferred app icon.
        scene.add_client_window(42, "Code - OSS".to_string(), 960, 580);
        let cw = scene
            .windows
            .windows
            .iter()
            .find(|w| w.client_id == Some(42))
            .expect("client window added");
        assert_eq!(cw.radius, 15);
        assert_eq!(cw.icon.as_deref(), Some("code"));

        let wx = cw.rect.x;
        let wy = cw.rect.y;
        let tb = cw.title_color;
        scene.dirty.mark_all_dirty();
        let mut renderer = LlrRenderer::new(1280, 720);
        let _ = renderer.render_frame(&mut scene);

        let mut cols = std::collections::HashSet::new();
        for py in (wy + 9)..(wy + 25) {
            for px in (wx + 11)..(wx + 27) {
                let off = ((py as usize) * 1280 + (px as usize)) * 4;
                let rgb = (
                    renderer.pixels[off],
                    renderer.pixels[off + 1],
                    renderer.pixels[off + 2],
                );
                if rgb != (tb.r, tb.g, tb.b) {
                    cols.insert(rgb);
                }
            }
        }
        assert!(
            cols.len() >= 2,
            "expected smooth multi-color app icon at top-left of window titlebar, got {cols:?}"
        );
    }

    #[test]
    fn cursors_switch_automatically_and_render_all_shapes() {
        let ui_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        // 1. Desktop background -> Default
        scene.move_mouse(1250, 10);
        assert_eq!(scene.mouse.kind, CursorKind::Default);

        // 2. Editable input box inside gallery window -> TextSelect, grip -> Diagonal
        scene.execute_action("open_window:gallery");
        let gallery = scene
            .windows
            .windows
            .iter()
            .find(|w| w.id == "gallery")
            .unwrap()
            .clone();
        let input = gallery
            .elements
            .iter()
            .find(|e| e.id == "gallery_input")
            .unwrap()
            .clone();
        scene.move_mouse(gallery.rect.x + input.rect.x + 20, gallery.rect.y + input.rect.y + 18);
        assert_eq!(scene.mouse.kind, CursorKind::TextSelect);
        scene.move_mouse(
            gallery.rect.x + input.rect.right() - 4,
            gallery.rect.y + input.rect.bottom() - 4,
        );
        assert_eq!(scene.mouse.kind, CursorKind::Diagonal);

        // 3. Window edges -> Horizontal, Vertical, Diagonal, Diagonal2
        scene.move_mouse(gallery.rect.x + 2, gallery.rect.y + 120);
        assert_eq!(scene.mouse.kind, CursorKind::Horizontal);
        scene.move_mouse(gallery.rect.x + 120, gallery.rect.y + 2);
        assert_eq!(scene.mouse.kind, CursorKind::Vertical);
        scene.move_mouse(gallery.rect.x + 2, gallery.rect.y + 2);
        assert_eq!(scene.mouse.kind, CursorKind::Diagonal);
        scene.move_mouse(gallery.rect.right() - 2, gallery.rect.y + 2);
        assert_eq!(scene.mouse.kind, CursorKind::Diagonal2);

        // 4. Button on app bar -> Click
        scene.move_mouse(40, 698);
        assert_eq!(scene.mouse.kind, CursorKind::Click);

        // 5. All 9 cursor names parse and render non-empty anti-aliased sprites
        for name in [
            "Default",
            "Text_Select",
            "Click",
            "Diagonal",
            "Diagonal_2",
            "Horizontal",
            "Vertical",
            "Loading",
            "Loading_Bg",
        ] {
            let kind = CursorKind::from_name(name).expect("cursor name must parse");
            scene.mouse.kind = kind;
            let (_cx, _cy, _w, _h, px) = render_cursor_sprite(&scene);
            let opaque_count = px.chunks_exact(4).filter(|c| c[3] > 20).count();
            assert!(
                opaque_count > 15,
                "cursor '{name}' rendered too few visible pixels ({opaque_count})"
            );
        }
    }

    #[test]
    fn display_menu_and_resolution_switching_clamp_windows() {
        let ui_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        assert_eq!(scene.execute_action("toggle_display_menu"), ActionResult::None);
        assert!(scene.menu.display_menu.as_ref().unwrap().visible);

        for (action, expected) in [
            ("set_resolution:auto", (0, 0)),
            ("set_resolution:1920x1080", (1920, 1080)),
            ("set_resolution:1600x900", (1600, 900)),
            ("set_resolution:1280x720", (1280, 720)),
            ("set_resolution:1440x900", (1440, 900)),
            ("set_resolution:1280x800", (1280, 800)),
            ("set_resolution:1600x1200", (1600, 1200)),
            ("set_resolution:1280x960", (1280, 960)),
            ("set_resolution:1024x768", (1024, 768)),
            ("set_resolution:800x600", (800, 600)),
        ] {
            assert_eq!(
                scene.execute_action(action),
                ActionResult::SetResolution(expected.0, expected.1)
            );
        }

        // Shrinking to 800x600 clamps windows inside usable screen bounds and re-anchors bar.
        scene.resize(800, 600);
        let ab = scene.bar.app_bar.as_ref().unwrap();
        assert_eq!(ab.rect.w, 800);
        assert_eq!(ab.rect.bottom(), 600);
        for w in &scene.windows.windows {
            assert!(w.rect.x >= 0 && w.rect.y >= 0);
            assert!(w.rect.right() <= 800, "window '{}' right edge exceeded 800", w.id);
            assert!(w.rect.bottom() <= 600, "window '{}' bottom edge exceeded 600", w.id);
        }

        // Growing to 1920x1080 re-anchors bar and display menu cleanly.
        scene.resize(1920, 1080);
        let ab = scene.bar.app_bar.as_ref().unwrap();
        assert_eq!(ab.rect.w, 1920);
        assert_eq!(ab.rect.bottom(), 1080);
        let dm = scene.menu.display_menu.as_ref().unwrap();
        assert!(dm.rect.bottom() <= 1080);
    }

    #[test]
    fn settings_app_tabs_and_live_settings_work() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        let win = scene
            .windows
            .windows
            .iter()
            .find(|w| w.id == "settings")
            .expect("settings window should exist");
        assert_eq!(win.icon.as_deref(), Some("settings"));
        assert_eq!(win.radius, 15);
        assert_eq!(win.panels.len(), 6);
        assert!(win.panels.iter().find(|p| p.id == "tab_appearance").unwrap().visible);
        for hidden_id in ["tab_display", "tab_desktop", "tab_renderer", "tab_system"] {
            assert!(
                !win.panels.iter().find(|p| p.id == hidden_id).unwrap().visible,
                "{hidden_id} should start hidden"
            );
        }

        // Bring settings window to front and switch to Display tab.
        scene.execute_action("open_window:settings");
        scene.execute_action("select_tab:settings:page:tab_display");
        let win = scene.windows.windows.iter().find(|w| w.id == "settings").unwrap();
        assert!(!win.panels.iter().find(|p| p.id == "tab_appearance").unwrap().visible);
        assert!(win.panels.iter().find(|p| p.id == "tab_display").unwrap().visible);

        // Hidden tab buttons must NOT fire; visible tab buttons DO fire.
        // Click at Appearance's "Toggle" button coordinate (x=204+316+24, y=46+76+14), empty on Display tab.
        let (wx, wy) = (win.rect.x, win.rect.y);
        scene.move_mouse(wx + 204 + 340, wy + 46 + 90);
        let res_hidden = scene.left_click();
        assert_eq!(res_hidden, ActionResult::None);
        assert_eq!(scene.active_theme, "dark");
        scene.mouse_up();

        // Click Display tab's "1920x1080" button (x=204+20+10, y=46+156+10).
        scene.move_mouse(wx + 204 + 30, wy + 46 + 166);
        let res_vis = scene.left_click();
        assert_eq!(res_vis, ActionResult::SetResolution(1920, 1080));
        scene.mouse_up();

        // Live settings actions and persistence across theme reload.
        scene.execute_action("set_accent:#0284c7");
        scene.execute_action("set_wallpaper:indigo");
        scene.execute_action("toggle_wallpaper_grid");
        scene.execute_action("set_shader:2");
        scene.execute_action("set_scm_debug:on");
        scene.execute_action("set_cursor_size:26");
        scene.execute_action("set_bar_position:top");
        scene.execute_action("set_theme_light");

        assert_eq!(scene.active_theme, "light");
        assert_eq!(scene.theme.accent, xiara_lang::Color::rgb(0x02, 0x84, 0xc7));
        assert_eq!(
            scene.desktop.gradient,
            vec![
                xiara_lang::Color::rgb(0x1e, 0x1b, 0x4b),
                xiara_lang::Color::rgb(0x31, 0x2e, 0x81),
            ]
        );
        assert!(scene.desktop.pattern_grid);
        assert_eq!(scene.shader_mode, 2);
        assert!(scene.scm_debug);
        assert_eq!(scene.mouse.size, 26);
        assert_eq!(scene.bar.app_bar.as_ref().unwrap().rect.y, 0);
        assert!(scene.bar.app_bar.as_ref().unwrap().position_top);

        // Selected tab visibility also persisted across theme reload.
        let win = scene.windows.windows.iter().find(|w| w.id == "settings").unwrap();
        assert!(win.panels.iter().find(|p| p.id == "tab_display").unwrap().visible);
        assert!(!win.panels.iter().find(|p| p.id == "tab_appearance").unwrap().visible);

        // Render cleanly with LlrRenderer.
        let mut renderer = LlrRenderer::new(1280, 720);
        let frame = renderer.render_frame(&mut scene);
        assert!(frame.stats.dirty_tiles > 0);
    }

    #[test]
    fn notifications_and_popups_recenter_on_resolution_change() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        for (w, h) in [(1280, 720), (1920, 1080), (800, 600)] {
            scene.resize(w, h);
            let bar_h = scene.bar.app_bar.as_ref().unwrap().rect.h;
            let usable_h = (h as i32 - bar_h).max(160);

            let notif = &scene.menu.notifications[0];
            assert_eq!(notif.rect.x, (w as i32 - notif.rect.w) / 2);

            let popup = &scene.menu.popups[0];
            assert_eq!(popup.rect.x, (w as i32 - popup.rect.w) / 2);
            assert_eq!(popup.rect.y, (usable_h - popup.rect.h) / 2);
        }

        // Top-bar mode at 1920x1080 keeps overlays centered and below bar_h.
        scene.resize(1920, 1080);
        scene.execute_action("set_bar_position:top");
        let bar_h = scene.bar.app_bar.as_ref().unwrap().rect.h;
        let notif = &scene.menu.notifications[0];
        let popup = &scene.menu.popups[0];
        assert_eq!(notif.rect.x, (1920 - notif.rect.w) / 2);
        assert!(notif.rect.y >= bar_h);
        assert_eq!(popup.rect.x, (1920 - popup.rect.w) / 2);
        assert!(popup.rect.y >= bar_h);

        // Switching back to bottom bar and toggling floating bar shifts notification below it.
        scene.execute_action("set_bar_position:bottom");
        scene.execute_action("toggle_floating");
        let fb = scene.bar.floating_bar.as_ref().unwrap();
        let notif = &scene.menu.notifications[0];
        assert!(fb.visible);
        assert!(notif.rect.y >= fb.rect.bottom() + 12);
    }

    #[test]
    fn accent_hover_app_bar_icons_and_inline_power_menu() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        // Accent hover follows accent override instead of hardcoded violet #6366f1.
        scene.execute_action("set_accent:#059669");
        let expected_hover =
            xiara_lang::ThemeColors::lighten(xiara_lang::Color::rgb(0x05, 0x96, 0x69), 0.18);
        let apps_btn = scene
            .bar
            .app_bar
            .as_ref()
            .unwrap()
            .buttons
            .iter()
            .find(|b| b.action == "toggle_apps_menu")
            .unwrap();
        assert_eq!(apps_btn.hover_color, expected_hover);

        // Duplicate settings buttons removed from app_bar; all 12 built-in apps have icon buttons.
        let ab = scene.bar.app_bar.as_ref().unwrap();
        for removed in [
            "Float Bar",
            "Notify",
            "Popup",
            "Theme",
            "Shader",
            "SCM Debug",
            "Power",
            "Display",
        ] {
            assert!(
                !ab.buttons.iter().any(|b| b.label == removed),
                "button '{removed}' should be removed from app_bar"
            );
        }
        assert_eq!(ab.buttons.len(), 13); // Apps + 12 icon buttons
        assert!(ab.buttons.iter().skip(1).all(|b| b.icon.is_some()));

        // Syncing discovered .desktop app appends its icon button to app_bar.
        scene.sync_discovered_apps(&[(
            "Code - OSS".to_string(),
            "launch_desktop:code-oss".to_string(),
            "code".to_string(),
        )]);
        assert!(scene
            .bar
            .app_bar
            .as_ref()
            .unwrap()
            .buttons
            .iter()
            .any(|b| b.action == "launch_desktop:code-oss" && b.icon.as_deref() == Some("code")));

        // Hovering "Power Options..." must NOT open Power menu; clicking toggles it open/closed while keeping Apps menu open.
        scene.execute_action("toggle_apps_menu");
        let power_idx = scene
            .menu
            .apps_menu
            .as_ref()
            .unwrap()
            .items
            .iter()
            .position(|it| it.action == "toggle_power_menu")
            .unwrap();
        let power_row = scene.menu.apps_menu.as_ref().unwrap().item_rect(power_idx);
        scene.move_mouse(power_row.x + 20, power_row.y + 10);
        assert!(!scene.menu.power_menu.as_ref().unwrap().visible);

        // 1st click opens Power menu beside Apps menu.
        assert_eq!(scene.left_click(), ActionResult::None);
        scene.mouse_up();
        assert!(scene.menu.apps_menu.as_ref().unwrap().visible);
        assert!(scene.menu.power_menu.as_ref().unwrap().visible);

        // 2nd click hides Power menu while keeping Apps menu open.
        assert_eq!(scene.left_click(), ActionResult::None);
        scene.mouse_up();
        assert!(scene.menu.apps_menu.as_ref().unwrap().visible);
        assert!(!scene.menu.power_menu.as_ref().unwrap().visible);

        // 3rd click opens it again, then clicking "Shut Down" returns PowerOff and closes both menus.
        assert_eq!(scene.left_click(), ActionResult::None);
        scene.mouse_up();
        assert!(scene.menu.power_menu.as_ref().unwrap().visible);

        // Clicking "Shut Down" inside inline Power menu returns PowerOff and closes both menus.
        let shut_idx = scene
            .menu
            .power_menu
            .as_ref()
            .unwrap()
            .items
            .iter()
            .position(|it| it.action == "power_off")
            .unwrap();
        let shut_row = scene.menu.power_menu.as_ref().unwrap().item_rect(shut_idx);
        scene.move_mouse(shut_row.x + 20, shut_row.y + 10);
        assert_eq!(scene.left_click(), ActionResult::PowerOff);
        assert!(!scene.menu.apps_menu.as_ref().unwrap().visible);
        assert!(!scene.menu.power_menu.as_ref().unwrap().visible);
    }

    #[test]
    fn no_startup_windows_app_bar_tooltips_and_renewed_menu_buttons() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        // 1. No apps open on startup.
        for w in &scene.windows.windows {
            assert!(!w.is_visible(), "window '{}' should not open on startup", w.id);
        }

        // 2. Hovering app icon buttons in App Bar shows their name tooltip.
        let settings_btn = scene
            .bar
            .app_bar
            .as_ref()
            .unwrap()
            .buttons
            .iter()
            .find(|b| b.action == "open_window:settings")
            .unwrap()
            .clone();
        let ab_rect = scene.bar.app_bar.as_ref().unwrap().rect;
        scene.move_mouse(
            ab_rect.x + settings_btn.rect.x + 17,
            ab_rect.y + settings_btn.rect.y + 15,
        );
        let (text, tr) = scene.bar_tooltip.clone().expect("tooltip should appear");
        assert_eq!(text, "Settings");
        assert!(tr.bottom() <= ab_rect.y);

        // Moving away clears tooltip.
        scene.move_mouse(600, 300);
        assert!(scene.bar_tooltip.is_none());

        // Discovered .desktop apps also get tooltips.
        scene.sync_discovered_apps(&[(
            "Code - OSS".to_string(),
            "launch_desktop:code-oss".to_string(),
            "code".to_string(),
        )]);
        let code_btn = scene
            .bar
            .app_bar
            .as_ref()
            .unwrap()
            .buttons
            .iter()
            .find(|b| b.action == "launch_desktop:code-oss")
            .unwrap()
            .clone();
        let ab = scene.bar.app_bar.as_ref().unwrap();
        scene.move_mouse(ab.rect.x + code_btn.rect.x + 17, ab.rect.y + code_btn.rect.y + 15);
        assert_eq!(scene.bar_tooltip.as_ref().map(|t| t.0.as_str()), Some("Code - OSS"));

        // Top bar mode places tooltip below the bar.
        scene.execute_action("set_bar_position:top");
        let ab_rect = scene.bar.app_bar.as_ref().unwrap().rect;
        scene.move_mouse(
            ab_rect.x + settings_btn.rect.x + 17,
            ab_rect.y + settings_btn.rect.y + 15,
        );
        let (_, tr_top) = scene.bar_tooltip.clone().expect("top tooltip should appear");
        assert!(tr_top.y >= ab_rect.bottom());
        scene.execute_action("set_bar_position:bottom");

        // 3. Renewed old menus: icons, distinct hover color, pressed feedback, notification click consumption.
        assert!(scene.menu.right_click_menu.as_ref().unwrap().items.iter().all(|it| it.icon.is_some()));
        assert!(scene.menu.window_menus[0].items.iter().all(|it| it.icon.is_some()));

        scene.execute_action("toggle_popup");
        let pop_rect = scene.menu.popups[0].rect;
        let got_it = scene.menu.popups[0].buttons[0].clone();
        assert_ne!(got_it.hover_color, got_it.color);
        scene.move_mouse(pop_rect.x + got_it.rect.x + 10, pop_rect.y + got_it.rect.y + 10);
        assert!(scene.menu.popups[0].buttons[0].hovered);
        scene.left_click();
        assert!(!scene.menu.popups[0].visible);
        scene.mouse_up();
        assert!(!scene.menu.popups[0].buttons[0].pressed);

        scene.execute_action("toggle_notification");
        let nr = scene.menu.notifications[0].rect;
        // Clicking notification body consumes the click and keeps it open.
        scene.move_mouse(nr.x + 20, nr.y + 20);
        assert_eq!(scene.left_click(), ActionResult::None);
        assert!(scene.menu.notifications[0].visible);
        scene.mouse_up();
        // Clicking Dismiss closes it.
        let dismiss = scene.menu.notifications[0].buttons[0].clone();
        scene.move_mouse(nr.x + dismiss.rect.x + 10, nr.y + dismiss.rect.y + 10);
        assert!(scene.menu.notifications[0].buttons[0].hovered);
        scene.left_click();
        assert!(!scene.menu.notifications[0].visible);
        scene.mouse_up();

        // 4. Clickable .xiarauielement buttons inside windows get hover state.
        scene.execute_action("open_window:welcome");
        let welcome = scene.windows.windows.iter().find(|w| w.id == "welcome").unwrap().clone();
        let el = welcome.elements[0].clone();
        scene.move_mouse(welcome.rect.x + el.rect.x + 10, welcome.rect.y + el.rect.y + 10);
        let welcome = scene.windows.windows.iter().find(|w| w.id == "welcome").unwrap();
        assert!(welcome.elements[0].hovered);
    }

    #[test]
    fn active_options_and_buttons_highlight_with_accent() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        let btn_active = |s: &Scene, action: &str| -> bool {
            let win = s.windows.windows.iter().find(|w| w.id == "settings").unwrap();
            win.panels
                .iter()
                .flat_map(|p| p.buttons.iter())
                .find(|b| b.action == action)
                .unwrap_or_else(|| panic!("button for action '{action}' not found"))
                .active
        };

        // Initial defaults in Settings.
        assert!(btn_active(&scene, "select_tab:settings:page:tab_appearance"));
        assert!(!btn_active(&scene, "select_tab:settings:page:tab_display"));
        assert!(btn_active(&scene, "set_theme_dark"));
        assert!(!btn_active(&scene, "set_theme_light"));
        assert!(btn_active(&scene, "set_accent:#5500ff"));
        assert!(!btn_active(&scene, "set_accent:#0284c7"));
        assert!(btn_active(&scene, "set_wallpaper:sunset"));
        assert!(!btn_active(&scene, "set_wallpaper:indigo"));
        assert_eq!(
            scene.desktop.gradient,
            vec![
                xiara_lang::Color::rgb(0x45, 0x1a, 0x03),
                xiara_lang::Color::rgb(0x9a, 0x34, 0x12),
            ]
        );
        assert!(btn_active(&scene, "set_resolution:auto"));
        assert!(btn_active(&scene, "set_bar_position:bottom"));
        assert!(!btn_active(&scene, "set_bar_position:top"));
        assert!(btn_active(&scene, "set_cursor_size:20"));
        assert!(btn_active(&scene, "set_shader:0"));
        assert!(btn_active(&scene, "set_scm_debug:off"));
        assert!(!btn_active(&scene, "set_scm_debug:on"));
        assert!(!btn_active(&scene, "toggle_floating"));

        // Change settings and verify active flags update everywhere.
        scene.execute_action("open_window:settings");
        scene.execute_action("select_tab:settings:page:tab_display");
        scene.execute_action("set_resolution:1920x1080");
        scene.resize(1920, 1080);
        scene.execute_action("set_theme_light");
        scene.execute_action("set_accent:#0284c7");
        scene.execute_action("set_wallpaper:indigo");
        scene.execute_action("set_bar_position:top");
        scene.execute_action("set_cursor_size:26");
        scene.execute_action("set_shader:2");
        scene.execute_action("set_scm_debug:on");
        scene.execute_action("toggle_floating");

        assert!(btn_active(&scene, "select_tab:settings:page:tab_display"));
        assert!(!btn_active(&scene, "select_tab:settings:page:tab_appearance"));
        assert!(!btn_active(&scene, "set_resolution:auto"));
        assert!(btn_active(&scene, "set_resolution:1920x1080"));
        assert!(btn_active(&scene, "set_theme_light"));
        assert!(!btn_active(&scene, "set_theme_dark"));
        assert!(btn_active(&scene, "set_accent:#0284c7"));
        assert!(btn_active(&scene, "set_wallpaper:indigo"));
        assert!(btn_active(&scene, "set_bar_position:top"));
        assert!(btn_active(&scene, "set_cursor_size:26"));
        assert!(btn_active(&scene, "set_shader:2"));
        assert!(btn_active(&scene, "set_scm_debug:on"));
        assert!(btn_active(&scene, "toggle_floating"));

        // display_menu item reflects active resolution.
        assert!(scene
            .menu
            .display_menu
            .as_ref()
            .unwrap()
            .items
            .iter()
            .find(|it| it.action == "set_resolution:1920x1080")
            .unwrap()
            .active);

        // App Bar icons reflect open built-in & external Wayland windows.
        let ab_active = |s: &Scene, action: &str| {
            s.bar
                .app_bar
                .as_ref()
                .unwrap()
                .buttons
                .iter()
                .find(|b| b.action == action)
                .unwrap()
                .active
        };
        assert!(ab_active(&scene, "open_window:settings"));
        assert!(!ab_active(&scene, "launch_firefox"));
        scene.add_client_window(7, "Mozilla Firefox".to_string(), 960, 580);
        assert!(ab_active(&scene, "launch_firefox"));
        scene.remove_client_window(7);
        assert!(!ab_active(&scene, "launch_firefox"));

        // Apps button & inline Power menu item reflect open menu state.
        scene.execute_action("toggle_apps_menu");
        assert!(ab_active(&scene, "toggle_apps_menu"));
        scene.execute_action("toggle_power_menu");
        assert!(scene
            .menu
            .apps_menu
            .as_ref()
            .unwrap()
            .items
            .iter()
            .find(|it| it.action == "toggle_power_menu")
            .unwrap()
            .active);

        // Render frame and verify accent color appears in the active Display tab button.
        scene.dirty.mark_all_dirty();
        let mut renderer = LlrRenderer::new(1920, 1080);
        let _ = renderer.render_frame(&mut scene);
        let win = scene.windows.windows.iter().find(|w| w.id == "settings").unwrap();
        let sidebar = win.panels.iter().find(|p| p.id == "settings_sidebar").unwrap();
        let disp_tab = sidebar
            .buttons
            .iter()
            .find(|b| b.action == "select_tab:settings:page:tab_display")
            .unwrap();
        let px = win.rect.x + sidebar.rect.x + disp_tab.rect.x + 6;
        let py = win.rect.y + sidebar.rect.y + disp_tab.rect.y + 6;
        let off = ((py as usize) * 1920 + (px as usize)) * 4;
        assert_eq!(
            (renderer.pixels[off], renderer.pixels[off + 1], renderer.pixels[off + 2]),
            (0x02, 0x84, 0xc7)
        );
    }

    #[test]
    fn all_builtin_ui_elements_default_opaque() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load ui dir");
        let scene = Scene::from_document(&doc, 1920, 1080);

        for bar in [&scene.bar.floating_bar, &scene.bar.app_bar] {
            if let Some(b) = bar {
                assert_eq!(b.alpha, 255, "bar {} must default opaque", b.id);
                assert_eq!(b.color.a, 255);
                for btn in &b.buttons {
                    assert_eq!(btn.alpha, 255);
                    assert_eq!(btn.color.a, 255);
                }
                for t in &b.texts {
                    assert_eq!(t.alpha, 255);
                    assert_eq!(t.color.a, 255);
                }
                for el in &b.elements {
                    assert_eq!(el.alpha, 255);
                }
                for ic in &b.icons {
                    assert_eq!(ic.alpha, 255);
                }
            }
        }

        for m in [
            &scene.menu.right_click_menu,
            &scene.menu.apps_menu,
            &scene.menu.power_menu,
            &scene.menu.display_menu,
        ]
        .into_iter()
        .flatten()
        .chain(scene.menu.window_menus.iter())
        .chain(scene.menu.notifications.iter())
        .chain(scene.menu.popups.iter())
        {
            assert_eq!(m.alpha, 255, "menu {} must default opaque", m.id);
            assert_eq!(m.color.a, 255);
            for btn in &m.buttons {
                assert_eq!(btn.alpha, 255);
                assert_eq!(btn.color.a, 255);
            }
            for t in &m.texts {
                assert_eq!(t.alpha, 255);
                assert_eq!(t.color.a, 255);
            }
            for el in &m.elements {
                assert_eq!(el.alpha, 255);
            }
            for ic in &m.icons {
                assert_eq!(ic.alpha, 255);
            }
        }

        for w in &scene.windows.windows {
            assert_eq!(w.alpha, 255, "window {} must default opaque", w.id);
            assert_eq!(w.color.a, 255);
            assert_eq!(w.title_color.a, 255);
            assert_eq!(w.text_color.a, 255);
            if let Some(ref skin) = w.skin {
                assert_eq!(skin.alpha, 255);
            }
            for p in &w.panels {
                assert_eq!(p.alpha, 255);
                assert_eq!(p.color.a, 255);
                for btn in &p.buttons {
                    assert_eq!(btn.alpha, 255);
                    assert_eq!(btn.color.a, 255);
                }
                for t in &p.texts {
                    assert_eq!(t.alpha, 255);
                    assert_eq!(t.color.a, 255);
                }
                for el in &p.elements {
                    assert_eq!(el.alpha, 255);
                }
                for ic in &p.icons {
                    assert_eq!(ic.alpha, 255);
                }
            }
            for btn in &w.buttons {
                assert_eq!(btn.alpha, 255);
                assert_eq!(btn.color.a, 255);
            }
            for t in &w.texts {
                assert_eq!(t.alpha, 255);
                assert_eq!(t.color.a, 255);
            }
            for el in &w.elements {
                assert_eq!(el.alpha, 255);
            }
            for ic in &w.icons {
                assert_eq!(ic.alpha, 255);
            }
        }
    }

    #[test]
    fn per_element_alpha_and_rgba_blending_works() {
        let src = r#"
desktop color=#0000ff
window id=glass title="Glass" x=20 y=20 w=120 h=120 z=2 radius=0 color=#ff0000 alpha=128 open=true
  panel id=p1 x=10 y=44 w=40 h=40 radius=0 color=#00ff0080
  button "B" x=60 y=44 w=40 h=40 radius=0 color=#ffffff alpha=0.5
window id=solid title="Solid" x=160 y=20 w=120 h=120 z=1 radius=0 color=#ff0000 open=true
"#;
        let doc = parse_str(src).unwrap();
        let mut scene = Scene::from_document(&doc, 320, 180);
        scene.mouse.x = 310;
        scene.mouse.y = 170;
        assert_eq!(scene.windows.windows.iter().find(|w| w.id == "glass").unwrap().alpha, 128);
        assert_eq!(scene.windows.windows.iter().find(|w| w.id == "solid").unwrap().alpha, 255);
        assert_eq!(
            scene.windows.windows.iter().find(|w| w.id == "glass").unwrap().panels[0].color.a,
            0x80
        );
        assert_eq!(
            scene.windows.windows.iter().find(|w| w.id == "glass").unwrap().buttons[0].alpha,
            128
        );

        let mut renderer = LlrRenderer::new(320, 180);
        scene.dirty.mark_all_dirty();
        renderer.render_frame(&mut scene);

        let px = |x: usize, y: usize| {
            let i = (y * 320 + x) * 4;
            (renderer.pixels[i], renderer.pixels[i + 1], renderer.pixels[i + 2], renderer.pixels[i + 3])
        };

        // Translucent red window (alpha=128) over blue desktop blends R and B cleanly.
        let (r, g, b, a) = px(130, 130);
        assert_eq!(a, 255);
        assert!(r > 90 && b > 90 && g == 0, "expected red+blue blend, got ({r},{g},{b},{a})");

        // Panel using #00ff0080 inside the translucent window shows green + background blend.
        let (pr, pg, pb, pa) = px(40, 80);
        assert_eq!(pa, 255);
        assert!(pg > 90 && (pr > 20 || pb > 20), "expected green rgba blend, got ({pr},{pg},{pb},{pa})");

        // Default solid window without alpha= remains 100% opaque.
        let (sr, sg, sb, sa) = px(220, 100);
        assert_eq!((sr, sg, sb, sa), (255, 0, 0, 255));
    }

    #[test]
    fn cursor_size_scales_all_cursor_shapes_including_click() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load ui dir");
        let mut scene = Scene::from_document(&doc, 640, 480);

        let count_opaque = |s: &Scene| {
            let (_, _, w, h, rgba) = crate::llr::render_cursor_sprite(s);
            let mut n = 0usize;
            for i in 0..(w * h) as usize {
                if rgba[i * 4 + 3] > 128 {
                    n += 1;
                }
            }
            n
        };

        for kind in [
            CursorKind::Click,
            CursorKind::Default,
            CursorKind::TextSelect,
            CursorKind::Loading,
            CursorKind::Horizontal,
        ] {
            scene.mouse.kind = kind;
            scene.execute_action("set_cursor_size:16");
            let small_px = count_opaque(&scene);
            scene.execute_action("set_cursor_size:26");
            let large_px = count_opaque(&scene);
            assert!(
                large_px > small_px,
                "expected {:?} cursor at 26px ({large_px} px) to be larger than at 16px ({small_px} px)",
                kind
            );
        }
    }

    #[test]
    fn notification_auto_hides_in_5_seconds_pauses_on_hover_and_renders_progress_bar() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load ui dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);
        scene.mouse.x = 10;
        scene.mouse.y = 10;

        scene.execute_action("toggle_notification");
        let n_rect = {
            let m = &scene.menu.notifications[0];
            assert!(m.visible);
            assert!((m.remaining_secs - 5.0).abs() < 0.001);
            m.rect
        };
        let (track, fill_full) = scene.menu.notifications[0].progress_bar_layout().unwrap();
        assert_eq!(fill_full, track.w);

        let mut renderer = LlrRenderer::new(1280, 720);
        scene.dirty.mark_all_dirty();
        renderer.render_frame(&mut scene);
        let px_off = ((track.y + 1) as usize * 1280 + (track.x + 2) as usize) * 4;
        assert_eq!(
            (renderer.pixels[px_off], renderer.pixels[px_off + 1], renderer.pixels[px_off + 2]),
            (scene.theme.accent.r, scene.theme.accent.g, scene.theme.accent.b)
        );

        // Not hovered: counts down normally.
        scene.tick_notifications(2.0);
        assert!(scene.menu.notifications[0].visible);
        assert!((scene.menu.notifications[0].remaining_secs - 3.0).abs() < 0.01);
        let (_, fill_mid) = scene.menu.notifications[0].progress_bar_layout().unwrap();
        assert!(fill_mid < fill_full && fill_mid > 0);

        // Hovered: progress bar disappears and timer resets to 5.0s.
        scene.move_mouse(n_rect.x + 20, n_rect.y + 20);
        scene.tick_notifications(10.0);
        assert!(scene.menu.notifications[0].visible);
        assert!(scene.menu.notifications[0].hovered);
        assert!((scene.menu.notifications[0].remaining_secs - 5.0).abs() < 0.01);
        assert!(scene.menu.notifications[0].progress_bar_layout().is_none());
        renderer.render_frame(&mut scene);
        assert_eq!(
            (renderer.pixels[px_off], renderer.pixels[px_off + 1], renderer.pixels[px_off + 2]),
            (scene.theme.surface.r, scene.theme.surface.g, scene.theme.surface.b)
        );

        // Stop hovering: full progress bar reappears and countdown restarts from 5.0s.
        scene.move_mouse(10, 10);
        assert!(!scene.menu.notifications[0].hovered);
        assert_eq!(
            scene.menu.notifications[0].progress_bar_layout(),
            Some((track, track.w))
        );
        scene.tick_notifications(4.0);
        assert!(scene.menu.notifications[0].visible);
        assert!((scene.menu.notifications[0].remaining_secs - 1.0).abs() < 0.01);

        scene.tick_notifications(1.5);
        assert!(!scene.menu.notifications[0].visible);
        assert_eq!(scene.menu.notifications[0].remaining_secs, 0.0);
    }

    #[test]
    fn apps_menu_toggles_closed_on_apps_button_click_and_has_power_separator() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load ui dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        let ab = scene.bar.app_bar.as_ref().unwrap();
        let apps_btn = ab.buttons.iter().find(|b| b.action == "toggle_apps_menu").unwrap();
        let bx = ab.rect.x + apps_btn.rect.x + apps_btn.rect.w / 2;
        let by = ab.rect.y + apps_btn.rect.y + apps_btn.rect.h / 2;

        // First click opens Apps menu.
        scene.move_mouse(bx, by);
        scene.left_click();
        assert!(scene.menu.apps_menu.as_ref().unwrap().visible);

        // Second click on Apps button hides Apps menu (does not reopen!).
        scene.left_click();
        assert!(!scene.menu.apps_menu.as_ref().unwrap().visible);
        assert!(!scene.menu.power_menu.as_ref().unwrap().visible);

        // Separator line sits cleanly between last app item and "Power Options...".
        let am = scene.menu.apps_menu.as_ref().unwrap();
        let sep_idx = am.separator_before_index().expect("separator index");
        let sep_rect = am.separator_rect().expect("separator rect");
        let prev_item = am.item_rect(sep_idx - 1);
        let power_item = am.item_rect(sep_idx);
        assert!(sep_rect.y >= prev_item.bottom() && sep_rect.bottom() <= power_item.y);

        // Open Settings window and confirm Apps menu items do NOT receive active accent.
        scene.execute_action("open_window:settings");
        let am = scene.menu.apps_menu.as_ref().unwrap();
        assert!(!am
            .items
            .iter()
            .find(|it| it.action == "open_window:settings")
            .unwrap()
            .active);
    }

    #[test]
    fn app_bar_active_indicator_square_dot_and_line() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load ui dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);
        scene.mouse.x = 1270;
        scene.mouse.y = 10;

        let ind_of = |s: &Scene, action: &str| {
            s.bar
                .app_bar
                .as_ref()
                .unwrap()
                .buttons
                .iter()
                .find(|b| b.action == action)
                .unwrap()
                .app_indicator
        };

        assert_eq!(ind_of(&scene, "open_window:settings"), AppIndicator::None);

        // Open Settings -> Focused (line + white 0.3 rounded square).
        scene.execute_action("open_window:settings");
        assert_eq!(ind_of(&scene, "open_window:settings"), AppIndicator::Focused);

        // Open Welcome -> Welcome Focused (line), Settings Visible (dot).
        scene.execute_action("open_window:welcome");
        assert_eq!(ind_of(&scene, "open_window:welcome"), AppIndicator::Focused);
        assert_eq!(ind_of(&scene, "open_window:settings"), AppIndicator::Visible);

        // Render and verify line vs dot + white 0.3 background (no accent border ring).
        let mut renderer = LlrRenderer::new(1280, 720);
        scene.dirty.mark_all_dirty();
        renderer.render_frame(&mut scene);

        let ab = scene.bar.app_bar.as_ref().unwrap();
        let welcome_btn = ab.buttons.iter().find(|b| b.action == "open_window:welcome").unwrap();
        let settings_btn = ab.buttons.iter().find(|b| b.action == "open_window:settings").unwrap();
        let px = |x: i32, y: i32| {
            let off = (y as usize * 1280 + x as usize) * 4;
            (renderer.pixels[off], renderer.pixels[off + 1], renderer.pixels[off + 2])
        };
        let acc = (scene.theme.accent.r, scene.theme.accent.g, scene.theme.accent.b);

        // Focused Welcome button has accent line across center-5, center, center+5.
        let wx = ab.rect.x + welcome_btn.rect.x + welcome_btn.rect.w / 2;
        let wy = ab.rect.y + welcome_btn.rect.bottom() - 3;
        assert_eq!(px(wx, wy), acc);
        assert_eq!(px(wx - 5, wy), acc);
        assert_eq!(px(wx + 5, wy), acc);

        // Top-left inside rounded square blends white@0.3 over titlebar (NOT accent border).
        let corner = px(ab.rect.x + welcome_btn.rect.x + 3, ab.rect.y + welcome_btn.rect.y + 3);
        assert_ne!(corner, acc);
        assert!(corner.0 > scene.theme.titlebar.r);

        // Visible unfocused Settings button has accent dot at center, NOT at center-5 / center+5.
        let sx = ab.rect.x + settings_btn.rect.x + settings_btn.rect.w / 2;
        let sy = ab.rect.y + settings_btn.rect.bottom() - 3;
        assert_eq!(px(sx, sy), acc);
        assert_ne!(px(sx - 5, sy), acc);
        assert_ne!(px(sx + 5, sy), acc);

        // Clicking empty desktop unfocuses both -> both Visible (dot).
        scene.move_mouse(10, 10);
        scene.left_click();
        assert_eq!(ind_of(&scene, "open_window:welcome"), AppIndicator::Visible);
        assert_eq!(ind_of(&scene, "open_window:settings"), AppIndicator::Visible);

        // Minimizing Settings -> Running (square only, no dot/line).
        let s_win = scene.windows.windows.iter().find(|w| w.id == "settings").unwrap();
        let min_rect = s_win.control_rects()[0];
        scene.move_mouse(min_rect.x + 6, min_rect.y + 6);
        scene.left_click();
        assert_eq!(ind_of(&scene, "open_window:settings"), AppIndicator::Running);
    }
}
