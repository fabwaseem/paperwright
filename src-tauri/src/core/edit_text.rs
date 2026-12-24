// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Changing existing text. We only touch text whose font can show the result,
//! and say so plainly when it cannot.
use crate::core::content::{self, write_hex, write_num};
use crate::core::geom::{Matrix, Rect};
use crate::core::gstate::{Elem, State, is_show};
use crate::core::pdfutil::*;
use crate::core::textfont::TextFont;
use crate::error::{AppError, Res};
use lopdf::{Document, Object};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// Index of the first text operation; valid until the page changes.
    pub id: usize,
    pub text: String,
    pub rect: Rect,
    pub size: f64,
    pub font: String,
    pub editable: bool,
    /// Why not, in words for the reader.
    pub reason: Option<String>,
    #[serde(skip)]
    ops: Vec<usize>,
    #[serde(skip)]
    end: (f64, f64),
    #[serde(skip)]
    dir: (f64, f64),
}

fn clean_font(n: &str) -> String {
    n.split_once('+')
        .map_or(n, |x| x.1)
        .replace([',', '-'], " ")
}

pub fn lines(doc: &Document, page_index: usize) -> Res<Vec<Line>> {
    let page = page_id(doc, page_index)?;
    let res = page_resources(doc, page);
    let src = page_content(doc, page)?;
    let ops = content::parse(&src);
    let mut st = State::new(doc, &res, Matrix::ID);
    let mut out: Vec<Line> = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        st.apply(op);
        if !is_show(op) {
            continue;
        }
        let Ok(el) = st.show(op) else { continue };
        let mut text = String::new();
        let mut b = Rect::EMPTY;
        let mut first = None;
        let mut last = (0.0, 0.0);
        let size = st.g.size * st.tm.scale() * st.g.ctm.scale();
        for e in &el {
            match e {
                Elem::Glyph { text: t, quad, .. } => {
                    b = b.union(&quad.bbox());
                    first.get_or_insert(quad.0[0]);
                    last = quad.0[1];
                    text.push_str(t);
                }
                // A wide gap inside one operation reads as a space.
                Elem::Adjust(n) if *n < -180.0 && !text.is_empty() && !text.ends_with(' ') => {
                    text.push(' ')
                }
                Elem::Adjust(_) => {}
            }
        }
        let Some(first) = first else { continue };
        let m = st.tm.then(&st.g.ctm).0;
        let k = m[0].hypot(m[1]).max(1e-9);
        let dir = (m[0] / k, m[1] / k);
        let font = st.g.font.as_ref().and_then(|f| {
            f.as_ref().as_ref().ok().map(|f| {
                (
                    clean_font(&f.base),
                    f.has_unicode || f.text(b"A") == "A" || !text.trim().is_empty(),
                )
            })
        });
        let (name, readable) = font.unwrap_or_default();
        // Join pieces that continue the same line in the same font.
        if let Some(l) = out.last_mut()
            && l.font == name
            && (l.size - size).abs() < 0.05 * size.max(1.0)
            && (l.dir.0 - dir.0).abs() < 0.01
            && (l.dir.1 - dir.1).abs() < 0.01
        {
            let (dx, dy) = (first.0 - l.end.0, first.1 - l.end.1);
            let (along, off) = (dx * dir.0 + dy * dir.1, (dy * dir.0 - dx * dir.1).abs());
            if off < 0.12 * size && along > -0.4 * size && along < 1.1 * size {
                if along > 0.16 * size && !l.text.ends_with(' ') && !text.starts_with(' ') {
                    l.text.push(' ');
                }
                l.text.push_str(&text);
                l.rect = l.rect.union(&b);
                l.ops.push(i);
                l.end = last;
                continue;
            }
        }
        if text.trim().is_empty() {
            continue;
        }
        let reason = if st.g.mode == 3 {
            Some("This is the invisible text layer behind a scan. Changing it would not change the picture.".to_owned())
        } else if !readable {
            Some(
                "This font has no readable character map, so its text cannot be changed."
                    .to_owned(),
            )
        } else {
            None
        };
        out.push(Line {
            id: i,
            text,
            rect: b,
            size,
            font: name,
            editable: reason.is_none(),
            reason,
            ops: vec![i],
            end: last,
            dir,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edited {
    /// The original font lacked some letters, so a stand-in was used.
    pub substituted: bool,
}

/// Replace a line of text. When the original font lacks a character this fails
/// with code `font_missing`, unless a stand-in font is allowed.
pub fn replace(
    doc: &mut Document,
    page_index: usize,
    id: usize,
    old: &str,
    new: &str,
    allow_standin: bool,
) -> Res<Edited> {
    let l = lines(doc, page_index)?
        .into_iter()
        .find(|l| l.id == id && l.text == old)
        .ok_or_else(|| {
            AppError::new(
                "stale",
                "The page changed since you clicked this text.",
                "Click the text again.",
            )
        })?;
    if let Some(r) = &l.reason {
        return Err(AppError::new(
            "font_locked",
            r.clone(),
            "You can cover it and add a text box instead.",
        ));
    }
    let new = new.replace(['\n', '\r', '\t'], " ");
    let page = page_id(doc, page_index)?;
    let src = page_content(doc, page)?;
    let ops = content::parse(&src);

    let mut body = Vec::new();
    let mut substituted = false;
    let encoded = {
        let res = page_resources(doc, page);
        let mut st = State::new(doc, &res, Matrix::ID);
        for op in &ops[..id] {
            st.apply(op);
        }
        let f =
            st.g.font
                .clone()
                .ok_or_else(|| AppError::damaged("text without font"))?;
        let f = f.as_ref().as_ref().map_err(AppError::damaged)?;
        f.encode(&new)
            .map_err(|bad| (bad, f.is_subset(), st.g.font_name.clone(), st.g.size))
    };
    let moves: &[u8] = match ops[id].name.as_slice() {
        b"'" => b"T* ",
        b"\"" => b"T* ",
        _ => b"",
    };
    if ops[id].name == b"\"" {
        write_num(&mut body, ops[id].num(0).unwrap_or(0.0));
        body.extend(b" Tw ");
        write_num(&mut body, ops[id].num(1).unwrap_or(0.0));
        body.extend(b" Tc ");
    }
    body.extend(moves);
    match encoded {
        Ok(b) => {
            write_hex(&mut body, &b);
            body.extend(b" Tj");
        }
        Err((bad, subset, font_name, size)) => {
            let list: String = bad
                .iter()
                .map(|c| {
                    if *c == ' ' {
                        "space".to_owned()
                    } else {
                        c.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            if !allow_standin {
                let why = if subset {
                    format!(
                        "This PDF only includes the letters it uses from {}, and these are missing: {list}",
                        l.font
                    )
                } else {
                    format!("The font {} cannot show: {list}", l.font)
                };
                return Err(AppError::new(
                    "font_missing",
                    why,
                    "Use other letters, or let Paperwright set this line in a similar font.",
                ));
            }
            let bold =
                l.font.contains("Bold") || l.font.contains("Black") || l.font.contains("Semi");
            let f = TextFont::add(doc, &new, bold)?;
            let nm = add_resource(doc, page, "Font", "PwF", Object::Reference(f.id))?;
            body.extend(format!("/{nm} ").bytes());
            write_num(&mut body, size);
            body.extend(b" Tf ");
            write_hex(&mut body, &f.encode(&new));
            body.extend(b" Tj ");
            content::write_name(&mut body, &font_name);
            body.push(b' ');
            write_num(&mut body, size);
            body.extend(b" Tf");
            substituted = true;
        }
    }
    let mut out = Vec::with_capacity(src.len() + body.len());
    let mut at = 0;
    for &i in &l.ops {
        out.extend(&src[at..ops[i].start]);
        if i == id {
            out.extend(&body);
        } else {
            // The rest of the line is now part of the first operation.
            match ops[i].name.as_slice() {
                b"'" => out.extend(b"T*"),
                b"\"" => out.extend(b"T*"),
                _ => {}
            }
        }
        at = ops[i].end;
    }
    out.extend(&src[at..]);
    set_page_content(doc, page, out)?;
    Ok(Edited { substituted })
}
