use netdxf::entities::Ole2Frame;
use netdxf_shadow::{ShadowValue, Vec3};
use std::collections::BTreeMap;

/// Extracts a safe, read-only BMP preview from a DXF `OLE2FRAME` compound file without activating
/// any OLE server (`OleRasterPreview.cs`).
pub struct OleRasterPreview;

const OLE_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

impl OleRasterPreview {
    pub const PROPERTY: &'static str = "$oleRasterPreview";
    pub const REFERENCE_PREFIX: &'static str = "data:image/bmp;base64,";
    pub const MAXIMUM_BYTES: usize = 32 * 1024 * 1024;
    pub const MAXIMUM_PIXELS: u64 = 16 * 1024 * 1024;

    /// Reads and validates an embedded BMP preview from `frame`, returning a structured
    /// `ShadowValue` containing `Reference` (`data:image/bmp;base64,...`) and `Corners`,
    /// or `ShadowValue::null()` when no valid preview is present.
    pub fn read(frame: &Ole2Frame) -> ShadowValue {
        let bytes = &frame.binary_data;
        if bytes.len() < 512 || bytes.len() > Self::MAXIMUM_BYTES {
            return ShadowValue::null();
        }
        let Ok((offset, corners)) = Self::read_envelope(bytes, frame) else {
            return ShadowValue::null();
        };
        let Ok(bitmap) = Self::extract_bmp_from_cfb(&bytes[offset..]) else {
            return ShadowValue::null();
        };
        if Self::validate_bitmap(&bitmap).is_err() {
            return ShadowValue::null();
        }
        let mut fields = BTreeMap::new();
        fields.insert(
            "Reference".to_string(),
            ShadowValue::from_string(format!("{}{}", Self::REFERENCE_PREFIX, base64_encode(&bitmap))),
        );
        fields.insert(
            "Corners".to_string(),
            ShadowValue::sequence(
                corners
                    .into_iter()
                    .map(|p| ShadowValue::from_vec3(p, true))
                    .collect(),
            ),
        );
        ShadowValue::Structure(netdxf_shadow::Structure {
            type_name: "netDxf.Shadow.OleRasterPreview".to_string(),
            fields,
        })
    }

    /// Validates an uncompressed BMP/DIB byte buffer (BITMAPFILEHEADER + BITMAPINFOHEADER).
    pub fn validate_bitmap(data: &[u8]) -> Result<(), String> {
        if data.len() < 54 || data[0] != b'B' || data[1] != b'M' {
            return Err("Not a valid BMP header.".into());
        }
        let declared_size = read_u32(data, 2) as usize;
        if declared_size != data.len() {
            return Err("BMP declared size mismatch.".into());
        }
        let header_size = read_u32(data, 14) as usize;
        let pixel_offset = read_u32(data, 10) as usize;
        if !matches!(header_size, 40 | 108 | 124) || 14 + header_size > data.len() {
            return Err("Unsupported DIB header size.".into());
        }
        let width = read_i32(data, 18);
        let height = read_i32(data, 22);
        let abs_h = height.unsigned_abs() as u64;
        if width <= 0
            || width > 16384
            || height == 0
            || abs_h > 16384
            || (width as u64) * abs_h > Self::MAXIMUM_PIXELS
            || read_u16(data, 26) != 1
        {
            return Err("Invalid BMP dimensions or plane count.".into());
        }
        let bits = read_u16(data, 28);
        let compression = read_u32(data, 30);
        if !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32)
            || !(compression == 0 || (compression == 3 && matches!(bits, 16 | 32)))
        {
            return Err("Unsupported BMP bit depth or compression.".into());
        }
        let mut colors = read_u32(data, 46);
        if bits <= 8 {
            if colors > (1u32 << bits) {
                return Err("BMP palette exceeds bit depth.".into());
            }
            if colors == 0 {
                colors = 1u32 << bits;
            }
        }
        let minimum = 14
            + header_size
            + if compression == 3 && header_size == 40 { 12 } else { 0 }
            + (colors as usize) * 4;
        let stride = ((width as u64) * (bits as u64)).div_ceil(32) * 4;
        let byte_count = stride * abs_h;
        if pixel_offset < minimum
            || pixel_offset > data.len()
            || byte_count > (data.len() - pixel_offset) as u64
        {
            return Err("BMP pixel array truncated.".into());
        }
        Ok(())
    }

    fn read_envelope(data: &[u8], frame: &Ole2Frame) -> Result<(usize, [Vec3; 4]), String> {
        let (offset, corners) = if data.starts_with(&OLE_SIGNATURE) {
            let top = frame.upper_left_corner;
            let bottom = frame.lower_right_corner;
            (
                0usize,
                [
                    Vec3::new(top.x, bottom.y, bottom.z),
                    Vec3::new(bottom.x, bottom.y, bottom.z),
                    Vec3::new(bottom.x, top.y, top.z),
                    Vec3::new(top.x, top.y, top.z),
                ],
            )
        } else {
            if data.len() < 106 || (read_u16(data, 0) & 0xff7e) != 0x5500 {
                return Err("Unrecognized OLE2 envelope.".into());
            }
            let mut stored = [Vec3::ZERO; 4];
            for (i, slot) in stored.iter_mut().enumerate() {
                let s = 2 + i * 24;
                *slot = Vec3::new(read_f64(data, s), read_f64(data, s + 8), read_f64(data, s + 16));
            }
            let max_scan = 512.min(data.len().saturating_sub(512));
            let mut found = None;
            for i in 106..=max_scan {
                if data[i..].starts_with(&OLE_SIGNATURE) {
                    if found.is_some() {
                        return Err("Ambiguous OLE2 compound header.".into());
                    }
                    found = Some(i);
                }
            }
            let off = found.ok_or_else(|| "Missing OLE2 compound header.".to_string())?;
            (off, [stored[3], stored[2], stored[1], stored[0]])
        };

        if !corners.iter().all(|p| p.is_finite()) {
            return Err("Non-finite OLE corners.".into());
        }
        let x = corners[1] - corners[0];
        let y = corners[3] - corners[0];
        if x.length() <= 0.0 || y.length() <= 0.0 {
            return Err("Degenerate OLE frame.".into());
        }
        Ok((offset, corners))
    }

    fn extract_bmp_from_cfb(cfb: &[u8]) -> Result<Vec<u8>, String> {
        if cfb.len() < 512 || !cfb.starts_with(&OLE_SIGNATURE) {
            return Err("Not a compound file.".into());
        }
        // Locate embedded BMP payload inside the CFB stream area (after the 512-byte header).
        let payload = &cfb[512..];
        for i in 0..payload.len().saturating_sub(54) {
            if payload[i] == b'B' && payload[i + 1] == b'M' {
                let size = read_u32(payload, i + 2) as usize;
                if size >= 54 && i + size <= payload.len() {
                    let slice = &payload[i..i + size];
                    if Self::validate_bitmap(slice).is_ok() {
                        return Ok(slice.to_vec());
                    }
                }
            }
        }
        Err("No valid BMP stream found in OLE compound file.".into())
    }
}

fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_f64(b: &[u8], off: usize) -> f64 {
    f64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
