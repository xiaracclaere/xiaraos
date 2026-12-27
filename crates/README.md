# XiaraUI & XiaraOS Crates

All runtime code for **XiaraOS** and **XiaraUI** is written in Rust (plus a thin C bridge for `wlroots-0.20` and GLSL compute shaders).

| Crate | Purpose |
| --- | --- |
| `xiara-lang` | Parser for `.xiaraui` files, `ThemeColors` (`dark` / `light` presets & placeholder remapping), binary `XUE1` (`.xiarauielement`) and `XUI1` (`.xiarauiicon`) codecs with `ResizeMode`, and `mkassets` generator. |
| `xiara-render` | Core **LLR** (front-to-back 5-layer renderer) + **SCM** (`32×32` dirty-tile grid), `fontdue` text rendering, SDF shapes & cursor, 9-slice element scaling, responsive layout reflow, 8-direction window resize with min-size protection, live element resize grips, input box focus/editing, and Apps/Power menus. |
| `xiara-vulkan` | `ash` Vulkan compute pipeline compiling `shaders/style.comp` via `glslc`, uploading only SCM-dirty rects for anti-aliased SDF rounded corners, curved borders, and shader modes. |
| `xiara-display` | Thin `wlroots-0.20` C bridge (`csrc/wlr_bridge.{h,c}`) exposing nested Wayland, DRM, headless, direct Linux `evdev` input (with virtual `wlr_keyboard`), and a full Wayland `xdg-shell` compositor for embedded apps. |
| `xiara-compositor` | Main `xiaraui` binary combining all layers, `.xiaraui` hot-reload, `dev_decide` custom handler registry, keyboard shortcuts (`F10` theme, `F11` shader, `F12` SCM debug, `Ctrl+Q` quit), and isolated Wayland app launchers. |
| `xiara-init` | Minimal Rust PID 1 init for XiaraOS: mounts virtual filesystems (`proc`, `sys`, `dev`, `devpts`, `dev/shm`, `run`, `tmp`), mounts `xiara-apps.ext4` via `overlayfs` + `switch_root`, starts `seatd`, runs `/bin/xiaraui`, and executes real ACPI poweroff/reboot. |
