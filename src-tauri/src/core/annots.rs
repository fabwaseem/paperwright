// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Standard PDF annotations with their own appearance streams, so every other
//! viewer shows them the same way.
use crate::core::content::write_num;
use crate::core::geom::{Matrix, Rect};
use crate::core::pdfutil::*;
use crate::core::textfont::{Seg, TextFont, signature_outline, winansi};
use crate::error::{AppError, Res};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Highlight,
    Underline,
    Strike,
    Note,
    Rect,
    Ellipse,
    Line,
    Arrow,
    Ink,
    Text,
    Stamp,
    Signature,
    /// Something another program made that we can only move, recolour or delete.
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Spec {
    pub kind: Kind,
    pub rect: Rect,
    /// Text markup: one box per line of text.
    pub quads: Vec<Rect>,
    /// Ink strokes, or the two ends of a line.
    pub points: Vec<Vec<[f64; 2]>>,
    pub color: [f64; 3],
    pub fill: Option<[f64; 3]>,
    pub width: f64,
    pub opacity: f64,
    pub text: String,
    pub font_size: f64,
    pub author: String,
}

impl Default for Spec {
    fn default() -> Self {
        Spec {
            kind: Kind::Other,
            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            quads: vec![],
            points: vec![],
            color: [0.0; 3],
            fill: None,
            width: 1.5,
            opacity: 1.0,
            text: String::new(),
            font_size: 12.0,
            author: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub id: String,
    #[serde(flatten)]
    pub spec: Spec,
    /// The original subtype, for things we did not make.
    pub subtype: String,
    pub locked: bool,
}

/// What a signature is made of.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SignatureArt {
    /// Strokes in a box `w` by `h`, y down, as captured from the pad.
    Drawn {
        strokes: Vec<Vec<[f64; 2]>>,
        w: f64,
        h: f64,
        #[serde(default = "pen")]
        pen: f64,
    },
    Typed {
        text: String,
        style: usize,
    },
    /// PNG or JPEG, base64.
    Image {
        data: String,
    },
}

fn pen() -> f64 {
    3.0
}

pub fn parse_id(s: &str) -> Res<ObjectId> {
    let mut p = s.split('-').map(|v| v.parse::<u32>().ok());
    match (p.next().flatten(), p.next().flatten()) {
        (Some(a), Some(b)) => Ok((a, b as u16)),
        _ => Err(AppError::new(
            "annotation",
            "That item no longer exists.",
            "Refresh the page and try again.",
        )),
    }
}

pub fn fmt_id(id: ObjectId) -> String {
    format!("{}-{}", id.0, id.1)
}

fn n(o: &str) -> Object {
    Object::Name(o.as_bytes().to_vec())
}

fn rgb(c: &[f64; 3]) -> Object {
    Object::Array(
        c.iter()
            .map(|v| Object::Real((v.clamp(0.0, 1.0) * 10000.0).round() / 10000.0))
            .collect(),
    )
}

fn color_ops(c: &[f64; 3], op: &str) -> String {
    format!(
        "{:.4} {:.4} {:.4} {op}\n",
        c[0].clamp(0.0, 1.0),
        c[1].clamp(0.0, 1.0),
        c[2].clamp(0.0, 1.0)
    )
}

fn check(s: &Spec) -> Res<()> {
    let bad = !s.rect.is_finite()
        || s.quads.iter().any(|q| !q.is_finite())
        || s.points.iter().flatten().flatten().any(|v| !v.is_finite())
        || !s.width.is_finite()
        || !s.font_size.is_finite()
        || s.points.iter().map(Vec::len).sum::<usize>() > 200_000
        || s.text.len() > 100_000;
    if bad {
        Err(AppError::new(
            "annotation",
            "That annotation is not valid.",
            "Draw it again.",
        ))
    } else {
        Ok(())
    }
}

/// Matrix that turns upright artwork to match how the page is shown.
fn upright(rot: i64) -> Matrix {
    match rot {
        90 => Matrix([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
        180 => Matrix([-1.0, 0.0, 0.0, -1.0, 0.0, 0.0]),
        270 => Matrix([0.0, -1.0, 1.0, 0.0, 0.0, 0.0]),
        _ => Matrix::ID,
    }
}

/// Size of a box as the reader sees it.
fn seen(r: &Rect, rot: i64) -> (f64, f64) {
    if rot % 180 == 0 {
        (r.w(), r.h())
    } else {
        (r.h(), r.w())
    }
}

struct Look {
    ops: String,
    bbox: Rect,
    matrix: Matrix,
    fonts: Vec<(String, ObjectId)>,
    multiply: bool,
}

fn ap_stream(doc: &mut Document, l: Look, opacity: f64) -> ObjectId {
    let mut res = Dictionary::new();
    let mut ops = l.ops;
    if opacity < 0.999 || l.multiply {
        let mut gs = Dictionary::new();
        gs.set("Type", n("ExtGState"));
        gs.set("CA", opacity.clamp(0.0, 1.0));
        gs.set("ca", opacity.clamp(0.0, 1.0));
        if l.multiply {
            gs.set("BM", n("Multiply"));
        }
        let mut g = Dictionary::new();
        g.set("GS", Object::Dictionary(gs));
        res.set("ExtGState", Object::Dictionary(g));
        ops.insert_str(0, "/GS gs\n");
    }
    if !l.fonts.is_empty() {
        let mut f = Dictionary::new();
        for (k, id) in l.fonts {
            f.set(k, Object::Reference(id));
        }
        res.set("Font", Object::Dictionary(f));
    }
    let mut d = form_dict(&l.bbox, &l.matrix, res);
    if l.multiply {
        let mut g = Dictionary::new();
        g.set("S", n("Transparency"));
        d.set("Group", Object::Dictionary(g));
    }
    doc.add_object(flate(d, ops.into_bytes()))
}

pub fn form_dict(bbox: &Rect, m: &Matrix, res: Dictionary) -> Dictionary {
    let mut d = Dictionary::new();
    d.set("Type", n("XObject"));
    d.set("Subtype", n("Form"));
    d.set("BBox", rect_obj(bbox));
    if *m != Matrix::ID {
        d.set(
            "Matrix",
            Object::Array(m.0.iter().map(|v| Object::Real(*v)).collect()),
        );
    }
    d.set("Resources", Object::Dictionary(res));
    d
}

pub fn ellipse(r: &Rect) -> String {
    let (cx, cy, a, b) = (
        (r.x0 + r.x1) / 2.0,
        (r.y0 + r.y1) / 2.0,
        r.w() / 2.0,
        r.h() / 2.0,
    );
    let k = 0.552_284_75;
    let mut s = format!("{:.3} {:.3} m\n", cx + a, cy);
    for (x1, y1, x2, y2, x, y) in [
        (cx + a, cy + b * k, cx + a * k, cy + b, cx, cy + b),
        (cx - a * k, cy + b, cx - a, cy + b * k, cx - a, cy),
        (cx - a, cy - b * k, cx - a * k, cy - b, cx, cy - b),
        (cx + a * k, cy - b, cx + a, cy - b * k, cx + a, cy),
    ] {
        let _ = writeln!(s, "{x1:.3} {y1:.3} {x2:.3} {y2:.3} {x:.3} {y:.3} c");
    }
    s.push_str("h\n");
    s
}

/// A smooth curve through hand-drawn points.
fn stroke_path(p: &[[f64; 2]]) -> String {
    let mut s = String::new();
    let Some(a) = p.first() else { return s };
    let _ = writeln!(s, "{:.3} {:.3} m", a[0], a[1]);
    if p.len() < 3 {
        let e = p.last().unwrap_or(a);
        // A dot still needs a length to be drawn.
        let _ = writeln!(
            s,
            "{:.3} {:.3} l",
            e[0] + if p.len() == 1 { 0.01 } else { 0.0 },
            e[1]
        );
        return s;
    }
    for i in 0..p.len() - 1 {
        let (p0, p1, p2, p3) = (
            p[i.saturating_sub(1)],
            p[i],
            p[i + 1],
            p[(i + 2).min(p.len() - 1)],
        );
        let c1 = [p1[0] + (p2[0] - p0[0]) / 6.0, p1[1] + (p2[1] - p0[1]) / 6.0];
        let c2 = [p2[0] - (p3[0] - p1[0]) / 6.0, p2[1] - (p3[1] - p1[1]) / 6.0];
        let _ = writeln!(
            s,
            "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
            c1[0], c1[1], c2[0], c2[1], p2[0], p2[1]
        );
    }
    s
}

fn hex(b: &[u8]) -> String {
    b.iter()
        .fold(String::with_capacity(b.len() * 2), |mut s, v| {
            let _ = write!(s, "{v:02X}");
            s
        })
}

/// Draw lines of text; `x` and `top` give the first line's upper left corner.
pub fn text_ops(
    f: &TextFont,
    name: &str,
    lines: &[String],
    size: f64,
    x: f64,
    top: f64,
    lead: f64,
) -> String {
    let mut s = format!(
        "BT\n/{name} {size:.3} Tf\n{lead:.3} TL\n{x:.3} {:.3} Td\n",
        top - size * 0.93
    );
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            s.push_str("T*\n");
        }
        if !l.is_empty() {
            let _ = writeln!(s, "<{}> Tj", hex(&f.encode(l)));
        }
    }
    s.push_str("ET\n");
    s
}

/// Build the appearance and fill in geometry keys. Returns the final rectangle.
fn dress(doc: &mut Document, d: &mut Dictionary, s: &Spec, rot: i64) -> Res<Rect> {
    let mut rect = s.rect;
    let mut look = Look {
        ops: String::new(),
        bbox: rect,
        matrix: Matrix::ID,
        fonts: vec![],
        multiply: false,
    };
    let w = s.width.clamp(0.1, 60.0);
    let mut stroke = format!("{w:.2} w 1 J 1 j\n{}", color_ops(&s.color, "RG"));
    match s.kind {
        Kind::Highlight | Kind::Underline | Kind::Strike => {
            if s.quads.is_empty() {
                return Err(AppError::new(
                    "annotation",
                    "Select some text first.",
                    "Drag across the words you want to mark.",
                ));
            }
            rect = s.quads.iter().fold(Rect::EMPTY, |a, q| a.union(q));
            let sub = match s.kind {
                Kind::Highlight => "Highlight",
                Kind::Underline => "Underline",
                _ => "StrikeOut",
            };
            d.set("Subtype", n(sub));
            let q = s
                .quads
                .iter()
                .flat_map(|q| [q.x0, q.y1, q.x1, q.y1, q.x0, q.y0, q.x1, q.y0])
                .map(Object::Real)
                .collect();
            d.set("QuadPoints", Object::Array(q));
            if s.kind == Kind::Highlight {
                look.multiply = true;
                look.ops = color_ops(&s.color, "rg");
                for q in &s.quads {
                    let _ = writeln!(
                        look.ops,
                        "{:.3} {:.3} {:.3} {:.3} re",
                        q.x0,
                        q.y0,
                        q.w(),
                        q.h()
                    );
                }
                look.ops.push_str("f\n");
            } else {
                for q in &s.quads {
                    // Lines of text run across the page as the reader sees it.
                    let tall = if rot % 180 == 0 { q.h() } else { q.w() };
                    let t = (tall * 0.065).max(0.6);
                    let at = if s.kind == Kind::Underline {
                        0.08
                    } else {
                        0.42
                    };
                    let _ = write!(look.ops, "{t:.2} w {}", color_ops(&s.color, "RG"));
                    let _ = match rot {
                        90 => writeln!(
                            look.ops,
                            "{0:.3} {1:.3} m {0:.3} {2:.3} l S",
                            q.x1 - tall * at,
                            q.y0,
                            q.y1
                        ),
                        270 => writeln!(
                            look.ops,
                            "{0:.3} {1:.3} m {0:.3} {2:.3} l S",
                            q.x0 + tall * at,
                            q.y0,
                            q.y1
                        ),
                        180 => writeln!(
                            look.ops,
                            "{:.3} {2:.3} m {:.3} {2:.3} l S",
                            q.x0,
                            q.x1,
                            q.y1 - tall * at
                        ),
                        _ => writeln!(
                            look.ops,
                            "{:.3} {2:.3} m {:.3} {2:.3} l S",
                            q.x0,
                            q.x1,
                            q.y0 + tall * at
                        ),
                    };
                }
            }
            look.bbox = rect;
        }
        Kind::Rect | Kind::Ellipse => {
            d.set(
                "Subtype",
                n(if s.kind == Kind::Rect {
                    "Square"
                } else {
                    "Circle"
                }),
            );
            let i = rect.grow(-w / 2.0);
            if i.w() <= 0.0 || i.h() <= 0.0 {
                return Err(AppError::new(
                    "annotation",
                    "That shape is too small.",
                    "Drag out a larger area.",
                ));
            }
            let path = if s.kind == Kind::Rect {
                format!("{:.3} {:.3} {:.3} {:.3} re\n", i.x0, i.y0, i.w(), i.h())
            } else {
                ellipse(&i)
            };
            if let Some(f) = &s.fill {
                stroke.push_str(&color_ops(f, "rg"));
                d.set("IC", rgb(f));
            }
            look.ops = format!(
                "{stroke}{path}{}\n",
                if s.fill.is_some() { "B" } else { "S" }
            );
        }
        Kind::Line | Kind::Arrow => {
            let pts: Vec<[f64; 2]> = s.points.iter().flatten().copied().collect();
            let [a, b] = pts[..] else {
                return Err(AppError::new(
                    "annotation",
                    "A line needs two ends.",
                    "Drag from one end to the other.",
                ));
            };
            d.set("Subtype", n("Line"));
            d.set(
                "L",
                Object::Array([a[0], a[1], b[0], b[1]].map(Object::Real).to_vec()),
            );
            let head = s.kind == Kind::Arrow;
            d.set(
                "LE",
                vec![n("None"), n(if head { "OpenArrow" } else { "None" })],
            );
            let _ = writeln!(
                look.ops,
                "{stroke}{:.3} {:.3} m {:.3} {:.3} l S",
                a[0], a[1], b[0], b[1]
            );
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dy).max(0.001);
            let hs = (w * 4.5).max(7.0).min(len);
            if head {
                let (ux, uy) = (dx / len, dy / len);
                let e = |sx: f64| {
                    (
                        b[0] - hs * (ux * 0.87 + sx * uy * 0.5),
                        b[1] - hs * (uy * 0.87 - sx * ux * 0.5),
                    )
                };
                let (p, q) = (e(1.0), e(-1.0));
                let _ = writeln!(
                    look.ops,
                    "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l S",
                    p.0, p.1, b[0], b[1], q.0, q.1
                );
            }
            rect = Rect::new(a[0], a[1], b[0], b[1]).grow(w + if head { hs * 0.5 } else { 0.0 });
            look.bbox = rect;
        }
        Kind::Ink => {
            if s.points.iter().all(Vec::is_empty) {
                return Err(AppError::new(
                    "annotation",
                    "Nothing was drawn.",
                    "Hold the mouse button and draw.",
                ));
            }
            d.set("Subtype", n("Ink"));
            d.set(
                "InkList",
                Object::Array(
                    s.points
                        .iter()
                        .filter(|p| !p.is_empty())
                        .map(|p| {
                            Object::Array(
                                p.iter()
                                    .flatten()
                                    .map(|v| Object::Real((v * 100.0).round() / 100.0))
                                    .collect(),
                            )
                        })
                        .collect(),
                ),
            );
            rect = Rect::EMPTY;
            look.ops = stroke;
            for p in &s.points {
                p.iter().for_each(|q| rect.add(q[0], q[1]));
                look.ops.push_str(&stroke_path(p));
                look.ops.push_str("S\n");
            }
            rect = rect.grow(w + 1.0);
            look.bbox = rect;
        }
        Kind::Note => {
            d.set("Subtype", n("Text"));
            d.set("Name", n("Comment"));
            // The rectangle keeps its size; notes do not scale with zoom in the file.
            rect = Rect {
                x0: s.rect.x0,
                y0: s.rect.y1 - 20.0,
                x1: s.rect.x0 + 20.0,
                y1: s.rect.y1,
            };
            look.bbox = Rect::new(0.0, 0.0, 20.0, 20.0);
            look.matrix = upright(rot);
            let dark = s.color.map(|v| v * 0.45);
            look.ops = format!(
                "{}{}0.9 w 1 j\n3 1.5 m 17 1.5 l 18.5 3 l 18.5 13 l 13 18.5 l 3 18.5 l 1.5 17 l 1.5 3 l h B\n13 18.5 m 13 13 l 18.5 13 l S\n4.5 10 m 11 10 l S 4.5 6.5 m 14.5 6.5 l S\n",
                color_ops(&s.color, "rg"),
                color_ops(&dark, "RG")
            );
        }
        Kind::Text => {
            d.set("Subtype", n("FreeText"));
            let size = s.font_size.clamp(4.0, 200.0);
            let f = TextFont::add(doc, &s.text, false)?;
            let (bw, bh) = seen(&rect, rot);
            let pad = 3.0;
            let lines = f.wrap(&s.text, size, (bw - 2.0 * pad).max(size));
            let need = lines.len() as f64 * size * 1.25 + 2.0 * pad;
            // The box grows downwards, as the reader sees it, so no line is ever cut off.
            if need > bh {
                let more = need - bh;
                match rot {
                    90 => rect.x1 += more,
                    180 => rect.y1 += more,
                    270 => rect.x0 -= more,
                    _ => rect.y0 -= more,
                }
            }
            let (bw, bh) = seen(&rect, rot);
            look.bbox = Rect::new(0.0, 0.0, bw, bh);
            look.matrix = upright(rot);
            if let Some(c) = &s.fill {
                d.set("C", rgb(c));
                let _ = writeln!(look.ops, "{}0 0 {bw:.3} {bh:.3} re f", color_ops(c, "rg"));
            } else {
                d.remove(b"C");
            }
            look.ops.push_str(&color_ops(&s.color, "rg"));
            look.ops.push_str(&text_ops(
                &f,
                "F0",
                &lines,
                size,
                pad,
                bh - pad,
                size * 1.25,
            ));
            look.fonts.push(("F0".into(), f.id));
            d.set(
                "DA",
                Object::string_literal(format!(
                    "/Helv {size} Tf {}",
                    color_ops(&s.color, "rg").trim()
                )),
            );
        }
        Kind::Stamp => {
            d.set("Subtype", n("Stamp"));
            d.set("Name", n("PwStamp"));
            let f = TextFont::add(doc, &s.text, true)?;
            let (bw, bh) = seen(&rect, rot);
            if bw < 4.0 || bh < 4.0 || s.text.trim().is_empty() {
                return Err(AppError::new(
                    "annotation",
                    "That stamp is too small or empty.",
                    "Give it some text and drag out a larger area.",
                ));
            }
            let bwid = (bh * 0.06).clamp(0.8, 4.0);
            let size = (bh * 0.52).min((bw - bh * 0.6).max(4.0) / f.width(&s.text).max(0.01));
            look.bbox = Rect::new(0.0, 0.0, bw, bh);
            look.matrix = upright(rot);
            let tx = (bw - f.width(&s.text) * size) / 2.0;
            let _ = write!(
                look.ops,
                "{}{}{bwid:.2} w 1 j\n{:.3} {:.3} {:.3} {:.3} re S\nBT /F0 {size:.3} Tf {tx:.3} {:.3} Td <{}> Tj ET\n",
                color_ops(&s.color, "RG"),
                color_ops(&s.color, "rg"),
                bwid,
                bwid,
                bw - 2.0 * bwid,
                bh - 2.0 * bwid,
                (bh - size * 0.72) / 2.0,
                hex(&f.encode(&s.text))
            );
            look.fonts.push(("F0".into(), f.id));
        }
        Kind::Signature | Kind::Other => return Ok(rect),
    }
    let ap = ap_stream(doc, look, s.opacity);
    let mut a = Dictionary::new();
    a.set("N", Object::Reference(ap));
    d.set("AP", Object::Dictionary(a));
    Ok(rect)
}

fn common(d: &mut Dictionary, s: &Spec) {
    if s.kind != Kind::Text {
        d.set("C", rgb(&s.color));
    }
    d.set("CA", s.opacity.clamp(0.0, 1.0));
    d.set("F", 4);
    let mut bs = Dictionary::new();
    bs.set("W", s.width);
    d.set("BS", Object::Dictionary(bs));
    if s.text.is_empty() {
        d.remove(b"Contents");
    } else {
        d.set("Contents", lopdf::text_string(&s.text))
    };
    if !s.author.is_empty() {
        d.set("T", lopdf::text_string(&s.author));
    }
    d.set("M", Object::string_literal(now()));
}

/// Current time as a PDF date.
pub fn now() -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let (days, s) = (t.div_euclid(86400), t.rem_euclid(86400));
    // Civil date from day count (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "D:{y:04}{m:02}{d:02}{:02}{:02}{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

fn attach(doc: &mut Document, page: ObjectId, id: ObjectId) -> Res<()> {
    let mut list = doc
        .get_dictionary(page)?
        .get(b"Annots")
        .ok()
        .map(|o| deref(doc, o))
        .and_then(|o| o.as_array().ok())
        .cloned()
        .unwrap_or_default();
    list.push(Object::Reference(id));
    doc.get_dictionary_mut(page)?
        .set("Annots", Object::Array(list));
    Ok(())
}

pub fn create(doc: &mut Document, page_index: usize, s: &Spec) -> Res<ObjectId> {
    check(s)?;
    let page = page_id(doc, page_index)?;
    let mut d = Dictionary::new();
    d.set("Type", n("Annot"));
    common(&mut d, s);
    let rect = dress(doc, &mut d, s, page_rotation(doc, page))?;
    d.set("Rect", rect_obj(&rect));
    d.set("P", Object::Reference(page));
    d.set(
        "NM",
        Object::string_literal(format!("pw-{}", doc.max_id + 1)),
    );
    let id = doc.add_object(d);
    attach(doc, page, id)?;
    Ok(id)
}

/// Change an annotation. Kinds we cannot redraw keep their look and only move.
pub fn update(doc: &mut Document, page_index: usize, id: ObjectId, s: &Spec) -> Res<()> {
    check(s)?;
    let page = page_id(doc, page_index)?;
    let rot = page_rotation(doc, page);
    let mut d = doc
        .get_dictionary(id)
        .map_err(|_| {
            AppError::new(
                "annotation",
                "That item no longer exists.",
                "It may have been removed by an undo.",
            )
        })?
        .clone();
    let rect = if matches!(s.kind, Kind::Signature | Kind::Other) {
        if !s.text.is_empty() {
            d.set("Contents", lopdf::text_string(&s.text));
        }
        s.rect
    } else {
        common(&mut d, s);
        dress(doc, &mut d, s, rot)?
    };
    d.set("Rect", rect_obj(&rect));
    doc.set_object(id, d);
    Ok(())
}

pub fn delete(doc: &mut Document, ids: &[ObjectId]) -> Res<()> {
    let mut gone = std::collections::BTreeSet::new();
    for id in ids {
        if let Ok(d) = doc.get_dictionary(*id) {
            gone.insert(*id);
            if let Ok(Object::Reference(p)) = d.get(b"Popup") {
                gone.insert(*p);
            }
        }
    }
    crate::core::redact::remove_references(doc, &gone);
    Ok(())
}

fn read_color(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<[f64; 3]> {
    let c = nums(doc, d.get(key).ok()?);
    match c[..] {
        [g] => Some([g; 3]),
        [r, g, b] => Some([r, g, b]),
        [c, m, y, k] => Some([
            (1.0 - c) * (1.0 - k),
            (1.0 - m) * (1.0 - k),
            (1.0 - y) * (1.0 - k),
        ]),
        _ => None,
    }
}

/// Font size and colour from a default appearance string.
pub fn read_da(da: &[u8]) -> (f64, [f64; 3]) {
    let mut size = 0.0;
    let mut color = [0.0; 3];
    for op in crate::core::content::parse(da) {
        match op.name.as_slice() {
            b"Tf" => size = op.num(1).unwrap_or(0.0),
            b"g" => color = [op.num(0).unwrap_or(0.0); 3],
            b"rg" => color = op.nums().unwrap_or(color),
            b"k" => {
                if let Some([c, m, y, k]) = op.nums::<4>() {
                    color = [
                        (1.0 - c) * (1.0 - k),
                        (1.0 - m) * (1.0 - k),
                        (1.0 - y) * (1.0 - k),
                    ];
                }
            }
            _ => {}
        }
    }
    (size, color)
}

pub fn list(doc: &Document, page_index: usize) -> Res<Vec<Info>> {
    let page = page_id(doc, page_index)?;
    let d = doc.get_dictionary(page)?;
    let Some(Object::Array(a)) = get(doc, d, b"Annots") else {
        return Ok(vec![]);
    };
    let mut out = Vec::new();
    for o in a {
        // Direct annotation dictionaries are rare; they are shown but cannot be selected.
        let (Ok(id), Some(d)) = (o.as_reference(), as_dict(deref(doc, o))) else {
            continue;
        };
        let sub = String::from_utf8_lossy(get_name(doc, d, b"Subtype").unwrap_or(b"")).into_owned();
        if matches!(sub.as_str(), "Widget" | "Link" | "Popup" | "") {
            continue;
        }
        let flags = get_num(doc, d, b"F").unwrap_or(0.0) as i64;
        if flags & 2 != 0 {
            continue;
        }
        let Some(rect) = get_rect(doc, d, b"Rect") else {
            continue;
        };
        let mut s = Spec {
            rect,
            ..Default::default()
        };
        s.color = read_color(doc, d, b"C").unwrap_or([0.0; 3]);
        s.fill = read_color(doc, d, b"IC");
        s.opacity = get_num(doc, d, b"CA").unwrap_or(1.0);
        s.width = get_dict(doc, d, b"BS")
            .and_then(|b| get_num(doc, b, b"W"))
            .unwrap_or(1.0);
        s.text = get_text(doc, d, b"Contents")
            .unwrap_or_default()
            .replace('\r', "\n");
        s.author = get_text(doc, d, b"T").unwrap_or_default();
        if let Ok(q) = d.get(b"QuadPoints") {
            s.quads = nums(doc, q)
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| {
                    let mut r = Rect::EMPTY;
                    c.chunks(2).for_each(|p| r.add(p[0], p[1]));
                    r
                })
                .collect();
        }
        s.kind = match sub.as_str() {
            "Highlight" => Kind::Highlight,
            "Underline" => Kind::Underline,
            "StrikeOut" => Kind::Strike,
            "Text" => Kind::Note,
            "Square" => Kind::Rect,
            "Circle" => Kind::Ellipse,
            "Line" => {
                let l = d.get(b"L").map(|l| nums(doc, l)).unwrap_or_default();
                if l.len() >= 4 {
                    s.points = vec![vec![[l[0], l[1]], [l[2], l[3]]]];
                }
                let ends = get(doc, d, b"LE")
                    .and_then(|o| o.as_array().ok())
                    .map(|a| {
                        a.iter()
                            .any(|e| e.as_name().is_ok_and(|n| n.ends_with(b"Arrow")))
                    })
                    .unwrap_or(false);
                if ends { Kind::Arrow } else { Kind::Line }
            }
            "Ink" => {
                if let Some(Object::Array(a)) = get(doc, d, b"InkList") {
                    s.points = a
                        .iter()
                        .map(|p| {
                            nums(doc, p)
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|c| [c[0], c[1]])
                                .collect()
                        })
                        .collect();
                }
                Kind::Ink
            }
            "FreeText" => {
                let da = get(doc, d, b"DA")
                    .and_then(|o| o.as_str().ok())
                    .unwrap_or(b"");
                let (size, color) = read_da(da);
                s.fill = read_color(doc, d, b"C");
                s.color = color;
                s.font_size = if size > 0.0 { size } else { 12.0 };
                Kind::Text
            }
            "Stamp" => match get_name(doc, d, b"Name") {
                Some(b"PwStamp") => Kind::Stamp,
                Some(b"PwSignature") => Kind::Signature,
                _ => Kind::Other,
            },
            _ => Kind::Other,
        };
        out.push(Info {
            id: fmt_id(id),
            spec: s,
            subtype: sub,
            locked: flags & (64 | 128) != 0,
        });
    }
    Ok(out)
}

fn image_xobject(doc: &mut Document, bytes: &[u8]) -> Res<(ObjectId, f64, f64)> {
    let img = image::load_from_memory(bytes).map_err(|_| {
        AppError::new(
            "image",
            "That picture could not be read.",
            "Use a PNG, JPEG, WebP, BMP or TIFF file.",
        )
    })?;
    let (w, h) = (img.width(), img.height());
    let img = if w.max(h) > 2400 {
        img.thumbnail(2400, 2400)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let mut d = Dictionary::new();
    d.set("Type", n("XObject"));
    d.set("Subtype", n("Image"));
    d.set("Width", i64::from(rgba.width()));
    d.set("Height", i64::from(rgba.height()));
    d.set("BitsPerComponent", 8);
    if rgba.pixels().any(|p| p.0[3] != 255) {
        let mut m = d.clone();
        m.set("ColorSpace", n("DeviceGray"));
        let m = doc.add_object(flate(m, rgba.pixels().map(|p| p.0[3]).collect()));
        d.set("SMask", Object::Reference(m));
    }
    d.set("ColorSpace", n("DeviceRGB"));
    let id = doc.add_object(flate(
        d,
        rgba.pixels()
            .flat_map(|p| [p.0[0], p.0[1], p.0[2]])
            .collect(),
    ));
    Ok((id, f64::from(w), f64::from(h)))
}

/// Width divided by height, so the interface can place the artwork undistorted.
pub fn art_aspect(art: &SignatureArt) -> Res<f64> {
    let mut scratch = Document::with_version("1.7");
    let (_, w, h) = art_form(&mut scratch, art, [0.0; 3], 0)?;
    Ok(w / h)
}

fn art_form(
    doc: &mut Document,
    art: &SignatureArt,
    color: [f64; 3],
    rot: i64,
) -> Res<(ObjectId, f64, f64)> {
    let empty = || {
        AppError::new(
            "empty",
            "This signature is empty.",
            "Draw, type or import one first.",
        )
    };
    let m = upright(rot);
    match art {
        SignatureArt::Drawn { strokes, w, h, pen } => {
            if !w.is_finite()
                || !h.is_finite()
                || strokes.iter().flatten().flatten().any(|v| !v.is_finite())
                || strokes.iter().map(Vec::len).sum::<usize>() > 100_000
            {
                return Err(empty());
            }
            let mut b = Rect::EMPTY;
            strokes.iter().flatten().for_each(|p| b.add(p[0], h - p[1]));
            if !b.is_finite() {
                return Err(empty());
            }
            let b = b.grow(pen.clamp(0.5, 40.0));
            let mut ops = format!(
                "{:.2} w 1 J 1 j\n{}",
                pen.clamp(0.5, 40.0),
                color_ops(&color, "RG")
            );
            for s in strokes {
                let s: Vec<[f64; 2]> = s.iter().map(|p| [p[0], h - p[1]]).collect();
                ops.push_str(&stroke_path(&s));
                ops.push_str("S\n");
            }
            let id = doc.add_object(flate(
                form_dict(&b, &m, Dictionary::new()),
                ops.into_bytes(),
            ));
            Ok((id, b.w(), b.h()))
        }
        SignatureArt::Typed { text, style } => {
            if text.chars().count() > 80 {
                return Err(AppError::new(
                    "too_long",
                    "That name is too long for a signature.",
                    "Use up to 80 characters.",
                ));
            }
            let (subs, w, h) = signature_outline(*style, text)?;
            let k = 100.0;
            let mut ops = color_ops(&color, "rg").into_bytes();
            let p = |o: &mut Vec<u8>, v: (f64, f64)| {
                write_num(o, v.0 * k);
                o.push(b' ');
                write_num(o, v.1 * k);
                o.push(b' ');
            };
            for s in subs.iter().flatten() {
                match s {
                    Seg::Move(a) => {
                        p(&mut ops, *a);
                        ops.extend(b"m\n");
                    }
                    Seg::Line(a) => {
                        p(&mut ops, *a);
                        ops.extend(b"l\n");
                    }
                    Seg::Curve(a, b, c) => {
                        p(&mut ops, *a);
                        p(&mut ops, *b);
                        p(&mut ops, *c);
                        ops.extend(b"c\n");
                    }
                    Seg::Close => ops.extend(b"h\n"),
                }
            }
            ops.extend(b"f\n");
            let b = Rect::new(-2.0, -2.0, w * k + 2.0, h * k + 2.0);
            let id = doc.add_object(flate(form_dict(&b, &m, Dictionary::new()), ops));
            Ok((id, b.w(), b.h()))
        }
        SignatureArt::Image { data } => {
            use base64::Engine;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| empty())?;
            let (img, w, h) = image_xobject(doc, &bytes)?;
            let mut x = Dictionary::new();
            x.set("Im", Object::Reference(img));
            let mut res = Dictionary::new();
            res.set("XObject", Object::Dictionary(x));
            let b = Rect::new(0.0, 0.0, w, h);
            let id = doc.add_object(flate(
                form_dict(&b, &m, res),
                format!("q {w} 0 0 {h} 0 0 cm /Im Do Q\n").into_bytes(),
            ));
            Ok((id, w, h))
        }
    }
}

pub fn place_signature(
    doc: &mut Document,
    page_index: usize,
    rect: Rect,
    art: &SignatureArt,
    color: [f64; 3],
) -> Res<ObjectId> {
    if !rect.is_finite() || rect.w() < 2.0 || rect.h() < 2.0 {
        return Err(AppError::new(
            "annotation",
            "That spot is too small for a signature.",
            "Click where the signature should go, or drag a larger box.",
        ));
    }
    let page = page_id(doc, page_index)?;
    let (ap, ..) = art_form(doc, art, color, page_rotation(doc, page))?;
    let mut d = Dictionary::new();
    d.set("Type", n("Annot"));
    d.set("Subtype", n("Stamp"));
    d.set("Name", n("PwSignature"));
    d.set("Contents", lopdf::text_string("Visual signature"));
    d.set("Rect", rect_obj(&rect));
    d.set("P", Object::Reference(page));
    d.set("F", 4);
    d.set("M", Object::string_literal(now()));
    let mut a = Dictionary::new();
    a.set("N", Object::Reference(ap));
    d.set("AP", Object::Dictionary(a));
    let id = doc.add_object(d);
    attach(doc, page, id)?;
    Ok(id)
}

/// Matrix that maps an appearance onto its rectangle (ISO 32000-1, 12.5.5).
pub fn appearance_matrix(doc: &Document, ap: &Stream, rect: &Rect) -> Option<Matrix> {
    let bb = get_rect(doc, &ap.dict, b"BBox")?;
    let m = get_matrix(doc, &ap.dict, b"Matrix");
    let t = m.quad(bb.x0, bb.y0, bb.x1, bb.y1).bbox();
    if t.w() <= 0.0 || t.h() <= 0.0 {
        return None;
    }
    let (sx, sy) = (rect.w() / t.w(), rect.h() / t.h());
    Some(Matrix([
        sx,
        0.0,
        0.0,
        sy,
        rect.x0 - t.x0 * sx,
        rect.y0 - t.y0 * sy,
    ]))
}

/// Which annotations to merge into the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlattenWhat {
    Forms,
    Annotations,
    Everything,
}

/// Turn annotations and form fields into ordinary page content.
pub fn flatten(doc: &mut Document, what: FlattenWhat) -> Res<usize> {
    let mut count = 0;
    let mut gone = std::collections::BTreeSet::new();
    for page in pages(doc) {
        let pd = doc.get_dictionary(page)?;
        let Some(Object::Array(list)) = get(doc, pd, b"Annots").cloned() else {
            continue;
        };
        let mut ops = Vec::new();
        let mut keep = Vec::new();
        let mut put = Vec::new();
        for o in list {
            let Some(d) = as_dict(deref(doc, &o)) else {
                continue;
            };
            let sub = get_name(doc, d, b"Subtype").unwrap_or(b"");
            let wanted = match sub {
                b"Link" => false,
                b"Widget" => what != FlattenWhat::Annotations,
                _ => what != FlattenWhat::Forms,
            };
            if !wanted {
                keep.push(o.clone());
                continue;
            }
            gone.extend(o.as_reference().ok());
            count += usize::from(sub != b"Popup");
            let flags = get_num(doc, d, b"F").unwrap_or(0.0) as i64;
            if flags & 2 != 0 || sub == b"Popup" {
                continue;
            }
            let Some(ap) = normal_appearance(doc, d) else {
                continue;
            };
            let (Ok(s), Some(r)) = (
                doc.get_object(ap).and_then(Object::as_stream),
                get_rect(doc, d, b"Rect"),
            ) else {
                continue;
            };
            if let Some(m) = appearance_matrix(doc, s, &r) {
                put.push((ap, m));
            }
        }
        for (ap, m) in put {
            // Appearances are not always marked as forms, but content needs them to be.
            if let Ok(Object::Stream(s)) = doc.get_object_mut(ap) {
                s.dict.set("Type", n("XObject"));
                s.dict.set("Subtype", n("Form"));
            }
            let nm = add_resource(doc, page, "XObject", "PwA", Object::Reference(ap))?;
            ops.extend(b"q ");
            for v in m.0 {
                write_num(&mut ops, v);
                ops.push(b' ');
            }
            ops.extend(format!("cm /{nm} Do Q\n").bytes());
        }
        if !ops.is_empty() {
            overlay(doc, page, &ops, false)?;
        }
        let pd = doc.get_dictionary_mut(page)?;
        if keep.is_empty() {
            pd.remove(b"Annots");
        } else {
            pd.set("Annots", Object::Array(keep))
        };
    }
    crate::core::redact::remove_references(doc, &gone);
    if what != FlattenWhat::Annotations
        && let Ok(c) = doc.catalog_mut()
    {
        c.remove(b"AcroForm");
    }
    doc.prune_objects();
    Ok(count)
}

pub fn normal_appearance(doc: &Document, d: &Dictionary) -> Option<ObjectId> {
    let ap = get_dict(doc, d, b"AP")?;
    let raw = ap.get(b"N").ok()?;
    match deref(doc, raw) {
        Object::Stream(_) => raw.as_reference().ok(),
        Object::Dictionary(states) => {
            let st = get_name(doc, d, b"AS")?;
            states.get(st).ok()?.as_reference().ok()
        }
        _ => None,
    }
}

/// True when text can be written with the plain built-in font.
pub fn is_plain(s: &str) -> bool {
    s.chars().all(|c| winansi(c).is_some())
}
