pub mod font;
pub mod llr;
pub mod scene;
pub mod scm;

pub use llr::{render_cursor_sprite, FrameOutput, FrameStats, LlrRenderer};
pub use scene::{ActionResult, ClientPlacement, ElementWidget, IconWidget, ResizeEdges, Scene};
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
window id=w1 title="Grip Test" x=20 y=20 w=500 h=300 z=1 radius=8
  element "Box" id=box1 src="{}" x=20 y=50 w=160 h=60 action=should_not_fire
"#,
            path.display()
        );
        let doc = parse_str(&src).unwrap();
        let mut scene = Scene::from_document(&doc, 600, 400);

        // Grab bottom-right grip of box1 (abs rect: x=40..200, y=70..130).
        scene.move_mouse(196, 126);
        assert_eq!(scene.left_click(), ActionResult::None);
        scene.move_mouse(276, 166);
        scene.mouse_up();
        let box1 = &scene.windows.windows[0].elements[0];
        assert_eq!((box1.rect.w, box1.rect.h), (240, 100));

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

        // Opening Power menu closes Apps menu.
        scene.execute_action("toggle_power_menu");
        assert!(scene.menu.power_menu.as_ref().unwrap().visible);
        assert!(!scene.menu.apps_menu.as_ref().unwrap().visible);

        // Power actions return dedicated ActionResults.
        assert_eq!(scene.execute_action("power_off"), ActionResult::PowerOff);
        assert_eq!(scene.execute_action("restart"), ActionResult::Restart);

        // Outside click auto-closes Power menu.
        scene.move_mouse(550, 200);
        scene.left_click();
        assert!(!scene.menu.power_menu.as_ref().unwrap().visible);
    }

    #[test]
    fn real_ui_apps_menu_dispatches_firefox_and_paint() {
        let ui_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let doc = xiara_lang::load_directory(&ui_dir).expect("load real ui/ dir");
        let mut scene = Scene::from_document(&doc, 1280, 720);

        for (idx, expected) in [
            (3, "firefox"),
            (4, "thunar"),
            (5, "geany"),
            (6, "terminal"),
            (7, "htop"),
            (8, "calculator"),
            (9, "ristretto"),
            (10, "paint"),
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
    }
}
