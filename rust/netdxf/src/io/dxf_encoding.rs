use encoding_rs::{Encoding, BIG5, EUC_KR, GBK, SHIFT_JIS, UTF_8, WINDOWS_1252};

/// DOS CP437 high-byte (0x80..=0xFF) to Unicode mapping table.
const CP437_HIGH: [char; 128] = [
    '\u{00C7}', '\u{00FC}', '\u{00E9}', '\u{00E2}', '\u{00E4}', '\u{00E0}', '\u{00E5}', '\u{00E7}',
    '\u{00EA}', '\u{00EB}', '\u{00E8}', '\u{00EF}', '\u{00EE}', '\u{00EC}', '\u{00C4}', '\u{00C5}',
    '\u{00C9}', '\u{00E6}', '\u{00C6}', '\u{00F4}', '\u{00F6}', '\u{00F2}', '\u{00FB}', '\u{00F9}',
    '\u{00FF}', '\u{00D6}', '\u{00DC}', '\u{00A2}', '\u{00A3}', '\u{00A5}', '\u{20A7}', '\u{0192}',
    '\u{00E1}', '\u{00ED}', '\u{00F3}', '\u{00FA}', '\u{00F1}', '\u{00D1}', '\u{00AA}', '\u{00BA}',
    '\u{00BF}', '\u{2310}', '\u{00AC}', '\u{00BD}', '\u{00BC}', '\u{00A1}', '\u{00AB}', '\u{00BB}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{2561}', '\u{2562}', '\u{2556}',
    '\u{2555}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{255C}', '\u{255B}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}', '\u{255E}', '\u{255F}',
    '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256C}', '\u{2567}',
    '\u{2568}', '\u{2564}', '\u{2565}', '\u{2559}', '\u{2558}', '\u{2552}', '\u{2553}', '\u{256B}',
    '\u{256A}', '\u{2518}', '\u{250C}', '\u{2588}', '\u{2584}', '\u{258C}', '\u{2590}', '\u{2580}',
    '\u{03B1}', '\u{00DF}', '\u{0393}', '\u{03C0}', '\u{03A3}', '\u{03C3}', '\u{00B5}', '\u{03C4}',
    '\u{03A6}', '\u{0398}', '\u{03A9}', '\u{03B4}', '\u{221E}', '\u{03C6}', '\u{03B5}', '\u{2229}',
    '\u{2261}', '\u{00B1}', '\u{2265}', '\u{2264}', '\u{2320}', '\u{2321}', '\u{00F7}', '\u{2248}',
    '\u{00B0}', '\u{2219}', '\u{00B7}', '\u{221A}', '\u{207F}', '\u{00B2}', '\u{25A0}', '\u{00A0}',
];

/// DOS CP850 high-byte (0x80..=0xFF) to Unicode mapping table.
const CP850_HIGH: [char; 128] = [
    '\u{00C7}', '\u{00FC}', '\u{00E9}', '\u{00E2}', '\u{00E4}', '\u{00E0}', '\u{00E5}', '\u{00E7}',
    '\u{00EA}', '\u{00EB}', '\u{00E8}', '\u{00EF}', '\u{00EE}', '\u{00EC}', '\u{00C4}', '\u{00C5}',
    '\u{00C9}', '\u{00E6}', '\u{00C6}', '\u{00F4}', '\u{00F6}', '\u{00F2}', '\u{00FB}', '\u{00F9}',
    '\u{00FF}', '\u{00D6}', '\u{00DC}', '\u{00F8}', '\u{00A3}', '\u{00D8}', '\u{00D7}', '\u{0192}',
    '\u{00E1}', '\u{00ED}', '\u{00F3}', '\u{00FA}', '\u{00F1}', '\u{00D1}', '\u{00AA}', '\u{00BA}',
    '\u{00BF}', '\u{00AE}', '\u{00AC}', '\u{00BD}', '\u{00BC}', '\u{00A1}', '\u{00AB}', '\u{00BB}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{00C1}', '\u{00C2}', '\u{00C0}',
    '\u{00A9}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{00A2}', '\u{00A5}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}', '\u{00E3}', '\u{00C3}',
    '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256C}', '\u{00A4}',
    '\u{00F0}', '\u{00D0}', '\u{00CA}', '\u{00CB}', '\u{00C8}', '\u{0131}', '\u{00CD}', '\u{00CE}',
    '\u{00CF}', '\u{2518}', '\u{250C}', '\u{2588}', '\u{2584}', '\u{00A6}', '\u{00CC}', '\u{2580}',
    '\u{00D3}', '\u{00DF}', '\u{00D4}', '\u{00D2}', '\u{00F5}', '\u{00D5}', '\u{00B5}', '\u{00FE}',
    '\u{00DE}', '\u{00DA}', '\u{00DB}', '\u{00D9}', '\u{00FD}', '\u{00DD}', '\u{00AF}', '\u{00B4}',
    '\u{00AD}', '\u{00B1}', '\u{2017}', '\u{00BE}', '\u{00B6}', '\u{00A7}', '\u{00F7}', '\u{00B8}',
    '\u{00B0}', '\u{00A8}', '\u{00B7}', '\u{00B9}', '\u{00B3}', '\u{00B2}', '\u{25A0}', '\u{00A0}',
];

/// DOS CP858 high-byte (0x80..=0xFF) to Unicode mapping table (CP850 with Euro sign at 0xD5).
const CP858_HIGH: [char; 128] = {
    let mut t = CP850_HIGH;
    t[0xD5 - 0x80] = '\u{20AC}';
    t
};

/// DOS CP852 high-byte (0x80..=0xFF) to Unicode mapping table.
const CP852_HIGH: [char; 128] = [
    '\u{00C7}', '\u{00FC}', '\u{00E9}', '\u{00E2}', '\u{00E4}', '\u{016F}', '\u{0107}', '\u{00E7}',
    '\u{0142}', '\u{00EB}', '\u{0150}', '\u{0151}', '\u{00EE}', '\u{0179}', '\u{00C4}', '\u{0106}',
    '\u{00C9}', '\u{0139}', '\u{013A}', '\u{00F4}', '\u{00F6}', '\u{013D}', '\u{013E}', '\u{015A}',
    '\u{015B}', '\u{00D6}', '\u{00DC}', '\u{0164}', '\u{0165}', '\u{0141}', '\u{00D7}', '\u{010D}',
    '\u{00E1}', '\u{00ED}', '\u{00F3}', '\u{00FA}', '\u{0104}', '\u{0105}', '\u{017D}', '\u{017E}',
    '\u{0118}', '\u{0119}', '\u{00AC}', '\u{017A}', '\u{010C}', '\u{015F}', '\u{00AB}', '\u{00BB}',
    '\u{2591}', '\u{2592}', '\u{2593}', '\u{2502}', '\u{2524}', '\u{00C1}', '\u{00C2}', '\u{011A}',
    '\u{015E}', '\u{2563}', '\u{2551}', '\u{2557}', '\u{255D}', '\u{017B}', '\u{017C}', '\u{2510}',
    '\u{2514}', '\u{2534}', '\u{252C}', '\u{251C}', '\u{2500}', '\u{253C}', '\u{0102}', '\u{0103}',
    '\u{255A}', '\u{2554}', '\u{2569}', '\u{2566}', '\u{2560}', '\u{2550}', '\u{256C}', '\u{00A4}',
    '\u{0111}', '\u{0110}', '\u{010E}', '\u{00CB}', '\u{010F}', '\u{0147}', '\u{00CD}', '\u{00CE}',
    '\u{011B}', '\u{2518}', '\u{250C}', '\u{2588}', '\u{2584}', '\u{0162}', '\u{016E}', '\u{2580}',
    '\u{00D3}', '\u{00DF}', '\u{00D4}', '\u{0143}', '\u{0144}', '\u{0148}', '\u{0160}', '\u{0161}',
    '\u{0154}', '\u{00DA}', '\u{0155}', '\u{0170}', '\u{00FD}', '\u{00DD}', '\u{0163}', '\u{00B4}',
    '\u{00AD}', '\u{02DD}', '\u{02DB}', '\u{02C7}', '\u{02D8}', '\u{00A7}', '\u{00F7}', '\u{00B8}',
    '\u{00B0}', '\u{00A8}', '\u{02D9}', '\u{0171}', '\u{0158}', '\u{0159}', '\u{25A0}', '\u{00A0}',
];

/// Resolves a DXF `$DWGCODEPAGE` identifier to an `encoding_rs::Encoding`.
pub fn resolve_dxf_encoding(code_page: &str) -> &'static Encoding {
    let normalized = code_page.trim().to_ascii_uppercase().replace('_', "-");
    let label = match normalized.as_str() {
        "UTF-8" | "UTF8" => "utf-8",
        "ANSI-1250" | "CP1250" | "WINDOWS-1250" => "windows-1250",
        "ANSI-1251" | "CP1251" | "WINDOWS-1251" => "windows-1251",
        "ANSI-1252" | "CP1252" | "WINDOWS-1252" | "ASCII" => "windows-1252",
        "ANSI-1253" | "CP1253" | "WINDOWS-1253" => "windows-1253",
        "ANSI-1254" | "CP1254" | "WINDOWS-1254" => "windows-1254",
        "ANSI-1255" | "CP1255" | "WINDOWS-1255" => "windows-1255",
        "ANSI-1256" | "CP1256" | "WINDOWS-1256" => "windows-1256",
        "ANSI-1257" | "CP1257" | "WINDOWS-1257" => "windows-1257",
        "ANSI-1258" | "CP1258" | "WINDOWS-1258" => "windows-1258",
        "ANSI-874" | "DOS874" | "CP874" | "WINDOWS-874" => "windows-874",
        "ANSI-932" | "DOS932" | "CP932" | "SJIS" | "SHIFT-JIS" => "shift_jis",
        "ANSI-936" | "DOS936" | "CP936" | "GB2312" | "GBK" => "gbk",
        "ANSI-949" | "DOS949" | "CP949" | "KSC5601" | "JOHAB" | "EUC-KR" => "euc-kr",
        "ANSI-950" | "DOS950" | "CP950" | "BIG5" => "big5",
        "DOS866" | "CP866" | "IBM866" => "ibm866",
        "MAC-ROMAN" | "MACROMAN" | "MACINTOSH" => "macintosh",
        "ISO8859-1" | "ISO-8859-1" => "windows-1252",
        "ISO8859-2" | "ISO-8859-2" => "iso-8859-2",
        "ISO8859-3" | "ISO-8859-3" => "iso-8859-3",
        "ISO8859-4" | "ISO-8859-4" => "iso-8859-4",
        "ISO8859-5" | "ISO-8859-5" => "iso-8859-5",
        "ISO8859-6" | "ISO-8859-6" => "iso-8859-6",
        "ISO8859-7" | "ISO-8859-7" => "iso-8859-7",
        "ISO8859-8" | "ISO-8859-8" => "iso-8859-8",
        "ISO8859-9" | "ISO-8859-9" => "windows-1254",
        "ISO8859-10" | "ISO-8859-10" => "iso-8859-10",
        "ISO8859-13" | "ISO-8859-13" => "iso-8859-13",
        "ISO8859-14" | "ISO-8859-14" => "iso-8859-14",
        "ISO8859-15" | "ISO-8859-15" => "iso-8859-15",
        "ISO8859-16" | "ISO-8859-16" => "iso-8859-16",
        // OEM DOS codepages approximated when encoding_rs::Encoding is required directly
        "DOS437" | "DOS850" | "DOS858" | "DOS860" | "DOS861" | "DOS863" | "DOS865" => {
            "windows-1252"
        }
        "DOS852" => "windows-1250",
        "DOS855" => "ibm866",
        "DOS857" => "windows-1254",
        "DOS862" => "windows-1255",
        "DOS864" | "DOS720" => "windows-1256",
        "DOS869" | "DOS737" => "windows-1253",
        "DOS775" => "windows-1257",
        other => other,
    };
    Encoding::for_label(label.as_bytes()).unwrap_or(WINDOWS_1252)
}

/// Decodes raw bytes according to a DXF `$DWGCODEPAGE` name, with exact OEM table support for
/// `DOS437`, `DOS850`, and `DOS852` before falling back to `encoding_rs`.
pub fn decode_with_code_page(bytes: &[u8], code_page: &str) -> String {
    let norm = code_page.trim().to_ascii_uppercase().replace('_', "-");
    let oem_table = match norm.as_str() {
        "DOS437" | "CP437" => Some(&CP437_HIGH),
        "DOS850" | "CP850" => Some(&CP850_HIGH),
        "DOS858" | "CP858" => Some(&CP858_HIGH),
        "DOS852" | "CP852" => Some(&CP852_HIGH),
        _ => None,
    };
    if let Some(table) = oem_table {
        let mut out = String::with_capacity(bytes.len());
        for &b in bytes {
            if b < 0x80 {
                out.push(b as char);
            } else {
                out.push(table[(b - 0x80) as usize]);
            }
        }
        return out;
    }
    let enc = resolve_dxf_encoding(code_page);
    let (cow, _, _) = enc.decode(bytes);
    cow.into_owned()
}

/// Encodes a string for DXF output using `encoding`.
///
/// - When `use_utf8` is `true` (R2007+), emits UTF-8 bytes directly.
/// - Otherwise encodes characters using `encoding` and emits `\U+XXXX` (or UTF-16 surrogate pairs
///   for supplementary code points) for any character not representable in `encoding`.
pub fn encode_dxf_string(input: &str, encoding: &'static Encoding, use_utf8: bool) -> Vec<u8> {
    if use_utf8 || encoding == UTF_8 || input.is_ascii() {
        return input.as_bytes().to_vec();
    }
    // Fast path: try encoding the entire string at once; if no replacement occurred, done.
    let (encoded, _, had_errors) = encoding.encode(input);
    if !had_errors {
        return encoded.into_owned();
    }
    let mut out = Vec::with_capacity(input.len() + 16);
    let mut ch_buf = [0u8; 4];
    for ch in input.chars() {
        if ch.is_ascii() {
            out.push(ch as u8);
            continue;
        }
        let s = ch.encode_utf8(&mut ch_buf);
        let (bytes, _, err) = encoding.encode(s);
        if !err {
            out.extend_from_slice(&bytes);
        } else {
            let code = ch as u32;
            if code <= 0xFFFF {
                let esc = format!("\\U+{code:04X}");
                out.extend_from_slice(esc.as_bytes());
            } else {
                let mut units = [0u16; 2];
                for u in ch.encode_utf16(&mut units) {
                    let esc = format!("\\U+{u:04X}");
                    out.extend_from_slice(esc.as_bytes());
                }
            }
        }
    }
    out
}

/// Encodes a string for a named `$DWGCODEPAGE` with exact OEM table support for `DOS437`,
/// `DOS850`, and `DOS852`, falling back to `\U+XXXX` for unrepresentable characters.
pub fn encode_with_code_page(input: &str, code_page: &str, use_utf8: bool) -> Vec<u8> {
    if use_utf8 || input.is_ascii() {
        return input.as_bytes().to_vec();
    }
    let norm = code_page.trim().to_ascii_uppercase().replace('_', "-");
    let oem_table = match norm.as_str() {
        "DOS437" | "CP437" => Some(&CP437_HIGH),
        "DOS850" | "CP850" => Some(&CP850_HIGH),
        "DOS858" | "CP858" => Some(&CP858_HIGH),
        "DOS852" | "CP852" => Some(&CP852_HIGH),
        _ => None,
    };
    if let Some(table) = oem_table {
        let mut out = Vec::with_capacity(input.len());
        for ch in input.chars() {
            if ch.is_ascii() {
                out.push(ch as u8);
            } else if let Some(idx) = table.iter().position(|&c| c == ch) {
                out.push((idx + 0x80) as u8);
            } else {
                let code = ch as u32;
                if code <= 0xFFFF {
                    let esc = format!("\\U+{code:04X}");
                    out.extend_from_slice(esc.as_bytes());
                } else {
                    let mut units = [0u16; 2];
                    for u in ch.encode_utf16(&mut units) {
                        let esc = format!("\\U+{u:04X}");
                        out.extend_from_slice(esc.as_bytes());
                    }
                }
            }
        }
        return out;
    }
    encode_dxf_string(input, resolve_dxf_encoding(code_page), use_utf8)
}

/// Decodes DXF `\U+XXXX` (Unicode CIF, including UTF-16 surrogate pairs) and `\M+nXXXX`
/// (CJK MIF) escape sequences in a DXF string.
pub fn decode_dxf_escapes(input: &str) -> String {
    if !input.contains("\\U+") && !input.contains("\\u+") && !input.contains("\\M+") && !input.contains("\\m+") {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;

    while i < len {
        if bytes[i] == b'\\' && i + 2 < len {
            let tag = bytes[i + 1];
            // \U+XXXX
            if (tag == b'U' || tag == b'u') && bytes[i + 2] == b'+' && i + 7 <= len {
                if let Some(code_unit) = parse_hex4(&bytes[i + 3..i + 7]) {
                    // Check for UTF-16 high surrogate followed by low surrogate
                    if (0xD800..=0xDBFF).contains(&code_unit)
                        && i + 14 <= len
                        && bytes[i + 7] == b'\\'
                        && (bytes[i + 8] == b'U' || bytes[i + 8] == b'u')
                        && bytes[i + 9] == b'+'
                    {
                        if let Some(low) = parse_hex4(&bytes[i + 10..i + 14]) {
                            if (0xDC00..=0xDFFF).contains(&low) {
                                let cp = 0x10000
                                    + (((code_unit as u32 - 0xD800) << 10)
                                        | (low as u32 - 0xDC00));
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                    i += 14;
                                    continue;
                                }
                            }
                        }
                    }
                    if let Some(ch) = char::from_u32(code_unit as u32) {
                        out.push(ch);
                        i += 7;
                        continue;
                    }
                }
            }
            // \M+nXXXX (CJK MIF: n in '1'..='5')
            // 1 = Japanese (Shift-JIS), 2 = Traditional Chinese (Big5),
            // 3 = Korean (Wansung/CP949), 4 = Korean (Johab -> EUC-KR fallback),
            // 5 = Simplified Chinese (GBK)
            if (tag == b'M' || tag == b'm') && bytes[i + 2] == b'+' && i + 8 <= len {
                let mif_enc = match bytes[i + 3] {
                    b'1' => Some(SHIFT_JIS),
                    b'2' => Some(BIG5),
                    b'3' | b'4' => Some(EUC_KR),
                    b'5' => Some(GBK),
                    _ => None,
                };
                if let Some(enc) = mif_enc {
                    if let Some(val) = parse_hex4(&bytes[i + 4..i + 8]) {
                        let pair = [(val >> 8) as u8, (val & 0xFF) as u8];
                        let slice: &[u8] = if pair[0] == 0 { &pair[1..2] } else { &pair };
                        let (decoded, _, had_err) = enc.decode(slice);
                        if !had_err && !decoded.is_empty() {
                            out.push_str(&decoded);
                            i += 8;
                            continue;
                        }
                    }
                }
            }
        }
        // Copy one valid UTF-8 character verbatim
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Sanitizes a single-line ASCII DXF string by stripping NUL bytes and converting CR/LF
/// characters into spaces so `(group_code, value)` line framing is never broken.
pub fn sanitize_ascii_dxf_string(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return std::borrow::Cow::Borrowed(value);
    }
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\0' => {}
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(' ');
            }
            '\n' => out.push(' '),
            other => out.push(other),
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Sanitizes a binary DXF string by stripping embedded NUL bytes.
pub fn sanitize_binary_dxf_string(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.as_bytes().contains(&0) {
        return std::borrow::Cow::Borrowed(value);
    }
    std::borrow::Cow::Owned(value.replace('\0', ""))
}

#[inline]
fn parse_hex4(bytes: &[u8]) -> Option<u16> {
    if bytes.len() != 4 {
        return None;
    }
    let mut acc: u16 = 0;
    for &b in bytes {
        let digit = match b {
            b'0'..=b'9' => (b - b'0') as u16,
            b'a'..=b'f' => (b - b'a' + 10) as u16,
            b'A'..=b'F' => (b - b'A' + 10) as u16,
            _ => return None,
        };
        acc = (acc << 4) | digit;
    }
    Some(acc)
}
