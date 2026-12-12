use std::io::{BufReader, Cursor, Read, Seek, SeekFrom, Write};

use crate::aci_color::AciColor;
use crate::blocks::{Block, BlockTypeFlags};
use crate::coordinate_system::CoordinateSystem;
use crate::dxf_document::DxfDocument;
use crate::dxf_object::DxfObject;
use crate::dxf_object_code::DxfObjectCode;
use crate::entities::*;
use crate::error::Result;
use crate::header::{AttMode, DxfVersion, PointShape};
use crate::io::binary_code_value_reader::{BinaryCodeValueReader, BINARY_DXF_SENTINEL};
use crate::io::binary_code_value_writer::BinaryCodeValueWriter;
use crate::io::code_value_reader::ICodeValueReader;
use crate::io::code_value_writer::ICodeValueWriter;
use crate::io::dxf_encoding::resolve_dxf_encoding;
use crate::io::text_code_value_reader::TextCodeValueReader;
use crate::io::text_code_value_writer::TextCodeValueWriter;
use crate::lineweight::Lineweight;
use crate::math_helper::MathHelper;
use crate::tables::*;
use crate::transparency::Transparency;
use crate::units::{AngleDirection, AngleUnitType, LinearUnitType};
use crate::vector2::Vector2;
use crate::vector3::Vector3;
use crate::x_data::XData;
use crate::x_data_code::XDataCode;
use crate::x_data_record::{XDataRecord, XDataValue};

#[derive(Clone, Copy, PartialEq, Eq)]
enum R12CommonResult {
    Unhandled,
    Handled,
    XDataConsumed,
}

/// R12 (`AC1009`) DXF reader and writer (`netDxf.IO.DxfR12Codec`).
///
/// Supports reading and exporting R12-compatible ASCII and Binary DXF drawings without
/// subclass markers (`100`) or modern `OBJECTS` / `CLASSES` sections, converting `Polyline2D`
/// to R12 `POLYLINE`/`VERTEX`/`SEQEND`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DxfR12Codec {
    pub code_page: String,
}

impl Default for DxfR12Codec {
    fn default() -> Self {
        Self::create()
    }
}

impl DxfR12Codec {
    pub fn create() -> Self {
        Self {
            code_page: "ANSI_1252".to_string(),
        }
    }

    pub fn create_with_code_page(code_page: &str) -> Self {
        Self {
            code_page: if code_page.trim().is_empty() {
                "ANSI_1252".to_string()
            } else {
                code_page.trim().to_string()
            },
        }
    }

    pub fn resolve_encoding(code_page: &str) -> &'static encoding_rs::Encoding {
        resolve_dxf_encoding(code_page)
    }

    pub fn save(doc: &DxfDocument, path: impl AsRef<std::path::Path>) -> Result<()> {
        let bytes = Self::write_to_bytes(doc)?;
        std::fs::write(path, bytes)?;
        Ok(())
    }

    pub fn save_with_code_page(
        doc: &DxfDocument,
        path: impl AsRef<std::path::Path>,
        code_page: &str,
    ) -> Result<()> {
        let bytes = Self::write_to_bytes_with_code_page(doc, code_page)?;
        std::fs::write(path, bytes)?;
        Ok(())
    }

    pub fn write_to_bytes_with_code_page(doc: &DxfDocument, code_page: &str) -> Result<Vec<u8>> {
        let mut buf = Vec::with_capacity(8192);
        Self::write_with_code_page(doc, &mut buf, code_page)?;
        Ok(buf)
    }

    /// Exports a `DxfDocument` as an R12 (`AC1009`) Binary DXF byte buffer using legacy 8-bit group codes.
    pub fn write_to_bytes_binary(doc: &DxfDocument) -> Result<Vec<u8>> {
        let mut buf = Vec::with_capacity(8192);
        Self::write_stream(doc, &mut buf, true)?;
        Ok(buf)
    }

    /// Exports a `DxfDocument` as an R12 (`AC1009`) ASCII or Binary DXF stream.
    pub fn write_stream<W: Write>(doc: &DxfDocument, writer: W, is_binary: bool) -> Result<()> {
        Self::write_stream_with_code_page(doc, writer, &doc.drawing_variables.dwg_code_page, is_binary)
    }

    pub fn write_stream_with_code_page<W: Write>(
        doc: &DxfDocument,
        writer: W,
        code_page: &str,
        is_binary: bool,
    ) -> Result<()> {
        let cp = if code_page.trim().is_empty() {
            "ANSI_1252"
        } else {
            code_page.trim()
        };
        if is_binary {
            let mut bw = BinaryCodeValueWriter::with_code_page(writer, true, cp, false)?;
            Self::write_r12_document(doc, &mut bw, cp)?;
            bw.flush()
        } else {
            let mut tw = TextCodeValueWriter::with_code_page(writer, cp, false);
            Self::write_r12_document(doc, &mut tw, cp)?;
            tw.flush()
        }
    }

    pub fn read_entities(bytes: &[u8]) -> Result<Vec<EntityObject>> {
        let doc = Self::read_from_bytes(bytes)?;
        Ok(doc.entities.iter().cloned().collect())
    }

    /// Exports a `DxfDocument` as an R12 (`AC1009`) ASCII DXF byte buffer.
    pub fn write_to_bytes(doc: &DxfDocument) -> Result<Vec<u8>> {
        Self::write_to_bytes_with_code_page(doc, &doc.drawing_variables.dwg_code_page)
    }

    /// Exports a `DxfDocument` as an R12 (`AC1009`) ASCII DXF stream.
    pub fn write<W: Write>(doc: &DxfDocument, writer: W) -> Result<()> {
        Self::write_with_code_page(doc, writer, &doc.drawing_variables.dwg_code_page)
    }

    pub fn write_with_code_page<W: Write>(
        doc: &DxfDocument,
        writer: W,
        code_page: &str,
    ) -> Result<()> {
        Self::write_stream_with_code_page(doc, writer, code_page, false)
    }

    fn write_r12_document(
        doc: &DxfDocument,
        w: &mut dyn ICodeValueWriter,
        cp: &str,
    ) -> Result<()> {
        let hv = &doc.drawing_variables;
        // HEADER
        w.write_str(0, DxfObjectCode::BEGIN_SECTION)?;
        w.write_str(2, DxfObjectCode::HEADER_SECTION)?;
        w.write_str(9, "$ACADVER")?;
        w.write_str(1, "AC1009")?;
        w.write_str(9, "$DWGCODEPAGE")?;
        w.write_str(3, cp)?;
        w.write_str(9, "$INSBASE")?;
        w.write_f64(10, hv.ins_base.x)?;
        w.write_f64(20, hv.ins_base.y)?;
        w.write_f64(30, hv.ins_base.z)?;
        w.write_str(9, "$LTSCALE")?;
        w.write_f64(40, hv.lt_scale)?;
        w.write_str(9, "$CECOLOR")?;
        w.write_i16(62, hv.ce_color.index)?;
        w.write_str(9, "$CELTYPE")?;
        w.write_str(6, &hv.ce_ltype)?;
        w.write_str(9, "$CLAYER")?;
        w.write_str(8, &hv.c_layer)?;
        w.write_str(9, "$TEXTSTYLE")?;
        w.write_str(7, &hv.text_style)?;
        w.write_str(9, "$DIMSTYLE")?;
        w.write_str(2, &hv.dim_style)?;
        w.write_str(9, "$PDMODE")?;
        w.write_i16(70, hv.pd_mode as i16)?;
        w.write_str(9, "$PDSIZE")?;
        w.write_f64(40, hv.pd_size)?;
        w.write_str(9, "$ANGBASE")?;
        w.write_f64(50, hv.angbase)?;
        w.write_str(9, "$ANGDIR")?;
        w.write_i16(70, hv.angdir as i16)?;
        w.write_str(9, "$ATTMODE")?;
        w.write_i16(70, hv.att_mode as i16)?;
        w.write_str(9, "$AUNITS")?;
        w.write_i16(70, hv.a_units as i16)?;
        w.write_str(9, "$AUPREC")?;
        w.write_i16(70, hv.a_uprec)?;
        w.write_str(9, "$LUNITS")?;
        w.write_i16(70, hv.l_units as i16)?;
        w.write_str(9, "$LUPREC")?;
        w.write_i16(70, hv.l_uprec)?;
        w.write_str(9, "$MIRRTEXT")?;
        w.write_i16(70, i16::from(hv.mirr_text))?;
        w.write_str(9, "$PLINEGEN")?;
        w.write_i16(70, hv.p_line_gen)?;
        w.write_str(9, "$PSLTSCALE")?;
        w.write_i16(70, hv.ps_lt_scale)?;
        w.write_str(9, "$SPLINESEGS")?;
        w.write_i16(70, hv.spline_segs)?;
        w.write_str(9, "$SURFU")?;
        w.write_i16(70, hv.surf_u)?;
        w.write_str(9, "$SURFV")?;
        w.write_i16(70, hv.surf_v)?;
        w.write_str(9, "$TEXTSIZE")?;
        w.write_f64(40, hv.text_size)?;
        w.write_str(9, "$UCSORG")?;
        w.write_f64(10, hv.ucs_org.x)?;
        w.write_f64(20, hv.ucs_org.y)?;
        w.write_f64(30, hv.ucs_org.z)?;
        w.write_str(9, "$UCSXDIR")?;
        w.write_f64(10, hv.ucs_x_dir.x)?;
        w.write_f64(20, hv.ucs_x_dir.y)?;
        w.write_f64(30, hv.ucs_x_dir.z)?;
        w.write_str(9, "$UCSYDIR")?;
        w.write_f64(10, hv.ucs_y_dir.x)?;
        w.write_f64(20, hv.ucs_y_dir.y)?;
        w.write_f64(30, hv.ucs_y_dir.z)?;
        if !hv.handle_seed.is_empty() {
            w.write_str(9, "$HANDSEED")?;
            w.write_str(5, &hv.handle_seed)?;
        }
        w.write_str(0, DxfObjectCode::END_SECTION)?;

        // TABLES (VPORT, LTYPE, LAYER, STYLE, VIEW, UCS, APPID, DIMSTYLE)
        w.write_str(0, DxfObjectCode::BEGIN_SECTION)?;
        w.write_str(2, DxfObjectCode::TABLES_SECTION)?;

        // VPORT
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::VPORT_TABLE)?;
        w.write_i16(70, doc.vports.len() as i16)?;
        for vp in doc.vports.iter() {
            w.write_str(0, DxfObjectCode::VPORT)?;
            w.write_str(2, vp.name())?;
            w.write_i16(70, vp.flags)?;
            w.write_f64(10, vp.lower_left_corner.x)?;
            w.write_f64(20, vp.lower_left_corner.y)?;
            w.write_f64(11, vp.upper_right_corner.x)?;
            w.write_f64(21, vp.upper_right_corner.y)?;
            w.write_f64(12, vp.view_center.x)?;
            w.write_f64(22, vp.view_center.y)?;
            w.write_f64(13, vp.snap_base_point.x)?;
            w.write_f64(23, vp.snap_base_point.y)?;
            w.write_f64(14, vp.snap_spacing.x)?;
            w.write_f64(24, vp.snap_spacing.y)?;
            w.write_f64(15, vp.grid_spacing.x)?;
            w.write_f64(25, vp.grid_spacing.y)?;
            w.write_f64(16, vp.direction.x)?;
            w.write_f64(26, vp.direction.y)?;
            w.write_f64(36, vp.direction.z)?;
            w.write_f64(17, vp.target.x)?;
            w.write_f64(27, vp.target.y)?;
            w.write_f64(37, vp.target.z)?;
            w.write_f64(40, vp.view_height)?;
            w.write_f64(41, vp.view_aspect_ratio)?;
            w.write_f64(42, vp.lens_length)?;
            w.write_f64(43, vp.front_clipping_plane)?;
            w.write_f64(44, vp.back_clipping_plane)?;
            w.write_f64(50, vp.snap_rotation_angle)?;
            w.write_f64(51, vp.view_twist_angle)?;
            w.write_i16(71, vp.view_mode_flags)?;
            w.write_i16(72, vp.circle_sides)?;
            w.write_i16(73, i16::from(vp.fast_zoom))?;
            w.write_i16(74, vp.ucs_icon)?;
            w.write_i16(75, i16::from(vp.snap_mode))?;
            w.write_i16(76, i16::from(vp.show_grid))?;
            w.write_i16(77, vp.snap_style_value)?;
            w.write_i16(78, vp.snap_isopair)?;
            Self::write_r12_xdata(&vp.table.object, w)?;
        }
        w.write_str(0, DxfObjectCode::END_TABLE)?;

        // LTYPE
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::LINETYPE_TABLE)?;
        w.write_i16(70, doc.linetypes.len() as i16)?;
        for lt in doc.linetypes.iter() {
            w.write_str(0, DxfObjectCode::LINETYPE)?;
            w.write_str(2, lt.name())?;
            w.write_i16(70, 0)?;
            w.write_str(3, &lt.description)?;
            w.write_i16(72, 65)?;
            w.write_i16(73, lt.segments.len() as i16)?;
            w.write_f64(40, lt.length())?;
            for seg in &lt.segments {
                w.write_f64(49, seg.length())?;
            }
            Self::write_r12_xdata(&lt.table.object, w)?;
        }
        w.write_str(0, DxfObjectCode::END_TABLE)?;

        // LAYER
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::LAYER_TABLE)?;
        w.write_i16(70, doc.layers.len() as i16)?;
        for layer in doc.layers.iter() {
            w.write_str(0, DxfObjectCode::LAYER)?;
            w.write_str(2, layer.name())?;
            w.write_i16(70, layer.flags().bits())?;
            let color_idx = if layer.is_visible {
                layer.color.index.abs()
            } else {
                -layer.color.index.abs()
            };
            w.write_i16(62, color_idx)?;
            w.write_str(6, &layer.linetype)?;
            Self::write_r12_xdata(&layer.table.object, w)?;
        }
        w.write_str(0, DxfObjectCode::END_TABLE)?;

        // STYLE (text styles + shape styles)
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::TEXT_STYLE_TABLE)?;
        w.write_i16(70, (doc.text_styles.len() + doc.shape_styles.len()) as i16)?;
        for ts in doc.text_styles.iter() {
            w.write_str(0, DxfObjectCode::TEXT_STYLE)?;
            w.write_str(2, ts.name())?;
            w.write_i16(70, ts.flags.bits())?;
            w.write_f64(40, ts.height)?;
            w.write_f64(41, ts.width_factor)?;
            w.write_f64(50, ts.oblique_angle)?;
            let mut gen = 0i16;
            if ts.is_backward {
                gen |= 2;
            }
            if ts.is_upside_down {
                gen |= 4;
            }
            w.write_i16(71, gen)?;
            w.write_f64(42, ts.last_height)?;
            w.write_str(3, &ts.font_file)?;
            w.write_str(4, &ts.big_font)?;
            Self::write_r12_xdata(&ts.table.object, w)?;
        }
        for ss in doc.shape_styles.iter() {
            w.write_str(0, DxfObjectCode::TEXT_STYLE)?;
            w.write_str(2, "")?;
            w.write_i16(70, ss.flags | 1)?;
            w.write_f64(40, ss.size)?;
            w.write_f64(41, ss.width_factor)?;
            w.write_f64(50, ss.oblique_angle)?;
            w.write_i16(71, ss.text_generation)?;
            w.write_f64(42, ss.last_height)?;
            w.write_str(3, &ss.file)?;
            w.write_str(4, "")?;
            Self::write_r12_xdata(&ss.table.object, w)?;
        }
        w.write_str(0, DxfObjectCode::END_TABLE)?;

        // VIEW
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::VIEW_TABLE)?;
        w.write_i16(70, doc.views.len() as i16)?;
        for v in doc.views.iter() {
            w.write_str(0, DxfObjectCode::VIEW)?;
            w.write_str(2, v.name())?;
            w.write_i16(70, v.flags)?;
            w.write_f64(40, v.height)?;
            w.write_f64(10, v.view_center_dcs.x)?;
            w.write_f64(20, v.view_center_dcs.y)?;
            w.write_f64(41, v.width)?;
            w.write_f64(11, v.camera.x)?;
            w.write_f64(21, v.camera.y)?;
            w.write_f64(31, v.camera.z)?;
            w.write_f64(12, v.target.x)?;
            w.write_f64(22, v.target.y)?;
            w.write_f64(32, v.target.z)?;
            w.write_f64(42, v.lens_length)?;
            w.write_f64(43, v.front_clipping_plane)?;
            w.write_f64(44, v.back_clipping_plane)?;
            w.write_f64(50, v.rotation)?;
            w.write_i16(71, v.view_mode_flags)?;
            Self::write_r12_xdata(&v.table.object, w)?;
        }
        w.write_str(0, DxfObjectCode::END_TABLE)?;

        // UCS
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::UCS_TABLE)?;
        w.write_i16(70, doc.ucss.len() as i16)?;
        for u in doc.ucss.iter() {
            w.write_str(0, DxfObjectCode::UCS)?;
            w.write_str(2, u.name())?;
            w.write_i16(70, u.flags)?;
            w.write_f64(10, u.origin.x)?;
            w.write_f64(20, u.origin.y)?;
            w.write_f64(30, u.origin.z)?;
            w.write_f64(11, u.x_axis.x)?;
            w.write_f64(21, u.x_axis.y)?;
            w.write_f64(31, u.x_axis.z)?;
            w.write_f64(12, u.y_axis.x)?;
            w.write_f64(22, u.y_axis.y)?;
            w.write_f64(32, u.y_axis.z)?;
            Self::write_r12_xdata(&u.table.object, w)?;
        }
        w.write_str(0, DxfObjectCode::END_TABLE)?;

        // APPID (include any XData app IDs referenced across the document)
        let extra_appids = Self::collect_r12_missing_app_ids(doc);
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::APPLICATION_ID_TABLE)?;
        w.write_i16(70, (doc.application_registries.len() + extra_appids.len()) as i16)?;
        for app in doc.application_registries.iter() {
            w.write_str(0, DxfObjectCode::APP_ID)?;
            w.write_str(2, app.name())?;
            w.write_i16(70, 0)?;
            Self::write_r12_xdata(&app.table.object, w)?;
        }
        for app_name in &extra_appids {
            w.write_str(0, DxfObjectCode::APP_ID)?;
            w.write_str(2, app_name)?;
            w.write_i16(70, 0)?;
        }
        w.write_str(0, DxfObjectCode::END_TABLE)?;

        // DIMSTYLE
        w.write_str(0, DxfObjectCode::TABLE)?;
        w.write_str(2, DxfObjectCode::DIMENSION_STYLE_TABLE)?;
        w.write_i16(70, doc.dimension_styles.len() as i16)?;
        for ds in doc.dimension_styles.iter() {
            w.write_str(0, DxfObjectCode::DIM_STYLE)?;
            w.write_str(2, ds.name())?;
            w.write_i16(70, 0)?;
            if !ds.dim_prefix.is_empty() || !ds.dim_suffix.is_empty() {
                w.write_str(3, &format!("{}<>{}", ds.dim_prefix, ds.dim_suffix))?;
            }
            if !ds.alternate_units.prefix.is_empty() || !ds.alternate_units.suffix.is_empty() {
                w.write_str(
                    4,
                    &format!("{}[]{}", ds.alternate_units.prefix, ds.alternate_units.suffix),
                )?;
            }
            let separate_arrows = ds.dim_arrow1 != ds.dim_arrow2;
            if !separate_arrows {
                if let Some(ref a) = ds.dim_arrow1 {
                    w.write_str(5, a)?;
                }
            } else {
                if let Some(ref a1) = ds.dim_arrow1 {
                    w.write_str(6, a1)?;
                }
                if let Some(ref a2) = ds.dim_arrow2 {
                    w.write_str(7, a2)?;
                }
            }
            w.write_f64(40, ds.dim_scale_overall)?;
            w.write_f64(41, ds.arrow_size)?;
            w.write_f64(42, ds.ext_line_offset)?;
            w.write_f64(43, ds.dim_baseline_spacing)?;
            w.write_f64(44, ds.ext_line_extend)?;
            w.write_f64(45, ds.dim_roundoff)?;
            w.write_f64(46, ds.dim_line_extend)?;
            w.write_f64(47, ds.tolerances.upper_limit)?;
            w.write_f64(48, ds.tolerances.lower_limit)?;
            w.write_f64(140, ds.text_height)?;
            w.write_f64(141, ds.center_mark_size)?;
            w.write_f64(142, ds.tick_size_value)?;
            w.write_f64(143, ds.alternate_units.multiplier)?;
            w.write_f64(144, ds.dim_scale_linear)?;
            w.write_f64(145, ds.dim_tvp)?;
            w.write_f64(146, ds.text_fraction_height_scale)?;
            let dimgap = if ds.tolerances.display_method
                == DimensionStyleTolerancesDisplayMethod::Basic
            {
                -ds.text_offset.abs()
            } else {
                ds.text_offset
            };
            w.write_f64(147, dimgap)?;
            let dimtol = matches!(
                ds.tolerances.display_method,
                DimensionStyleTolerancesDisplayMethod::Symmetrical
                    | DimensionStyleTolerancesDisplayMethod::Deviation
            );
            let dimlim = ds.tolerances.display_method
                == DimensionStyleTolerancesDisplayMethod::Limits;
            w.write_i16(71, i16::from(dimtol))?;
            w.write_i16(72, i16::from(dimlim))?;
            w.write_i16(73, i16::from(ds.text_inside_horizontal))?;
            w.write_i16(74, i16::from(ds.text_outside_horizontal))?;
            w.write_i16(75, i16::from(ds.ext_line1_off))?;
            w.write_i16(76, i16::from(ds.ext_line2_off))?;
            w.write_i16(77, ds.text_vertical_placement as i16)?;
            let mut dimzin: i16 = 0;
            if ds.suppress_zero_feet && !ds.suppress_zero_inches {
                dimzin |= 3;
            } else if !ds.suppress_zero_feet && ds.suppress_zero_inches {
                dimzin |= 2;
            } else if !ds.suppress_zero_feet && !ds.suppress_zero_inches {
                dimzin |= 1;
            }
            if ds.suppress_linear_leading_zeros {
                dimzin |= 4;
            }
            if ds.suppress_linear_trailing_zeros {
                dimzin |= 8;
            }
            w.write_i16(78, dimzin)?;
            w.write_i16(170, i16::from(ds.alternate_units.enabled))?;
            w.write_i16(171, ds.alternate_units.length_precision)?;
            w.write_i16(172, i16::from(ds.fit_dim_line_force))?;
            w.write_i16(173, i16::from(separate_arrows))?;
            w.write_i16(174, i16::from(ds.fit_text_inside))?;
            w.write_i16(175, i16::from(ds.fit_dim_line_inside))?;
            w.write_i16(176, ds.dim_line_color.index)?;
            w.write_i16(177, ds.ext_line_color.index)?;
            w.write_i16(178, ds.text_color.index)?;
            Self::write_r12_xdata(&ds.table.object, w)?;
        }
        w.write_str(0, DxfObjectCode::END_TABLE)?;

        w.write_str(0, DxfObjectCode::END_SECTION)?;

        // BLOCKS
        w.write_str(0, DxfObjectCode::BEGIN_SECTION)?;
        w.write_str(2, DxfObjectCode::BLOCKS_SECTION)?;
        for blk in doc.blocks.iter() {
            let upper = blk.name().to_ascii_uppercase();
            if upper == "*MODEL_SPACE" || upper.starts_with("*PAPER_SPACE") {
                continue;
            }
            w.write_str(0, DxfObjectCode::BEGIN_BLOCK)?;
            w.write_str(8, &blk.layer)?;
            w.write_str(2, blk.name())?;
            let mut flags = blk.flags.bits();
            if !blk.attribute_definitions.is_empty() {
                flags |= BlockTypeFlags::NON_CONSTANT_ATTRIBUTE_DEFINITIONS.bits();
            }
            w.write_i16(70, flags)?;
            w.write_f64(10, blk.origin.x)?;
            w.write_f64(20, blk.origin.y)?;
            w.write_f64(30, blk.origin.z)?;
            w.write_str(3, blk.name())?;
            Self::write_r12_xdata(&blk.table.object, w)?;
            for ent in &blk.entities {
                Self::write_r12_entity(ent, w)?;
            }
            for attdef in blk.attribute_definitions.values() {
                Self::write_r12_attdef(attdef, w)?;
            }
            w.write_str(0, DxfObjectCode::END_BLOCK)?;
            w.write_str(8, &blk.layer)?;
        }
        w.write_str(0, DxfObjectCode::END_SECTION)?;

        // ENTITIES
        w.write_str(0, DxfObjectCode::BEGIN_SECTION)?;
        w.write_str(2, DxfObjectCode::ENTITIES_SECTION)?;
        for ent in doc.entities.iter() {
            Self::write_r12_entity(ent, w)?;
        }
        // Active paper space entities (force 67 = 1)
        if let Some(ps) = doc.blocks.get(Block::PAPER_SPACE_NAME) {
            for ent in &ps.entities {
                if ent.common().is_paper_space {
                    Self::write_r12_entity(ent, w)?;
                } else {
                    let mut ps_ent = ent.clone();
                    ps_ent.common_mut().is_paper_space = true;
                    Self::write_r12_entity(&ps_ent, w)?;
                }
            }
        }
        w.write_str(0, DxfObjectCode::END_SECTION)?;
        w.write_str(0, DxfObjectCode::END_OF_FILE)?;
        Ok(())
    }

    fn collect_r12_missing_app_ids(doc: &DxfDocument) -> Vec<String> {
        use std::collections::HashSet;

        let mut seen: HashSet<String> = HashSet::new();
        let mut extra: Vec<String> = Vec::new();
        for app in doc.application_registries.iter() {
            seen.insert(app.name().trim().to_ascii_uppercase());
        }
        let mut scan_obj = |obj: &DxfObject| {
            for xd in obj.x_data.values() {
                let name = xd.application_registry.trim();
                if !name.is_empty() && seen.insert(name.to_ascii_uppercase()) {
                    extra.push(name.to_string());
                }
            }
        };
        for item in doc.vports.iter() { scan_obj(&item.table.object); }
        for item in doc.linetypes.iter() { scan_obj(&item.table.object); }
        for item in doc.layers.iter() { scan_obj(&item.table.object); }
        for item in doc.text_styles.iter() { scan_obj(&item.table.object); }
        for item in doc.shape_styles.iter() { scan_obj(&item.table.object); }
        for item in doc.views.iter() { scan_obj(&item.table.object); }
        for item in doc.ucss.iter() { scan_obj(&item.table.object); }
        for item in doc.application_registries.iter() { scan_obj(&item.table.object); }
        for item in doc.dimension_styles.iter() { scan_obj(&item.table.object); }
        for blk in doc.blocks.iter() {
            scan_obj(&blk.table.object);
            for ad in blk.attribute_definitions.values() {
                scan_obj(&ad.object);
            }
            for ent in &blk.entities {
                scan_obj(&ent.common().object);
                if let EntityObject::Insert(ins) = ent {
                    for a in &ins.attributes {
                        scan_obj(&a.object);
                    }
                }
            }
        }
        for ent in doc.entities.all() {
            scan_obj(&ent.common().object);
            if let EntityObject::Insert(ins) = ent {
                for a in &ins.attributes {
                    scan_obj(&a.object);
                }
            }
        }
        extra
    }

    fn write_r12_xdata(obj: &DxfObject, w: &mut dyn ICodeValueWriter) -> Result<()> {
        for xd in obj.x_data.values() {
            w.write_str(XDataCode::AppReg.as_i16(), &xd.application_registry)?;
            for rec in &xd.x_data_record {
                let code = rec.code.as_i16();
                match &rec.value {
                    XDataValue::String(s) => w.write_str(code, s)?,
                    XDataValue::Binary(b) => {
                        if b.is_empty() {
                            w.write_bytes(code, &[])?;
                        } else {
                            for chunk in b.chunks(127) {
                                w.write_bytes(code, chunk)?;
                            }
                        }
                    }
                    XDataValue::Real(v) => w.write_f64(code, *v)?,
                    XDataValue::Int16(v) => w.write_i16(code, *v)?,
                    XDataValue::Int32(v) => w.write_i32(code, *v)?,
                }
            }
        }
        Ok(())
    }

    fn read_r12_xdata(reader: &mut dyn ICodeValueReader) -> Result<XData> {
        let app_reg = reader.value().as_str().to_string();
        let mut xdata = XData::new(app_reg);
        while reader.next()? {
            let code = reader.code();
            if !(1000..=1071).contains(&code) || code == 1001 {
                break;
            }
            if let Some(xcode) = XDataCode::from_i16(code) {
                let val = match xcode {
                    XDataCode::BinaryData => XDataValue::Binary(reader.value().as_bytes().to_vec()),
                    XDataCode::Int16 => XDataValue::Int16(reader.value().as_i16()),
                    XDataCode::Int32 => XDataValue::Int32(reader.value().as_i32()),
                    XDataCode::Real
                    | XDataCode::Distance
                    | XDataCode::ScaleFactor
                    | XDataCode::RealX
                    | XDataCode::RealY
                    | XDataCode::RealZ
                    | XDataCode::WorldSpacePositionX
                    | XDataCode::WorldSpacePositionY
                    | XDataCode::WorldSpacePositionZ
                    | XDataCode::WorldSpaceDisplacementX
                    | XDataCode::WorldSpaceDisplacementY
                    | XDataCode::WorldSpaceDisplacementZ
                    | XDataCode::WorldDirectionX
                    | XDataCode::WorldDirectionY
                    | XDataCode::WorldDirectionZ => XDataValue::Real(reader.value().as_f64()),
                    _ => XDataValue::String(reader.value().to_string_value()),
                };
                xdata.x_data_record.push(XDataRecord::new(xcode, val));
            }
        }
        Ok(xdata)
    }

    fn write_r12_common(c: &EntityCommon, w: &mut dyn ICodeValueWriter) -> Result<()> {
        if c.is_paper_space {
            w.write_i16(67, 1)?;
        }
        w.write_str(8, &c.layer)?;
        if !c.linetype.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME) && !c.linetype.is_empty() {
            w.write_str(6, &c.linetype)?;
        }
        if !c.color.is_by_layer() {
            w.write_i16(62, c.color.index)?;
        }
        if (c.linetype_scale - 1.0).abs() > f64::EPSILON {
            w.write_f64(48, c.linetype_scale)?;
        }
        Ok(())
    }

    fn write_r12_normal(normal: Vector3, w: &mut dyn ICodeValueWriter) -> Result<()> {
        if !normal.equals_with(Vector3::UNIT_Z, 1e-12) {
            w.write_f64(210, normal.x)?;
            w.write_f64(220, normal.y)?;
            w.write_f64(230, normal.z)?;
        }
        Ok(())
    }

    fn write_r12_attdef(attdef: &AttributeDefinition, w: &mut dyn ICodeValueWriter) -> Result<()> {
        w.write_str(0, DxfObjectCode::ATTRIBUTE_DEFINITION)?;
        if attdef.is_paper_space {
            w.write_i16(67, 1)?;
        }
        w.write_str(8, &attdef.layer)?;
        if !attdef.linetype.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME) && !attdef.linetype.is_empty() {
            w.write_str(6, &attdef.linetype)?;
        }
        if !attdef.color.is_by_layer() {
            w.write_i16(62, attdef.color.index)?;
        }
        let (ocs, elev) = MathHelper::transform_wcs_to_ocs(attdef.position, attdef.normal);
        w.write_f64(10, ocs.x)?;
        w.write_f64(20, ocs.y)?;
        w.write_f64(30, elev)?;
        w.write_f64(40, attdef.height)?;
        w.write_str(1, &attdef.value)?;
        w.write_str(3, &attdef.prompt)?;
        w.write_str(2, &attdef.tag)?;
        w.write_i16(70, attdef.flags.bits())?;
        if attdef.rotation != 0.0 {
            w.write_f64(50, attdef.rotation)?;
        }
        if (attdef.width_factor - 1.0).abs() > f64::EPSILON {
            w.write_f64(41, attdef.width_factor)?;
        }
        if attdef.oblique_angle != 0.0 {
            w.write_f64(51, attdef.oblique_angle)?;
        }
        w.write_str(7, &attdef.style)?;
        let mut gen = 0i16;
        if attdef.is_backward {
            gen |= 2;
        }
        if attdef.is_upside_down {
            gen |= 4;
        }
        if gen != 0 {
            w.write_i16(71, gen)?;
        }
        let (h_align, v_align) = attdef.alignment.to_dxf_codes();
        if h_align != 0 || v_align != 0 {
            let align2 = attdef.second_alignment_point.unwrap_or(ocs);
            w.write_i16(72, h_align)?;
            w.write_f64(11, align2.x)?;
            w.write_f64(21, align2.y)?;
            w.write_f64(31, elev)?;
            w.write_i16(74, v_align)?;
        }
        Self::write_r12_normal(attdef.normal, w)?;
        Self::write_r12_xdata(&attdef.object, w)?;
        Ok(())
    }

    fn write_r12_attrib(
        attrib: &Attribute,
        force_paper_space: bool,
        w: &mut dyn ICodeValueWriter,
    ) -> Result<()> {
        w.write_str(0, DxfObjectCode::ATTRIBUTE)?;
        if force_paper_space || attrib.is_paper_space {
            w.write_i16(67, 1)?;
        }
        w.write_str(8, &attrib.layer)?;
        if !attrib.linetype.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME) && !attrib.linetype.is_empty() {
            w.write_str(6, &attrib.linetype)?;
        }
        if !attrib.color.is_by_layer() {
            w.write_i16(62, attrib.color.index)?;
        }
        let (ocs, elev) = MathHelper::transform_wcs_to_ocs(attrib.position, attrib.normal);
        w.write_f64(10, ocs.x)?;
        w.write_f64(20, ocs.y)?;
        w.write_f64(30, elev)?;
        w.write_f64(40, attrib.height)?;
        w.write_str(1, &attrib.value)?;
        w.write_str(2, &attrib.tag)?;
        w.write_i16(70, attrib.flags.bits())?;
        if attrib.rotation != 0.0 {
            w.write_f64(50, attrib.rotation)?;
        }
        if (attrib.width_factor - 1.0).abs() > f64::EPSILON {
            w.write_f64(41, attrib.width_factor)?;
        }
        if attrib.oblique_angle != 0.0 {
            w.write_f64(51, attrib.oblique_angle)?;
        }
        w.write_str(7, &attrib.style)?;
        let mut gen = 0i16;
        if attrib.is_backward {
            gen |= 2;
        }
        if attrib.is_upside_down {
            gen |= 4;
        }
        if gen != 0 {
            w.write_i16(71, gen)?;
        }
        let (h_align, v_align) = attrib.alignment.to_dxf_codes();
        if h_align != 0 || v_align != 0 {
            let align2 = attrib.second_alignment_point.unwrap_or(ocs);
            w.write_i16(72, h_align)?;
            w.write_f64(11, align2.x)?;
            w.write_f64(21, align2.y)?;
            w.write_f64(31, elev)?;
            w.write_i16(74, v_align)?;
        }
        Self::write_r12_normal(attrib.normal, w)?;
        Self::write_r12_xdata(&attrib.object, w)?;
        Ok(())
    }

    fn write_r12_entity(ent: &EntityObject, w: &mut dyn ICodeValueWriter) -> Result<()> {
        match ent {
            EntityObject::Point(p) => {
                w.write_str(0, DxfObjectCode::POINT)?;
                Self::write_r12_common(&p.common, w)?;
                w.write_f64(10, p.position.x)?;
                w.write_f64(20, p.position.y)?;
                w.write_f64(30, p.position.z)?;
                if p.thickness != 0.0 {
                    w.write_f64(39, p.thickness)?;
                }
                Self::write_r12_normal(p.common.normal, w)?;
                if p.rotation != 0.0 {
                    w.write_f64(50, p.rotation)?;
                }
                Self::write_r12_xdata(&p.common.object, w)?;
            }
            EntityObject::Line(l) => {
                w.write_str(0, DxfObjectCode::LINE)?;
                Self::write_r12_common(&l.common, w)?;
                if l.thickness != 0.0 {
                    w.write_f64(39, l.thickness)?;
                }
                w.write_f64(10, l.start_point.x)?;
                w.write_f64(20, l.start_point.y)?;
                w.write_f64(30, l.start_point.z)?;
                w.write_f64(11, l.end_point.x)?;
                w.write_f64(21, l.end_point.y)?;
                w.write_f64(31, l.end_point.z)?;
                Self::write_r12_normal(l.common.normal, w)?;
                Self::write_r12_xdata(&l.common.object, w)?;
            }
            EntityObject::Circle(c) => {
                w.write_str(0, DxfObjectCode::CIRCLE)?;
                Self::write_r12_common(&c.common, w)?;
                if c.thickness != 0.0 {
                    w.write_f64(39, c.thickness)?;
                }
                let (ocs, elev) = MathHelper::transform_wcs_to_ocs(c.center, c.common.normal);
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, elev)?;
                w.write_f64(40, c.radius)?;
                Self::write_r12_normal(c.common.normal, w)?;
                Self::write_r12_xdata(&c.common.object, w)?;
            }
            EntityObject::Arc(a) => {
                w.write_str(0, DxfObjectCode::ARC)?;
                Self::write_r12_common(&a.common, w)?;
                if a.thickness != 0.0 {
                    w.write_f64(39, a.thickness)?;
                }
                let (ocs, elev) = MathHelper::transform_wcs_to_ocs(a.center, a.common.normal);
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, elev)?;
                w.write_f64(40, a.radius)?;
                w.write_f64(50, a.start_angle)?;
                w.write_f64(51, a.end_angle)?;
                Self::write_r12_normal(a.common.normal, w)?;
                Self::write_r12_xdata(&a.common.object, w)?;
            }
            EntityObject::Text(t) => {
                w.write_str(0, DxfObjectCode::TEXT)?;
                Self::write_r12_common(&t.common, w)?;
                if t.thickness != 0.0 {
                    w.write_f64(39, t.thickness)?;
                }
                let (ocs, elev) = MathHelper::transform_wcs_to_ocs(t.position, t.common.normal);
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, elev)?;
                w.write_f64(40, t.height)?;
                w.write_str(1, &t.value)?;
                if t.rotation != 0.0 {
                    w.write_f64(50, t.rotation)?;
                }
                if (t.width_factor - 1.0).abs() > f64::EPSILON {
                    w.write_f64(41, t.width_factor)?;
                }
                if t.oblique_angle != 0.0 {
                    w.write_f64(51, t.oblique_angle)?;
                }
                if !t.style.is_empty() {
                    w.write_str(7, &t.style)?;
                }
                let mut gen = 0i16;
                if t.is_backward {
                    gen |= 2;
                }
                if t.is_upside_down {
                    gen |= 4;
                }
                if gen != 0 {
                    w.write_i16(71, gen)?;
                }
                let (h_align, v_align) = t.alignment.to_dxf_codes();
                if h_align != 0 || v_align != 0 {
                    let align2 = t.second_alignment_point.unwrap_or(ocs);
                    w.write_i16(72, h_align)?;
                    w.write_f64(11, align2.x)?;
                    w.write_f64(21, align2.y)?;
                    w.write_f64(31, elev)?;
                    w.write_i16(73, v_align)?;
                }
                Self::write_r12_normal(t.common.normal, w)?;
                Self::write_r12_xdata(&t.common.object, w)?;
            }
            EntityObject::Solid(s) => {
                w.write_str(0, DxfObjectCode::SOLID)?;
                Self::write_r12_common(&s.common, w)?;
                if s.thickness != 0.0 {
                    w.write_f64(39, s.thickness)?;
                }
                w.write_f64(10, s.first_vertex.x)?;
                w.write_f64(20, s.first_vertex.y)?;
                w.write_f64(30, s.elevation)?;
                w.write_f64(11, s.second_vertex.x)?;
                w.write_f64(21, s.second_vertex.y)?;
                w.write_f64(31, s.elevation)?;
                w.write_f64(12, s.third_vertex.x)?;
                w.write_f64(22, s.third_vertex.y)?;
                w.write_f64(32, s.elevation)?;
                w.write_f64(13, s.fourth_vertex.x)?;
                w.write_f64(23, s.fourth_vertex.y)?;
                w.write_f64(33, s.elevation)?;
                Self::write_r12_normal(s.common.normal, w)?;
                Self::write_r12_xdata(&s.common.object, w)?;
            }
            EntityObject::Trace(tr) => {
                w.write_str(0, DxfObjectCode::TRACE)?;
                Self::write_r12_common(&tr.common, w)?;
                if tr.thickness != 0.0 {
                    w.write_f64(39, tr.thickness)?;
                }
                w.write_f64(10, tr.first_vertex.x)?;
                w.write_f64(20, tr.first_vertex.y)?;
                w.write_f64(30, tr.elevation)?;
                w.write_f64(11, tr.second_vertex.x)?;
                w.write_f64(21, tr.second_vertex.y)?;
                w.write_f64(31, tr.elevation)?;
                w.write_f64(12, tr.third_vertex.x)?;
                w.write_f64(22, tr.third_vertex.y)?;
                w.write_f64(32, tr.elevation)?;
                w.write_f64(13, tr.fourth_vertex.x)?;
                w.write_f64(23, tr.fourth_vertex.y)?;
                w.write_f64(33, tr.elevation)?;
                Self::write_r12_normal(tr.common.normal, w)?;
                Self::write_r12_xdata(&tr.common.object, w)?;
            }
            EntityObject::Face3D(f) => {
                w.write_str(0, DxfObjectCode::FACE_3D)?;
                Self::write_r12_common(&f.common, w)?;
                w.write_f64(10, f.first_vertex.x)?;
                w.write_f64(20, f.first_vertex.y)?;
                w.write_f64(30, f.first_vertex.z)?;
                w.write_f64(11, f.second_vertex.x)?;
                w.write_f64(21, f.second_vertex.y)?;
                w.write_f64(31, f.second_vertex.z)?;
                w.write_f64(12, f.third_vertex.x)?;
                w.write_f64(22, f.third_vertex.y)?;
                w.write_f64(32, f.third_vertex.z)?;
                w.write_f64(13, f.fourth_vertex.x)?;
                w.write_f64(23, f.fourth_vertex.y)?;
                w.write_f64(33, f.fourth_vertex.z)?;
                w.write_i16(70, f.edge_flags.bits())?;
                Self::write_r12_xdata(&f.common.object, w)?;
            }
            EntityObject::Shape(s) => {
                w.write_str(0, DxfObjectCode::SHAPE)?;
                Self::write_r12_common(&s.common, w)?;
                if s.thickness != 0.0 {
                    w.write_f64(39, s.thickness)?;
                }
                let (ocs, elev) = MathHelper::transform_wcs_to_ocs(s.position, s.common.normal);
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, elev)?;
                w.write_f64(40, s.size)?;
                w.write_str(2, &s.name)?;
                if s.rotation != 0.0 {
                    w.write_f64(50, s.rotation)?;
                }
                if (s.width_factor - 1.0).abs() > f64::EPSILON {
                    w.write_f64(41, s.width_factor)?;
                }
                if s.oblique_angle != 0.0 {
                    w.write_f64(51, s.oblique_angle)?;
                }
                Self::write_r12_normal(s.common.normal, w)?;
                Self::write_r12_xdata(&s.common.object, w)?;
            }
            EntityObject::Polyline2D(pl) => {
                w.write_str(0, DxfObjectCode::POLYLINE)?;
                Self::write_r12_common(&pl.common, w)?;
                w.write_i16(66, 1)?;
                w.write_f64(10, 0.0)?;
                w.write_f64(20, 0.0)?;
                w.write_f64(30, pl.elevation)?;
                if pl.thickness != 0.0 {
                    w.write_f64(39, pl.thickness)?;
                }
                if !MathHelper::is_zero(pl.legacy_default_start_width) {
                    w.write_f64(40, pl.legacy_default_start_width)?;
                }
                if !MathHelper::is_zero(pl.legacy_default_end_width) {
                    w.write_f64(41, pl.legacy_default_end_width)?;
                }
                let mut flags = if pl.is_closed { 1i16 } else { 0 };
                if pl.is_curve_fit {
                    flags |= 2;
                }
                if pl.is_spline_fit || pl.smooth_type != PolylineSmoothType::NoSmooth {
                    flags |= 4;
                }
                if pl.linetype_generation {
                    flags |= 128;
                }
                w.write_i16(70, flags)?;
                if pl.smooth_type != PolylineSmoothType::NoSmooth {
                    w.write_i16(75, pl.smooth_type as i16)?;
                }
                Self::write_r12_normal(pl.common.normal, w)?;
                Self::write_r12_xdata(&pl.common.object, w)?;
                for v in &pl.spline_control_vertexes {
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(8, &pl.common.layer)?;
                    w.write_f64(10, v.position.x)?;
                    w.write_f64(20, v.position.y)?;
                    w.write_f64(30, pl.elevation)?;
                    if v.start_width != 0.0 {
                        w.write_f64(40, v.start_width)?;
                    }
                    if v.end_width != 0.0 {
                        w.write_f64(41, v.end_width)?;
                    }
                    if v.bulge != 0.0 {
                        w.write_f64(42, v.bulge)?;
                    }
                    w.write_i16(70, VertexTypeFlags::SPLINE_CONTROL_FRAME.bits())?;
                }
                for (idx, v) in pl.vertexes.iter().enumerate() {
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(8, &pl.common.layer)?;
                    w.write_f64(10, v.position.x)?;
                    w.write_f64(20, v.position.y)?;
                    w.write_f64(30, pl.elevation)?;
                    if v.start_width != 0.0 {
                        w.write_f64(40, v.start_width)?;
                    }
                    if v.end_width != 0.0 {
                        w.write_f64(41, v.end_width)?;
                    }
                    if v.bulge != 0.0 {
                        w.write_f64(42, v.bulge)?;
                    }
                    let tangent = pl.vertex_tangents.get(idx).copied().flatten();
                    let mut vf = pl.vertex_flags.get(idx).copied().unwrap_or(0);
                    if tangent.is_some() {
                        vf |= VertexTypeFlags::CURVE_FIT_TANGENT_DEFINED.bits();
                    }
                    if vf != 0 {
                        w.write_i16(70, vf)?;
                    }
                    if let Some(tan) = tangent {
                        w.write_f64(50, tan)?;
                    }
                }
                w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                w.write_str(8, &pl.common.layer)?;
            }
            EntityObject::Polyline3D(pl) => {
                w.write_str(0, DxfObjectCode::POLYLINE)?;
                Self::write_r12_common(&pl.common, w)?;
                w.write_i16(66, 1)?;
                let has_spline = pl.is_spline_fit
                    || pl.smooth_type != PolylineSmoothType::NoSmooth
                    || !pl.spline_fit_vertexes.is_empty();
                let mut flags = 8i16;
                if pl.is_closed {
                    flags |= 1;
                }
                if has_spline {
                    flags |= 4;
                }
                if pl.linetype_generation {
                    flags |= 128;
                }
                w.write_i16(70, flags)?;
                if pl.smooth_type != PolylineSmoothType::NoSmooth {
                    w.write_i16(75, pl.smooth_type as i16)?;
                }
                Self::write_r12_xdata(&pl.common.object, w)?;
                let primary_vflag = if has_spline {
                    (VertexTypeFlags::POLYLINE_3D_VERTEX | VertexTypeFlags::SPLINE_CONTROL_FRAME)
                        .bits()
                } else {
                    VertexTypeFlags::POLYLINE_3D_VERTEX.bits()
                };
                for v in &pl.vertexes {
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    if pl.common.is_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &pl.common.layer)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(70, primary_vflag)?;
                }
                for v in &pl.spline_fit_vertexes {
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    if pl.common.is_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &pl.common.layer)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(
                        70,
                        (VertexTypeFlags::POLYLINE_3D_VERTEX
                            | VertexTypeFlags::SPLINE_VERTEX_CREATED)
                            .bits(),
                    )?;
                }
                w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                if pl.common.is_paper_space {
                    w.write_i16(67, 1)?;
                }
                w.write_str(8, &pl.common.layer)?;
            }
            EntityObject::PolyfaceMesh(pf) => {
                w.write_str(0, DxfObjectCode::POLYLINE)?;
                Self::write_r12_common(&pf.common, w)?;
                w.write_i16(66, 1)?;
                w.write_i16(70, 64)?;
                w.write_i16(71, pf.vertexes.len() as i16)?;
                w.write_i16(72, pf.faces.len() as i16)?;
                Self::write_r12_xdata(&pf.common.object, w)?;
                for v in &pf.vertexes {
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(8, &pf.common.layer)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(70, 192)?;
                }
                for face in &pf.faces {
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    if let Some(ref layer) = face.face_layer {
                        w.write_str(8, layer)?;
                    }
                    if let Some(ref lt) = face.face_linetype {
                        if !lt.is_empty() && !lt.eq_ignore_ascii_case(Linetype::BY_LAYER_NAME) {
                            w.write_str(6, lt)?;
                        }
                    }
                    if let Some(col) = face.face_color {
                        if !col.is_by_layer() {
                            w.write_i16(62, col.index)?;
                        }
                    }
                    if let Some(lw) = face.face_lineweight {
                        if lw != Lineweight::ByLayer {
                            w.write_i16(370, lw.as_i16())?;
                        }
                    }
                    if let Some(tr) = face.face_transparency {
                        if !tr.is_by_layer() {
                            w.write_i32(440, tr.to_alpha_value())?;
                        }
                    }
                    w.write_f64(10, 0.0)?;
                    w.write_f64(20, 0.0)?;
                    w.write_f64(30, 0.0)?;
                    w.write_i16(70, 128)?;
                    for (i, &vi) in face.vertex_indexes.iter().take(4).enumerate() {
                        w.write_i16(71 + i as i16, vi)?;
                    }
                }
                w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                w.write_str(8, &pf.common.layer)?;
            }
            EntityObject::PolygonMesh(pm) => {
                w.write_str(0, DxfObjectCode::POLYLINE)?;
                Self::write_r12_common(&pm.common, w)?;
                w.write_i16(66, 1)?;
                let has_spline = pm.is_spline_fit
                    || pm.smooth_type != PolylineSmoothType::NoSmooth
                    || !pm.spline_fit_vertexes.is_empty();
                let mut flags = 16i16;
                if pm.is_closed_in_m {
                    flags |= 1;
                }
                if has_spline {
                    flags |= 4;
                }
                if pm.is_closed_in_n {
                    flags |= 32;
                }
                w.write_i16(70, flags)?;
                w.write_i16(71, pm.m)?;
                w.write_i16(72, pm.n)?;
                w.write_i16(73, pm.density_m)?;
                w.write_i16(74, pm.density_n)?;
                w.write_i16(75, pm.smooth_type as i16)?;
                Self::write_r12_xdata(&pm.common.object, w)?;
                let primary_vflag = if has_spline {
                    (VertexTypeFlags::POLYGON_MESH_VERTEX | VertexTypeFlags::SPLINE_CONTROL_FRAME)
                        .bits()
                } else {
                    VertexTypeFlags::POLYGON_MESH_VERTEX.bits()
                };
                for v in &pm.vertexes {
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(8, &pm.common.layer)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(70, primary_vflag)?;
                }
                for v in &pm.spline_fit_vertexes {
                    w.write_str(0, DxfObjectCode::VERTEX)?;
                    w.write_str(8, &pm.common.layer)?;
                    w.write_f64(10, v.x)?;
                    w.write_f64(20, v.y)?;
                    w.write_f64(30, v.z)?;
                    w.write_i16(
                        70,
                        (VertexTypeFlags::POLYGON_MESH_VERTEX
                            | VertexTypeFlags::SPLINE_VERTEX_CREATED)
                            .bits(),
                    )?;
                }
                w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                w.write_str(8, &pm.common.layer)?;
            }
            EntityObject::Insert(ins) => {
                w.write_str(0, DxfObjectCode::INSERT)?;
                Self::write_r12_common(&ins.common, w)?;
                if !ins.attributes.is_empty() {
                    w.write_i16(66, 1)?;
                }
                w.write_str(2, &ins.block_name)?;
                let (ocs, elev) = MathHelper::transform_wcs_to_ocs(ins.position, ins.common.normal);
                w.write_f64(10, ocs.x)?;
                w.write_f64(20, ocs.y)?;
                w.write_f64(30, elev)?;
                w.write_f64(41, ins.scale.x)?;
                w.write_f64(42, ins.scale.y)?;
                w.write_f64(43, ins.scale.z)?;
                w.write_f64(50, ins.rotation)?;
                if ins.column_count > 1 || ins.row_count > 1 {
                    w.write_i16(70, ins.column_count)?;
                    w.write_i16(71, ins.row_count)?;
                    w.write_f64(44, ins.column_spacing)?;
                    w.write_f64(45, ins.row_spacing)?;
                }
                Self::write_r12_normal(ins.common.normal, w)?;
                Self::write_r12_xdata(&ins.common.object, w)?;
                if !ins.attributes.is_empty() {
                    for attr in &ins.attributes {
                        Self::write_r12_attrib(attr, ins.common.is_paper_space, w)?;
                    }
                    w.write_str(0, DxfObjectCode::END_SEQUENCE)?;
                    if ins.common.is_paper_space {
                        w.write_i16(67, 1)?;
                    }
                    w.write_str(8, &ins.common.layer)?;
                }
            }
            EntityObject::Dimension(d) => {
                w.write_str(0, DxfObjectCode::DIMENSION)?;
                Self::write_r12_common(&d.common, w)?;
                if !d.block_name.is_empty() {
                    w.write_str(2, &d.block_name)?;
                }
                w.write_f64(10, d.definition_point.x)?;
                w.write_f64(20, d.definition_point.y)?;
                w.write_f64(30, d.definition_point.z)?;
                let mid_ocs = if d.common.normal != Vector3::UNIT_Z {
                    MathHelper::transform_3d(
                        Vector3::new(
                            d.text_reference_point.x,
                            d.text_reference_point.y,
                            d.elevation,
                        ),
                        d.common.normal,
                        CoordinateSystem::World,
                        CoordinateSystem::Object,
                    )
                } else {
                    Vector3::new(
                        d.text_reference_point.x,
                        d.text_reference_point.y,
                        d.elevation,
                    )
                };
                w.write_f64(11, mid_ocs.x)?;
                w.write_f64(21, mid_ocs.y)?;
                w.write_f64(31, mid_ocs.z)?;
                let mut dim_type_code = (d.dimension_type as i16) & 0x0F;
                if dim_type_code == 8 {
                    dim_type_code = 1; // R12 fallback
                }
                if d.dimension_type == DimensionType::Ordinate
                    && d.ordinate_axis == OrdinateDimensionAxis::X
                {
                    dim_type_code |= 64;
                }
                if d.text_position_manually_set_flag {
                    dim_type_code |= 128;
                }
                w.write_i16(70, dim_type_code)?;
                if let Some(ref ut) = d.user_text {
                    w.write_str(1, ut)?;
                }
                if !d.style.is_empty() {
                    w.write_str(3, &d.style)?;
                }
                w.write_f64(13, d.first_reference_point.x)?;
                w.write_f64(23, d.first_reference_point.y)?;
                w.write_f64(33, d.first_reference_point.z)?;
                w.write_f64(14, d.second_reference_point.x)?;
                w.write_f64(24, d.second_reference_point.y)?;
                w.write_f64(34, d.second_reference_point.z)?;
                match d.dimension_type {
                    DimensionType::Radius | DimensionType::Diameter => {
                        w.write_f64(15, d.first_reference_point.x)?;
                        w.write_f64(25, d.first_reference_point.y)?;
                        w.write_f64(35, d.first_reference_point.z)?;
                        if d.leader_length != 0.0 {
                            w.write_f64(40, d.leader_length)?;
                        }
                    }
                    DimensionType::Angular => {
                        w.write_f64(15, d.arc_definition_point.x)?;
                        w.write_f64(25, d.arc_definition_point.y)?;
                        w.write_f64(35, d.arc_definition_point.z)?;
                        let arc2_ocs = if d.common.normal != Vector3::UNIT_Z {
                            MathHelper::transform_3d(
                                d.second_arc_definition_point,
                                d.common.normal,
                                CoordinateSystem::World,
                                CoordinateSystem::Object,
                            )
                        } else {
                            d.second_arc_definition_point
                        };
                        w.write_f64(16, arc2_ocs.x)?;
                        w.write_f64(26, arc2_ocs.y)?;
                        w.write_f64(36, arc2_ocs.z)?;
                    }
                    DimensionType::Angular3Point => {
                        w.write_f64(15, d.arc_definition_point.x)?;
                        w.write_f64(25, d.arc_definition_point.y)?;
                        w.write_f64(35, d.arc_definition_point.z)?;
                    }
                    _ => {}
                }
                if d.rotation != 0.0 {
                    w.write_f64(50, d.rotation)?;
                }
                if d.oblique_angle != 0.0 {
                    w.write_f64(52, d.oblique_angle)?;
                }
                if d.text_rotation != 0.0 {
                    w.write_f64(53, d.text_rotation)?;
                }
                Self::write_r12_normal(d.common.normal, w)?;
                Self::write_r12_xdata(&d.common.object, w)?;
            }
            EntityObject::Viewport(vp) => {
                w.write_str(0, DxfObjectCode::VIEWPORT)?;
                Self::write_r12_common(&vp.common, w)?;
                w.write_f64(10, vp.center.x)?;
                w.write_f64(20, vp.center.y)?;
                w.write_f64(30, vp.center.z)?;
                w.write_f64(40, vp.width)?;
                w.write_f64(41, vp.height)?;
                w.write_i16(68, vp.stacking)?;
                w.write_i16(69, vp.id)?;
                Self::write_r12_xdata(&vp.common.object, w)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Reads an R12 (`AC1009`) ASCII or Binary DXF byte slice into a `DxfDocument` (upgraded to `AutoCad2000` by default).
    pub fn read_from_bytes(bytes: &[u8]) -> Result<DxfDocument> {
        Self::read(Cursor::new(bytes))
    }

    /// Reads an R12 (`AC1009`) ASCII or Binary DXF stream into a `DxfDocument`.
    pub fn read<R: Read + Seek>(mut stream: R) -> Result<DxfDocument> {
        let start = stream.stream_position()?;
        let mut sentinel = [0u8; 22];
        let is_binary = match stream.read_exact(&mut sentinel) {
            Ok(()) => &sentinel == BINARY_DXF_SENTINEL,
            Err(_) => false,
        };
        stream.seek(SeekFrom::Start(start))?;

        let legacy = if is_binary {
            BinaryCodeValueReader::<BufReader<&mut R>>::detect_legacy_group_codes(&mut stream)?
        } else {
            false
        };

        // Quick probe for $DWGCODEPAGE
        let code_page = {
            let mut cp_found: Option<String> = None;
            let buf = BufReader::new(&mut stream);
            let mut probe_res = |r: &mut dyn ICodeValueReader| {
                r.set_skip_comments(true);
                let mut in_header = false;
                let mut expect_sec = false;
                while r.next().unwrap_or(false) {
                    let c = r.code();
                    if expect_sec {
                        expect_sec = false;
                        in_header = c == 2
                            && r.value()
                                .as_str()
                                .eq_ignore_ascii_case(DxfObjectCode::HEADER_SECTION);
                        continue;
                    }
                    if c == 0 {
                        let s = r.value().as_str();
                        if s.eq_ignore_ascii_case(DxfObjectCode::BEGIN_SECTION) {
                            expect_sec = true;
                        } else if (s.eq_ignore_ascii_case(DxfObjectCode::END_SECTION) && in_header)
                            || s.eq_ignore_ascii_case(DxfObjectCode::END_OF_FILE)
                        {
                            break;
                        }
                    } else if in_header
                        && c == 9
                        && r.value().as_str().eq_ignore_ascii_case("$DWGCODEPAGE")
                        && r.next().unwrap_or(false)
                        && r.code() == 3
                    {
                        cp_found = Some(r.value().as_str().to_string());
                        break;
                    }
                }
            };
            if is_binary {
                if let Ok(mut br) = BinaryCodeValueReader::new(buf, encoding_rs::WINDOWS_1252, legacy)
                {
                    br.set_lenient(true);
                    probe_res(&mut br);
                }
            } else {
                let mut tr = TextCodeValueReader::new(buf, encoding_rs::WINDOWS_1252);
                tr.set_lenient(true);
                probe_res(&mut tr);
            }
            cp_found
        };
        stream.seek(SeekFrom::Start(start))?;

        let enc = code_page
            .as_deref()
            .map(resolve_dxf_encoding)
            .unwrap_or(encoding_rs::WINDOWS_1252);
        let buf = BufReader::new(stream);
        if is_binary {
            let mut reader = BinaryCodeValueReader::new(buf, enc, legacy)?;
            reader.set_code_page(code_page.clone());
            reader.set_lenient(true);
            reader.set_decode_escapes(true);
            reader.set_skip_comments(true);
            Self::read_r12_stream(&mut reader, code_page)
        } else {
            let mut reader = TextCodeValueReader::new(buf, enc);
            reader.set_code_page(code_page.clone());
            reader.set_lenient(true);
            reader.set_decode_escapes(true);
            reader.set_skip_comments(true);
            Self::read_r12_stream(&mut reader, code_page)
        }
    }

    fn read_r12_stream(
        reader: &mut dyn ICodeValueReader,
        code_page: Option<String>,
    ) -> Result<DxfDocument> {
        let mut doc = DxfDocument::with_version(DxfVersion::AutoCad12);
        if let Some(cp) = code_page {
            doc.drawing_variables.dwg_code_page = cp;
        }

        if !reader.next()? {
            return Ok(doc);
        }

        let mut section = String::new();
        while !reader.is_eof() {
            if reader.code() == 0 {
                let name = reader.value().as_str().to_ascii_uppercase();
                match name.as_str() {
                    DxfObjectCode::END_OF_FILE => break,
                    DxfObjectCode::BEGIN_SECTION => {
                        if reader.next()? && reader.code() == 2 {
                            section = reader.value().as_str().to_ascii_uppercase();
                        }
                    }
                    DxfObjectCode::END_SECTION => {
                        section.clear();
                    }
                    _ if section == DxfObjectCode::HEADER_SECTION => {}
                    DxfObjectCode::TABLE if section == DxfObjectCode::TABLES_SECTION => {
                        Self::read_r12_table(reader, &mut doc)?;
                        continue;
                    }
                    DxfObjectCode::BEGIN_BLOCK if section == DxfObjectCode::BLOCKS_SECTION => {
                        Self::read_r12_block(reader, &mut doc)?;
                        continue;
                    }
                    _ if section == DxfObjectCode::ENTITIES_SECTION => {
                        if let Some(ent) = Self::read_r12_entity(reader)? {
                            if ent.common().is_paper_space {
                                if let Some(ps) = doc.blocks.get_mut(Block::PAPER_SPACE_NAME) {
                                    ps.entities.push(ent);
                                } else {
                                    doc.add_entity(ent);
                                }
                            } else {
                                doc.add_entity(ent);
                            }
                            continue;
                        }
                    }
                    _ => {}
                }
            } else if section == DxfObjectCode::HEADER_SECTION && reader.code() == 9 {
                let var = reader.value().as_str().to_ascii_uppercase();
                if !reader.next()? {
                    break;
                }
                if reader.code() == 0 || reader.code() == 9 {
                    continue;
                }
                let hv = &mut doc.drawing_variables;
                match var.as_str() {
                    "$DWGCODEPAGE" => {
                        if reader.code() == 3 {
                            hv.dwg_code_page = reader.value().as_str().to_string();
                        }
                    }
                    "$INSBASE" | "$UCSORG" | "$UCSXDIR" | "$UCSYDIR" => {
                        let mut v = Vector3::ZERO;
                        while matches!(reader.code(), 10 | 20 | 30) {
                            match reader.code() {
                                10 => v.x = reader.value().as_f64(),
                                20 => v.y = reader.value().as_f64(),
                                30 => v.z = reader.value().as_f64(),
                                _ => {}
                            }
                            if !reader.next()? {
                                break;
                            }
                        }
                        match var.as_str() {
                            "$INSBASE" => hv.ins_base = v,
                            "$UCSORG" => hv.ucs_org = v,
                            "$UCSXDIR" => hv.ucs_x_dir = v,
                            "$UCSYDIR" => hv.ucs_y_dir = v,
                            _ => {}
                        }
                        continue;
                    }
                    "$LTSCALE" => hv.lt_scale = reader.value().as_f64(),
                    "$CLAYER" => hv.c_layer = reader.value().as_str().to_string(),
                    "$CELTYPE" => hv.ce_ltype = reader.value().as_str().to_string(),
                    "$CECOLOR" => {
                        hv.ce_color = AciColor::from_cad_index(reader.value().as_i16());
                    }
                    "$TEXTSTYLE" => hv.text_style = reader.value().as_str().to_string(),
                    "$DIMSTYLE" => hv.dim_style = reader.value().as_str().to_string(),
                    "$PDMODE" => {
                        if let Some(p) = PointShape::from_i16(reader.value().as_i16()) {
                            hv.pd_mode = p;
                        }
                    }
                    "$PDSIZE" => hv.pd_size = reader.value().as_f64(),
                    "$ANGBASE" => hv.angbase = reader.value().as_f64(),
                    "$ANGDIR" => {
                        if let Some(d) = AngleDirection::from_i16(reader.value().as_i16()) {
                            hv.angdir = d;
                        }
                    }
                    "$ATTMODE" => {
                        if let Some(m) = AttMode::from_i16(reader.value().as_i16()) {
                            hv.att_mode = m;
                        }
                    }
                    "$AUNITS" => {
                        if let Some(u) = AngleUnitType::from_i16(reader.value().as_i16()) {
                            hv.a_units = u;
                        }
                    }
                    "$AUPREC" => hv.a_uprec = reader.value().as_i16(),
                    "$LUNITS" => {
                        if let Some(u) = LinearUnitType::from_i16(reader.value().as_i16()) {
                            hv.l_units = u;
                        }
                    }
                    "$LUPREC" => hv.l_uprec = reader.value().as_i16(),
                    "$MIRRTEXT" => hv.mirr_text = reader.value().as_bool(),
                    "$PLINEGEN" => hv.p_line_gen = reader.value().as_i16(),
                    "$PSLTSCALE" => hv.ps_lt_scale = reader.value().as_i16(),
                    "$SPLINESEGS" => hv.spline_segs = reader.value().as_i16(),
                    "$SURFU" => hv.surf_u = reader.value().as_i16(),
                    "$SURFV" => hv.surf_v = reader.value().as_i16(),
                    "$TEXTSIZE" => hv.text_size = reader.value().as_f64(),
                    "$HANDSEED" => hv.handle_seed = reader.value().as_str().to_string(),
                    _ => {}
                }
            }
            if !reader.next()? {
                break;
            }
        }
        Ok(doc)
    }

    fn read_r12_table(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        let mut table_name = String::new();
        while reader.next()? && reader.code() != 0 {
            if reader.code() == 2 {
                table_name = reader.value().as_str().to_ascii_uppercase();
            }
        }
        while !reader.is_eof() && reader.code() == 0 {
            let rec = reader.value().as_str().to_ascii_uppercase();
            if rec == DxfObjectCode::END_TABLE || rec == DxfObjectCode::END_SECTION {
                if rec == DxfObjectCode::END_TABLE {
                    let _ = reader.next()?;
                }
                break;
            }
            match table_name.as_str() {
                DxfObjectCode::LAYER_TABLE if rec == DxfObjectCode::LAYER => {
                    let mut name = String::new();
                    let mut flags = 0i16;
                    let mut color = 7i16;
                    let mut lt = Linetype::CONTINUOUS_NAME.to_string();
                    let mut obj = DxfObject::new(DxfObjectCode::LAYER);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            70 => flags = reader.value().as_i16(),
                            62 => color = reader.value().as_i16(),
                            6 => lt = reader.value().as_str().to_string(),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_r12_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Ok(mut layer) = Layer::new(name) {
                        layer.table.object.x_data = obj.x_data;
                        layer.is_visible = color >= 0;
                        layer.color = AciColor::from_cad_index(color.abs());
                        let lf = LayerFlags::from_bits_truncate(flags);
                        layer.is_frozen = lf.contains(LayerFlags::FROZEN);
                        layer.is_frozen_in_new_viewports =
                            lf.contains(LayerFlags::FROZEN_IN_NEW_VIEWPORTS);
                        layer.is_locked = lf.contains(LayerFlags::LOCKED);
                        layer.linetype = lt;
                        doc.layers.insert(layer);
                    }
                    continue;
                }
                DxfObjectCode::LINETYPE_TABLE if rec == DxfObjectCode::LINETYPE => {
                    let mut name = String::new();
                    let mut desc = String::new();
                    let mut segs = Vec::new();
                    let mut obj = DxfObject::new(DxfObjectCode::LINETYPE);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            3 => desc = reader.value().as_str().to_string(),
                            49 => segs.push(LinetypeSegment::Simple {
                                length: reader.value().as_f64(),
                            }),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_r12_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Ok(mut lt) = Linetype::new(name) {
                        lt.table.object.x_data = obj.x_data;
                        lt.description = desc;
                        lt.segments = segs;
                        doc.linetypes.insert(lt);
                    }
                    continue;
                }
                DxfObjectCode::TEXT_STYLE_TABLE if rec == DxfObjectCode::TEXT_STYLE => {
                    let mut name = String::new();
                    let mut font = TextStyle::DEFAULT_FONT.to_string();
                    let mut big = String::new();
                    let mut height = 0.0;
                    let mut width = 1.0;
                    let mut oblique = 0.0;
                    let mut flags = 0i16;
                    let mut gen = 0i16;
                    let mut last_h = 0.2;
                    let mut obj = DxfObject::new(DxfObjectCode::TEXT_STYLE);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            3 => font = reader.value().as_str().to_string(),
                            4 => big = reader.value().as_str().to_string(),
                            40 => height = reader.value().as_f64(),
                            41 => width = reader.value().as_f64(),
                            42 => last_h = reader.value().as_f64(),
                            50 => oblique = reader.value().as_f64(),
                            70 => flags = reader.value().as_i16(),
                            71 => gen = reader.value().as_i16(),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_r12_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if (flags & 1) != 0 {
                        let is_unnamed = name.trim().is_empty();
                        let style_name = if is_unnamed {
                            std::path::Path::new(&font)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("ShapeStyle")
                                .to_string()
                        } else {
                            name
                        };
                        if let Ok(mut ss) = ShapeStyle::new(style_name, font) {
                            ss.table.object.x_data = obj.x_data;
                            ss.size = height;
                            ss.width_factor = width;
                            ss.oblique_angle = oblique;
                            ss.last_height = last_h;
                            ss.flags = flags;
                            ss.text_generation = gen;
                            ss.is_unnamed = is_unnamed;
                            doc.shape_styles.insert(ss);
                        }
                    } else if let Ok(mut ts) = TextStyle::new(name, font) {
                        ts.table.object.x_data = obj.x_data;
                        ts.big_font = big;
                        ts.height = height;
                        ts.width_factor = width;
                        ts.oblique_angle = oblique;
                        ts.last_height = last_h;
                        ts.flags = TextStyleFlags::from_bits_truncate(flags);
                        ts.is_vertical = ts.flags.contains(TextStyleFlags::VERTICAL);
                        ts.is_backward = (gen & 2) != 0;
                        ts.is_upside_down = (gen & 4) != 0;
                        doc.text_styles.insert(ts);
                    }
                    continue;
                }
                DxfObjectCode::UCS_TABLE if rec == DxfObjectCode::UCS => {
                    let mut name = String::new();
                    let mut origin = Vector3::ZERO;
                    let mut x = Vector3::UNIT_X;
                    let mut y = Vector3::UNIT_Y;
                    let mut obj = DxfObject::new(DxfObjectCode::UCS);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            10 => origin.x = reader.value().as_f64(),
                            20 => origin.y = reader.value().as_f64(),
                            30 => origin.z = reader.value().as_f64(),
                            11 => x.x = reader.value().as_f64(),
                            21 => x.y = reader.value().as_f64(),
                            31 => x.z = reader.value().as_f64(),
                            12 => y.x = reader.value().as_f64(),
                            22 => y.y = reader.value().as_f64(),
                            32 => y.z = reader.value().as_f64(),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_r12_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Ok(mut u) = UCS::from_origin_axes(name, origin, x, y) {
                        u.table.object.x_data = obj.x_data;
                        doc.ucss.insert(u);
                    }
                    continue;
                }
                DxfObjectCode::APPLICATION_ID_TABLE if rec == DxfObjectCode::APP_ID => {
                    let mut name = String::new();
                    let mut obj = DxfObject::new(DxfObjectCode::APP_ID);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_r12_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Ok(mut app) = ApplicationRegistry::new(name) {
                        app.table.object.x_data = obj.x_data;
                        doc.application_registries.insert(app);
                    }
                    continue;
                }
                DxfObjectCode::DIMENSION_STYLE_TABLE if rec == DxfObjectCode::DIM_STYLE => {
                    let mut name = String::new();
                    let mut ds = DimensionStyle::default_style();
                    let mut dimtol = false;
                    let mut dimlim = false;
                    let mut basic_from_gap = false;
                    let mut dimsah = false;
                    let mut dimblk: Option<String> = None;
                    let mut dimblk1: Option<String> = None;
                    let mut dimblk2: Option<String> = None;
                    reader.set_code5_is_string(true);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            3 => {
                                let raw = reader.value().as_str();
                                if let Some(idx) = raw.find("<>") {
                                    ds.dim_prefix = raw[..idx].to_string();
                                    ds.dim_suffix = raw[idx + 2..].to_string();
                                } else {
                                    ds.dim_prefix.clear();
                                    ds.dim_suffix = raw.to_string();
                                }
                            }
                            4 => {
                                let raw = reader.value().as_str();
                                if let Some(idx) = raw.find("[]") {
                                    ds.alternate_units.prefix = raw[..idx].to_string();
                                    ds.alternate_units.suffix = raw[idx + 2..].to_string();
                                } else {
                                    ds.alternate_units.prefix.clear();
                                    ds.alternate_units.suffix = raw.to_string();
                                }
                            }
                            5 => {
                                let s = reader.value().as_str().trim();
                                if !s.is_empty() {
                                    dimblk = Some(s.to_string());
                                }
                            }
                            6 => {
                                let s = reader.value().as_str().trim();
                                if !s.is_empty() {
                                    dimblk1 = Some(s.to_string());
                                }
                            }
                            7 => {
                                let s = reader.value().as_str().trim();
                                if !s.is_empty() {
                                    dimblk2 = Some(s.to_string());
                                }
                            }
                            40 => ds.dim_scale_overall = reader.value().as_f64(),
                            41 => ds.arrow_size = reader.value().as_f64(),
                            42 => ds.ext_line_offset = reader.value().as_f64(),
                            43 => ds.dim_baseline_spacing = reader.value().as_f64(),
                            44 => ds.ext_line_extend = reader.value().as_f64(),
                            45 => ds.dim_roundoff = reader.value().as_f64(),
                            46 => ds.dim_line_extend = reader.value().as_f64(),
                            47 => ds.tolerances.upper_limit = reader.value().as_f64(),
                            48 => ds.tolerances.lower_limit = reader.value().as_f64(),
                            71 => dimtol = reader.value().as_i16() != 0,
                            72 => dimlim = reader.value().as_i16() != 0,
                            73 => ds.text_inside_horizontal = reader.value().as_i16() != 0,
                            74 => ds.text_outside_horizontal = reader.value().as_i16() != 0,
                            75 => ds.ext_line1_off = reader.value().as_i16() != 0,
                            76 => ds.ext_line2_off = reader.value().as_i16() != 0,
                            77 => {
                                ds.text_vertical_placement = match reader.value().as_i16() {
                                    1 => DimensionStyleTextVerticalPlacement::Above,
                                    2 => DimensionStyleTextVerticalPlacement::Outside,
                                    3 => DimensionStyleTextVerticalPlacement::JIS,
                                    4 => DimensionStyleTextVerticalPlacement::Below,
                                    _ => DimensionStyleTextVerticalPlacement::Centered,
                                };
                            }
                            78 => {
                                let zin = reader.value().as_i16();
                                let low = zin & 3;
                                ds.suppress_zero_feet = low == 0 || low == 3;
                                ds.suppress_zero_inches = low == 0 || low == 2;
                                ds.suppress_linear_leading_zeros = (zin & 4) != 0;
                                ds.suppress_linear_trailing_zeros = (zin & 8) != 0;
                            }
                            140 => ds.text_height = reader.value().as_f64(),
                            141 => ds.center_mark_size = reader.value().as_f64(),
                            142 => ds.tick_size_value = reader.value().as_f64(),
                            143 => ds.alternate_units.multiplier = reader.value().as_f64(),
                            144 => ds.dim_scale_linear = reader.value().as_f64(),
                            145 => ds.dim_tvp = reader.value().as_f64(),
                            146 => ds.text_fraction_height_scale = reader.value().as_f64(),
                            147 => {
                                let gap = reader.value().as_f64();
                                if gap < 0.0 {
                                    basic_from_gap = true;
                                    ds.text_offset = -gap;
                                } else {
                                    ds.text_offset = gap;
                                }
                            }
                            170 => ds.alternate_units.enabled = reader.value().as_i16() != 0,
                            171 => ds.alternate_units.length_precision = reader.value().as_i16(),
                            172 => ds.fit_dim_line_force = reader.value().as_i16() != 0,
                            173 => dimsah = reader.value().as_i16() != 0,
                            174 => ds.fit_text_inside = reader.value().as_i16() != 0,
                            175 => ds.fit_dim_line_inside = reader.value().as_i16() != 0,
                            176 => ds.dim_line_color = AciColor::from_cad_index(reader.value().as_i16()),
                            177 => ds.ext_line_color = AciColor::from_cad_index(reader.value().as_i16()),
                            178 => ds.text_color = AciColor::from_cad_index(reader.value().as_i16()),
                            1001 => {
                                reader.set_code5_is_string(false);
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_r12_xdata(reader)?;
                                    ds.table.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                reader.set_code5_is_string(true);
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    reader.set_code5_is_string(false);
                    if dimsah || dimblk1.is_some() || dimblk2.is_some() {
                        if let Some(a1) = dimblk1 {
                            ds.dim_arrow1 = Some(a1);
                        }
                        if let Some(a2) = dimblk2 {
                            ds.dim_arrow2 = Some(a2);
                        }
                    } else if let Some(a) = dimblk {
                        ds.dim_arrow1 = Some(a.clone());
                        ds.dim_arrow2 = Some(a);
                    }
                    if dimlim {
                        ds.tolerances.display_method =
                            DimensionStyleTolerancesDisplayMethod::Limits;
                    } else if dimtol {
                        if (ds.tolerances.upper_limit - ds.tolerances.lower_limit).abs()
                            <= f64::EPSILON
                        {
                            ds.tolerances.display_method =
                                DimensionStyleTolerancesDisplayMethod::Symmetrical;
                        } else {
                            ds.tolerances.display_method =
                                DimensionStyleTolerancesDisplayMethod::Deviation;
                        }
                    } else if basic_from_gap {
                        ds.tolerances.display_method =
                            DimensionStyleTolerancesDisplayMethod::Basic;
                    }
                    if !name.trim().is_empty() {
                        ds.table.is_reserved =
                            name.eq_ignore_ascii_case(DimensionStyle::DEFAULT_NAME);
                        ds.table.name = name;
                        doc.dimension_styles.insert(ds);
                    }
                    continue;
                }
                DxfObjectCode::VIEW_TABLE if rec == DxfObjectCode::VIEW => {
                    let mut name = String::new();
                    let mut flags = 0i16;
                    let mut height = 1.0;
                    let mut width = 1.0;
                    let mut center = Vector2::ZERO;
                    let mut camera = Vector3::UNIT_Z;
                    let mut target = Vector3::ZERO;
                    let mut lens_length = 50.0;
                    let mut front_clip = 0.0;
                    let mut back_clip = 0.0;
                    let mut rotation = 0.0;
                    let mut view_mode = 0i16;
                    let mut obj = DxfObject::new(DxfObjectCode::VIEW);
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            70 => flags = reader.value().as_i16(),
                            40 => height = reader.value().as_f64(),
                            41 => width = reader.value().as_f64(),
                            10 => center.x = reader.value().as_f64(),
                            20 => center.y = reader.value().as_f64(),
                            11 => camera.x = reader.value().as_f64(),
                            21 => camera.y = reader.value().as_f64(),
                            31 => camera.z = reader.value().as_f64(),
                            12 => target.x = reader.value().as_f64(),
                            22 => target.y = reader.value().as_f64(),
                            32 => target.z = reader.value().as_f64(),
                            42 => lens_length = reader.value().as_f64(),
                            43 => front_clip = reader.value().as_f64(),
                            44 => back_clip = reader.value().as_f64(),
                            50 => rotation = reader.value().as_f64(),
                            71 => view_mode = reader.value().as_i16(),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_r12_xdata(reader)?;
                                    obj.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if let Ok(mut v) = View::new(name) {
                        v.table.object.x_data = obj.x_data;
                        v.flags = flags;
                        v.is_paper_space = (flags & 1) != 0;
                        v.height = height;
                        v.width = width;
                        v.view_center_dcs = center;
                        v.camera = camera;
                        v.target = target;
                        v.lens_length = lens_length;
                        v.front_clipping_plane = front_clip;
                        v.back_clipping_plane = back_clip;
                        v.rotation = rotation;
                        v.view_mode_flags = view_mode;
                        doc.views.insert(v);
                    }
                    continue;
                }
                DxfObjectCode::VPORT_TABLE if rec == DxfObjectCode::VPORT => {
                    let mut name = String::new();
                    let mut vp = VPort::active();
                    let mut advance = true;
                    while !advance || reader.next()? {
                        advance = true;
                        if reader.is_eof() || reader.code() == 0 {
                            break;
                        }
                        match reader.code() {
                            2 => name = reader.value().as_str().to_string(),
                            70 => vp.flags = reader.value().as_i16(),
                            71 => vp.view_mode_flags = reader.value().as_i16(),
                            10 => vp.lower_left_corner.x = reader.value().as_f64(),
                            20 => vp.lower_left_corner.y = reader.value().as_f64(),
                            11 => vp.upper_right_corner.x = reader.value().as_f64(),
                            21 => vp.upper_right_corner.y = reader.value().as_f64(),
                            12 => vp.view_center.x = reader.value().as_f64(),
                            22 => vp.view_center.y = reader.value().as_f64(),
                            13 => vp.snap_base_point.x = reader.value().as_f64(),
                            23 => vp.snap_base_point.y = reader.value().as_f64(),
                            14 => vp.snap_spacing.x = reader.value().as_f64(),
                            24 => vp.snap_spacing.y = reader.value().as_f64(),
                            15 => vp.grid_spacing.x = reader.value().as_f64(),
                            25 => vp.grid_spacing.y = reader.value().as_f64(),
                            16 => vp.direction.x = reader.value().as_f64(),
                            26 => vp.direction.y = reader.value().as_f64(),
                            36 => vp.direction.z = reader.value().as_f64(),
                            17 => vp.target.x = reader.value().as_f64(),
                            27 => vp.target.y = reader.value().as_f64(),
                            37 => vp.target.z = reader.value().as_f64(),
                            40 => vp.view_height = reader.value().as_f64(),
                            41 => vp.view_aspect_ratio = reader.value().as_f64(),
                            42 => vp.lens_length = reader.value().as_f64(),
                            43 => vp.front_clipping_plane = reader.value().as_f64(),
                            44 => vp.back_clipping_plane = reader.value().as_f64(),
                            50 => vp.snap_rotation_angle = reader.value().as_f64(),
                            51 => vp.view_twist_angle = reader.value().as_f64(),
                            72 => vp.circle_sides = reader.value().as_i16(),
                            73 => vp.fast_zoom = reader.value().as_i16() != 0,
                            74 => vp.ucs_icon = reader.value().as_i16(),
                            75 => vp.snap_mode = reader.value().as_i16() != 0,
                            76 => vp.show_grid = reader.value().as_i16() != 0,
                            77 => vp.snap_style_value = reader.value().as_i16(),
                            78 => vp.snap_isopair = reader.value().as_i16(),
                            1001 => {
                                while !reader.is_eof() && reader.code() == 1001 {
                                    let xd = Self::read_r12_xdata(reader)?;
                                    vp.table.object.add_xdata(xd);
                                }
                                if reader.is_eof() || reader.code() == 0 {
                                    break;
                                }
                                advance = false;
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if !name.trim().is_empty() {
                        if name.eq_ignore_ascii_case(VPort::DEFAULT_NAME) {
                            vp.table.name = VPort::DEFAULT_NAME.to_string();
                            vp.table.is_reserved = true;
                        } else {
                            vp.table.name = name;
                            vp.table.is_reserved = false;
                        }
                        doc.vports.insert(vp);
                    }
                    continue;
                }
                _ => {
                    while reader.next()? && reader.code() != 0 {}
                    continue;
                }
            }
        }
        Ok(())
    }

    fn read_r12_block(reader: &mut dyn ICodeValueReader, doc: &mut DxfDocument) -> Result<()> {
        let mut name = String::new();
        let mut layer = Layer::DEFAULT_NAME.to_string();
        let mut origin = Vector3::ZERO;
        let mut flags = 0i16;
        let mut obj = DxfObject::new(DxfObjectCode::BEGIN_BLOCK);
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.is_eof() || reader.code() == 0 {
                break;
            }
            match reader.code() {
                2 => name = reader.value().as_str().to_string(),
                8 => layer = reader.value().as_str().to_string(),
                10 => origin.x = reader.value().as_f64(),
                20 => origin.y = reader.value().as_f64(),
                30 => origin.z = reader.value().as_f64(),
                70 => flags = reader.value().as_i16(),
                1001 => {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_r12_xdata(reader)?;
                        obj.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    advance = false;
                    continue;
                }
                _ => {}
            }
        }
        let mut blk = Block::new_unchecked(
            if name.is_empty() { "*UNNAMED".to_string() } else { name },
            false,
        );
        blk.table.object.x_data = obj.x_data;
        blk.layer = layer;
        blk.origin = origin;
        blk.flags = BlockTypeFlags::from_bits_truncate(flags);

        while !reader.is_eof() && reader.code() == 0 {
            let sub = reader.value().as_str().to_ascii_uppercase();
            if sub == DxfObjectCode::END_BLOCK {
                while reader.next()? && reader.code() != 0 {}
                break;
            }
            if sub == DxfObjectCode::END_SECTION {
                break;
            }
            if sub == DxfObjectCode::ATTRIBUTE_DEFINITION {
                let attdef = Self::read_r12_attdef(reader)?;
                blk.add_attribute_definition(attdef);
                continue;
            }
            if let Some(ent) = Self::read_r12_entity(reader)? {
                blk.entities.push(ent);
                continue;
            }
            if !reader.next()? {
                break;
            }
        }
        doc.blocks.insert(blk);
        Ok(())
    }

    fn apply_r12_common(
        c: &mut EntityCommon,
        code: i16,
        reader: &mut dyn ICodeValueReader,
    ) -> Result<R12CommonResult> {
        match code {
            8 => {
                c.layer = reader.value().as_str().to_string();
                Ok(R12CommonResult::Handled)
            }
            6 => {
                c.linetype = reader.value().as_str().to_string();
                Ok(R12CommonResult::Handled)
            }
            62 => {
                c.color = AciColor::from_cad_index(reader.value().as_i16());
                Ok(R12CommonResult::Handled)
            }
            48 => {
                c.linetype_scale = reader.value().as_f64();
                Ok(R12CommonResult::Handled)
            }
            67 => {
                c.is_paper_space = reader.value().as_i16() != 0;
                Ok(R12CommonResult::Handled)
            }
            210 => {
                c.normal.x = reader.value().as_f64();
                Ok(R12CommonResult::Handled)
            }
            220 => {
                c.normal.y = reader.value().as_f64();
                Ok(R12CommonResult::Handled)
            }
            230 => {
                c.normal.z = reader.value().as_f64();
                Ok(R12CommonResult::Handled)
            }
            1001 => {
                while !reader.is_eof() && reader.code() == 1001 {
                    let xd = Self::read_r12_xdata(reader)?;
                    c.object.add_xdata(xd);
                }
                Ok(R12CommonResult::XDataConsumed)
            }
            _ => Ok(R12CommonResult::Unhandled),
        }
    }

    fn read_r12_attdef(reader: &mut dyn ICodeValueReader) -> Result<AttributeDefinition> {
        let mut attdef = AttributeDefinition::new("");
        let mut first = Vector3::ZERO;
        let mut second = Vector3::ZERO;
        let mut has_second = false;
        let mut h_align = 0i16;
        let mut v_align = 0i16;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.is_eof() || reader.code() == 0 {
                break;
            }
            match reader.code() {
                8 => attdef.layer = reader.value().as_str().to_string(),
                6 => attdef.linetype = reader.value().as_str().to_string(),
                62 => attdef.color = AciColor::from_cad_index(reader.value().as_i16()),
                67 => attdef.is_paper_space = reader.value().as_i16() != 0,
                1 => attdef.value = reader.value().as_str().to_string(),
                2 => attdef.tag = reader.value().as_str().to_string(),
                3 => attdef.prompt = reader.value().as_str().to_string(),
                7 => attdef.style = reader.value().as_str().to_string(),
                10 => first.x = reader.value().as_f64(),
                20 => first.y = reader.value().as_f64(),
                30 => first.z = reader.value().as_f64(),
                11 => {
                    second.x = reader.value().as_f64();
                    has_second = true;
                }
                21 => {
                    second.y = reader.value().as_f64();
                    has_second = true;
                }
                31 => {
                    second.z = reader.value().as_f64();
                    has_second = true;
                }
                40 => attdef.height = reader.value().as_f64(),
                41 => attdef.width_factor = reader.value().as_f64(),
                50 => attdef.rotation = reader.value().as_f64(),
                51 => attdef.oblique_angle = reader.value().as_f64(),
                70 => attdef.flags = AttributeFlags::from_bits_truncate(reader.value().as_i16()),
                71 => {
                    let gen = reader.value().as_i16();
                    attdef.is_backward = (gen & 2) != 0;
                    attdef.is_upside_down = (gen & 4) != 0;
                }
                72 => h_align = reader.value().as_i16(),
                74 => v_align = reader.value().as_i16(),
                210 => attdef.normal.x = reader.value().as_f64(),
                220 => attdef.normal.y = reader.value().as_f64(),
                230 => attdef.normal.z = reader.value().as_f64(),
                1001 => {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_r12_xdata(reader)?;
                        attdef.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    advance = false;
                    continue;
                }
                _ => {}
            }
        }
        attdef.alignment = TextAlignment::from_dxf_codes(h_align, v_align);
        let ocs = if matches!(
            attdef.alignment,
            TextAlignment::BaselineLeft | TextAlignment::Aligned | TextAlignment::Fit
        ) || !has_second
        {
            first
        } else {
            second
        };
        if has_second && matches!(attdef.alignment, TextAlignment::Aligned | TextAlignment::Fit) {
            attdef.second_alignment_point = Some(Vector2::new(second.x, second.y));
        }
        attdef.position =
            MathHelper::transform_ocs_to_wcs(Vector2::new(ocs.x, ocs.y), attdef.normal, ocs.z);
        Ok(attdef)
    }

    fn read_r12_attrib(reader: &mut dyn ICodeValueReader) -> Result<Attribute> {
        let mut attr = Attribute::new("", "");
        let mut first = Vector3::ZERO;
        let mut second = Vector3::ZERO;
        let mut has_second = false;
        let mut h_align = 0i16;
        let mut v_align = 0i16;
        let mut advance = true;
        while !advance || reader.next()? {
            advance = true;
            if reader.is_eof() || reader.code() == 0 {
                break;
            }
            match reader.code() {
                8 => attr.layer = reader.value().as_str().to_string(),
                6 => attr.linetype = reader.value().as_str().to_string(),
                62 => attr.color = AciColor::from_cad_index(reader.value().as_i16()),
                67 => attr.is_paper_space = reader.value().as_i16() != 0,
                1 => attr.value = reader.value().as_str().to_string(),
                2 => attr.tag = reader.value().as_str().to_string(),
                7 => attr.style = reader.value().as_str().to_string(),
                10 => first.x = reader.value().as_f64(),
                20 => first.y = reader.value().as_f64(),
                30 => first.z = reader.value().as_f64(),
                11 => {
                    second.x = reader.value().as_f64();
                    has_second = true;
                }
                21 => {
                    second.y = reader.value().as_f64();
                    has_second = true;
                }
                31 => {
                    second.z = reader.value().as_f64();
                    has_second = true;
                }
                40 => attr.height = reader.value().as_f64(),
                41 => attr.width_factor = reader.value().as_f64(),
                50 => attr.rotation = reader.value().as_f64(),
                51 => attr.oblique_angle = reader.value().as_f64(),
                70 => attr.flags = AttributeFlags::from_bits_truncate(reader.value().as_i16()),
                71 => {
                    let gen = reader.value().as_i16();
                    attr.is_backward = (gen & 2) != 0;
                    attr.is_upside_down = (gen & 4) != 0;
                }
                72 => h_align = reader.value().as_i16(),
                74 => v_align = reader.value().as_i16(),
                210 => attr.normal.x = reader.value().as_f64(),
                220 => attr.normal.y = reader.value().as_f64(),
                230 => attr.normal.z = reader.value().as_f64(),
                1001 => {
                    while !reader.is_eof() && reader.code() == 1001 {
                        let xd = Self::read_r12_xdata(reader)?;
                        attr.object.add_xdata(xd);
                    }
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    advance = false;
                    continue;
                }
                _ => {}
            }
        }
        attr.alignment = TextAlignment::from_dxf_codes(h_align, v_align);
        let ocs = if matches!(
            attr.alignment,
            TextAlignment::BaselineLeft | TextAlignment::Aligned | TextAlignment::Fit
        ) || !has_second
        {
            first
        } else {
            second
        };
        if has_second && matches!(attr.alignment, TextAlignment::Aligned | TextAlignment::Fit) {
            attr.second_alignment_point = Some(Vector2::new(second.x, second.y));
        }
        attr.position =
            MathHelper::transform_ocs_to_wcs(Vector2::new(ocs.x, ocs.y), attr.normal, ocs.z);
        Ok(attr)
    }

    fn read_r12_entity(reader: &mut dyn ICodeValueReader) -> Result<Option<EntityObject>> {
        let name = reader.value().as_str().to_ascii_uppercase();
        match name.as_str() {
            DxfObjectCode::LINE => {
                let mut line = Line::new(Vector3::ZERO, Vector3::ZERO);
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let c = reader.code();
                    match Self::apply_r12_common(&mut line.common, c, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match c {
                        10 => line.start_point.x = reader.value().as_f64(),
                        20 => line.start_point.y = reader.value().as_f64(),
                        30 => line.start_point.z = reader.value().as_f64(),
                        11 => line.end_point.x = reader.value().as_f64(),
                        21 => line.end_point.y = reader.value().as_f64(),
                        31 => line.end_point.z = reader.value().as_f64(),
                        39 => line.thickness = reader.value().as_f64(),
                        _ => {}
                    }
                }
                Ok(Some(line.into()))
            }
            DxfObjectCode::CIRCLE => {
                let mut c = Circle::new(Vector3::ZERO, 1.0);
                let mut ocs = Vector3::ZERO;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut c.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        10 => ocs.x = reader.value().as_f64(),
                        20 => ocs.y = reader.value().as_f64(),
                        30 => ocs.z = reader.value().as_f64(),
                        39 => c.thickness = reader.value().as_f64(),
                        40 => c.radius = reader.value().as_f64(),
                        _ => {}
                    }
                }
                c.center = MathHelper::transform_ocs_to_wcs(
                    Vector2::new(ocs.x, ocs.y),
                    c.common.normal,
                    ocs.z,
                );
                Ok(Some(c.into()))
            }
            DxfObjectCode::ARC => {
                let mut a = Arc::new(Vector3::ZERO, 1.0, 0.0, 90.0);
                let mut ocs = Vector3::ZERO;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut a.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        10 => ocs.x = reader.value().as_f64(),
                        20 => ocs.y = reader.value().as_f64(),
                        30 => ocs.z = reader.value().as_f64(),
                        39 => a.thickness = reader.value().as_f64(),
                        40 => a.radius = reader.value().as_f64(),
                        50 => a.start_angle = reader.value().as_f64(),
                        51 => a.end_angle = reader.value().as_f64(),
                        _ => {}
                    }
                }
                a.center = MathHelper::transform_ocs_to_wcs(
                    Vector2::new(ocs.x, ocs.y),
                    a.common.normal,
                    ocs.z,
                );
                Ok(Some(a.into()))
            }
            DxfObjectCode::POINT => {
                let mut p = Point::new(Vector3::ZERO);
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut p.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        10 => p.position.x = reader.value().as_f64(),
                        20 => p.position.y = reader.value().as_f64(),
                        30 => p.position.z = reader.value().as_f64(),
                        39 => p.thickness = reader.value().as_f64(),
                        50 => p.rotation = reader.value().as_f64(),
                        _ => {}
                    }
                }
                Ok(Some(p.into()))
            }
            DxfObjectCode::TEXT => {
                let mut t = Text::new("", Vector3::ZERO, 1.0);
                let mut first = Vector3::ZERO;
                let mut second = Vector3::ZERO;
                let mut has_second = false;
                let mut h_align = 0i16;
                let mut v_align = 0i16;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut t.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        1 => t.value = reader.value().as_str().to_string(),
                        7 => t.style = reader.value().as_str().to_string(),
                        10 => first.x = reader.value().as_f64(),
                        20 => first.y = reader.value().as_f64(),
                        30 => first.z = reader.value().as_f64(),
                        11 => {
                            second.x = reader.value().as_f64();
                            has_second = true;
                        }
                        21 => {
                            second.y = reader.value().as_f64();
                            has_second = true;
                        }
                        31 => {
                            second.z = reader.value().as_f64();
                            has_second = true;
                        }
                        39 => t.thickness = reader.value().as_f64(),
                        40 => t.height = reader.value().as_f64(),
                        41 => t.width_factor = reader.value().as_f64(),
                        50 => t.rotation = reader.value().as_f64(),
                        51 => t.oblique_angle = reader.value().as_f64(),
                        71 => {
                            let gen = reader.value().as_i16();
                            t.is_backward = (gen & 2) != 0;
                            t.is_upside_down = (gen & 4) != 0;
                        }
                        72 => h_align = reader.value().as_i16(),
                        73 => v_align = reader.value().as_i16(),
                        _ => {}
                    }
                }
                t.alignment = TextAlignment::from_dxf_codes(h_align, v_align);
                let ocs = if matches!(
                    t.alignment,
                    TextAlignment::BaselineLeft | TextAlignment::Aligned | TextAlignment::Fit
                ) || !has_second
                {
                    first
                } else {
                    second
                };
                if has_second && matches!(t.alignment, TextAlignment::Aligned | TextAlignment::Fit) {
                    t.second_alignment_point = Some(Vector2::new(second.x, second.y));
                }
                t.position = MathHelper::transform_ocs_to_wcs(
                    Vector2::new(ocs.x, ocs.y),
                    t.common.normal,
                    ocs.z,
                );
                Ok(Some(t.into()))
            }
            DxfObjectCode::SOLID => {
                let mut s = Solid::new(Vector2::ZERO, Vector2::ZERO, Vector2::ZERO, Vector2::ZERO);
                let mut has_fourth = false;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut s.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        10 => s.first_vertex.x = reader.value().as_f64(),
                        20 => s.first_vertex.y = reader.value().as_f64(),
                        30 => s.elevation = reader.value().as_f64(),
                        11 => s.second_vertex.x = reader.value().as_f64(),
                        21 => s.second_vertex.y = reader.value().as_f64(),
                        12 => s.third_vertex.x = reader.value().as_f64(),
                        22 => s.third_vertex.y = reader.value().as_f64(),
                        13 => {
                            s.fourth_vertex.x = reader.value().as_f64();
                            has_fourth = true;
                        }
                        23 => {
                            s.fourth_vertex.y = reader.value().as_f64();
                            has_fourth = true;
                        }
                        39 => s.thickness = reader.value().as_f64(),
                        _ => {}
                    }
                }
                if !has_fourth {
                    s.fourth_vertex = s.third_vertex;
                }
                Ok(Some(s.into()))
            }
            DxfObjectCode::TRACE => {
                let mut tr = Trace::new(Vector2::ZERO, Vector2::ZERO, Vector2::ZERO, Vector2::ZERO);
                let mut has_fourth = false;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut tr.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        10 => tr.first_vertex.x = reader.value().as_f64(),
                        20 => tr.first_vertex.y = reader.value().as_f64(),
                        30 => tr.elevation = reader.value().as_f64(),
                        11 => tr.second_vertex.x = reader.value().as_f64(),
                        21 => tr.second_vertex.y = reader.value().as_f64(),
                        12 => tr.third_vertex.x = reader.value().as_f64(),
                        22 => tr.third_vertex.y = reader.value().as_f64(),
                        13 => {
                            tr.fourth_vertex.x = reader.value().as_f64();
                            has_fourth = true;
                        }
                        23 => {
                            tr.fourth_vertex.y = reader.value().as_f64();
                            has_fourth = true;
                        }
                        39 => tr.thickness = reader.value().as_f64(),
                        _ => {}
                    }
                }
                if !has_fourth {
                    tr.fourth_vertex = tr.third_vertex;
                }
                Ok(Some(tr.into()))
            }
            DxfObjectCode::FACE_3D => {
                let mut f = Face3D::new(Vector3::ZERO, Vector3::ZERO, Vector3::ZERO, Vector3::ZERO);
                let mut has_fourth = false;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut f.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        10 => f.first_vertex.x = reader.value().as_f64(),
                        20 => f.first_vertex.y = reader.value().as_f64(),
                        30 => f.first_vertex.z = reader.value().as_f64(),
                        11 => f.second_vertex.x = reader.value().as_f64(),
                        21 => f.second_vertex.y = reader.value().as_f64(),
                        31 => f.second_vertex.z = reader.value().as_f64(),
                        12 => f.third_vertex.x = reader.value().as_f64(),
                        22 => f.third_vertex.y = reader.value().as_f64(),
                        32 => f.third_vertex.z = reader.value().as_f64(),
                        13 => {
                            f.fourth_vertex.x = reader.value().as_f64();
                            has_fourth = true;
                        }
                        23 => {
                            f.fourth_vertex.y = reader.value().as_f64();
                            has_fourth = true;
                        }
                        33 => {
                            f.fourth_vertex.z = reader.value().as_f64();
                            has_fourth = true;
                        }
                        70 => {
                            f.edge_flags =
                                Face3DEdgeFlags::from_bits_truncate(reader.value().as_i16());
                        }
                        _ => {}
                    }
                }
                if !has_fourth {
                    f.fourth_vertex = f.third_vertex;
                }
                Ok(Some(f.into()))
            }
            DxfObjectCode::SHAPE => {
                let mut s = Shape::new("", "", Vector3::ZERO, 1.0);
                let mut ocs = Vector3::ZERO;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut s.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        2 => s.name = reader.value().as_str().to_string(),
                        10 => ocs.x = reader.value().as_f64(),
                        20 => ocs.y = reader.value().as_f64(),
                        30 => ocs.z = reader.value().as_f64(),
                        39 => s.thickness = reader.value().as_f64(),
                        40 => s.size = reader.value().as_f64(),
                        41 => s.width_factor = reader.value().as_f64(),
                        50 => s.rotation = reader.value().as_f64(),
                        51 => s.oblique_angle = reader.value().as_f64(),
                        _ => {}
                    }
                }
                s.position = MathHelper::transform_ocs_to_wcs(
                    Vector2::new(ocs.x, ocs.y),
                    s.common.normal,
                    ocs.z,
                );
                Ok(Some(s.into()))
            }
            DxfObjectCode::INSERT => {
                let mut ins = Insert::with_position("", Vector3::ZERO);
                let mut ocs = Vector3::ZERO;
                let mut has_attribs = false;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut ins.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        2 => ins.block_name = reader.value().as_str().to_string(),
                        10 => ocs.x = reader.value().as_f64(),
                        20 => ocs.y = reader.value().as_f64(),
                        30 => ocs.z = reader.value().as_f64(),
                        41 => ins.scale.x = reader.value().as_f64(),
                        42 => ins.scale.y = reader.value().as_f64(),
                        43 => ins.scale.z = reader.value().as_f64(),
                        44 => ins.column_spacing = reader.value().as_f64(),
                        45 => ins.row_spacing = reader.value().as_f64(),
                        50 => ins.rotation = reader.value().as_f64(),
                        66 => has_attribs = reader.value().as_i16() != 0,
                        70 => ins.column_count = reader.value().as_i16().max(1),
                        71 => ins.row_count = reader.value().as_i16().max(1),
                        _ => {}
                    }
                }
                ins.position = MathHelper::transform_ocs_to_wcs(
                    Vector2::new(ocs.x, ocs.y),
                    ins.common.normal,
                    ocs.z,
                );
                if has_attribs {
                    while !reader.is_eof() && reader.code() == 0 {
                        let sub = reader.value().as_str().to_ascii_uppercase();
                        if sub == DxfObjectCode::END_SEQUENCE {
                            while reader.next()? && reader.code() != 0 {}
                            break;
                        } else if sub == DxfObjectCode::ATTRIBUTE {
                            ins.attributes.push(Self::read_r12_attrib(reader)?);
                        } else {
                            break;
                        }
                    }
                }
                Ok(Some(ins.into()))
            }
            DxfObjectCode::POLYLINE => {
                let mut common = EntityCommon::new(EntityType::Polyline2D, DxfObjectCode::POLYLINE);
                let mut flags: i16 = 0;
                let mut elevation = 0.0;
                let mut thickness = 0.0;
                let mut def_start_w = 0.0;
                let mut def_end_w = 0.0;
                let mut m_count = 0i16;
                let mut n_count = 0i16;
                let mut density_m = PolygonMesh::DEFAULT_SURF_U;
                let mut density_n = PolygonMesh::DEFAULT_SURF_V;
                let mut smooth_type = 0i16;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        30 => elevation = reader.value().as_f64(),
                        39 => thickness = reader.value().as_f64(),
                        40 => def_start_w = reader.value().as_f64(),
                        41 => def_end_w = reader.value().as_f64(),
                        70 => flags = reader.value().as_i16(),
                        71 => m_count = reader.value().as_i16(),
                        72 => n_count = reader.value().as_i16(),
                        73 => density_m = reader.value().as_i16(),
                        74 => density_n = reader.value().as_i16(),
                        75 => smooth_type = reader.value().as_i16(),
                        _ => {}
                    }
                }
                let is_polyface = (flags & 64) != 0;
                let is_polygon_mesh = (flags & 16) != 0;
                let is_3d = (flags & 8) != 0;
                let is_closed = (flags & 1) != 0;
                let is_spline_fit = (flags & 4) != 0;
                let is_curve_fit = (flags & 2) != 0;
                let mut verts_2d = Vec::new();
                let mut control_verts_2d = Vec::new();
                let mut verts_2d_tangents: Vec<Option<f64>> = Vec::new();
                let mut verts_2d_flags: Vec<i16> = Vec::new();
                let mut verts_3d = Vec::new();
                let mut control_verts_3d = Vec::new();
                let mut fitted_verts_3d = Vec::new();
                let mut faces = Vec::new();
                let mut seqend_handle: Option<String> = None;
                while !reader.is_eof() && reader.code() == 0 {
                    let sub = reader.value().as_str().to_ascii_uppercase();
                    if sub == DxfObjectCode::END_SEQUENCE {
                        while reader.next()? && reader.code() != 0 {
                            if reader.code() == 5 {
                                let h = reader.value().as_str().trim().to_string();
                                if !h.is_empty() {
                                    seqend_handle = Some(h);
                                }
                            }
                        }
                        break;
                    } else if sub == DxfObjectCode::VERTEX {
                        let mut vx = 0.0;
                        let mut vy = 0.0;
                        let mut vz = elevation;
                        let mut sw = def_start_w;
                        let mut ew = def_end_w;
                        let mut bulge = 0.0;
                        let mut tangent: Option<f64> = None;
                        let mut vflags = 0i16;
                        let mut vlayer: Option<String> = None;
                        let mut vlinetype: Option<String> = None;
                        let mut vcolor: Option<AciColor> = None;
                        let mut vcolor_name: Option<String> = None;
                        let mut vlineweight: Option<Lineweight> = None;
                        let mut vtransparency: Option<Transparency> = None;
                        let mut fi = [0i16; 4];
                        while reader.next()? && reader.code() != 0 {
                            match reader.code() {
                                6 => vlinetype = Some(reader.value().as_str().to_string()),
                                8 => vlayer = Some(reader.value().as_str().to_string()),
                                62 => {
                                    if !vcolor.is_some_and(|c| c.use_true_color) {
                                        vcolor = Some(AciColor::from_cad_index(
                                            reader.value().as_i16(),
                                        ));
                                    }
                                }
                                370 => {
                                    if let Some(lw) = Lineweight::from_i16(reader.value().as_i16())
                                    {
                                        vlineweight = Some(lw);
                                    }
                                }
                                420 => {
                                    vcolor =
                                        Some(AciColor::from_true_color(reader.value().as_i32()));
                                }
                                430 => {
                                    let cn = reader.value().as_str().to_string();
                                    if !cn.is_empty() {
                                        vcolor_name = Some(cn);
                                    }
                                }
                                440 => {
                                    vtransparency = Some(Transparency::from_dxf_alpha_value(
                                        reader.value().as_i32(),
                                    ));
                                }
                                10 => vx = reader.value().as_f64(),
                                20 => vy = reader.value().as_f64(),
                                30 => vz = reader.value().as_f64(),
                                40 => sw = reader.value().as_f64(),
                                41 => ew = reader.value().as_f64(),
                                42 => bulge = reader.value().as_f64(),
                                50 => tangent = Some(reader.value().as_f64()),
                                70 => vflags = reader.value().as_i16(),
                                71 => fi[0] = reader.value().as_i16(),
                                72 => fi[1] = reader.value().as_i16(),
                                73 => fi[2] = reader.value().as_i16(),
                                74 => fi[3] = reader.value().as_i16(),
                                _ => {}
                            }
                        }
                        if is_polyface {
                            if (vflags & 128) != 0 && (vflags & 64) == 0 {
                                let indices: Vec<i16> = fi.into_iter().filter(|&i| i != 0).collect();
                                if !indices.is_empty() {
                                    let mut face = PolyfaceMeshFace::new(indices);
                                    face.face_layer = vlayer;
                                    face.face_linetype = vlinetype;
                                    face.face_color = vcolor;
                                    face.face_color_name = vcolor_name;
                                    face.face_lineweight = vlineweight;
                                    face.face_transparency = vtransparency;
                                    faces.push(face);
                                }
                            } else {
                                verts_3d.push(Vector3::new(vx, vy, vz));
                            }
                        } else if is_polygon_mesh || is_3d {
                            let pt = Vector3::new(vx, vy, vz);
                            if is_spline_fit {
                                if (vflags & VertexTypeFlags::SPLINE_CONTROL_FRAME.bits()) != 0 {
                                    control_verts_3d.push(pt);
                                } else if (vflags & VertexTypeFlags::SPLINE_VERTEX_CREATED.bits())
                                    != 0
                                {
                                    fitted_verts_3d.push(pt);
                                } else {
                                    verts_3d.push(pt);
                                }
                            } else {
                                verts_3d.push(pt);
                            }
                        } else {
                            let mut v = Polyline2DVertex::with_bulge(vx, vy, bulge);
                            v.start_width = sw;
                            v.end_width = ew;
                            if is_spline_fit
                                && (vflags & VertexTypeFlags::SPLINE_CONTROL_FRAME.bits()) != 0
                            {
                                control_verts_2d.push(v);
                            } else {
                                verts_2d.push(v);
                                verts_2d_tangents.push(tangent);
                                verts_2d_flags.push(vflags);
                            }
                        }
                    } else {
                        break;
                    }
                }
                if is_polyface {
                    let mut pf = PolyfaceMesh::new(verts_3d, faces);
                    common.entity_type = EntityType::PolyfaceMesh;
                    pf.common = common;
                    pf.end_sequence_handle = seqend_handle;
                    Ok(Some(pf.into()))
                } else if is_polygon_mesh {
                    let (primary_verts, fitted_verts) = if is_spline_fit {
                        if !control_verts_3d.is_empty() {
                            (control_verts_3d, fitted_verts_3d)
                        } else if !verts_3d.is_empty() {
                            (verts_3d, fitted_verts_3d)
                        } else {
                            (fitted_verts_3d, Vec::new())
                        }
                    } else {
                        (verts_3d, Vec::new())
                    };
                    let mut pm = PolygonMesh::new(m_count, n_count, primary_verts);
                    common.entity_type = EntityType::PolygonMesh;
                    pm.common = common;
                    pm.spline_fit_vertexes = fitted_verts;
                    pm.is_spline_fit = is_spline_fit;
                    pm.is_closed_in_m = (flags & 1) != 0;
                    pm.is_closed_in_n = (flags & 32) != 0;
                    pm.density_m = density_m;
                    pm.density_n = density_n;
                    pm.smooth_type = match smooth_type {
                        5 => PolylineSmoothType::Quadratic,
                        6 => PolylineSmoothType::Cubic,
                        8 => PolylineSmoothType::Bezier,
                        _ => PolylineSmoothType::NoSmooth,
                    };
                    pm.end_sequence_handle = seqend_handle;
                    Ok(Some(pm.into()))
                } else if is_3d {
                    let (primary_verts, fitted_verts) = if is_spline_fit {
                        if !control_verts_3d.is_empty() {
                            (control_verts_3d, fitted_verts_3d)
                        } else if !verts_3d.is_empty() {
                            (verts_3d, fitted_verts_3d)
                        } else {
                            (fitted_verts_3d, Vec::new())
                        }
                    } else {
                        (verts_3d, Vec::new())
                    };
                    let mut pl = Polyline3D::new(primary_verts, is_closed);
                    common.entity_type = EntityType::Polyline3D;
                    pl.common = common;
                    pl.spline_fit_vertexes = fitted_verts;
                    pl.is_spline_fit = is_spline_fit;
                    pl.linetype_generation = (flags & 128) != 0;
                    pl.smooth_type = match smooth_type {
                        5 => PolylineSmoothType::Quadratic,
                        6 => PolylineSmoothType::Cubic,
                        8 => PolylineSmoothType::Bezier,
                        _ => PolylineSmoothType::NoSmooth,
                    };
                    pl.end_sequence_handle = seqend_handle;
                    Ok(Some(pl.into()))
                } else {
                    let (primary_2d, ctrl_2d, tangents_2d, vflags_2d) =
                        if verts_2d.is_empty() && !control_verts_2d.is_empty() {
                            let count = control_verts_2d.len();
                            (
                                control_verts_2d,
                                Vec::new(),
                                Vec::new(),
                                vec![VertexTypeFlags::SPLINE_CONTROL_FRAME.bits(); count],
                            )
                        } else {
                            (verts_2d, control_verts_2d, verts_2d_tangents, verts_2d_flags)
                        };
                    let mut pl = Polyline2D::new(primary_2d, is_closed);
                    pl.common = common;
                    pl.elevation = elevation;
                    pl.thickness = thickness;
                    pl.linetype_generation = (flags & 128) != 0;
                    pl.legacy_default_start_width = def_start_w;
                    pl.legacy_default_end_width = def_end_w;
                    pl.end_sequence_handle = seqend_handle;
                    pl.smooth_type = match smooth_type {
                        5 => PolylineSmoothType::Quadratic,
                        6 => PolylineSmoothType::Cubic,
                        8 => PolylineSmoothType::Bezier,
                        _ => PolylineSmoothType::NoSmooth,
                    };
                    pl.is_curve_fit = is_curve_fit;
                    pl.is_spline_fit = is_spline_fit;
                    if tangents_2d.iter().any(Option::is_some) {
                        pl.vertex_tangents = tangents_2d;
                    }
                    if vflags_2d.iter().any(|&f| f != 0) {
                        pl.vertex_flags = vflags_2d;
                    }
                    pl.spline_control_vertexes = ctrl_2d;
                    pl.is_heavyweight = pl.smooth_type != PolylineSmoothType::NoSmooth
                        || pl.is_curve_fit
                        || pl.is_spline_fit
                        || !pl.vertex_tangents.is_empty()
                        || !pl.vertex_flags.is_empty()
                        || !pl.spline_control_vertexes.is_empty();
                    Ok(Some(pl.into()))
                }
            }
            DxfObjectCode::DIMENSION => {
                let mut d = Dimension::linear(Vector2::ZERO, Vector2::ZERO, 0.0, 0.0);
                let mut mid_raw = Vector3::ZERO;
                let mut has_mid = false;
                let mut pt15 = Vector3::ZERO;
                let mut has_pt15 = false;
                let mut pt16 = Vector3::ZERO;
                let mut has_pt16 = false;
                let mut raw_type = 0i16;
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut d.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        1 => {
                            let s = reader.value().as_str();
                            if !s.is_empty() {
                                d.user_text = Some(s.to_string());
                            }
                        }
                        2 => d.block_name = reader.value().as_str().to_string(),
                        3 => d.style = reader.value().as_str().to_string(),
                        10 => d.definition_point.x = reader.value().as_f64(),
                        20 => d.definition_point.y = reader.value().as_f64(),
                        30 => d.definition_point.z = reader.value().as_f64(),
                        11 => {
                            mid_raw.x = reader.value().as_f64();
                            has_mid = true;
                        }
                        21 => {
                            mid_raw.y = reader.value().as_f64();
                            has_mid = true;
                        }
                        31 => {
                            mid_raw.z = reader.value().as_f64();
                            has_mid = true;
                        }
                        13 => d.first_reference_point.x = reader.value().as_f64(),
                        23 => d.first_reference_point.y = reader.value().as_f64(),
                        33 => d.first_reference_point.z = reader.value().as_f64(),
                        14 => d.second_reference_point.x = reader.value().as_f64(),
                        24 => d.second_reference_point.y = reader.value().as_f64(),
                        34 => d.second_reference_point.z = reader.value().as_f64(),
                        15 => {
                            pt15.x = reader.value().as_f64();
                            has_pt15 = true;
                        }
                        25 => {
                            pt15.y = reader.value().as_f64();
                            has_pt15 = true;
                        }
                        35 => {
                            pt15.z = reader.value().as_f64();
                            has_pt15 = true;
                        }
                        16 => {
                            pt16.x = reader.value().as_f64();
                            has_pt16 = true;
                        }
                        26 => {
                            pt16.y = reader.value().as_f64();
                            has_pt16 = true;
                        }
                        36 => {
                            pt16.z = reader.value().as_f64();
                            has_pt16 = true;
                        }
                        40 => d.leader_length = reader.value().as_f64(),
                        50 => d.rotation = reader.value().as_f64(),
                        52 => d.oblique_angle = reader.value().as_f64(),
                        53 => d.text_rotation = reader.value().as_f64(),
                        70 => {
                            raw_type = reader.value().as_i16();
                            if let Some(dt) = DimensionType::from_i16(raw_type) {
                                d.dimension_type = dt;
                            }
                            d.text_position_manually_set_flag = (raw_type & 128) != 0;
                        }
                        _ => {}
                    }
                }
                if d.dimension_type == DimensionType::Ordinate {
                    d.ordinate_axis = if (raw_type & 64) != 0 {
                        OrdinateDimensionAxis::X
                    } else {
                        OrdinateDimensionAxis::Y
                    };
                }
                if has_mid {
                    let mid_wcs = if d.common.normal != Vector3::UNIT_Z {
                        MathHelper::transform_3d(
                            mid_raw,
                            d.common.normal,
                            CoordinateSystem::Object,
                            CoordinateSystem::World,
                        )
                    } else {
                        mid_raw
                    };
                    d.text_reference_point = Vector2::new(mid_wcs.x, mid_wcs.y);
                    d.elevation = mid_wcs.z;
                }
                if has_pt15 {
                    match d.dimension_type {
                        DimensionType::Radius | DimensionType::Diameter => {
                            d.first_reference_point = pt15;
                        }
                        _ => {
                            d.arc_definition_point = pt15;
                        }
                    }
                }
                if has_pt16 {
                    d.second_arc_definition_point = if d.common.normal != Vector3::UNIT_Z {
                        MathHelper::transform_3d(
                            pt16,
                            d.common.normal,
                            CoordinateSystem::Object,
                            CoordinateSystem::World,
                        )
                    } else {
                        pt16
                    };
                }
                Ok(Some(d.into()))
            }
            DxfObjectCode::VIEWPORT => {
                let mut vp = Viewport::new();
                let mut advance = true;
                while !advance || reader.next()? {
                    advance = true;
                    if reader.is_eof() || reader.code() == 0 {
                        break;
                    }
                    let code = reader.code();
                    match Self::apply_r12_common(&mut vp.common, code, reader)? {
                        R12CommonResult::Handled => continue,
                        R12CommonResult::XDataConsumed => {
                            if reader.is_eof() || reader.code() == 0 {
                                break;
                            }
                            advance = false;
                            continue;
                        }
                        R12CommonResult::Unhandled => {}
                    }
                    match code {
                        10 => vp.center.x = reader.value().as_f64(),
                        20 => vp.center.y = reader.value().as_f64(),
                        30 => vp.center.z = reader.value().as_f64(),
                        40 => vp.width = reader.value().as_f64(),
                        41 => vp.height = reader.value().as_f64(),
                        68 => vp.stacking = reader.value().as_i16(),
                        69 => vp.id = reader.value().as_i16(),
                        _ => {}
                    }
                }
                Ok(Some(vp.into()))
            }
            _ => Ok(None),
        }
    }
}
