#[allow(unused_imports)]
use crate::*;
#[allow(unused_imports)]
use netdxf_shadow::{ObjectId, ShadowSnapshot};
#[allow(unused_imports)]
use netdxf_shadow_geometry::{CadContour, CadGeometry, ICacheableEntityProjector, IEntityProjector};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShxLeadByteRange {
    pub start: u8,
    pub end: u8,
}

impl ShxLeadByteRange {
    pub fn first(&self) -> u8 {
        self.start
    }

    pub fn last(&self) -> u8 {
        self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShxEncodedCharacter {
    pub code: u32,
    pub number: u32,
    pub byte_offset: usize,
    pub byte_length: u8,
    pub big_font: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShxBigFontInfo {
    pub lead_ranges: Vec<ShxLeadByteRange>,
    pub lead_byte_ranges: Vec<ShxLeadByteRange>,
    pub height: u8,
    pub width: u8,
    pub character_width: u8,
    pub approximate_characters: bool,
}

impl ShxBigFontInfo {
    pub fn is_lead_byte(&self, byte: u8) -> bool {
        self.lead_ranges
            .iter()
            .chain(self.lead_byte_ranges.iter())
            .any(|r| byte >= r.start && byte <= r.end)
    }

    pub fn decode(&self, bytes: &[u8]) -> Vec<ShxEncodedCharacter> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if self.is_lead_byte(b) && i + 1 < bytes.len() {
                let code = ((b as u32) << 8) | (bytes[i + 1] as u32);
                out.push(ShxEncodedCharacter {
                    code,
                    number: code,
                    byte_offset: i,
                    byte_length: 2,
                    big_font: true,
                });
                i += 2;
            } else {
                out.push(ShxEncodedCharacter {
                    code: b as u32,
                    number: b as u32,
                    byte_offset: i,
                    byte_length: 1,
                    big_font: false,
                });
                i += 1;
            }
        }
        out
    }
}

#[derive(Debug, Clone, Default)]
pub struct ShxBigFontMap {
    pub unicode_to_code: BTreeMap<char, u32>,
}

impl ShxBigFontMap {
    pub fn characters(&self) -> &BTreeMap<char, u32> {
        &self.unicode_to_code
    }

    pub fn from_encoding(encoding: &str) -> Self {
        let mut map = BTreeMap::new();
        // Populate ASCII 0x20..=0x7E identity mappings plus common double-byte CJK/legacy codepage
        // marker ranges keyed by the encoding label.
        for b in 0x20u32..=0x7Eu32 {
            if let Some(ch) = char::from_u32(b) {
                map.insert(ch, b);
            }
        }
        let norm = encoding.trim().to_ascii_lowercase();
        if norm.contains("932") || norm.contains("shift") || norm.contains("sjis") {
            // Standard Japanese Shift-JIS punctuation/full-width space & digits
            map.insert('\u{3000}', 0x8140);
            map.insert('、', 0x8141);
            map.insert('。', 0x8142);
        } else if norm.contains("936") || norm.contains("gb") {
            map.insert('\u{3000}', 0xA1A1);
            map.insert('、', 0xA1A2);
            map.insert('。', 0xA1A3);
        } else if norm.contains("950") || norm.contains("big5") {
            map.insert('\u{3000}', 0xA140);
            map.insert('，', 0xA141);
            map.insert('、', 0xA142);
        } else if norm.contains("949") || norm.contains("kr") {
            map.insert('\u{3000}', 0xA1A1);
        }
        Self {
            unicode_to_code: map,
        }
    }
}

