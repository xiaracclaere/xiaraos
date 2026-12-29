# Changelog

All notable changes to **XiaraOS** and **XiaraUI** are documented in this file.

## [v0.3-beta] — XiaraOS Beta v0.3 (2026-12-29)

### Added
- **Per-element `alpha` & `#RRGGBBAA` support**: Every UI element (`window`, `panel`, `bar`, `menu`, `button`, `element`, `icon`, `text`) and Vulkan rounded-corner border supports `alpha` (`0..=255`, `0.0..=1.0`, or `%`) and `#RRGGBBAA` colors. All built-in UI elements remain 100% opaque (`alpha = 255`) by default.
- **Live accent highlighting & App Bar indicators**: Active Settings options and tabs highlight with the live accent color. Open App Bar apps show a rounded white square (`0.3` opacity) with an accent **dot** when visible and unfocused, or an accent **line** when focused (and square only when minimized).
- **5-second auto-hiding notifications**: Notifications display a thin top accent progress bar counting down `5s`. Hovering hides the progress bar and resets the timer; unhovering restarts the countdown.
- **Apps menu separator**: Added a horizontal divider separating app entries from **Power Options...**.
- **Changelog**: Added `CHANGELOG.md` to track release history.

### Changed
- **Default background gradient**: Changed default desktop wallpaper gradient to **Sunset** (`#451a03 → #9a3412`). Renamed the theme-following wallpaper button to **Theme**.
- **Simplified theme controls**: Renamed **"Dark (Gray)"** / **"Light (White)"** to **"Dark"** / **"Light"** and removed redundant **Toggle** buttons from Settings and the right-click menu.
- **Apps menu behavior**: Repeat-clicking the **Apps** button now hides `apps_menu` (and `power_menu`). Removed active app accents from Apps menu entries.
- **Repository contents**: Excluded `xiara-paint` (`xiara-paint`, `tools/xiara-paint/`) from the GitHub repository.

### Fixed
- **Cursor size scaling**: Normalized all 9 SDF cursor shapes to a 20px reference design so Small/Medium/Large cursor sizes scale uniformly across `Default`, `Text_Select`, `Click`, `Diagonal`, `Diagonal_2`, `Horizontal`, `Vertical`, `Loading`, and `Loading_Bg`.

### Verification
- `make test`: **39/39 unit tests passed** (`xiara-lang`: 9, `xiara-render`: 28, `xiara-vulkan`: 2).
- `make initramfs qemu-test`: passed cleanly.

---

## [v0.2-beta] — XiaraOS Beta v0.2 (2026-12-28)

### Added
- **Pacman & Flatpak + persistent storage**: Bundled `pacman`, `flatpak`, and Arch keyring support with an 8 GiB persistent ext4 disk (`xiara-data.ext4` + writable `overlayfs` for `/usr`, `/lib64`, `/etc`, and `/var`). Installed `.desktop` apps are automatically discovered and synced into both the Apps menu and App Bar.
- **Native XiaraOS Settings app (`ui/settings.xiaraui`)**: Written purely in XiaraLang with tabbed panels (**Appearance**, **Display**, **Desktop & Bar**, **Renderer**, **System**), theme switching, accent colors, wallpaper gradients & grid overlay, cursor sizing, top/bottom App Bar positioning, shader modes, SCM debug, and power controls.
- **Auto & standard display resolutions**: DRM master-FD auto-resolution tracking live QEMU window/screen resizes (`-device virtio-gpu-pci,edid=on -display gtk,zoom-to-fit=on`) plus standard 16:9, 16:10, and 4:3 resolutions.
- **Global No-CSD enforcement**: Upgraded to `xdg-shell` v5 (`wm_capabilities = 0`), server-side `xdg-decoration-v1`, extended `libxiara_nocsd.so` (GTK3/GTK4, libadwaita, libdecor), and GTK/VS Code/Electron Wayland configs so external apps only use XiaraOS window controls.
- **UI & graphics polish**:
  - Smooth anti-aliased SDF vector icons across menus, App Bar, and window titlebars (top-left).
  - 15px SDF window border radius.
  - 9 smooth SDF cursors (`Default`, `Text_Select`, `Click`, `Diagonal`, `Diagonal_2`, `Horizontal`, `Vertical`, `Loading`, `Loading_Bg`).
  - Global `sizes` variables in XiaraLang.
  - Only windows (8-direction) and editable text areas (resize grip) are drag-resizable.
  - Streamlined App Bar with icon buttons for all built-in and discovered apps plus hover name tooltips.
  - Click-toggle inline Power submenu inside the Apps menu.
  - Dynamic `accent_hover` color derivation (replacing hardcoded violet hover).
  - Dynamic overlay re-centering for notifications and pop-ups across resolution and bar-position changes.
  - Full hover and pressed states on buttons, clickable `.xiarauielement` controls, and renewed menus.
  - Clean startup desktop (no auto-opened windows).

### Verification
- **31/31 unit tests passing** (`xiara-lang`: 8, `xiara-render`: 21, `xiara-vulkan`: 2).
- Headless QEMU smoke test passing.

---

## [v0.1-beta] — XiaraOS Beta v0.1 (2026-12-27)

### Added
- Initial open-source public beta release of **XiaraOS** and **XiaraUI** under the MIT License.
- **Custom Linux 6.12 LTS kernel** with VirtIO GPU/input/block/net, `USER_NS`, `OVERLAY_FS`, and `UNIX98_PTYS`.
- **Rust PID 1 (`xiara-init`)** with `overlayfs` + `switch_root` onto `tmpfs`, `seatd`, and real ACPI poweroff/reboot.
- **XiaraUI engine & compositor**: `LLR` + `SCM` `32×32` dirty tiles, Vulkan compute shader rounded corners, `wlroots-0.20` C bridge with virtual `evdev` keyboard on `seat0`, and Wayland `xdg-shell` app embedding.
- **No client-side window controls** via `libxiara_nocsd.so` (GTK3) and Foot/Firefox configs.
- **Bundled apps (`xiara-apps.ext4`)**: Firefox, Thunar, Geany, Foot Terminal (`bash` + coreutils), `htop`, Galculator, and Ristretto.
