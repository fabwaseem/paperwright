// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Fonts for text that Paperwright itself writes. Plain Western text uses the
//! standard Helvetica; anything else embeds a small subset of Noto Sans (OFL).
use crate::core::font::helvetica_width;
use crate::core::pdfutil::flate;
use crate::error::{AppError, Res};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::BTreeMap;
use subsetter::{GlyphRemapper, subset};

static NOTO: &[u8] = include_bytes!("../../resources/fonts/NotoSans-Regular.ttf");
static NOTO_BOLD: &[u8] = include_bytes!("../../resources/fonts/NotoSans-Bold.ttf");

pub struct TextFont {
    pub id: ObjectId,
    bold: bool,
    /// Glyph number and width per character; `None` for Helvetica.
    glyphs: Option<BTreeMap<char, (u16, f64)>>,
}

/// The byte for a character in WinAnsi (Windows-1252), if it has one.
pub fn winansi(c: char) -> Option<u8> {
    let u = c as u32;
    if (32..127).contains(&u) || (161..256).contains(&u) {
        return Some(u as u8);
    }
    let hi = "€\u{0}‚ƒ„…†‡ˆ‰Š‹Œ\u{0}Ž\u{0}\u{0}‘’“”•–—˜™š›œ\u{0}žŸ";
    match c {
        '\u{a0}' => Some(32),
        '\0' => None,
        _ => hi.chars().position(|h| h == c).map(|i| 128 + i as u8),
    }
}

fn name(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}

impl TextFont {
    /// Register a font able to show every character of `text`.
    pub fn add(doc: &mut Document, text: &str, bold: bool) -> Res<TextFont> {
        if text
            .chars()
            .filter(|c| *c != '\n')
            .all(|c| winansi(c).is_some())
        {
            let mut d = Dictionary::new();
            d.set("Type", name("Font"));
            d.set("Subtype", name("Type1"));
            d.set(
                "BaseFont",
                name(if bold { "Helvetica-Bold" } else { "Helvetica" }),
            );
            d.set("Encoding", name("WinAnsiEncoding"));
            // Reuse an identical font object when there is one.
            let found = doc
                .objects
                .iter()
                .find(|(_, o)| matches!(o, Object::Dictionary(x) if *x == d))
                .map(|x| *x.0);
            let id = found.unwrap_or_else(|| doc.add_object(d));
            return Ok(TextFont {
                id,
                bold,
                glyphs: None,
            });
        }
        let data = if bold { NOTO_BOLD } else { NOTO };
        let face = ttf_parser::Face::parse(data, 0).map_err(AppError::internal)?;
        let k = 1000.0 / f64::from(face.units_per_em());
        let mut map = GlyphRemapper::new();
        let mut glyphs = BTreeMap::new();
        let mut missing = String::new();
        for c in text.chars().filter(|c| *c != '\n') {
            if glyphs.contains_key(&c) {
                continue;
            }
            match face.glyph_index(c) {
                Some(g) => {
                    let w = f64::from(face.glyph_hor_advance(g).unwrap_or(0)) * k;
                    glyphs.insert(c, (map.remap(g.0), w));
                }
                None if !missing.contains(c) => missing.push(c),
                None => {}
            }
        }
        if !missing.is_empty() {
            return Err(AppError::new(
                "glyphs",
                format!("Paperwright has no letters for: {missing}"),
                "Latin, Greek and Cyrillic scripts are supported. Remove those characters and try again.",
            ));
        }
        let sub = subset(data, 0, &map).map_err(AppError::internal)?;
        let mut fd = Dictionary::new();
        fd.set("Length1", sub.len() as i64);
        let file = doc.add_object(flate(fd, sub));
        let tag: String = {
            let h = glyphs
                .keys()
                .fold(7u32, |a, c| a.wrapping_mul(31).wrapping_add(*c as u32));
            (0..6)
                .map(|i| char::from(b'A' + ((h >> (i * 5)) % 26) as u8))
                .collect()
        };
        let base = format!("{tag}+NotoSans{}", if bold { "-Bold" } else { "" });
        let bb = face.global_bounding_box();
        let sc = |v: i16| Object::Integer((f64::from(v) * k).round() as i64);
        let mut desc = Dictionary::new();
        desc.set("Type", name("FontDescriptor"));
        desc.set("FontName", name(&base));
        desc.set("Flags", 32);
        desc.set(
            "FontBBox",
            vec![sc(bb.x_min), sc(bb.y_min), sc(bb.x_max), sc(bb.y_max)],
        );
        desc.set("ItalicAngle", 0);
        desc.set("Ascent", sc(face.ascender()));
        desc.set("Descent", sc(face.descender()));
        desc.set("CapHeight", 714);
        desc.set("StemV", if bold { 140 } else { 80 });
        desc.set("FontFile2", Object::Reference(file));
        let desc = doc.add_object(desc);
        let mut by_gid: Vec<(u16, f64, char)> =
            glyphs.iter().map(|(c, (g, w))| (*g, *w, *c)).collect();
        by_gid.sort_by_key(|x| x.0);
        let mut w = Vec::new();
        for (g, wd, _) in &by_gid {
            w.push(Object::Integer(i64::from(*g)));
            w.push(Object::Array(vec![Object::Real(
                (wd * 100.0).round() / 100.0,
            )]));
        }
        let mut info = Dictionary::new();
        info.set("Registry", Object::string_literal("Adobe"));
        info.set("Ordering", Object::string_literal("Identity"));
        info.set("Supplement", 0);
        let mut cid = Dictionary::new();
        cid.set("Type", name("Font"));
        cid.set("Subtype", name("CIDFontType2"));
        cid.set("BaseFont", name(&base));
        cid.set("CIDSystemInfo", Object::Dictionary(info));
        cid.set("FontDescriptor", Object::Reference(desc));
        cid.set("CIDToGIDMap", name("Identity"));
        cid.set("W", Object::Array(w));
        let cid = doc.add_object(cid);
        let mut cm = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        for part in by_gid.chunks(100) {
            cm.push_str(&format!("{} beginbfchar\n", part.len()));
            for (g, _, c) in part {
                let mut buf = [0u16; 2];
                let hex: String = c
                    .encode_utf16(&mut buf)
                    .iter()
                    .map(|u| format!("{u:04X}"))
                    .collect();
                cm.push_str(&format!("<{g:04X}> <{hex}>\n"));
            }
            cm.push_str("endbfchar\n");
        }
        cm.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let tu = doc.add_object(flate(Dictionary::new(), cm.into_bytes()));
        let mut d = Dictionary::new();
        d.set("Type", name("Font"));
        d.set("Subtype", name("Type0"));
        d.set("BaseFont", name(&base));
        d.set("Encoding", name("Identity-H"));
        d.set("DescendantFonts", vec![Object::Reference(cid)]);
        d.set("ToUnicode", Object::Reference(tu));
        Ok(TextFont {
            id: doc.add_object(d),
            bold,
            glyphs: Some(glyphs),
        })
    }

    pub fn encode(&self, s: &str) -> Vec<u8> {
        match &self.glyphs {
            None => s.chars().filter_map(winansi).collect(),
            Some(g) => s
                .chars()
                .filter_map(|c| g.get(&c))
                .flat_map(|x| x.0.to_be_bytes())
                .collect(),
        }
    }

    /// Width for a font size of 1.
    pub fn width(&self, s: &str) -> f64 {
        match &self.glyphs {
            None => helvetica_width(s, self.bold),
            Some(g) => {
                s.chars()
                    .filter_map(|c| g.get(&c))
                    .map(|x| x.1)
                    .sum::<f64>()
                    / 1000.0
            }
        }
    }

    /// Break text into lines no wider than `max` points at `size`.
    pub fn wrap(&self, text: &str, size: f64, max: f64) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.replace("\r\n", "\n").split('\n') {
            let mut line = String::new();
            for word in para.split_inclusive(' ') {
                let probe = format!("{line}{}", word.trim_end());
                if !line.is_empty() && self.width(&probe) * size > max {
                    out.push(std::mem::take(&mut line).trim_end().to_owned());
                }
                if self.width(word.trim_end()) * size > max {
                    // One word wider than the box: break it between letters.
                    for c in word.chars() {
                        if !line.is_empty() && self.width(&format!("{line}{c}")) * size > max {
                            out.push(std::mem::take(&mut line));
                        }
                        line.push(c);
                    }
                } else {
                    line.push_str(word);
                }
            }
            out.push(line.trim_end().to_owned());
        }
        out
    }
}

/// Outline of a word in one of the signature typefaces, as path data scaled to
/// a height of 1. Returns the path operators and the width.
pub fn signature_outline(style: usize, text: &str) -> Res<(Vec<Vec<Seg>>, f64, f64)> {
    static FACES: [&[u8]; 3] = [
        include_bytes!("../../resources/fonts/DancingScript-Medium.ttf"),
        include_bytes!("../../resources/fonts/Caveat-Medium.ttf"),
        include_bytes!("../../resources/fonts/HomemadeApple-Regular.ttf"),
    ];
    let face = ttf_parser::Face::parse(FACES[style.min(2)], 0).map_err(AppError::internal)?;
    let mut b = Outline {
        x: 0.0,
        subs: vec![],
    };
    let mut prev = None;
    for c in text.trim().chars() {
        let Some(g) = face.glyph_index(c) else {
            return Err(AppError::new(
                "glyphs",
                format!("This signature style has no letter “{c}”."),
                "Choose another style, or draw your signature.",
            ));
        };
        if let Some(p) = prev
            && let Some(k) = face.tables().kern
        {
            b.x += k
                .subtables
                .into_iter()
                .filter(|s| s.horizontal)
                .find_map(|s| s.glyphs_kerning(p, g))
                .map(f64::from)
                .unwrap_or(0.0);
        }
        face.outline_glyph(g, &mut b);
        b.x += f64::from(face.glyph_hor_advance(g).unwrap_or(0));
        prev = Some(g);
    }
    let mut r = crate::core::geom::Rect::EMPTY;
    for s in b.subs.iter().flatten() {
        for p in s.points() {
            r.add(p.0, p.1);
        }
    }
    if !r.is_finite() || r.h() <= 0.0 {
        return Err(AppError::new(
            "empty",
            "There is nothing to sign with yet.",
            "Type your name first.",
        ));
    }
    let k = 1.0 / r.h();
    for s in b.subs.iter_mut().flatten() {
        s.map(|p| ((p.0 - r.x0) * k, (p.1 - r.y0) * k));
    }
    Ok((b.subs, r.w() * k, 1.0))
}

#[derive(Debug, Clone)]
pub enum Seg {
    Move((f64, f64)),
    Line((f64, f64)),
    Curve((f64, f64), (f64, f64), (f64, f64)),
    Close,
}

impl Seg {
    fn points(&self) -> Vec<(f64, f64)> {
        match self {
            Seg::Move(p) | Seg::Line(p) => vec![*p],
            Seg::Curve(a, b, c) => vec![*a, *b, *c],
            Seg::Close => vec![],
        }
    }
    pub fn map(&mut self, f: impl Fn((f64, f64)) -> (f64, f64)) {
        match self {
            Seg::Move(p) | Seg::Line(p) => *p = f(*p),
            Seg::Curve(a, b, c) => {
                *a = f(*a);
                *b = f(*b);
                *c = f(*c);
            }
            Seg::Close => {}
        }
    }
}

struct Outline {
    x: f64,
    subs: Vec<Vec<Seg>>,
}

impl Outline {
    fn push(&mut self, s: Seg) {
        if let Some(l) = self.subs.last_mut() {
            l.push(s);
        }
    }
    fn p(&self, x: f32, y: f32) -> (f64, f64) {
        (self.x + f64::from(x), f64::from(y))
    }
    fn at(&self) -> (f64, f64) {
        self.subs
            .last()
            .and_then(|s| s.last())
            .and_then(|s| s.points().last().copied())
            .unwrap_or((0.0, 0.0))
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.subs.push(vec![Seg::Move(p)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.p(x, y);
        self.push(Seg::Line(p));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, q, e) = (self.at(), self.p(x1, y1), self.p(x, y));
        let m = |s: (f64, f64)| (s.0 + (q.0 - s.0) * 2.0 / 3.0, s.1 + (q.1 - s.1) * 2.0 / 3.0);
        self.push(Seg::Curve(m(a), m(e), e));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let s = Seg::Curve(self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        self.push(s);
    }
    fn close(&mut self) {
        self.push(Seg::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_needs_no_embedding() {
        let mut d = Document::with_version("1.7");
        let a = TextFont::add(&mut d, "Café – 5 €", false).unwrap();
        assert_eq!(a.encode("é€"), [0xe9, 0x80]);
        let b = TextFont::add(&mut d, "again", false).unwrap();
        assert_eq!(a.id, b.id);
    }
    #[test]
    fn other_scripts_embed_a_small_subset() {
        let mut d = Document::with_version("1.7");
        let f = TextFont::add(&mut d, "Zażółć Ωμ Привет", false).unwrap();
        assert_eq!(f.encode("Ω").len(), 2);
        assert!(f.width("Ω") > 0.4);
        let size: usize = d
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .map(|s| s.content.len())
            .sum();
        assert!(size < 30_000, "{size}");
        assert_eq!(
            TextFont::add(&mut d, "漢", false).err().unwrap().code,
            "glyphs"
        );
    }
    #[test]
    fn wrapping() {
        let mut d = Document::with_version("1.7");
        let f = TextFont::add(&mut d, "x", false).unwrap();
        let l = f.wrap("one two three\n\nfour", 10.0, 45.0);
        assert_eq!(l, ["one two", "three", "", "four"]);
        assert!(f.wrap("supercalifragilistic", 10.0, 30.0).len() > 2);
    }
    #[test]
    fn signature_paths() {
        for s in 0..3 {
            let (p, w, h) = signature_outline(s, "Ada L").unwrap();
            assert!(p.len() >= 4 && w > 1.0 && h == 1.0);
        }
    }
}
