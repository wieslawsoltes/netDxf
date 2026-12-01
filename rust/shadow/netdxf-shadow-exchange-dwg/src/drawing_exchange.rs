use netdxf::header::DxfVersion;
use netdxf::DxfDocument;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DrawingEncoding {
    #[default]
    DxfAscii,
    Dxf,
    DxfBinary,
    Dwg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawingExchangeLimits {
    pub maximum_input_bytes: usize,
    pub maximum_output_bytes: usize,
    pub maximum_diagnostics: usize,
    pub maximum_blocks: usize,
    pub maximum_entities: usize,
    pub maximum_hatch_seed_points: usize,
}

impl Default for DrawingExchangeLimits {
    fn default() -> Self {
        Self {
            maximum_input_bytes: 20 * 1024 * 1024,
            maximum_output_bytes: 64 * 1024 * 1024,
            maximum_diagnostics: 2_048,
            maximum_blocks: 16_384,
            maximum_entities: 500_000,
            maximum_hatch_seed_points: 100_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawingExchangeDiagnostic {
    pub stage: String,
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DrawingExchangeResult {
    pub content: Vec<u8>,
    pub encoding: DrawingEncoding,
    pub source_version: Option<DxfVersion>,
    pub output_version: Option<DxfVersion>,
    pub entity_count: usize,
    pub named_block_count: usize,
    pub diagnostics: Vec<DrawingExchangeDiagnostic>,
}

#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("{message}")]
pub struct DrawingExchangeException {
    pub message: String,
    pub diagnostics: Vec<DrawingExchangeDiagnostic>,
}

/// Configuration for invoking an external DWG-to-DXF CLI converter (e.g., LibreDWG `dwg2dxf`
/// or ODA File Converter) with `{input}` / `{output}` placeholders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DwgConverterConfig {
    pub executable: String,
    pub args_template: Vec<String>,
    pub output_extension: String,
}

impl DwgConverterConfig {
    pub fn libre_dwg() -> Self {
        Self {
            executable: "dwg2dxf".to_string(),
            args_template: vec!["-o".to_string(), "{output}".to_string(), "{input}".to_string()],
            output_extension: "dxf".to_string(),
        }
    }

    pub fn custom(executable: impl Into<String>, args_template: Vec<String>) -> Self {
        Self {
            executable: executable.into(),
            args_template,
            output_extension: "dxf".to_string(),
        }
    }
}

/// Bounded DXF/DWG exchange converter built on `netdxf`.
#[derive(Debug, Clone, Default)]
pub struct DrawingExchange {
    pub limits: DrawingExchangeLimits,
}

impl DrawingExchange {
    pub fn new(limits: DrawingExchangeLimits) -> Self {
        Self { limits }
    }

    #[inline]
    pub fn provider(&self) -> &'static str {
        "netdxf"
    }

    pub fn read(&self, data: &[u8]) -> Result<DxfDocument, DrawingExchangeException> {
        self.load_dxf(data)
    }

    pub fn write(
        &self,
        doc: &mut DxfDocument,
        encoding: DrawingEncoding,
        version: Option<DxfVersion>,
    ) -> Result<DrawingExchangeResult, DrawingExchangeException> {
        self.export_dxf(doc, encoding, version)
    }

    pub fn read_byte(data: &[u8], offset: usize) -> Option<u8> {
        data.get(offset).copied()
    }

    pub fn write_byte(buf: &mut Vec<u8>, byte: u8) {
        buf.push(byte);
    }

    pub fn seek(offset: usize, len: usize) -> usize {
        offset.min(len)
    }

    pub fn set_length(buf: &mut Vec<u8>, new_len: usize) {
        buf.resize(new_len, 0);
    }

    pub fn detect_encoding(data: &[u8]) -> DrawingEncoding {
        if data.starts_with(b"AC10") && !data.starts_with(b"AutoCAD Binary DXF") {
            DrawingEncoding::Dwg
        } else if data.starts_with(b"AutoCAD Binary DXF") {
            DrawingEncoding::DxfBinary
        } else {
            DrawingEncoding::DxfAscii
        }
    }

    #[inline]
    pub fn is_dwg(data: &[u8]) -> bool {
        Self::detect_encoding(data) == DrawingEncoding::Dwg
    }

    pub fn write_versions() -> &'static [DxfVersion] {
        &[
            DxfVersion::AutoCad12,
            DxfVersion::AutoCad2000,
            DxfVersion::AutoCad2004,
            DxfVersion::AutoCad2007,
            DxfVersion::AutoCad2010,
            DxfVersion::AutoCad2013,
            DxfVersion::AutoCad2018,
        ]
    }

    pub fn convert(
        &self,
        data: &[u8],
        target_encoding: DrawingEncoding,
        target_version: Option<DxfVersion>,
    ) -> Result<DrawingExchangeResult, DrawingExchangeException> {
        let mut doc = self.load_dxf(data)?;
        self.export_dxf(&mut doc, target_encoding, target_version)
    }

    pub fn load_dxf(&self, data: &[u8]) -> Result<DxfDocument, DrawingExchangeException> {
        if data.len() > self.limits.maximum_input_bytes {
            return Err(DrawingExchangeException {
                message: "Drawing input exceeds configured byte limit.".into(),
                diagnostics: vec![DrawingExchangeDiagnostic {
                    stage: "Load".into(),
                    kind: "LimitExceeded".into(),
                    message: format!("{} bytes exceeds limit", data.len()),
                }],
            });
        }
        DxfDocument::load_from_reader(std::io::Cursor::new(data)).map_err(|e| DrawingExchangeException {
            message: e.to_string(),
            diagnostics: vec![DrawingExchangeDiagnostic {
                stage: "Load".into(),
                kind: "DxfReadError".into(),
                message: e.to_string(),
            }],
        })
    }

    pub fn export_dxf(
        &self,
        doc: &mut DxfDocument,
        encoding: DrawingEncoding,
        version: Option<DxfVersion>,
    ) -> Result<DrawingExchangeResult, DrawingExchangeException> {
        if let Some(ver) = version {
            doc.drawing_variables.acad_ver = ver;
        }
        let is_binary = matches!(encoding, DrawingEncoding::DxfBinary);
        let mut buf = Vec::new();
        doc.save_to_writer(&mut buf, is_binary)
            .map_err(|e| DrawingExchangeException {
                message: e.to_string(),
                diagnostics: vec![DrawingExchangeDiagnostic {
                    stage: "Export".into(),
                    kind: "DxfWriteError".into(),
                    message: e.to_string(),
                }],
            })?;
        if buf.len() > self.limits.maximum_output_bytes {
            return Err(DrawingExchangeException {
                message: "Drawing output exceeds configured byte limit.".into(),
                diagnostics: Vec::new(),
            });
        }
        Ok(DrawingExchangeResult {
            content: buf,
            encoding,
            source_version: Some(doc.drawing_variables.acad_ver),
            output_version: Some(doc.drawing_variables.acad_ver),
            entity_count: doc.entities.len(),
            named_block_count: doc.blocks.len(),
            diagnostics: Vec::new(),
        })
    }

    /// Converts a binary `.dwg` buffer to a [`DxfDocument`] by invoking a configured external
    /// converter CLI (e.g. LibreDWG `dwg2dxf` or ODA File Converter) inside an isolated temporary
    /// directory while enforcing [`DrawingExchangeLimits`].
    pub fn convert_dwg_via_cli(
        &self,
        dwg_bytes: &[u8],
        config: &DwgConverterConfig,
    ) -> Result<DxfDocument, DrawingExchangeException> {
        if dwg_bytes.len() > self.limits.maximum_input_bytes {
            return Err(DrawingExchangeException {
                message: "DWG input exceeds configured byte limit.".into(),
                diagnostics: vec![DrawingExchangeDiagnostic {
                    stage: "DwgConvert".into(),
                    kind: "LimitExceeded".into(),
                    message: format!("{} bytes exceeds limit", dwg_bytes.len()),
                }],
            });
        }
        if !Self::is_dwg(dwg_bytes) {
            return Err(DrawingExchangeException {
                message: "Input buffer does not start with a valid AC10xx DWG header.".into(),
                diagnostics: vec![DrawingExchangeDiagnostic {
                    stage: "DwgConvert".into(),
                    kind: "InvalidHeader".into(),
                    message: "Expected AC10xx signature".into(),
                }],
            });
        }

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let work_dir = std::env::temp_dir().join(format!(
            "netdxf_dwg_exchange_{}_{}",
            std::process::id(),
            stamp
        ));
        std::fs::create_dir_all(&work_dir).map_err(|e| DrawingExchangeException {
            message: format!("Failed to create DWG exchange temp dir: {e}"),
            diagnostics: Vec::new(),
        })?;

        let input_path = work_dir.join("input.dwg");
        let output_path = work_dir.join(format!("output.{}", config.output_extension));

        let run_res = (|| -> Result<DxfDocument, DrawingExchangeException> {
            std::fs::write(&input_path, dwg_bytes).map_err(|e| DrawingExchangeException {
                message: format!("Failed to stage input DWG: {e}"),
                diagnostics: Vec::new(),
            })?;

            let in_str = input_path.to_string_lossy();
            let out_str = output_path.to_string_lossy();
            let args: Vec<String> = config
                .args_template
                .iter()
                .map(|a| a.replace("{input}", &in_str).replace("{output}", &out_str))
                .collect();

            let status = std::process::Command::new(&config.executable)
                .args(&args)
                .output()
                .map_err(|e| DrawingExchangeException {
                    message: format!(
                        "Failed to launch DWG converter '{}': {e}",
                        config.executable
                    ),
                    diagnostics: vec![DrawingExchangeDiagnostic {
                        stage: "DwgConvert".into(),
                        kind: "ConverterLaunchError".into(),
                        message: e.to_string(),
                    }],
                })?;

            if !status.status.success() {
                let stderr = String::from_utf8_lossy(&status.stderr).trim().to_string();
                return Err(DrawingExchangeException {
                    message: format!(
                        "DWG converter '{}' exited with status {}: {}",
                        config.executable, status.status, stderr
                    ),
                    diagnostics: vec![DrawingExchangeDiagnostic {
                        stage: "DwgConvert".into(),
                        kind: "ConverterFailed".into(),
                        message: stderr,
                    }],
                });
            }

            let dxf_bytes = std::fs::read(&output_path).map_err(|e| DrawingExchangeException {
                message: format!("DWG converter did not produce expected DXF output: {e}"),
                diagnostics: vec![DrawingExchangeDiagnostic {
                    stage: "DwgConvert".into(),
                    kind: "MissingOutput".into(),
                    message: e.to_string(),
                }],
            })?;
            self.load_dxf(&dxf_bytes)
        })();

        let _ = std::fs::remove_dir_all(&work_dir);
        run_res
    }
}
