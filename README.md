# XiaraOS — Beta v0.3

**XiaraOS** is an open-source, custom Linux-kernel-based operating system (not a distro) powered by **XiaraUI** — a pure-Rust pixel rendering engine using **Layer-by-Layer Rendering (LLR)** and the **Screen Cleaning Method (SCM)**, **Vulkan** compute shaders for styling and rounded corners, and **wlroots** for display output and Wayland `xdg-shell` app embedding.

Both **XiaraOS** and **XiaraUI** live in this repository.

## What's Included in Beta v0.3

- **New in Beta v0.3**:
  - **Per-Element Alpha & `#RRGGBBAA` Support**: Every UI element (`window`, `panel`, `bar`, `menu`, `button`, `element`, `icon`, `text`) and Vulkan rounded-corner border supports `alpha` (`0..=255`, `0.0..=1.0`, or `%`) and `#RRGGBBAA` colors, defaulting to 100% opaque (`alpha = 255`).
  - **Active Accents & App Bar Indicators**: Active Settings options/tabs highlight with the live accent color; open App Bar apps show a rounded white square (`0.3` opacity) with an accent **dot** when visible and unfocused, or an accent **line** when focused.
  - **Sunset Default Background & Simplified Theme Options**: Default desktop wallpaper gradient is now **Sunset** (`#451a03 → #9a3412`), with clean **Dark** and **Light** theme buttons.
  - **5-Second Auto-Hiding Notifications**: Notifications show a thin top accent progress bar counting down `5s`; hovering hides the bar and resets the timer, and unhovering restarts it.
  - **Apps Menu & Cursor Scaling Polish**: Repeat-clicking the **Apps** button closes the menu, a horizontal divider separates Apps from **Power Options...**, active app accents are removed from the Apps menu, and all 9 SDF cursor shapes scale uniformly with cursor size.

- **Custom Linux 6.12 LTS Kernel** (`os/kernel/xiara_x86_64.config`) with `CONFIG_USER_NS`, `CONFIG_OVERLAY_FS`, `CONFIG_VIRTIO_GPU`, `CONFIG_VIRTIO_BLK`, `CONFIG_VIRTIO_NET`, `CONFIG_VIRTIO_INPUT`, and `CONFIG_UNIX98_PTYS`.
- **PID 1 Init (`crates/xiara-init`)** in Rust: mounts `/proc`, `/sys`, `/dev`, `/dev/pts`, `/dev/shm`, `/run`, `/tmp`, merges bundled apps via `overlayfs`, persists packages/data on an 8 GiB `xiara-data.ext4` disk, starts `seatd`, launches `/bin/xiaraui`, and performs real ACPI poweroff/reboot.
- **Pacman & Flatpak Persistence**: Bundled `pacman`, `flatpak`, and Arch keyring support with persistent `/usr`, `/lib64`, `/etc`, and `/var` overlays plus automatic `.desktop` app discovery synced into both the Apps Menu and App Bar.
- **Native XiaraOS Settings App** (`ui/settings.xiaraui`): Written purely in XiaraLang with tabbed panels (**Appearance**, **Display**, **Desktop & Bar**, **Renderer**, **System**), dynamic `accent_hover`, wallpaper presets, cursor sizing, and top/bottom App Bar positioning.
- **Auto & Standard Display Resolutions**: DRM master-FD auto-resolution matching live QEMU window/screen resizes (`-device virtio-gpu-pci,edid=on -display gtk,zoom-to-fit=on`) plus standard 16:9, 16:10, and 4:3 modes.
- **Global No-CSD Enforcement**: `xdg-shell` v5 (`wm_capabilities = 0`), `xdg-decoration-v1` server-side mode, extended `libxiara_nocsd.so` (`os/nocsd/xiara_nocsd.c` for GTK3/GTK4, libadwaita, and libdecor), and GTK/VS Code/Electron Wayland configs so external apps only use XiaraOS window controls.
- **XiaraUI Engine & Graphics Polish** (`crates/README.md`):
  - **LLR** front-to-back layer order: `Mouse → Menu → Bar → Windows → Desktop`
  - **SCM** `32×32` dirty-tile tracking to skip unchanged pixels
  - **Vulkan** compute shader (`shaders/style.comp`) for anti-aliased SDF rounded corners, borders, and shader modes
  - Smooth anti-aliased SDF vector icons, 15px SDF window border radius with top-left app icons, and 9 smooth SDF cursors (`Default`, `Text_Select`, `Click`, `Diagonal`, `Diagonal_2`, `Horizontal`, `Vertical`, `Loading`, `Loading_Bg`)
  - **`.xiaraui` Language & Binary Assets** (`ui/README.md`): global `sizes` variables, dark (gray) & light (white) themes, dynamic `accent_hover`, tabbed panels, resizable windows (8 directions with min sizes) and editable text areas (with resize grip), streamlined App Bar with hover name tooltips, click-toggle inline Power submenu, hover/pressed button & element states, dynamic overlay re-centering, and clean desktop startup (no auto-opened windows)
- **Bundled Apps** (`os/scripts/build-apps-img.sh` → `xiara-apps.ext4`):
  - Mozilla Firefox (configured with no client window controls)
  - Thunar File Manager
  - Geany Code Editor
  - Foot Terminal (with `bash` + coreutils)
  - `htop` System Monitor
  - Galculator
  - Ristretto Image Viewer
- **XiaraPaint** (`tools/xiara-paint/README.md`): Companion PyQt6 tile-based editor for drawing binary `.xiarauielement` and `.xiarauiicon` files (the only Python tool in the repository).

## Quick Start

Requires Fedora (or Toolbox container `xiara-dev` on Silverblue).

```bash
# 1. Provision dev environment (creates Toolbox xiara-dev)
make setup

# 2. Run unit tests (39 tests)
make test

# 3. Run XiaraUI nested in your current Wayland desktop
make run

# 4. Build custom Linux kernel, initramfs, bundled apps image, and UEFI image
make kernel initramfs apps-img uefi-img

# 5. Boot XiaraOS in QEMU
make qemu

# 6. Open XiaraPaint asset editor
./xiara-paint
```

## Documentation

- [XiaraUI & OS Crates](crates/README.md)
- [UI Language & Assets](ui/README.md)
- [Kernel, Initramfs, Apps Image & QEMU](os/README.md)
- [XiaraPaint Asset Editor](tools/xiara-paint/README.md)

## License

[MIT](LICENSE)
