use std::collections::{HashMap, HashSet};

use crate::entities::{MTextColumnStorage, MTextColumnType, MTextColumns};
use crate::error::{DxfError, Result};
use crate::header::DxfVersion;
use crate::io::dxf_tag::DxfTag;
use crate::vector3::Vector3;
use crate::x_data_code::XDataCode;
use crate::x_data_record::{XDataRecord, XDataValue};

/// Codec for R2007+ direct, R2018 embedded, and legacy ACAD XData `MTextColumns` serialization.
///
/// Mirrors `netDxf.IO.DxfMTextColumns`.
pub struct DxfMTextColumns;

impl DxfMTextColumns {
    /// Parses direct R2007+ MTEXT column tags (`46`, `75`, `76`, `78`, `79`, `48`, `49`, `50`) from a tag slice.
    pub fn parse_direct_tags(tags: &[DxfTag]) -> Result<(Option<MTextColumns>, Option<f64>)> {
        let mut columns: Option<MTextColumns> = None;
        let mut defined_height: Option<f64> = None;
        let mut idx = 0usize;

        while idx < tags.len() {
            let tag = &tags[idx];
            match tag.code {
                46 => {
                    let h = tag.value.as_f64();
                    if !h.is_finite() || h < 0.0 {
                        return Err(DxfError::InvalidValue(
                            "MTEXT defined height must be finite and non-negative.".to_string(),
                        ));
                    }
                    defined_height = Some(h);
                }
                75 | 76 | 78 | 79 | 48 | 49 => {
                    let cols = columns.get_or_insert_with(|| MTextColumns {
                        storage: MTextColumnStorage::Direct,
                        ..Default::default()
                    });
                    if cols.storage != MTextColumnStorage::Direct {
                        return Err(DxfError::InvalidValue(
                            "Mixed MTEXT column representations.".to_string(),
                        ));
                    }
                    match tag.code {
                        75 => cols.column_type = parse_column_type(tag.value.as_i16())?,
                        76 => cols.count = i32::from(tag.value.as_i16()),
                        78 => cols.flow_reversed = parse_column_flag(tag.value.as_i16())?,
                        79 => cols.auto_height = parse_column_flag(tag.value.as_i16())?,
                        48 => cols.width = tag.value.as_f64(),
                        49 => cols.gutter = tag.value.as_f64(),
                        _ => unreachable!(),
                    }
                }
                50 => {
                    if let Some(cols) = columns.as_mut() {
                        if cols.column_type == MTextColumnType::Dynamic && !cols.auto_height {
                            let count = tag.value.as_f64();
                            if !count.is_finite()
                                || count.fract() != 0.0
                                || count as i32 != cols.count
                            {
                                return Err(DxfError::InvalidValue(
                                    "Invalid MTEXT column height count.".to_string(),
                                ));
                            }
                            let n = count as usize;
                            for _ in 0..n {
                                idx += 1;
                                let Some(h_tag) = tags.get(idx) else {
                                    return Err(DxfError::InvalidValue(
                                        "Truncated MTEXT column height sequence.".to_string(),
                                    ));
                                };
                                if h_tag.code != 50 {
                                    return Err(DxfError::InvalidValue(
                                        "Truncated MTEXT column height sequence.".to_string(),
                                    ));
                                }
                                cols.heights.push(h_tag.value.as_f64());
                            }
                        }
                    }
                }
                _ => {}
            }
            idx += 1;
        }

        if let Some(cols) = columns.as_mut() {
            if let Some(h) = defined_height {
                cols.defined_height = h;
            }
            cols.validate().map_err(DxfError::InvalidValue)?;
        }
        Ok((columns, defined_height))
    }

    /// Parses an R2018 `101 "Embedded Object"` MTEXT column block.
    pub fn parse_embedded_tags(tags: &[DxfTag]) -> Result<MTextColumns> {
        let Some(first) = tags.first() else {
            return Err(DxfError::InvalidValue(
                "Missing MTEXT embedded object marker.".to_string(),
            ));
        };
        if first.code != 101 || first.value.as_str() != "Embedded Object" {
            return Err(DxfError::InvalidValue(
                "Unrecognized MTEXT embedded object marker.".to_string(),
            ));
        }
        let mut columns = MTextColumns {
            storage: MTextColumnStorage::Embedded,
            ..Default::default()
        };
        let mut count = 0i32;
        let mut total_width = 0.0f64;
        let mut has_type = false;
        let mut seen: HashSet<i16> = HashSet::new();
        let mut dir = Vector3::ZERO;
        let mut pos = Vector3::ZERO;

        for tag in &tags[1..] {
            if tag.code == 0 || tag.code == 1001 {
                break;
            }
            if tag.code != 46 && !seen.insert(tag.code) {
                return Err(DxfError::InvalidValue(format!(
                    "Duplicate MTEXT embedded field: {}",
                    tag.code
                )));
            }
            match tag.code {
                10 => dir.x = tag.value.as_f64(),
                20 => dir.y = tag.value.as_f64(),
                30 => dir.z = tag.value.as_f64(),
                11 => pos.x = tag.value.as_f64(),
                21 => pos.y = tag.value.as_f64(),
                31 => pos.z = tag.value.as_f64(),
                40 => columns.embedded_reference_width = Some(tag.value.as_f64()),
                70 => {
                    if tag.value.as_i16() != 1 {
                        return Err(DxfError::InvalidValue(
                            "Unsupported MTEXT embedded object version.".to_string(),
                        ));
                    }
                }
                41 => columns.defined_height = tag.value.as_f64(),
                42 => {
                    total_width = tag.value.as_f64();
                    if !total_width.is_finite() || total_width < 0.0 {
                        return Err(DxfError::InvalidValue(
                            "Embedded MTEXT total width must be non-negative.".to_string(),
                        ));
                    }
                }
                43 => {
                    // total height validated implicitly; kept via heights/defined_height
                    let th = tag.value.as_f64();
                    if !th.is_finite() || th < 0.0 {
                        return Err(DxfError::InvalidValue(
                            "Embedded MTEXT total height must be non-negative.".to_string(),
                        ));
                    }
                }
                71 => {
                    columns.column_type = parse_column_type(tag.value.as_i16())?;
                    has_type = true;
                }
                72 => count = i32::from(tag.value.as_i16()),
                73 => columns.auto_height = parse_column_flag(tag.value.as_i16())?,
                74 => columns.flow_reversed = parse_column_flag(tag.value.as_i16())?,
                44 => columns.width = tag.value.as_f64(),
                45 => columns.gutter = tag.value.as_f64(),
                46 => columns.heights.push(tag.value.as_f64()),
                101 => {
                    return Err(DxfError::InvalidValue(
                        "Multiple embedded objects on one MTEXT are unsupported.".to_string(),
                    ));
                }
                _ => {}
            }
        }

        if !has_type {
            return Err(DxfError::InvalidValue(
                "MTEXT embedded object has no column type.".to_string(),
            ));
        }
        for required in [70i16, 41, 42, 43, 71, 72, 44, 45, 73, 74] {
            if !seen.contains(&required) {
                return Err(DxfError::InvalidValue(format!(
                    "Missing MTEXT embedded field: {required}"
                )));
            }
        }
        for first_code in [10i16, 11] {
            let comps = usize::from(seen.contains(&first_code))
                + usize::from(seen.contains(&(first_code + 10)))
                + usize::from(seen.contains(&(first_code + 20)));
            if comps != 0 && comps != 3 {
                return Err(DxfError::InvalidValue(format!(
                    "An embedded MTEXT vector requires all three components: {first_code}"
                )));
            }
        }
        if seen.contains(&10) {
            columns.embedded_text_direction = Some(dir);
        }
        if seen.contains(&11) {
            columns.embedded_insertion_point = Some(pos);
        }
        if columns.column_type == MTextColumnType::None {
            count = 1;
        } else if columns.column_type == MTextColumnType::Dynamic
            && columns.auto_height
            && count == 0
        {
            let denom = columns.width + columns.gutter;
            let inferred = if denom > 0.0 {
                (total_width + columns.gutter) / denom
            } else {
                f64::NAN
            };
            if !inferred.is_finite()
                || inferred < 1.0
                || inferred > f64::from(i16::MAX)
                || (inferred - inferred.round()).abs() > 1e-5
            {
                return Err(DxfError::InvalidValue(
                    "Cannot infer an integral automatic MTEXT column count from total width."
                        .to_string(),
                ));
            }
            count = inferred.round() as i32;
        }
        columns.count = count;
        columns.stored_total_width = Some(total_width);
        columns.validate().map_err(DxfError::InvalidValue)?;
        Ok(columns)
    }

    /// Parses legacy ACAD XData MTEXT column sections, returning `(columns, defined_height, remaining_acad_records)`.
    pub fn parse_legacy_xdata(
        records: &[XDataRecord],
    ) -> Result<(Option<MTextColumns>, Option<f64>, Vec<XDataRecord>)> {
        let mut sections: HashMap<String, Vec<XDataRecord>> = HashMap::new();
        let mut retained = Vec::new();
        let mut active_name: Option<String> = None;

        for rec in records {
            let marker = if rec.code == XDataCode::String {
                match &rec.value {
                    XDataValue::String(s) => Some(s.as_str()),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(m) = marker {
                if matches!(
                    m,
                    "ACAD_MTEXT_COLUMN_INFO_BEGIN"
                        | "ACAD_MTEXT_COLUMNS_BEGIN"
                        | "ACAD_MTEXT_DEFINED_HEIGHT_BEGIN"
                ) {
                    if active_name.is_some() || sections.contains_key(m) {
                        return Err(DxfError::InvalidValue(
                            "Duplicate or nested MTEXT column XDATA section.".to_string(),
                        ));
                    }
                    active_name = Some(m.to_string());
                    sections.insert(m.to_string(), Vec::new());
                    continue;
                }
            }
            if let Some(sec) = active_name.as_ref() {
                let end_marker = sec.replace("_BEGIN", "_END");
                if marker == Some(end_marker.as_str()) {
                    active_name = None;
                } else if let Some(bucket) = sections.get_mut(sec) {
                    bucket.push(rec.clone());
                }
            } else {
                retained.push(rec.clone());
            }
        }
        if active_name.is_some() {
            return Err(DxfError::InvalidValue(
                "Unterminated MTEXT column XDATA section.".to_string(),
            ));
        }

        let mut columns: Option<MTextColumns> = None;
        if let Some(info) = sections.get("ACAD_MTEXT_COLUMN_INFO_BEGIN") {
            let mut cols = MTextColumns {
                storage: MTextColumnStorage::LegacyLinked,
                ..Default::default()
            };
            let mut i = 0usize;
            while i < info.len() {
                let code = xdata_short(info, i)?;
                i += 1;
                if i >= info.len() {
                    return Err(DxfError::InvalidValue(
                        "Truncated MTEXT column XDATA field.".to_string(),
                    ));
                }
                match code {
                    75 => cols.column_type = parse_column_type(xdata_short(info, i)?)?,
                    76 => cols.count = i32::from(xdata_short(info, i)?),
                    78 => cols.flow_reversed = parse_column_flag(xdata_short(info, i)?)?,
                    79 => cols.auto_height = parse_column_flag(xdata_short(info, i)?)?,
                    48 => cols.width = xdata_real(info, i)?,
                    49 => cols.gutter = xdata_real(info, i)?,
                    50 => {
                        let count = xdata_short(info, i)?;
                        if count < 0 {
                            return Err(DxfError::InvalidValue(
                                "Negative MTEXT column height count.".to_string(),
                            ));
                        }
                        for _ in 0..count {
                            i += 1;
                            cols.heights.push(xdata_real(info, i)?);
                        }
                    }
                    _ => {
                        return Err(DxfError::InvalidValue(format!(
                            "Unsupported MTEXT column XDATA field: {code}"
                        )));
                    }
                }
                i += 1;
            }
            columns = Some(cols);
        }

        if let Some(linked) = sections.get("ACAD_MTEXT_COLUMNS_BEGIN") {
            let Some(cols) = columns.as_mut() else {
                return Err(DxfError::InvalidValue(
                    "MTEXT linked columns have no column definition.".to_string(),
                ));
            };
            if linked.len() < 2 || xdata_short(linked, 0)? != 47 || xdata_short(linked, 1)? < 1 {
                return Err(DxfError::InvalidValue(
                    "Invalid MTEXT linked column header.".to_string(),
                ));
            }
            for rec in &linked[2..] {
                if rec.code != XDataCode::DatabaseHandle {
                    return Err(DxfError::InvalidValue(
                        "Expected MTEXT linked column handle.".to_string(),
                    ));
                }
                if let XDataValue::String(handle) = &rec.value {
                    if handle != "0" {
                        cols.linked_columns.push(handle.clone());
                    }
                }
            }
        }

        let mut defined_height: Option<f64> = None;
        if let Some(height) = sections.get("ACAD_MTEXT_DEFINED_HEIGHT_BEGIN") {
            if height.len() != 2 || xdata_short(height, 0)? != 46 {
                return Err(DxfError::InvalidValue(
                    "Invalid MTEXT defined height XDATA.".to_string(),
                ));
            }
            defined_height = Some(xdata_real(height, 1)?);
        }

        if let Some(cols) = columns.as_mut() {
            if let Some(h) = defined_height {
                cols.defined_height = h;
            }
            cols.validate().map_err(DxfError::InvalidValue)?;
        }

        Ok((columns, defined_height, retained))
    }

    /// Validates that `columns` storage mode is compatible with `version`.
    pub fn validate_for_version(columns: &MTextColumns, version: DxfVersion) -> Result<()> {
        columns.validate().map_err(DxfError::InvalidValue)?;
        match columns.storage {
            MTextColumnStorage::Embedded if version < DxfVersion::AutoCad2018 => {
                Err(DxfError::InvalidValue(
                    "Embedded MTEXT columns require DXF AutoCAD 2018 or later.".to_string(),
                ))
            }
            MTextColumnStorage::LegacyLinked if version >= DxfVersion::AutoCad2018 => {
                Err(DxfError::InvalidValue(
                    "Legacy linked MTEXT columns require a pre-2018 DXF version.".to_string(),
                ))
            }
            MTextColumnStorage::Direct if version < DxfVersion::AutoCad2007 => {
                Err(DxfError::InvalidValue(
                    "Direct MTEXT column tags require DXF AutoCAD 2007 or later.".to_string(),
                ))
            }
            _ => Ok(()),
        }
    }

    /// Emits DXF tags for direct R2007+ or embedded R2018+ MTEXT columns.
    pub fn write_column_tags(
        columns: &MTextColumns,
        text_position: Vector3,
        text_direction: Vector3,
        reference_width: f64,
        version: DxfVersion,
    ) -> Result<Vec<DxfTag>> {
        Self::validate_for_version(columns, version)?;
        let mut tags = Vec::new();
        if version >= DxfVersion::AutoCad2007 {
            tags.push(DxfTag::double(46, columns.defined_height));
        }
        match columns.storage {
            MTextColumnStorage::LegacyLinked => Ok(tags),
            MTextColumnStorage::Direct => {
                tags.push(DxfTag::int16(75, columns.column_type as i16));
                tags.push(DxfTag::int16(76, columns.count as i16));
                tags.push(DxfTag::int16(78, i16::from(columns.flow_reversed)));
                tags.push(DxfTag::int16(79, i16::from(columns.auto_height)));
                tags.push(DxfTag::double(48, columns.width));
                tags.push(DxfTag::double(49, columns.gutter));
                if !columns.heights.is_empty() {
                    tags.push(DxfTag::double(50, columns.heights.len() as f64));
                    for &h in &columns.heights {
                        tags.push(DxfTag::double(50, h));
                    }
                }
                Ok(tags)
            }
            MTextColumnStorage::Embedded => {
                let dir = columns.embedded_text_direction.unwrap_or(text_direction);
                let pos = columns.embedded_insertion_point.unwrap_or(text_position);
                tags.push(DxfTag::string(101, "Embedded Object"));
                tags.push(DxfTag::int16(70, 1));
                tags.push(DxfTag::double(10, dir.x));
                tags.push(DxfTag::double(20, dir.y));
                tags.push(DxfTag::double(30, dir.z));
                tags.push(DxfTag::double(11, pos.x));
                tags.push(DxfTag::double(21, pos.y));
                tags.push(DxfTag::double(31, pos.z));
                tags.push(DxfTag::double(
                    40,
                    columns.embedded_reference_width.unwrap_or(reference_width),
                ));
                tags.push(DxfTag::double(41, columns.defined_height));
                tags.push(DxfTag::double(
                    42,
                    columns
                        .stored_total_width
                        .unwrap_or_else(|| columns.total_width()),
                ));
                tags.push(DxfTag::double(43, columns.total_height()));
                tags.push(DxfTag::int16(71, columns.column_type as i16));
                let encoded_count =
                    if columns.column_type == MTextColumnType::Dynamic && columns.auto_height {
                        0i16
                    } else {
                        columns.count as i16
                    };
                tags.push(DxfTag::int16(72, encoded_count));
                tags.push(DxfTag::double(44, columns.width));
                tags.push(DxfTag::double(45, columns.gutter));
                tags.push(DxfTag::int16(73, i16::from(columns.auto_height)));
                tags.push(DxfTag::int16(74, i16::from(columns.flow_reversed)));
                for &h in &columns.heights {
                    tags.push(DxfTag::double(46, h));
                }
                Ok(tags)
            }
        }
    }

    /// Emits legacy ACAD XData records for pre-2018 linked columns and defined height.
    pub fn write_legacy_xdata(
        columns: Option<&MTextColumns>,
        defined_height: Option<f64>,
        version: DxfVersion,
    ) -> Vec<XDataRecord> {
        let mut records = Vec::new();
        if let Some(c) = columns {
            if c.storage == MTextColumnStorage::LegacyLinked {
                records.push(XDataRecord::string("ACAD_MTEXT_COLUMN_INFO_BEGIN"));
                push_int16_field(&mut records, 75, c.column_type as i16);
                push_int16_field(&mut records, 79, i16::from(c.auto_height));
                push_int16_field(&mut records, 76, c.count as i16);
                push_int16_field(&mut records, 78, i16::from(c.flow_reversed));
                push_real_field(&mut records, 48, c.width);
                push_real_field(&mut records, 49, c.gutter);
                if !c.heights.is_empty() {
                    push_int16_field(&mut records, 50, c.heights.len() as i16);
                    for &h in &c.heights {
                        records.push(XDataRecord::real(h));
                    }
                }
                records.push(XDataRecord::string("ACAD_MTEXT_COLUMN_INFO_END"));

                records.push(XDataRecord::string("ACAD_MTEXT_COLUMNS_BEGIN"));
                push_int16_field(&mut records, 47, c.count as i16);
                for handle in &c.linked_columns {
                    records.push(XDataRecord::new(
                        XDataCode::DatabaseHandle,
                        XDataValue::String(handle.clone()),
                    ));
                }
                records.push(XDataRecord::string("ACAD_MTEXT_COLUMNS_END"));
            }
        }

        let def_h = columns.map(|c| c.defined_height).or(defined_height);
        if let Some(h) = def_h {
            let needs_height = version < DxfVersion::AutoCad2018
                && columns.map_or(true, |c| {
                    c.column_type != MTextColumnType::Dynamic || c.auto_height
                });
            if needs_height {
                records.push(XDataRecord::string("ACAD_MTEXT_DEFINED_HEIGHT_BEGIN"));
                push_real_field(&mut records, 46, h);
                records.push(XDataRecord::string("ACAD_MTEXT_DEFINED_HEIGHT_END"));
            }
        }
        records
    }
}

fn parse_column_type(code: i16) -> Result<MTextColumnType> {
    match code {
        0 => Ok(MTextColumnType::None),
        1 => Ok(MTextColumnType::Static),
        2 => Ok(MTextColumnType::Dynamic),
        _ => Err(DxfError::InvalidValue(format!(
            "Unsupported MTEXT column type: {code}"
        ))),
    }
}

fn parse_column_flag(val: i16) -> Result<bool> {
    match val {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(DxfError::InvalidValue(format!(
            "Invalid MTEXT column boolean flag: {val}"
        ))),
    }
}

fn xdata_short(records: &[XDataRecord], idx: usize) -> Result<i16> {
    let rec = records.get(idx).ok_or_else(|| {
        DxfError::InvalidValue("Unexpected end of MTEXT column XDATA.".to_string())
    })?;
    if rec.code != XDataCode::Int16 {
        return Err(DxfError::InvalidValue(
            "Expected MTEXT column XDATA Int16.".to_string(),
        ));
    }
    match rec.value {
        XDataValue::Int16(v) => Ok(v),
        _ => Err(DxfError::InvalidValue(
            "Expected MTEXT column XDATA Int16 value.".to_string(),
        )),
    }
}

fn xdata_real(records: &[XDataRecord], idx: usize) -> Result<f64> {
    let rec = records.get(idx).ok_or_else(|| {
        DxfError::InvalidValue("Unexpected end of MTEXT column XDATA.".to_string())
    })?;
    if rec.code != XDataCode::Real {
        return Err(DxfError::InvalidValue(
            "Expected MTEXT column XDATA Real.".to_string(),
        ));
    }
    match rec.value {
        XDataValue::Real(v) => Ok(v),
        _ => Err(DxfError::InvalidValue(
            "Expected MTEXT column XDATA Real value.".to_string(),
        )),
    }
}

fn push_int16_field(records: &mut Vec<XDataRecord>, code: i16, value: i16) {
    records.push(XDataRecord::int16(code));
    records.push(XDataRecord::int16(value));
}

fn push_real_field(records: &mut Vec<XDataRecord>, code: i16, value: f64) {
    records.push(XDataRecord::int16(code));
    records.push(XDataRecord::real(value));
}
