use std::io::{BufRead, Read, Seek, SeekFrom};

use encoding_rs::Encoding;

use crate::error::{DxfError, Result};
use crate::io::code_value_reader::{CodeValue, ICodeValueReader};
use crate::io::dxf_encoding::{decode_dxf_escapes, decode_with_code_page};
use crate::io::dxf_group_code::{DxfGroupCode, DxfTagValueType};

/// Standard 22-byte AutoCAD Binary DXF file sentinel.
pub const BINARY_DXF_SENTINEL: &[u8; 22] = b"AutoCAD Binary DXF\r\n\x1a\0";

/// High-performance Binary DXF reader (`netDxf.IO.BinaryCodeValueReader`).
pub struct BinaryCodeValueReader<R: BufRead> {
    reader: R,
    encoding: &'static Encoding,
    code_page: Option<String>,
    legacy_group_codes: bool,
    code: i16,
    value: CodeValue,
    bytes_read: usize,
    code5_is_string: bool,
    skip_comments: bool,
    lenient: bool,
    decode_escapes: bool,
    eof: bool,
    str_buf: Vec<u8>,
}

impl<R: BufRead> BinaryCodeValueReader<R> {
    pub fn new(mut reader: R, encoding: &'static Encoding, legacy_group_codes: bool) -> Result<Self> {
        let mut sentinel = [0u8; 22];
        reader.read_exact(&mut sentinel).map_err(|_| {
            DxfError::InvalidBinary("incomplete 22-byte binary DXF sentinel".to_string())
        })?;
        if &sentinel != BINARY_DXF_SENTINEL {
            return Err(DxfError::InvalidBinary(
                "invalid binary DXF sentinel".to_string(),
            ));
        }
        Ok(Self {
            reader,
            encoding,
            code_page: None,
            legacy_group_codes,
            code: 0,
            value: CodeValue::None,
            bytes_read: 22,
            code5_is_string: false,
            skip_comments: false,
            lenient: false,
            decode_escapes: false,
            eof: false,
            str_buf: Vec::with_capacity(256),
        })
    }

    pub fn set_encoding(&mut self, encoding: &'static Encoding) {
        self.encoding = encoding;
    }

    pub fn set_code_page(&mut self, code_page: Option<String>) {
        self.code_page = code_page;
    }

    pub fn set_lenient(&mut self, lenient: bool) {
        self.lenient = lenient;
    }

    pub fn set_decode_escapes(&mut self, decode_escapes: bool) {
        self.decode_escapes = decode_escapes;
    }

    /// Probes a binary DXF stream right after its 22-byte sentinel to detect R12/R13
    /// 1-byte legacy group codes (`bytes[22] == 0 && bytes[23] != 0`).
    /// Always restores the stream position.
    pub fn detect_legacy_group_codes<S: Read + Seek>(stream: &mut S) -> Result<bool> {
        let start = stream.stream_position()?;
        let mut head = [0u8; 24];
        let mut read_len = 0usize;
        while read_len < head.len() {
            let n = stream.read(&mut head[read_len..])?;
            if n == 0 {
                break;
            }
            read_len += n;
        }
        stream.seek(SeekFrom::Start(start))?;
        Ok(read_len >= 24
            && &head[..22] == BINARY_DXF_SENTINEL
            && head[22] == 0
            && head[23] != 0)
    }

    fn read_null_terminated_string(&mut self) -> Result<String> {
        self.str_buf.clear();
        let n = self.reader.read_until(0, &mut self.str_buf)?;
        if n == 0 || self.str_buf.last() != Some(&0) {
            return Err(DxfError::UnexpectedEof);
        }
        self.bytes_read += n;
        self.str_buf.pop();
        if let Some(ref cp) = self.code_page {
            Ok(decode_with_code_page(&self.str_buf, cp))
        } else {
            let (cow, _, _) = self.encoding.decode(&self.str_buf);
            Ok(cow.into_owned())
        }
    }

    fn maybe_decode_escapes(&self, code: i16, s: String) -> String {
        if self.decode_escapes && !matches!(code, 0 | 9 | 100 | 102) {
            decode_dxf_escapes(&s)
        } else {
            s
        }
    }

    fn parse_handle(&self, code: i16, s: &str) -> Result<String> {
        let trimmed = s.trim_matches(|c| c == ' ' || c == '\t');
        if trimmed.is_empty() && self.lenient {
            return Ok(String::new());
        }
        if trimmed.is_empty()
            || trimmed.len() > 16
            || !trimmed.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(DxfError::InvalidBinary(format!(
                "invalid handle '{s}' for group code {code} at byte offset {}",
                self.bytes_read
            )));
        }
        let stripped = trimmed.trim_start_matches('0');
        if stripped.is_empty() {
            Ok("0".to_string())
        } else {
            Ok(stripped.to_ascii_uppercase())
        }
    }

    fn read_u8(&mut self) -> Result<u8> {
        let mut b = [0u8; 1];
        self.reader.read_exact(&mut b)?;
        self.bytes_read += 1;
        Ok(b[0])
    }

    fn read_i16(&mut self) -> Result<i16> {
        let mut b = [0u8; 2];
        self.reader.read_exact(&mut b)?;
        self.bytes_read += 2;
        Ok(i16::from_le_bytes(b))
    }

    fn read_i32(&mut self) -> Result<i32> {
        let mut b = [0u8; 4];
        self.reader.read_exact(&mut b)?;
        self.bytes_read += 4;
        Ok(i32::from_le_bytes(b))
    }

    fn read_i64(&mut self) -> Result<i64> {
        let mut b = [0u8; 8];
        self.reader.read_exact(&mut b)?;
        self.bytes_read += 8;
        Ok(i64::from_le_bytes(b))
    }

    fn read_f64(&mut self) -> Result<f64> {
        let mut b = [0u8; 8];
        self.reader.read_exact(&mut b)?;
        self.bytes_read += 8;
        let v = f64::from_le_bytes(b);
        if !v.is_finite() {
            return Err(DxfError::InvalidBinary(format!(
                "non-finite f64 at byte offset {}",
                self.bytes_read
            )));
        }
        Ok(v)
    }

    fn read_binary_chunk(&mut self) -> Result<Vec<u8>> {
        let len = self.read_u8()? as usize;
        let mut buf = vec![0u8; len];
        self.reader.read_exact(&mut buf)?;
        self.bytes_read += len;
        Ok(buf)
    }
}

impl<R: BufRead> ICodeValueReader for BinaryCodeValueReader<R> {
    #[inline]
    fn code(&self) -> i16 {
        self.code
    }

    #[inline]
    fn value(&self) -> &CodeValue {
        &self.value
    }

    #[inline]
    fn current_position(&self) -> usize {
        self.bytes_read
    }

    #[inline]
    fn is_eof(&self) -> bool {
        self.eof
    }

    fn set_code5_is_string(&mut self, value: bool) {
        self.code5_is_string = value;
    }

    fn set_skip_comments(&mut self, value: bool) {
        self.skip_comments = value;
    }

    fn next(&mut self) -> Result<bool> {
        loop {
            // Check for clean EOF
            if self.reader.fill_buf()?.is_empty() {
                self.eof = true;
                return Ok(false);
            }
            let code = if self.legacy_group_codes {
                let b = self.read_u8()?;
                if b == 255 {
                    let extended = self.read_i16()?;
                    if (0..255).contains(&extended) {
                        return Err(DxfError::InvalidBinary(format!(
                            "legacy binary DXF 255 escape requires group code < 0 or >= 255, got {extended} at byte offset {}",
                            self.bytes_read
                        )));
                    }
                    extended
                } else {
                    b as i16
                }
            } else {
                self.read_i16()?
            };
            self.code = code;

            if code == 999 {
                return Err(DxfError::InvalidBinary(format!(
                    "comment group code 999 is not valid in binary DXF at byte offset {}",
                    self.bytes_read
                )));
            }
            if code == 5 && self.code5_is_string {
                let s = self.read_null_terminated_string()?;
                self.value = CodeValue::String(self.maybe_decode_escapes(code, s));
            } else {
                self.value = match DxfGroupCode::try_get_value_type(code) {
                    Some(DxfTagValueType::String) => {
                        let s = self.read_null_terminated_string()?;
                        CodeValue::String(self.maybe_decode_escapes(code, s))
                    }
                    None => {
                        return Err(DxfError::InvalidBinary(format!(
                            "unknown binary DXF group code {code} at byte offset {}",
                            self.bytes_read
                        )));
                    }
                    Some(DxfTagValueType::Handle) => {
                        let raw = self.read_null_terminated_string()?;
                        CodeValue::String(self.parse_handle(code, &raw)?)
                    }
                    Some(DxfTagValueType::Double) => CodeValue::Double(self.read_f64()?),
                    Some(DxfTagValueType::Int16) => CodeValue::Int16(self.read_i16()?),
                    Some(DxfTagValueType::Int32) => CodeValue::Int32(self.read_i32()?),
                    Some(DxfTagValueType::Int64) => CodeValue::Int64(self.read_i64()?),
                    Some(DxfTagValueType::Boolean) => match self.read_u8()? {
                        0 => CodeValue::Bool(false),
                        1 => CodeValue::Bool(true),
                        other if self.lenient => CodeValue::Bool(other != 0),
                        other => {
                            return Err(DxfError::InvalidBinary(format!(
                                "invalid boolean byte {other} for group code {code} at byte offset {}",
                                self.bytes_read
                            )));
                        }
                    },
                    Some(DxfTagValueType::BinaryData) => {
                        CodeValue::Bytes(self.read_binary_chunk()?)
                    }
                };
            }

            if self.skip_comments && self.code == 999 {
                continue;
            }
            return Ok(true);
        }
    }
}
