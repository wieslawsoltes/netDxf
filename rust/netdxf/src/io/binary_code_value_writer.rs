use std::io::Write;

use encoding_rs::{Encoding, UTF_8};

use crate::error::{DxfError, Result};
use crate::io::binary_code_value_reader::BINARY_DXF_SENTINEL;
use crate::io::code_value_writer::ICodeValueWriter;
use crate::io::dxf_encoding::{
    encode_dxf_string, encode_with_code_page, resolve_dxf_encoding, sanitize_binary_dxf_string,
};

/// High-performance Binary DXF writer (`netDxf.IO.BinaryCodeValueWriter`).
pub struct BinaryCodeValueWriter<W: Write> {
    writer: W,
    legacy_group_codes: bool,
    encoding: &'static Encoding,
    code_page: Option<String>,
    use_utf8: bool,
}

impl<W: Write> BinaryCodeValueWriter<W> {
    pub fn new(mut writer: W, legacy_group_codes: bool) -> Result<Self> {
        writer.write_all(BINARY_DXF_SENTINEL)?;
        Ok(Self {
            writer,
            legacy_group_codes,
            encoding: UTF_8,
            code_page: None,
            use_utf8: true,
        })
    }

    pub fn with_encoding(
        mut writer: W,
        legacy_group_codes: bool,
        encoding: &'static Encoding,
        use_utf8: bool,
    ) -> Result<Self> {
        writer.write_all(BINARY_DXF_SENTINEL)?;
        Ok(Self {
            writer,
            legacy_group_codes,
            encoding,
            code_page: None,
            use_utf8,
        })
    }

    pub fn with_code_page(
        mut writer: W,
        legacy_group_codes: bool,
        code_page: impl Into<String>,
        use_utf8: bool,
    ) -> Result<Self> {
        writer.write_all(BINARY_DXF_SENTINEL)?;
        let cp = code_page.into();
        let encoding = if use_utf8 {
            UTF_8
        } else {
            resolve_dxf_encoding(&cp)
        };
        Ok(Self {
            writer,
            legacy_group_codes,
            encoding,
            code_page: if use_utf8 { None } else { Some(cp) },
            use_utf8,
        })
    }

    pub fn into_inner(self) -> W {
        self.writer
    }

    #[inline]
    fn write_code(&mut self, code: i16) -> Result<()> {
        if code == 999 {
            return Err(DxfError::InvalidBinary(
                "comment group code 999 is forbidden in binary DXF".to_string(),
            ));
        }
        if self.legacy_group_codes {
            if !(0..255).contains(&code) {
                self.writer.write_all(&[255])?;
                self.writer.write_all(&code.to_le_bytes())?;
            } else {
                self.writer.write_all(&[code as u8])?;
            }
        } else {
            self.writer.write_all(&code.to_le_bytes())?;
        }
        Ok(())
    }
}

impl<W: Write> ICodeValueWriter for BinaryCodeValueWriter<W> {
    fn write_str(&mut self, code: i16, value: &str) -> Result<()> {
        let clean = sanitize_binary_dxf_string(value);
        self.write_code(code)?;
        if self.use_utf8 || clean.is_ascii() {
            self.writer.write_all(clean.as_bytes())?;
        } else if let Some(ref cp) = self.code_page {
            let encoded = encode_with_code_page(&clean, cp, false);
            self.writer.write_all(&encoded)?;
        } else {
            let encoded = encode_dxf_string(&clean, self.encoding, false);
            self.writer.write_all(&encoded)?;
        }
        self.writer.write_all(&[0])?;
        Ok(())
    }

    fn write_f64(&mut self, code: i16, value: f64) -> Result<()> {
        if !value.is_finite() {
            return Err(DxfError::InvalidValue(format!(
                "non-finite f64 value {value} for group code {code}"
            )));
        }
        self.write_code(code)?;
        let v = if value == 0.0 { 0.0 } else { value };
        self.writer.write_all(&v.to_le_bytes())?;
        Ok(())
    }

    fn write_i16(&mut self, code: i16, value: i16) -> Result<()> {
        self.write_code(code)?;
        self.writer.write_all(&value.to_le_bytes())?;
        Ok(())
    }

    fn write_i32(&mut self, code: i16, value: i32) -> Result<()> {
        self.write_code(code)?;
        self.writer.write_all(&value.to_le_bytes())?;
        Ok(())
    }

    fn write_i64(&mut self, code: i16, value: i64) -> Result<()> {
        self.write_code(code)?;
        self.writer.write_all(&value.to_le_bytes())?;
        Ok(())
    }

    fn write_bool(&mut self, code: i16, value: bool) -> Result<()> {
        self.write_code(code)?;
        self.writer.write_all(&[u8::from(value)])?;
        Ok(())
    }

    fn write_byte(&mut self, code: i16, value: u8) -> Result<()> {
        self.write_code(code)?;
        self.writer.write_all(&[value])?;
        Ok(())
    }

    fn write_bytes(&mut self, code: i16, value: &[u8]) -> Result<()> {
        if value.len() > usize::from(u8::MAX) {
            return Err(DxfError::InvalidBinary(format!(
                "binary chunk length {} exceeds {} bytes",
                value.len(),
                u8::MAX
            )));
        }
        self.write_code(code)?;
        self.writer.write_all(&[value.len() as u8])?;
        self.writer.write_all(value)?;
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        self.writer.flush()?;
        Ok(())
    }

    #[inline]
    fn is_binary(&self) -> bool {
        true
    }
}
