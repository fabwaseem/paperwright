// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! AcroForm fields: read, fill and draw.
use crate::core::annots::{self, form_dict, read_da};
use crate::core::content::num;
use crate::core::geom::{Matrix, Rect};
use crate::core::pdfutil::*;
use crate::core::textfont::TextFont;
use crate::error::{AppError, Res};
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    Text,
    Multiline,
    Checkbox,
    Radio,
    Combo,
    List,
    Signature,
    Button,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Widget {
    pub page: usize,
    pub rect: Rect,
    /// The value that switches this box or radio on.
    pub on: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub id: String,
    pub name: String,
    pub label: String,
    pub kind: FieldKind,
    pub value: String,
    pub options: Vec<[String; 2]>,
    pub max_len: Option<usize>,
    pub read_only: bool,
    pub required: bool,
    pub font_size: f64,
    pub align: i64,
    pub widgets: Vec<Widget>,
}

struct Node {
    id: ObjectId,
    name: String,
    widgets: Vec<ObjectId>,
}

fn acroform(doc: &Document) -> Option<&Dictionary> {
    get_dict(doc, doc.catalog().ok()?, b"AcroForm")
}

/// Look up an inheritable field attribute.
fn inherit<'a>(doc: &'a Document, id: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut d = doc.get_dictionary(id).ok()?;
    for _ in 0..32 {
        if let Some(o) = get(doc, d, key) {
            return Some(o);
        }
        match get_dict(doc, d, b"Parent") {
            Some(p) => d = p,
            None => break,
        }
    }
    get(doc, acroform(doc)?, key)
}

fn nodes(doc: &Document) -> Vec<Node> {
    fn walk(doc: &Document, id: ObjectId, prefix: &str, depth: u32, out: &mut Vec<Node>) {
        let Ok(d) = doc.get_dictionary(id) else {
            return;
        };
        if depth > 32 || out.len() > 20_000 {
            return;
        }
        let part = get_text(doc, d, b"T");
        let name = match (&part, prefix) {
            (Some(p), "") => p.clone(),
            (Some(p), x) => format!("{x}.{p}"),
            _ => prefix.to_owned(),
        };
        let kids: Vec<ObjectId> = get(doc, d, b"Kids")
            .and_then(|o| o.as_array().ok())
            .map(|a| a.iter().filter_map(|k| k.as_reference().ok()).collect())
            .unwrap_or_default();
        // Kids with their own names are fields; the rest are places where this field appears.
        let (sub, wid): (Vec<_>, Vec<_>) = kids
            .into_iter()
            .partition(|k| doc.get_dictionary(*k).is_ok_and(|x| x.has(b"T")));
        for k in &sub {
            walk(doc, *k, &name, depth + 1, out);
        }
        let own = get_name(doc, d, b"Subtype") == Some(b"Widget");
        if sub.is_empty() && (own || !wid.is_empty()) {
            let widgets = if own { vec![id] } else { wid };
            out.push(Node { id, name, widgets });
        }
    }
    let mut out = Vec::new();
    if let Some(Object::Array(f)) = acroform(doc).and_then(|a| get(doc, a, b"Fields")) {
        for o in f {
            if let Ok(id) = o.as_reference() {
                walk(doc, id, "", 0, &mut out);
            }
        }
    }
    out
}

fn kind_of(doc: &Document, id: ObjectId) -> Option<(FieldKind, i64)> {
    let ff = inherit(doc, id, b"Ff").and_then(num).unwrap_or(0.0) as i64;
    let bit = |n: i64| ff & (1 << (n - 1)) != 0;
    let k = match inherit(doc, id, b"FT")?.as_name().ok()? {
        b"Tx" => {
            if bit(13) {
                FieldKind::Multiline
            } else {
                FieldKind::Text
            }
        }
        b"Btn" if bit(17) => FieldKind::Button,
        b"Btn" if bit(16) => FieldKind::Radio,
        b"Btn" => FieldKind::Checkbox,
        b"Ch" => {
            if bit(18) {
                FieldKind::Combo
            } else {
                FieldKind::List
            }
        }
        b"Sig" => FieldKind::Signature,
        _ => return None,
    };
    Some((k, ff))
}

fn value_text(doc: &Document, o: &Object) -> String {
    match deref(doc, o) {
        Object::Name(n) => String::from_utf8_lossy(n).into_owned(),
        Object::Array(a) => a.first().map(|x| value_text(doc, x)).unwrap_or_default(),
        Object::Stream(s) => stream_data(s)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default(),
        o => lopdf::decode_text_string(o).unwrap_or_default(),
    }
}

/// The appearance state that means "on" for a check box or radio button.
fn on_state(doc: &Document, w: ObjectId) -> Option<String> {
    let d = doc.get_dictionary(w).ok()?;
    let n = get_dict(doc, get_dict(doc, d, b"AP")?, b"N")?;
    n.iter()
        .map(|x| x.0)
        .find(|k| k.as_slice() != b"Off")
        .map(|k| String::from_utf8_lossy(k).into_owned())
}

pub fn list(doc: &Document) -> Vec<Field> {
    let mut page_of: HashMap<ObjectId, usize> = HashMap::new();
    for (i, p) in pages(doc).into_iter().enumerate() {
        if let Some(Object::Array(a)) = doc
            .get_dictionary(p)
            .ok()
            .and_then(|d| get(doc, d, b"Annots"))
        {
            page_of.extend(
                a.iter()
                    .filter_map(|o| o.as_reference().ok())
                    .map(|r| (r, i)),
            );
        }
    }
    let mut out = Vec::new();
    for n in nodes(doc) {
        let Some((kind, ff)) = kind_of(doc, n.id) else {
            continue;
        };
        let widgets: Vec<Widget> = n
            .widgets
            .iter()
            .filter_map(|w| {
                let d = doc.get_dictionary(*w).ok()?;
                let hidden = get_num(doc, d, b"F").unwrap_or(0.0) as i64 & 2 != 0;
                if hidden {
                    return None;
                }
                Some(Widget {
                    page: *page_of.get(w)?,
                    rect: get_rect(doc, d, b"Rect")?,
                    on: matches!(kind, FieldKind::Checkbox | FieldKind::Radio)
                        .then(|| on_state(doc, *w).unwrap_or_else(|| "Yes".into())),
                })
            })
            .collect();
        if widgets.is_empty() {
            continue;
        }
        let options = inherit(doc, n.id, b"Opt")
            .and_then(|o| o.as_array().ok())
            .map(|a| {
                a.iter()
                    .map(|o| match deref(doc, o) {
                        Object::Array(p) if p.len() >= 2 => {
                            [value_text(doc, &p[0]), value_text(doc, &p[1])]
                        }
                        o => [value_text(doc, o), value_text(doc, o)],
                    })
                    .collect()
            })
            .unwrap_or_default();
        let value = inherit(doc, n.id, b"V")
            .map(|v| value_text(doc, v))
            .unwrap_or_default();
        let da = inherit(doc, n.id, b"DA")
            .and_then(|o| o.as_str().ok())
            .map(read_da)
            .unwrap_or((0.0, [0.0; 3]));
        out.push(Field {
            id: annots::fmt_id(n.id),
            label: doc
                .get_dictionary(n.id)
                .ok()
                .and_then(|d| get_text(doc, d, b"TU"))
                .unwrap_or_else(|| n.name.clone()),
            name: n.name,
            kind,
            value,
            options,
            max_len: inherit(doc, n.id, b"MaxLen")
                .and_then(num)
                .filter(|v| *v > 0.0)
                .map(|v| v as usize),
            read_only: ff & 1 != 0,
            required: ff & 2 != 0,
            font_size: da.0,
            align: inherit(doc, n.id, b"Q").and_then(num).unwrap_or(0.0) as i64,
            widgets,
        });
    }
    out
}

/// True for forms built with Adobe's old XFA technology, which we cannot fill.
pub fn is_xfa(doc: &Document) -> bool {
    acroform(doc).is_some_and(|a| a.has(b"XFA")) && nodes(doc).is_empty()
}

pub fn set(doc: &mut Document, id: ObjectId, value: &str) -> Res<()> {
    let gone = || {
        AppError::new(
            "field",
            "That form field no longer exists.",
            "Reopen the document and try again.",
        )
    };
    let node = nodes(doc)
        .into_iter()
        .find(|n| n.id == id)
        .ok_or_else(gone)?;
    let (kind, ff) = kind_of(doc, id).ok_or_else(gone)?;
    if ff & 1 != 0 {
        return Err(AppError::new(
            "field",
            "The author locked this field.",
            "It can be read but not changed.",
        ));
    }
    match kind {
        FieldKind::Checkbox | FieldKind::Radio => {
            let states: Vec<(ObjectId, String)> = node
                .widgets
                .iter()
                .map(|w| (*w, on_state(doc, *w).unwrap_or_else(|| "Yes".into())))
                .collect();
            let on = !value.is_empty() && value != "Off";
            if on && !states.iter().any(|s| s.1 == value) {
                return Err(AppError::new(
                    "field",
                    "That choice is not available for this field.",
                    "Pick one of the listed choices.",
                ));
            }
            for (w, st) in states {
                let sel = on && st == value;
                let has_ap = on_state(doc, w).is_some();
                if !has_ap {
                    tick_appearance(doc, w, &st)?;
                }
                doc.get_dictionary_mut(w)?.set(
                    "AS",
                    Object::Name(if sel {
                        st.into_bytes()
                    } else {
                        b"Off".to_vec()
                    }),
                );
            }
            doc.get_dictionary_mut(id)?.set(
                "V",
                Object::Name(if on {
                    value.as_bytes().to_vec()
                } else {
                    b"Off".to_vec()
                }),
            );
        }
        FieldKind::Text | FieldKind::Multiline | FieldKind::Combo | FieldKind::List => {
            if let Some(m) = inherit(doc, id, b"MaxLen").and_then(num)
                && m > 0.0
                && value.chars().count() > m as usize
            {
                return Err(AppError::new(
                    "field",
                    format!("This field holds up to {m} characters."),
                    "Shorten the text.",
                ));
            }
            for w in &node.widgets {
                text_appearance(doc, id, *w, kind, ff, value)?;
            }
            let d = doc.get_dictionary_mut(id)?;
            d.set("V", lopdf::text_string(value));
            d.remove(b"I");
            d.remove(b"RV");
        }
        FieldKind::Signature | FieldKind::Button => {
            return Err(AppError::new(
                "field",
                "This kind of field cannot be filled in here.",
                "To sign, use the Sign tool and place your signature on top.",
            ));
        }
    }
    // We draw every field ourselves, so viewers must not redraw them.
    let form = doc.catalog()?.get(b"AcroForm").ok().cloned();
    match form {
        Some(Object::Reference(r)) => {
            doc.get_dictionary_mut(r)?.remove(b"NeedAppearances");
        }
        Some(Object::Dictionary(mut d)) => {
            d.remove(b"NeedAppearances");
            doc.catalog_mut()?.set("AcroForm", Object::Dictionary(d));
        }
        _ => {}
    }
    Ok(())
}

fn color_of(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<String> {
    let c = nums(doc, d.get(key).ok()?);
    let j = c
        .iter()
        .map(|v| format!("{v:.4}"))
        .collect::<Vec<_>>()
        .join(" ");
    match c.len() {
        1 => Some(format!("{j} g")),
        3 => Some(format!("{j} rg")),
        4 => Some(format!("{j} k")),
        _ => None,
    }
}

/// Background, border and the turned coordinate system of a widget.
fn frame(doc: &Document, w: ObjectId) -> Res<(String, f64, f64, Matrix, f64)> {
    let d = doc.get_dictionary(w)?;
    let r =
        get_rect(doc, d, b"Rect").ok_or_else(|| AppError::damaged("widget without a rectangle"))?;
    let mk = get_dict(doc, d, b"MK").cloned().unwrap_or_default();
    let turn = (get_num(doc, &mk, b"R").unwrap_or(0.0) as i64).rem_euclid(360);
    let (bw, bh) = if turn % 180 == 0 {
        (r.w(), r.h())
    } else {
        (r.h(), r.w())
    };
    let m = match turn {
        90 => Matrix([0.0, 1.0, -1.0, 0.0, r.w(), 0.0]),
        180 => Matrix([-1.0, 0.0, 0.0, -1.0, r.w(), r.h()]),
        270 => Matrix([0.0, -1.0, 1.0, 0.0, 0.0, r.h()]),
        _ => Matrix::ID,
    };
    let bs = get_dict(doc, d, b"BS").and_then(|b| get_num(doc, b, b"W"));
    let mut line = bs.unwrap_or(1.0);
    let mut s = String::new();
    if let Some(c) = color_of(doc, &mk, b"BG") {
        let _ = writeln!(s, "q {c} 0 0 {bw:.3} {bh:.3} re f Q");
    }
    if let Some(c) = color_of(doc, &mk, b"BC") {
        if line > 0.0 {
            let c = c
                .replace(" rg", " RG")
                .replace(" g", " G")
                .replace(" k", " K");
            let _ = writeln!(
                s,
                "q {c} {line:.2} w {:.3} {:.3} {:.3} {:.3} re S Q",
                line / 2.0,
                line / 2.0,
                bw - line,
                bh - line
            );
        }
    } else {
        line = 0.0;
    }
    Ok((s, bw, bh, m, line))
}

fn put_ap(
    doc: &mut Document,
    w: ObjectId,
    ops: String,
    bw: f64,
    bh: f64,
    m: Matrix,
    font: Option<ObjectId>,
) -> Res<ObjectId> {
    let mut res = Dictionary::new();
    if let Some(f) = font {
        let mut fd = Dictionary::new();
        fd.set("PwF", Object::Reference(f));
        res.set("Font", Object::Dictionary(fd));
    }
    let id = doc.add_object(flate(
        form_dict(&Rect::new(0.0, 0.0, bw, bh), &m, res),
        ops.into_bytes(),
    ));
    let mut ap = Dictionary::new();
    ap.set("N", Object::Reference(id));
    doc.get_dictionary_mut(w)?.set("AP", Object::Dictionary(ap));
    Ok(id)
}

fn text_appearance(
    doc: &mut Document,
    field: ObjectId,
    w: ObjectId,
    kind: FieldKind,
    ff: i64,
    value: &str,
) -> Res<()> {
    let (mut ops, bw, bh, m, line) = frame(doc, w)?;
    let (mut size, color) = inherit(doc, w, b"DA")
        .or_else(|| inherit(doc, field, b"DA"))
        .and_then(|o| o.as_str().ok())
        .map(read_da)
        .unwrap_or((0.0, [0.0; 3]));
    let align = inherit(doc, w, b"Q").and_then(num).unwrap_or(0.0) as i64;
    let max_len = inherit(doc, field, b"MaxLen").and_then(num).unwrap_or(0.0) as usize;
    let mut shown = value.replace("\r\n", "\n").replace('\r', "\n");
    if ff & (1 << 13) != 0 {
        shown = "•".repeat(shown.chars().count());
    }
    if matches!(kind, FieldKind::Combo | FieldKind::List)
        && let Some(Object::Array(a)) = inherit(doc, field, b"Opt")
    {
        // The list may store a code and show a label.
        for o in a {
            if let Object::Array(p) = deref(doc, o)
                && p.len() >= 2
                && value_text(doc, &p[0]) == value
            {
                shown = value_text(doc, &p[1]);
            }
        }
    }
    let f = TextFont::add(doc, &shown, false)?;
    let pad = line + 2.0;
    let inner = (bw - 2.0 * pad).max(1.0);
    let comb = ff & (1 << 24) != 0 && max_len > 0 && kind == FieldKind::Text;
    ops.push_str("/Tx BMC\nq\n");
    let _ = writeln!(
        ops,
        "{line:.2} {line:.2} {:.3} {:.3} re W n",
        bw - 2.0 * line,
        bh - 2.0 * line
    );
    let _ = writeln!(
        ops,
        "BT\n{:.4} {:.4} {:.4} rg",
        color[0], color[1], color[2]
    );
    let hex = |s: &str| {
        f.encode(s)
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<String>()
    };
    if kind == FieldKind::Multiline {
        if size <= 0.0 {
            size = 12.0;
            while size > 5.0
                && f.wrap(&shown, size, inner).len() as f64 * size * 1.2 > bh - 2.0 * pad
            {
                size -= 0.5;
            }
        }
        let _ = writeln!(ops, "/PwF {size:.2} Tf");
        let mut prev = 0.0;
        for (i, l) in f.wrap(&shown, size, inner).iter().enumerate() {
            let x = pad + (inner - f.width(l) * size).max(0.0) * align as f64 / 2.0;
            let dy = if i == 0 { bh - pad - size } else { -size * 1.2 };
            let _ = writeln!(ops, "{:.3} {dy:.3} Td <{}> Tj", x - prev, hex(l));
            prev = x;
        }
    } else {
        let one = shown.replace('\n', " ");
        if size <= 0.0 {
            size = (bh * 0.62).clamp(4.0, 12.0);
            let wd = f.width(&one);
            if wd * size > inner && !comb {
                size = (inner / wd).max(4.0);
            }
        }
        let y = if kind == FieldKind::List {
            bh - pad - size
        } else {
            (bh - size * 0.72) / 2.0
        };
        let _ = writeln!(ops, "/PwF {size:.2} Tf");
        if comb {
            let cell = bw / max_len as f64;
            let mut prev = 0.0;
            for (i, c) in one.chars().enumerate() {
                let s = c.to_string();
                let x = cell * (i as f64 + 0.5) - f.width(&s) * size / 2.0;
                let _ = writeln!(
                    ops,
                    "{:.3} {:.3} Td <{}> Tj",
                    x - prev,
                    if i == 0 { y } else { 0.0 },
                    hex(&s)
                );
                prev = x;
            }
        } else {
            let x = pad + (inner - f.width(&one) * size).max(0.0) * align as f64 / 2.0;
            let _ = writeln!(ops, "{x:.3} {y:.3} Td <{}> Tj", hex(&one));
        }
    }
    ops.push_str("ET\nQ\nEMC\n");
    let fid = f.id;
    put_ap(doc, w, ops, bw, bh, m, Some(fid))?;
    Ok(())
}

fn tick_appearance(doc: &mut Document, w: ObjectId, on: &str) -> Res<()> {
    let (base, bw, bh, m, _) = frame(doc, w)?;
    let s = bw.min(bh);
    let tick = format!(
        "{base}q 0 g 0 G {:.2} w 1 J 1 j {:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l S Q\n",
        s * 0.12,
        bw * 0.24,
        bh * 0.5,
        bw * 0.43,
        bh * 0.28,
        bw * 0.78,
        bh * 0.74
    );
    let mk = |ops: String, doc: &mut Document| {
        doc.add_object(flate(
            form_dict(&Rect::new(0.0, 0.0, bw, bh), &m, Dictionary::new()),
            ops.into_bytes(),
        ))
    };
    let (a, b) = (mk(tick, doc), mk(base, doc));
    let mut n = Dictionary::new();
    n.set(on, Object::Reference(a));
    n.set("Off", Object::Reference(b));
    let mut ap = Dictionary::new();
    ap.set("N", Object::Dictionary(n));
    doc.get_dictionary_mut(w)?.set("AP", Object::Dictionary(ap));
    Ok(())
}
