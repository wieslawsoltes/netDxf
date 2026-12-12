use std::io::Write;

use encoding_rs::{Encoding, UTF_8};

use crate::error::{DxfError, Result};
use crate::io::code_value_reader::encode_hex;
use crate::io::code_value_writer::ICodeValueWriter;
use crate::io::dxf_encoding::{
    encode_dxf_string, encode_with_code_page, resolve_dxf_encoding, sanitize_ascii_dxf_string,
};

/// High-performance ASCII DXF writer (`netDxf.IO.TextCodeValueWriter`).
pub struct TextCodeValueWriter<W: Write> {
    writer: W,
    encoding: &'static Encoding,
    code_page: Option<String>,
    use_utf8: bool,
}

impl<W: Write> TextCodeValueWriter<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            encoding: UTF_8,
            code_page: None,
            use_utf8: true,
        }
    }

    pub fn with_encoding(writer: W, encoding: &'static Encoding, use_utf8: bool) -> Self {
        Self {
            writer,
            encoding,
            code_page: None,
            use_utf8,
        }
    }

    pub fn with_code_page(writer: W, code_page: impl Into<String>, use_utf8: bool) -> Self {
        let cp = code_page.into();
        let encoding = if use_utf8 {
            UTF_8
        } else {
            resolve_dxf_encoding(&cp)
        };
        Self {
            writer,
            encoding,
            code_page: if use_utf8 { None } else { Some(cp) },
            use_utf8,
        }
    }

    pub fn into_inner(self) -> W {
        self.writer
    }
}

impl<W: Write> ICodeValueWriter for TextCodeValueWriter<W> {
    #[inline]
    fn write_str(&mut self, code: i16, value: &str) -> Result<()> {
        let clean = sanitize_ascii_dxf_string(value);
        write!(self.writer, "{code:3}\r\n")?;
        if self.use_utf8 || clean.is_ascii() {
            self.writer.write_all(clean.as_bytes())?;
        } else if let Some(ref cp) = self.code_page {
            let encoded = encode_with_code_page(&clean, cp, false);
            self.writer.write_all(&encoded)?;
        } else {
            let encoded = encode_dxf_string(&clean, self.encoding, false);
            self.writer.write_all(&encoded)?;
        }
        self.writer.write_all(b"\r\n")?;
        Ok(())
    }

    #[inline]
    fn write_f64(&mut self, code: i16, value: f64) -> Result<()> {
        if !value.is_finite() {
            return Err(DxfError::InvalidValue(format!(
                "non-finite f64 value {value} for group code {code}"
            )));
        }
        let v = if value == 0.0 { 0.0 } else { value };
        writeln!(self.writer, "{code:3}\r\n{v}\r")?;
        Ok(())
    }

    #[inline]
    fn write_i16(&mut self, code: i16, value: i16) -> Result<()> {
        writeln!(self.writer, "{code:3}\r\n{value}\r")?;
        Ok(())
    }

    #[inline]
    fn write_i32(&mut self, code: i16, value: i32) -> Result<()> {
        writeln!(self.writer, "{code:3}\r\n{value}\r")?;
        Ok(())
    }

    #[inline]
    fn write_i64(&mut self, code: i16, value: i64) -> Result<()> {
        writeln!(self.writer, "{code:3}\r\n{value}\r")?;
        Ok(())
    }

    #[inline]
    fn write_bool(&mut self, code: i16, value: bool) -> Result<()> {
        let n = u8::from(value);
        writeln!(self.writer, "{code:3}\r\n{n}\r")?;
        Ok(())
    }

    #[inline]
    fn write_byte(&mut self, code: i16, value: u8) -> Result<()> {
        writeln!(self.writer, "{code:3}\r\n{value}\r")?;
        Ok(())
    }

    #[inline]
    fn write_bytes(&mut self, code: i16, value: &[u8]) -> Result<()> {
        let hex = encode_hex(value);
        writeln!(self.writer, "{code:3}\r\n{hex}\r")?;
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        self.writer.flush()?;
        Ok(())
    }
}
