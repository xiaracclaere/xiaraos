use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use xiara_lang::{
    Color, ElementEventKind, NodeKind, ResizeMode, SizeVars, ThemeColors, UiDocument,
    UiElementBinary, UiIconBinary, UiNode,
};

use crate::font;
use crate::scm::{DirtyGrid, Rect};

/// Forces a color to be 100% opaque (used for base surfaces such as the desktop wallpaper layer).
#[inline]
pub const fn opaque(c: Color) -> Color {
    Color::rgb(c.r, c.g, c.b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorKind {
    #[default]
    Default,
    TextSelect,
    Click,
    Diagonal,
    Diagonal2,
    Horizontal,
    Vertical,
    Loading,
    LoadingBg,
}

impl CursorKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "default" | "arrow" => Some(Self::Default),
            "text_select" | "textselect" | "text" | "ibeam" => Some(Self::TextSelect),
            "click" | "pointer" | "hand" => Some(Self::Click),
            "diagonal" | "nwse" | "nwse_resize" => Some(Self::Diagonal),
            "diagonal_2" | "diagonal2" | "nesw" | "nesw_resize" => Some(Self::Diagonal2),
            "horizontal" | "ew" | "ew_resize" => Some(Self::Horizontal),
            "vertical" | "ns" | "ns_resize" => Some(Self::Vertical),
            "loading" | "wait" | "busy" => Some(Self::Loading),
            "loading_bg" | "loadingbg" | "progress" => Some(Self::LoadingBg),
            _ => None,
        }
    }

    pub const fn as_name(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::TextSelect => "Text_Select",
            Self::Click => "Click",
            Self::Diagonal => "Diagonal",
            Self::Diagonal2 => "Diagonal_2",
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Loading => "Loading",
            Self::LoadingBg => "Loading_Bg",
        }
    }
}

/// 1. Mouse Pointer Layer
#[derive(Debug, Clone)]
pub struct MouseLayer {
    pub x: i32,
    pub y: i32,
    pub size: i32,
    pub color: Color,
    pub outline: Color,
    pub kind: CursorKind,
    pub forced_kind: Option<CursorKind>,
    pub loading_bg_active: bool,
    pub anim_phase: f32,
}

impl Default for MouseLayer {
    fn default() -> Self {
        Self {
            x: 320,
            y: 220,
            size: 20,
            color: Color::rgb(248, 250, 252),
            outline: Color::rgb(15, 23, 42),
            kind: CursorKind::Default,
            forced_kind: None,
            loading_bg_active: false,
            anim_phase: 0.0,
        }
    }
}

impl MouseLayer {
    pub fn bounds(&self) -> Rect {
        let pad = (self.size * 3) / 5 + 8;
        Rect::new(
            self.x - pad,
            self.y - pad,
            self.size * 2 + 20,
            self.size * 2 + 20,
        )
    }
}

#[derive(Debug, Clone)]
pub struct TextItem {
    pub x: i32,
    pub y: i32,
    pub orig_x: i32,
    pub orig_y: i32,
    pub responsive: bool,
    pub text: String,
    pub color: Color,
    pub alpha: u8,
    pub scale: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppIndicator {
    #[default]
    None,
    /// App is open (minimized — running in background, not visible on desktop).
    Running,
    /// App is visible on desktop, not currently focused.
    Visible,
    /// App is visible on desktop and is currently the focused window.
    Focused,
}

#[derive(Debug, Clone)]
pub struct ButtonItem {
    pub label: String,
    pub icon: Option<String>,
    pub tooltip: Option<String>,
    pub rect: Rect,
    pub orig_rect: Rect,
    pub responsive: bool,
    pub radius: i32,
    pub color: Color,
    pub hover_color: Color,
    pub text_color: Color,
    pub alpha: u8,
    pub action: String,
    pub hovered: bool,
    pub pressed: bool,
    pub active: bool,
    pub app_indicator: AppIndicator,
}

#[derive(Debug, Clone)]
pub struct ElementWidget {
    pub id: String,
    pub rect: Rect,
    pub orig_rect: Rect,
    pub responsive: bool,
    pub radius: i32,
    pub resizable: bool,
    pub is_window_skin: bool,
    pub editable: bool,
    pub placeholder: String,
    pub has_user_text: bool,
    pub data: UiElementBinary,
    pub label: Option<String>,
    pub text_color: Color,
    pub text_scale: usize,
    pub on_click: Option<String>,
    pub on_right_click: Option<String>,
    pub on_hover: Option<String>,
    pub color_overrides: ThemeColors,
    pub border_color: Option<Color>,
    pub tint: Option<Color>,
    pub alpha: u8,
    pub hovered: bool,
    pub pressed: bool,
}

impl ElementWidget {
    pub fn resize_handle_rect(&self, ox: i32, oy: i32) -> Rect {
        if !self.editable || !self.resizable || self.is_window_skin {
            return Rect::new(0, 0, 0, 0);
        }
        Rect::new(
            ox + self.rect.right() - 14,
            oy + self.rect.bottom() - 14,
            14,
            14,
        )
    }

    pub fn hit_action(
        &self,
        ox: i32,
        oy: i32,
        px: i32,
        py: i32,
        event: ElementEventKind,
    ) -> Option<String> {
        let abs = Rect::new(ox + self.rect.x, oy + self.rect.y, self.rect.w, self.rect.h);
        if !abs.contains(px, py) {
            return None;
        }
        let lx = px - abs.x;
        let ly = py - abs.y;
        let dev_binding = match event {
            ElementEventKind::OnClick => &self.on_click,
            ElementEventKind::OnRightClick => &self.on_right_click,
            ElementEventKind::OnHover => &self.on_hover,
            ElementEventKind::Custom => &self.on_click,
        };
        for f in &self.data.functions {
            if f.event != event {
                continue;
            }
            let in_hitbox = if f.w <= 0 || f.h <= 0 {
                true
            } else {
                Rect::new(f.x, f.y, f.w, f.h).contains(lx, ly)
            };
            if !in_hitbox {
                continue;
            }
            if f.action == "dev_decide" {
                return dev_binding.clone().filter(|s| !s.is_empty());
            }
            if !f.action.is_empty() {
                return Some(f.action.clone());
            }
        }
        dev_binding.clone().filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Clone)]
pub struct IconWidget {
    pub x: i32,
    pub y: i32,
    pub orig_x: i32,
    pub orig_y: i32,
    pub responsive: bool,
    pub scale: usize,
    pub data: UiIconBinary,
    pub tint: Option<Color>,
    pub alpha: u8,
}

impl IconWidget {
    pub fn rect_at(&self, ox: i32, oy: i32) -> Rect {
        let s = self.scale.max(1) as i32;
        Rect::new(
            ox + self.x,
            oy + self.y,
            (self.data.width as i32) * s,
            (self.data.height as i32) * s,
        )
    }
}

#[derive(Debug, Clone)]
pub struct PanelItem {
    pub id: String,
    pub tab_group: Option<String>,
    pub visible: bool,
    pub rect: Rect,
    pub orig_rect: Rect,
    pub responsive: bool,
    pub radius: i32,
    pub color: Color,
    pub border: Option<Color>,
    pub alpha: u8,
    pub texts: Vec<TextItem>,
    pub buttons: Vec<ButtonItem>,
    pub elements: Vec<ElementWidget>,
    pub icons: Vec<IconWidget>,
}

#[derive(Debug, Clone)]
pub struct MenuItemEntry {
    pub label: String,
    pub action: String,
    pub icon: Option<String>,
    pub hovered: bool,
    pub active: bool,
}

pub const NOTIFICATION_DURATION_SECS: f32 = 5.0;

#[derive(Debug, Clone)]
pub struct MenuPanel {
    pub id: String,
    pub rect: Rect,
    pub radius: i32,
    pub color: Color,
    pub border: Option<Color>,
    pub text_color: Color,
    pub alpha: u8,
    pub visible: bool,
    pub auto_hide_secs: f32,
    pub remaining_secs: f32,
    pub hovered: bool,
    pub items: Vec<MenuItemEntry>,
    pub texts: Vec<TextItem>,
    pub buttons: Vec<ButtonItem>,
    pub elements: Vec<ElementWidget>,
    pub icons: Vec<IconWidget>,
}

impl MenuPanel {
    /// Returns the progress bar track rect and filled width for auto-hiding notifications.
    /// Hidden while the pointer hovers over the notification.
    pub fn progress_bar_layout(&self) -> Option<(Rect, i32)> {
        if self.auto_hide_secs <= 0.0 || self.hovered {
            return None;
        }
        let inset_x = (self.radius - 2).clamp(6, 16);
        let bar_w = (self.rect.w - inset_x * 2).max(4);
        let track = Rect::new(self.rect.x + inset_x, self.rect.y + 3, bar_w, 3);
        let frac = (self.remaining_secs / self.auto_hide_secs).clamp(0.0, 1.0);
        let fill_w = (bar_w as f32 * frac).round() as i32;
        Some((track, fill_w.clamp(0, bar_w)))
    }
    pub fn separator_before_index(&self) -> Option<usize> {
        self.items
            .iter()
            .position(|it| it.action == "toggle_power_menu")
            .filter(|&i| i > 0)
    }

    pub fn separator_rect(&self) -> Option<Rect> {
        let sep_idx = self.separator_before_index()?;
        let row_count = if self.items.len() > 18 {
            (sep_idx + 1) / 2
        } else {
            sep_idx
        };
        let y = self.rect.y + 8 + (row_count as i32) * 30 + 4;
        Some(Rect::new(self.rect.x + 12, y, (self.rect.w - 24).max(8), 1))
    }

    pub fn item_rect(&self, index: usize) -> Rect {
        if let Some(sep_idx) = self.separator_before_index() {
            if self.items.len() > 18 {
                let app_rows = (sep_idx + 1) / 2;
                if index < sep_idx {
                    let col = index / app_rows;
                    let row = index % app_rows;
                    let col_w = (self.rect.w - 18) / 2;
                    return Rect::new(
                        self.rect.x + 6 + (col as i32) * (col_w + 6),
                        self.rect.y + 8 + (row as i32) * 30,
                        col_w,
                        28,
                    );
                } else {
                    let row = app_rows + (index - sep_idx);
                    return Rect::new(
                        self.rect.x + 6,
                        self.rect.y + 8 + (row as i32) * 30 + 10,
                        self.rect.w - 12,
                        28,
                    );
                }
            } else {
                let extra_y = if index >= sep_idx { 10 } else { 0 };
                return Rect::new(
                    self.rect.x + 6,
                    self.rect.y + 8 + (index as i32) * 30 + extra_y,
                    self.rect.w - 12,
                    28,
                );
            }
        }
        if self.items.len() > 18 {
            let rows = (self.items.len() + 1) / 2;
            let col = index / rows;
            let row = index % rows;
            let col_w = (self.rect.w - 18) / 2;
            Rect::new(
                self.rect.x + 6 + (col as i32) * (col_w + 6),
                self.rect.y + 8 + (row as i32) * 30,
                col_w,
                28,
            )
        } else {
            Rect::new(
                self.rect.x + 6,
                self.rect.y + 8 + (index as i32) * 30,
                self.rect.w - 12,
                28,
            )
        }
    }

    pub fn layout_above_bar(&mut self, _screen_w: i32, screen_h: i32) {
        if let Some(sep_idx) = self.separator_before_index() {
            let tail = self.items.len() - sep_idx;
            if self.items.len() > 18 {
                let app_rows = (sep_idx + 1) / 2;
                self.rect.w = 500;
                self.rect.h = 16 + ((app_rows + tail) as i32) * 30 + 10;
            } else {
                self.rect.w = 264;
                self.rect.h = 16 + (self.items.len() as i32) * 30 + 10;
            }
        } else if self.items.len() > 18 {
            let rows = ((self.items.len() + 1) / 2) as i32;
            self.rect.w = 500;
            self.rect.h = 16 + rows * 30;
        } else {
            self.rect.w = 264;
            self.rect.h = 16 + (self.items.len() as i32) * 30;
        }
        self.rect.y = (screen_h - 52 - self.rect.h).max(12);
    }
}

/// 2. Menu Layer (strict inner order: right_click -> apps/power -> window_menus -> notifications -> popups)
#[derive(Debug, Clone, Default)]
pub struct MenuLayer {
    pub right_click_menu: Option<MenuPanel>,
    pub apps_menu: Option<MenuPanel>,
    pub power_menu: Option<MenuPanel>,
    pub display_menu: Option<MenuPanel>,
    pub window_menus: Vec<MenuPanel>,
    pub notifications: Vec<MenuPanel>,
    pub popups: Vec<MenuPanel>,
}

#[derive(Debug, Clone)]
pub struct BarPanel {
    pub id: String,
    pub is_floating: bool,
    pub position_top: bool,
    pub rect: Rect,
    pub radius: i32,
    pub color: Color,
    pub border: Option<Color>,
    pub alpha: u8,
    pub visible: bool,
    pub texts: Vec<TextItem>,
    pub buttons: Vec<ButtonItem>,
    pub elements: Vec<ElementWidget>,
    pub icons: Vec<IconWidget>,
    pub clock_right_margin: Option<i32>,
    pub clock_y: i32,
    pub clock_color: Color,
    pub clock_text: String,
}

/// 3. Bar Layer (strict inner order: floating_bar -> app_bar)
#[derive(Debug, Clone, Default)]
pub struct BarLayer {
    pub floating_bar: Option<BarPanel>,
    pub app_bar: Option<BarPanel>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResizeEdges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl ResizeEdges {
    pub const fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }
}

#[derive(Debug, Clone)]
pub struct WindowItem {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub rect: Rect,
    pub orig_size: (i32, i32),
    pub z: i32,
    pub radius: i32,
    pub resizable: bool,
    pub open: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub restore_rect: Option<Rect>,
    pub hovered_ctrl: Option<u8>,
    pub client_id: Option<u32>,
    pub skin: Option<ElementWidget>,
    pub color: Color,
    pub border: Option<Color>,
    pub title_color: Color,
    pub text_color: Color,
    pub alpha: u8,
    pub titlebar_height: i32,
    pub panels: Vec<PanelItem>,
    pub texts: Vec<TextItem>,
    pub buttons: Vec<ButtonItem>,
    pub elements: Vec<ElementWidget>,
    pub icons: Vec<IconWidget>,
}

impl WindowItem {
    pub fn is_visible(&self) -> bool {
        self.open && !self.minimized
    }

    pub fn titlebar_rect(&self) -> Rect {
        Rect::new(self.rect.x, self.rect.y, self.rect.w, self.titlebar_height)
    }

    pub fn content_rect(&self) -> Rect {
        Rect::new(
            self.rect.x + 1,
            self.rect.y + self.titlebar_height,
            (self.rect.w - 2).max(1),
            (self.rect.h - self.titlebar_height - 1).max(1),
        )
    }

    /// Returns `[minimize, maximize/restore, close]` button rects in the right side of the titlebar.
    pub fn control_rects(&self) -> [Rect; 3] {
        let y = self.rect.y + 7;
        [
            Rect::new(self.rect.right() - 86, y, 22, 20),
            Rect::new(self.rect.right() - 58, y, 22, 20),
            Rect::new(self.rect.right() - 30, y, 22, 20),
        ]
    }

    pub fn hit_control(&self, px: i32, py: i32) -> Option<u8> {
        let rects = self.control_rects();
        for (i, r) in rects.iter().enumerate() {
            if r.contains(px, py) {
                return Some(i as u8);
            }
        }
        None
    }

    pub fn resize_handle_rect(&self) -> Rect {
        Rect::new(self.rect.right() - 14, self.rect.bottom() - 14, 14, 14)
    }

    pub fn hit_resize_edges(&self, px: i32, py: i32) -> ResizeEdges {
        if !self.resizable || self.maximized || !self.rect.contains(px, py) {
            return ResizeEdges::default();
        }
        // Avoid hijacking titlebar window controls unless strictly on the outer 4 px rim.
        if self.hit_control(px, py).is_some()
            && py >= self.rect.y + 4
            && px < self.rect.right() - 4
        {
            return ResizeEdges::default();
        }

        let edge = 8;
        let corner = 14;
        let mut edges = ResizeEdges {
            left: px < self.rect.x + edge,
            right: px >= self.rect.right() - edge,
            top: py < self.rect.y + edge,
            bottom: py >= self.rect.bottom() - edge,
        };

        // Expand corners to 14 px grab zones.
        let near_left = px < self.rect.x + corner;
        let near_right = px >= self.rect.right() - corner;
        let near_top = py < self.rect.y + corner;
        let near_bottom = py >= self.rect.bottom() - corner;
        if near_left && near_top {
            edges.left = true;
            edges.top = true;
        } else if near_right && near_top {
            edges.right = true;
            edges.top = true;
        } else if near_left && near_bottom {
            edges.left = true;
            edges.bottom = true;
        } else if near_right && near_bottom {
            edges.right = true;
            edges.bottom = true;
        }

        edges
    }

    /// Computes a minimum window size that guarantees child elements are never squeezed or hidden.
    pub fn min_size(&self) -> (i32, i32) {
        if self.client_id.is_some() {
            return (360, 240);
        }
        let mut min_w = (font::text_width(&self.title, 1) + 120).max(240);
        let mut min_h = self.titlebar_height + 40;
        let orig_w = self.orig_size.0.max(1);

        for el in &self.elements {
            let is_wide = el.resizable && el.responsive && el.orig_rect.w * 2 > orig_w;
            if is_wide {
                let min_el_w = el
                    .label
                    .as_deref()
                    .map(|s| font::text_width(s, el.text_scale) + 28)
                    .unwrap_or(80)
                    .max(120)
                    .min(el.orig_rect.w);
                min_w = min_w.max(el.orig_rect.x + min_el_w + 20);
            } else {
                min_w = min_w.max(el.orig_rect.right() + 20);
            }
            min_h = min_h.max(el.orig_rect.bottom() + 18);
        }

        for p in &self.panels {
            let mut p_min_w = 120;
            for t in &p.texts {
                let tw = font::text_width(&t.text, t.scale);
                p_min_w = p_min_w.max(t.orig_x + tw + 16);
            }
            for b in &p.buttons {
                p_min_w = p_min_w.max(b.orig_rect.right() + 16);
            }
            for el in &p.elements {
                p_min_w = p_min_w.max(el.orig_rect.right() + 16);
            }
            for ic in &p.icons {
                let ir = ic.rect_at(0, 0);
                p_min_w = p_min_w.max(ic.orig_x + ir.w + 16);
            }
            let p_eff_w = if p.responsive && p.orig_rect.w * 2 > orig_w {
                p_min_w.min(p.orig_rect.w)
            } else {
                p.orig_rect.w.max(p_min_w)
            };
            min_w = min_w.max(p.orig_rect.x + p_eff_w + 20);
            min_h = min_h.max(p.orig_rect.bottom() + 18);
        }

        for b in &self.buttons {
            min_w = min_w.max(b.orig_rect.right() + 20);
            min_h = min_h.max(b.orig_rect.bottom() + 18);
        }
        for t in &self.texts {
            let tw = font::text_width(&t.text, t.scale);
            let th = font::text_height(t.scale);
            min_w = min_w.max(t.orig_x + tw + 20);
            min_h = min_h.max(t.orig_y + th + 16);
        }
        for ic in &self.icons {
            let ir = ic.rect_at(0, 0);
            min_w = min_w.max(ic.orig_x + ir.w + 20);
            min_h = min_h.max(ic.orig_y + ir.h + 16);
        }

        (min_w, min_h)
    }

    pub fn reflow_children(&mut self) {
        let orig_w = self.orig_size.0.max(1);
        let orig_h = self.orig_size.1.max(1);
        let dw = self.rect.w - orig_w;
        let dh = self.rect.h - orig_h;
        let extra_h = dh.max(0);
        let extra_w = dw.max(0);

        // Precompute vertical ranges of elements/buttons to check horizontal row siblings.
        let el_origs: Vec<(Rect, bool)> = self
            .elements
            .iter()
            .map(|e| (e.orig_rect, e.resizable))
            .collect();

        for p in &mut self.panels {
            if !p.responsive {
                continue;
            }
            if p.orig_rect.w * 2 > orig_w {
                p.rect.w = (p.orig_rect.w + dw).max(160);
            }
            if p.orig_rect.h >= 80 && extra_h > 0 {
                p.rect.h = p.orig_rect.h + extra_h;
            }
        }

        for (i, el) in self.elements.iter_mut().enumerate() {
            if !el.responsive {
                continue;
            }
            let is_wide = el.resizable && el.orig_rect.w * 2 > orig_w;
            let has_right_sibling = el_origs.iter().enumerate().any(|(j, (other, _))| {
                j != i
                    && other.x >= el.orig_rect.right() - 4
                    && other.y < el.orig_rect.bottom()
                    && other.bottom() > el.orig_rect.y
            });

            if is_wide {
                el.rect.x = el.orig_rect.x;
                el.rect.w = (el.orig_rect.w + dw).max(80);
            } else if el.resizable && el.orig_rect.w * 3 > orig_w {
                el.rect.x = el.orig_rect.x;
                if has_right_sibling {
                    el.rect.w = (el.orig_rect.w + extra_w / 2).max(el.orig_rect.w.min(120));
                } else {
                    el.rect.w = (el.orig_rect.w + dw).max(el.orig_rect.w.min(120));
                }
            } else if el.orig_rect.x > orig_w / 2 && extra_w > 0 {
                el.rect.x = el.orig_rect.x + extra_w / 2;
            } else {
                el.rect.x = el.orig_rect.x;
            }

            if el.orig_rect.y > orig_h - 80 {
                el.rect.y = el.orig_rect.y + extra_h;
            } else {
                el.rect.y = el.orig_rect.y;
            }
        }

        for b in &mut self.buttons {
            if !b.responsive {
                continue;
            }
            if b.orig_rect.y > orig_h - 80 {
                b.rect.y = b.orig_rect.y + extra_h;
            } else {
                b.rect.y = b.orig_rect.y;
            }
            if b.orig_rect.x > orig_w / 2 && extra_w > 0 {
                b.rect.x = b.orig_rect.x + extra_w / 2;
            } else {
                b.rect.x = b.orig_rect.x;
            }
        }

        for t in &mut self.texts {
            if !t.responsive {
                continue;
            }
            if t.orig_y > orig_h - 80 {
                t.y = t.orig_y + extra_h;
            } else {
                t.y = t.orig_y;
            }
            if t.orig_x > orig_w / 2 && extra_w > 0 {
                t.x = t.orig_x + extra_w / 2;
            } else {
                t.x = t.orig_x;
            }
        }

        for ic in &mut self.icons {
            if !ic.responsive {
                continue;
            }
            if ic.orig_y > orig_h - 80 {
                ic.y = ic.orig_y + extra_h;
            } else {
                ic.y = ic.orig_y;
            }
            if ic.orig_x > orig_w / 2 && extra_w > 0 {
                ic.x = ic.orig_x + extra_w / 2;
            } else {
                ic.x = ic.orig_x;
            }
        }

        self.sync_skin_rect();
    }

    pub fn sync_skin_rect(&mut self) {
        if let Some(ref mut skin) = self.skin {
            skin.rect = Rect::new(0, 0, self.rect.w, self.rect.h);
            skin.orig_rect = skin.rect;
            skin.radius = self.radius;
        }
    }
}

/// Describes a visible external Wayland client window placement for compositing.
#[derive(Debug, Clone)]
pub struct ClientPlacement {
    pub client_id: u32,
    pub content_rect: Rect,
    pub focused: bool,
    pub occluders: Vec<Rect>,
}

/// 4. Windows Layer (sorted by Z descending before rendering)
#[derive(Debug, Clone, Default)]
pub struct WindowsLayer {
    pub windows: Vec<WindowItem>,
    pub top_elements: Vec<ElementWidget>,
    pub top_icons: Vec<IconWidget>,
}

impl WindowsLayer {
    pub fn sort_front_to_back(&mut self) {
        self.windows.sort_by(|a, b| b.z.cmp(&a.z));
    }

    pub fn max_z(&self) -> i32 {
        self.windows.iter().map(|w| w.z).max().unwrap_or(0)
    }
}

/// 5. Desktop Layer (wallpaper only)
#[derive(Debug, Clone)]
pub struct DesktopLayer {
    pub gradient: Vec<Color>,
    pub pattern_grid: bool,
    pub pattern_color: Color,
}

impl Default for DesktopLayer {
    fn default() -> Self {
        Self {
            gradient: vec![
                Color::rgb(0x45, 0x1a, 0x03),
                Color::rgb(0x9a, 0x34, 0x12),
            ],
            pattern_grid: false,
            pattern_color: Color::rgb(0x3f, 0x3f, 0x46),
        }
    }
}

#[derive(Debug, Clone)]
struct DragState {
    window_id: String,
    offset_x: i32,
    offset_y: i32,
}

#[derive(Debug, Clone)]
struct ResizeState {
    window_id: String,
    edges: ResizeEdges,
    start_mx: i32,
    start_my: i32,
    start_rect: Rect,
}

#[derive(Debug, Clone)]
struct ElementResizeState {
    window_id: Option<String>,
    element_id: String,
    start_mx: i32,
    start_my: i32,
    start_w: i32,
    start_h: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionResult {
    None,
    CycleShader,
    ToggleScmDebug,
    Custom(String),
    LaunchApp(String),
    CloseClient(u32),
    PowerOff,
    Restart,
    SetResolution(i32, i32),
    Quit,
}

/// Holds the 5 explicit XiaraUI LLR layers plus the SCM DirtyGrid.
#[derive(Debug, Clone)]
pub struct Scene {
    pub width: usize,
    pub height: usize,
    pub themes: BTreeMap<String, ThemeColors>,
    pub sizes: SizeVars,
    pub active_theme: String,
    pub theme: ThemeColors,
    pub accent_override: Option<Color>,
    pub wallpaper_override: Option<Vec<Color>>,
    pub wallpaper_grid_override: Option<bool>,
    pub cursor_size_override: Option<i32>,
    pub bar_top_override: Option<bool>,
    pub active_wallpaper: String,
    pub auto_resolution: bool,
    pub mouse: MouseLayer,
    pub menu: MenuLayer,
    pub bar: BarLayer,
    pub windows: WindowsLayer,
    pub desktop: DesktopLayer,
    pub dirty: DirtyGrid,
    pub scm_debug: bool,
    pub shader_mode: u32,
    pub focused_input: Option<String>,
    pub focused_client: Option<u32>,
    pub focused_window: Option<String>,
    pub bar_tooltip: Option<(String, Rect)>,
    drag: Option<DragState>,
    resize: Option<ResizeState>,
    element_resize: Option<ElementResizeState>,
    cached_doc: Option<UiDocument>,
}

impl Scene {
    pub fn new(width: usize, height: usize) -> Self {
        let mut themes = BTreeMap::new();
        themes.insert("dark".to_string(), ThemeColors::dark_gray());
        themes.insert("light".to_string(), ThemeColors::light_white());
        Self {
            width,
            height,
            themes,
            sizes: SizeVars::default(),
            active_theme: "dark".to_string(),
            theme: ThemeColors::dark_gray(),
            accent_override: None,
            wallpaper_override: None,
            wallpaper_grid_override: None,
            cursor_size_override: None,
            bar_top_override: None,
            active_wallpaper: "sunset".to_string(),
            auto_resolution: true,
            mouse: MouseLayer::default(),
            menu: MenuLayer::default(),
            bar: BarLayer::default(),
            windows: WindowsLayer::default(),
            desktop: DesktopLayer::default(),
            dirty: DirtyGrid::new(width, height),
            scm_debug: false,
            shader_mode: 0,
            focused_input: None,
            focused_client: None,
            focused_window: None,
            bar_tooltip: None,
            drag: None,
            resize: None,
            element_resize: None,
            cached_doc: None,
        }
    }

    pub fn from_document(doc: &UiDocument, width: usize, height: usize) -> Self {
        let mut scene = Self::new(width, height);
        scene.apply_document(doc);
        scene
    }

    pub fn is_dragging_or_resizing(&self) -> bool {
        self.drag.is_some() || self.resize.is_some() || self.element_resize.is_some()
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width == width && self.height == height {
            return;
        }
        self.width = width;
        self.height = height;
        self.layout_bars();
        let (bar_h, app_bar_top) = self
            .bar
            .app_bar
            .as_ref()
            .map(|b| (b.rect.h, b.position_top))
            .unwrap_or((44, false));
        let top_inset = if app_bar_top { bar_h } else { 0 };
        let sw = width as i32;
        let sh = height as i32;
        let usable_h = (sh - bar_h).max(160);
        for w in &mut self.windows.windows {
            if w.maximized {
                w.rect = Rect::new(0, top_inset, sw, usable_h);
                w.sync_skin_rect();
                w.reflow_children();
            } else {
                let (min_w, min_h) = w.min_size();
                let max_w = (sw - 16).max(200);
                let max_h = (usable_h - 16).max(140);
                let nw = w.rect.w.min(max_w).max(min_w.min(max_w));
                let nh = w.rect.h.min(max_h).max(min_h.min(max_h));
                let nx = w.rect.x.clamp(0, (sw - nw).max(0));
                let ny = w.rect.y.clamp(top_inset, (top_inset + usable_h - nh).max(top_inset));
                if (nx, ny, nw, nh) != (w.rect.x, w.rect.y, w.rect.w, w.rect.h) {
                    w.rect = Rect::new(nx, ny, nw, nh);
                    w.sync_skin_rect();
                    w.reflow_children();
                }
            }
        }
        self.mouse.x = self.mouse.x.clamp(0, width.saturating_sub(1) as i32);
        self.mouse.y = self.mouse.y.clamp(0, height.saturating_sub(1) as i32);
        self.dirty.resize(width, height);
        self.sync_active_states();
        self.dirty.mark_all_dirty();
    }

    pub fn apply_document(&mut self, doc: &UiDocument) {
        self.apply_document_inner(doc, true);
    }

    fn apply_document_inner(&mut self, doc: &UiDocument, allow_default_theme: bool) {
        self.cached_doc = Some(doc.clone());
        self.themes.clear();
        self.themes
            .insert("dark".to_string(), ThemeColors::dark_gray());
        self.themes
            .insert("light".to_string(), ThemeColors::light_white());
        self.sizes = SizeVars::default();

        self.menu = MenuLayer::default();
        self.bar = BarLayer::default();
        self.windows = WindowsLayer::default();
        self.desktop = DesktopLayer::default();
        self.bar_tooltip = None;
        let base_dir = doc.base_dir.as_deref();

        // Pass 1: collect named theme definitions (`theme dark default ...`, `theme light ...`) and size vars.
        for node in &doc.nodes {
            if node.kind == NodeKind::Size {
                self.sizes.apply_node(node);
            }
            if node.kind == NodeKind::Theme {
                let name = node
                    .prop_str("name")
                    .or_else(|| {
                        node.flags
                            .iter()
                            .find(|f| f.as_str() != "default")
                            .map(String::as_str)
                    })
                    .unwrap_or("dark")
                    .to_string();
                let entry = self.themes.entry(name.clone()).or_insert_with(|| {
                    if name == "light" {
                        ThemeColors::light_white()
                    } else {
                        ThemeColors::dark_gray()
                    }
                });
                entry.apply_node(node);
                if allow_default_theme && node.has_flag("default") {
                    self.active_theme = name;
                }
            }
        }
        let mut theme = self
            .themes
            .get(&self.active_theme)
            .cloned()
            .unwrap_or_else(ThemeColors::dark_gray);
        if let Some(acc) = self.accent_override {
            let acc = opaque(acc);
            theme.accent = acc;
            theme.accent_border = ThemeColors::darken(acc, 0.66);
        }
        self.theme = theme.clone();
        let sizes = self.sizes.clone();

        // Pass 2: build the 5 LLR layers.
        for node in &doc.nodes {
            match node.kind {
                NodeKind::Theme | NodeKind::Size => {}
                NodeKind::Desktop => {
                    if let Some(grad) = node.prop_gradient_themed("gradient", &theme) {
                        self.desktop.gradient = grad.into_iter().map(opaque).collect();
                    } else if let Some(c) = node.prop_color_themed("color", &theme) {
                        self.desktop.gradient = vec![opaque(c)];
                    }
                    self.desktop.pattern_grid = node.prop_str("pattern") == Some("grid");
                    if let Some(pc) = node.prop_color_themed("pattern_color", &theme) {
                        self.desktop.pattern_color = opaque(pc);
                    }
                }
                NodeKind::Cursor => {
                    if let Some(sz) = node.prop_i32_sized("size", &sizes) {
                        self.mouse.size = sz.max(12);
                    }
                    if let Some(c) = node.prop_color_themed("color", &theme) {
                        self.mouse.color = opaque(c);
                    }
                    if let Some(o) = node.prop_color_themed("outline", &theme) {
                        self.mouse.outline = opaque(o);
                    }
                    if let Some(kind_name) = node.prop_str("kind") {
                        self.mouse.forced_kind = CursorKind::from_name(kind_name);
                        if let Some(k) = self.mouse.forced_kind {
                            self.mouse.kind = k;
                        }
                    }
                }
                NodeKind::Bar => {
                    let bar = parse_bar(node, self.width, self.height, base_dir, &theme, &sizes);
                    if bar.is_floating {
                        self.bar.floating_bar = Some(bar);
                    } else {
                        self.bar.app_bar = Some(bar);
                    }
                }
                NodeKind::Window => {
                    self.windows
                        .windows
                        .push(parse_window(node, base_dir, &theme, &sizes));
                }
                NodeKind::Menu => {
                    let mut menu = parse_menu(node, base_dir, &theme, &sizes);
                    match node.prop_str("kind").unwrap_or("right_click") {
                        "right_click" => self.menu.right_click_menu = Some(menu),
                        "apps" => self.menu.apps_menu = Some(menu),
                        "power" => self.menu.power_menu = Some(menu),
                        "display" => self.menu.display_menu = Some(menu),
                        "window" => self.menu.window_menus.push(menu),
                        "notification" => {
                            menu.auto_hide_secs = NOTIFICATION_DURATION_SECS;
                            menu.remaining_secs = if menu.visible {
                                NOTIFICATION_DURATION_SECS
                            } else {
                                0.0
                            };
                            self.menu.notifications.push(menu);
                        }
                        "popup" => self.menu.popups.push(menu),
                        _ => self.menu.right_click_menu = Some(menu),
                    }
                }
                NodeKind::Element => {
                    if let Some(el) = parse_element(node, base_dir, &theme, &sizes) {
                        self.windows.top_elements.push(el);
                    }
                }
                NodeKind::Icon => {
                    if let Some(ic) = parse_icon(node, base_dir, &theme) {
                        self.windows.top_icons.push(ic);
                    }
                }
                _ => {}
            }
        }

        if let Some(ref grad) = self.wallpaper_override {
            self.desktop.gradient = grad.clone();
        } else if self.active_wallpaper == "theme" {
            self.desktop.gradient = vec![opaque(self.theme.background), opaque(self.theme.surface)];
        }
        if let Some(grid) = self.wallpaper_grid_override {
            self.desktop.pattern_grid = grid;
        }
        if let Some(sz) = self.cursor_size_override {
            self.mouse.size = sz.clamp(12, 36);
        }
        if let Some(top) = self.bar_top_override {
            if let Some(ref mut ab) = self.bar.app_bar {
                ab.position_top = top;
            }
        }

        self.windows.sort_front_to_back();
        self.layout_bars();
        self.sync_active_states();
        self.dirty.mark_all_dirty();
    }

    fn layout_bars(&mut self) {
        let app_bar_top = self
            .bar
            .app_bar
            .as_ref()
            .map(|b| b.position_top)
            .unwrap_or(false);
        if let Some(ref mut fb) = self.bar.floating_bar {
            fb.rect.x = ((self.width as i32) - fb.rect.w) / 2;
            fb.rect.y = if app_bar_top {
                (self.height as i32) - fb.rect.h - 12
            } else if fb.position_top {
                12
            } else {
                (self.height as i32) - fb.rect.h - 56
            };
        }
        let mut bar_h = 44;
        let mut power_btn_x = 660;
        if let Some(ref mut ab) = self.bar.app_bar {
            ab.rect.x = 0;
            ab.rect.w = self.width as i32;
            bar_h = ab.rect.h;
            ab.rect.y = if ab.position_top {
                0
            } else {
                (self.height as i32) - ab.rect.h
            };
            if let Some(pb) = ab.buttons.iter().find(|b| b.action == "toggle_power_menu") {
                power_btn_x = pb.rect.x;
            }
        }
        if let Some(ref mut am) = self.menu.apps_menu {
            am.rect.x = 12;
            am.rect.y = if app_bar_top {
                bar_h + 6
            } else {
                ((self.height as i32) - bar_h - am.rect.h - 6).max(4)
            };
        }
        let sw = self.width as i32;
        let sh = self.height as i32;
        let top_inset = if app_bar_top { bar_h } else { 0 };
        let bottom_inset = if app_bar_top { 0 } else { bar_h };
        let usable_h = (sh - bar_h).max(160);
        if let Some(ref mut pm) = self.menu.power_menu {
            if let Some(ref am) = self.menu.apps_menu {
                let row_y = am
                    .items
                    .iter()
                    .position(|it| it.action == "toggle_power_menu")
                    .map(|idx| am.item_rect(idx).y)
                    .unwrap_or(am.rect.y);
                pm.rect.x = (am.rect.right() + 6).min((sw - pm.rect.w - 4).max(4));
                pm.rect.y = row_y.clamp(top_inset + 4, (sh - bottom_inset - pm.rect.h - 6).max(top_inset + 4));
            } else {
                pm.rect.x = power_btn_x.min((sw - pm.rect.w - 8).max(4)).max(4);
                pm.rect.y = if app_bar_top {
                    bar_h + 6
                } else {
                    (sh - bar_h - pm.rect.h - 6).max(4)
                };
            }
        }
        if let Some(ref mut dm) = self.menu.display_menu {
            dm.rect.x = ((self.width as i32) - dm.rect.w) / 2;
            dm.rect.y = if app_bar_top {
                bar_h + 6
            } else {
                ((self.height as i32) - bar_h - dm.rect.h - 6).max(4)
            };
        }
        if let Some((_, tr)) = self.bar_tooltip.take() {
            self.dirty.mark_rect_dirty(Rect::new(tr.x - 2, tr.y - 2, tr.w + 4, tr.h + 4));
        }

        for m in &mut self.menu.popups {
            m.rect.x = ((sw - m.rect.w) / 2).max(4);
            m.rect.y = (top_inset + (usable_h - m.rect.h) / 2).max(top_inset + 4);
        }

        let fb_top_offset = self
            .bar
            .floating_bar
            .as_ref()
            .filter(|fb| fb.visible && fb.rect.y < sh / 2)
            .map(|fb| fb.rect.bottom() + 12)
            .unwrap_or(top_inset + 20);
        let mut notif_y = fb_top_offset;
        for m in &mut self.menu.notifications {
            m.rect.x = ((sw - m.rect.w) / 2).max(4);
            m.rect.y = notif_y.min((sh - bottom_inset - m.rect.h - 4).max(top_inset + 4));
            notif_y = m.rect.bottom() + 12;
        }

        if let Some(ref mut m) = self.menu.right_click_menu {
            let max_x = (sw - m.rect.w - 4).max(4);
            let max_y = (sh - bottom_inset - m.rect.h - 4).max(top_inset + 4);
            m.rect.x = m.rect.x.clamp(4, max_x);
            m.rect.y = m.rect.y.clamp(top_inset + 4, max_y);
        }
        for m in &mut self.menu.window_menus {
            let max_x = (sw - m.rect.w - 4).max(4);
            let max_y = (sh - bottom_inset - m.rect.h - 4).max(top_inset + 4);
            m.rect.x = m.rect.x.clamp(4, max_x);
            m.rect.y = m.rect.y.clamp(top_inset + 4, max_y);
        }
    }

    pub fn set_clock(&mut self, text: String) {
        if let Some(ref mut ab) = self.bar.app_bar {
            if ab.clock_text != text {
                ab.clock_text = text;
                self.dirty.mark_rect_dirty(ab.rect);
            }
        }
    }

    /// Replaces the binary asset of an element with matching `id` at runtime (e.g., toggle switch).
    pub fn swap_element_asset(&mut self, id: &str, new_src: &str) -> bool {
        let base_dir = self.cached_doc.as_ref().and_then(|d| d.base_dir.as_deref());
        let Some(path) = resolve_asset_path(new_src, base_dir) else {
            eprintln!("[xiara-render] warning: swap asset not found: {new_src}");
            return false;
        };
        let Ok(data) = UiElementBinary::load_file(&path) else {
            eprintln!(
                "[xiara-render] warning: swap asset load failed: {}",
                path.display()
            );
            return false;
        };

        let dirty = &mut self.dirty;
        let mut try_swap = |elements: &mut [ElementWidget], ox: i32, oy: i32| -> bool {
            for el in elements.iter_mut() {
                if el.id == id {
                    let old_abs = Rect::new(ox + el.rect.x, oy + el.rect.y, el.rect.w, el.rect.h);
                    el.data = data.clone();
                    el.border_color = detect_border_color(&el.data, &el.color_overrides);
                    dirty.mark_rect_dirty(old_abs);
                    return true;
                }
            }
            false
        };

        for w in &mut self.windows.windows {
            if try_swap(&mut w.elements, w.rect.x, w.rect.y) {
                return true;
            }
            for p in &mut w.panels {
                if try_swap(&mut p.elements, w.rect.x + p.rect.x, w.rect.y + p.rect.y) {
                    return true;
                }
            }
        }
        try_swap(&mut self.windows.top_elements, 0, 0)
    }

    /// Adds a real external Wayland `xdg-shell` client window skinned with `window.xiarauielement`.
    pub fn add_client_window(
        &mut self,
        client_id: u32,
        title: String,
        req_w: i32,
        req_h: i32,
    ) -> Rect {
        if let Some(existing) = self
            .windows
            .windows
            .iter()
            .find(|w| w.client_id == Some(client_id))
        {
            return existing.content_rect();
        }
        let max_w = (self.width as i32 - 80).max(400);
        let max_h = (self.height as i32 - 100).max(300);
        let w = if req_w > 0 {
            req_w.clamp(360.min(max_w), max_w)
        } else {
            960.min(max_w)
        };
        let h = if req_h > 0 {
            req_h.clamp(300.min(max_h), max_h)
        } else {
            580.min(max_h)
        };
        let cascade = ((client_id.saturating_sub(1) % 6) as i32) * 24;
        let x = (((self.width as i32) - w) / 2 + cascade).clamp(12, (self.width as i32 - w - 12).max(12));
        let y = (28 + cascade).clamp(8, (self.height as i32 - h - 52).max(8));
        let rect = Rect::new(x, y, w, h);
        let radius = 15;
        let base_dir = self.cached_doc.as_ref().and_then(|d| d.base_dir.as_deref());
        let skin = load_window_skin_by_src(
            "assets/window.xiarauielement",
            &format!("client_{client_id}"),
            rect,
            radius,
            base_dir,
            &self.theme,
        );
        let z = self.windows.max_z() + 1;
        let display_title = if title.is_empty() {
            "External Application".to_string()
        } else {
            title
        };
        let win_icon = infer_window_icon("", &display_title);
        let win = WindowItem {
            id: format!("client_{client_id}"),
            title: display_title,
            icon: Some(win_icon),
            rect,
            orig_size: (rect.w, rect.h),
            z,
            radius,
            resizable: true,
            open: true,
            minimized: false,
            maximized: false,
            restore_rect: None,
            hovered_ctrl: None,
            client_id: Some(client_id),
            skin,
            color: self.theme.surface,
            border: Some(self.theme.border),
            title_color: self.theme.titlebar,
            text_color: self.theme.text,
            alpha: 255,
            titlebar_height: 34,
            panels: Vec::new(),
            texts: Vec::new(),
            buttons: Vec::new(),
            elements: Vec::new(),
            icons: Vec::new(),
        };
        let content = win.content_rect();
        self.windows.windows.push(win);
        self.windows.sort_front_to_back();
        self.focused_input = None;
        self.focused_client = Some(client_id);
        self.focused_window = Some(format!("client_{client_id}"));
        self.sync_active_states();
        self.dirty.mark_rect_dirty(rect);
        content
    }

    fn refocus_top_visible_window(&mut self) {
        let top = self
            .windows
            .windows
            .iter()
            .filter(|w| w.is_visible())
            .max_by_key(|w| w.z)
            .map(|w| (w.id.clone(), w.client_id));
        if let Some((wid, cid)) = top {
            self.focused_window = Some(wid);
            self.focused_client = cid;
        } else {
            self.focused_window = None;
            self.focused_client = None;
        }
    }

    pub fn remove_client_window(&mut self, client_id: u32) {
        let removed_id = if let Some(pos) = self
            .windows
            .windows
            .iter()
            .position(|w| w.client_id == Some(client_id))
        {
            let removed = self.windows.windows.remove(pos);
            self.dirty.mark_rect_dirty(removed.rect);
            Some(removed.id)
        } else {
            None
        };
        if self.focused_client == Some(client_id)
            || (removed_id.is_some() && self.focused_window == removed_id)
        {
            self.refocus_top_visible_window();
        }
        self.sync_active_states();
    }

    pub fn update_client_title(&mut self, client_id: u32, title: String) {
        if let Some(w) = self
            .windows
            .windows
            .iter_mut()
            .find(|w| w.client_id == Some(client_id))
        {
            if w.title != title && !title.is_empty() {
                w.icon = Some(infer_window_icon("", &title));
                w.title = title;
                self.dirty.mark_rect_dirty(w.titlebar_rect());
                self.sync_active_states();
            }
        }
    }

    /// Returns visible external Wayland client windows sorted **back-to-front** with their occluder rects.
    pub fn client_placements(&self) -> Vec<ClientPlacement> {
        let mut ordered: Vec<&WindowItem> = self
            .windows
            .windows
            .iter()
            .filter(|w| w.is_visible() && w.client_id.is_some())
            .collect();
        ordered.sort_by_key(|w| w.z);

        let mut overlay_rects = Vec::new();
        for m in [
            &self.menu.right_click_menu,
            &self.menu.apps_menu,
            &self.menu.power_menu,
            &self.menu.display_menu,
        ] {
            if let Some(mp) = m {
                if mp.visible && mp.alpha == 255 && mp.color.a == 255 {
                    overlay_rects.push(mp.rect);
                }
            }
        }
        for m in self
            .menu
            .window_menus
            .iter()
            .chain(self.menu.notifications.iter())
            .chain(self.menu.popups.iter())
        {
            if m.visible && m.alpha == 255 && m.color.a == 255 {
                overlay_rects.push(m.rect);
            }
        }
        if let Some(ref fb) = self.bar.floating_bar {
            if fb.visible && fb.alpha == 255 && fb.color.a == 255 {
                overlay_rects.push(fb.rect);
            }
        }
        if let Some(ref ab) = self.bar.app_bar {
            if ab.visible && ab.alpha == 255 && ab.color.a == 255 {
                overlay_rects.push(ab.rect);
            }
        }
        if let Some((_, tr)) = self.bar_tooltip {
            overlay_rects.push(tr);
        }

        let mut out = Vec::with_capacity(ordered.len());
        for cw in ordered {
            let cid = cw.client_id.unwrap();
            let mut occluders = overlay_rects.clone();
            for other in &self.windows.windows {
                let other_opaque = if other.skin.is_some() {
                    other.alpha == 255
                } else {
                    other.alpha == 255 && other.color.a == 255
                };
                if other.is_visible() && other.z > cw.z && other_opaque {
                    occluders.push(other.rect);
                }
            }
            out.push(ClientPlacement {
                client_id: cid,
                content_rect: cw.content_rect(),
                focused: self.focused_client == Some(cid),
                occluders,
            });
        }
        out
    }

    fn point_in_overlay(&self, px: i32, py: i32) -> bool {
        for m in [
            &self.menu.right_click_menu,
            &self.menu.apps_menu,
            &self.menu.power_menu,
            &self.menu.display_menu,
        ] {
            if m.as_ref().is_some_and(|mp| mp.visible && mp.rect.contains(px, py)) {
                return true;
            }
        }
        for m in self
            .menu
            .window_menus
            .iter()
            .chain(self.menu.notifications.iter())
            .chain(self.menu.popups.iter())
        {
            if m.visible && m.rect.contains(px, py) {
                return true;
            }
        }
        if self
            .bar
            .floating_bar
            .as_ref()
            .is_some_and(|b| b.visible && b.rect.contains(px, py))
        {
            return true;
        }
        if self
            .bar
            .app_bar
            .as_ref()
            .is_some_and(|b| b.visible && b.rect.contains(px, py))
        {
            return true;
        }
        false
    }

    /// Returns `Some((client_id, local_x, local_y))` when `(px, py)` hits an unoccluded Wayland client content area.
    pub fn hit_test_client_content(&self, px: i32, py: i32) -> Option<(u32, f64, f64)> {
        if self.point_in_overlay(px, py) {
            return None;
        }
        let mut wins: Vec<&WindowItem> = self
            .windows
            .windows
            .iter()
            .filter(|w| w.is_visible())
            .collect();
        wins.sort_by(|a, b| b.z.cmp(&a.z));

        for w in wins {
            if !w.rect.contains(px, py) {
                continue;
            }
            if let Some(cid) = w.client_id {
                if w.hit_resize_edges(px, py).any() {
                    return None;
                }
                let content = w.content_rect();
                if content.contains(px, py) {
                    return Some((cid, (px - content.x) as f64, (py - content.y) as f64));
                }
            }
            return None;
        }
        None
    }

    pub fn move_mouse(&mut self, x: i32, y: i32) {
        let clamped_x = x.clamp(0, self.width.saturating_sub(1) as i32);
        let clamped_y = y.clamp(0, self.height.saturating_sub(1) as i32);
        if clamped_x == self.mouse.x && clamped_y == self.mouse.y {
            return;
        }
        let old = self.mouse.bounds();
        self.mouse.x = clamped_x;
        self.mouse.y = clamped_y;
        let new = self.mouse.bounds();
        self.dirty.mark_moved(old, new);

        // Active resizable editable text area grip drag.
        if let Some(er) = self.element_resize.clone() {
            let dirty = &mut self.dirty;
            if let Some(ref wid) = er.window_id {
                if let Some(win) = self.windows.windows.iter_mut().find(|w| w.id == *wid) {
                    let wx = win.rect.x;
                    let wy = win.rect.y;
                    let ww = win.rect.w;
                    let wh = win.rect.h;
                    let mut updated = false;
                    for el in &mut win.elements {
                        if el.id == er.element_id && el.editable && el.resizable {
                            let old_abs = Rect::new(wx + el.rect.x, wy + el.rect.y, el.rect.w, el.rect.h);
                            let max_w = (ww - el.rect.x - 12).max(48);
                            let max_h = (wh - el.rect.y - 12).max(16);
                            el.rect.w = (er.start_w + (clamped_x - er.start_mx)).clamp(48, max_w);
                            el.rect.h = (er.start_h + (clamped_y - er.start_my)).clamp(16, max_h);
                            el.orig_rect.w = el.rect.w;
                            el.orig_rect.h = el.rect.h;
                            let new_abs = Rect::new(wx + el.rect.x, wy + el.rect.y, el.rect.w, el.rect.h);
                            dirty.mark_moved(old_abs, new_abs);
                            updated = true;
                            break;
                        }
                    }
                    if !updated {
                        for p in &mut win.panels {
                            let pox = wx + p.rect.x;
                            let poy = wy + p.rect.y;
                            let pw = p.rect.w;
                            let ph = p.rect.h;
                            for el in &mut p.elements {
                                if el.id == er.element_id && el.resizable {
                                    let old_abs = Rect::new(pox + el.rect.x, poy + el.rect.y, el.rect.w, el.rect.h);
                                    let max_w = (pw - el.rect.x - 8).max(48);
                                    let max_h = (ph - el.rect.y - 8).max(16);
                                    el.rect.w = (er.start_w + (clamped_x - er.start_mx)).clamp(48, max_w);
                                    el.rect.h = (er.start_h + (clamped_y - er.start_my)).clamp(16, max_h);
                                    el.orig_rect.w = el.rect.w;
                                    el.orig_rect.h = el.rect.h;
                                    let new_abs = Rect::new(pox + el.rect.x, poy + el.rect.y, el.rect.w, el.rect.h);
                                    dirty.mark_moved(old_abs, new_abs);
                                    break;
                                }
                            }
                        }
                    }
                }
            } else {
                for el in &mut self.windows.top_elements {
                    if el.id == er.element_id && el.resizable {
                        let old_abs = el.rect;
                        let max_w = (self.width as i32 - el.rect.x).max(48);
                        let max_h = (self.height as i32 - el.rect.y - 44).max(16);
                        el.rect.w = (er.start_w + (clamped_x - er.start_mx)).clamp(48, max_w);
                        el.rect.h = (er.start_h + (clamped_y - er.start_my)).clamp(16, max_h);
                        el.orig_rect.w = el.rect.w;
                        el.orig_rect.h = el.rect.h;
                        dirty.mark_moved(old_abs, el.rect);
                        break;
                    }
                }
            }
            return;
        }

        // Active 8-direction window resize.
        if let Some(rs) = self.resize.clone() {
            let screen_w = self.width as i32;
            let screen_h = (self.height as i32 - 44).max(200);
            if let Some(win) = self.windows.windows.iter_mut().find(|w| w.id == rs.window_id) {
                let old_w = win.rect;
                let (min_w, min_h) = win.min_size();
                let dx = clamped_x - rs.start_mx;
                let dy = clamped_y - rs.start_my;
                let mut r = rs.start_rect;

                if rs.edges.right {
                    let max_w = (screen_w - r.x).max(min_w);
                    r.w = (rs.start_rect.w + dx).clamp(min_w, max_w);
                }
                if rs.edges.left {
                    let right_edge = rs.start_rect.right();
                    let new_x = (rs.start_rect.x + dx).clamp(0, right_edge - min_w);
                    r.x = new_x;
                    r.w = right_edge - new_x;
                }
                if rs.edges.bottom {
                    let max_h = (screen_h - r.y).max(min_h);
                    r.h = (rs.start_rect.h + dy).clamp(min_h, max_h);
                }
                if rs.edges.top {
                    let bottom_edge = rs.start_rect.bottom();
                    let new_y = (rs.start_rect.y + dy).clamp(0, bottom_edge - min_h);
                    r.y = new_y;
                    r.h = bottom_edge - new_y;
                }

                if r != old_w {
                    win.rect = r;
                    win.reflow_children();
                    self.dirty.mark_moved(old_w, win.rect);
                }
            }
            return;
        }

        // Active window titlebar drag.
        if let Some(drag) = self.drag.clone() {
            if let Some(win) = self.windows.windows.iter_mut().find(|w| w.id == drag.window_id) {
                let old_w = win.rect;
                win.rect.x = (clamped_x - drag.offset_x)
                    .clamp(-win.rect.w + 80, (self.width as i32) - 80);
                win.rect.y = (clamped_y - drag.offset_y).clamp(0, (self.height as i32) - 70);
                if old_w != win.rect {
                    self.dirty.mark_moved(old_w, win.rect);
                }
            }
            return;
        }

        self.update_hover(clamped_x, clamped_y);
    }

    pub fn move_mouse_delta(&mut self, dx: f64, dy: f64) {
        let nx = (self.mouse.x as f64 + dx).round() as i32;
        let ny = (self.mouse.y as f64 + dy).round() as i32;
        self.move_mouse(nx, ny);
    }

    fn update_hover(&mut self, px: i32, py: i32) {
        fn update_buttons(
            dirty: &mut DirtyGrid,
            buttons: &mut [ButtonItem],
            origin_x: i32,
            origin_y: i32,
            px: i32,
            py: i32,
        ) {
            for b in buttons.iter_mut() {
                let abs = Rect::new(origin_x + b.rect.x, origin_y + b.rect.y, b.rect.w, b.rect.h);
                let h = abs.contains(px, py);
                if h != b.hovered {
                    b.hovered = h;
                    dirty.mark_rect_dirty(abs);
                }
            }
        }

        fn update_elements(
            dirty: &mut DirtyGrid,
            elements: &mut [ElementWidget],
            origin_x: i32,
            origin_y: i32,
            px: i32,
            py: i32,
        ) {
            for el in elements.iter_mut() {
                if el.is_window_skin || el.editable {
                    if el.hovered {
                        el.hovered = false;
                    }
                    continue;
                }
                let abs = Rect::new(origin_x + el.rect.x, origin_y + el.rect.y, el.rect.w, el.rect.h);
                let h = element_is_clickable(el) && abs.contains(px, py);
                if h != el.hovered {
                    el.hovered = h;
                    dirty.mark_rect_dirty(abs);
                }
            }
        }

        fn update_menu(dirty: &mut DirtyGrid, m: &mut MenuPanel, px: i32, py: i32) {
            if !m.visible {
                return;
            }
            let item_rects: Vec<Rect> = (0..m.items.len()).map(|i| m.item_rect(i)).collect();
            for (i, item) in m.items.iter_mut().enumerate() {
                let r = item_rects[i];
                let h = r.contains(px, py);
                if h != item.hovered {
                    item.hovered = h;
                    dirty.mark_rect_dirty(r);
                }
            }
            update_buttons(dirty, &mut m.buttons, m.rect.x, m.rect.y, px, py);
            update_elements(dirty, &mut m.elements, m.rect.x, m.rect.y, px, py);
        }

        let dirty = &mut self.dirty;
        if let Some(ref mut m) = self.menu.right_click_menu {
            update_menu(dirty, m, px, py);
        }
        if let Some(ref mut m) = self.menu.apps_menu {
            update_menu(dirty, m, px, py);
        }
        if let Some(ref mut m) = self.menu.power_menu {
            update_menu(dirty, m, px, py);
        }
        if let Some(ref mut m) = self.menu.display_menu {
            update_menu(dirty, m, px, py);
        }
        for m in &mut self.menu.window_menus {
            update_menu(dirty, m, px, py);
        }
        for m in &mut self.menu.notifications {
            update_menu(dirty, m, px, py);
            let was_hovered = m.hovered;
            let now_hovered = m.visible && m.rect.contains(px, py);
            m.hovered = now_hovered;
            if now_hovered {
                m.remaining_secs = m.auto_hide_secs.max(NOTIFICATION_DURATION_SECS);
            }
            if was_hovered != now_hovered && m.visible {
                dirty.mark_rect_dirty(Rect::new(m.rect.x, m.rect.y, m.rect.w, 10));
            }
        }
        for m in &mut self.menu.popups {
            update_menu(dirty, m, px, py);
        }

        if let Some(ref mut fb) = self.bar.floating_bar {
            if fb.visible {
                update_buttons(dirty, &mut fb.buttons, fb.rect.x, fb.rect.y, px, py);
                update_elements(dirty, &mut fb.elements, fb.rect.x, fb.rect.y, px, py);
            }
        }
        if let Some(ref mut ab) = self.bar.app_bar {
            if ab.visible {
                update_buttons(dirty, &mut ab.buttons, ab.rect.x, ab.rect.y, px, py);
                update_elements(dirty, &mut ab.elements, ab.rect.x, ab.rect.y, px, py);
            }
        }
        update_elements(dirty, &mut self.windows.top_elements, 0, 0, px, py);

        for w in &mut self.windows.windows {
            if !w.is_visible() {
                continue;
            }
            let hc = w.hit_control(px, py);
            if hc != w.hovered_ctrl {
                w.hovered_ctrl = hc;
                dirty.mark_rect_dirty(w.titlebar_rect());
            }
            update_buttons(dirty, &mut w.buttons, w.rect.x, w.rect.y, px, py);
            update_elements(dirty, &mut w.elements, w.rect.x, w.rect.y, px, py);
            for p in &mut w.panels {
                if !p.visible {
                    continue;
                }
                update_buttons(
                    dirty,
                    &mut p.buttons,
                    w.rect.x + p.rect.x,
                    w.rect.y + p.rect.y,
                    px,
                    py,
                );
                update_elements(
                    dirty,
                    &mut p.elements,
                    w.rect.x + p.rect.x,
                    w.rect.y + p.rect.y,
                    px,
                    py,
                );
            }
        }

        // Update App Bar hover tooltip.
        let any_menu_covers = [
            &self.menu.right_click_menu,
            &self.menu.apps_menu,
            &self.menu.power_menu,
            &self.menu.display_menu,
        ]
        .into_iter()
        .flatten()
        .chain(self.menu.window_menus.iter())
        .chain(self.menu.notifications.iter())
        .chain(self.menu.popups.iter())
        .any(|m| m.visible && m.rect.contains(px, py));

        let next_tooltip = if !any_menu_covers {
            self.bar.app_bar.as_ref().and_then(|ab| {
                if !ab.visible {
                    return None;
                }
                let b = ab.buttons.iter().find(|b| b.hovered)?;
                let text = b.tooltip.as_deref().filter(|s| !s.is_empty())?;
                let tw = font::text_width(text, 1) + 18;
                let th = 26;
                let cx = ab.rect.x + b.rect.x + b.rect.w / 2;
                let x = (cx - tw / 2).clamp(6, (self.width as i32 - tw - 6).max(6));
                let y = if ab.position_top {
                    ab.rect.bottom() + 6
                } else {
                    (ab.rect.y - th - 6).max(4)
                };
                Some((text.to_string(), Rect::new(x, y, tw, th)))
            })
        } else {
            None
        };

        if next_tooltip != self.bar_tooltip {
            if let Some((_, old_r)) = self.bar_tooltip.take() {
                self.dirty
                    .mark_rect_dirty(Rect::new(old_r.x - 2, old_r.y - 2, old_r.w + 4, old_r.h + 4));
            }
            if let Some((_, new_r)) = next_tooltip.as_ref() {
                self.dirty
                    .mark_rect_dirty(Rect::new(new_r.x - 2, new_r.y - 2, new_r.w + 4, new_r.h + 4));
            }
            self.bar_tooltip = next_tooltip;
        }

        self.update_cursor_kind();
    }

    fn clear_all_pressed(&mut self) {
        let dirty = &mut self.dirty;
        let clear_btns = |dirty: &mut DirtyGrid, buttons: &mut [ButtonItem], ox: i32, oy: i32| {
            for b in buttons.iter_mut() {
                if b.pressed {
                    b.pressed = false;
                    dirty.mark_rect_dirty(Rect::new(ox + b.rect.x, oy + b.rect.y, b.rect.w, b.rect.h));
                }
            }
        };
        let clear_els = |dirty: &mut DirtyGrid, els: &mut [ElementWidget], ox: i32, oy: i32| {
            for el in els.iter_mut() {
                if el.pressed {
                    el.pressed = false;
                    dirty.mark_rect_dirty(Rect::new(ox + el.rect.x, oy + el.rect.y, el.rect.w, el.rect.h));
                }
            }
        };
        for m in [
            &mut self.menu.right_click_menu,
            &mut self.menu.apps_menu,
            &mut self.menu.power_menu,
            &mut self.menu.display_menu,
        ]
        .into_iter()
        .flatten()
        .chain(self.menu.window_menus.iter_mut())
        .chain(self.menu.notifications.iter_mut())
        .chain(self.menu.popups.iter_mut())
        {
            clear_btns(dirty, &mut m.buttons, m.rect.x, m.rect.y);
            clear_els(dirty, &mut m.elements, m.rect.x, m.rect.y);
        }
        if let Some(ref mut fb) = self.bar.floating_bar {
            clear_btns(dirty, &mut fb.buttons, fb.rect.x, fb.rect.y);
            clear_els(dirty, &mut fb.elements, fb.rect.x, fb.rect.y);
        }
        if let Some(ref mut ab) = self.bar.app_bar {
            clear_btns(dirty, &mut ab.buttons, ab.rect.x, ab.rect.y);
            clear_els(dirty, &mut ab.elements, ab.rect.x, ab.rect.y);
        }
        clear_els(dirty, &mut self.windows.top_elements, 0, 0);
        for w in &mut self.windows.windows {
            clear_btns(dirty, &mut w.buttons, w.rect.x, w.rect.y);
            clear_els(dirty, &mut w.elements, w.rect.x, w.rect.y);
            for p in &mut w.panels {
                clear_btns(dirty, &mut p.buttons, w.rect.x + p.rect.x, w.rect.y + p.rect.y);
                clear_els(dirty, &mut p.elements, w.rect.x + p.rect.x, w.rect.y + p.rect.y);
            }
        }
    }

    fn set_pressed_at(&mut self, px: i32, py: i32) {
        let dirty = &mut self.dirty;
        let mark_btns = |dirty: &mut DirtyGrid, buttons: &mut [ButtonItem], ox: i32, oy: i32| {
            for b in buttons.iter_mut() {
                let abs = Rect::new(ox + b.rect.x, oy + b.rect.y, b.rect.w, b.rect.h);
                if abs.contains(px, py) && !b.pressed {
                    b.pressed = true;
                    dirty.mark_rect_dirty(abs);
                }
            }
        };
        let mark_els = |dirty: &mut DirtyGrid, els: &mut [ElementWidget], ox: i32, oy: i32| {
            for el in els.iter_mut() {
                if el.is_window_skin || el.editable || !element_is_clickable(el) {
                    continue;
                }
                let abs = Rect::new(ox + el.rect.x, oy + el.rect.y, el.rect.w, el.rect.h);
                if abs.contains(px, py) && !el.pressed {
                    el.pressed = true;
                    dirty.mark_rect_dirty(abs);
                }
            }
        };
        for m in [
            &mut self.menu.right_click_menu,
            &mut self.menu.apps_menu,
            &mut self.menu.power_menu,
            &mut self.menu.display_menu,
        ]
        .into_iter()
        .flatten()
        .chain(self.menu.window_menus.iter_mut())
        .chain(self.menu.notifications.iter_mut())
        .chain(self.menu.popups.iter_mut())
        {
            if m.visible && m.rect.contains(px, py) {
                mark_btns(dirty, &mut m.buttons, m.rect.x, m.rect.y);
                mark_els(dirty, &mut m.elements, m.rect.x, m.rect.y);
                return;
            }
        }
        if let Some(ref mut fb) = self.bar.floating_bar {
            if fb.visible && fb.rect.contains(px, py) {
                mark_btns(dirty, &mut fb.buttons, fb.rect.x, fb.rect.y);
                mark_els(dirty, &mut fb.elements, fb.rect.x, fb.rect.y);
                return;
            }
        }
        if let Some(ref mut ab) = self.bar.app_bar {
            if ab.visible && ab.rect.contains(px, py) {
                mark_btns(dirty, &mut ab.buttons, ab.rect.x, ab.rect.y);
                mark_els(dirty, &mut ab.elements, ab.rect.x, ab.rect.y);
                return;
            }
        }
        mark_els(dirty, &mut self.windows.top_elements, 0, 0);
        for w in &mut self.windows.windows {
            if !w.is_visible() || !w.rect.contains(px, py) {
                continue;
            }
            mark_btns(dirty, &mut w.buttons, w.rect.x, w.rect.y);
            mark_els(dirty, &mut w.elements, w.rect.x, w.rect.y);
            for p in &mut w.panels {
                if !p.visible {
                    continue;
                }
                mark_btns(dirty, &mut p.buttons, w.rect.x + p.rect.x, w.rect.y + p.rect.y);
                mark_els(dirty, &mut p.elements, w.rect.x + p.rect.x, w.rect.y + p.rect.y);
            }
            return;
        }
    }

    pub fn mouse_up(&mut self) {
        self.clear_all_pressed();
        self.drag = None;
        self.resize = None;
        self.element_resize = None;
        self.update_cursor_kind();
    }

    pub fn set_loading_bg(&mut self, active: bool) {
        if self.mouse.loading_bg_active != active {
            self.mouse.loading_bg_active = active;
            self.update_cursor_kind();
        }
    }

    pub fn tick_cursor_animation(&mut self, dt_secs: f32) {
        if matches!(self.mouse.kind, CursorKind::Loading | CursorKind::LoadingBg) {
            self.mouse.anim_phase =
                (self.mouse.anim_phase + dt_secs * 6.0) % std::f32::consts::TAU;
            self.dirty.mark_rect_dirty(self.mouse.bounds());
        }
    }

    pub fn show_notification(&mut self, title: Option<&str>, body: Option<&str>) {
        self.layout_bars();
        let (mx, my) = (self.mouse.x, self.mouse.y);
        if let Some(m) = self.menu.notifications.first_mut() {
            if let Some(t) = title {
                if let Some(t0) = m.texts.get_mut(0) {
                    t0.text = t.to_string();
                }
            }
            if let Some(b) = body {
                if let Some(t1) = m.texts.get_mut(1) {
                    t1.text = b.to_string();
                }
            }
            m.visible = true;
            m.remaining_secs = m.auto_hide_secs.max(NOTIFICATION_DURATION_SECS);
            m.hovered = m.rect.contains(mx, my);
            self.dirty.mark_rect_dirty(m.rect);
        }
        self.sync_active_states();
    }

    pub fn tick_notifications(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let (mx, my) = (self.mouse.x, self.mouse.y);
        let mut any_hidden = false;
        for m in &mut self.menu.notifications {
            if !m.visible || m.auto_hide_secs <= 0.0 {
                continue;
            }
            let was_hovered = m.hovered;
            let hovered = m.rect.contains(mx, my);
            m.hovered = hovered;
            if hovered {
                m.remaining_secs = m.auto_hide_secs.max(NOTIFICATION_DURATION_SECS);
                if !was_hovered {
                    self.dirty
                        .mark_rect_dirty(Rect::new(m.rect.x, m.rect.y, m.rect.w, 10));
                }
                continue;
            }
            if was_hovered {
                self.dirty
                    .mark_rect_dirty(Rect::new(m.rect.x, m.rect.y, m.rect.w, 10));
            }
            let prev_fill = m.progress_bar_layout().map(|(_, fw)| fw).unwrap_or(0);
            m.remaining_secs = (m.remaining_secs - dt).max(0.0);
            if m.remaining_secs <= 0.0 {
                m.visible = false;
                m.hovered = false;
                self.dirty.mark_rect_dirty(m.rect);
                any_hidden = true;
            } else {
                let new_fill = m.progress_bar_layout().map(|(_, fw)| fw).unwrap_or(0);
                if new_fill != prev_fill {
                    self.dirty
                        .mark_rect_dirty(Rect::new(m.rect.x, m.rect.y, m.rect.w, 10));
                }
            }
        }
        if any_hidden {
            self.sync_active_states();
            self.update_cursor_kind();
        }
    }

    fn compute_cursor_kind(&self) -> CursorKind {
        if let Some(forced) = self.mouse.forced_kind {
            return forced;
        }
        if self.element_resize.is_some() {
            return CursorKind::Diagonal;
        }
        if let Some(ref rs) = self.resize {
            return cursor_for_edges(rs.edges);
        }
        if self.drag.is_some() {
            return CursorKind::Default;
        }

        let (mx, my) = (self.mouse.x, self.mouse.y);
        let fallback = if self.mouse.loading_bg_active {
            CursorKind::LoadingBg
        } else {
            CursorKind::Default
        };

        // Menu Layer (front-most)
        for m in [
            &self.menu.right_click_menu,
            &self.menu.apps_menu,
            &self.menu.power_menu,
            &self.menu.display_menu,
        ]
        .into_iter()
        .flatten()
        .chain(self.menu.window_menus.iter())
        .chain(self.menu.notifications.iter())
        .chain(self.menu.popups.iter())
        {
            if m.visible && m.rect.contains(mx, my) {
                if m.items.iter().enumerate().any(|(i, _)| m.item_rect(i).contains(mx, my))
                    || m.buttons.iter().any(|b| {
                        Rect::new(m.rect.x + b.rect.x, m.rect.y + b.rect.y, b.rect.w, b.rect.h)
                            .contains(mx, my)
                    })
                    || m.elements.iter().any(|el| {
                        element_is_clickable(el)
                            && Rect::new(m.rect.x + el.rect.x, m.rect.y + el.rect.y, el.rect.w, el.rect.h)
                                .contains(mx, my)
                    })
                {
                    return CursorKind::Click;
                }
                return fallback;
            }
        }

        // Bar Layer
        for bar in [&self.bar.floating_bar, &self.bar.app_bar].into_iter().flatten() {
            if bar.visible && bar.rect.contains(mx, my) {
                if bar.buttons.iter().any(|b| {
                    Rect::new(bar.rect.x + b.rect.x, bar.rect.y + b.rect.y, b.rect.w, b.rect.h)
                        .contains(mx, my)
                }) || bar.elements.iter().any(|el| {
                    element_is_clickable(el)
                        && Rect::new(bar.rect.x + el.rect.x, bar.rect.y + el.rect.y, el.rect.w, el.rect.h)
                            .contains(mx, my)
                }) {
                    return CursorKind::Click;
                }
                return fallback;
            }
        }

        // Standalone top elements
        for el in &self.windows.top_elements {
            let abs = el.rect;
            if abs.contains(mx, my) {
                if el.editable && el.resizable && el.resize_handle_rect(0, 0).contains(mx, my) {
                    return CursorKind::Diagonal;
                }
                if el.editable {
                    return CursorKind::TextSelect;
                }
                if element_is_clickable(el) {
                    return CursorKind::Click;
                }
            }
        }

        // Windows Layer (front-most Z first)
        let mut wins: Vec<&WindowItem> = self
            .windows
            .windows
            .iter()
            .filter(|w| w.is_visible())
            .collect();
        wins.sort_by(|a, b| b.z.cmp(&a.z));

        for w in wins {
            if !w.rect.contains(mx, my) {
                continue;
            }
            let edges = w.hit_resize_edges(mx, my);
            if edges.any() {
                return cursor_for_edges(edges);
            }
            if w.hit_control(mx, my).is_some() {
                return CursorKind::Click;
            }
            if w.buttons.iter().any(|b| {
                Rect::new(w.rect.x + b.rect.x, w.rect.y + b.rect.y, b.rect.w, b.rect.h)
                    .contains(mx, my)
            }) {
                return CursorKind::Click;
            }
            for el in &w.elements {
                let abs = Rect::new(w.rect.x + el.rect.x, w.rect.y + el.rect.y, el.rect.w, el.rect.h);
                if abs.contains(mx, my) {
                    if el.editable && el.resizable && el.resize_handle_rect(w.rect.x, w.rect.y).contains(mx, my) {
                        return CursorKind::Diagonal;
                    }
                    if el.editable {
                        return CursorKind::TextSelect;
                    }
                    if element_is_clickable(el) {
                        return CursorKind::Click;
                    }
                }
            }
            for p in &w.panels {
                if !p.visible {
                    continue;
                }
                let pox = w.rect.x + p.rect.x;
                let poy = w.rect.y + p.rect.y;
                if p.buttons.iter().any(|b| {
                    Rect::new(pox + b.rect.x, poy + b.rect.y, b.rect.w, b.rect.h).contains(mx, my)
                }) {
                    return CursorKind::Click;
                }
                for el in &p.elements {
                    let abs = Rect::new(pox + el.rect.x, poy + el.rect.y, el.rect.w, el.rect.h);
                    if abs.contains(mx, my) {
                        if el.editable && el.resizable && el.resize_handle_rect(pox, poy).contains(mx, my) {
                            return CursorKind::Diagonal;
                        }
                        if el.editable {
                            return CursorKind::TextSelect;
                        }
                        if element_is_clickable(el) {
                            return CursorKind::Click;
                        }
                    }
                }
            }
            return fallback;
        }

        fallback
    }

    pub fn update_cursor_kind(&mut self) {
        let next = self.compute_cursor_kind();
        if next != self.mouse.kind {
            self.mouse.kind = next;
            self.dirty.mark_rect_dirty(self.mouse.bounds());
        }
    }

    fn mark_element_dirty(&mut self, id: &str) {
        let dirty = &mut self.dirty;
        for w in &self.windows.windows {
            if !w.is_visible() {
                continue;
            }
            for el in &w.elements {
                if el.id == id {
                    dirty.mark_rect_dirty(Rect::new(
                        w.rect.x + el.rect.x - 2,
                        w.rect.y + el.rect.y - 2,
                        el.rect.w + 4,
                        el.rect.h + 4,
                    ));
                    return;
                }
            }
            for p in &w.panels {
                if !p.visible {
                    continue;
                }
                for el in &p.elements {
                    if el.id == id {
                        dirty.mark_rect_dirty(Rect::new(
                            w.rect.x + p.rect.x + el.rect.x - 2,
                            w.rect.y + p.rect.y + el.rect.y - 2,
                            el.rect.w + 4,
                            el.rect.h + 4,
                        ));
                        return;
                    }
                }
            }
        }
        for el in &self.windows.top_elements {
            if el.id == id {
                dirty.mark_rect_dirty(Rect::new(
                    el.rect.x - 2,
                    el.rect.y - 2,
                    el.rect.w + 4,
                    el.rect.h + 4,
                ));
                return;
            }
        }
    }

    /// Handles keyboard input for the currently focused editable `input_box` element.
    pub fn handle_key_for_input(&mut self, keysym: u32) -> bool {
        let Some(ref fid) = self.focused_input.clone() else {
            return false;
        };

        let text_color = opaque(self.theme.text);
        let muted_color = opaque(self.theme.muted);
        let mut unfocus = false;
        let mut consumed = false;
        let mut dirty_rect: Option<Rect> = None;

        let mut apply_to_el = |el: &mut ElementWidget, ox: i32, oy: i32| -> bool {
            if el.id != *fid || !el.editable {
                return false;
            }
            let abs = Rect::new(ox + el.rect.x - 2, oy + el.rect.y - 2, el.rect.w + 4, el.rect.h + 4);
            match keysym {
                0xff1b | 0xff0d => {
                    // Escape or Return
                    unfocus = true;
                    consumed = true;
                    dirty_rect = Some(abs);
                }
                0xff08 => {
                    // BackSpace
                    if el.has_user_text {
                        let mut s = el.label.clone().unwrap_or_default();
                        s.pop();
                        if s.is_empty() {
                            el.label = Some(el.placeholder.clone());
                            el.has_user_text = false;
                            el.text_color = muted_color;
                        } else {
                            el.label = Some(s);
                        }
                    }
                    consumed = true;
                    dirty_rect = Some(abs);
                }
                0x20..=0x7e => {
                    let ch = keysym as u8 as char;
                    let mut s = if el.has_user_text {
                        el.label.clone().unwrap_or_default()
                    } else {
                        el.has_user_text = true;
                        el.text_color = text_color;
                        String::new()
                    };
                    let mut cand = s.clone();
                    cand.push(ch);
                    if font::text_width(&cand, el.text_scale) < el.rect.w - 28 {
                        s.push(ch);
                        el.label = Some(s);
                    }
                    consumed = true;
                    dirty_rect = Some(abs);
                }
                _ => {}
            }
            true
        };

        let mut found = false;
        for w in &mut self.windows.windows {
            if !w.is_visible() {
                continue;
            }
            for el in &mut w.elements {
                if apply_to_el(el, w.rect.x, w.rect.y) {
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
            for p in &mut w.panels {
                if !p.visible {
                    continue;
                }
                for el in &mut p.elements {
                    if apply_to_el(el, w.rect.x + p.rect.x, w.rect.y + p.rect.y) {
                        found = true;
                        break;
                    }
                }
                if found {
                    break;
                }
            }
            if found {
                break;
            }
        }
        if !found {
            for el in &mut self.windows.top_elements {
                if apply_to_el(el, 0, 0) {
                    break;
                }
            }
        }

        if unfocus {
            self.focused_input = None;
        }
        if let Some(r) = dirty_rect {
            self.dirty.mark_rect_dirty(r);
        }
        consumed
    }

    pub fn right_click(&mut self) -> ActionResult {
        let (x, y) = (self.mouse.x, self.mouse.y);
        self.close_window_menus();
        self.close_apps_menu();
        self.close_power_menu();
        self.close_display_menu();

        if let Some(ref fb) = self.bar.floating_bar {
            if fb.visible {
                if let Some(act) = hit_test_elements(
                    &fb.elements,
                    fb.rect.x,
                    fb.rect.y,
                    x,
                    y,
                    ElementEventKind::OnRightClick,
                ) {
                    return self.execute_action(&act);
                }
            }
        }
        if let Some(ref ab) = self.bar.app_bar {
            if ab.visible {
                if let Some(act) = hit_test_elements(
                    &ab.elements,
                    ab.rect.x,
                    ab.rect.y,
                    x,
                    y,
                    ElementEventKind::OnRightClick,
                ) {
                    return self.execute_action(&act);
                }
            }
        }
        for w in &self.windows.windows {
            if !w.is_visible() {
                continue;
            }
            if w.rect.contains(x, y) {
                if let Some(act) = hit_test_elements(
                    &w.elements,
                    w.rect.x,
                    w.rect.y,
                    x,
                    y,
                    ElementEventKind::OnRightClick,
                ) {
                    return self.execute_action(&act);
                }
                break;
            }
        }
        if let Some(act) = hit_test_elements(
            &self.windows.top_elements,
            0,
            0,
            x,
            y,
            ElementEventKind::OnRightClick,
        ) {
            return self.execute_action(&act);
        }

        if let Some(ref mut m) = self.menu.right_click_menu {
            let old = m.rect;
            m.rect.x = x.min((self.width as i32) - m.rect.w - 4).max(4);
            m.rect.y = y.min((self.height as i32) - m.rect.h - 48).max(4);
            m.visible = true;
            self.dirty.mark_moved(old, m.rect);
        }
        ActionResult::None
    }

    pub fn left_click(&mut self) -> ActionResult {
        let res = self.left_click_inner();
        self.sync_active_states();
        res
    }

    fn left_click_inner(&mut self) -> ActionResult {
        let (px, py) = (self.mouse.x, self.mouse.y);
        self.set_pressed_at(px, py);
        let prev_input = self.focused_input.clone();

        // Helper macro to clear input focus when clicking elsewhere.
        let clear_input_if_needed = |scene: &mut Scene, keep_id: Option<&str>| {
            if let Some(ref old_id) = prev_input {
                if keep_id != Some(old_id.as_str()) && scene.focused_input.as_deref() == Some(old_id.as_str()) {
                    scene.focused_input = None;
                    scene.mark_element_dirty(old_id);
                }
            }
        };

        // Layer 2: Right-click menu — closes on option select OR outside click.
        if self.menu.right_click_menu.as_ref().is_some_and(|m| m.visible) {
            let inside = self
                .menu
                .right_click_menu
                .as_ref()
                .is_some_and(|m| m.rect.contains(px, py));
            let action = hit_test_menu_opt(&self.menu.right_click_menu, px, py);
            self.close_right_click_menu();
            if inside {
                clear_input_if_needed(self, None);
                return match action {
                    Some(act) => self.execute_action(&act),
                    None => ActionResult::None,
                };
            }
        }

        // Layer 2: Apps menu + inline Power submenu — stay together while browsing Power Options.
        let apps_open = self.menu.apps_menu.as_ref().is_some_and(|m| m.visible);
        let power_open = self.menu.power_menu.as_ref().is_some_and(|m| m.visible);
        if apps_open || power_open {
            let in_power = power_open
                && self
                    .menu
                    .power_menu
                    .as_ref()
                    .is_some_and(|m| m.rect.contains(px, py));
            let in_apps = apps_open
                && self
                    .menu
                    .apps_menu
                    .as_ref()
                    .is_some_and(|m| m.rect.contains(px, py));
            if in_power {
                let action = hit_test_menu_opt(&self.menu.power_menu, px, py);
                self.close_power_menu();
                self.close_apps_menu();
                clear_input_if_needed(self, None);
                return match action {
                    Some(act) => self.execute_action(&act),
                    None => ActionResult::None,
                };
            } else if in_apps {
                let action = hit_test_menu_opt(&self.menu.apps_menu, px, py);
                if action.as_deref() == Some("toggle_power_menu") {
                    clear_input_if_needed(self, None);
                    return self.execute_action("toggle_power_menu");
                }
                self.close_power_menu();
                self.close_apps_menu();
                clear_input_if_needed(self, None);
                return match action {
                    Some(act) => self.execute_action(&act),
                    None => ActionResult::None,
                };
            } else {
                let on_apps_btn = self.bar.app_bar.as_ref().is_some_and(|ab| {
                    ab.visible
                        && ab.rect.contains(px, py)
                        && hit_test_buttons(&ab.buttons, ab.rect.x, ab.rect.y, px, py).as_deref()
                            == Some("toggle_apps_menu")
                });
                self.close_power_menu();
                self.close_apps_menu();
                if on_apps_btn {
                    clear_input_if_needed(self, None);
                    return ActionResult::None;
                }
            }
        }
        if self.menu.display_menu.as_ref().is_some_and(|m| m.visible) {
            let inside = self
                .menu
                .display_menu
                .as_ref()
                .is_some_and(|m| m.rect.contains(px, py));
            let action = hit_test_menu_opt(&self.menu.display_menu, px, py);
            self.close_display_menu();
            if inside {
                clear_input_if_needed(self, None);
                return match action {
                    Some(act) => self.execute_action(&act),
                    None => ActionResult::None,
                };
            }
        }

        // Layer 2: Window menus — close on option select OR outside click.
        let mut any_win_menu_open = false;
        let mut win_menu_inside = false;
        let mut win_menu_action = None;
        for m in &self.menu.window_menus {
            if m.visible {
                any_win_menu_open = true;
                if m.rect.contains(px, py) {
                    win_menu_inside = true;
                    win_menu_action = hit_test_menu(m, px, py);
                    break;
                }
            }
        }
        if any_win_menu_open {
            self.close_window_menus();
            if win_menu_inside {
                clear_input_if_needed(self, None);
                return match win_menu_action {
                    Some(act) => self.execute_action(&act),
                    None => ActionResult::None,
                };
            }
        }

        // Layer 2: Notifications (explicit Dismiss button closes them; consume clicks inside).
        for i in 0..self.menu.notifications.len() {
            if !self.menu.notifications[i].visible {
                continue;
            }
            if self.menu.notifications[i].rect.contains(px, py) {
                let action = hit_test_menu(&self.menu.notifications[i], px, py);
                clear_input_if_needed(self, None);
                return match action {
                    Some(act) => self.execute_action(&act),
                    None => ActionResult::None,
                };
            }
        }

        // Layer 2: Popups — close on button click OR outside click.
        let mut any_popup_open = false;
        let mut popup_inside = false;
        let mut popup_action = None;
        for m in &self.menu.popups {
            if m.visible {
                any_popup_open = true;
                if m.rect.contains(px, py) {
                    popup_inside = true;
                    popup_action = hit_test_menu(m, px, py);
                    break;
                }
            }
        }
        if any_popup_open {
            if popup_inside {
                if let Some(act) = popup_action {
                    self.close_popups();
                    clear_input_if_needed(self, None);
                    if act == "toggle_popup" {
                        return ActionResult::None;
                    }
                    return self.execute_action(&act);
                }
                return ActionResult::None;
            } else {
                self.close_popups();
            }
        }

        // Layer 3: Bar Layer (floating_bar -> app_bar)
        let fb_hit = self.bar.floating_bar.as_ref().and_then(|fb| {
            if fb.visible && fb.rect.contains(px, py) {
                let act = hit_test_elements(
                    &fb.elements,
                    fb.rect.x,
                    fb.rect.y,
                    px,
                    py,
                    ElementEventKind::OnClick,
                )
                .or_else(|| hit_test_buttons(&fb.buttons, fb.rect.x, fb.rect.y, px, py));
                Some(act)
            } else {
                None
            }
        });
        if let Some(act) = fb_hit {
            clear_input_if_needed(self, None);
            return act.map(|a| self.execute_action(&a)).unwrap_or(ActionResult::None);
        }

        let ab_hit = self.bar.app_bar.as_ref().and_then(|ab| {
            if ab.visible && ab.rect.contains(px, py) {
                let act = hit_test_elements(
                    &ab.elements,
                    ab.rect.x,
                    ab.rect.y,
                    px,
                    py,
                    ElementEventKind::OnClick,
                )
                .or_else(|| hit_test_buttons(&ab.buttons, ab.rect.x, ab.rect.y, px, py));
                Some(act)
            } else {
                None
            }
        });
        if let Some(act) = ab_hit {
            clear_input_if_needed(self, None);
            return act.map(|a| self.execute_action(&a)).unwrap_or(ActionResult::None);
        }

        // Layer 4: Standalone top-level editable text area resize grip.
        let top_grip = self.windows.top_elements.iter().find_map(|el| {
            if el.editable && el.resizable && !el.is_window_skin && el.resize_handle_rect(0, 0).contains(px, py) {
                Some(ElementResizeState {
                    window_id: None,
                    element_id: el.id.clone(),
                    start_mx: px,
                    start_my: py,
                    start_w: el.rect.w,
                    start_h: el.rect.h,
                })
            } else {
                None
            }
        });
        if let Some(er) = top_grip {
            clear_input_if_needed(self, None);
            self.element_resize = Some(er);
            return ActionResult::None;
        }
        if let Some(el) = self.windows.top_elements.iter().find(|e| e.editable && e.rect.contains(px, py)) {
            let eid = el.id.clone();
            let act = el.hit_action(0, 0, px, py, ElementEventKind::OnClick);
            clear_input_if_needed(self, Some(&eid));
            self.focused_input = Some(eid.clone());
            self.focused_client = None;
            self.mark_element_dirty(&eid);
            return act.map(|a| self.execute_action(&a)).unwrap_or(ActionResult::None);
        }
        if let Some(action) = hit_test_elements(
            &self.windows.top_elements,
            0,
            0,
            px,
            py,
            ElementEventKind::OnClick,
        ) {
            clear_input_if_needed(self, None);
            return self.execute_action(&action);
        }

        // Layer 4: Windows Layer (front-to-back, visible only)
        self.windows.sort_front_to_back();
        let mut clicked_id = None;
        let mut clicked_client_id = None;
        let mut clicked_ctrl = None;
        let mut clicked_action = None;
        let mut clicked_input_id = None;
        let mut start_drag = None;
        let mut start_resize = None;
        let mut start_el_resize = None;

        for w in &self.windows.windows {
            if !w.is_visible() || !w.rect.contains(px, py) {
                continue;
            }
            clicked_id = Some(w.id.clone());
            clicked_client_id = w.client_id;

            let edges = w.hit_resize_edges(px, py);
            if edges.any() {
                start_resize = Some(ResizeState {
                    window_id: w.id.clone(),
                    edges,
                    start_mx: px,
                    start_my: py,
                    start_rect: w.rect,
                });
                break;
            }

            if let Some(ctrl) = w.hit_control(px, py) {
                clicked_ctrl = Some(ctrl);
                break;
            }

            // Check resizable editable text area grips inside the window before click actions.
            for el in &w.elements {
                if el.editable
                    && el.resizable
                    && !el.is_window_skin
                    && el.resize_handle_rect(w.rect.x, w.rect.y).contains(px, py)
                {
                    start_el_resize = Some(ElementResizeState {
                        window_id: Some(w.id.clone()),
                        element_id: el.id.clone(),
                        start_mx: px,
                        start_my: py,
                        start_w: el.rect.w,
                        start_h: el.rect.h,
                    });
                    break;
                }
            }
            if start_el_resize.is_none() {
                for p in &w.panels {
                    if !p.visible {
                        continue;
                    }
                    for el in &p.elements {
                        if el.editable
                            && el.resizable
                            && !el.is_window_skin
                            && el
                                .resize_handle_rect(w.rect.x + p.rect.x, w.rect.y + p.rect.y)
                                .contains(px, py)
                        {
                            start_el_resize = Some(ElementResizeState {
                                window_id: Some(w.id.clone()),
                                element_id: el.id.clone(),
                                start_mx: px,
                                start_my: py,
                                start_w: el.rect.w,
                                start_h: el.rect.h,
                            });
                            break;
                        }
                    }
                    if start_el_resize.is_some() {
                        break;
                    }
                }
            }
            if start_el_resize.is_some() {
                break;
            }

            // Check editable input boxes inside window / panels.
            for el in &w.elements {
                let abs = Rect::new(w.rect.x + el.rect.x, w.rect.y + el.rect.y, el.rect.w, el.rect.h);
                if el.editable && abs.contains(px, py) {
                    clicked_input_id = Some(el.id.clone());
                    clicked_action = el.hit_action(w.rect.x, w.rect.y, px, py, ElementEventKind::OnClick);
                    break;
                }
            }
            if clicked_input_id.is_none() {
                for p in &w.panels {
                    if !p.visible {
                        continue;
                    }
                    let pox = w.rect.x + p.rect.x;
                    let poy = w.rect.y + p.rect.y;
                    for el in &p.elements {
                        let abs = Rect::new(pox + el.rect.x, poy + el.rect.y, el.rect.w, el.rect.h);
                        if el.editable && abs.contains(px, py) {
                            clicked_input_id = Some(el.id.clone());
                            clicked_action = el.hit_action(pox, poy, px, py, ElementEventKind::OnClick);
                            break;
                        }
                    }
                    if clicked_input_id.is_some() {
                        break;
                    }
                }
            }

            if clicked_input_id.is_none() {
                if let Some(action) = hit_test_elements(
                    &w.elements,
                    w.rect.x,
                    w.rect.y,
                    px,
                    py,
                    ElementEventKind::OnClick,
                ) {
                    clicked_action = Some(action);
                } else if let Some(action) = hit_test_buttons(&w.buttons, w.rect.x, w.rect.y, px, py) {
                    clicked_action = Some(action);
                } else {
                    for p in &w.panels {
                        if !p.visible {
                            continue;
                        }
                        if let Some(action) = hit_test_elements(
                            &p.elements,
                            w.rect.x + p.rect.x,
                            w.rect.y + p.rect.y,
                            px,
                            py,
                            ElementEventKind::OnClick,
                        ) {
                            clicked_action = Some(action);
                            break;
                        }
                        if let Some(action) = hit_test_buttons(
                            &p.buttons,
                            w.rect.x + p.rect.x,
                            w.rect.y + p.rect.y,
                            px,
                            py,
                        ) {
                            clicked_action = Some(action);
                            break;
                        }
                    }
                    if clicked_action.is_none() && w.titlebar_rect().contains(px, py) {
                        start_drag = Some(DragState {
                            window_id: w.id.clone(),
                            offset_x: px - w.rect.x,
                            offset_y: py - w.rect.y,
                        });
                    }
                }
            }
            break;
        }

        if let Some(id) = clicked_id {
            let max_z = self.windows.max_z();
            if let Some(w) = self.windows.windows.iter_mut().find(|w| w.id == id) {
                if w.z < max_z {
                    w.z = max_z + 1;
                    self.dirty.mark_rect_dirty(w.rect);
                }
            }
            self.windows.sort_front_to_back();

            // Window control buttons (Minimize / Maximize / Close)
            if let Some(ctrl) = clicked_ctrl {
                clear_input_if_needed(self, None);
                if ctrl == 0 {
                    // Minimize
                    let mut was_focused = false;
                    if let Some(w) = self.windows.windows.iter_mut().find(|w| w.id == id) {
                        w.minimized = true;
                        w.hovered_ctrl = None;
                        self.dirty.mark_rect_dirty(w.rect);
                        was_focused = self.focused_window.as_deref() == Some(id.as_str())
                            || (self.focused_client == w.client_id && w.client_id.is_some());
                    }
                    if was_focused {
                        self.refocus_top_visible_window();
                    }
                    return ActionResult::None;
                } else if ctrl == 1 {
                    // Maximize / Restore
                    let screen_w = self.width as i32;
                    let screen_h = (self.height as i32 - 44).max(200);
                    if let Some(w) = self.windows.windows.iter_mut().find(|w| w.id == id) {
                        let old = w.rect;
                        if w.maximized {
                            w.rect = w.restore_rect.take().unwrap_or(Rect::new(60, 40, w.orig_size.0, w.orig_size.1));
                            w.maximized = false;
                        } else {
                            w.restore_rect = Some(w.rect);
                            w.rect = Rect::new(0, 0, screen_w, screen_h);
                            w.maximized = true;
                        }
                        w.reflow_children();
                        self.dirty.mark_moved(old, w.rect);
                    }
                    return ActionResult::None;
                } else {
                    // Close
                    let client_to_close = self
                        .windows
                        .windows
                        .iter_mut()
                        .find(|w| w.id == id)
                        .map(|w| {
                            w.open = false;
                            w.hovered_ctrl = None;
                            let r = w.rect;
                            (w.client_id, r)
                        });
                    if let Some((cid, r)) = client_to_close {
                        self.dirty.mark_rect_dirty(r);
                        if self.focused_window.as_deref() == Some(id.as_str())
                            || (cid.is_some() && self.focused_client == cid)
                        {
                            self.refocus_top_visible_window();
                        }
                        if let Some(cid) = cid {
                            return ActionResult::CloseClient(cid);
                        }
                    }
                    return ActionResult::None;
                }
            }

            self.focused_window = Some(id.clone());
            if let Some(ref inp) = clicked_input_id {
                clear_input_if_needed(self, Some(inp));
                self.focused_input = Some(inp.clone());
                self.focused_client = None;
                self.mark_element_dirty(inp);
            } else {
                clear_input_if_needed(self, None);
                self.focused_client = clicked_client_id;
            }

            self.element_resize = start_el_resize;
            self.resize = start_resize;
            self.drag = start_drag;
            if let Some(action) = clicked_action {
                return self.execute_action(&action);
            }
        } else {
            clear_input_if_needed(self, None);
            self.focused_client = None;
            self.focused_window = None;
        }

        ActionResult::None
    }

    pub fn close_right_click_menu(&mut self) {
        if let Some(ref mut m) = self.menu.right_click_menu {
            if m.visible {
                m.visible = false;
                self.dirty.mark_rect_dirty(m.rect);
            }
        }
    }

    pub fn close_apps_menu(&mut self) {
        if let Some(ref mut m) = self.menu.apps_menu {
            if m.visible {
                m.visible = false;
                self.dirty.mark_rect_dirty(m.rect);
            }
        }
    }

    pub fn close_power_menu(&mut self) {
        if let Some(ref mut m) = self.menu.power_menu {
            if m.visible {
                m.visible = false;
                self.dirty.mark_rect_dirty(m.rect);
            }
        }
    }

    pub fn close_display_menu(&mut self) {
        if let Some(ref mut m) = self.menu.display_menu {
            if m.visible {
                m.visible = false;
                self.dirty.mark_rect_dirty(m.rect);
            }
        }
    }

    pub fn close_window_menus(&mut self) {
        for m in &mut self.menu.window_menus {
            if m.visible {
                m.visible = false;
                self.dirty.mark_rect_dirty(m.rect);
            }
        }
    }

    pub fn close_popups(&mut self) {
        for m in &mut self.menu.popups {
            if m.visible {
                m.visible = false;
                self.dirty.mark_rect_dirty(m.rect);
            }
        }
    }

    pub fn close_all_menus(&mut self) {
        self.close_right_click_menu();
        self.close_apps_menu();
        self.close_power_menu();
        self.close_display_menu();
        self.close_window_menus();
        self.close_popups();
    }

    pub fn toggle_floating_bar(&mut self) {
        let old_notif_rects: Vec<Rect> = self
            .menu
            .notifications
            .iter()
            .filter(|m| m.visible)
            .map(|m| m.rect)
            .collect();
        if let Some(ref mut fb) = self.bar.floating_bar {
            fb.visible = !fb.visible;
            self.dirty.mark_rect_dirty(fb.rect);
        }
        self.layout_bars();
        for r in old_notif_rects {
            self.dirty.mark_rect_dirty(r);
        }
        for m in &self.menu.notifications {
            if m.visible {
                self.dirty.mark_rect_dirty(m.rect);
            }
        }
        self.sync_active_states();
    }

    pub fn toggle_scm_debug(&mut self) {
        self.scm_debug = !self.scm_debug;
        self.sync_active_states();
        self.dirty.mark_all_dirty();
    }

    pub fn cycle_shader(&mut self) {
        self.shader_mode = (self.shader_mode + 1) % 3;
        self.sync_active_states();
        self.dirty.mark_all_dirty();
    }

    fn reload_theme_preserving_state(&mut self) {
        if let Some(doc) = self.cached_doc.clone() {
            let win_state: BTreeMap<String, (Rect, i32, bool, bool, bool, Option<Rect>)> = self
                .windows
                .windows
                .iter()
                .map(|w| {
                    (
                        w.id.clone(),
                        (w.rect, w.z, w.open, w.minimized, w.maximized, w.restore_rect),
                    )
                })
                .collect();
            let mut panel_vis: BTreeMap<(String, String), bool> = BTreeMap::new();
            for w in &self.windows.windows {
                for p in &w.panels {
                    if !p.id.is_empty() {
                        panel_vis.insert((w.id.clone(), p.id.clone()), p.visible);
                    }
                }
            }
            let client_wins: Vec<WindowItem> = self
                .windows
                .windows
                .iter()
                .filter(|w| w.client_id.is_some())
                .cloned()
                .collect();
            let discovered_apps: Vec<MenuItemEntry> = self
                .menu
                .apps_menu
                .as_ref()
                .map(|am| {
                    am.items
                        .iter()
                        .filter(|it| it.action.starts_with("launch_desktop:"))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let mut menu_vis: BTreeMap<String, bool> = BTreeMap::new();
            let mut notif_remaining: BTreeMap<String, f32> = BTreeMap::new();
            for m in [
                &self.menu.right_click_menu,
                &self.menu.apps_menu,
                &self.menu.power_menu,
                &self.menu.display_menu,
            ] {
                if let Some(mp) = m {
                    menu_vis.insert(mp.id.clone(), mp.visible);
                }
            }
            for m in self
                .menu
                .window_menus
                .iter()
                .chain(self.menu.notifications.iter())
                .chain(self.menu.popups.iter())
            {
                menu_vis.insert(m.id.clone(), m.visible);
            }
            for m in &self.menu.notifications {
                notif_remaining.insert(m.id.clone(), m.remaining_secs);
            }
            let floating_vis = self.bar.floating_bar.as_ref().map(|b| b.visible);
            let app_vis = self.bar.app_bar.as_ref().map(|b| b.visible);
            let clock_text = self.bar.app_bar.as_ref().map(|b| b.clock_text.clone());

            self.apply_document_inner(&doc, false);

            for w in &mut self.windows.windows {
                if let Some(&(rect, z, open, minimized, maximized, restore_rect)) =
                    win_state.get(&w.id)
                {
                    w.rect = rect;
                    w.z = z;
                    w.open = open;
                    w.minimized = minimized;
                    w.maximized = maximized;
                    w.restore_rect = restore_rect;
                    w.reflow_children();
                }
                for p in &mut w.panels {
                    if !p.id.is_empty() {
                        if let Some(&v) = panel_vis.get(&(w.id.clone(), p.id.clone())) {
                            p.visible = v;
                        }
                    }
                }
            }
            let base_dir = doc.base_dir.as_deref();
            for mut cw in client_wins {
                cw.color = self.theme.surface;
                cw.border = Some(self.theme.border);
                cw.title_color = self.theme.titlebar;
                cw.text_color = self.theme.text;
                cw.skin = load_window_skin_by_src(
                    "assets/window.xiarauielement",
                    &cw.id,
                    cw.rect,
                    cw.radius,
                    base_dir,
                    &self.theme,
                );
                if let Some(ref mut s) = cw.skin {
                    s.alpha = cw.alpha;
                }
                self.windows.windows.push(cw);
            }
            self.windows.sort_front_to_back();

            if !discovered_apps.is_empty() {
                if let Some(ref mut am) = self.menu.apps_menu {
                    let insert_at = am
                        .items
                        .iter()
                        .position(|it| it.action == "toggle_power_menu")
                        .unwrap_or(am.items.len());
                    am.items.splice(insert_at..insert_at, discovered_apps.clone());
                    am.layout_above_bar(self.width as i32, self.height as i32);
                }
                if let Some(ref mut ab) = self.bar.app_bar {
                    ab.buttons.retain(|b| !b.action.starts_with("launch_desktop:"));
                    let mut next_x = ab
                        .buttons
                        .iter()
                        .map(|b| b.rect.right())
                        .max()
                        .unwrap_or(86)
                        + 6;
                    if next_x <= 92 {
                        next_x = 96;
                    }
                    let max_x = (self.width as i32) - 110;
                    for it in &discovered_apps {
                        if next_x + 34 > max_x {
                            break;
                        }
                        let rect = Rect::new(next_x, 7, 34, 30);
                        ab.buttons.push(ButtonItem {
                            label: String::new(),
                            icon: it.icon.clone(),
                            tooltip: Some(it.label.clone()),
                            rect,
                            orig_rect: rect,
                            responsive: true,
                            radius: 8,
                            color: self.theme.surface,
                            hover_color: self.theme.accent,
                            text_color: self.theme.text,
                            alpha: 255,
                            action: it.action.clone(),
                            hovered: false,
                            pressed: false,
                            active: false,
                            app_indicator: AppIndicator::None,
                        });
                        next_x += 40;
                    }
                }
                self.layout_bars();
            }
            for m in [
                &mut self.menu.right_click_menu,
                &mut self.menu.apps_menu,
                &mut self.menu.power_menu,
                &mut self.menu.display_menu,
            ] {
                if let Some(mp) = m {
                    if let Some(&v) = menu_vis.get(&mp.id) {
                        mp.visible = v;
                    }
                }
            }
            for m in self
                .menu
                .window_menus
                .iter_mut()
                .chain(self.menu.notifications.iter_mut())
                .chain(self.menu.popups.iter_mut())
            {
                if let Some(&v) = menu_vis.get(&m.id) {
                    m.visible = v;
                }
            }
            for m in &mut self.menu.notifications {
                if let Some(&rem) = notif_remaining.get(&m.id) {
                    m.remaining_secs = rem;
                }
            }
            if let (Some(ref mut fb), Some(v)) = (&mut self.bar.floating_bar, floating_vis) {
                fb.visible = v;
            }
            if let (Some(ref mut ab), Some(v)) = (&mut self.bar.app_bar, app_vis) {
                ab.visible = v;
            }
            if let (Some(ref mut ab), Some(ct)) = (&mut self.bar.app_bar, clock_text) {
                ab.clock_text = ct;
            }
        } else {
            let mut theme = self.themes[&self.active_theme].clone();
            if let Some(acc) = self.accent_override {
                let acc = opaque(acc);
                theme.accent = acc;
                theme.accent_border = ThemeColors::darken(acc, 0.66);
            }
            self.theme = theme;
            self.dirty.mark_all_dirty();
        }
        self.sync_active_states();
    }

    pub fn set_theme(&mut self, name: &str) {
        if !self.themes.contains_key(name) || self.active_theme == name {
            return;
        }
        self.active_theme = name.to_string();
        self.reload_theme_preserving_state();
    }

    pub fn toggle_theme(&mut self) {
        let next = if self.active_theme == "light" {
            "dark"
        } else {
            "light"
        };
        self.set_theme(next);
    }

    /// Merges newly discovered `.desktop` apps into the Apps menu right before Power Options,
    /// stripping any previously injected `launch_desktop:*` entries and anchoring above the bar.
    pub fn sync_discovered_apps(&mut self, apps: &[(String, String, String)]) {
        if let Some(ref mut m) = self.menu.apps_menu {
            let old_rect = m.rect;
            m.items.retain(|it| !it.action.starts_with("launch_desktop:"));
            let insert_at = m
                .items
                .iter()
                .position(|it| it.action == "toggle_power_menu")
                .unwrap_or(m.items.len());
            let mut new_entries = Vec::with_capacity(apps.len());
            for (label, action, icon) in apps {
                new_entries.push(MenuItemEntry {
                    label: label.clone(),
                    action: action.clone(),
                    icon: Some(icon.clone()),
                    hovered: false,
                    active: false,
                });
            }
            m.items.splice(insert_at..insert_at, new_entries);
            m.layout_above_bar(self.width as i32, self.height as i32);
            let new_rect = m.rect;
            if m.visible {
                self.dirty.mark_rect_dirty(old_rect);
                self.dirty.mark_rect_dirty(new_rect);
            }
        }
        if let Some(ref mut ab) = self.bar.app_bar {
            ab.buttons.retain(|b| !b.action.starts_with("launch_desktop:"));
            let mut next_x = ab
                .buttons
                .iter()
                .map(|b| b.rect.right())
                .max()
                .unwrap_or(86)
                + 6;
            if next_x <= 92 {
                next_x = 96;
            }
            let max_x = (self.width as i32) - 110;
            for (label, action, icon) in apps {
                if next_x + 34 > max_x {
                    break;
                }
                let rect = Rect::new(next_x, 7, 34, 30);
                ab.buttons.push(ButtonItem {
                    label: String::new(),
                    icon: Some(icon.clone()),
                    tooltip: Some(label.clone()),
                    rect,
                    orig_rect: rect,
                    responsive: true,
                    radius: 8,
                    color: self.theme.surface,
                    hover_color: self.theme.accent,
                    text_color: self.theme.text,
                    alpha: 255,
                    action: action.clone(),
                    hovered: false,
                    pressed: false,
                    active: false,
                    app_indicator: AppIndicator::None,
                });
                next_x += 40;
            }
            self.dirty.mark_rect_dirty(ab.rect);
        }
        self.layout_bars();
        self.sync_active_states();
    }

    fn is_action_active(&self, action: &str) -> bool {
        if action.is_empty() {
            return false;
        }
        if let Some(spec) = action.strip_prefix("select_tab:") {
            let mut parts = spec.splitn(3, ':');
            if let (Some(win_id), Some(_group), Some(panel_id)) =
                (parts.next(), parts.next(), parts.next())
            {
                return self
                    .windows
                    .windows
                    .iter()
                    .find(|w| w.id == win_id)
                    .and_then(|w| w.panels.iter().find(|p| p.id == panel_id))
                    .is_some_and(|p| p.visible);
            }
            return false;
        }
        if let Some(spec) = action.strip_prefix("set_accent:") {
            return if spec == "default" {
                self.accent_override.is_none()
            } else {
                Color::from_hex(spec).is_some_and(|c| self.theme.accent.same_rgb(c))
            };
        }
        if let Some(preset) = action.strip_prefix("set_wallpaper:") {
            return self.active_wallpaper == preset;
        }
        if let Some(spec) = action.strip_prefix("set_resolution:") {
            return if spec == "auto" {
                self.auto_resolution
            } else if let Some((ws, hs)) = spec.split_once('x') {
                if let (Ok(w), Ok(h)) = (ws.parse::<i32>(), hs.parse::<i32>()) {
                    !self.auto_resolution && self.width as i32 == w && self.height as i32 == h
                } else {
                    false
                }
            } else {
                false
            };
        }
        if let Some(spec) = action.strip_prefix("set_bar_position:") {
            let top = self
                .bar
                .app_bar
                .as_ref()
                .map(|b| b.position_top)
                .unwrap_or(false);
            return (spec == "top") == top;
        }
        if let Some(spec) = action.strip_prefix("set_cursor_size:") {
            return spec.parse::<i32>().ok() == Some(self.mouse.size);
        }
        if let Some(spec) = action.strip_prefix("set_shader:") {
            return spec.parse::<u32>().ok() == Some(self.shader_mode);
        }
        if let Some(spec) = action.strip_prefix("set_scm_debug:") {
            return if spec == "on" {
                self.scm_debug
            } else if spec == "off" {
                !self.scm_debug
            } else {
                false
            };
        }
        if let Some(win_id) = action.strip_prefix("open_window:") {
            return self
                .windows
                .windows
                .iter()
                .any(|w| w.id == win_id && w.open && !w.minimized);
        }
        if action.starts_with("launch_desktop:") {
            let entry = self
                .menu
                .apps_menu
                .as_ref()
                .and_then(|am| am.items.iter().find(|it| it.action == action));
            if let Some(it) = entry {
                let icon_match = it.icon.as_deref();
                let label_low = it.label.to_lowercase();
                return self.windows.windows.iter().any(|w| {
                    w.client_id.is_some()
                        && w.open
                        && !w.minimized
                        && ((icon_match.is_some() && w.icon.as_deref() == icon_match)
                            || (!label_low.is_empty() && w.title.to_lowercase().contains(&label_low)))
                });
            }
            return false;
        }
        if let Some(app) = action.strip_prefix("launch_") {
            return self.windows.windows.iter().any(|w| {
                w.client_id.is_some() && w.open && !w.minimized && w.icon.as_deref() == Some(app)
            });
        }
        match action {
            "set_theme_dark" => self.active_theme == "dark",
            "set_theme_light" => self.active_theme == "light",
            "toggle_wallpaper_grid" => self.desktop.pattern_grid,
            "toggle_floating" => self.bar.floating_bar.as_ref().is_some_and(|b| b.visible),
            "toggle_notification" => self.menu.notifications.first().is_some_and(|m| m.visible),
            "toggle_popup" => self.menu.popups.first().is_some_and(|m| m.visible),
            "toggle_scm_debug" => self.scm_debug,
            "toggle_apps_menu" => self.menu.apps_menu.as_ref().is_some_and(|m| m.visible),
            "toggle_power_menu" => self.menu.power_menu.as_ref().is_some_and(|m| m.visible),
            "toggle_display_menu" => self.menu.display_menu.as_ref().is_some_and(|m| m.visible),
            _ => false,
        }
    }

    fn app_indicator_for_action(&self, action: &str) -> AppIndicator {
        let eval_matching = |pred: &dyn Fn(&WindowItem) -> bool| -> AppIndicator {
            let mut any_running = false;
            let mut any_visible = false;
            for w in &self.windows.windows {
                if !pred(w) || !w.open {
                    continue;
                }
                any_running = true;
                if !w.minimized {
                    any_visible = true;
                    if self.focused_window.as_deref() == Some(w.id.as_str()) {
                        return AppIndicator::Focused;
                    }
                }
            }
            if any_visible {
                AppIndicator::Visible
            } else if any_running {
                AppIndicator::Running
            } else {
                AppIndicator::None
            }
        };

        if let Some(win_id) = action.strip_prefix("open_window:") {
            return eval_matching(&|w| w.id == win_id);
        }
        if action.starts_with("launch_desktop:") {
            let entry = self
                .menu
                .apps_menu
                .as_ref()
                .and_then(|am| am.items.iter().find(|it| it.action == action));
            if let Some(it) = entry {
                let icon_match = it.icon.as_deref();
                let label_low = it.label.to_lowercase();
                return eval_matching(&|w| {
                    w.client_id.is_some()
                        && ((icon_match.is_some() && w.icon.as_deref() == icon_match)
                            || (!label_low.is_empty()
                                && w.title.to_lowercase().contains(&label_low)))
                });
            }
            return AppIndicator::None;
        }
        if let Some(app) = action.strip_prefix("launch_") {
            return eval_matching(&|w| w.client_id.is_some() && w.icon.as_deref() == Some(app));
        }
        AppIndicator::None
    }

    pub fn sync_active_states(&mut self) {
        let check = |s: &Scene, action: &str| s.is_action_active(action);

        let mut btn_changes: Vec<Rect> = Vec::new();
        let snapshot = self.clone();

        let sync_btns = |btns: &mut [ButtonItem], ox: i32, oy: i32, dirty_list: &mut Vec<Rect>| {
            for b in btns.iter_mut() {
                let next = check(&snapshot, &b.action);
                if next != b.active {
                    b.active = next;
                    dirty_list.push(Rect::new(ox + b.rect.x, oy + b.rect.y, b.rect.w, b.rect.h));
                }
            }
        };
        let sync_menu = |m: &mut MenuPanel, dirty_list: &mut Vec<Rect>| {
            let rects: Vec<Rect> = (0..m.items.len()).map(|i| m.item_rect(i)).collect();
            for (i, it) in m.items.iter_mut().enumerate() {
                let suppress_app_accent = m.id == "apps_menu"
                    && (it.action.starts_with("open_window:") || it.action.starts_with("launch_"));
                let next = if suppress_app_accent {
                    false
                } else {
                    check(&snapshot, &it.action)
                };
                if next != it.active {
                    it.active = next;
                    if m.visible {
                        dirty_list.push(rects[i]);
                    }
                }
            }
            sync_btns(&mut m.buttons, m.rect.x, m.rect.y, dirty_list);
        };

        for m in [
            &mut self.menu.right_click_menu,
            &mut self.menu.apps_menu,
            &mut self.menu.power_menu,
            &mut self.menu.display_menu,
        ]
        .into_iter()
        .flatten()
        .chain(self.menu.window_menus.iter_mut())
        .chain(self.menu.notifications.iter_mut())
        .chain(self.menu.popups.iter_mut())
        {
            sync_menu(m, &mut btn_changes);
        }
        if let Some(ref mut fb) = self.bar.floating_bar {
            sync_btns(&mut fb.buttons, fb.rect.x, fb.rect.y, &mut btn_changes);
        }
        if let Some(ref mut ab) = self.bar.app_bar {
            for b in ab.buttons.iter_mut() {
                if b.icon.is_some() && b.label.is_empty() {
                    let next_ind = snapshot.app_indicator_for_action(&b.action);
                    let next_active = next_ind != AppIndicator::None;
                    if b.app_indicator != next_ind || b.active != next_active {
                        b.app_indicator = next_ind;
                        b.active = next_active;
                        btn_changes.push(Rect::new(
                            ab.rect.x + b.rect.x,
                            ab.rect.y + b.rect.y,
                            b.rect.w,
                            b.rect.h,
                        ));
                    }
                } else {
                    let next = check(&snapshot, &b.action);
                    if next != b.active {
                        b.active = next;
                        btn_changes.push(Rect::new(
                            ab.rect.x + b.rect.x,
                            ab.rect.y + b.rect.y,
                            b.rect.w,
                            b.rect.h,
                        ));
                    }
                }
            }
        }
        for w in &mut self.windows.windows {
            sync_btns(&mut w.buttons, w.rect.x, w.rect.y, &mut btn_changes);
            for p in &mut w.panels {
                sync_btns(&mut p.buttons, w.rect.x + p.rect.x, w.rect.y + p.rect.y, &mut btn_changes);
            }
        }
        for r in btn_changes {
            self.dirty.mark_rect_dirty(r);
        }
    }

    pub fn execute_action(&mut self, action: &str) -> ActionResult {
        let res = self.execute_action_inner(action);
        self.sync_active_states();
        res
    }

    fn execute_action_inner(&mut self, action: &str) -> ActionResult {
        if let Some(win_id) = action.strip_prefix("open_window:") {
            let max_z = self.windows.max_z();
            if let Some(w) = self.windows.windows.iter_mut().find(|w| w.id == win_id) {
                w.open = true;
                w.minimized = false;
                w.z = max_z + 1;
                self.dirty.mark_rect_dirty(w.rect);
            }
            self.focused_window = Some(win_id.to_string());
            self.focused_client = None;
            self.windows.sort_front_to_back();
            return ActionResult::None;
        }
        if let Some(spec) = action.strip_prefix("select_tab:") {
            let mut parts = spec.splitn(3, ':');
            if let (Some(win_id), Some(group), Some(panel_id)) =
                (parts.next(), parts.next(), parts.next())
            {
                if let Some(w) = self.windows.windows.iter_mut().find(|w| w.id == win_id) {
                    let mut changed = false;
                    for p in &mut w.panels {
                        if p.tab_group.as_deref() == Some(group) {
                            let next = p.id == panel_id;
                            if p.visible != next {
                                p.visible = next;
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        self.dirty.mark_rect_dirty(w.rect);
                    }
                }
            }
            return ActionResult::None;
        }
        if let Some(spec) = action.strip_prefix("set_accent:") {
            if spec == "default" {
                self.accent_override = None;
            } else if let Some(c) = Color::from_hex(spec) {
                self.accent_override = Some(opaque(c));
            } else {
                return ActionResult::None;
            }
            self.reload_theme_preserving_state();
            return ActionResult::None;
        }
        if let Some(preset) = action.strip_prefix("set_wallpaper:") {
            let resolved_preset = match preset {
                "default" | "sunset" => {
                    self.wallpaper_override = None;
                    self.desktop.gradient =
                        vec![Color::rgb(0x45, 0x1a, 0x03), Color::rgb(0x9a, 0x34, 0x12)];
                    "sunset"
                }
                "theme" => {
                    self.wallpaper_override = None;
                    self.desktop.gradient =
                        vec![opaque(self.theme.background), opaque(self.theme.surface)];
                    "theme"
                }
                "midnight" => {
                    let g = vec![Color::rgb(0x0f, 0x17, 0x2a), Color::rgb(0x1e, 0x29, 0x3b)];
                    self.wallpaper_override = Some(g.clone());
                    self.desktop.gradient = g;
                    "midnight"
                }
                "indigo" => {
                    let g = vec![Color::rgb(0x1e, 0x1b, 0x4b), Color::rgb(0x31, 0x2e, 0x81)];
                    self.wallpaper_override = Some(g.clone());
                    self.desktop.gradient = g;
                    "indigo"
                }
                "emerald" => {
                    let g = vec![Color::rgb(0x06, 0x4e, 0x3b), Color::rgb(0x0f, 0x76, 0x6e)];
                    self.wallpaper_override = Some(g.clone());
                    self.desktop.gradient = g;
                    "emerald"
                }
                "slate" => {
                    let g = vec![Color::rgb(0x18, 0x18, 0x1b), Color::rgb(0x3f, 0x3f, 0x46)];
                    self.wallpaper_override = Some(g.clone());
                    self.desktop.gradient = g;
                    "slate"
                }
                _ => return ActionResult::None,
            };
            self.active_wallpaper = resolved_preset.to_string();
            self.dirty.mark_all_dirty();
            return ActionResult::None;
        }
        if let Some(spec) = action.strip_prefix("set_shader:") {
            if let Ok(n) = spec.parse::<u32>() {
                self.shader_mode = n % 3;
                self.dirty.mark_all_dirty();
            }
            return ActionResult::None;
        }
        if let Some(spec) = action.strip_prefix("set_scm_debug:") {
            self.scm_debug = spec == "on";
            self.dirty.mark_all_dirty();
            return ActionResult::None;
        }
        if let Some(spec) = action.strip_prefix("set_cursor_size:") {
            if let Ok(px) = spec.parse::<i32>() {
                let sz = px.clamp(12, 36);
                let old_bounds = self.mouse.bounds();
                self.cursor_size_override = Some(sz);
                self.mouse.size = sz;
                self.dirty.mark_rect_dirty(old_bounds);
                self.dirty.mark_rect_dirty(self.mouse.bounds());
            }
            return ActionResult::None;
        }
        if let Some(spec) = action.strip_prefix("set_bar_position:") {
            let top = spec == "top";
            self.bar_top_override = Some(top);
            let mut bar_h = 44;
            if let Some(ref mut ab) = self.bar.app_bar {
                ab.position_top = top;
                bar_h = ab.rect.h;
            }
            self.layout_bars();
            if top {
                let usable_h = (self.height as i32 - bar_h).max(160);
                for w in &mut self.windows.windows {
                    if w.maximized {
                        w.rect = Rect::new(0, bar_h, self.width as i32, usable_h);
                        w.sync_skin_rect();
                        w.reflow_children();
                    } else if w.rect.y < bar_h {
                        w.rect.y = bar_h;
                    }
                }
            }
            self.dirty.mark_all_dirty();
            return ActionResult::None;
        }
        match action {
            "toggle_right_click" => {
                if let Some(ref mut m) = self.menu.right_click_menu {
                    m.visible = !m.visible;
                    self.dirty.mark_rect_dirty(m.rect);
                }
                ActionResult::None
            }
            "toggle_apps_menu" => {
                self.close_right_click_menu();
                self.close_power_menu();
                self.close_display_menu();
                self.layout_bars();
                if let Some(ref mut m) = self.menu.apps_menu {
                    m.visible = !m.visible;
                    self.dirty.mark_rect_dirty(m.rect);
                }
                ActionResult::None
            }
            "toggle_power_menu" => {
                self.close_right_click_menu();
                self.close_display_menu();
                self.layout_bars();
                if let Some(ref mut m) = self.menu.power_menu {
                    m.visible = !m.visible;
                    self.dirty.mark_rect_dirty(m.rect);
                }
                ActionResult::None
            }
            "toggle_display_menu" => {
                self.close_right_click_menu();
                self.close_apps_menu();
                self.close_power_menu();
                if let Some(ref mut m) = self.menu.display_menu {
                    m.visible = !m.visible;
                    self.dirty.mark_rect_dirty(m.rect);
                }
                ActionResult::None
            }
            other if other.starts_with("set_resolution:") => {
                let spec = &other["set_resolution:".len()..];
                if spec == "auto" {
                    self.auto_resolution = true;
                    ActionResult::SetResolution(0, 0)
                } else if let Some((ws, hs)) = spec.split_once('x') {
                    if let (Ok(w), Ok(h)) = (ws.parse::<i32>(), hs.parse::<i32>()) {
                        self.auto_resolution = false;
                        ActionResult::SetResolution(w, h)
                    } else {
                        ActionResult::None
                    }
                } else {
                    ActionResult::None
                }
            }
            "toggle_window_menu" => {
                let (mx, my) = (self.mouse.x, self.mouse.y);
                let (bar_h, app_bar_top) = self
                    .bar
                    .app_bar
                    .as_ref()
                    .map(|b| (b.rect.h, b.position_top))
                    .unwrap_or((44, false));
                let top_inset = if app_bar_top { bar_h } else { 0 };
                let bottom_inset = if app_bar_top { 0 } else { bar_h };
                let sw = self.width as i32;
                let sh = self.height as i32;
                if let Some(m) = self.menu.window_menus.first_mut() {
                    let old = m.rect;
                    m.visible = !m.visible;
                    if m.visible {
                        m.rect.x = mx.clamp(4, (sw - m.rect.w - 4).max(4));
                        m.rect.y = my.clamp(top_inset + 4, (sh - bottom_inset - m.rect.h - 4).max(top_inset + 4));
                    }
                    self.dirty.mark_moved(old, m.rect);
                }
                ActionResult::None
            }
            "toggle_notification" => {
                self.layout_bars();
                if let Some(m) = self.menu.notifications.first_mut() {
                    m.visible = !m.visible;
                    if m.visible {
                        m.remaining_secs = m.auto_hide_secs.max(NOTIFICATION_DURATION_SECS);
                        m.hovered = m.rect.contains(self.mouse.x, self.mouse.y);
                    } else {
                        m.remaining_secs = 0.0;
                        m.hovered = false;
                    }
                    self.dirty.mark_rect_dirty(m.rect);
                }
                ActionResult::None
            }
            "toggle_popup" => {
                self.layout_bars();
                if let Some(m) = self.menu.popups.first_mut() {
                    m.visible = !m.visible;
                    self.dirty.mark_rect_dirty(m.rect);
                }
                ActionResult::None
            }
            "toggle_floating" => {
                self.toggle_floating_bar();
                ActionResult::None
            }
            "toggle_wallpaper_grid" => {
                let next = !self.desktop.pattern_grid;
                self.desktop.pattern_grid = next;
                self.wallpaper_grid_override = Some(next);
                self.dirty.mark_all_dirty();
                ActionResult::None
            }
            "toggle_scm_debug" => {
                self.toggle_scm_debug();
                ActionResult::ToggleScmDebug
            }
            "cycle_shader" => {
                self.cycle_shader();
                ActionResult::CycleShader
            }
            "toggle_theme" => {
                self.toggle_theme();
                ActionResult::None
            }
            "set_theme_dark" => {
                self.set_theme("dark");
                ActionResult::None
            }
            "set_theme_light" => {
                self.set_theme("light");
                ActionResult::None
            }
            "close_menus" => {
                self.close_all_menus();
                ActionResult::None
            }
            "launch_firefox" => ActionResult::LaunchApp("firefox".to_string()),
            "launch_thunar" => ActionResult::LaunchApp("thunar".to_string()),
            "launch_geany" => ActionResult::LaunchApp("geany".to_string()),
            "launch_terminal" => ActionResult::LaunchApp("terminal".to_string()),
            "launch_htop" => ActionResult::LaunchApp("htop".to_string()),
            "launch_calculator" => ActionResult::LaunchApp("calculator".to_string()),
            "launch_ristretto" => ActionResult::LaunchApp("ristretto".to_string()),
            "launch_paint" => ActionResult::LaunchApp("paint".to_string()),
            "power_off" => ActionResult::PowerOff,
            "restart" => ActionResult::Restart,
            "quit" => ActionResult::Quit,
            "" => ActionResult::None,
            other => {
                if let Some(app_id) = other.strip_prefix("launch_") {
                    ActionResult::LaunchApp(app_id.to_string())
                } else {
                    ActionResult::Custom(other.to_string())
                }
            }
        }
    }
}

fn hit_test_elements(
    elements: &[ElementWidget],
    ox: i32,
    oy: i32,
    px: i32,
    py: i32,
    event: ElementEventKind,
) -> Option<String> {
    for el in elements {
        if let Some(action) = el.hit_action(ox, oy, px, py, event) {
            return Some(action);
        }
    }
    None
}

fn hit_test_buttons(buttons: &[ButtonItem], ox: i32, oy: i32, px: i32, py: i32) -> Option<String> {
    for b in buttons {
        let r = Rect::new(ox + b.rect.x, oy + b.rect.y, b.rect.w, b.rect.h);
        if r.contains(px, py) {
            return Some(b.action.clone());
        }
    }
    None
}

fn hit_test_menu_opt(menu: &Option<MenuPanel>, px: i32, py: i32) -> Option<String> {
    menu.as_ref().and_then(|m| hit_test_menu(m, px, py))
}

fn hit_test_menu(m: &MenuPanel, px: i32, py: i32) -> Option<String> {
    if !m.visible || !m.rect.contains(px, py) {
        return None;
    }
    for (i, item) in m.items.iter().enumerate() {
        if m.item_rect(i).contains(px, py) {
            return Some(item.action.clone());
        }
    }
    if let Some(act) = hit_test_elements(
        &m.elements,
        m.rect.x,
        m.rect.y,
        px,
        py,
        ElementEventKind::OnClick,
    ) {
        return Some(act);
    }
    hit_test_buttons(&m.buttons, m.rect.x, m.rect.y, px, py)
}

fn resolve_asset_path(src: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let p = PathBuf::from(src);
    if p.is_absolute() && p.exists() {
        return Some(p);
    }
    if let Some(base) = base_dir {
        let cand = base.join(src);
        if cand.exists() {
            return Some(cand);
        }
    }
    if p.exists() {
        return Some(p);
    }
    let sys = Path::new("/etc/xiaraui").join(src);
    if sys.exists() {
        return Some(sys);
    }
    None
}

fn resolve_resizable(mode: ResizeMode, dev_prop: Option<bool>, has_explicit_size: bool) -> bool {
    match mode {
        ResizeMode::Fixed => false,
        ResizeMode::Resizable => dev_prop.unwrap_or(true),
        ResizeMode::DevDecide => dev_prop.unwrap_or(has_explicit_size),
    }
}

fn detect_border_color(data: &UiElementBinary, overrides: &ThemeColors) -> Option<Color> {
    let w = data.width as usize;
    let h = data.height as usize;
    if w < 3 || h < 3 {
        return None;
    }
    let sample = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        let raw = Color::rgb(data.pixels[i], data.pixels[i + 1], data.pixels[i + 2]);
        overrides.remap_placeholder(raw)
    };
    let edge = sample(w / 2, 0);
    let center = sample(w / 2, h / 2);
    if !edge.same_rgb(center) {
        Some(edge)
    } else {
        None
    }
}

fn cursor_for_edges(edges: ResizeEdges) -> CursorKind {
    if (edges.left && edges.top) || (edges.right && edges.bottom) {
        CursorKind::Diagonal
    } else if (edges.right && edges.top) || (edges.left && edges.bottom) {
        CursorKind::Diagonal2
    } else if edges.left || edges.right {
        CursorKind::Horizontal
    } else if edges.top || edges.bottom {
        CursorKind::Vertical
    } else {
        CursorKind::Default
    }
}

fn element_is_clickable(el: &ElementWidget) -> bool {
    el.on_click.is_some()
        || el
            .data
            .functions
            .iter()
            .any(|f| f.event == ElementEventKind::OnClick && !f.action.is_empty())
}

fn parse_element(
    node: &UiNode,
    base_dir: Option<&Path>,
    theme: &ThemeColors,
    sizes: &SizeVars,
) -> Option<ElementWidget> {
    let src = node.prop_str("src")?;
    let path = match resolve_asset_path(src, base_dir) {
        Some(p) => p,
        None => {
            eprintln!("[xiara-render] warning: element file not found: {src}");
            return None;
        }
    };
    let data = match UiElementBinary::load_file(&path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!(
                "[xiara-render] warning: failed to load element {}: {e}",
                path.display()
            );
            return None;
        }
    };
    let mut color_overrides = theme.clone();
    let has_explicit_accent_border = node.props.contains_key("accent_border");
    for key in [
        "accent",
        "accent_border",
        "on_accent",
        "background",
        "surface",
        "titlebar",
        "border",
        "text",
    ] {
        if let Some(c) = node.prop_color_themed(key, theme) {
            color_overrides.set_var(key, c);
        }
    }
    if node.props.contains_key("accent") && !has_explicit_accent_border {
        color_overrides.accent_border = ThemeColors::darken(color_overrides.accent, 0.66);
    }

    let req_w = node.prop_i32_sized("w", sizes);
    let req_h = node.prop_i32_sized("h", sizes);
    let allow_size = resolve_resizable(
        data.resize_mode,
        node.prop_bool("resizable"),
        req_w.is_some() || req_h.is_some(),
    );
    let x = node.prop_i32_sized("x", sizes).unwrap_or(0);
    let y = node.prop_i32_sized("y", sizes).unwrap_or(0);
    let w = if allow_size {
        req_w.unwrap_or(data.width as i32)
    } else {
        data.width as i32
    };
    let h = if allow_size {
        req_h.unwrap_or(data.height as i32)
    } else {
        data.height as i32
    };
    let radius = node
        .prop_i32_sized("radius", sizes)
        .unwrap_or(data.corner_radius as i32)
        .max(0);
    let label = node
        .label
        .clone()
        .or_else(|| node.prop_str("text").map(ToString::to_string));
    let editable = data.name == "input_box"
        || node.prop_bool("editable") == Some(true)
        || node.prop_bool("input") == Some(true);
    let resizable = allow_size;
    let placeholder = if editable {
        label.clone().unwrap_or_default()
    } else {
        String::new()
    };
    let text_color = node
        .prop_color_themed("text_color", &color_overrides)
        .unwrap_or(color_overrides.text);
    let text_scale = node.prop_i32("text_scale").unwrap_or(1).max(1) as usize;
    let on_click = node
        .prop_str("on_click")
        .or_else(|| node.prop_str("action"))
        .map(ToString::to_string);
    let on_right_click = node.prop_str("on_right_click").map(ToString::to_string);
    let on_hover = node.prop_str("on_hover").map(ToString::to_string);
    let border_color = detect_border_color(&data, &color_overrides);
    let rect = Rect::new(x, y, w, h);

    Some(ElementWidget {
        id: node.prop_str("id").unwrap_or(&data.name).to_string(),
        rect,
        orig_rect: rect,
        responsive: node.prop_bool("responsive").unwrap_or(true),
        radius,
        resizable,
        is_window_skin: false,
        editable,
        placeholder,
        has_user_text: false,
        data,
        label,
        text_color,
        text_scale,
        on_click,
        on_right_click,
        on_hover,
        color_overrides,
        border_color,
        tint: node.prop_color_themed("tint", theme),
        alpha: node.prop_alpha("alpha").unwrap_or(255),
        hovered: false,
        pressed: false,
    })
}

fn parse_icon(node: &UiNode, base_dir: Option<&Path>, theme: &ThemeColors) -> Option<IconWidget> {
    let src = node.prop_str("src")?;
    let path = match resolve_asset_path(src, base_dir) {
        Some(p) => p,
        None => {
            eprintln!("[xiara-render] warning: icon file not found: {src}");
            return None;
        }
    };
    let data = match UiIconBinary::load_file(&path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!(
                "[xiara-render] warning: failed to load icon {}: {e}",
                path.display()
            );
            return None;
        }
    };
    let x = node.prop_i32("x").unwrap_or(0);
    let y = node.prop_i32("y").unwrap_or(0);
    Some(IconWidget {
        x,
        y,
        orig_x: x,
        orig_y: y,
        responsive: node.prop_bool("responsive").unwrap_or(true),
        scale: node.prop_i32("scale").unwrap_or(1).max(1) as usize,
        data,
        tint: node.prop_color_themed("tint", theme),
        alpha: node.prop_alpha("alpha").unwrap_or(255),
    })
}

fn parse_text(node: &UiNode, theme: &ThemeColors) -> TextItem {
    let x = node.prop_i32("x").unwrap_or(0);
    let y = node.prop_i32("y").unwrap_or(0);
    TextItem {
        x,
        y,
        orig_x: x,
        orig_y: y,
        responsive: node.prop_bool("responsive").unwrap_or(true),
        text: node.label.clone().unwrap_or_default(),
        color: node.prop_color_themed("color", theme).unwrap_or(theme.text),
        alpha: node.prop_alpha("alpha").unwrap_or(255),
        scale: node.prop_i32("scale").unwrap_or(1).max(1) as usize,
    }
}

fn parse_button(node: &UiNode, theme: &ThemeColors, sizes: &SizeVars) -> ButtonItem {
    let color = node.prop_color_themed("color", theme).unwrap_or(theme.accent);
    let hover_color = node.prop_color_themed("hover", theme).unwrap_or_else(|| {
        if color.same_rgb(theme.accent) {
            ThemeColors::lighten(theme.accent, 0.18)
        } else {
            color
        }
    });
    let rect = Rect::new(
        node.prop_i32_sized("x", sizes).unwrap_or(0),
        node.prop_i32_sized("y", sizes).unwrap_or(0),
        node.prop_i32_sized("w", sizes).unwrap_or(96),
        node.prop_i32_sized("h", sizes).unwrap_or(30),
    );
    ButtonItem {
        label: node.label.clone().unwrap_or_default(),
        icon: node.prop_str("icon").map(ToString::to_string),
        tooltip: node
            .prop_str("tooltip")
            .or_else(|| node.prop_str("title"))
            .map(ToString::to_string),
        rect,
        orig_rect: rect,
        responsive: node.prop_bool("responsive").unwrap_or(true),
        radius: node.prop_i32_sized("radius", sizes).unwrap_or(8),
        color,
        hover_color,
        text_color: node
            .prop_color_themed("text_color", theme)
            .unwrap_or(theme.text),
        alpha: node.prop_alpha("alpha").unwrap_or(255),
        action: node.prop_str("action").unwrap_or("").to_string(),
        hovered: false,
        pressed: false,
        active: false,
        app_indicator: AppIndicator::None,
    }
}

fn parse_panel(
    node: &UiNode,
    base_dir: Option<&Path>,
    theme: &ThemeColors,
    sizes: &SizeVars,
) -> PanelItem {
    let mut texts = Vec::new();
    let mut buttons = Vec::new();
    let mut elements = Vec::new();
    let mut icons = Vec::new();
    for ch in &node.children {
        match ch.kind {
            NodeKind::Text => texts.push(parse_text(ch, theme)),
            NodeKind::Button => buttons.push(parse_button(ch, theme, sizes)),
            NodeKind::Element => {
                if let Some(el) = parse_element(ch, base_dir, theme, sizes) {
                    elements.push(el);
                }
            }
            NodeKind::Icon => {
                if let Some(ic) = parse_icon(ch, base_dir, theme) {
                    icons.push(ic);
                }
            }
            _ => {}
        }
    }
    let rect = Rect::new(
        node.prop_i32_sized("x", sizes).unwrap_or(0),
        node.prop_i32_sized("y", sizes).unwrap_or(0),
        node.prop_i32_sized("w", sizes).unwrap_or(200),
        node.prop_i32_sized("h", sizes).unwrap_or(100),
    );
    PanelItem {
        id: node.prop_str("id").unwrap_or("").to_string(),
        tab_group: node.prop_str("group").map(ToString::to_string),
        visible: node.prop_bool("visible").unwrap_or(true),
        rect,
        orig_rect: rect,
        responsive: node.prop_bool("responsive").unwrap_or(true),
        radius: node.prop_i32_sized("radius", sizes).unwrap_or(8),
        color: node
            .prop_color_themed("color", theme)
            .unwrap_or(theme.background),
        border: node.prop_color_themed("border", theme),
        alpha: node.prop_alpha("alpha").unwrap_or(255),
        texts,
        buttons,
        elements,
        icons,
    }
}

fn parse_bar(
    node: &UiNode,
    screen_w: usize,
    screen_h: usize,
    base_dir: Option<&Path>,
    theme: &ThemeColors,
    sizes: &SizeVars,
) -> BarPanel {
    let is_floating = node.prop_str("kind") == Some("floating");
    let position_top = node.prop_str("position") == Some("top");
    let h = node.prop_i32_sized("height", sizes).unwrap_or(44);
    let w = if is_floating {
        node.prop_i32_sized("width", sizes).unwrap_or(500)
    } else {
        screen_w as i32
    };
    let y = if position_top {
        if is_floating { 12 } else { 0 }
    } else {
        (screen_h as i32) - h
    };

    let mut texts = Vec::new();
    let mut buttons = Vec::new();
    let mut elements = Vec::new();
    let mut icons = Vec::new();
    let mut clock_right_margin = None;
    let mut clock_y = 14;
    let mut clock_color = theme.muted;

    for ch in &node.children {
        match ch.kind {
            NodeKind::Text => texts.push(parse_text(ch, theme)),
            NodeKind::Button => buttons.push(parse_button(ch, theme, sizes)),
            NodeKind::Element => {
                if let Some(el) = parse_element(ch, base_dir, theme, sizes) {
                    elements.push(el);
                }
            }
            NodeKind::Icon => {
                if let Some(ic) = parse_icon(ch, base_dir, theme) {
                    icons.push(ic);
                }
            }
            NodeKind::Clock => {
                clock_right_margin = Some(ch.prop_i32("x").unwrap_or(16));
                clock_y = ch.prop_i32("y").unwrap_or(14);
                clock_color = ch.prop_color_themed("color", theme).unwrap_or(clock_color);
            }
            _ => {}
        }
    }

    BarPanel {
        id: node.prop_str("id").unwrap_or("bar").to_string(),
        is_floating,
        position_top,
        rect: Rect::new(0, y, w, h),
        radius: node.prop_i32("radius").unwrap_or(0),
        color: node
            .prop_color_themed("color", theme)
            .unwrap_or(theme.titlebar),
        border: node.prop_color_themed("border", theme),
        alpha: node.prop_alpha("alpha").unwrap_or(255),
        visible: node.prop_bool("visible").unwrap_or(!is_floating),
        texts,
        buttons,
        elements,
        icons,
        clock_right_margin,
        clock_y,
        clock_color,
        clock_text: "12:00:00".to_string(),
    }
}

fn load_window_skin_by_src(
    src: &str,
    id: &str,
    rect: Rect,
    radius: i32,
    base_dir: Option<&Path>,
    theme: &ThemeColors,
) -> Option<ElementWidget> {
    let path = resolve_asset_path(src, base_dir)?;
    let data = UiElementBinary::load_file(&path).ok()?;
    let border_color = detect_border_color(&data, theme);
    let skin_rect = Rect::new(0, 0, rect.w, rect.h);
    Some(ElementWidget {
        id: format!("{id}_skin"),
        rect: skin_rect,
        orig_rect: skin_rect,
        responsive: true,
        radius,
        resizable: true,
        is_window_skin: true,
        editable: false,
        placeholder: String::new(),
        has_user_text: false,
        data,
        label: None,
        text_color: theme.text,
        text_scale: 1,
        on_click: None,
        on_right_click: None,
        on_hover: None,
        color_overrides: theme.clone(),
        border_color,
        tint: None,
        alpha: 255,
        hovered: false,
        pressed: false,
    })
}

fn load_window_skin(
    node: &UiNode,
    rect: Rect,
    radius: i32,
    base_dir: Option<&Path>,
    theme: &ThemeColors,
) -> Option<ElementWidget> {
    let src = node
        .prop_str("element")
        .unwrap_or("assets/window.xiarauielement");
    let id = node.prop_str("id").unwrap_or("window");
    load_window_skin_by_src(src, id, rect, radius, base_dir, theme)
}

pub fn infer_window_icon(id: &str, title: &str) -> String {
    let hay = format!("{id} {title}").to_lowercase();
    if hay.contains("welcome") {
        "welcome".to_string()
    } else if hay.contains("gallery") {
        "gallery".to_string()
    } else if hay.contains("renderer") || hay.contains("architecture") || hay == "info" {
        "info".to_string()
    } else if hay.contains("firefox") || hay.contains("browser") {
        "firefox".to_string()
    } else if hay.contains("code - oss") || hay.contains("code-oss") || hay.contains("vscode") {
        "code".to_string()
    } else if hay.contains("thunar") || hay.contains("file manager") {
        "thunar".to_string()
    } else if hay.contains("geany") {
        "geany".to_string()
    } else if hay.contains("htop") || hay.contains("system monitor") {
        "htop".to_string()
    } else if hay.contains("terminal") || hay.contains("foot") {
        "terminal".to_string()
    } else if hay.contains("galculator") || hay.contains("calculator") {
        "calculator".to_string()
    } else if hay.contains("ristretto") || hay.contains("image viewer") {
        "ristretto".to_string()
    } else if hay.contains("xiarapaint") || hay.contains("paint") {
        "paint".to_string()
    } else if hay.contains("settings") {
        "settings".to_string()
    } else {
        "app".to_string()
    }
}

fn parse_window(
    node: &UiNode,
    base_dir: Option<&Path>,
    theme: &ThemeColors,
    sizes: &SizeVars,
) -> WindowItem {
    let mut panels = Vec::new();
    let mut texts = Vec::new();
    let mut buttons = Vec::new();
    let mut elements = Vec::new();
    let mut icons = Vec::new();
    for ch in &node.children {
        match ch.kind {
            NodeKind::Panel => panels.push(parse_panel(ch, base_dir, theme, sizes)),
            NodeKind::Text => texts.push(parse_text(ch, theme)),
            NodeKind::Button => buttons.push(parse_button(ch, theme, sizes)),
            NodeKind::Element => {
                if let Some(el) = parse_element(ch, base_dir, theme, sizes) {
                    elements.push(el);
                }
            }
            NodeKind::Icon => {
                if let Some(ic) = parse_icon(ch, base_dir, theme) {
                    icons.push(ic);
                }
            }
            _ => {}
        }
    }
    let rect = Rect::new(
        node.prop_i32_sized("x", sizes).unwrap_or(100),
        node.prop_i32_sized("y", sizes).unwrap_or(80),
        node.prop_i32_sized("w", sizes).unwrap_or(460),
        node.prop_i32_sized("h", sizes).unwrap_or(280),
    );
    let radius = node.prop_i32_sized("radius", sizes).unwrap_or(15);
    let alpha = node.prop_alpha("alpha").unwrap_or(255);
    let mut skin = load_window_skin(node, rect, radius, base_dir, theme);
    if let Some(ref mut s) = skin {
        s.alpha = alpha;
    }
    let resizable = node.prop_bool("resizable").unwrap_or_else(|| {
        skin.as_ref()
            .map(|s| s.data.resize_mode != ResizeMode::Fixed)
            .unwrap_or(true)
    });
    let id = node.prop_str("id").unwrap_or("window").to_string();
    let title = node.prop_str("title").unwrap_or("XiaraOS Window").to_string();
    let icon = node
        .prop_str("icon")
        .map(|s| s.to_string())
        .or_else(|| Some(infer_window_icon(&id, &title)));

    WindowItem {
        id,
        title,
        icon,
        rect,
        orig_size: (rect.w, rect.h),
        z: node.prop_i32("z").unwrap_or(0),
        radius,
        resizable,
        open: node.prop_bool("open").unwrap_or(true),
        minimized: false,
        maximized: false,
        restore_rect: None,
        hovered_ctrl: None,
        client_id: None,
        skin,
        color: node
            .prop_color_themed("color", theme)
            .unwrap_or(theme.surface),
        border: node.prop_color_themed("border", theme),
        title_color: node
            .prop_color_themed("title_color", theme)
            .unwrap_or(theme.titlebar),
        text_color: node
            .prop_color_themed("text_color", theme)
            .unwrap_or(theme.text),
        alpha,
        titlebar_height: 34,
        panels,
        texts,
        buttons,
        elements,
        icons,
    }
}

fn parse_menu(
    node: &UiNode,
    base_dir: Option<&Path>,
    theme: &ThemeColors,
    sizes: &SizeVars,
) -> MenuPanel {
    let mut items = Vec::new();
    let mut texts = Vec::new();
    let mut buttons = Vec::new();
    let mut elements = Vec::new();
    let mut icons = Vec::new();
    for ch in &node.children {
        match ch.kind {
            NodeKind::Item => items.push(MenuItemEntry {
                label: ch.label.clone().unwrap_or_default(),
                action: ch.prop_str("action").unwrap_or("").to_string(),
                icon: ch.prop_str("icon").map(|s| s.to_string()),
                hovered: false,
                active: false,
            }),
            NodeKind::Text => texts.push(parse_text(ch, theme)),
            NodeKind::Button => buttons.push(parse_button(ch, theme, sizes)),
            NodeKind::Element => {
                if let Some(el) = parse_element(ch, base_dir, theme, sizes) {
                    elements.push(el);
                }
            }
            NodeKind::Icon => {
                if let Some(ic) = parse_icon(ch, base_dir, theme) {
                    icons.push(ic);
                }
            }
            _ => {}
        }
    }
    let sep_extra = if items
        .iter()
        .position(|it| it.action == "toggle_power_menu")
        .is_some_and(|i| i > 0)
    {
        10
    } else {
        0
    };
    let default_h = if !items.is_empty() {
        16 + (items.len() as i32) * 30 + sep_extra
    } else {
        92
    };
    MenuPanel {
        id: node.prop_str("id").unwrap_or("menu").to_string(),
        rect: Rect::new(
            node.prop_i32_sized("x", sizes).unwrap_or(100),
            node.prop_i32_sized("y", sizes).unwrap_or(100),
            node.prop_i32_sized("w", sizes).unwrap_or(210),
            node.prop_i32_sized("h", sizes).unwrap_or(default_h),
        ),
        radius: node.prop_i32_sized("radius", sizes).unwrap_or(10),
        color: node
            .prop_color_themed("color", theme)
            .unwrap_or(theme.surface),
        border: node.prop_color_themed("border", theme),
        text_color: node
            .prop_color_themed("text_color", theme)
            .unwrap_or(theme.text),
        alpha: node.prop_alpha("alpha").unwrap_or(255),
        visible: node.prop_bool("visible").unwrap_or(false),
        auto_hide_secs: 0.0,
        remaining_secs: 0.0,
        hovered: false,
        items,
        texts,
        buttons,
        elements,
        icons,
    }
}

pub fn measure_text(s: &str, scale: usize) -> i32 {
    font::text_width(s, scale)
}
