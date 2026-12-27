/// Screen Cleaning Method (SCM) dirty-tile tracker.
/// Only tiles marked dirty are re-rendered by LLR and sent to Vulkan.
pub const TILE_SIZE: usize = 32;

/// Rounded rectangle metadata passed to Vulkan SDF shader for GPU corner & border rounding.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoundedRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    pub border_width: f32,
    pub border_color: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub fn bottom(self) -> i32 {
        self.y.saturating_add(self.h)
    }

    pub fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    pub fn intersect(self, other: Rect) -> Option<Rect> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        if x1 > x0 && y1 > y0 {
            Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
        } else {
            None
        }
    }

    pub fn clamp_to_bounds(self, width: usize, height: usize) -> Option<Rect> {
        self.intersect(Rect::new(0, 0, width as i32, height as i32))
    }
}

#[derive(Debug, Clone)]
pub struct DirtyGrid {
    width: usize,
    height: usize,
    cols: usize,
    rows: usize,
    tiles: Vec<bool>,
}

impl DirtyGrid {
    pub fn new(width: usize, height: usize) -> Self {
        let cols = width.div_ceil(TILE_SIZE);
        let rows = height.div_ceil(TILE_SIZE);
        Self {
            width,
            height,
            cols,
            rows,
            tiles: vec![true; cols * rows],
        }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width == width && self.height == height {
            return;
        }
        *self = Self::new(width, height);
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn total_tiles(&self) -> usize {
        self.tiles.len()
    }

    pub fn dirty_tile_count(&self) -> usize {
        self.tiles.iter().filter(|&&d| d).count()
    }

    pub fn is_tile_dirty(&self, tx: usize, ty: usize) -> bool {
        if tx >= self.cols || ty >= self.rows {
            return false;
        }
        self.tiles[ty * self.cols + tx]
    }

    pub fn tile_rect(&self, tx: usize, ty: usize) -> Rect {
        let x = tx * TILE_SIZE;
        let y = ty * TILE_SIZE;
        let w = TILE_SIZE.min(self.width.saturating_sub(x));
        let h = TILE_SIZE.min(self.height.saturating_sub(y));
        Rect::new(x as i32, y as i32, w as i32, h as i32)
    }

    pub fn mark_all_dirty(&mut self) {
        self.tiles.fill(true);
    }

    pub fn mark_rect_dirty(&mut self, rect: Rect) {
        let Some(clamped) = rect.clamp_to_bounds(self.width, self.height) else {
            return;
        };
        let tx0 = (clamped.x as usize) / TILE_SIZE;
        let ty0 = (clamped.y as usize) / TILE_SIZE;
        let tx1 = ((clamped.right() - 1) as usize) / TILE_SIZE;
        let ty1 = ((clamped.bottom() - 1) as usize) / TILE_SIZE;

        for ty in ty0..=ty1.min(self.rows.saturating_sub(1)) {
            let row_off = ty * self.cols;
            for tx in tx0..=tx1.min(self.cols.saturating_sub(1)) {
                self.tiles[row_off + tx] = true;
            }
        }
    }

    pub fn mark_moved(&mut self, old: Rect, new: Rect) {
        self.mark_rect_dirty(old);
        self.mark_rect_dirty(new);
    }

    /// Merges adjacent dirty tiles into clean pixel rectangles (row runs, then vertical merge).
    pub fn dirty_rects(&self) -> Vec<Rect> {
        let mut row_runs: Vec<(usize, usize, usize)> = Vec::new(); // (tx0, tx1_excl, ty)
        for ty in 0..self.rows {
            let row_off = ty * self.cols;
            let mut tx = 0;
            while tx < self.cols {
                if !self.tiles[row_off + tx] {
                    tx += 1;
                    continue;
                }
                let start = tx;
                while tx < self.cols && self.tiles[row_off + tx] {
                    tx += 1;
                }
                row_runs.push((start, tx, ty));
            }
        }

        // Convert runs and merge identical horizontal spans on consecutive rows.
        let mut merged: Vec<(usize, usize, usize, usize)> = Vec::new(); // (tx0, tx1, ty0, ty1_excl)
        for (tx0, tx1, ty) in row_runs {
            if let Some(last) = merged
                .iter_mut()
                .find(|m| m.0 == tx0 && m.1 == tx1 && m.3 == ty)
            {
                last.3 = ty + 1;
            } else {
                merged.push((tx0, tx1, ty, ty + 1));
            }
        }

        merged
            .into_iter()
            .map(|(tx0, tx1, ty0, ty1)| {
                let x = tx0 * TILE_SIZE;
                let y = ty0 * TILE_SIZE;
                let w = ((tx1 - tx0) * TILE_SIZE).min(self.width.saturating_sub(x));
                let h = ((ty1 - ty0) * TILE_SIZE).min(self.height.saturating_sub(y));
                Rect::new(x as i32, y as i32, w as i32, h as i32)
            })
            .collect()
    }

    pub fn clear(&mut self) {
        self.tiles.fill(false);
    }
}
