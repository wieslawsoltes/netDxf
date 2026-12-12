use std::io::BufRead;

use encoding_rs::Encoding;

use crate::error::{DxfError, Result};
use crate::io::code_value_reader::{decode_hex, CodeValue, ICodeValueReader};
use crate::io::dxf_encoding::{decode_dxf_escapes, decode_with_code_page};
use crate::io::dxf_group_code::{DxfGroupCode, DxfTagValueType};

/// High-performance ASCII DXF `(group_code, value)` reader (`netDxf.IO.TextCodeValueReader`).
///
/// Reuses internal byte/string buffers across lines to minimize heap allocations.
pub struct TextCodeValueReader<R: BufRead> {
    reader: R,
    encoding: &'static Encoding,
    code_page: Option<String>,
    code: i16,
    value: CodeValue,
    line_number: usize,
    code5_is_string: bool,
    skip_comments: bool,
    lenient: bool,
    raw_fallback: bool,
    decode_escapes: bool,
    eof: bool,
    raw_buf: Vec<u8>,
}

impl<R: BufRead> TextCodeValueReader<R> {
    pub fn new(reader: R, encoding: &'static Encoding) -> Self {
        Self {
            reader,
            encoding,
            code_page: None,
            code: 0,
            value: CodeValue::None,
            line_number: 0,
            code5_is_string: false,
            skip_comments: false,
            lenient: false,
            raw_fallback: false,
            decode_escapes: false,
            eof: false,
            raw_buf: Vec::with_capacity(256),
        }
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

    /// Reads one line terminated by `\r\n`, `\n`, standalone `\r`, or EOF.
    fn read_raw_line(&mut self) -> Result<bool> {
        self.raw_buf.clear();
        let mut saw_any = false;
        loop {
            let avail = self.reader.fill_buf()?;
            if avail.is_empty() {
                return Ok(saw_any);
            }
            saw_any = true;
            if let Some(pos) = avail.iter().position(|&b| b == b'\n' || b == b'\r') {
                let term = avail[pos];
                self.raw_buf.extend_from_slice(&avail[..pos]);
                self.reader.consume(pos + 1);
                if term == b'\r' {
                    let next_buf = self.reader.fill_buf()?;
                    if next_buf.first() == Some(&b'\n') {
                        self.reader.consume(1);
                    }
                }
                return Ok(true);
            }
            let len = avail.len();
            self.raw_buf.extend_from_slice(avail);
            self.reader.consume(len);
        }
    }

    fn read_line_decoded(&mut self) -> Result<Option<String>> {
        if !self.read_raw_line()? {
            return Ok(None);
        }
        // Check BOM on very first line
        if self.line_number == 0 {
            if self.raw_buf.starts_with(&[0x00, 0x00, 0xFE, 0xFF])
                || self.raw_buf.starts_with(&[0xFF, 0xFE, 0x00, 0x00])
                || self.raw_buf.starts_with(&[0xFF, 0xFE])
                || self.raw_buf.starts_with(&[0xFE, 0xFF])
            {
                return Err(DxfError::Parse {
                    line: 1,
                    message: "UTF-16/UTF-32 BOM detected; DXF files must use UTF-8 or ANSI/OEM codepage encoding".to_string(),
                });
            }
            if self.raw_buf.starts_with(&[0xEF, 0xBB, 0xBF]) {
                self.raw_buf.drain(0..3);
            }
        }
        let decoded = if let Some(ref cp) = self.code_page {
            decode_with_code_page(&self.raw_buf, cp)
        } else {
            let (cow, _, _) = self.encoding.decode(&self.raw_buf);
            cow.into_owned()
        };
        self.line_number += 1;
        Ok(Some(decoded))
    }

    fn trim_ascii_ws(s: &str) -> &str {
        s.trim_matches(|c| c == ' ' || c == '\t')
    }

    fn parse_handle(&self, code: i16, s: &str) -> Result<String> {
        let trimmed = Self::trim_ascii_ws(s);
        if trimmed.is_empty() && self.lenient {
            return Ok(String::new());
        }
        if trimmed.is_empty()
            || trimmed.len() > 16
            || !trimmed.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(DxfError::Parse {
                line: self.line_number,
                message: format!("invalid handle '{s}' for group code {code}"),
            });
        }
        let stripped = trimmed.trim_start_matches('0');
        if stripped.is_empty() {
            Ok("0".to_string())
        } else {
            Ok(stripped.to_ascii_uppercase())
        }
    }

    fn parse_f64_tolerant(trimmed: &str) -> Option<f64> {
        if let Ok(v) = trimmed.parse::<f64>() {
            return Some(v);
        }
        // Fortran D/d exponent notation (e.g. 1.5D+02, 2.0d-3)
        if trimmed.bytes().any(|b| b == b'D' || b == b'd') {
            let normalized = trimmed.replace(['D', 'd'], "e");
            if let Ok(v) = normalized.parse::<f64>() {
                return Some(v);
            }
        }
        None
    }

    fn parse_i16_value(&self, code: i16, s: &str) -> Result<i16> {
        let trimmed = Self::trim_ascii_ws(s);
        if let Ok(v) = trimmed.parse::<i16>() {
            return Ok(v);
        }
        if self.lenient && trimmed.contains('.') {
            if let Some(f) = Self::parse_f64_tolerant(trimmed) {
                if f.is_finite() && f.fract() == 0.0 && f >= f64::from(i16::MIN) && f <= f64::from(i16::MAX) {
                    return Ok(f as i16);
                }
            }
        }
        Err(DxfError::Parse {
            line: self.line_number,
            message: format!("invalid i16 value '{s}' for group code {code}"),
        })
    }

    fn parse_i32_value(&self, code: i16, s: &str) -> Result<i32> {
        let trimmed = Self::trim_ascii_ws(s);
        if let Ok(v) = trimmed.parse::<i32>() {
            return Ok(v);
        }
        if self.lenient && trimmed.contains('.') {
            if let Some(f) = Self::parse_f64_tolerant(trimmed) {
                if f.is_finite() && f.fract() == 0.0 && f >= f64::from(i32::MIN) && f <= f64::from(i32::MAX) {
                    return Ok(f as i32);
                }
            }
        }
        Err(DxfError::Parse {
            line: self.line_number,
            message: format!("invalid i32 value '{s}' for group code {code}"),
        })
    }

    fn parse_i64_value(&self, code: i16, s: &str) -> Result<i64> {
        let trimmed = Self::trim_ascii_ws(s);
        if let Ok(v) = trimmed.parse::<i64>() {
            return Ok(v);
        }
        if self.lenient && trimmed.contains('.') {
            if let Some(f) = Self::parse_f64_tolerant(trimmed) {
                if f.is_finite() && f.fract() == 0.0 && f >= (i64::MIN as f64) && f < (i64::MAX as f64) {
                    return Ok(f as i64);
                }
            }
        }
        Err(DxfError::Parse {
            line: self.line_number,
            message: format!("invalid i64 value '{s}' for group code {code}"),
        })
    }

    fn maybe_decode_escapes(&self, code: i16, s: String) -> String {
        if self.decode_escapes && !matches!(code, 0 | 9 | 100 | 102) {
            decode_dxf_escapes(&s)
        } else {
            s
        }
    }

    fn parse_value(&self, code: i16, s: String) -> Result<CodeValue> {
        if code == 5 && self.code5_is_string {
            return Ok(CodeValue::String(self.maybe_decode_escapes(code, s)));
        }
        match self.parse_typed_value(code, &s) {
            Ok(v) => Ok(v),
            Err(_) if self.raw_fallback => {
                Ok(CodeValue::String(self.maybe_decode_escapes(code, s)))
            }
            Err(e) => Err(e),
        }
    }

    fn parse_typed_value(&self, code: i16, s: &str) -> Result<CodeValue> {
        match DxfGroupCode::try_get_value_type(code) {
            Some(DxfTagValueType::String) | None => {
                Ok(CodeValue::String(self.maybe_decode_escapes(code, s.to_string())))
            }
            Some(DxfTagValueType::Handle) => Ok(CodeValue::String(self.parse_handle(code, s)?)),
            Some(DxfTagValueType::Double) => {
                let trimmed = Self::trim_ascii_ws(s);
                let v = Self::parse_f64_tolerant(trimmed).ok_or_else(|| DxfError::Parse {
                    line: self.line_number,
                    message: format!("invalid f64 value '{s}' for group code {code}"),
                })?;
                if !v.is_finite() {
                    return Err(DxfError::Parse {
                        line: self.line_number,
                        message: format!("non-finite f64 value '{s}' for group code {code}"),
                    });
                }
                Ok(CodeValue::Double(v))
            }
            Some(DxfTagValueType::Int16) => Ok(CodeValue::Int16(self.parse_i16_value(code, s)?)),
            Some(DxfTagValueType::Int32) => Ok(CodeValue::Int32(self.parse_i32_value(code, s)?)),
            Some(DxfTagValueType::Int64) => Ok(CodeValue::Int64(self.parse_i64_value(code, s)?)),
            Some(DxfTagValueType::Boolean) => {
                let n = self.parse_i16_value(code, s).map_err(|_| DxfError::Parse {
                    line: self.line_number,
                    message: format!("invalid boolean value '{s}' for group code {code}"),
                })?;
                match n {
                    0 => Ok(CodeValue::Bool(false)),
                    1 => Ok(CodeValue::Bool(true)),
                    _ if self.lenient => Ok(CodeValue::Bool(n != 0)),
                    _ => Err(DxfError::Parse {
                        line: self.line_number,
                        message: format!("out-of-range boolean value '{s}' for group code {code}"),
                    }),
                }
            }
            Some(DxfTagValueType::BinaryData) => {
                let bytes = decode_hex(s).ok_or_else(|| DxfError::Parse {
                    line: self.line_number,
                    message: format!("invalid hex binary chunk for group code {code}"),
                })?;
                Ok(CodeValue::Bytes(bytes))
            }
        }
    }
}

impl<R: BufRead> ICodeValueReader for TextCodeValueReader<R> {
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
        self.line_number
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

    fn set_raw_fallback(&mut self, value: bool) {
        self.raw_fallback = value;
    }

    fn next(&mut self) -> Result<bool> {
        loop {
            let Some(code_line) = self.read_line_decoded()? else {
                self.eof = true;
                return Ok(false);
            };
            if code_line.contains('\0') {
                return Err(DxfError::Parse {
                    line: self.line_number,
                    message: "NUL byte in DXF group code".to_string(),
                });
            }
            let code = code_line.trim().parse::<i16>().map_err(|_| DxfError::Parse {
                line: self.line_number,
                message: format!("invalid DXF group code '{code_line}'"),
            })?;

            let value_line = self.read_line_decoded()?.ok_or(DxfError::UnexpectedEof)?;
            self.code = code;
            // Preserve exact whitespace for text strings (codes 1, 3, 300..309, 999, 1000)
            let preserve_ws = matches!(code, 1 | 3 | 300..=309 | 999 | 1000);
            self.value = if preserve_ws {
                CodeValue::String(self.maybe_decode_escapes(code, value_line))
            } else {
                self.parse_value(code, value_line)?
            };

            if self.skip_comments && self.code == 999 {
                continue;
            }
            return Ok(true);
        }
    }
}
