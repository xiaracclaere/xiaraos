#!/usr/bin/env python3
"""XiaraPaint — PyQt6 tile-based pixel editor for `.xiarauielement` & `.xiarauiicon`."""

from __future__ import annotations

from collections import deque
import os
from pathlib import Path
import shutil
import sys

try:
    import PyQt6  # noqa: F401
except ImportError:
    if not Path("/run/.containerenv").exists() and shutil.which("toolbox"):
        os.execvp(
            "toolbox",
            [
                "toolbox",
                "run",
                "-c",
                "xiara-dev",
                "--",
                "python3",
                str(Path(__file__).resolve()),
                *sys.argv[1:],
            ],
        )
    raise

from PyQt6.QtCore import QPoint, QRect, Qt
from PyQt6.QtGui import QAction, QColor, QImage, QKeySequence, QPainter, QPen
from PyQt6.QtWidgets import (
    QApplication,
    QCheckBox,
    QColorDialog,
    QComboBox,
    QDockWidget,
    QFileDialog,
    QFormLayout,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QLineEdit,
    QListWidget,
    QMainWindow,
    QMessageBox,
    QPushButton,
    QScrollArea,
    QSlider,
    QSpinBox,
    QTableWidget,
    QTableWidgetItem,
    QToolBar,
    QVBoxLayout,
    QWidget,
)

from stamps import STAMP_NAMES, render_stamp_points
from xiara_binary import EVENT_IDS, ElementFunction, XiaraElement, XiaraIcon

QUICK_SWATCHES = [
    "#f8fafc", "#cbd5e1", "#64748b", "#0f172a",
    "#4f46e5", "#6366f1", "#38bdf8", "#0284c7",
    "#10b981", "#34d399", "#f59e0b", "#fbbf24",
    "#ef4444", "#f43f5e", "#a855f7", "#1e1e2e",
]

ACTION_SUGGESTIONS = [
    "dev_decide",
    "toggle_theme",
    "set_theme_dark",
    "set_theme_light",
    "toggle_popup",
    "cycle_shader",
    "toggle_floating",
    "toggle_scm_debug",
    "toggle_notification",
    "toggle_right_click",
    "toggle_window_menu",
    "close_menus",
    "quit",
]

THEME_VAR_SWATCHES = [
    ("Accent", "#5500ff"),
    ("Accent Border", "#3901a8"),
    ("Background", "#0f172a"),
    ("Surface", "#1e1e2e"),
    ("Titlebar", "#232326"),
    ("Border", "#334155"),
    ("Text", "#f8fafc"),
]

THEME_PREVIEW_MAPS = {
    "dark": {
        (0x0f, 0x17, 0x2a): (0x1c, 0x1c, 0x1e),
        (0x1e, 0x1e, 0x2e): (0x2c, 0x2c, 0x2e),
        (0x23, 0x23, 0x26): (0x23, 0x23, 0x26),
        (0x33, 0x41, 0x55): (0x3f, 0x3f, 0x46),
        (0xf8, 0xfa, 0xfc): (0xf8, 0xfa, 0xfc),
    },
    "light": {
        (0x0f, 0x17, 0x2a): (0xf4, 0xf4, 0xf5),
        (0x1e, 0x1e, 0x2e): (0xff, 0xff, 0xff),
        (0x23, 0x23, 0x26): (0xe4, 0xe4, 0xe7),
        (0x33, 0x41, 0x55): (0xd4, 0xd4, 0xd8),
        (0xf8, 0xfa, 0xfc): (0x18, 0x18, 0x1b),
    },
}


def _bresenham(x0: int, y0: int, x1: int, y1: int) -> list[tuple[int, int]]:
    pts: list[tuple[int, int]] = []
    dx = abs(x1 - x0)
    dy = -abs(y1 - y0)
    sx = 1 if x0 < x1 else -1
    sy = 1 if y0 < y1 else -1
    err = dx + dy
    x, y = x0, y0
    while True:
        pts.append((x, y))
        if x == x1 and y == y1:
            break
        e2 = 2 * err
        if e2 >= dy:
            err += dy
            x += sx
        if e2 <= dx:
            err += dx
            y += sy
    return pts


class TileCanvasWidget(QWidget):
    def __init__(self, width: int = 128, height: int = 64, tile_size: int = 16, parent=None) -> None:
        super().__init__(parent)
        self.img_w = width
        self.img_h = height
        self.tile_size = tile_size
        self.zoom = 8
        self.corner_radius = 10
        self.show_tile_grid = True
        self.show_pixel_grid = True
        self.snap_to_tile = True
        self.preview_vulkan_round = True
        self.theme_preview = "raw"

        self.tool = "brush"
        self.brush_size = 1
        self.current_stamp = STAMP_NAMES[4]  # Settings (Gear)
        self.color = (99, 102, 241, 255)

        self.pixels = bytearray(width * height * 4)
        self.undo_stack: list[bytes] = []
        self.redo_stack: list[bytes] = []

        self._drawing = False
        self._start_px: tuple[int, int] | None = None
        self._last_px: tuple[int, int] | None = None
        self._hover_px: tuple[int, int] | None = None
        self.on_color_picked = None
        self.on_status = None

        self.setMouseTracking(True)
        self._update_size()

    def _update_size(self) -> None:
        self.setFixedSize(max(1, self.img_w * self.zoom), max(1, self.img_h * self.zoom))
        self.update()

    def resize_canvas(self, width: int, height: int, tile_size: int) -> None:
        self.push_undo()
        new_px = bytearray(width * height * 4)
        cw = min(self.img_w, width)
        ch = min(self.img_h, height)
        for y in range(ch):
            src = y * self.img_w * 4
            dst = y * width * 4
            new_px[dst : dst + cw * 4] = self.pixels[src : src + cw * 4]
        self.img_w = width
        self.img_h = height
        self.tile_size = max(1, tile_size)
        self.pixels = new_px
        self._update_size()

    def push_undo(self) -> None:
        self.undo_stack.append(bytes(self.pixels))
        if len(self.undo_stack) > 40:
            self.undo_stack.pop(0)
        self.redo_stack.clear()

    def undo(self) -> None:
        if not self.undo_stack:
            return
        self.redo_stack.append(bytes(self.pixels))
        self.pixels = bytearray(self.undo_stack.pop())
        self.update()

    def redo(self) -> None:
        if not self.redo_stack:
            return
        self.undo_stack.append(bytes(self.pixels))
        self.pixels = bytearray(self.redo_stack.pop())
        self.update()

    def clear_canvas(self) -> None:
        self.push_undo()
        self.pixels = bytearray(self.img_w * self.img_h * 4)
        self.update()

    def get_pixel(self, x: int, y: int) -> tuple[int, int, int, int]:
        if 0 <= x < self.img_w and 0 <= y < self.img_h:
            i = (y * self.img_w + x) * 4
            return (self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3])
        return (0, 0, 0, 0)

    def paint_pixel(self, x: int, y: int, rgba: tuple[int, int, int, int]) -> None:
        if 0 <= x < self.img_w and 0 <= y < self.img_h:
            i = (y * self.img_w + x) * 4
            self.pixels[i] = rgba[0]
            self.pixels[i + 1] = rgba[1]
            self.pixels[i + 2] = rgba[2]
            self.pixels[i + 3] = rgba[3]

    def paint_brush(self, cx: int, cy: int, rgba: tuple[int, int, int, int]) -> None:
        r = self.brush_size - 1
        half = r // 2
        for dy in range(self.brush_size):
            for dx in range(self.brush_size):
                self.paint_pixel(cx + dx - half, cy + dy - half, rgba)

    def flood_fill(self, sx: int, sy: int, new_rgba: tuple[int, int, int, int]) -> None:
        if not (0 <= sx < self.img_w and 0 <= sy < self.img_h):
            return
        target = self.get_pixel(sx, sy)
        if target == new_rgba:
            return
        q = deque([(sx, sy)])
        visited = {(sx, sy)}
        while q:
            x, y = q.popleft()
            self.paint_pixel(x, y, new_rgba)
            for nx, ny in ((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)):
                if (
                    0 <= nx < self.img_w
                    and 0 <= ny < self.img_h
                    and (nx, ny) not in visited
                    and self.get_pixel(nx, ny) == target
                ):
                    visited.add((nx, ny))
                    q.append((nx, ny))

    def stamp_at_pixel(self, px: int, py: int, stamp_name: str, rgba: tuple[int, int, int, int]) -> None:
        if self.snap_to_tile and self.tile_size > 0:
            ox = (px // self.tile_size) * self.tile_size
            oy = (py // self.tile_size) * self.tile_size
            size = self.tile_size
        else:
            size = max(8, self.tile_size)
            ox = px - size // 2
            oy = py - size // 2
        for lx, ly in render_stamp_points(stamp_name, size):
            self.paint_pixel(ox + lx, oy + ly, rgba)

    def _shape_points(self, p0: tuple[int, int], p1: tuple[int, int]) -> list[tuple[int, int]]:
        x0, y0 = p0
        x1, y1 = p1
        if self.tool == "line":
            return _bresenham(x0, y0, x1, y1)
        lx, rx = min(x0, x1), max(x0, x1)
        ty, by = min(y0, y1), max(y0, y1)
        if self.tool == "rect":
            pts: list[tuple[int, int]] = []
            for x in range(lx, rx + 1):
                pts.append((x, ty))
                pts.append((x, by))
            for y in range(ty, by + 1):
                pts.append((lx, y))
                pts.append((rx, y))
            return pts
        if self.tool == "filled_rect":
            return [(x, y) for y in range(ty, by + 1) for x in range(lx, rx + 1)]
        if self.tool == "circle":
            pts = []
            cx = (lx + rx) / 2.0
            cy = (ty + by) / 2.0
            rx_r = max(0.5, (rx - lx) / 2.0)
            ry_r = max(0.5, (by - ty) / 2.0)
            for y in range(ty, by + 1):
                for x in range(lx, rx + 1):
                    d = ((x - cx) / rx_r) ** 2 + ((y - cy) / ry_r) ** 2
                    if 0.65 <= d <= 1.25:
                        pts.append((x, y))
            return pts
        return []

    def _pos_to_pixel(self, pos: QPoint) -> tuple[int, int]:
        px = max(0, min(self.img_w - 1, pos.x() // self.zoom))
        py = max(0, min(self.img_h - 1, pos.y() // self.zoom))
        return (px, py)

    def mousePressEvent(self, event) -> None:
        if event.button() != Qt.MouseButton.LeftButton:
            return
        px, py = self._pos_to_pixel(event.position().toPoint())
        if self.tool == "eyedropper":
            self.color = self.get_pixel(px, py)
            if self.on_color_picked:
                self.on_color_picked(self.color)
            return

        self.push_undo()
        self._drawing = True
        self._start_px = (px, py)
        self._last_px = (px, py)

        if self.tool == "brush":
            self.paint_brush(px, py, self.color)
        elif self.tool == "eraser":
            self.paint_brush(px, py, (0, 0, 0, 0))
        elif self.tool == "bucket":
            self.flood_fill(px, py, self.color)
            self._drawing = False
        elif self.tool == "stamp":
            self.stamp_at_pixel(px, py, self.current_stamp, self.color)
            self._drawing = False
        self.update()

    def mouseMoveEvent(self, event) -> None:
        px, py = self._pos_to_pixel(event.position().toPoint())
        self._hover_px = (px, py)
        if self.on_status:
            tx = px // max(1, self.tile_size)
            ty = py // max(1, self.tile_size)
            self.on_status(f"Pixel: ({px}, {py})  Tile: ({tx}, {ty})  Size: {self.img_w}x{self.img_h}")

        if self._drawing and self._last_px is not None:
            if self.tool in ("brush", "eraser"):
                rgba = self.color if self.tool == "brush" else (0, 0, 0, 0)
                for x, y in _bresenham(self._last_px[0], self._last_px[1], px, py):
                    self.paint_brush(x, y, rgba)
                self._last_px = (px, py)
            else:
                self._last_px = (px, py)
        self.update()

    def mouseReleaseEvent(self, event) -> None:
        if not self._drawing:
            return
        if event.button() == Qt.MouseButton.LeftButton:
            px, py = self._pos_to_pixel(event.position().toPoint())
            if self.tool in ("line", "rect", "filled_rect", "circle") and self._start_px is not None:
                for x, y in self._shape_points(self._start_px, (px, py)):
                    self.paint_pixel(x, y, self.color)
        self._drawing = False
        self._start_px = None
        self._last_px = None
        self.update()

    def paintEvent(self, _event) -> None:
        painter = QPainter(self)
        z = self.zoom

        # Checkerboard transparency background
        chk = max(4, z)
        c_dark = QColor(36, 40, 56)
        c_light = QColor(48, 54, 74)
        for y in range(0, self.height(), chk):
            for x in range(0, self.width(), chk):
                painter.fillRect(x, y, chk, chk, c_light if ((x // chk + y // chk) % 2 == 0) else c_dark)

        # Crisp nearest-neighbor pixel buffer (with optional non-destructive Dark/Light preview)
        if self.theme_preview in THEME_PREVIEW_MAPS:
            remap = THEME_PREVIEW_MAPS[self.theme_preview]
            disp = bytearray(self.pixels)
            for i in range(0, len(disp), 4):
                key = (disp[i], disp[i + 1], disp[i + 2])
                if key in remap:
                    nr, ng, nb = remap[key]
                    disp[i] = nr
                    disp[i + 1] = ng
                    disp[i + 2] = nb
            raw_bytes = bytes(disp)
        else:
            raw_bytes = bytes(self.pixels)
        img = QImage(raw_bytes, self.img_w, self.img_h, self.img_w * 4, QImage.Format.Format_RGBA8888)
        painter.drawImage(QRect(0, 0, self.img_w * z, self.img_h * z), img)

        # Live shape preview
        if self._drawing and self.tool in ("line", "rect", "filled_rect", "circle") and self._start_px and self._last_px:
            pc = QColor(*self.color)
            for x, y in self._shape_points(self._start_px, self._last_px):
                if 0 <= x < self.img_w and 0 <= y < self.img_h:
                    painter.fillRect(x * z, y * z, z, z, pc)

        # Pixel grid
        if self.show_pixel_grid and z >= 6:
            painter.setPen(QPen(QColor(255, 255, 255, 28), 1))
            for x in range(0, self.img_w + 1):
                painter.drawLine(x * z, 0, x * z, self.img_h * z)
            for y in range(0, self.img_h + 1):
                painter.drawLine(0, y * z, self.img_w * z, y * z)

        # Tile grid
        if self.show_tile_grid and self.tile_size > 0:
            painter.setPen(QPen(QColor(99, 102, 241, 145), 1))
            for x in range(0, self.img_w + 1, self.tile_size):
                painter.drawLine(x * z, 0, x * z, self.img_h * z)
            for y in range(0, self.img_h + 1, self.tile_size):
                painter.drawLine(0, y * z, self.img_w * z, y * z)

        # Tile hover highlight when snapping / stamping
        if self._hover_px is not None and self.tool == "stamp" and self.snap_to_tile and self.tile_size > 0:
            tx = (self._hover_px[0] // self.tile_size) * self.tile_size
            ty = (self._hover_px[1] // self.tile_size) * self.tile_size
            painter.setPen(QPen(QColor(52, 211, 153, 220), 2))
            painter.drawRect(tx * z, ty * z, self.tile_size * z, self.tile_size * z)

        # Non-destructive Vulkan corner-radius preview overlay
        if self.preview_vulkan_round and self.corner_radius > 0:
            r = self.corner_radius * z
            pen = QPen(QColor(251, 191, 36, 220), 2, Qt.PenStyle.DashLine)
            painter.setPen(pen)
            painter.setBrush(Qt.BrushStyle.NoBrush)
            painter.drawRoundedRect(1, 1, self.img_w * z - 2, self.img_h * z - 2, r, r)

        painter.end()


class XiaraPaintWindow(QMainWindow):
    def __init__(self) -> None:
        super().__init__()
        self.setWindowTitle("XiaraPaint — .xiarauielement & .xiarauiicon Editor")
        self.setMinimumSize(640, 420)
        self.resize(1180, 700)
        self.current_path: Path | None = None

        self.canvas = TileCanvasWidget(width=128, height=64, tile_size=16)
        self.canvas.on_color_picked = self._set_color
        self.canvas.on_status = self.statusBar().showMessage

        scroll = QScrollArea()
        scroll.setAlignment(Qt.AlignmentFlag.AlignCenter)
        scroll.setWidget(self.canvas)
        self.setCentralWidget(scroll)

        self._build_toolbar()
        self._build_left_dock()
        self._build_right_dock()
        self._set_color((99, 102, 241, 255))
        self.statusBar().showMessage("Ready — draw sharp corners; Vulkan applies corner rounding at runtime.")

    def _build_toolbar(self) -> None:
        tb = QToolBar("Main")
        self.addToolBar(tb)

        for label, slot, shortcut in [
            ("New", self.new_file, QKeySequence.StandardKey.New),
            ("Open", self.open_file, QKeySequence.StandardKey.Open),
            ("Save", self.save_file, QKeySequence.StandardKey.Save),
            ("Save As", self.save_file_as, QKeySequence.StandardKey.SaveAs),
            ("Undo", self.canvas.undo, QKeySequence.StandardKey.Undo),
            ("Redo", self.canvas.redo, QKeySequence.StandardKey.Redo),
            ("Clear", self.canvas.clear_canvas, None),
            ("Zoom +", lambda: self._change_zoom(2), None),
            ("Zoom -", lambda: self._change_zoom(-2), None),
        ]:
            act = QAction(label, self)
            act.triggered.connect(slot)
            if shortcut:
                act.setShortcut(shortcut)
            tb.addAction(act)

        tb.addSeparator()
        self.chk_tile = QCheckBox("Tile Grid")
        self.chk_tile.setChecked(True)
        self.chk_tile.toggled.connect(lambda v: self._toggle_flag("show_tile_grid", v))
        tb.addWidget(self.chk_tile)

        self.chk_pixel = QCheckBox("Pixel Grid")
        self.chk_pixel.setChecked(True)
        self.chk_pixel.toggled.connect(lambda v: self._toggle_flag("show_pixel_grid", v))
        tb.addWidget(self.chk_pixel)

        self.chk_snap = QCheckBox("Snap to Tile")
        self.chk_snap.setChecked(True)
        self.chk_snap.toggled.connect(lambda v: self._toggle_flag("snap_to_tile", v))
        tb.addWidget(self.chk_snap)

        self.chk_vk = QCheckBox("Preview Vulkan Round")
        self.chk_vk.setChecked(True)
        self.chk_vk.toggled.connect(lambda v: self._toggle_flag("preview_vulkan_round", v))
        tb.addWidget(self.chk_vk)

        tb.addSeparator()
        tb.addWidget(QLabel(" Theme Preview: "))
        self.theme_preview_combo = QComboBox()
        self.theme_preview_combo.addItems(["Raw (Placeholders)", "Dark (Gray)", "Light (White)"])
        self.theme_preview_combo.currentIndexChanged.connect(self._on_theme_preview_changed)
        tb.addWidget(self.theme_preview_combo)

    def _build_left_dock(self) -> None:
        dock = QDockWidget("Tools & Stamps", self)
        dock.setAllowedAreas(Qt.DockWidgetArea.LeftDockWidgetArea)
        box = QWidget()
        layout = QVBoxLayout(box)

        tools_grp = QGroupBox("Drawing Tools")
        tg = QGridLayout(tools_grp)
        tool_defs = [
            ("Brush (B)", "brush"),
            ("Bucket (G)", "bucket"),
            ("Eraser (E)", "eraser"),
            ("Pick (I)", "eyedropper"),
            ("Line (L)", "line"),
            ("Rect (R)", "rect"),
            ("Fill Rect", "filled_rect"),
            ("Circle (C)", "circle"),
            ("Stamp (S)", "stamp"),
        ]
        self.tool_buttons: dict[str, QPushButton] = {}
        for idx, (label, tid) in enumerate(tool_defs):
            btn = QPushButton(label)
            btn.setCheckable(True)
            btn.clicked.connect(lambda _c, t=tid: self._select_tool(t))
            tg.addWidget(btn, idx // 2, idx % 2)
            self.tool_buttons[tid] = btn
        self.tool_buttons["brush"].setChecked(True)
        layout.addWidget(tools_grp)

        # Brush size
        bs_row = QHBoxLayout()
        bs_row.addWidget(QLabel("Brush Size:"))
        self.brush_slider = QSlider(Qt.Orientation.Horizontal)
        self.brush_slider.setRange(1, 16)
        self.brush_slider.setValue(1)
        self.brush_lbl = QLabel("1 px")
        self.brush_slider.valueChanged.connect(self._on_brush_size)
        bs_row.addWidget(self.brush_slider)
        bs_row.addWidget(self.brush_lbl)
        layout.addLayout(bs_row)

        # Color picker + alpha + swatches
        col_grp = QGroupBox("Color")
        cl = QVBoxLayout(col_grp)
        self.color_btn = QPushButton("Pick Color")
        self.color_btn.clicked.connect(self._pick_color)
        cl.addWidget(self.color_btn)
        self.color_lbl = QLabel("#6366f1ff")
        cl.addWidget(self.color_lbl)

        alpha_row = QHBoxLayout()
        alpha_row.addWidget(QLabel("Alpha:"))
        self.alpha_slider = QSlider(Qt.Orientation.Horizontal)
        self.alpha_slider.setRange(0, 255)
        self.alpha_slider.setValue(255)
        self.alpha_slider.valueChanged.connect(self._on_alpha_changed)
        alpha_row.addWidget(self.alpha_slider)
        cl.addLayout(alpha_row)

        sw_grid = QGridLayout()
        for idx, hx in enumerate(QUICK_SWATCHES):
            sb = QPushButton()
            sb.setFixedSize(26, 22)
            sb.setStyleSheet(f"background-color: {hx}; border: 1px solid #334155;")
            sb.clicked.connect(lambda _c, h=hx: self._set_hex_color(h))
            sw_grid.addWidget(sb, idx // 4, idx % 4)
        cl.addLayout(sw_grid)
        layout.addWidget(col_grp)

        # Remappable Theme Variable Swatches
        tv_grp = QGroupBox("Theme Variables (remapped by XiaraUI)")
        tvg = QGridLayout(tv_grp)
        for idx, (label, hx) in enumerate(THEME_VAR_SWATCHES):
            tb_btn = QPushButton(f"{label}\n{hx}")
            fg = "#0f172a" if hx == "#f8fafc" else "#f8fafc"
            tb_btn.setStyleSheet(
                f"background-color: {hx}; color: {fg}; border: 1px solid #475569; font-size: 10px; padding: 3px;"
            )
            tb_btn.clicked.connect(lambda _c, h=hx: self._set_hex_color(h))
            tvg.addWidget(tb_btn, idx // 2, idx % 2)
        layout.addWidget(tv_grp)

        # Stamps list (arrows, settings, basic shapes)
        st_grp = QGroupBox("Tile-Snapping Stamps")
        sl = QVBoxLayout(st_grp)
        self.stamp_list = QListWidget()
        self.stamp_list.setMinimumHeight(100)
        self.stamp_list.addItems(STAMP_NAMES)
        self.stamp_list.setCurrentRow(4)
        self.stamp_list.currentTextChanged.connect(self._on_stamp_selected)
        sl.addWidget(self.stamp_list)
        layout.addWidget(st_grp)

        left_scroll = QScrollArea()
        left_scroll.setWidgetResizable(True)
        left_scroll.setFrameShape(QFrame.Shape.NoFrame)
        left_scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        left_scroll.setWidget(box)
        dock.setWidget(left_scroll)
        self.addDockWidget(Qt.DockWidgetArea.LeftDockWidgetArea, dock)

    def _build_right_dock(self) -> None:
        dock = QDockWidget("Element / Icon Properties", self)
        dock.setAllowedAreas(Qt.DockWidgetArea.RightDockWidgetArea)
        box = QWidget()
        layout = QVBoxLayout(box)

        form = QFormLayout()
        self.type_combo = QComboBox()
        self.type_combo.addItems([".xiarauielement (XUE1)", ".xiarauiicon (XUI1)"])
        self.type_combo.currentIndexChanged.connect(self._on_type_changed)
        form.addRow("File Type:", self.type_combo)

        self.name_edit = QLineEdit("custom_element")
        form.addRow("Name:", self.name_edit)

        self.w_spin = QSpinBox()
        self.w_spin.setRange(4, 1024)
        self.w_spin.setValue(self.canvas.img_w)
        form.addRow("Width:", self.w_spin)

        self.h_spin = QSpinBox()
        self.h_spin.setRange(4, 1024)
        self.h_spin.setValue(self.canvas.img_h)
        form.addRow("Height:", self.h_spin)

        self.tile_spin = QSpinBox()
        self.tile_spin.setRange(4, 64)
        self.tile_spin.setValue(self.canvas.tile_size)
        form.addRow("Tile Size:", self.tile_spin)

        self.apply_btn = QPushButton("Apply Size / Tile Grid")
        self.apply_btn.clicked.connect(self._apply_dimensions)
        form.addRow("", self.apply_btn)

        self.radius_spin = QSpinBox()
        self.radius_spin.setRange(0, 128)
        self.radius_spin.setValue(self.canvas.corner_radius)
        self.radius_spin.valueChanged.connect(self._on_radius_changed)
        form.addRow("Vulkan Radius:", self.radius_spin)

        self.resize_combo = QComboBox()
        self.resize_combo.addItems(["Dev Decide", "Fixed (No Resize)", "Resizable (9-Slice)"])
        form.addRow("Resize Policy:", self.resize_combo)
        layout.addLayout(form)

        note = QLabel("Draw sharp corners!\nVulkan rounds them smoothly at runtime.")
        note.setStyleSheet("color: #fbbf24; font-size: 11px;")
        layout.addWidget(note)

        # Element functions table
        self.func_grp = QGroupBox("Functions / Actions (.xiarauielement)")
        fl = QVBoxLayout(self.func_grp)
        self.func_table = QTableWidget(0, 6)
        self.func_table.setHorizontalHeaderLabels(["Event", "Action", "x", "y", "w", "h"])
        self.func_table.horizontalHeader().setSectionResizeMode(QHeaderView.ResizeMode.ResizeToContents)
        fl.addWidget(self.func_table)

        btn_row = QHBoxLayout()
        add_fn = QPushButton("Add Function")
        add_fn.clicked.connect(self._add_func_row)
        del_fn = QPushButton("Remove")
        del_fn.clicked.connect(self._remove_func_row)
        btn_row.addWidget(add_fn)
        btn_row.addWidget(del_fn)
        fl.addLayout(btn_row)
        self._add_func_row("on_click", "dev_decide", 0, 0, 0, 0)
        layout.addWidget(self.func_grp)

        right_scroll = QScrollArea()
        right_scroll.setWidgetResizable(True)
        right_scroll.setFrameShape(QFrame.Shape.NoFrame)
        right_scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        right_scroll.setWidget(box)
        dock.setWidget(right_scroll)
        self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, dock)

    def _toggle_flag(self, attr: str, value: bool) -> None:
        setattr(self.canvas, attr, value)
        self.canvas.update()

    def _on_theme_preview_changed(self, idx: int) -> None:
        self.canvas.theme_preview = ("raw", "dark", "light")[idx]
        self.canvas.update()

    def _change_zoom(self, delta: int) -> None:
        self.canvas.zoom = max(1, min(28, self.canvas.zoom + delta))
        self.canvas._update_size()

    def _select_tool(self, tool_id: str) -> None:
        self.canvas.tool = tool_id
        for tid, btn in self.tool_buttons.items():
            btn.setChecked(tid == tool_id)

    def _on_brush_size(self, val: int) -> None:
        self.canvas.brush_size = val
        self.brush_lbl.setText(f"{val} px")

    def _on_stamp_selected(self, name: str) -> None:
        if name:
            self.canvas.current_stamp = name
            self._select_tool("stamp")

    def _on_radius_changed(self, val: int) -> None:
        self.canvas.corner_radius = val
        self.canvas.update()

    def _on_type_changed(self, idx: int) -> None:
        is_element = idx == 0
        self.radius_spin.setEnabled(is_element)
        self.resize_combo.setEnabled(is_element)
        self.func_grp.setEnabled(is_element)

    def _apply_dimensions(self) -> None:
        self.canvas.resize_canvas(self.w_spin.value(), self.h_spin.value(), self.tile_spin.value())

    def _set_hex_color(self, hx: str) -> None:
        c = QColor(hx)
        self._set_color((c.red(), c.green(), c.blue(), self.alpha_slider.value()))

    def _set_color(self, rgba: tuple[int, int, int, int]) -> None:
        self.canvas.color = rgba
        hx = f"#{rgba[0]:02x}{rgba[1]:02x}{rgba[2]:02x}{rgba[3]:02x}"
        self.color_lbl.setText(hx)
        self.alpha_slider.blockSignals(True)
        self.alpha_slider.setValue(rgba[3])
        self.alpha_slider.blockSignals(False)
        self.color_btn.setStyleSheet(
            f"background-color: rgb({rgba[0]},{rgba[1]},{rgba[2]}); color: #fff; font-weight: bold;"
        )

    def _on_alpha_changed(self, a: int) -> None:
        r, g, b, _ = self.canvas.color
        self._set_color((r, g, b, a))

    def _pick_color(self) -> None:
        r, g, b, a = self.canvas.color
        chosen = QColorDialog.getColor(
            QColor(r, g, b, a), self, "Pick Color", QColorDialog.ColorDialogOption.ShowAlphaChannel
        )
        if chosen.isValid():
            self._set_color((chosen.red(), chosen.green(), chosen.blue(), chosen.alpha()))

    def _add_func_row(
        self,
        event: str = "on_click",
        action: str = "dev_decide",
        x: int = 0,
        y: int = 0,
        w: int = 0,
        h: int = 0,
    ) -> None:
        row = self.func_table.rowCount()
        self.func_table.insertRow(row)
        self.func_table.setItem(row, 0, QTableWidgetItem(event))
        self.func_table.setItem(row, 1, QTableWidgetItem(action))
        self.func_table.setItem(row, 2, QTableWidgetItem(str(x)))
        self.func_table.setItem(row, 3, QTableWidgetItem(str(y)))
        self.func_table.setItem(row, 4, QTableWidgetItem(str(w)))
        self.func_table.setItem(row, 5, QTableWidgetItem(str(h)))

    def _remove_func_row(self) -> None:
        row = self.func_table.currentRow()
        if row >= 0:
            self.func_table.removeRow(row)

    def _collect_functions(self) -> list[ElementFunction]:
        funcs: list[ElementFunction] = []
        for row in range(self.func_table.rowCount()):
            ev_name = (self.func_table.item(row, 0).text() if self.func_table.item(row, 0) else "on_click").strip()
            action = (self.func_table.item(row, 1).text() if self.func_table.item(row, 1) else "").strip()
            def _int(col: int) -> int:
                it = self.func_table.item(row, col)
                try:
                    return int(it.text()) if it else 0
                except ValueError:
                    return 0
            funcs.append(
                ElementFunction(
                    event=EVENT_IDS.get(ev_name, 0),
                    action=action,
                    x=_int(2),
                    y=_int(3),
                    w=_int(4),
                    h=_int(5),
                )
            )
        return funcs

    def build_element(self) -> XiaraElement:
        return XiaraElement(
            width=self.canvas.img_w,
            height=self.canvas.img_h,
            tile_size=self.canvas.tile_size,
            corner_radius=self.radius_spin.value(),
            vulkan_round=self.radius_spin.value() > 0,
            resize_mode=self.resize_combo.currentIndex(),
            name=self.name_edit.text().strip() or "element",
            functions=self._collect_functions(),
            pixels=bytearray(self.canvas.pixels),
        )

    def build_icon(self) -> XiaraIcon:
        return XiaraIcon(
            width=self.canvas.img_w,
            height=self.canvas.img_h,
            tile_size=self.canvas.tile_size,
            name=self.name_edit.text().strip() or "icon",
            pixels=bytearray(self.canvas.pixels),
        )

    def new_file(self) -> None:
        self.current_path = None
        self.canvas.clear_canvas()
        self.statusBar().showMessage("New canvas created.")

    def open_file(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self,
            "Open XiaraUI Binary Asset",
            "",
            "XiaraUI Assets (*.xiarauielement *.xiarauiicon);;All Files (*)",
        )
        if not path:
            return
        try:
            p = Path(path)
            if p.suffix == ".xiarauiicon":
                ic = XiaraIcon.load(p)
                self.type_combo.setCurrentIndex(1)
                self.name_edit.setText(ic.name)
                self.w_spin.setValue(ic.width)
                self.h_spin.setValue(ic.height)
                self.tile_spin.setValue(ic.tile_size)
                self.canvas.img_w = ic.width
                self.canvas.img_h = ic.height
                self.canvas.tile_size = ic.tile_size
                self.canvas.pixels = bytearray(ic.pixels)
                self.canvas.corner_radius = 0
                self.radius_spin.setValue(0)
            else:
                el = XiaraElement.load(p)
                self.type_combo.setCurrentIndex(0)
                self.name_edit.setText(el.name)
                self.w_spin.setValue(el.width)
                self.h_spin.setValue(el.height)
                self.tile_spin.setValue(el.tile_size)
                self.radius_spin.setValue(el.corner_radius)
                self.resize_combo.setCurrentIndex(min(2, max(0, el.resize_mode)))
                self.canvas.img_w = el.width
                self.canvas.img_h = el.height
                self.canvas.tile_size = el.tile_size
                self.canvas.corner_radius = el.corner_radius
                self.canvas.pixels = bytearray(el.pixels)
                self.func_table.setRowCount(0)
                for fn in el.functions:
                    self._add_func_row(fn.event_name, fn.action, fn.x, fn.y, fn.w, fn.h)
            self.canvas._update_size()
            self.current_path = p
            self.statusBar().showMessage(f"Opened {p}")
        except Exception as exc:
            QMessageBox.critical(self, "Open Failed", str(exc))

    def save_file(self) -> None:
        if self.current_path is None:
            self.save_file_as()
            return
        self._write_to(self.current_path)

    def save_file_as(self) -> None:
        is_element = self.type_combo.currentIndex() == 0
        ext = ".xiarauielement" if is_element else ".xiarauiicon"
        filt = f"XiaraUI Asset (*{ext});;All Files (*)"
        path, _ = QFileDialog.getSaveFileName(self, "Save XiaraUI Asset", f"{self.name_edit.text()}{ext}", filt)
        if not path:
            return
        p = Path(path)
        if p.suffix != ext:
            p = p.with_suffix(ext)
        self.current_path = p
        self._write_to(p)

    def _write_to(self, p: Path) -> None:
        try:
            if p.suffix == ".xiarauiicon":
                self.build_icon().save(p)
            else:
                self.build_element().save(p)
            self.statusBar().showMessage(f"Saved binary asset to {p} ({p.stat().st_size} bytes)")
        except Exception as exc:
            QMessageBox.critical(self, "Save Failed", str(exc))

    def keyPressEvent(self, event) -> None:
        key_map = {
            Qt.Key.Key_B: "brush",
            Qt.Key.Key_G: "bucket",
            Qt.Key.Key_E: "eraser",
            Qt.Key.Key_I: "eyedropper",
            Qt.Key.Key_L: "line",
            Qt.Key.Key_R: "rect",
            Qt.Key.Key_C: "circle",
            Qt.Key.Key_S: "stamp",
        }
        if event.key() in key_map and not event.modifiers():
            self._select_tool(key_map[event.key()])
            return
        super().keyPressEvent(event)


def main() -> None:
    app = QApplication(sys.argv)
    win = XiaraPaintWindow()
    win.show()
    sys.exit(app.exec())


if __name__ == "__main__":
    main()
