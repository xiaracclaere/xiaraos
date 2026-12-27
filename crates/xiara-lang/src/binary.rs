use std::fmt;
use std::fs;
use std::path::Path;

pub const ELEMENT_MAGIC: &[u8; 4] = b"XUE1";
pub const ICON_MAGIC: &[u8; 4] = b"XUI1";
pub const FORMAT_VERSION: u16 = 1;
pub const ELEMENT_FLAG_VULKAN_ROUND: u16 = 1;
pub const ELEMENT_FLAG_RESIZE_SHIFT: u16 = 1;
pub const ELEMENT_FLAG_RESIZE_MASK: u16 = 0b110;

/// Controls whether a `.xiarauielement` may be resized in `.xiaraui` or at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u16)]
pub enum ResizeMode {
    /// Developer decides per-usage in `.xiaraui` (`resizable=true|false`).
    #[default]
    DevDecide = 0,
    /// Locked to native `width × height` pixel dimensions.
    Fixed = 1,
    /// Resizable with smooth 9-slice + bilinear scaling.
    Resizable = 2,
}

impl ResizeMode {
    pub fn from_flags(flags: u16) -> Self {
        match (flags & ELEMENT_FLAG_RESIZE_MASK) >> ELEMENT_FLAG_RESIZE_SHIFT {
            1 => Self::Fixed,
            2 => Self::Resizable,
            _ => Self::DevDecide,
        }
    }

    pub fn to_flags(self) -> u16 {
        ((self as u16) << ELEMENT_FLAG_RESIZE_SHIFT) & ELEMENT_FLAG_RESIZE_MASK
    }
}

#[derive(Debug)]
pub enum BinaryError {
    Io(std::io::Error),
    InvalidMagic([u8; 4]),
    UnsupportedVersion(u16),
    Truncated,
    InvalidUtf8(std::string::FromUtf8Error),
    PixelLengthMismatch { expected: usize, actual: usize },
}

impl fmt::Display for BinaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "IO error: {e}"),
            Self::InvalidMagic(m) => write!(f, "invalid binary magic: {m:?}"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported binary format version: {v}"),
            Self::Truncated => write!(f, "truncated binary data"),
            Self::InvalidUtf8(e) => write!(f, "invalid UTF-8 string: {e}"),
            Self::PixelLengthMismatch { expected, actual } => {
                write!(f, "pixel buffer length mismatch: expected {expected}, got {actual}")
            }
        }
    }
}

impl std::error::Error for BinaryError {}

impl From<std::io::Error> for BinaryError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<std::string::FromUtf8Error> for BinaryError {
    fn from(e: std::string::FromUtf8Error) -> Self {
        Self::InvalidUtf8(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum ElementEventKind {
    OnClick = 0,
    OnHover = 1,
    OnRightClick = 2,
    Custom = 3,
}

impl ElementEventKind {
    pub fn from_u16(v: u16) -> Self {
        match v {
            0 => Self::OnClick,
            1 => Self::OnHover,
            2 => Self::OnRightClick,
            _ => Self::Custom,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementFunction {
    pub event: ElementEventKind,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiElementBinary {
    pub width: u32,
    pub height: u32,
    pub tile_size: u16,
    pub corner_radius: u16,
    pub vulkan_round: bool,
    pub resize_mode: ResizeMode,
    pub name: String,
    pub functions: Vec<ElementFunction>,
    pub pixels: Vec<u8>,
}

impl UiElementBinary {
    pub fn to_bytes(&self) -> Result<Vec<u8>, BinaryError> {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if self.pixels.len() != expected {
            return Err(BinaryError::PixelLengthMismatch {
                expected,
                actual: self.pixels.len(),
            });
        }
        let name_bytes = self.name.as_bytes();
        let mut flags = if self.vulkan_round || self.corner_radius > 0 {
            ELEMENT_FLAG_VULKAN_ROUND
        } else {
            0
        };
        flags |= self.resize_mode.to_flags();

        let mut out = Vec::with_capacity(24 + name_bytes.len() + self.functions.len() * 24 + expected);
        out.extend_from_slice(ELEMENT_MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.tile_size.to_le_bytes());
        out.extend_from_slice(&self.corner_radius.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.functions.len() as u16).to_le_bytes());
        out.extend_from_slice(name_bytes);

        for func in &self.functions {
            let act_bytes = func.action.as_bytes();
            out.extend_from_slice(&(func.event as u16).to_le_bytes());
            out.extend_from_slice(&func.x.to_le_bytes());
            out.extend_from_slice(&func.y.to_le_bytes());
            out.extend_from_slice(&func.w.to_le_bytes());
            out.extend_from_slice(&func.h.to_le_bytes());
            out.extend_from_slice(&(act_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(act_bytes);
        }

        out.extend_from_slice(&self.pixels);
        Ok(out)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, BinaryError> {
        let mut r = Reader::new(bytes);
        let magic = r.read_array::<4>()?;
        if &magic != ELEMENT_MAGIC {
            return Err(BinaryError::InvalidMagic(magic));
        }
        let version = r.read_u16()?;
        if version != FORMAT_VERSION {
            return Err(BinaryError::UnsupportedVersion(version));
        }
        let flags = r.read_u16()?;
        let width = r.read_u32()?;
        let height = r.read_u32()?;
        let tile_size = r.read_u16()?;
        let corner_radius = r.read_u16()?;
        let name_len = r.read_u16()? as usize;
        let func_count = r.read_u16()? as usize;

        let name = String::from_utf8(r.read_slice(name_len)?.to_vec())?;
        let mut functions = Vec::with_capacity(func_count);
        for _ in 0..func_count {
            let event = ElementEventKind::from_u16(r.read_u16()?);
            let x = r.read_i32()?;
            let y = r.read_i32()?;
            let w = r.read_i32()?;
            let h = r.read_i32()?;
            let act_len = r.read_u16()? as usize;
            let action = String::from_utf8(r.read_slice(act_len)?.to_vec())?;
            functions.push(ElementFunction {
                event,
                x,
                y,
                w,
                h,
                action,
            });
        }

        let expected = (width as usize) * (height as usize) * 4;
        let rem = r.remaining();
        if rem.len() < expected {
            return Err(BinaryError::PixelLengthMismatch {
                expected,
                actual: rem.len(),
            });
        }
        let pixels = rem[..expected].to_vec();

        Ok(Self {
            width,
            height,
            tile_size,
            corner_radius,
            vulkan_round: (flags & ELEMENT_FLAG_VULKAN_ROUND) != 0,
            resize_mode: ResizeMode::from_flags(flags),
            name,
            functions,
            pixels,
        })
    }

    pub fn load_file(path: &Path) -> Result<Self, BinaryError> {
        let data = fs::read(path)?;
        Self::from_bytes(&data)
    }

    pub fn save_file(&self, path: &Path) -> Result<(), BinaryError> {
        let data = self.to_bytes()?;
        fs::write(path, data)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiIconBinary {
    pub width: u32,
    pub height: u32,
    pub tile_size: u16,
    pub name: String,
    pub pixels: Vec<u8>,
}

impl UiIconBinary {
    pub fn to_bytes(&self) -> Result<Vec<u8>, BinaryError> {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if self.pixels.len() != expected {
            return Err(BinaryError::PixelLengthMismatch {
                expected,
                actual: self.pixels.len(),
            });
        }
        let name_bytes = self.name.as_bytes();
        let mut out = Vec::with_capacity(18 + name_bytes.len() + expected);
        out.extend_from_slice(ICON_MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.tile_size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&self.pixels);
        Ok(out)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, BinaryError> {
        let mut r = Reader::new(bytes);
        let magic = r.read_array::<4>()?;
        if &magic != ICON_MAGIC {
            return Err(BinaryError::InvalidMagic(magic));
        }
        let version = r.read_u16()?;
        if version != FORMAT_VERSION {
            return Err(BinaryError::UnsupportedVersion(version));
        }
        let width = r.read_u32()?;
        let height = r.read_u32()?;
        let tile_size = r.read_u16()?;
        let name_len = r.read_u16()? as usize;
        let name = String::from_utf8(r.read_slice(name_len)?.to_vec())?;

        let expected = (width as usize) * (height as usize) * 4;
        let rem = r.remaining();
        if rem.len() < expected {
            return Err(BinaryError::PixelLengthMismatch {
                expected,
                actual: rem.len(),
            });
        }
        let pixels = rem[..expected].to_vec();

        Ok(Self {
            width,
            height,
            tile_size,
            name,
            pixels,
        })
    }

    pub fn load_file(path: &Path) -> Result<Self, BinaryError> {
        let data = fs::read(path)?;
        Self::from_bytes(&data)
    }

    pub fn save_file(&self, path: &Path) -> Result<(), BinaryError> {
        let data = self.to_bytes()?;
        fs::write(path, data)?;
        Ok(())
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_slice(&mut self, len: usize) -> Result<&'a [u8], BinaryError> {
        let end = self.pos.checked_add(len).ok_or(BinaryError::Truncated)?;
        if end > self.data.len() {
            return Err(BinaryError::Truncated);
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], BinaryError> {
        let slice = self.read_slice(N)?;
        let mut arr = [0u8; N];
        arr.copy_from_slice(slice);
        Ok(arr)
    }

    fn read_u16(&mut self) -> Result<u16, BinaryError> {
        Ok(u16::from_le_bytes(self.read_array::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, BinaryError> {
        Ok(u32::from_le_bytes(self.read_array::<4>()?))
    }

    fn read_i32(&mut self) -> Result<i32, BinaryError> {
        Ok(i32::from_le_bytes(self.read_array::<4>()?))
    }

    fn remaining(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }
}
