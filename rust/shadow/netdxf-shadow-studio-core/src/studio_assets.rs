use std::collections::{HashMap, VecDeque};

/// In-memory sample raster asset resolver with bounded LRU cache (`StudioAssets.cs`).
/// Untrusted drawing references never perform file or network I/O.
#[derive(Debug, Clone)]
pub struct StudioAssets {
    checker_rgba: Vec<u8>,
    previews: HashMap<String, (u32, u32, Vec<u8>)>,
    order: VecDeque<String>,
    preview_bytes: usize,
    revision: u64,
}

impl Default for StudioAssets {
    fn default() -> Self {
        Self::new()
    }
}

impl StudioAssets {
    pub const CHECKER_REFERENCE: &'static str = "netdxf-shadow-demo-checker.png";
    pub const BITMAP_PREFIX: &'static str = "data:image/bmp;base64,";
    pub const MAXIMUM_PREVIEW_ENTRIES: usize = 8;
    pub const MAXIMUM_PREVIEW_BYTES: usize = 64 * 1024 * 1024;

    pub fn new() -> Self {
        // Procedural 128x128 8x8 blue/light-gray checkerboard (RGBA8888)
        let mut rgba = vec![0u8; 128 * 128 * 4];
        for y in 0..128usize {
            for x in 0..128usize {
                let even = (((x / 16) + (y / 16)) & 1) == 0;
                let off = (y * 128 + x) * 4;
                if even {
                    rgba[off] = 60;
                    rgba[off + 1] = 155;
                    rgba[off + 2] = 200;
                    rgba[off + 3] = 255;
                } else {
                    rgba[off] = 228;
                    rgba[off + 1] = 234;
                    rgba[off + 2] = 242;
                    rgba[off + 3] = 255;
                }
            }
        }
        Self {
            checker_rgba: rgba,
            previews: HashMap::new(),
            order: VecDeque::new(),
            preview_bytes: 0,
            revision: 0,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn resolve_rgba(&self, reference: &str) -> Option<(u32, u32, Vec<u8>)> {
        if reference == Self::CHECKER_REFERENCE {
            return Some((128, 128, self.checker_rgba.clone()));
        }
        self.previews.get(reference).cloned()
    }

    pub fn register_preview(&mut self, reference: impl Into<String>, width: u32, height: u32, rgba: Vec<u8>) -> bool {
        let mem = rgba.len();
        if width == 0 || height == 0 || mem > Self::MAXIMUM_PREVIEW_BYTES {
            return false;
        }
        let key = reference.into();
        while let Some(oldest) = self.order.front().cloned() {
            if self.previews.len() < Self::MAXIMUM_PREVIEW_ENTRIES
                && self.preview_bytes + mem <= Self::MAXIMUM_PREVIEW_BYTES
            {
                break;
            }
            self.order.pop_front();
            if let Some((_, _, old_bytes)) = self.previews.remove(&oldest) {
                self.preview_bytes = self.preview_bytes.saturating_sub(old_bytes.len());
            }
        }
        self.preview_bytes += mem;
        self.order.push_back(key.clone());
        self.previews.insert(key, (width, height, rgba));
        self.revision += 1;
        true
    }

    pub fn clear(&mut self) {
        self.previews.clear();
        self.order.clear();
        self.preview_bytes = 0;
        self.revision += 1;
    }
}
