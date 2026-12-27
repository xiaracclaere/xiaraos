# XiaraPaint

**XiaraPaint** is a companion PyQt6 tile-based pixel editor for creating and editing XiaraUI's binary `.xiarauielement` (`XUE1`) and `.xiarauiicon` (`XUI1`) assets. It is the only Python tool in the repository; XiaraOS and XiaraUI themselves contain zero Python.

## Features

- Tile-aligned painting canvas with brush, bucket fill, eraser, and pixel stamps (arrows, settings, etc.).
- Built-in **Theme Variable** swatches (`accent`, `accent_border`, `background`, `surface`, `titlebar`, `border`, `text`) with live Dark (gray) and Light (white) theme preview.
- Per-element **Resize Policy** (`dev_decide`, `fixed`, `resizable`) and Vulkan corner-radius metadata.
- Hitbox/event editor supporting `dev_decide` actions.
- Auto-delegates into the `xiara-dev` Toolbox container when launched on Fedora Silverblue.

## Usage

```bash
./xiara-paint
# or
make paint
```
