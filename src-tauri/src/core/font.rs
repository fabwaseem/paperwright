// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Just enough font knowledge to know where every glyph sits and what it says.
use crate::core::content::num;
use crate::core::font_metrics as fm;
use crate::core::pdfutil::{deref, get, get_dict, get_matrix, get_name, get_num, stream_data};
use lopdf::{Dictionary, Document, Encoding, Object};
use std::collections::HashMap;

pub enum Kind {
    Simple,
    /// Two-byte codes that equal CIDs.
    Cid,
}

pub struct Font<'a> {
    pub kind: Kind,
    pub base: String,
    /// Glyph-space units to text space: 0.001 except for Type 3.
    pub unit: f64,
    widths: HashMap<u32, f64>,
    default_width: f64,
    enc: Option<Encoding<'a>>,
    pub has_unicode: bool,
    /// Text extent above and below the baseline, in text-space units per point.
    pub ascent: f64,
    pub descent: f64,
    pub embedded: bool,
}

/// Why a font cannot be measured.
pub type FontIssue = &'static str;

impl<'a> Font<'a> {
    pub fn load(doc: &'a Document, d: &'a Dictionary) -> Result<Font<'a>, FontIssue> {
        let subtype = get_name(doc, d, b"Subtype").unwrap_or(b"Type1");
        let base = get_name(doc, d, b"BaseFont")
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default();
        let has_unicode = matches!(get(doc, d, b"ToUnicode"), Some(Object::Stream(_)));
        let mut widths = HashMap::new();
        let enc = d.get_font_encoding(doc).ok();

        if subtype == b"Type0" {
            match get(doc, d, b"Encoding") {
                Some(Object::Name(n)) if n == b"Identity-H" => {}
                Some(Object::Name(n)) if n.ends_with(b"-V") => return Err("vertical text"),
                Some(Object::Stream(s)) if is_identity_cmap(s) => {}
                _ => return Err("an uncommon character encoding"),
            }
            let desc = get(doc, d, b"DescendantFonts")
                .and_then(|o| o.as_array().ok())
                .and_then(|a| a.first())
                .and_then(|o| deref(doc, o).as_dict().ok())
                .ok_or("an incomplete font")?;
            if let Some(Object::Array(w)) = get(doc, desc, b"W") {
                let mut i = 0;
                while i + 1 < w.len() {
                    let Some(c) = num(deref(doc, &w[i])) else {
                        break;
                    };
                    match deref(doc, &w[i + 1]) {
                        Object::Array(a) => {
                            for (k, v) in a.iter().enumerate() {
                                if let Some(v) = num(deref(doc, v)) {
                                    widths.insert(c as u32 + k as u32, v);
                                }
                            }
                            i += 2;
                        }
                        o => {
                            let (Some(e), Some(v)) =
                                (num(o), w.get(i + 2).and_then(|x| num(deref(doc, x))))
                            else {
                                break;
                            };
                            for k in (c as u32)..=(e as u32).min(65535) {
                                widths.insert(k, v);
                            }
                            i += 3;
                        }
                    }
                }
            }
            let fd = get_dict(doc, desc, b"FontDescriptor");
            let (ascent, descent) = extent(doc, fd);
            return Ok(Font {
                kind: Kind::Cid,
                base,
                unit: 0.001,
                widths,
                default_width: get_num(doc, desc, b"DW").unwrap_or(1000.0),
                enc,
                has_unicode,
                ascent,
                descent,
                embedded: fd.is_some_and(is_embedded),
            });
        }

        let fd = get_dict(doc, d, b"FontDescriptor");
        let first = get_num(doc, d, b"FirstChar").unwrap_or(0.0) as u32;
        let has_widths = if let Some(Object::Array(w)) = get(doc, d, b"Widths") {
            for (i, v) in w.iter().enumerate() {
                if let Some(v) = num(deref(doc, v)) {
                    widths.insert(first + i as u32, v);
                }
            }
            true
        } else {
            false
        };
        if subtype == b"Type3" {
            let m = get_matrix(doc, d, b"FontMatrix");
            let bb = crate::core::pdfutil::get_rect(doc, d, b"FontBBox");
            let (mut asc, mut desc) = bb
                .map(|r| (r.y1 * m.0[3], r.y0 * m.0[3]))
                .unwrap_or((0.8, -0.2));
            if asc < desc {
                std::mem::swap(&mut asc, &mut desc);
            }
            if asc - desc < 0.05 {
                (asc, desc) = (0.8, -0.2);
            }
            return Ok(Font {
                kind: Kind::Simple,
                base,
                unit: m.0[0].abs(),
                widths,
                default_width: 0.0,
                enc,
                has_unicode,
                ascent: asc,
                descent: desc,
                embedded: true,
            });
        }
        let mut default_width = fd
            .and_then(|f| get_num(doc, f, b"MissingWidth"))
            .unwrap_or(0.0);
        if !has_widths {
            match standard_widths(&base, enc.as_ref()) {
                Some(w) => widths = w,
                None => return Err("a font without width information"),
            }
            default_width = 0.0;
        }
        let (ascent, descent) = extent(doc, fd);
        Ok(Font {
            kind: Kind::Simple,
            base,
            unit: 0.001,
            widths,
            default_width,
            enc,
            has_unicode,
            ascent,
            descent,
            embedded: fd.is_some_and(is_embedded),
        })
    }

    pub fn code_len(&self) -> usize {
        match self.kind {
            Kind::Simple => 1,
            Kind::Cid => 2,
        }
    }

    /// Advance in text space for a font size of 1.
    pub fn width(&self, code: &[u8]) -> f64 {
        let c = code.iter().fold(0u32, |a, b| a << 8 | u32::from(*b));
        self.widths.get(&c).copied().unwrap_or(self.default_width) * self.unit
    }

    pub fn text(&self, code: &[u8]) -> String {
        let s = self
            .enc
            .as_ref()
            .and_then(|e| e.bytes_to_string(code).ok())
            .unwrap_or_default();
        s.replace(['\u{fffd}', '\0'], "")
    }

    /// Encode text for this font, or say which characters it cannot show.
    pub fn encode(&self, text: &str) -> Result<Vec<u8>, Vec<char>> {
        let subset = self.base.as_bytes().get(6) == Some(&b'+');
        let mut out = Vec::new();
        let mut bad = Vec::new();
        for ch in text.chars() {
            let code = self
                .enc
                .as_ref()
                .map(|e| e.string_to_bytes(&ch.to_string()))
                .unwrap_or_default();
            let ok = code.len() == self.code_len() && self.text(&code) == ch.to_string() && {
                let c = code.iter().fold(0u32, |a, b| a << 8 | u32::from(*b));
                let w = self.widths.get(&c).copied().unwrap_or(0.0);
                // In a subset font a zero width means the glyph was left out.
                w > 0.0 || (!subset && matches!(self.kind, Kind::Cid))
            };
            if ok {
                out.extend(code);
            } else if !bad.contains(&ch) {
                bad.push(ch);
            }
        }
        if bad.is_empty() { Ok(out) } else { Err(bad) }
    }

    pub fn is_subset(&self) -> bool {
        self.base.as_bytes().get(6) == Some(&b'+')
    }
}

fn is_embedded(fd: &Dictionary) -> bool {
    [&b"FontFile"[..], b"FontFile2", b"FontFile3"]
        .iter()
        .any(|k| fd.has(k))
}

/// An embedded CMap that maps two-byte codes straight to the same CIDs.
fn is_identity_cmap(s: &lopdf::Stream) -> bool {
    let Ok(data) = stream_data(s) else {
        return false;
    };
    let t = String::from_utf8_lossy(&data).to_lowercase();
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let vertical = t.contains("/wmode 1");
    !vertical
        && t.contains("<0000> <ffff> 0")
        && t.matches("begincidrange").count() == 1
        && !t.contains("begincidchar")
}

fn extent(doc: &Document, fd: Option<&Dictionary>) -> (f64, f64) {
    let a = fd
        .and_then(|f| get_num(doc, f, b"Ascent"))
        .unwrap_or(0.0)
        .abs()
        / 1000.0;
    let d = fd
        .and_then(|f| get_num(doc, f, b"Descent"))
        .unwrap_or(0.0)
        .abs()
        / 1000.0;
    // Keep to what letters actually cover: line gaps built into fonts would drag in neighbours.
    (
        if a > 0.4 { a.min(0.78) } else { 0.75 },
        -(if d > 0.05 { d.min(0.22) } else { 0.2 }),
    )
}

fn standard_widths(base: &str, enc: Option<&Encoding>) -> Option<HashMap<u32, f64>> {
    let n = base.rsplit('+').next().unwrap_or(base).replace(' ', "");
    let bold = n.contains("Bold");
    let ital = n.contains("Italic") || n.contains("Oblique");
    let by_code = |t: &[u16; 256]| (0..256).map(|i| (i as u32, f64::from(t[i]))).collect();
    let table: &[(u16, u16)] = if n.starts_with("Courier") {
        return Some((0..256).map(|i| (i, 600.0)).collect());
    } else if n.starts_with("Helvetica") || n.starts_with("Arial") {
        if bold {
            &fm::HELVETICA_BOLD
        } else {
            &fm::HELVETICA
        }
    } else if n.starts_with("Times") {
        match (bold, ital) {
            (true, true) => &fm::TIMES_BOLD_ITALIC,
            (true, false) => &fm::TIMES_BOLD,
            (false, true) => &fm::TIMES_ITALIC,
            _ => &fm::TIMES,
        }
    } else if n == "Symbol" {
        return Some(by_code(&fm::SYMBOL));
    } else if n == "ZapfDingbats" {
        return Some(by_code(&fm::ZAPF));
    } else {
        return None;
    };
    let enc = enc?;
    Some(
        (0u32..256)
            .filter_map(|c| {
                let s = enc.bytes_to_string(&[c as u8]).ok()?;
                let u = s.encode_utf16().next()?;
                let i = table.binary_search_by_key(&u, |e| e.0).ok()?;
                Some((c, f64::from(table[i].1)))
            })
            .collect(),
    )
}

/// Width of WinAnsi text in Helvetica, for a font size of 1.
pub fn helvetica_width(text: &str, bold: bool) -> f64 {
    let t: &[(u16, u16)] = if bold {
        &fm::HELVETICA_BOLD
    } else {
        &fm::HELVETICA
    };
    text.encode_utf16()
        .map(|u| {
            t.binary_search_by_key(&u, |e| e.0)
                .map(|i| f64::from(t[i].1))
                .unwrap_or(556.0)
        })
        .sum::<f64>()
        / 1000.0
}
