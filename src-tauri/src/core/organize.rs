// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Moving pages around, within a document and between documents.
use crate::core::pdfutil::*;
use crate::core::redact::remove_references;
use crate::error::{AppError, Res};
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One page of the new order.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Slot {
    pub from: usize,
    /// Extra clockwise turn: 0, 90, 180 or 270.
    #[serde(default)]
    pub turn: i64,
}

fn name(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}

/// Rewrite the page tree as one flat list, copying inherited settings down first.
fn write_tree(doc: &mut Document, order: &[ObjectId]) -> Res<()> {
    for p in order.iter().collect::<BTreeSet<_>>() {
        for key in ["Resources", "MediaBox", "CropBox", "Rotate"] {
            if doc.get_dictionary(*p)?.has(key.as_bytes()) {
                continue;
            }
            // Keep shared resources shared: copy the reference, not the contents.
            let mut raw = None;
            let mut d = doc.get_dictionary(*p)?;
            for _ in 0..64 {
                let Some(up) = get_dict(doc, d, b"Parent") else {
                    break;
                };
                if let Ok(o) = up.get(key.as_bytes()) {
                    raw = Some(o.clone());
                    break;
                }
                d = up;
            }
            if let Some(o) = raw {
                doc.get_dictionary_mut(*p)?.set(key, o);
            }
        }
    }
    let mut root = Dictionary::new();
    root.set("Type", name("Pages"));
    root.set("Count", order.len() as i64);
    root.set(
        "Kids",
        Object::Array(order.iter().map(|p| Object::Reference(*p)).collect()),
    );
    let root = doc.add_object(root);
    for p in order {
        doc.get_dictionary_mut(*p)?
            .set("Parent", Object::Reference(root));
    }
    doc.catalog_mut()?.set("Pages", Object::Reference(root));
    // Page labels and the reading-order tree describe the old order.
    doc.catalog_mut()?.remove(b"PageLabels");
    Ok(())
}

pub fn arrange(doc: &mut Document, slots: &[Slot]) -> Res<()> {
    let old = pages(doc);
    if slots.is_empty() {
        return Err(AppError::new(
            "pages",
            "A PDF needs at least one page.",
            "Keep one page, or close the file without saving.",
        ));
    }
    if slots
        .iter()
        .any(|s| s.from >= old.len() || s.turn % 90 != 0)
    {
        return Err(AppError::new(
            "pages",
            "The page list is out of date.",
            "Undo and try again.",
        ));
    }
    let mut order = Vec::with_capacity(slots.len());
    let mut used = BTreeSet::new();
    let rot: Vec<i64> = slots
        .iter()
        .map(|s| (page_rotation(doc, old[s.from]) + s.turn).rem_euclid(360))
        .collect();
    for (s, r) in slots.iter().zip(rot) {
        let mut id = old[s.from];
        if !used.insert(id) {
            id = duplicate(doc, id)?;
        }
        // A copy starts from the original as it is now, which may already be turned.
        if page_rotation(doc, id) != r {
            doc.get_dictionary_mut(id)?.set("Rotate", r);
        }
        order.push(id);
    }
    write_tree(doc, &order)?;
    let gone: Vec<ObjectId> = old.into_iter().filter(|p| !used.contains(p)).collect();
    drop_pages(doc, &gone);
    Ok(())
}

/// A second copy of a page. Annotations are copied; form fields stay with the original.
fn duplicate(doc: &mut Document, id: ObjectId) -> Res<ObjectId> {
    let mut d = doc.get_dictionary(id)?.clone();
    let new = doc.new_object_id();
    if let Some(Object::Array(a)) = get(doc, &d, b"Annots").cloned() {
        let mut list = Vec::new();
        for o in a {
            let Some(x) = as_dict(deref(doc, &o)).cloned() else {
                continue;
            };
            if matches!(get_name(doc, &x, b"Subtype"), Some(b"Widget" | b"Popup")) {
                continue;
            }
            let mut x = x;
            x.set("P", Object::Reference(new));
            x.remove(b"Popup");
            list.push(Object::Reference(doc.add_object(x)));
        }
        d.set("Annots", Object::Array(list));
    }
    d.remove(b"StructParents");
    doc.set_object(new, d);
    Ok(new)
}

/// Forget removed pages everywhere: bookmarks, links, form fields, old objects.
fn drop_pages(doc: &mut Document, gone: &[ObjectId]) {
    if gone.is_empty() {
        doc.prune_objects();
        return;
    }
    let mut set: BTreeSet<ObjectId> = gone.iter().copied().collect();
    for p in gone {
        if let Ok(d) = doc.get_dictionary(*p)
            && let Some(Object::Array(a)) = get(doc, d, b"Annots")
        {
            set.extend(a.iter().filter_map(|o| o.as_reference().ok()));
        }
    }
    // A destination is an array that starts with the page it points to.
    fn blank(o: &mut Object, gone: &BTreeSet<ObjectId>) {
        match o {
            Object::Array(a) => {
                if a.len() > 1
                    && matches!(&a[0], Object::Reference(r) if gone.contains(r))
                    && matches!(a[1], Object::Name(_))
                {
                    *o = Object::Null;
                } else {
                    a.iter_mut().for_each(|x| blank(x, gone));
                }
            }
            Object::Dictionary(d) => d.iter_mut().for_each(|x| blank(x.1, gone)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|x| blank(x.1, gone)),
            _ => {}
        }
    }
    doc.objects.values_mut().for_each(|o| blank(o, &set));
    remove_references(doc, &set);
    prune_outline(doc);
    prune_fields(doc);
    doc.prune_objects();
}

/// Does this bookmark still lead somewhere?
fn has_target(doc: &Document, d: &Dictionary) -> bool {
    if get(doc, d, b"Dest").is_some() {
        return true;
    }
    match get_dict(doc, d, b"A") {
        Some(a) => get_name(doc, a, b"S") != Some(b"GoTo") || get(doc, a, b"D").is_some(),
        None => false,
    }
}

fn prune_outline(doc: &mut Document) {
    let Some(root) = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"Outlines").ok())
        .and_then(|o| o.as_reference().ok())
    else {
        return;
    };
    fn kids(doc: &Document, id: ObjectId) -> Vec<ObjectId> {
        let mut v = Vec::new();
        let mut cur = doc
            .get_dictionary(id)
            .ok()
            .and_then(|d| d.get(b"First").ok())
            .and_then(|o| o.as_reference().ok());
        while let Some(c) = cur {
            if v.contains(&c) || v.len() > 50_000 {
                break;
            }
            v.push(c);
            cur = doc
                .get_dictionary(c)
                .ok()
                .and_then(|d| d.get(b"Next").ok())
                .and_then(|o| o.as_reference().ok());
        }
        v
    }
    /// Returns how many entries remain below `id`.
    fn clean(doc: &mut Document, id: ObjectId, depth: u32) -> usize {
        if depth > 32 {
            return 0;
        }
        let mut keep = Vec::new();
        let mut n = 0;
        for k in kids(doc, id) {
            let below = clean(doc, k, depth + 1);
            let live = doc.get_dictionary(k).is_ok_and(|d| has_target(doc, d));
            if below > 0 || live {
                keep.push(k);
                n += 1 + below;
            }
        }
        link_siblings(doc, id, &keep);
        n
    }
    if clean(doc, root, 0) == 0
        && let Ok(c) = doc.catalog_mut()
    {
        c.remove(b"Outlines");
    }
}

fn link_siblings(doc: &mut Document, parent: ObjectId, keep: &[ObjectId]) {
    for (i, k) in keep.iter().enumerate() {
        if let Ok(d) = doc.get_dictionary_mut(*k) {
            d.set("Parent", Object::Reference(parent));
            d.remove(b"Prev");
            d.remove(b"Next");
            if i > 0 {
                d.set("Prev", Object::Reference(keep[i - 1]));
            }
            if let Some(n) = keep.get(i + 1) {
                d.set("Next", Object::Reference(*n));
            }
        }
    }
    if let Ok(d) = doc.get_dictionary_mut(parent) {
        match (keep.first(), keep.last()) {
            (Some(a), Some(b)) => {
                d.set("First", Object::Reference(*a));
                d.set("Last", Object::Reference(*b));
                // Shown closed: a negative count of direct children is always valid.
                d.set("Count", -(keep.len() as i64));
            }
            _ => {
                for k in [&b"First"[..], b"Last", b"Count"] {
                    d.remove(k);
                }
            }
        }
    }
}

/// Fields whose every appearance was on a removed page.
fn prune_fields(doc: &mut Document) {
    let Some(form) = doc
        .catalog()
        .ok()
        .and_then(|c| get_dict(doc, c, b"AcroForm"))
        .cloned()
    else {
        return;
    };
    let mut dead = BTreeSet::new();
    fn alive(doc: &Document, id: ObjectId, dead: &mut BTreeSet<ObjectId>, depth: u32) -> bool {
        let Ok(d) = doc.get_dictionary(id) else {
            return false;
        };
        if depth > 32 {
            return true;
        }
        let ok = match get(doc, d, b"Kids") {
            Some(Object::Array(k)) => {
                k.iter()
                    .filter_map(|o| o.as_reference().ok())
                    .filter(|k| alive(doc, *k, dead, depth + 1))
                    .count()
                    > 0
            }
            _ => get_name(doc, d, b"Subtype") == Some(b"Widget"),
        };
        if !ok {
            dead.insert(id);
        }
        ok
    }
    if let Some(Object::Array(f)) = get(doc, &form, b"Fields") {
        for o in f {
            if let Ok(id) = o.as_reference() {
                alive(doc, id, &mut dead, 0);
            }
        }
    }
    remove_references(doc, &dead);
}

/// A new document with only these pages.
pub fn extract(doc: &Document, indices: &[usize]) -> Res<Document> {
    let mut d = doc.clone();
    arrange(
        &mut d,
        &indices
            .iter()
            .map(|i| Slot { from: *i, turn: 0 })
            .collect::<Vec<_>>(),
    )?;
    Ok(d)
}

fn top_fields(doc: &Document) -> Vec<ObjectId> {
    doc.catalog()
        .ok()
        .and_then(|c| get_dict(doc, c, b"AcroForm"))
        .and_then(|a| get(doc, a, b"Fields"))
        .and_then(|o| o.as_array().ok())
        .map(|a| a.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default()
}

/// Insert every page of `src` before position `at`. With a `bookmark`, the new
/// pages get an entry of that name holding the bookmarks they came with.
pub fn insert(
    doc: &mut Document,
    mut src: Document,
    at: usize,
    bookmark: Option<&str>,
) -> Res<usize> {
    let mut order = pages(doc);
    let at = at.min(order.len());
    src.renumber_objects_with(doc.max_id + 1);
    let new = pages(&src);
    if new.is_empty() {
        return Err(AppError::new(
            "empty",
            "That PDF has no pages.",
            "Choose another file.",
        ));
    }
    write_tree(&mut src, &new)?;
    let fields = top_fields(&src);
    let src_form = src
        .catalog()
        .ok()
        .and_then(|c| get_dict(&src, c, b"AcroForm"))
        .cloned();
    let src_outline = src
        .catalog()
        .ok()
        .and_then(|c| c.get(b"Outlines").ok())
        .and_then(|o| o.as_reference().ok());
    let src_dests = src
        .catalog()
        .ok()
        .and_then(|c| get_dict(&src, c, b"Dests"))
        .cloned();

    // Two fields with one name would share a value, so rename the newcomers.
    let taken: BTreeSet<String> = top_fields(doc)
        .iter()
        .filter_map(|f| get_text(doc, doc.get_dictionary(*f).ok()?, b"T"))
        .collect();
    for f in &fields {
        let Some(t) = src
            .get_dictionary(*f)
            .ok()
            .and_then(|d| get_text(&src, d, b"T"))
        else {
            continue;
        };
        if taken.contains(&t) {
            let fresh = (2..)
                .map(|i| format!("{t} {i}"))
                .find(|n| !taken.contains(n))
                .unwrap_or(t);
            src.get_dictionary_mut(*f)?
                .set("T", lopdf::text_string(&fresh));
        }
    }
    doc.max_id = src.max_id.max(doc.max_id);
    let src_root = src
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok());
    doc.objects.extend(src.objects);
    if let Some(r) = src_root {
        doc.objects.remove(&r);
    }
    order.splice(at..at, new.iter().copied());
    write_tree(doc, &order)?;

    if !fields.is_empty() {
        let mut form = doc
            .catalog()?
            .get(b"AcroForm")
            .ok()
            .and_then(|o| as_dict(deref(doc, o)))
            .cloned()
            .or(src_form.clone())
            .unwrap_or_default();
        let mut all: Vec<Object> = top_fields(doc).into_iter().map(Object::Reference).collect();
        all.extend(fields.iter().map(|f| Object::Reference(*f)));
        form.set("Fields", Object::Array(all));
        form.remove(b"XFA");
        if let Some(theirs) = src_form
            .as_ref()
            .and_then(|f| get_dict(doc, f, b"DR"))
            .and_then(|r| get_dict(doc, r, b"Font"))
            .cloned()
        {
            let mut dr = get_dict(doc, &form, b"DR").cloned().unwrap_or_default();
            let mut fonts = get_dict(doc, &dr, b"Font").cloned().unwrap_or_default();
            for (k, v) in &theirs {
                if !fonts.has(k) {
                    fonts.set(k.clone(), v.clone());
                }
            }
            dr.set("Font", Object::Dictionary(fonts));
            form.set("DR", Object::Dictionary(dr));
        }
        doc.catalog_mut()?.set("AcroForm", Object::Dictionary(form));
    }
    if let Some(theirs) = src_dests {
        let mut d = get_dict(doc, doc.catalog()?, b"Dests")
            .cloned()
            .unwrap_or_default();
        for (k, v) in &theirs {
            if !d.has(k) {
                d.set(k.clone(), v.clone());
            }
        }
        doc.catalog_mut()?.set("Dests", Object::Dictionary(d));
    }
    if let Some(title) = bookmark {
        add_bookmark(doc, title, new[0], src_outline)?;
    }
    doc.prune_objects();
    Ok(new.len())
}

pub fn add_bookmark(
    doc: &mut Document,
    title: &str,
    page: ObjectId,
    children_of: Option<ObjectId>,
) -> Res<ObjectId> {
    let root = match doc
        .catalog()?
        .get(b"Outlines")
        .ok()
        .and_then(|o| o.as_reference().ok())
    {
        Some(r) => r,
        None => {
            let mut d = Dictionary::new();
            d.set("Type", name("Outlines"));
            let r = doc.add_object(d);
            doc.catalog_mut()?.set("Outlines", Object::Reference(r));
            r
        }
    };
    let list = |doc: &Document, id: ObjectId| {
        let mut v: Vec<ObjectId> = Vec::new();
        let mut cur = doc
            .get_dictionary(id)
            .ok()
            .and_then(|d| d.get(b"First").ok())
            .and_then(|o| o.as_reference().ok());
        while let Some(c) = cur.filter(|c| !v.contains(c)) {
            v.push(c);
            cur = doc
                .get_dictionary(c)
                .ok()
                .and_then(|d| d.get(b"Next").ok())
                .and_then(|o| o.as_reference().ok());
        }
        v
    };
    let mut d = Dictionary::new();
    d.set("Title", lopdf::text_string(title));
    d.set("Dest", vec![Object::Reference(page), name("Fit")]);
    let id = doc.add_object(d);
    if let Some(c) = children_of {
        let k = list(doc, c);
        link_siblings(doc, id, &k);
    }
    let mut all = list(doc, root);
    all.push(id);
    link_siblings(doc, root, &all);
    if let Ok(d) = doc.get_dictionary_mut(root) {
        d.set("Count", all.len() as i64);
    }
    Ok(id)
}

pub fn insert_blank(doc: &mut Document, at: usize) -> Res<()> {
    let mut order = pages(doc);
    let like = page_id(doc, at.saturating_sub(1).min(order.len().saturating_sub(1)))?;
    let (b, rot) = (page_box(doc, like), page_rotation(doc, like));
    let mut d = Dictionary::new();
    d.set("Type", name("Page"));
    d.set("MediaBox", rect_obj(&b));
    d.set("Rotate", rot);
    d.set("Resources", Object::Dictionary(Dictionary::new()));
    let id = doc.add_object(d);
    order.insert(at.min(order.len()), id);
    write_tree(doc, &order)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "by", rename_all = "camelCase")]
pub enum SplitBy {
    Every {
        pages: usize,
    },
    /// Each inner list becomes one file. Zero-based.
    Ranges {
        ranges: Vec<Vec<usize>>,
    },
    Bookmarks,
}

/// Work out the parts: a suggested name and the pages of each.
pub fn split_plan(
    doc: &Document,
    by: &SplitBy,
    outline: &[(String, usize)],
) -> Res<Vec<(String, Vec<usize>)>> {
    let n = pages(doc).len();
    let parts: Vec<(String, Vec<usize>)> = match by {
        SplitBy::Every { pages } => {
            if *pages == 0 {
                return Err(AppError::new(
                    "split",
                    "Each part needs at least one page.",
                    "Enter 1 or more.",
                ));
            }
            (0..n)
                .step_by(*pages)
                .map(|s| {
                    let e = (s + pages).min(n);
                    (label(s, e), (s..e).collect())
                })
                .collect()
        }
        SplitBy::Ranges { ranges } => {
            if ranges
                .iter()
                .any(|r| r.is_empty() || r.iter().any(|p| *p >= n))
                || ranges.is_empty()
            {
                return Err(AppError::new(
                    "split",
                    format!("One of the ranges is outside this {n}-page document."),
                    "Use ranges such as 1-3, 4, 7-9.",
                ));
            }
            ranges
                .iter()
                .map(|r| (label(r[0], r[r.len() - 1] + 1), r.clone()))
                .collect()
        }
        SplitBy::Bookmarks => {
            let mut starts: BTreeMap<usize, String> = BTreeMap::new();
            for (t, p) in outline {
                if *p < n {
                    starts.entry(*p).or_insert_with(|| t.clone());
                }
            }
            if starts.is_empty() {
                return Err(AppError::new(
                    "split",
                    "This document has no bookmarks to split at.",
                    "Split by page count or ranges instead.",
                ));
            }
            starts.entry(0).or_insert_with(|| "Start".into());
            let v: Vec<(usize, String)> = starts.into_iter().collect();
            (0..v.len())
                .map(|i| {
                    (
                        v[i].1.clone(),
                        (v[i].0..v.get(i + 1).map_or(n, |x| x.0)).collect(),
                    )
                })
                .collect()
        }
    };
    Ok(parts)
}

fn label(s: usize, e: usize) -> String {
    if e - s == 1 {
        format!("page {}", s + 1)
    } else {
        format!("pages {}-{e}", s + 1)
    }
}

/// Parse "1-3, 5, 9-" into zero-based pages, one list per comma-separated part.
pub fn parse_ranges(s: &str, n: usize) -> Res<Vec<Vec<usize>>> {
    let bad = |p: &str| {
        AppError::new(
            "range",
            format!(
                "“{}” is not a page range in this {n}-page document.",
                p.trim()
            ),
            "Use ranges such as 1-3, 5, 8-10.",
        )
    };
    let mut out = Vec::new();
    for part in s.split([',', ';']).filter(|p| !p.trim().is_empty()) {
        let (a, b) = match part.split_once(['-', '–']) {
            Some((a, b)) => (a.trim(), b.trim()),
            None => (part.trim(), part.trim()),
        };
        let a: usize = if a.is_empty() {
            1
        } else {
            a.parse().map_err(|_| bad(part))?
        };
        let b: usize = if b.is_empty() {
            n
        } else {
            b.parse().map_err(|_| bad(part))?
        };
        if a == 0 || b == 0 || a > n || b > n {
            return Err(bad(part));
        }
        out.push(if a <= b {
            (a - 1..b).collect()
        } else {
            (b - 1..a).rev().collect()
        });
    }
    if out.is_empty() { Err(bad(s)) } else { Ok(out) }
}
