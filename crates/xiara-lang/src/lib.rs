pub mod ast;
pub mod binary;
pub mod parser;

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub use ast::{
    Color, NodeKind, PropValue, SizeVars, ThemeColors, UiDocument, UiNode, PLACEHOLDER_ACCENT,
    PLACEHOLDER_ACCENT_BORDER, PLACEHOLDER_BACKGROUND, PLACEHOLDER_BORDER, PLACEHOLDER_SURFACE,
    PLACEHOLDER_TEXT, PLACEHOLDER_TITLEBAR,
};
pub use binary::{
    BinaryError, ElementEventKind, ElementFunction, ResizeMode, UiElementBinary, UiIconBinary,
    ELEMENT_MAGIC, ICON_MAGIC,
};
pub use parser::{parse_str, ParseError};

#[derive(Debug)]
pub enum LoadError {
    Io { path: PathBuf, source: std::io::Error },
    Parse { path: PathBuf, error: ParseError },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Parse { path, error } => write!(f, "{}: {error}", path.display()),
        }
    }
}

impl std::error::Error for LoadError {}

/// Loads and merges all `.xiaraui` files in `dir` in sorted filename order.
pub fn load_directory(dir: &Path) -> Result<UiDocument, LoadError> {
    let entries = fs::read_dir(dir).map_err(|source| LoadError::Io {
        path: dir.to_path_buf(),
        source,
    })?;

    let mut files: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| LoadError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("xiaraui") {
            files.push(path);
        }
    }
    files.sort();

    let mut doc = UiDocument {
        base_dir: Some(dir.to_path_buf()),
        nodes: Vec::new(),
    };
    for path in files {
        let content = fs::read_to_string(&path).map_err(|source| LoadError::Io {
            path: path.clone(),
            source,
        })?;
        let parsed = parse_str(&content).map_err(|error| LoadError::Parse {
            path: path.clone(),
            error,
        })?;
        doc.merge(parsed);
    }

    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_colors_and_gradients() {
        assert_eq!(Color::from_hex("#fff"), Some(Color::rgb(255, 255, 255)));
        assert_eq!(Color::from_hex("#1e293b"), Some(Color::rgb(0x1e, 0x29, 0x3b)));
        assert_eq!(
            Color::from_hex("#1e293b80"),
            Some(Color::rgba(0x1e, 0x29, 0x3b, 0x80))
        );
        assert_eq!(Color::from_hex("bad"), None);
    }

    #[test]
    fn parses_nested_xiaraui_document() {
        let src = r#"
# comment line
desktop gradient=#0f172a,#1e293b pattern=grid

bar id=app_bar kind=app position=bottom height=44 color=#0f172af0
  button "Apps" x=12 y=8 w=74 h=28 color=#4f46e5 action=toggle_right_click
  clock right x=16 y=14 color=#94a3b8

window id=welcome title="Welcome to XiaraOS" x=80 y=70 w=500 h=300 z=2
  panel x=20 y=126 w=460 h=104 color=#0f172acc
    text "Layer Order" x=14 y=12 color=#38bdf8
  button "Open" x=20 y=248 w=100 h=32 action=toggle_window_menu
"#;
        let doc = parse_str(src).expect("should parse cleanly");
        assert_eq!(doc.nodes.len(), 3);
        assert_eq!(doc.nodes[0].kind, NodeKind::Desktop);
        assert_eq!(doc.nodes[0].prop_gradient("gradient").unwrap().len(), 2);

        let bar = &doc.nodes[1];
        assert_eq!(bar.kind, NodeKind::Bar);
        assert_eq!(bar.prop_i32("height"), Some(44));
        assert_eq!(bar.children.len(), 2);
        assert_eq!(bar.children[0].label.as_deref(), Some("Apps"));
        assert!(bar.children[1].has_flag("right"));

        let win = &doc.nodes[2];
        assert_eq!(win.kind, NodeKind::Window);
        assert_eq!(win.prop_str("title"), Some("Welcome to XiaraOS"));
        assert_eq!(win.prop_i32("z"), Some(2));
        assert_eq!(win.children.len(), 2);
        assert_eq!(win.children[0].kind, NodeKind::Panel);
        assert_eq!(win.children[0].children.len(), 1);
        assert_eq!(
            win.children[0].children[0].label.as_deref(),
            Some("Layer Order")
        );
    }

    #[test]
    fn reports_parse_errors() {
        assert!(parse_str("unknown_widget x=1").is_err());
        assert!(parse_str("  text \"orphan\"").is_err());
        assert!(parse_str("text \"unterminated").is_err());
    }

    #[test]
    fn binary_element_and_icon_roundtrip() {
        let el = UiElementBinary {
            width: 4,
            height: 2,
            tile_size: 16,
            corner_radius: 12,
            vulkan_round: true,
            resize_mode: ResizeMode::Resizable,
            name: "test_card".to_string(),
            functions: vec![
                ElementFunction {
                    event: ElementEventKind::OnClick,
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                    action: "toggle_popup".to_string(),
                },
                ElementFunction {
                    event: ElementEventKind::OnRightClick,
                    x: 1,
                    y: 0,
                    w: 2,
                    h: 2,
                    action: "cycle_shader".to_string(),
                },
            ],
            pixels: vec![0xAB; 4 * 2 * 4],
        };
        let bytes = el.to_bytes().expect("encode element");
        assert_eq!(&bytes[0..4], ELEMENT_MAGIC);
        let decoded = UiElementBinary::from_bytes(&bytes).expect("decode element");
        assert_eq!(decoded, el);

        let icon = UiIconBinary {
            width: 3,
            height: 3,
            tile_size: 16,
            name: "gear".to_string(),
            pixels: vec![0x55; 3 * 3 * 4],
        };
        let ibytes = icon.to_bytes().expect("encode icon");
        assert_eq!(&ibytes[0..4], ICON_MAGIC);
        let idecoded = UiIconBinary::from_bytes(&ibytes).expect("decode icon");
        assert_eq!(idecoded, icon);
    }

    #[test]
    fn parses_element_and_icon_nodes() {
        let src = r#"
element id=card src="assets/card.xiarauielement" x=20 y=40 radius=14 action=toggle_popup
icon src="assets/settings.xiarauiicon" x=10 y=12 scale=2 tint=#38bdf8
"#;
        let doc = parse_str(src).unwrap();
        assert_eq!(doc.nodes.len(), 2);
        assert_eq!(doc.nodes[0].kind, NodeKind::Element);
        assert_eq!(doc.nodes[0].prop_str("src"), Some("assets/card.xiarauielement"));
        assert_eq!(doc.nodes[0].prop_i32("radius"), Some(14));
        assert_eq!(doc.nodes[1].kind, NodeKind::Icon);
        assert_eq!(doc.nodes[1].prop_i32("scale"), Some(2));
    }

    #[test]
    fn parses_theme_variables_and_resolves_colors() {
        let src = r#"
theme accent=#10b981 surface=#111827 background=#020617
desktop gradient=background,surface
element "Run" src="assets/button.xiarauielement" color=accent border=$border
"#;
        let doc = parse_str(src).unwrap();
        assert_eq!(doc.nodes[0].kind, NodeKind::Theme);
        let mut theme = ThemeColors::default();
        theme.apply_node(&doc.nodes[0]);
        assert_eq!(theme.accent, Color::rgb(0x10, 0xb9, 0x81));
        assert_eq!(theme.accent_border, ThemeColors::darken(theme.accent, 0.66));

        let grad = doc.nodes[1].prop_gradient_themed("gradient", &theme).unwrap();
        assert_eq!(grad, vec![Color::rgb(0x02, 0x06, 0x17), Color::rgb(0x11, 0x18, 0x27)]);
        assert_eq!(doc.nodes[2].prop_color_themed("color", &theme), Some(theme.accent));
        assert_eq!(doc.nodes[2].prop_color_themed("border", &theme), Some(theme.border));
    }

    #[test]
    fn dark_and_light_presets_remap_surface_placeholder() {
        let dark = ThemeColors::dark_gray();
        let light = ThemeColors::light_white();
        assert_eq!(
            dark.remap_placeholder(PLACEHOLDER_SURFACE),
            Color::rgb(0x2c, 0x2c, 0x2e)
        );
        assert_eq!(
            light.remap_placeholder(PLACEHOLDER_SURFACE),
            Color::rgb(0xff, 0xff, 0xff)
        );
        assert_eq!(
            dark.remap_placeholder(PLACEHOLDER_TITLEBAR),
            Color::rgb(0x23, 0x23, 0x26)
        );
        assert_eq!(
            light.remap_placeholder(PLACEHOLDER_TITLEBAR),
            Color::rgb(0xe4, 0xe4, 0xe7)
        );
        for mode in [ResizeMode::DevDecide, ResizeMode::Fixed, ResizeMode::Resizable] {
            assert_eq!(ResizeMode::from_flags(mode.to_flags()), mode);
        }
    }

    #[test]
    fn parses_size_variables_and_resolves_props() {
        let src = r#"
sizes btn_w=160 btn_h=44 custom_w=btn_w
element "Go" src="assets/button.xiarauielement" w=btn_w h=$btn_h
"#;
        let doc = parse_str(src).unwrap();
        assert_eq!(doc.nodes[0].kind, NodeKind::Size);
        let mut sizes = SizeVars::default();
        sizes.apply_node(&doc.nodes[0]);
        assert_eq!(sizes.resolve("btn_w"), Some(160));
        assert_eq!(sizes.resolve("custom_w"), Some(160));
        assert_eq!(doc.nodes[1].prop_i32_sized("w", &sizes), Some(160));
        assert_eq!(doc.nodes[1].prop_i32_sized("h", &sizes), Some(44));
    }

    #[test]
    fn parses_alpha_and_multiplies_color_alpha() {
        let src = r#"
panel id=a alpha=255
panel id=b alpha=128
panel id=c alpha=0
panel id=d alpha=-5
panel id=e alpha=999
panel id=f alpha=0.5
panel id=g alpha=1.0
panel id=h alpha=0.0
panel id=i alpha=50%
panel id=j alpha=100%
panel id=k alpha=120%
panel id=l
"#;
        let doc = parse_str(src).unwrap();
        assert_eq!(doc.nodes[0].prop_alpha("alpha"), Some(255));
        assert_eq!(doc.nodes[1].prop_alpha("alpha"), Some(128));
        assert_eq!(doc.nodes[2].prop_alpha("alpha"), Some(0));
        assert_eq!(doc.nodes[3].prop_alpha("alpha"), Some(0));
        assert_eq!(doc.nodes[4].prop_alpha("alpha"), Some(255));
        assert_eq!(doc.nodes[5].prop_alpha("alpha"), Some(128));
        assert_eq!(doc.nodes[6].prop_alpha("alpha"), Some(255));
        assert_eq!(doc.nodes[7].prop_alpha("alpha"), Some(0));
        assert_eq!(doc.nodes[8].prop_alpha("alpha"), Some(128));
        assert_eq!(doc.nodes[9].prop_alpha("alpha"), Some(255));
        assert_eq!(doc.nodes[10].prop_alpha("alpha"), Some(255));
        assert_eq!(doc.nodes[11].prop_alpha("alpha"), None);

        let solid = Color::rgb(10, 20, 30);
        assert_eq!(solid.with_alpha_mul(255), solid);
        assert_eq!(solid.with_alpha_mul(0), Color::rgba(10, 20, 30, 0));
        assert_eq!(solid.with_alpha_mul(128), Color::rgba(10, 20, 30, 128));

        let semi = Color::rgba(10, 20, 30, 128);
        assert_eq!(semi.with_alpha_mul(128), Color::rgba(10, 20, 30, 64));
        assert_eq!(semi.with_alpha_mul(255), semi);
    }
}
