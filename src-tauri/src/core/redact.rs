// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! True redaction. Content under a region is taken out of the file: glyphs leave
//! the text operators, pixels are overwritten, drawings are dropped. A page that
//! cannot be cleaned with certainty is replaced by a picture of itself.
use crate::core::content::{self, Op, write_hex, write_num};
use crate::core::geom::{Matrix, Rect};
use crate::core::gstate::{Elem, State, is_show};
use crate::core::pdfutil::*;
use crate::core::pixels::{self, Painted};
use crate::error::{AppError, Res};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Letters are removed once this share of them is under a region.
pub const GLYPH_COVER: f64 = 0.15;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    pub page: usize,
    pub rect: Rect,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub regions: usize,
    pub glyphs: usize,
    pub images: usize,
    pub drawings: usize,
    pub annotations: usize,
    pub fields: usize,
    pub attachments: usize,
    pub scripts: usize,
    pub bookmarks: usize,
    pub metadata: bool,
    /// Pages turned into a picture, and why.
    pub flattened: Vec<Flattened>,
    /// Removed text that still occurs elsewhere in the document.
    pub elsewhere: Vec<Elsewhere>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Flattened {
    pub page: usize,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Elsewhere {
    pub text: String,
    pub pages: Vec<usize>,
}

/// Renders a page of the original document without annotations, as RGB pixels
/// covering its visible box before rotation.
pub type Rasterize<'r> = dyn Fn(usize) -> Res<image::RgbImage> + 'r;

/// The reason a page cannot be cleaned in place.
type Unsure = &'static str;

#[derive(Default)]
struct Hits {
    glyphs: usize,
    images: usize,
    drawings: usize,
    text: Vec<String>,
}

struct Rewriter<'a, 'r> {
    doc: &'a Document,
    regions: &'r [Rect],
    next_id: u32,
    new_objects: Vec<(ObjectId, Object)>,
    hits: Hits,
}

struct Sub {
    ops: std::ops::Range<usize>,
    bbox: Rect,
    segs: Vec<((f64, f64), (f64, f64))>,
    curved: bool,
}

/// How an operation is written back.
enum Out {
    Keep,
    Drop,
    Bytes(Vec<u8>),
}

impl<'a> Rewriter<'a, '_> {
    fn alloc(&mut self, o: Object) -> ObjectId {
        let id = (self.next_id, 0);
        self.next_id += 1;
        self.new_objects.push((id, o));
        id
    }

    /// Returns `None` when nothing in this stream had to change.
    fn stream(
        &mut self,
        src: &[u8],
        res: &'a Dictionary,
        ctm: Matrix,
        depth: u32,
    ) -> Result<Option<(Vec<u8>, Dictionary)>, Unsure> {
        if depth > 24 {
            return Err("deeply nested content");
        }
        let doc = self.doc;
        let ops = content::parse(src);
        let mut out: Vec<Out> = (0..ops.len()).map(|_| Out::Keep).collect();
        let mut st = State::new(doc, res, ctm);
        let mut new_res = res.clone();
        let mut changed = false;
        let mut subs: Vec<Sub> = Vec::new();
        let mut cur = (0.0, 0.0);
        let mut clip = false;
        let mut run = String::new();

        for (i, op) in ops.iter().enumerate() {
            let name = op.name.as_slice();
            match name {
                b"m" | b"l" | b"c" | b"v" | b"y" | b"re" | b"h" => {
                    self.path(op, i, &st.g.ctm, &mut subs, &mut cur);
                    continue;
                }
                b"W" | b"W*" => {
                    clip = true;
                    continue;
                }
                b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" => {
                    let stroke = matches!(name, b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*");
                    let pad = if stroke {
                        st.g.line_width * st.g.ctm.scale() / 2.0
                    } else {
                        0.0
                    };
                    let filled = !matches!(name, b"S" | b"s" | b"n");
                    let mut dropped = 0;
                    for s in &subs {
                        let touches = self
                            .regions
                            .iter()
                            .any(|r| s.bbox.grow(pad.max(0.01)).intersects(r));
                        if !touches {
                            continue;
                        }
                        if filled && st.g.tiling {
                            return Err("a pattern fill under the redaction");
                        }
                        let inside = self
                            .regions
                            .iter()
                            .any(|r| r.grow(0.5 + pad).contains(&s.bbox));
                        let through = self
                            .regions
                            .iter()
                            .any(|r| s.segs.iter().any(|(a, b)| r.grow(pad).hits_segment(*a, *b)));
                        let complex = s.curved || s.segs.len() > 5;
                        if inside && name != b"n" && !clip {
                            for o in &mut out[s.ops.clone()] {
                                *o = Out::Drop;
                            }
                            dropped += 1;
                        } else if (inside || through) && complex {
                            return Err("a detailed drawing that crosses the redaction");
                        }
                    }
                    if dropped > 0 {
                        self.hits.drawings += dropped;
                        changed = true;
                        if dropped == subs.len() {
                            out[i] = Out::Drop;
                        }
                    }
                    subs.clear();
                    clip = false;
                    continue;
                }
                b"BI" => {
                    let q = st.g.ctm.quad(0.0, 0.0, 1.0, 1.0);
                    if self.regions.iter().any(|r| q.overlap(r) > 0.0) {
                        out[i] = Out::Drop;
                        changed = true;
                        self.hits.images += 1;
                    }
                    continue;
                }
                b"sh" => {
                    // A shading is a smooth colour field and carries no text.
                    continue;
                }
                b"BDC" | b"DP" => {
                    if let Some(b) = clean_marked(op) {
                        out[i] = Out::Bytes(b);
                        changed = true;
                    }
                    continue;
                }
                b"gs" => {
                    if let Some(Object::Name(n)) = op.args.first()
                        && let Some(g) =
                            get_dict(doc, res, b"ExtGState").and_then(|d| get_dict(doc, d, n))
                        && let Some(Object::Dictionary(sm)) = get(doc, g, b"SMask")
                        && let Some(Object::Stream(form)) = get(doc, sm, b"G")
                    {
                        let before = (
                            self.next_id,
                            self.hits.glyphs + self.hits.images + self.hits.drawings,
                        );
                        self.form(form, &st.g.ctm, res, depth)?;
                        if self.hits.glyphs + self.hits.images + self.hits.drawings != before.1 {
                            return Err("a transparency mask under the redaction");
                        }
                    }
                }
                b"Do" => {
                    let Some(Object::Name(n)) = op.args.first() else {
                        continue;
                    };
                    let Some(Object::Stream(x)) =
                        get_dict(doc, res, b"XObject").and_then(|d| get(doc, d, n))
                    else {
                        continue;
                    };
                    let new = match get_name(doc, &x.dict, b"Subtype") {
                        Some(b"Form") => self.form(x, &st.g.ctm, res, depth)?.map(Object::Stream),
                        Some(b"Image") => match self.image(x, &st.g.ctm)? {
                            Img::Untouched => None,
                            Img::Gone => {
                                out[i] = Out::Drop;
                                changed = true;
                                None
                            }
                            Img::New(s) => Some(Object::Stream(s)),
                        },
                        _ => return Err("an unusual embedded object"),
                    };
                    if let Some(o) = new {
                        let id = self.alloc(o);
                        let mut cat = get_dict(doc, &new_res, b"XObject")
                            .cloned()
                            .unwrap_or_default();
                        let nm = free_name(&cat, "PwX");
                        cat.set(nm.as_str(), Object::Reference(id));
                        new_res.set("XObject", Object::Dictionary(cat));
                        out[i] = Out::Bytes(format!("/{nm} Do").into_bytes());
                        changed = true;
                    }
                    continue;
                }
                _ => {}
            }
            st.apply(op);
            if is_show(op) {
                let has_text = op.args.iter().any(|a| match a {
                    Object::String(s, _) => !s.is_empty(),
                    Object::Array(v) => v.iter().any(|x| x.as_str().is_ok_and(|s| !s.is_empty())),
                    _ => false,
                });
                if !has_text {
                    continue;
                }
                let size = st.g.size;
                let elems = st.show(op)?;
                let hit = |e: &Elem| match e {
                    Elem::Glyph { quad, .. } => {
                        let a = quad.area();
                        self.regions.iter().any(|r| {
                            let o = quad.overlap(r);
                            o > a * GLYPH_COVER
                                || (a < 1e-9 && r.intersects(&quad.bbox().grow(1e-6)))
                                || o > r.w() * r.h() * 0.5
                        })
                    }
                    _ => false,
                };
                let flags: Vec<bool> = elems.iter().map(hit).collect();
                if !flags.contains(&true) {
                    flush(&mut run, &mut self.hits.text);
                    continue;
                }
                if st.g.tiling {
                    return Err("text filled with a pattern");
                }
                if size == 0.0 {
                    return Err("text with no size");
                }
                changed = true;
                let mut b = Vec::new();
                // `'` and `"` also move to the next line and set spacing; keep that part.
                match name {
                    b"'" => b.extend(b"T* "),
                    b"\"" => {
                        write_num(&mut b, st.g.tw);
                        b.extend(b" Tw ");
                        write_num(&mut b, st.g.tc);
                        b.extend(b" Tc T* ");
                    }
                    _ => {}
                }
                b.push(b'[');
                let mut keep: Vec<u8> = Vec::new();
                let mut gap = 0.0;
                for (e, gone) in elems.iter().zip(&flags) {
                    match e {
                        Elem::Glyph { text, advance, .. } if *gone => {
                            put(&mut b, &mut keep);
                            self.hits.glyphs += 1;
                            run.push_str(text);
                            gap -= advance / size * 1000.0;
                        }
                        Elem::Glyph { code, .. } => {
                            put_gap(&mut b, &mut gap);
                            keep.extend(code);
                            flush(&mut run, &mut self.hits.text);
                        }
                        Elem::Adjust(n) => {
                            put(&mut b, &mut keep);
                            gap += n;
                        }
                    }
                }
                put(&mut b, &mut keep);
                put_gap(&mut b, &mut gap);
                b.extend(b"] TJ");
                out[i] = Out::Bytes(b);
            }
        }
        flush(&mut run, &mut self.hits.text);
        if strip_properties(doc, &mut new_res) {
            changed = true;
        }
        if !changed {
            return Ok(None);
        }
        // Resources that only the removed content used must not keep it alive.
        let mut bytes = Vec::with_capacity(src.len());
        let mut at = 0;
        for (op, o) in ops.iter().zip(&out) {
            match o {
                Out::Keep => {}
                Out::Drop | Out::Bytes(_) => {
                    bytes.extend(&src[at..op.start]);
                    if let Out::Bytes(b) = o {
                        bytes.extend(b);
                    }
                    at = op.end;
                }
            }
        }
        bytes.extend(&src[at..]);
        drop_unused_xobjects(doc, &mut new_res, &bytes);
        Ok(Some((bytes, new_res)))
    }

    fn form(
        &mut self,
        x: &'a Stream,
        ctm: &Matrix,
        parent: &'a Dictionary,
        depth: u32,
    ) -> Result<Option<Stream>, Unsure> {
        let m = get_matrix(self.doc, &x.dict, b"Matrix").then(ctm);
        if let Some(bb) = get_rect(self.doc, &x.dict, b"BBox") {
            let b = m.quad(bb.x0, bb.y0, bb.x1, bb.y1).bbox().grow(1.0);
            if !self.regions.iter().any(|r| r.intersects(&b)) {
                return Ok(None);
            }
        }
        let src = stream_data(x).map_err(|_| "content that could not be read")?;
        let res = get_dict(self.doc, &x.dict, b"Resources").unwrap_or(parent);
        Ok(self.stream(&src, res, m, depth + 1)?.map(|(b, r)| {
            let mut d = x.dict.clone();
            for k in [
                &b"Filter"[..],
                b"DecodeParms",
                b"PieceInfo",
                b"Metadata",
                b"StructParent",
                b"StructParents",
            ] {
                d.remove(k);
            }
            d.set("Resources", Object::Dictionary(r));
            flate(d, b)
        }))
    }

    fn image(&mut self, x: &'a Stream, ctm: &Matrix) -> Result<Img, Unsure> {
        let q = ctm.quad(0.0, 0.0, 1.0, 1.0);
        let hit: Vec<Rect> = self
            .regions
            .iter()
            .filter(|r| q.overlap(r) > 0.0)
            .copied()
            .collect();
        if hit.is_empty() {
            return Ok(Img::Untouched);
        }
        self.hits.images += 1;
        if hit.iter().any(|r| r.grow(0.5).contains(&q.bbox())) {
            return Ok(Img::Gone);
        }
        match pixels::blacken(self.doc, x, ctm, &hit) {
            Painted::Ok { mut image, smask } => {
                if let Some(s) = smask {
                    let id = self.alloc(Object::Stream(s));
                    image.dict.set("SMask", Object::Reference(id));
                }
                Ok(Img::New(*image))
            }
            Painted::Unsupported => Err("an image format that cannot be edited in place"),
        }
    }

    fn path(&self, op: &Op, i: usize, ctm: &Matrix, subs: &mut Vec<Sub>, cur: &mut (f64, f64)) {
        let n: Vec<f64> = (0..op.args.len()).filter_map(|k| op.num(k)).collect();
        let pt = |k: usize| (n.len() > k + 1).then(|| ctm.apply(n[k], n[k + 1]));
        match op.name.as_slice() {
            b"m" => {
                if let Some(p) = pt(0) {
                    *cur = p;
                    subs.push(Sub {
                        ops: i..i + 1,
                        bbox: Rect {
                            x0: p.0,
                            y0: p.1,
                            x1: p.0,
                            y1: p.1,
                        },
                        segs: vec![],
                        curved: false,
                    });
                }
            }
            b"re" if n.len() >= 4 => {
                let q = ctm.quad(n[0], n[1], n[0] + n[2], n[1] + n[3]);
                *cur = q.0[0];
                subs.push(Sub {
                    ops: i..i + 1,
                    bbox: q.bbox(),
                    segs: (0..4).map(|k| (q.0[k], q.0[(k + 1) % 4])).collect(),
                    curved: false,
                });
            }
            name => {
                let Some(s) = subs.last_mut() else { return };
                s.ops.end = i + 1;
                match name {
                    b"l" => {
                        if let Some(p) = pt(0) {
                            s.segs.push((*cur, p));
                            s.bbox.add(p.0, p.1);
                            *cur = p;
                        }
                    }
                    b"c" | b"v" | b"y" => {
                        let c = match name {
                            b"c" => [pt(0), pt(2), pt(4)],
                            b"v" => [Some(*cur), pt(0), pt(2)],
                            _ => [pt(0), pt(2), pt(2)],
                        };
                        if let [Some(a), Some(b), Some(e)] = c {
                            let p0 = *cur;
                            let mut last = p0;
                            for k in 1..=8 {
                                let t = f64::from(k) / 8.0;
                                let u = 1.0 - t;
                                let f = |w: f64, x: f64, y: f64, z: f64| {
                                    u * u * u * w
                                        + 3.0 * u * u * t * x
                                        + 3.0 * u * t * t * y
                                        + t * t * t * z
                                };
                                let p = (f(p0.0, a.0, b.0, e.0), f(p0.1, a.1, b.1, e.1));
                                s.segs.push((last, p));
                                s.bbox.add(p.0, p.1);
                                last = p;
                            }
                            s.curved = true;
                            *cur = e;
                        }
                    }
                    b"h" => {
                        if let Some(f) = s.segs.first().map(|x| x.0) {
                            s.segs.push((*cur, f));
                            *cur = f;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

enum Img {
    Untouched,
    Gone,
    New(Stream),
}

fn flush(run: &mut String, into: &mut Vec<String>) {
    let t = run.trim();
    if !t.is_empty() {
        into.push(t.to_owned());
    }
    run.clear();
}

fn put(b: &mut Vec<u8>, keep: &mut Vec<u8>) {
    if !keep.is_empty() {
        write_hex(b, keep);
        keep.clear();
    }
}

fn put_gap(b: &mut Vec<u8>, gap: &mut f64) {
    if *gap != 0.0 {
        b.push(b' ');
        write_num(b, *gap);
        b.push(b' ');
        *gap = 0.0;
    }
}

const SPOKEN: [&[u8]; 4] = [b"ActualText", b"Alt", b"E", b"T"];

/// Marked content may carry a hidden plain-text copy of what is drawn.
fn clean_marked(op: &Op) -> Option<Vec<u8>> {
    let Some(Object::Dictionary(d)) = op.args.get(1) else {
        return None;
    };
    if !SPOKEN.iter().any(|k| d.has(k)) {
        return None;
    }
    let mut b = Vec::new();
    if let Some(Object::Name(n)) = op.args.first() {
        content::write_name(&mut b, n);
    }
    b.extend(b" <<");
    if let Some(m) = d.get(b"MCID").ok().and_then(|o| o.as_i64().ok()) {
        b.extend(format!("/MCID {m}").bytes());
    }
    b.extend(b">> ");
    b.extend(&op.name);
    Some(b)
}

fn strip_properties(doc: &Document, res: &mut Dictionary) -> bool {
    let Some(p) = get_dict(doc, res, b"Properties") else {
        return false;
    };
    let mut p = p.clone();
    let mut changed = false;
    let keys: Vec<Vec<u8>> = p.iter().map(|x| x.0.clone()).collect();
    for k in keys {
        if let Some(d) = get_dict(doc, &p, &k)
            && SPOKEN.iter().any(|s| d.has(s))
        {
            let mut d = d.clone();
            for s in SPOKEN {
                d.remove(s);
            }
            p.set(k, Object::Dictionary(d));
            changed = true;
        }
    }
    if changed {
        res.set("Properties", Object::Dictionary(p));
    }
    changed
}

/// A replaced image must not stay reachable through the resource list.
fn drop_unused_xobjects(doc: &Document, res: &mut Dictionary, bytes: &[u8]) {
    let Some(x) = get_dict(doc, res, b"XObject") else {
        return;
    };
    let used: BTreeSet<Vec<u8>> = content::parse(bytes)
        .iter()
        .filter(|o| o.name == b"Do")
        .filter_map(|o| o.args.first()?.as_name().ok().map(<[u8]>::to_vec))
        .collect();
    let mut x2 = Dictionary::new();
    for (k, v) in x {
        if used.contains(k) {
            x2.set(k.clone(), v.clone());
        }
    }
    res.set("XObject", Object::Dictionary(x2));
}

/// Remove everything under `regions` from the document, then scrub the places
/// where a copy could hide. The caller must write the result to a new file.
pub fn redact(doc: &mut Document, regions: &[Region], raster: Option<&Rasterize>) -> Res<Report> {
    let ids = pages(doc);
    let mut by_page: BTreeMap<usize, Vec<Rect>> = BTreeMap::new();
    for r in regions {
        if r.page >= ids.len() || !r.rect.is_finite() || r.rect.w() <= 0.0 || r.rect.h() <= 0.0 {
            return Err(AppError::new(
                "region",
                "One of the redaction marks is not on a page.",
                "Remove it and mark the area again.",
            ));
        }
        by_page.entry(r.page).or_default().push(r.rect);
    }
    let mut rep = Report {
        regions: regions.len(),
        ..Default::default()
    };
    let mut removed: Vec<String> = Vec::new();

    for (&pi, rects) in &by_page {
        let page = ids[pi];
        removed.extend(annotations(doc, page, rects, &mut rep)?);
        let outcome = {
            let res = page_resources(doc, page);
            let src = page_content(doc, page)?;
            let mut rw = Rewriter {
                doc,
                regions: rects,
                next_id: doc.max_id + 1,
                new_objects: vec![],
                hits: Hits::default(),
            };
            // `res` lives as long as this block, which is all the rewriter needs.
            let r = rewrite_page(&mut rw, &src, &res);
            r.map(|new| (new, rw.new_objects, rw.hits))
        };
        match outcome {
            Ok((new, objs, hits)) => {
                for (id, o) in objs {
                    doc.set_object(id, o);
                    doc.max_id = doc.max_id.max(id.0);
                }
                rep.glyphs += hits.glyphs;
                rep.images += hits.images;
                rep.drawings += hits.drawings;
                removed.extend(hits.text);
                if let Some((bytes, res)) = new {
                    set_page_content(doc, page, bytes)?;
                    doc.get_dictionary_mut(page)?
                        .set("Resources", Object::Dictionary(res));
                }
                let mut boxes = b"0 g\n".to_vec();
                for r in rects {
                    for v in [r.x0, r.y0, r.w(), r.h()] {
                        write_num(&mut boxes, v);
                        boxes.push(b' ');
                    }
                    boxes.extend(b"re f\n");
                }
                overlay(doc, page, &boxes, false)?;
            }
            Err(reason) => {
                let Some(raster) = raster else {
                    return Err(AppError::new(
                        "redact_unsure",
                        format!(
                            "Page {} has {reason}, so Paperwright cannot be sure everything under the mark is removed.",
                            pi + 1
                        ),
                        "Nothing was saved.",
                    ));
                };
                flatten_to_image(doc, page, rects, raster(pi)?)?;
                rep.flattened.push(Flattened {
                    page: pi,
                    reason: reason.to_owned(),
                });
            }
        }
        let d = doc.get_dictionary_mut(page)?;
        for k in [&b"Thumb"[..], b"PieceInfo", b"Metadata", b"AA"] {
            d.remove(k);
        }
    }

    scrub_document(
        doc,
        &by_page.keys().map(|p| ids[*p]).collect(),
        &removed,
        &mut rep,
    );
    doc.prune_objects();
    rep.elsewhere = find_elsewhere(doc, &removed);
    Ok(rep)
}

fn rewrite_page<'a>(
    rw: &mut Rewriter<'a, '_>,
    src: &[u8],
    res: &'a Dictionary,
) -> Result<Option<(Vec<u8>, Dictionary)>, Unsure> {
    rw.stream(src, res, Matrix::ID, 0)
}

/// Page content becomes one picture with the regions painted into its pixels.
fn flatten_to_image(
    doc: &mut Document,
    page: ObjectId,
    rects: &[Rect],
    mut img: image::RgbImage,
) -> Res<()> {
    let b = page_box(doc, page);
    let (w, h) = img.dimensions();
    let (sx, sy) = (f64::from(w) / b.w(), f64::from(h) / b.h());
    for r in rects {
        let (x0, x1) = (
            ((r.x0 - b.x0) * sx).floor() - 1.0,
            ((r.x1 - b.x0) * sx).ceil() + 1.0,
        );
        let (y0, y1) = (
            ((b.y1 - r.y1) * sy).floor() - 1.0,
            ((b.y1 - r.y0) * sy).ceil() + 1.0,
        );
        for y in y0.max(0.0) as u32..(y1.max(0.0) as u32).min(h) {
            for x in x0.max(0.0) as u32..(x1.max(0.0) as u32).min(w) {
                img.put_pixel(x, y, image::Rgb([0, 0, 0]));
            }
        }
    }
    let mut jpg = Vec::new();
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
        &mut jpg, 90,
    ))
    .map_err(AppError::internal)?;
    let mut d = Dictionary::new();
    d.set("Type", Object::Name(b"XObject".to_vec()));
    d.set("Subtype", Object::Name(b"Image".to_vec()));
    d.set("Width", i64::from(w));
    d.set("Height", i64::from(h));
    d.set("BitsPerComponent", 8);
    d.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    d.set("Filter", Object::Name(b"DCTDecode".to_vec()));
    let mut s = Stream::new(d, jpg);
    s.allows_compression = false;
    let id = doc.add_object(s);
    let mut x = Dictionary::new();
    x.set("Page", Object::Reference(id));
    let mut res = Dictionary::new();
    res.set("XObject", Object::Dictionary(x));
    let mut c = b"q ".to_vec();
    for v in [b.w(), 0.0, 0.0, b.h(), b.x0, b.y0] {
        write_num(&mut c, v);
        c.push(b' ');
    }
    c.extend(b"cm /Page Do Q\n");
    set_page_content(doc, page, c)?;
    doc.get_dictionary_mut(page)?
        .set("Resources", Object::Dictionary(res));
    Ok(())
}

fn annot_ids(doc: &Document, page: ObjectId) -> Vec<Object> {
    doc.get_dictionary(page)
        .ok()
        .and_then(|d| get(doc, d, b"Annots"))
        .and_then(|o| o.as_array().ok())
        .cloned()
        .unwrap_or_default()
}

/// Take away annotations that touch a region. A form field goes completely,
/// because its value is stored once for all the places it appears.
fn annotations(
    doc: &mut Document,
    page: ObjectId,
    rects: &[Rect],
    rep: &mut Report,
) -> Res<Vec<String>> {
    let list = annot_ids(doc, page);
    let mut gone: BTreeSet<ObjectId> = BTreeSet::new();
    let mut keep = Vec::new();
    let mut texts = Vec::new();
    let mut fields: BTreeSet<ObjectId> = BTreeSet::new();
    for a in &list {
        let Some(d) = as_dict(deref(doc, a)) else {
            continue;
        };
        let hit = get_rect(doc, d, b"Rect")
            .is_some_and(|b| rects.iter().any(|r| r.intersects(&b.grow(0.01))));
        if !hit {
            keep.push(a.clone());
            continue;
        }
        for k in [&b"Contents"[..], b"V"] {
            texts.extend(get_text(doc, d, k).filter(|t| !t.trim().is_empty()));
        }
        if let Ok(id) = a.as_reference() {
            gone.insert(id);
        }
        if let Ok(Object::Reference(p)) = d.get(b"Popup") {
            gone.insert(*p);
        }
        if get_name(doc, d, b"Subtype") == Some(b"Widget") {
            rep.fields += 1;
            // Climb to the node that holds the field name and value.
            let mut top = a.as_reference().ok();
            let mut dd = d;
            while !dd.has(b"T") {
                let Some(p) = dd.get(b"Parent").ok().and_then(|o| o.as_reference().ok()) else {
                    break;
                };
                let Ok(pd) = doc.get_dictionary(p) else { break };
                top = Some(p);
                dd = pd;
            }
            texts.extend(get_text(doc, dd, b"V").filter(|t| !t.trim().is_empty()));
            fields.extend(top);
        } else {
            rep.annotations += 1;
        }
    }
    if gone.is_empty() && keep.len() == list.len() {
        return Ok(texts);
    }
    // Every widget below a removed field.
    let mut queue: Vec<ObjectId> = fields.iter().copied().collect();
    while let Some(f) = queue.pop() {
        gone.insert(f);
        if let Ok(d) = doc.get_dictionary(f)
            && let Some(Object::Array(k)) = get(doc, d, b"Kids")
        {
            queue.extend(
                k.iter()
                    .filter_map(|o| o.as_reference().ok())
                    .filter(|i| !gone.contains(i)),
            );
        }
    }
    doc.get_dictionary_mut(page)?
        .set("Annots", Object::Array(keep));
    remove_references(doc, &gone);
    Ok(texts)
}

/// Delete objects and take them out of every array that lists them.
pub fn remove_references(doc: &mut Document, gone: &BTreeSet<ObjectId>) {
    fn walk(o: &mut Object, gone: &BTreeSet<ObjectId>) {
        match o {
            Object::Array(a) => {
                a.retain(|x| !matches!(x, Object::Reference(r) if gone.contains(r)));
                a.iter_mut().for_each(|x| walk(x, gone));
            }
            Object::Dictionary(d) => walk_dict(d, gone),
            Object::Stream(s) => walk_dict(&mut s.dict, gone),
            _ => {}
        }
    }
    fn walk_dict(d: &mut Dictionary, gone: &BTreeSet<ObjectId>) {
        let dead: Vec<Vec<u8>> = d
            .iter()
            .filter(|(_, v)| matches!(v, Object::Reference(r) if gone.contains(r)))
            .map(|(k, _)| k.clone())
            .collect();
        for k in dead {
            d.remove(&k);
        }
        for (_, v) in d.iter_mut() {
            walk(v, gone);
        }
    }
    for id in gone {
        doc.objects.remove(id);
    }
    for o in doc.objects.values_mut() {
        walk(o, gone);
    }
    walk_dict(&mut doc.trailer, gone);
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Text long enough to be worth reporting when it appears again.
fn telling(removed: &[String]) -> BTreeMap<String, String> {
    removed
        .iter()
        .map(|t| (norm(t), t.clone()))
        .filter(|(n, _)| n.chars().count() >= 4)
        .collect()
}

fn scrub_document(
    doc: &mut Document,
    redacted: &BTreeSet<ObjectId>,
    removed: &[String],
    rep: &mut Report,
) {
    let secrets = telling(removed);
    let leaks = |s: &str| {
        let n = norm(s);
        !n.is_empty()
            && secrets
                .keys()
                .any(|k| n.contains(k.as_str()) || (n.len() >= 4 && k.contains(&n)))
    };

    rep.metadata = strip_metadata(doc);
    let extras = strip_active_content(doc);
    rep.attachments = extras.0;
    rep.scripts = extras.1;

    // Plain-text copies in the accessibility tree.
    let root = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"StructTreeRoot").ok())
        .and_then(|o| o.as_reference().ok());
    if let Some(root) = root {
        let mut queue = vec![(root, None::<ObjectId>)];
        let mut seen = BTreeSet::new();
        while let Some((id, pg)) = queue.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Ok(d) = doc.get_dictionary_mut(id) else {
                continue;
            };
            let pg = d.get(b"Pg").ok().and_then(|o| o.as_reference().ok()).or(pg);
            let direct = clean_struct(d, pg, redacted);
            queue.extend(direct.into_iter().map(|i| (i, pg)));
            if let Ok(Object::Reference(k)) = d.get(b"K")
                && let k = *k
                && let Ok(Object::Array(a)) = doc.get_object(k)
            {
                queue.extend(
                    a.iter()
                        .filter_map(|o| o.as_reference().ok())
                        .map(|i| (i, pg)),
                );
            }
        }
    }

    // Bookmarks that repeat a removed phrase.
    let ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for id in ids {
        let Some(Object::Dictionary(d)) = doc.objects.get(&id) else {
            continue;
        };
        if d.has(b"Title")
            && d.has(b"Parent")
            && get_text(doc, d, b"Title").is_some_and(|t| leaks(&t))
        {
            if let Ok(d) = doc.get_dictionary_mut(id) {
                d.set("Title", lopdf::text_string("[Redacted]"));
            }
            rep.bookmarks += 1;
        }
    }
}

fn clean_struct(
    d: &mut Dictionary,
    pg: Option<ObjectId>,
    redacted: &BTreeSet<ObjectId>,
) -> Vec<ObjectId> {
    if pg.is_none_or(|p| redacted.contains(&p)) {
        for k in SPOKEN {
            d.remove(k);
        }
    }
    let mut next = Vec::new();
    fn kids(
        o: &mut Object,
        pg: Option<ObjectId>,
        red: &BTreeSet<ObjectId>,
        next: &mut Vec<ObjectId>,
    ) {
        match o {
            Object::Reference(r) => next.push(*r),
            Object::Array(a) => a.iter_mut().for_each(|x| kids(x, pg, red, next)),
            Object::Dictionary(d) => {
                let pg = d.get(b"Pg").ok().and_then(|o| o.as_reference().ok()).or(pg);
                next.extend(clean_struct(d, pg, red));
            }
            _ => {}
        }
    }
    if let Ok(k) = d.get_mut(b"K") {
        kids(k, pg, redacted, &mut next);
    }
    next
}

/// Remove document information, XMP and per-object metadata.
pub fn strip_metadata(doc: &mut Document) -> bool {
    let mut any = false;
    let info = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| o.as_reference().ok());
    if doc.trailer.remove(b"Info").is_some() {
        any = true;
    }
    if let Some(i) = info {
        doc.objects.remove(&i);
    }
    for o in doc.objects.values_mut() {
        let d = match o {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &mut s.dict,
            _ => continue,
        };
        any |= d.remove(b"Metadata").is_some();
        any |= d.remove(b"PieceInfo").is_some();
    }
    any |= crate::core::leaks::strip_photo_details(doc) > 0;
    any
}

/// Remove attachments and scripts. Returns how many of each were found.
pub fn strip_active_content(doc: &mut Document) -> (usize, usize) {
    let mut files = 0;
    let mut scripts = 0;
    let mut file_annots = BTreeSet::new();
    for (id, o) in &doc.objects {
        let Some(d) = as_dict(o) else { continue };
        if d.has_type(b"EmbeddedFile") {
            files += 1;
        }
        if get_name(doc, d, b"S") == Some(b"JavaScript") {
            scripts += 1;
        }
        if get_name(doc, d, b"Subtype") == Some(b"FileAttachment") {
            file_annots.insert(*id);
        }
    }
    remove_references(doc, &file_annots);
    let names = doc
        .catalog()
        .ok()
        .and_then(|c| get_dict(doc, c, b"Names").cloned());
    if let Some(mut n) = names {
        n.remove(b"EmbeddedFiles");
        n.remove(b"JavaScript");
        if let Ok(c) = doc.catalog_mut() {
            c.set("Names", Object::Dictionary(n));
        }
    }
    if let Ok(c) = doc.catalog_mut() {
        for k in [&b"AF"[..], b"AA", b"Collection"] {
            c.remove(k);
        }
        if let Ok(Object::Dictionary(a)) = c.get(b"OpenAction")
            && a.get(b"S").ok().and_then(|s| s.as_name().ok()) != Some(b"GoTo")
        {
            c.remove(b"OpenAction");
        }
    }
    let js: BTreeSet<ObjectId> = doc
        .objects
        .iter()
        .filter(|(_, o)| as_dict(o).is_some_and(|d| get_name(doc, d, b"S") == Some(b"JavaScript")))
        .map(|x| *x.0)
        .collect();
    remove_references(doc, &js);
    fn no_js(o: &mut Object) {
        let d = match o {
            Object::Array(a) => return a.iter_mut().for_each(no_js),
            Object::Dictionary(d) => d,
            Object::Stream(s) => &mut s.dict,
            _ => return,
        };
        d.remove(b"AA");
        d.remove(b"AF");
        let bad: Vec<Vec<u8>> = d
            .iter()
            .filter(|(_, v)| matches!(v, Object::Dictionary(x) if x.get(b"S").ok().and_then(|s| s.as_name().ok()) == Some(b"JavaScript")))
            .map(|x| x.0.clone())
            .collect();
        for k in bad {
            d.remove(&k);
        }
        d.iter_mut().for_each(|x| no_js(x.1));
    }
    doc.objects.values_mut().for_each(no_js);
    (files, scripts)
}

/// Text of a page as the content stream has it, including invisible text.
pub fn raw_text(doc: &Document, page: ObjectId) -> String {
    fn walk<'a>(doc: &'a Document, src: &[u8], res: &'a Dictionary, out: &mut String, depth: u32) {
        if depth > 24 {
            return;
        }
        let mut st = State::new(doc, res, Matrix::ID);
        for op in content::parse(src) {
            if op.name == b"Do"
                && let Some(n) = op.args.first().and_then(|o| o.as_name().ok())
                && let Some(Object::Stream(x)) =
                    get_dict(doc, res, b"XObject").and_then(|d| get(doc, d, n))
                && get_name(doc, &x.dict, b"Subtype") == Some(b"Form")
                && let Ok(b) = stream_data(x)
            {
                walk(
                    doc,
                    &b,
                    get_dict(doc, &x.dict, b"Resources").unwrap_or(res),
                    out,
                    depth + 1,
                );
            }
            st.apply(&op);
            if is_show(&op)
                && let Ok(e) = st.show(&op)
            {
                for e in e {
                    if let Elem::Glyph { text, .. } = e {
                        out.push_str(&text);
                    }
                }
                out.push(' ');
            }
        }
    }
    let res = page_resources(doc, page);
    let mut s = String::new();
    if let Ok(c) = page_content(doc, page) {
        walk(doc, &c, &res, &mut s, 0);
    }
    s
}

fn find_elsewhere(doc: &Document, removed: &[String]) -> Vec<Elsewhere> {
    let secrets = telling(removed);
    if secrets.is_empty() {
        return vec![];
    }
    let mut found: HashMap<&String, Vec<usize>> = HashMap::new();
    for (i, p) in pages(doc).into_iter().enumerate() {
        let mut t = raw_text(doc, p);
        for a in annot_ids(doc, p) {
            if let Some(d) = as_dict(deref(doc, &a)) {
                for k in [&b"Contents"[..], b"V"] {
                    t.push_str(&get_text(doc, d, k).unwrap_or_default());
                }
            }
        }
        let t = norm(&t);
        for k in secrets.keys() {
            if t.contains(k.as_str()) {
                found.entry(k).or_default().push(i);
            }
        }
    }
    let mut v: Vec<Elsewhere> = found
        .into_iter()
        .map(|(k, pages)| Elsewhere {
            text: secrets[k].clone(),
            pages,
        })
        .collect();
    v.sort_by(|a, b| a.pages.cmp(&b.pages).then(a.text.cmp(&b.text)));
    v
}

/// Second look at a finished file: walk every region again and count what is
/// still there. Anything but zero means the file must not be handed out.
pub fn leftovers(doc: &Document, regions: &[Region]) -> Res<usize> {
    let ids = pages(doc);
    let mut by_page: BTreeMap<usize, Vec<Rect>> = BTreeMap::new();
    for r in regions {
        by_page.entry(r.page).or_default().push(r.rect);
    }
    let mut n = 0;
    for (p, rects) in by_page {
        let page = *ids
            .get(p)
            .ok_or_else(|| AppError::damaged("page missing after redaction"))?;
        let res = page_resources(doc, page);
        let src = page_content(doc, page)?;
        let mut rw = Rewriter {
            doc,
            regions: &rects,
            next_id: doc.max_id + 1,
            new_objects: vec![],
            hits: Hits::default(),
        };
        match rewrite_page(&mut rw, &src, &res) {
            Ok(_) => n += rw.hits.glyphs,
            Err(_) => n += 1,
        }
    }
    Ok(n)
}
