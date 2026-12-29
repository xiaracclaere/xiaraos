# XiaraUI Files & Binary Assets

This directory contains the declarative `.xiaraui` interface files and compiled binary UI assets loaded by `xiaraui` (with live hot-reload).

## Files

- `theme.xiaraui` — Dark (gray) and Light (white) theme presets and color variables.
- `desktop.xiaraui` — Desktop wallpaper gradient and cursor settings.
- `bar.xiaraui` — Floating bar and bottom App Bar (Apps menu, toggles, Theme/Shader/SCM buttons, Power menu, clock).
- `demo.xiaraui` — Built-in windows (`Welcome to XiaraOS`, `UI Elements Gallery`, `Renderer Architecture`), Apps menu, Power menu, right-click menu, notifications, and popups.
- `settings.xiaraui` — Native XiaraOS Settings app with tabbed panels (**Appearance**, **Display**, **Desktop & Bar**, **Renderer**, **System**).
- `assets/` — Binary `.xiarauielement` (`XUE1`) and `.xiarauiicon` (`XUI1`) assets.

## Design Rules

- All UI surfaces are **100% opaque by default** (`alpha = 255`); every UI element supports optional `alpha` (`0..=255`, `0.0..=1.0`, or `%`) and `#RRGGBBAA` hex colors.
- Placeholder colors (`#5500ff` accent, `#3901a8` accent border, `#0f172a` background, `#1e1e2e` surface, `#232326` titlebar, `#334155` border, `#f8fafc` text) are remapped dynamically to the active theme.
- Actions set to `dev_decide` in `.xiarauielement` files are bound by the app developer in `.xiaraui` / Rust code.
