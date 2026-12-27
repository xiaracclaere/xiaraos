# XiaraOS — Beta v0.1

**XiaraOS** is an open-source, custom Linux-kernel-based operating system (not a distro) powered by **XiaraUI** — a pure-Rust pixel rendering engine using **Layer-by-Layer Rendering (LLR)** and the **Screen Cleaning Method (SCM)**, **Vulkan** compute shaders for styling and rounded corners, and **wlroots** for display output and Wayland `xdg-shell` app embedding.

Both **XiaraOS** and **XiaraUI** live in this repository.

## What's Included in Beta v0.1

- **Custom Linux 6.12 LTS Kernel** (`os/kernel/xiara_x86_64.config`) with `CONFIG_USER_NS`, `CONFIG_OVERLAY_FS`, `CONFIG_VIRTIO_GPU`, `CONFIG_VIRTIO_BLK`, `CONFIG_VIRTIO_NET`, `CONFIG_VIRTIO_INPUT`, and `CONFIG_UNIX98_PTYS`.
- **PID 1 Init (`crates/xiara-init`)** in Rust: mounts `/proc`, `/sys`, `/dev`, `/dev/pts`, `/dev/shm`, `/run`, `/tmp`, merges bundled apps via read-only `overlayfs` + `switch_root` onto `tmpfs`, starts `seatd`, launches `/bin/xiaraui`, and performs real ACPI poweroff/reboot.
- **XiaraUI Engine & Compositor** (`crates/README.md`):
  - **LLR** front-to-back layer order: `Mouse → Menu → Bar → Windows → Desktop`
  - **SCM** `32×32` dirty-tile tracking to skip unchanged pixels
  - **Vulkan** compute shader (`shaders/style.comp`) for anti-aliased SDF rounded corners, borders, and shader modes
  - **wlroots-0.20** C bridge (`crates/xiara-display/csrc/wlr_bridge.c`) with direct Linux `evdev` input (including virtual `wlr_keyboard` on `seat0`) and Wayland `xdg-shell` app embedding
  - **`libxiara_nocsd.so`** (`os/nocsd/xiara_nocsd.c`) blocking client-side window controls/CSD titlebars on GTK3 apps so only XiaraOS controls are shown
  - **`.xiaraui` Language & Binary Assets** (`ui/README.md`): simple declarative UI language, dark (gray) & light (white) themes, resizable `.xiarauielement` widgets with live resize grips, responsive layouts, 8-direction window resizing with automatic minimum sizes, working Minimize/Maximize/Close window controls, working Input Box, dedicated Apps & Power menus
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

# 2. Run unit tests (22 tests)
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
