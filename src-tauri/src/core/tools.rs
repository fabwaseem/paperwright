// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Whole-document tools: compress, protect, watermark, number, convert.
use crate::core::annots::text_ops;
use crate::core::content::{self, num};
use crate::core::geom::{Matrix, Rect};
use crate::core::gstate::State;
use crate::core::pdfutil::*;
use crate::core::redact::{strip_active_content, strip_metadata};
use crate::core::textfont::TextFont;
use crate::error::{AppError, Res};
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{
    Dictionary, Document, EncryptionState, EncryptionVersion, Object, ObjectId, Permissions, Stream,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

fn n(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compress {
    /// Pictures finer than this are scaled down.
    pub dpi: f64,
    pub quality: u8,
    #[serde(default)]
    pub strip: bool,
}

/// The largest size, in points, at which each image is shown.
fn shown_sizes(doc: &Document) -> HashMap<ObjectId, (f64, f64)> {
    fn walk<'a>(
        doc: &'a Document,
        src: &[u8],
        res: &'a Dictionary,
        ctm: Matrix,
        depth: u32,
        out: &mut HashMap<ObjectId, (f64, f64)>,
    ) {
        let mut st = State::new(doc, res, ctm);
        for op in content::parse(src) {
            if op.name != b"Do" {
                if matches!(op.name.as_slice(), b"q" | b"Q" | b"cm") {
                    st.apply(&op);
                }
                continue;
            }
            let Some(raw) = op
                .args
                .first()
                .and_then(|o| o.as_name().ok())
                .and_then(|k| get_dict(doc, res, b"XObject")?.get(k).ok())
            else {
                continue;
            };
            let Object::Stream(x) = deref(doc, raw) else {
                continue;
            };
            let m = st.g.ctm;
            if get_name(doc, &x.dict, b"Subtype") == Some(b"Image") {
                if let Ok(id) = raw.as_reference() {
                    let (w, h) = (m.0[0].hypot(m.0[1]), m.0[2].hypot(m.0[3]));
                    let e = out.entry(id).or_insert((0.0, 0.0));
                    *e = (e.0.max(w), e.1.max(h));
                }
            } else if depth < 12
                && let Ok(b) = stream_data(x)
            {
                walk(
                    doc,
                    &b,
                    get_dict(doc, &x.dict, b"Resources").unwrap_or(res),
                    get_matrix(doc, &x.dict, b"Matrix").then(&m),
                    depth + 1,
                    out,
                );
            }
        }
    }
    let mut out = HashMap::new();
    for p in pages(doc) {
        let res = page_resources(doc, p);
        if let Ok(c) = page_content(doc, p) {
            walk(doc, &c, &res, Matrix::ID, 0, &mut out);
        }
    }
    out
}

/// A smaller version of an image, or `None` when it should stay as it is.
fn shrink(doc: &Document, s: &Stream, shown: (f64, f64), o: &Compress) -> Option<Stream> {
    let d = &s.dict;
    if matches!(get(doc, d, b"ImageMask"), Some(Object::Boolean(true)))
        || d.has(b"Mask")
        || d.has(b"Decode")
    {
        return None;
    }
    let (w, h) = (
        get_num(doc, d, b"Width")? as u32,
        get_num(doc, d, b"Height")? as u32,
    );
    if w < 32 || h < 32 {
        return None;
    }
    let comps = match get(doc, d, b"ColorSpace")? {
        Object::Name(x) if x == b"DeviceRGB" => 3,
        Object::Name(x) if x == b"DeviceGray" => 1,
        Object::Array(a) if a.first().and_then(|x| x.as_name().ok()) == Some(b"ICCBased") => {
            get_num(doc, &deref(doc, a.get(1)?).as_stream().ok()?.dict, b"N")? as u32
        }
        _ => return None,
    };
    let f = s.filters().unwrap_or_default();
    let img = if let Some(j) = jpeg_data(s) {
        image::load_from_memory_with_format(&j, image::ImageFormat::Jpeg).ok()?
    } else {
        if get_num(doc, d, b"BitsPerComponent")? != 8.0
            || f.iter().any(|x| {
                matches!(
                    *x,
                    b"JPXDecode" | b"JBIG2Decode" | b"CCITTFaxDecode" | b"DCTDecode"
                )
            })
        {
            return None;
        }
        let raw = stream_data(s).ok()?;
        match comps {
            3 => image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(
                w,
                h,
                raw.get(..(w * h * 3) as usize)?.to_vec(),
            )?),
            1 => image::DynamicImage::ImageLuma8(image::GrayImage::from_raw(
                w,
                h,
                raw.get(..(w * h) as usize)?.to_vec(),
            )?),
            _ => return None,
        }
    };
    if u32::from(img.color().channel_count()) != comps {
        return None;
    }
    let dpi = (f64::from(w) / shown.0.max(1.0)).min(f64::from(h) / shown.1.max(1.0)) * 72.0;
    let img = if dpi > o.dpi * 1.15 {
        let k = o.dpi / dpi;
        img.resize_exact(
            ((f64::from(w) * k).round() as u32).max(1),
            ((f64::from(h) * k).round() as u32).max(1),
            image::imageops::FilterType::CatmullRom,
        )
    } else {
        img
    };
    let mut jpg = Vec::new();
    let enc =
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, o.quality.clamp(10, 100));
    if comps == 1 {
        img.to_luma8().write_with_encoder(enc)
    } else {
        img.to_rgb8().write_with_encoder(enc)
    }
    .ok()?;
    if jpg.len() * 100 > s.content.len() * 95 {
        return None;
    }
    let mut nd = d.clone();
    nd.remove(b"DecodeParms");
    nd.set("Filter", n("DCTDecode"));
    nd.set("BitsPerComponent", 8);
    nd.set("Width", i64::from(img.width()));
    nd.set("Height", i64::from(img.height()));
    let mut out = Stream::new(nd, jpg);
    out.allows_compression = false;
    Some(out)
}

/// Returns how many pictures were made smaller.
pub fn compress(doc: &mut Document, o: &Compress, stop: &dyn Fn() -> bool) -> Res<usize> {
    if o.strip {
        strip_metadata(doc);
    }
    doc.prune_objects();
    let mut count = 0;
    for (id, shown) in shown_sizes(doc) {
        if stop() {
            return Err(AppError::cancelled());
        }
        let new = doc
            .get_object(id)
            .ok()
            .and_then(|x| x.as_stream().ok())
            .and_then(|s| shrink(doc, s, shown, o));
        if let Some(s) = new {
            doc.set_object(id, s);
            count += 1;
        }
    }
    dedupe(doc);
    for ob in doc.objects.values_mut() {
        if let Object::Stream(s) = ob
            && !s.is_compressed()
            && s.content.len() > 64
        {
            let _ = s.compress();
        }
    }
    Ok(count)
}

/// Merge identical streams, such as a logo stored once per page.
fn dedupe(doc: &mut Document) {
    use std::hash::{Hash, Hasher};
    let mut seen: HashMap<(usize, u64), Vec<ObjectId>> = HashMap::new();
    let mut map: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    for (id, o) in &doc.objects {
        let Object::Stream(s) = o else { continue };
        let mut h = std::collections::hash_map::DefaultHasher::new();
        s.content.hash(&mut h);
        let v = seen.entry((s.content.len(), h.finish())).or_default();
        let twin = v.iter().find(|t| matches!(doc.objects.get(t), Some(Object::Stream(x)) if x.dict == s.dict && x.content == s.content));
        match twin {
            Some(t) => {
                map.insert(*id, *t);
            }
            None => v.push(*id),
        }
    }
    if map.is_empty() {
        return;
    }
    fn swap(o: &mut Object, m: &BTreeMap<ObjectId, ObjectId>) {
        match o {
            Object::Reference(r) => {
                if let Some(t) = m.get(r) {
                    *r = *t;
                }
            }
            Object::Array(a) => a.iter_mut().for_each(|x| swap(x, m)),
            Object::Dictionary(d) => d.iter_mut().for_each(|x| swap(x.1, m)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|x| swap(x.1, m)),
            _ => {}
        }
    }
    doc.objects.values_mut().for_each(|o| swap(o, &map));
    doc.prune_objects();
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Protect {
    /// Needed to open the file. Empty: anyone can open it.
    pub open_password: String,
    /// Needed to lift the limits below. Empty: a random one is used.
    pub owner_password: String,
    pub allow_print: bool,
    pub allow_copy: bool,
    pub allow_edit: bool,
    pub allow_annotate: bool,
    /// Printing only at low quality, as some authors ask.
    pub coarse_print: bool,
}

/// Encrypt with AES-256 (PDF 2.0, revision 6). Call last, just before saving.
pub fn protect(doc: &mut Document, p: &Protect) -> Res<()> {
    if p.open_password.is_empty()
        && p.owner_password.is_empty()
        && p.allow_print
        && !p.coarse_print
        && p.allow_copy
        && p.allow_edit
        && p.allow_annotate
    {
        return Err(AppError::new(
            "password",
            "Nothing to protect yet.",
            "Enter a password, or switch off one of the permissions.",
        ));
    }
    let mut key = [0u8; 32];
    rand::fill(&mut key[..]);
    let owner = if p.owner_password.is_empty() {
        let mut r = [0u8; 24];
        rand::fill(&mut r[..]);
        r.iter().map(|b| format!("{b:02x}")).collect()
    } else {
        p.owner_password.clone()
    };
    let mut perms = Permissions::COPYABLE_FOR_ACCESSIBILITY;
    if p.allow_print {
        perms |= Permissions::PRINTABLE;
        if !p.coarse_print {
            perms |= Permissions::PRINTABLE_IN_HIGH_QUALITY;
        }
    }
    if p.allow_copy {
        perms |= Permissions::COPYABLE;
    }
    if p.allow_edit {
        perms |= Permissions::MODIFIABLE | Permissions::ASSEMBLABLE;
    }
    if p.allow_annotate || p.allow_edit {
        perms |= Permissions::ANNOTABLE | Permissions::FILLABLE;
    }
    if !doc.trailer.has(b"ID") {
        let mut id = [0u8; 16];
        rand::fill(&mut id[..]);
        let s = Object::String(id.to_vec(), lopdf::StringFormat::Hexadecimal);
        doc.trailer.set("ID", vec![s.clone(), s]);
    }
    let f: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), f)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: &owner,
        user_password: &p.open_password,
        permissions: perms,
    })?;
    doc.version = "2.0".into();
    doc.encrypt(&state)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watermark {
    pub text: String,
    pub size: f64,
    pub angle: f64,
    pub opacity: f64,
    pub color: [f64; 3],
    pub behind: bool,
    /// Zero-based; empty means every page.
    #[serde(default)]
    pub pages: Vec<usize>,
}

fn chosen(doc: &Document, list: &[usize]) -> Vec<(usize, ObjectId)> {
    let set: BTreeSet<usize> = list.iter().copied().collect();
    pages(doc)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| set.is_empty() || set.contains(i))
        .collect()
}

/// Map a point given as the reader sees the page to page space.
pub fn view_matrix(b: &Rect, rot: i64) -> (Matrix, f64, f64) {
    match rot {
        90 => (Matrix([0.0, 1.0, -1.0, 0.0, b.x1, b.y0]), b.h(), b.w()),
        180 => (Matrix([-1.0, 0.0, 0.0, -1.0, b.x1, b.y1]), b.w(), b.h()),
        270 => (Matrix([0.0, -1.0, 1.0, 0.0, b.x0, b.y1]), b.h(), b.w()),
        _ => (Matrix::translate(b.x0, b.y0), b.w(), b.h()),
    }
}

fn cm(m: &Matrix) -> String {
    let mut v = Vec::new();
    for x in m.0 {
        content::write_num(&mut v, x);
        v.push(b' ');
    }
    v.extend(b"cm\n");
    String::from_utf8(v).unwrap_or_default()
}

pub fn watermark(doc: &mut Document, w: &Watermark) -> Res<()> {
    if w.text.trim().is_empty() {
        return Err(AppError::new(
            "watermark",
            "The watermark has no text.",
            "Type the words to show.",
        ));
    }
    let f = TextFont::add(doc, &w.text, true)?;
    let mut gs = Dictionary::new();
    gs.set("ca", w.opacity.clamp(0.02, 1.0));
    let gs = doc.add_object(gs);
    for (_, p) in chosen(doc, &w.pages) {
        let (vm, pw, ph) = view_matrix(&page_box(doc, p), page_rotation(doc, p));
        let tw = f.width(&w.text);
        let a = w.angle.to_radians();
        // Keep the whole phrase on the page.
        let room = ((pw * 0.94) / (tw * a.cos().abs() + 0.7 * a.sin().abs()).max(0.01))
            .min((ph * 0.94) / (tw * a.sin().abs() + 0.7 * a.cos().abs()).max(0.01));
        let size = w.size.clamp(4.0, 600.0).min(room);
        let r = Matrix([a.cos(), a.sin(), -a.sin(), a.cos(), pw / 2.0, ph / 2.0]).then(&vm);
        let fname = add_resource(doc, p, "Font", "PwF", Object::Reference(f.id))?;
        let gname = add_resource(doc, p, "ExtGState", "PwG", Object::Reference(gs))?;
        let hex: String = f
            .encode(&w.text)
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        let c = w.color.map(|v| v.clamp(0.0, 1.0));
        let ops = format!(
            "/Artifact <</Type /Pagination /Subtype /Watermark>> BDC\n{}/{gname} gs {:.4} {:.4} {:.4} rg BT /{fname} {size:.2} Tf {:.2} {:.2} Td <{hex}> Tj ET\nEMC",
            cm(&r),
            c[0],
            c[1],
            c[2],
            -tw * size / 2.0,
            -size * 0.35
        );
        overlay(doc, p, ops.as_bytes(), w.behind)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Numbering {
    /// `{n}` is the page number, `{total}` the count.
    pub format: String,
    /// left, center or right.
    pub align: String,
    pub top: bool,
    pub size: f64,
    pub margin: f64,
    pub start: i64,
    #[serde(default)]
    pub skip_first: bool,
    #[serde(default)]
    pub pages: Vec<usize>,
}

pub fn number_pages(doc: &mut Document, o: &Numbering) -> Res<()> {
    if !o.format.contains("{n}") {
        return Err(AppError::new(
            "numbers",
            "The page number pattern needs {n}.",
            "For example: Page {n} of {total}.",
        ));
    }
    let list: Vec<(usize, ObjectId)> = chosen(doc, &o.pages)
        .into_iter()
        .skip(usize::from(o.skip_first))
        .collect();
    let total = list.len() as i64 + o.start - 1;
    let text = |i: usize| {
        o.format
            .replace("{n}", &(o.start + i as i64).to_string())
            .replace("{total}", &total.to_string())
    };
    let f = TextFont::add(doc, &format!("{}0123456789-", o.format), false)?;
    for (i, (_, p)) in list.into_iter().enumerate() {
        let t = text(i);
        let (vm, pw, ph) = view_matrix(&page_box(doc, p), page_rotation(doc, p));
        let size = o.size.clamp(5.0, 72.0);
        let tw = f.width(&t) * size;
        let x = match o.align.as_str() {
            "left" => o.margin,
            "right" => pw - o.margin - tw,
            _ => (pw - tw) / 2.0,
        };
        let top = if o.top {
            ph - o.margin
        } else {
            o.margin + size
        };
        let fname = add_resource(doc, p, "Font", "PwF", Object::Reference(f.id))?;
        let ops = format!(
            "/Artifact <</Type /Pagination>> BDC\n{}0 g\n{}EMC",
            cm(&vm),
            text_ops(&f, &fname, &[t], size, x, top, size)
        );
        overlay(doc, p, ops.as_bytes(), false)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageFit {
    /// The page takes the picture's own size.
    Image,
    A4,
    Letter,
}

/// One page per picture. JPEG data is stored as it is, without losing quality.
pub fn images_to_pdf(files: &[(String, Vec<u8>)], fit: PageFit) -> Res<Document> {
    let mut doc = Document::with_version("1.7");
    let root = doc.new_object_id();
    let mut kids = Vec::new();
    for (name, bytes) in files {
        let fmt = image::guess_format(bytes).ok();
        let bad = || {
            AppError::new(
                "image",
                format!("“{name}” could not be read as a picture."),
                "Use PNG, JPEG, WebP, BMP or TIFF files.",
            )
        };
        let mut rd = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| bad())?;
        rd.no_limits();
        use image::ImageDecoder;
        let mut dec = rd.into_decoder().map_err(|_| bad())?;
        let orient = dec
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut img = image::DynamicImage::from_decoder(dec).map_err(|_| bad())?;
        img.apply_orientation(orient);
        let (w, h) = (img.width(), img.height());
        let mut d = Dictionary::new();
        d.set("Type", n("XObject"));
        d.set("Subtype", n("Image"));
        d.set("Width", i64::from(w));
        d.set("Height", i64::from(h));
        d.set("BitsPerComponent", 8);
        let ch = img.color().channel_count();
        let s = if fmt == Some(image::ImageFormat::Jpeg)
            && orient == image::metadata::Orientation::NoTransforms
            && (ch == 1 || ch == 3)
        {
            d.set(
                "ColorSpace",
                n(if ch == 1 { "DeviceGray" } else { "DeviceRGB" }),
            );
            d.set("Filter", n("DCTDecode"));
            let mut s = Stream::new(d, bytes.clone());
            s.allows_compression = false;
            s
        } else {
            if img.color().has_alpha() {
                let a = img.to_rgba8();
                if a.pixels().any(|p| p.0[3] < 255) {
                    let mut m = d.clone();
                    m.set("ColorSpace", n("DeviceGray"));
                    let id = doc.add_object(flate(m, a.pixels().map(|p| p.0[3]).collect()));
                    d.set("SMask", Object::Reference(id));
                }
            }
            if ch <= 2 {
                d.set("ColorSpace", n("DeviceGray"));
                flate(d, img.to_luma8().into_raw())
            } else {
                d.set("ColorSpace", n("DeviceRGB"));
                flate(d, img.to_rgb8().into_raw())
            }
        };
        let im = doc.add_object(s);
        let (iw, ih) = (f64::from(w), f64::from(h));
        let (pw, ph, pad) = match fit {
            // 150 dpi gives photographs and scans a sensible paper size.
            PageFit::Image => (iw * 72.0 / 150.0, ih * 72.0 / 150.0, 0.0),
            PageFit::A4 => {
                if iw > ih {
                    (841.89, 595.28, 28.0)
                } else {
                    (595.28, 841.89, 28.0)
                }
            }
            PageFit::Letter => {
                if iw > ih {
                    (792.0, 612.0, 28.0)
                } else {
                    (612.0, 792.0, 28.0)
                }
            }
        };
        let k = ((pw - 2.0 * pad) / iw).min((ph - 2.0 * pad) / ih);
        let (dw, dh) = (iw * k, ih * k);
        let c = format!(
            "q {dw:.3} 0 0 {dh:.3} {:.3} {:.3} cm /Im Do Q\n",
            (pw - dw) / 2.0,
            (ph - dh) / 2.0
        );
        let c = doc.add_object(Stream::new(Dictionary::new(), c.into_bytes()));
        let mut x = Dictionary::new();
        x.set("Im", Object::Reference(im));
        let mut res = Dictionary::new();
        res.set("XObject", Object::Dictionary(x));
        let mut p = Dictionary::new();
        p.set("Type", n("Page"));
        p.set("Parent", Object::Reference(root));
        p.set("MediaBox", rect_obj(&Rect::new(0.0, 0.0, pw, ph)));
        p.set("Resources", Object::Dictionary(res));
        p.set("Contents", Object::Reference(c));
        kids.push(Object::Reference(doc.add_object(p)));
    }
    if kids.is_empty() {
        return Err(AppError::new(
            "image",
            "No pictures were chosen.",
            "Add at least one.",
        ));
    }
    let mut r = Dictionary::new();
    r.set("Type", n("Pages"));
    r.set("Count", kids.len() as i64);
    r.set("Kids", Object::Array(kids));
    doc.set_object(root, r);
    let mut c = Dictionary::new();
    c.set("Type", n("Catalog"));
    c.set("Pages", Object::Reference(root));
    let c = doc.add_object(c);
    doc.trailer.set("Root", Object::Reference(c));
    Ok(doc)
}

/// Remove document properties, attachments and scripts.
pub fn sanitize(doc: &mut Document) {
    strip_metadata(doc);
    strip_active_content(doc);
    doc.prune_objects();
}

/// A recognised word and where it sits, in page space as the reader sees it:
/// points from the lower left corner.
#[derive(Debug, Clone)]
pub struct Word {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Put invisible, selectable text over a scanned page.
pub fn add_text_layer(doc: &mut Document, page_index: usize, words: &[Word]) -> Res<()> {
    if words.is_empty() {
        return Ok(());
    }
    let p = page_id(doc, page_index)?;
    // Characters our font lacks are left out rather than failing the page.
    let all: String = words.iter().map(|w| w.text.as_str()).collect();
    let f = match TextFont::add(doc, &all, false) {
        Ok(f) => f,
        Err(_) => TextFont::add(
            doc,
            &all.chars()
                .filter(|c| crate::core::textfont::winansi(*c).is_some())
                .collect::<String>(),
            false,
        )?,
    };
    let fname = add_resource(doc, p, "Font", "PwF", Object::Reference(f.id))?;
    let (vm, ..) = view_matrix(&page_box(doc, p), page_rotation(doc, p));
    let mut ops = cm(&vm);
    ops.push_str("BT 3 Tr\n");
    for w in words {
        let b = f.encode(&w.text);
        let tw = f.width(&w.text);
        if b.is_empty() || tw <= 0.0 || w.h <= 0.0 {
            continue;
        }
        let size = w.h * 1.05;
        let hex: String = b.iter().map(|b| format!("{b:02X}")).collect();
        ops.push_str(&format!(
            "/{fname} {size:.2} Tf {:.2} Tz 1 0 0 1 {:.2} {:.2} Tm <{hex}> Tj\n",
            w.w / (tw * size) * 100.0,
            w.x,
            w.y + w.h * 0.12
        ));
    }
    ops.push_str("ET");
    overlay(doc, p, ops.as_bytes(), false)
}

/// Does the page already carry readable text?
pub fn has_text(doc: &Document, page: ObjectId) -> bool {
    crate::core::redact::raw_text(doc, page)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .count()
        > 12
}

/// "D:20261224043040+05'00'" as "2026-12-24 04:30".
fn plain_date(s: &str) -> String {
    let d: String = s
        .trim_start_matches("D:")
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    match d.len() {
        n if n >= 12 => format!(
            "{}-{}-{} {}:{}",
            &d[..4],
            &d[4..6],
            &d[6..8],
            &d[8..10],
            &d[10..12]
        ),
        n if n >= 8 => format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..8]),
        _ => s.into(),
    }
}

pub fn info(doc: &Document) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    if let Some(d) = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| as_dict(deref(doc, o)))
    {
        for (k, v) in d {
            let v = deref(doc, v);
            let t = lopdf::decode_text_string(v)
                .ok()
                .or_else(|| num(v).map(|x| x.to_string()));
            if let Some(t) = t {
                let name = match k.as_slice() {
                    b"CreationDate" => "Created",
                    b"ModDate" => "Changed",
                    b"Creator" => "Made in",
                    b"Producer" => "PDF written by",
                    _ => "",
                };
                let t = if k.ends_with(b"Date") {
                    plain_date(&t)
                } else {
                    t
                };
                m.insert(
                    if name.is_empty() {
                        String::from_utf8_lossy(k).into_owned()
                    } else {
                        name.into()
                    },
                    t,
                );
            }
        }
    }
    m
}
