"""Binary codecs for XiaraOS `.xiarauielement` (XUE1) and `.xiarauiicon` (XUI1) files."""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
import struct

ELEMENT_MAGIC = b"XUE1"
ICON_MAGIC = b"XUI1"
FORMAT_VERSION = 1
ELEMENT_FLAG_VULKAN_ROUND = 1
ELEMENT_FLAG_RESIZE_SHIFT = 1
ELEMENT_FLAG_RESIZE_MASK = 0b110

RESIZE_MODES = {0: "dev_decide", 1: "fixed", 2: "resizable"}

EVENT_NAMES = {
    0: "on_click",
    1: "on_hover",
    2: "on_right_click",
    3: "custom",
}
EVENT_IDS = {v: k for k, v in EVENT_NAMES.items()}


@dataclass
class ElementFunction:
    event: int = 0
    x: int = 0
    y: int = 0
    w: int = 0
    h: int = 0
    action: str = ""

    @property
    def event_name(self) -> str:
        return EVENT_NAMES.get(self.event, "custom")


@dataclass
class XiaraElement:
    width: int
    height: int
    tile_size: int = 16
    corner_radius: int = 0
    vulkan_round: bool = True
    resize_mode: int = 0  # 0=dev_decide, 1=fixed, 2=resizable
    name: str = "element"
    functions: list[ElementFunction] = field(default_factory=list)
    pixels: bytearray = field(default_factory=bytearray)

    def __post_init__(self) -> None:
        expected = self.width * self.height * 4
        if not self.pixels:
            self.pixels = bytearray(expected)
        elif isinstance(self.pixels, bytes):
            self.pixels = bytearray(self.pixels)
        if len(self.pixels) != expected:
            raise ValueError(f"Expected {expected} pixel bytes, got {len(self.pixels)}")

    def to_bytes(self) -> bytes:
        expected = self.width * self.height * 4
        if len(self.pixels) != expected:
            raise ValueError(f"Expected {expected} pixel bytes, got {len(self.pixels)}")
        name_b = self.name.encode("utf-8")
        flags = ELEMENT_FLAG_VULKAN_ROUND if (self.vulkan_round or self.corner_radius > 0) else 0
        flags |= (self.resize_mode << ELEMENT_FLAG_RESIZE_SHIFT) & ELEMENT_FLAG_RESIZE_MASK
        out = bytearray()
        out += struct.pack(
            "<4sHHIIHHHH",
            ELEMENT_MAGIC,
            FORMAT_VERSION,
            flags,
            self.width,
            self.height,
            self.tile_size,
            self.corner_radius,
            len(name_b),
            len(self.functions),
        )
        out += name_b
        for fn in self.functions:
            act_b = fn.action.encode("utf-8")
            out += struct.pack(
                "<HiiiiH",
                fn.event,
                fn.x,
                fn.y,
                fn.w,
                fn.h,
                len(act_b),
            )
            out += act_b
        out += self.pixels
        return bytes(out)

    @classmethod
    def from_bytes(cls, data: bytes) -> "XiaraElement":
        if len(data) < 24:
            raise ValueError("Truncated XUE1 header")
        magic, version, flags, width, height, tile_size, corner_radius, name_len, func_count = (
            struct.unpack_from("<4sHHIIHHHH", data, 0)
        )
        if magic != ELEMENT_MAGIC:
            raise ValueError(f"Invalid magic {magic!r}, expected {ELEMENT_MAGIC!r}")
        if version != FORMAT_VERSION:
            raise ValueError(f"Unsupported version {version}")
        pos = 24
        name = data[pos : pos + name_len].decode("utf-8")
        pos += name_len
        functions: list[ElementFunction] = []
        for _ in range(func_count):
            event, x, y, w, h, act_len = struct.unpack_from("<HiiiiH", data, pos)
            pos += 20
            action = data[pos : pos + act_len].decode("utf-8")
            pos += act_len
            functions.append(ElementFunction(event=event, x=x, y=y, w=w, h=h, action=action))
        expected = width * height * 4
        pixels = bytearray(data[pos : pos + expected])
        if len(pixels) != expected:
            raise ValueError(f"Expected {expected} pixel bytes, got {len(pixels)}")
        return cls(
            width=width,
            height=height,
            tile_size=tile_size,
            corner_radius=corner_radius,
            vulkan_round=bool(flags & ELEMENT_FLAG_VULKAN_ROUND),
            resize_mode=(flags & ELEMENT_FLAG_RESIZE_MASK) >> ELEMENT_FLAG_RESIZE_SHIFT,
            name=name,
            functions=functions,
            pixels=pixels,
        )

    def save(self, path: str | Path) -> None:
        Path(path).write_bytes(self.to_bytes())

    @classmethod
    def load(cls, path: str | Path) -> "XiaraElement":
        return cls.from_bytes(Path(path).read_bytes())


@dataclass
class XiaraIcon:
    width: int
    height: int
    tile_size: int = 16
    name: str = "icon"
    pixels: bytearray = field(default_factory=bytearray)

    def __post_init__(self) -> None:
        expected = self.width * self.height * 4
        if not self.pixels:
            self.pixels = bytearray(expected)
        elif isinstance(self.pixels, bytes):
            self.pixels = bytearray(self.pixels)
        if len(self.pixels) != expected:
            raise ValueError(f"Expected {expected} pixel bytes, got {len(self.pixels)}")

    def to_bytes(self) -> bytes:
        expected = self.width * self.height * 4
        if len(self.pixels) != expected:
            raise ValueError(f"Expected {expected} pixel bytes, got {len(self.pixels)}")
        name_b = self.name.encode("utf-8")
        out = bytearray()
        out += struct.pack(
            "<4sHIIHH",
            ICON_MAGIC,
            FORMAT_VERSION,
            self.width,
            self.height,
            self.tile_size,
            len(name_b),
        )
        out += name_b
        out += self.pixels
        return bytes(out)

    @classmethod
    def from_bytes(cls, data: bytes) -> "XiaraIcon":
        if len(data) < 18:
            raise ValueError("Truncated XUI1 header")
        magic, version, width, height, tile_size, name_len = struct.unpack_from("<4sHIIHH", data, 0)
        if magic != ICON_MAGIC:
            raise ValueError(f"Invalid magic {magic!r}, expected {ICON_MAGIC!r}")
        if version != FORMAT_VERSION:
            raise ValueError(f"Unsupported version {version}")
        pos = 18
        name = data[pos : pos + name_len].decode("utf-8")
        pos += name_len
        expected = width * height * 4
        pixels = bytearray(data[pos : pos + expected])
        if len(pixels) != expected:
            raise ValueError(f"Expected {expected} pixel bytes, got {len(pixels)}")
        return cls(
            width=width,
            height=height,
            tile_size=tile_size,
            name=name,
            pixels=pixels,
        )

    def save(self, path: str | Path) -> None:
        Path(path).write_bytes(self.to_bytes())

    @classmethod
    def load(cls, path: str | Path) -> "XiaraIcon":
        return cls.from_bytes(Path(path).read_bytes())
