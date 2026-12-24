// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Small helpers over lopdf used everywhere.
use crate::core::content::num;
use crate::core::geom::{Matrix, Rect};
use crate::error::{AppError, Res};
use lopdf::{Dictionary, Document, LoadOptions, Object, ObjectId, Stream};

/// Follow references; `Null` when anything is missing.
pub fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    static NULL: Object = Object::Null;
    doc.dereference(o).map(|x| x.1).unwrap_or(&NULL)
}

pub fn get<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    match deref(doc, d.get(key).ok()?) {
        Object::Null => None,
        o => Some(o),
    }
}

pub fn get_dict<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    as_dict(get(doc, d, key)?)
}

pub fn as_dict(o: &Object) -> Option<&Dictionary> {
    match o {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}

pub fn get_num(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<f64> {
    get(doc, d, key).and_then(num)
}

pub fn get_name<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a [u8]> {
    get(doc, d, key)?.as_name().ok()
}

pub fn get_text(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<String> {
    lopdf::decode_text_string(get(doc, d, key)?).ok()
}

pub fn nums(doc: &Document, o: &Object) -> Vec<f64> {
    deref(doc, o)
        .as_array()
        .map(|a| a.iter().filter_map(|v| num(deref(doc, v))).collect())
        .unwrap_or_default()
}

pub fn get_rect(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<Rect> {
    let n = nums(doc, d.get(key).ok()?);
    let r = (n.len() >= 4).then(|| Rect::new(n[0], n[1], n[2], n[3]))?;
    r.is_finite().then_some(r)
}

pub fn get_matrix(doc: &Document, d: &Dictionary, key: &[u8]) -> Matrix {
    let n = d.get(key).map(|o| nums(doc, o)).unwrap_or_default();
    if n.len() >= 6 {
        Matrix([n[0], n[1], n[2], n[3], n[4], n[5]])
    } else {
        Matrix::ID
    }
}

pub fn rect_obj(r: &Rect) -> Object {
    Object::Array(
        [r.x0, r.y0, r.x1, r.y1]
            .iter()
            .map(|v| Object::Real((v * 1000.0).round() / 1000.0))
            .collect(),
    )
}

/// Page attribute with inheritance from parent nodes.
pub fn page_attr<'a>(doc: &'a Document, page: ObjectId, key: &[u8]) -> Option<&'a Object> {
    let mut d = doc.get_dictionary(page).ok()?;
    for _ in 0..64 {
        if let Some(o) = get(doc, d, key) {
            return Some(o);
        }
        d = get_dict(doc, d, b"Parent")?;
    }
    None
}

pub fn page_resources(doc: &Document, page: ObjectId) -> Dictionary {
    page_attr(doc, page, b"Resources")
        .and_then(as_dict)
        .cloned()
        .unwrap_or_default()
}

pub fn media_box(doc: &Document, page: ObjectId) -> Rect {
    let read = |k: &[u8]| {
        let n = nums(doc, page_attr(doc, page, k)?);
        let r = (n.len() >= 4).then(|| Rect::new(n[0], n[1], n[2], n[3]))?;
        (r.is_finite() && r.w() > 0.0 && r.h() > 0.0).then_some(r)
    };
    read(b"MediaBox").unwrap_or(Rect::new(0.0, 0.0, 612.0, 792.0))
}

/// The visible box: crop box limited to the media box.
pub fn page_box(doc: &Document, page: ObjectId) -> Rect {
    let m = media_box(doc, page);
    let c = page_attr(doc, page, b"CropBox")
        .map(|o| nums(doc, o))
        .unwrap_or_default();
    if c.len() >= 4 {
        let c = Rect::new(c[0], c[1], c[2], c[3]);
        let r = Rect {
            x0: c.x0.max(m.x0),
            y0: c.y0.max(m.y0),
            x1: c.x1.min(m.x1),
            y1: c.y1.min(m.y1),
        };
        if r.is_finite() && r.w() > 0.0 && r.h() > 0.0 {
            return r;
        }
    }
    m
}

pub fn page_rotation(doc: &Document, page: ObjectId) -> i64 {
    let r = page_attr(doc, page, b"Rotate").and_then(num).unwrap_or(0.0) as i64;
    r.div_euclid(90).rem_euclid(4) * 90
}

/// All page ids in order.
pub fn pages(doc: &Document) -> Vec<ObjectId> {
    doc.page_iter().collect()
}

pub fn page_id(doc: &Document, index: usize) -> Res<ObjectId> {
    doc.page_iter().nth(index).ok_or_else(|| {
        AppError::new(
            "page",
            format!("There is no page {}.", index + 1),
            "Refresh the view and try again.",
        )
    })
}

/// Largest decoded stream we are willing to hold in memory.
pub const MAX_STREAM: usize = 512 * 1024 * 1024;

/// The JPEG inside an image stream, with any text armour around it removed.
pub fn jpeg_data(s: &Stream) -> Option<Vec<u8>> {
    let f: Vec<Vec<u8>> = s.filters().ok()?.iter().map(|x| x.to_vec()).collect();
    let (last, before) = f.split_last()?;
    if !matches!(last.as_slice(), b"DCTDecode" | b"DCT") {
        return None;
    }
    if before.is_empty() {
        return Some(s.content.clone());
    }
    let mut d = Dictionary::new();
    d.set(
        "Filter",
        Object::Array(before.iter().map(|n| Object::Name(n.clone())).collect()),
    );
    stream_data(&Stream::new(d, s.content.clone())).ok()
}

pub fn stream_data(s: &Stream) -> Res<Vec<u8>> {
    if !s.is_compressed() {
        return Ok(s.content.clone());
    }
    s.decompressed_content_with_limit(MAX_STREAM)
        .map_err(AppError::from)
}

/// Decoded page content. Pieces are joined with a newline, as the standard requires.
pub fn page_content(doc: &Document, page: ObjectId) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    for id in doc.get_page_contents(page) {
        if let Ok(s) = doc.get_object(id).and_then(|o| o.as_stream()) {
            out.extend(stream_data(s)?);
            out.push(b'\n');
        }
    }
    Ok(out)
}

pub fn flate(dict: Dictionary, data: Vec<u8>) -> Stream {
    let mut s = Stream::new(dict, data);
    if let Err(e) = s.compress() {
        tracing::warn!(error = %e, "stream left uncompressed");
    }
    s
}

pub fn set_page_content(doc: &mut Document, page: ObjectId, data: Vec<u8>) -> Res<()> {
    let id = doc.add_object(flate(Dictionary::new(), data));
    doc.get_dictionary_mut(page)?
        .set("Contents", Object::Reference(id));
    Ok(())
}

/// End of the `<<…>>` that starts at `at`, minding strings inside it.
fn dict_end(b: &[u8], at: usize) -> Option<usize> {
    let (mut i, mut depth) = (at, 0);
    while i + 1 < b.len() {
        match (b[i], b[i + 1]) {
            (b'<', b'<') => {
                depth += 1;
                i += 2;
            }
            (b'>', b'>') => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    return Some(i);
                }
            }
            (b'<', _) => i += b[i..].iter().position(|c| *c == b'>')? + 1,
            (b'(', _) => {
                let mut open = 0;
                loop {
                    match b.get(i)? {
                        b'\\' => i += 1,
                        b'(' => open += 1,
                        b')' => open -= 1,
                        _ => {}
                    }
                    i += 1;
                    if open == 0 {
                        break;
                    }
                }
            }
            _ => i += 1,
        }
    }
    None
}

fn rfind(b: &[u8], what: &[u8]) -> Option<usize> {
    b.windows(what.len()).rposition(|w| w == what)
}

fn value_after<'a>(dict: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let at = dict.windows(key.len()).position(|w| w == key.as_bytes())? + key.len();
    let v = dict[at..].trim_ascii_start();
    let end = if v.starts_with(b"[") {
        v.iter().position(|c| *c == b']')? + 1
    } else {
        v.iter().position(|c| matches!(c, b'/' | b'>'))?
    };
    Some(&v[..end])
}

/// Some writers put the encryption dictionary straight into the trailer. That is
/// allowed, but lopdf only follows a reference, so add an update that uses one.
fn reference_encryption(b: &[u8]) -> Option<Vec<u8>> {
    let at = b
        .windows(9)
        .rposition(|w| w.starts_with(b"/Encrypt") && !w[8].is_ascii_alphanumeric())?;
    let from = at + 8 + b[at + 8..].iter().position(|c| !c.is_ascii_whitespace())?;
    if !b[from..].starts_with(b"<<") {
        return None;
    }
    let enc = &b[from..dict_end(b, from)?];
    let start = b[..at]
        .windows(2)
        .enumerate()
        .rev()
        .filter(|w| w.1 == b"<<")
        .map(|w| w.0)
        .find(|s| dict_end(b, *s).is_some_and(|e| e > from))?;
    let mut outer = b[start..at].to_vec();
    outer.extend(&b[from + enc.len()..dict_end(b, start)?]);
    let text = |v: &[u8]| String::from_utf8_lossy(v).trim().to_owned();
    let size: usize = text(value_after(&outer, "/Size")?).parse().ok()?;
    let xref = rfind(b, b"startxref")? + 9;
    let prev: usize = text(
        b[xref..]
            .trim_ascii_start()
            .split(|c| !c.is_ascii_digit())
            .next()?,
    )
    .parse()
    .ok()?;
    let mut out = b.to_vec();
    out.push(b'\n');
    let obj = out.len();
    out.extend(format!("{size} 0 obj\n").bytes());
    out.extend(enc);
    out.extend(b"\nendobj\n");
    let x = out.len();
    out.extend(format!("xref\n{size} 1\n{obj:010} 00000 n \ntrailer\n<</Size {} /Prev {prev} /Encrypt {size} 0 R", size + 1).bytes());
    for k in ["/Root", "/Info", "/ID"] {
        if let Some(v) = value_after(&outer, k) {
            out.extend(k.bytes());
            out.push(b' ');
            out.extend(v);
        }
    }
    out.extend(format!(">>\nstartxref\n{x}\n%%EOF\n").bytes());
    Some(out)
}

pub fn load(bytes: &[u8], password: Option<&str>) -> Res<Document> {
    let fixed = reference_encryption(bytes);
    let o = LoadOptions {
        password: password.map(str::to_owned),
        ..Default::default()
    };
    let doc = Document::load_mem_with_options(fixed.as_deref().unwrap_or(bytes), o)?;
    if doc.is_encrypted() && doc.encryption_state.is_none() {
        return Err(AppError::new(
            "password",
            "This PDF needs a password.",
            "Enter it to continue.",
        ));
    }
    Ok(doc)
}

/// Load a file nobody typed a password for. Its author's limits must hold.
pub fn load_unlocked(bytes: &[u8]) -> Res<Document> {
    let doc = load(bytes, None).map_err(|e| {
        if e.code != "password" && bytes.windows(8).any(|w| w == b"/Encrypt") {
            AppError::new(
                "password",
                "This PDF needs a password.",
                "Open it and save an unprotected copy first.",
            )
        } else {
            e
        }
    })?;
    if doc
        .encryption_state
        .as_ref()
        .is_some_and(|s| !s.permissions().contains(lopdf::Permissions::MODIFIABLE))
    {
        return Err(AppError::new(
            "restricted",
            "The author of this PDF does not allow changes.",
            "Open it with the owner password to lift this limit.",
        ));
    }
    Ok(doc)
}

pub fn save(doc: &mut Document) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    doc.save_modern(&mut out)?;
    Ok(out)
}

/// A name not yet used in `dict`.
pub fn free_name(dict: &Dictionary, prefix: &str) -> String {
    (0..)
        .map(|i| format!("{prefix}{i}"))
        .find(|n| !dict.has(n.as_bytes()))
        .unwrap_or_else(|| prefix.to_owned())
}

/// Give the page its own resource dictionary (never shared, never inherited) and
/// add an entry to one of its categories. Returns the name to use in content.
pub fn add_resource(
    doc: &mut Document,
    page: ObjectId,
    category: &str,
    prefix: &str,
    value: Object,
) -> Res<String> {
    let mut res = page_resources(doc, page);
    let mut cat = get_dict(doc, &res, category.as_bytes())
        .cloned()
        .unwrap_or_default();
    if let Some((k, _)) = cat.iter().find(|(_, v)| **v == value) {
        return Ok(String::from_utf8_lossy(k).into_owned());
    }
    let name = free_name(&cat, prefix);
    cat.set(name.as_str(), value);
    res.set(category, Object::Dictionary(cat));
    doc.get_dictionary_mut(page)?
        .set("Resources", Object::Dictionary(res));
    Ok(name)
}

/// Add drawing on top of (or beneath) existing content, isolated from its graphics state.
pub fn overlay(doc: &mut Document, page: ObjectId, extra: &[u8], under: bool) -> Res<()> {
    let old = page_content(doc, page)?;
    // Unbalanced q/Q in the original must not leak into, or out of, our own drawing.
    let mut depth = 0i64;
    let mut need = 0i64;
    for op in crate::core::content::parse(&old) {
        match op.name.as_slice() {
            b"q" => depth += 1,
            b"Q" => {
                depth -= 1;
                if depth < 0 {
                    need += 1;
                    depth = 0;
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::with_capacity(old.len() + extra.len() + 32);
    if under {
        out.extend(b"q\n");
        out.extend(extra);
        out.extend(b"\nQ\n");
    }
    out.extend(b"q\n".repeat(need as usize + 1));
    out.extend(&old);
    out.extend(b"\nQ".repeat(depth as usize + 1));
    if !under {
        out.extend(b"\nq\n");
        out.extend(extra);
        out.extend(b"\nQ");
    }
    out.push(b'\n');
    set_page_content(doc, page, out)
}
