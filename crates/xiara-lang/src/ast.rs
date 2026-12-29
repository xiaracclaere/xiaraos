use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Parses `#rgb`, `#rgba`, `#rrggbb`, or `#rrggbbaa`.
    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.strip_prefix('#')?;
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                Some(Self::rgb(r, g, b))
            }
            4 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                let a = u8::from_str_radix(&hex[3..4], 16).ok()? * 17;
                Some(Self::rgba(r, g, b, a))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Self::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(Self::rgba(r, g, b, a))
            }
            _ => None,
        }
    }

    pub const fn to_rgba_bytes(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    pub const fn to_norm_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }

    pub const fn same_rgb(self, other: Color) -> bool {
        self.r == other.r && self.g == other.g && self.b == other.b
    }

    /// Multiplies this color's alpha channel by `alpha` (`0..=255`).
    #[inline]
    pub const fn with_alpha_mul(self, alpha: u8) -> Self {
        if alpha == 255 {
            return self;
        }
        if alpha == 0 || self.a == 0 {
            return Self {
                r: self.r,
                g: self.g,
                b: self.b,
                a: 0,
            };
        }
        let a = ((self.a as u16 * alpha as u16 + 127) / 255) as u8;
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a,
        }
    }
}

/// Canonical placeholder colors drawn inside `.xiarauielement` assets (e.g. in XiaraPaint).
pub const PLACEHOLDER_ACCENT: Color = Color::rgb(85, 0, 255); // #5500ff
pub const PLACEHOLDER_ACCENT_BORDER: Color = Color::rgb(57, 1, 168); // #3901a8
pub const PLACEHOLDER_BACKGROUND: Color = Color::rgb(15, 23, 42); // #0f172a
pub const PLACEHOLDER_SURFACE: Color = Color::rgb(30, 30, 46); // #1e1e2e
pub const PLACEHOLDER_TITLEBAR: Color = Color::rgb(35, 35, 38); // #232326
pub const PLACEHOLDER_BORDER: Color = Color::rgb(51, 65, 85); // #334155
pub const PLACEHOLDER_TEXT: Color = Color::rgb(248, 250, 252); // #f8fafc

/// Theme variable colors usable in `.xiaraui` (`color=accent`, `color=$surface`)
/// and automatically remapped onto `.xiarauielement` assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeColors {
    pub accent: Color,
    pub accent_border: Color,
    pub on_accent: Color,
    pub background: Color,
    pub surface: Color,
    pub titlebar: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub custom: BTreeMap<String, Color>,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self::dark_gray()
    }
}

impl ThemeColors {
    /// Neutral dark (gray) XiaraOS theme preset.
    pub fn dark_gray() -> Self {
        Self {
            accent: PLACEHOLDER_ACCENT,
            accent_border: PLACEHOLDER_ACCENT_BORDER,
            on_accent: Color::rgb(255, 255, 255),
            background: Color::rgb(0x1c, 0x1c, 0x1e),
            surface: Color::rgb(0x2c, 0x2c, 0x2e),
            titlebar: Color::rgb(0x23, 0x23, 0x26),
            border: Color::rgb(0x3f, 0x3f, 0x46),
            text: Color::rgb(0xf8, 0xfa, 0xfc),
            muted: Color::rgb(0xa1, 0xa1, 0xaa),
            success: Color::rgb(0x10, 0xb9, 0x81),
            warning: Color::rgb(0xf5, 0x9e, 0x0b),
            danger: Color::rgb(0xef, 0x44, 0x44),
            custom: BTreeMap::new(),
        }
    }

    /// Clean light (white) XiaraOS theme preset.
    pub fn light_white() -> Self {
        Self {
            accent: PLACEHOLDER_ACCENT,
            accent_border: PLACEHOLDER_ACCENT_BORDER,
            on_accent: Color::rgb(255, 255, 255),
            background: Color::rgb(0xf4, 0xf4, 0xf5),
            surface: Color::rgb(0xff, 0xff, 0xff),
            titlebar: Color::rgb(0xe4, 0xe4, 0xe7),
            border: Color::rgb(0xd4, 0xd4, 0xd8),
            text: Color::rgb(0x18, 0x18, 0x1b),
            muted: Color::rgb(0x52, 0x52, 0x5b),
            success: Color::rgb(0x10, 0xb9, 0x81),
            warning: Color::rgb(0xd9, 0x77, 0x06),
            danger: Color::rgb(0xdc, 0x26, 0x26),
            custom: BTreeMap::new(),
        }
    }

    pub fn darken(c: Color, factor: f32) -> Color {
        let f = factor.clamp(0.0, 2.0);
        Color::rgba(
            ((c.r as f32 * f).round().clamp(0.0, 255.0)) as u8,
            ((c.g as f32 * f).round().clamp(0.0, 255.0)) as u8,
            ((c.b as f32 * f).round().clamp(0.0, 255.0)) as u8,
            c.a,
        )
    }

    pub fn lighten(c: Color, amount: f32) -> Color {
        let a = amount.clamp(0.0, 1.0);
        Color::rgba(
            (c.r as f32 + (255.0 - c.r as f32) * a).round().clamp(0.0, 255.0) as u8,
            (c.g as f32 + (255.0 - c.g as f32) * a).round().clamp(0.0, 255.0) as u8,
            (c.b as f32 + (255.0 - c.b as f32) * a).round().clamp(0.0, 255.0) as u8,
            c.a,
        )
    }

    pub fn resolve(&self, raw: &str) -> Option<Color> {
        let key = raw.strip_prefix('$').unwrap_or(raw);
        if key.starts_with('#') {
            return Color::from_hex(key);
        }
        match key {
            "accent" => Some(self.accent),
            "accent_border" => Some(self.accent_border),
            "accent_hover" => Some(Self::lighten(self.accent, 0.18)),
            "on_accent" => Some(self.on_accent),
            "background" | "bg" => Some(self.background),
            "surface" => Some(self.surface),
            "titlebar" | "title_color" => Some(self.titlebar),
            "border" => Some(self.border),
            "text" | "fg" => Some(self.text),
            "muted" => Some(self.muted),
            "success" => Some(self.success),
            "warning" => Some(self.warning),
            "danger" => Some(self.danger),
            other => self.custom.get(other).copied(),
        }
    }

    pub fn set_var(&mut self, name: &str, color: Color) {
        match name {
            "accent" => self.accent = color,
            "accent_border" => self.accent_border = color,
            "on_accent" => self.on_accent = color,
            "background" | "bg" => self.background = color,
            "surface" => self.surface = color,
            "titlebar" | "title_color" => self.titlebar = color,
            "border" => self.border = color,
            "text" | "fg" => self.text = color,
            "muted" => self.muted = color,
            "success" => self.success = color,
            "warning" => self.warning = color,
            "danger" => self.danger = color,
            other => {
                self.custom.insert(other.to_string(), color);
            }
        }
    }

    pub fn apply_node(&mut self, node: &UiNode) {
        let base = self.clone();
        let has_explicit_accent_border = node.props.contains_key("accent_border");
        for (k, v) in &node.props {
            let resolved = match v {
                PropValue::Color(c) => Some(*c),
                PropValue::Text(s) => base.resolve(s),
                _ => None,
            };
            if let Some(c) = resolved {
                self.set_var(k, c);
            }
        }
        if node.props.contains_key("accent") && !has_explicit_accent_border {
            self.accent_border = Self::darken(self.accent, 0.66);
        }
    }

    pub fn remap_placeholder(&self, raw: Color) -> Color {
        let mapped = if raw.same_rgb(PLACEHOLDER_ACCENT) {
            self.accent
        } else if raw.same_rgb(PLACEHOLDER_ACCENT_BORDER) {
            self.accent_border
        } else if raw.same_rgb(PLACEHOLDER_BACKGROUND) {
            self.background
        } else if raw.same_rgb(PLACEHOLDER_SURFACE) {
            self.surface
        } else if raw.same_rgb(PLACEHOLDER_TITLEBAR) {
            self.titlebar
        } else if raw.same_rgb(PLACEHOLDER_BORDER) {
            self.border
        } else if raw.same_rgb(PLACEHOLDER_TEXT) {
            self.text
        } else {
            return raw;
        };
        Color::rgba(mapped.r, mapped.g, mapped.b, raw.a)
    }
}

/// Named size variables usable in `.xiaraui` (`w=btn_w`, `h=$btn_h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeVars {
    pub values: BTreeMap<String, i32>,
}

impl Default for SizeVars {
    fn default() -> Self {
        let mut values = BTreeMap::new();
        for (k, v) in [
            ("btn_w", 128),
            ("btn_h", 40),
            ("card_w", 556),
            ("card_h", 74),
            ("input_w", 280),
            ("input_h", 38),
            ("badge_w", 104),
            ("badge_h", 28),
            ("progress_w", 556),
            ("progress_h", 16),
            ("bar_h", 44),
            ("menu_w", 264),
            ("win_w", 520),
            ("win_h", 310),
        ] {
            values.insert(k.to_string(), v);
        }
        Self { values }
    }
}

impl SizeVars {
    pub fn set_var(&mut self, name: &str, value: i32) {
        self.values.insert(name.to_string(), value);
    }

    pub fn resolve(&self, raw: &str) -> Option<i32> {
        let key = raw.strip_prefix('$').unwrap_or(raw);
        if let Ok(n) = key.parse::<i32>() {
            return Some(n);
        }
        self.values.get(key).copied()
    }

    pub fn apply_node(&mut self, node: &UiNode) {
        // Pass 1: apply literal integers so sibling references see updated values.
        for (k, v) in &node.props {
            if let PropValue::Int(n) = v {
                self.set_var(k, *n);
            }
        }
        // Pass 2: resolve variable references.
        let base = self.clone();
        for (k, v) in &node.props {
            if let PropValue::Text(s) = v {
                if let Some(val) = base.resolve(s) {
                    self.set_var(k, val);
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    Theme,
    Size,
    Desktop,
    Cursor,
    Bar,
    Window,
    Menu,
    Panel,
    Text,
    Button,
    Item,
    Clock,
    Element,
    Icon,
}

impl NodeKind {
    pub fn from_keyword(s: &str) -> Option<Self> {
        match s {
            "theme" | "colors" => Some(Self::Theme),
            "size" | "sizes" => Some(Self::Size),
            "desktop" => Some(Self::Desktop),
            "cursor" => Some(Self::Cursor),
            "bar" => Some(Self::Bar),
            "window" => Some(Self::Window),
            "menu" => Some(Self::Menu),
            "box" | "panel" => Some(Self::Panel),
            "text" => Some(Self::Text),
            "button" => Some(Self::Button),
            "item" => Some(Self::Item),
            "clock" => Some(Self::Clock),
            "element" => Some(Self::Element),
            "icon" => Some(Self::Icon),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PropValue {
    Int(i32),
    Bool(bool),
    Color(Color),
    Gradient(Vec<Color>),
    Text(String),
}

impl PropValue {
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_color(&self) -> Option<Color> {
        match self {
            Self::Color(c) => Some(*c),
            Self::Gradient(list) => list.first().copied(),
            _ => None,
        }
    }

    pub fn as_gradient(&self) -> Option<&[Color]> {
        match self {
            Self::Gradient(list) => Some(list.as_slice()),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiNode {
    pub kind: NodeKind,
    pub label: Option<String>,
    pub props: BTreeMap<String, PropValue>,
    pub flags: Vec<String>,
    pub children: Vec<UiNode>,
}

impl UiNode {
    pub fn prop_i32(&self, key: &str) -> Option<i32> {
        self.props.get(key).and_then(PropValue::as_i32)
    }

    pub fn prop_i32_sized(&self, key: &str, sizes: &SizeVars) -> Option<i32> {
        match self.props.get(key)? {
            PropValue::Int(v) => Some(*v),
            PropValue::Text(s) => sizes.resolve(s),
            _ => None,
        }
    }

    pub fn prop_bool(&self, key: &str) -> Option<bool> {
        self.props.get(key).and_then(PropValue::as_bool)
    }

    /// Parses an `alpha` property expressed as:
    /// - integer `0..=255` (e.g. `alpha=255`, `alpha=180`, `alpha=0`)
    /// - normalized float `0.0..=1.0` (e.g. `alpha=0.8`, `alpha=1.0`, `alpha=0.0`)
    /// - percentage `0%..=100%` (e.g. `alpha=80%`)
    pub fn prop_alpha(&self, key: &str) -> Option<u8> {
        match self.props.get(key)? {
            PropValue::Int(n) => Some((*n).clamp(0, 255) as u8),
            PropValue::Text(s) => {
                let t = s.trim();
                if let Some(pct_str) = t.strip_suffix('%') {
                    let pct = pct_str.trim().parse::<f32>().ok()?;
                    if !pct.is_finite() {
                        return None;
                    }
                    Some(((pct.clamp(0.0, 100.0) / 100.0) * 255.0).round() as u8)
                } else {
                    let f = t.parse::<f32>().ok()?;
                    if !f.is_finite() {
                        return None;
                    }
                    if (0.0..=1.0).contains(&f) && t.contains('.') {
                        Some((f * 255.0).round().clamp(0.0, 255.0) as u8)
                    } else {
                        Some(f.round().clamp(0.0, 255.0) as u8)
                    }
                }
            }
            _ => None,
        }
    }

    pub fn prop_color(&self, key: &str) -> Option<Color> {
        self.props.get(key).and_then(PropValue::as_color)
    }

    pub fn prop_gradient(&self, key: &str) -> Option<&[Color]> {
        self.props.get(key).and_then(PropValue::as_gradient)
    }

    pub fn prop_str(&self, key: &str) -> Option<&str> {
        self.props.get(key).and_then(PropValue::as_str)
    }

    pub fn prop_color_themed(&self, key: &str, theme: &ThemeColors) -> Option<Color> {
        match self.props.get(key)? {
            PropValue::Color(c) => Some(*c),
            PropValue::Gradient(list) => list.first().copied(),
            PropValue::Text(s) => theme.resolve(s),
            _ => None,
        }
    }

    pub fn prop_gradient_themed(&self, key: &str, theme: &ThemeColors) -> Option<Vec<Color>> {
        match self.props.get(key)? {
            PropValue::Gradient(list) => Some(list.clone()),
            PropValue::Color(c) => Some(vec![*c]),
            PropValue::Text(s) => {
                let colors: Option<Vec<Color>> =
                    s.split(',').map(|p| theme.resolve(p.trim())).collect();
                colors.filter(|v| !v.is_empty())
            }
            _ => None,
        }
    }

    pub fn has_flag(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiDocument {
    pub base_dir: Option<PathBuf>,
    pub nodes: Vec<UiNode>,
}

impl UiDocument {
    pub fn merge(&mut self, other: UiDocument) {
        if self.base_dir.is_none() {
            self.base_dir = other.base_dir;
        }
        self.nodes.extend(other.nodes);
    }
}
