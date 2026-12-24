// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Blacken parts of an embedded image at the sample level.
use crate::core::geom::{Matrix, Rect};
use crate::core::pdfutil::{deref, flate, get, get_num, jpeg_data, stream_data};
use lopdf::{Dictionary, Document, Object, Stream};

fn first<'a>(
    doc: &'a Document,
    d: &'a Dictionary,
    long: &[u8],
    short: &[u8],
) -> Option<&'a Object> {
    get(doc, d, long).or_else(|| get(doc, d, short))
}

fn components(doc: &Document, cs: &Object) -> Option<usize> {
    match deref(doc, cs) {
        Object::Name(n) => match n.as_slice() {
            b"DeviceGray" | b"G" | b"CalGray" => Some(1),
            b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(3),
            b"DeviceCMYK" | b"CMYK" => Some(4),
            _ => None,
        },
        Object::Array(a) => match deref(doc, a.first()?).as_name().ok()? {
            b"ICCBased" => get_num(doc, &deref(doc, a.get(1)?).as_stream().ok()?.dict, b"N")
                .map(|n| n as usize),
            b"CalGray" | b"Indexed" | b"I" | b"Separation" => Some(1),
            b"CalRGB" | b"Lab" => Some(3),
            b"DeviceN" => deref(doc, a.get(1)?).as_array().ok().map(|n| n.len()),
            _ => None,
        },
        _ => None,
    }
}

/// Pixel test: is the cell (x, y) of a w-by-h image under one of the regions?
/// Works for any rotation or skew. Cells next to a region count as covered.
struct Cover<'r> {
    m: Matrix,
    regions: &'r [Rect],
    pad: f64,
}

impl Cover<'_> {
    fn new<'r>(ctm: &Matrix, w: usize, h: usize, regions: &'r [Rect]) -> Cover<'r> {
        // Image space: unit square, top row first.
        let m = Matrix([1.0 / w as f64, 0.0, 0.0, -1.0 / h as f64, 0.0, 1.0]).then(ctm);
        let pad = 1.5 * (m.0[0].hypot(m.0[1])).max(m.0[2].hypot(m.0[3]));
        Cover { m, regions, pad }
    }
    fn each(&self, w: usize, h: usize, mut f: impl FnMut(usize, usize)) {
        let Some(inv) = self.m.invert() else { return };
        for r in self.regions {
            let g = r.grow(self.pad);
            let b = inv.quad(g.x0, g.y0, g.x1, g.y1).bbox();
            let (x0, x1) = (
                b.x0.floor().max(0.0) as usize,
                (b.x1.ceil().max(0.0) as usize).min(w),
            );
            let (y0, y1) = (
                b.y0.floor().max(0.0) as usize,
                (b.y1.ceil().max(0.0) as usize).min(h),
            );
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = self.m.apply(x as f64 + 0.5, y as f64 + 0.5);
                    if g.has_point(p.0, p.1) {
                        f(x, y);
                    }
                }
            }
        }
    }
}

fn blank_samples(
    data: &mut [u8],
    w: usize,
    bpc: usize,
    n: usize,
    cover: &Cover,
    h: usize,
    ones: bool,
) {
    let bits = bpc * n;
    let row = (w * bits).div_ceil(8);
    cover.each(w, h, |x, y| {
        let start = y * row * 8 + x * bits;
        if bits.is_multiple_of(8) {
            let s = start / 8;
            if let Some(px) = data.get_mut(s..s + bits / 8) {
                px.fill(if ones { 255 } else { 0 });
                if n == 4 && !ones {
                    px[3 * bpc / 8..].fill(255);
                }
            }
        } else {
            for b in start..start + bits {
                if let Some(v) = data.get_mut(b / 8) {
                    let m = 0x80 >> (b % 8);
                    if ones { *v |= m } else { *v &= !m }
                }
            }
        }
    });
}

pub enum Painted {
    /// The new image, plus a new soft mask if it had one.
    Ok {
        image: Box<Stream>,
        smask: Option<Stream>,
    },
    /// The image cannot be edited in place.
    Unsupported,
}

/// Overwrite the pixels of `img` (drawn with `ctm`) that lie under `regions`.
pub fn blacken(doc: &Document, img: &Stream, ctm: &Matrix, regions: &[Rect]) -> Painted {
    match one(doc, img, ctm, regions, false) {
        Some(mut image) => {
            // Previews and alternative versions would still hold the original picture.
            for k in [&b"Alternates"[..], b"OPI", b"Metadata", b"SMaskInData"] {
                image.dict.remove(k);
            }
            if matches!(get(doc, &image.dict, b"Mask"), Some(Object::Stream(_))) {
                image.dict.remove(b"Mask");
            }
            let smask = match get(doc, &img.dict, b"SMask") {
                Some(Object::Stream(m)) => match one(doc, m, ctm, regions, true) {
                    Some(s) => Some(s),
                    None => return Painted::Unsupported,
                },
                _ => None,
            };
            Painted::Ok {
                image: Box::new(image),
                smask,
            }
        }
        None => Painted::Unsupported,
    }
}

fn one(doc: &Document, img: &Stream, ctm: &Matrix, regions: &[Rect], ones: bool) -> Option<Stream> {
    let d = &img.dict;
    let w = first(doc, d, b"Width", b"W")?
        .as_i64()
        .ok()
        .filter(|v| (1..100_000).contains(v))? as usize;
    let h = first(doc, d, b"Height", b"H")?
        .as_i64()
        .ok()
        .filter(|v| (1..100_000).contains(v))? as usize;
    let cover = Cover::new(ctm, w, h, regions);
    let filters = img.filters().unwrap_or_default();
    let last = filters.last().copied().unwrap_or(b"");
    if last == b"DCTDecode" || last == b"DCT" {
        let dynimg =
            image::load_from_memory_with_format(&jpeg_data(img)?, image::ImageFormat::Jpeg).ok()?;
        if dynimg.width() as usize != w || dynimg.height() as usize != h {
            return None;
        }
        let n = first(doc, d, b"ColorSpace", b"CS").and_then(|c| components(doc, c));
        let mut out = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
        match (n, dynimg.color().channel_count()) {
            (Some(1), 1) => {
                let mut b = dynimg.into_luma8();
                blank_samples(&mut b, w, 8, 1, &cover, h, ones);
                b.write_with_encoder(enc).ok()?;
            }
            (Some(3), 3) => {
                let mut b = dynimg.into_rgb8();
                blank_samples(&mut b, w, 8, 3, &cover, h, ones);
                b.write_with_encoder(enc).ok()?;
            }
            _ => return None,
        }
        let mut dict = d.clone();
        dict.set("Filter", Object::Name(b"DCTDecode".to_vec()));
        dict.remove(b"DecodeParms");
        dict.set("Length", out.len() as i64);
        let mut s = Stream::new(dict, out);
        s.allows_compression = false;
        return Some(s);
    }
    if filters.iter().any(|f| {
        matches!(
            *f,
            b"JPXDecode" | b"JBIG2Decode" | b"CCITTFaxDecode" | b"CCF" | b"Crypt"
        )
    }) {
        return None;
    }
    let mask = matches!(
        first(doc, d, b"ImageMask", b"IM"),
        Some(Object::Boolean(true))
    );
    let (bpc, n) = if mask {
        (1, 1)
    } else {
        (
            first(doc, d, b"BitsPerComponent", b"BPC")?.as_i64().ok()? as usize,
            components(doc, first(doc, d, b"ColorSpace", b"CS")?)?,
        )
    };
    if !matches!(bpc, 1 | 2 | 4 | 8 | 16) || n == 0 || n > 32 {
        return None;
    }
    let mut data = stream_data(img).ok()?;
    let row = (w * bpc * n).div_ceil(8);
    if data.len() < row * h {
        data.resize(row * h, 0);
    }
    blank_samples(&mut data, w, bpc, n, &cover, h, ones);
    let mut dict = d.clone();
    for k in [&b"Filter"[..], b"DecodeParms", b"F", b"DP"] {
        dict.remove(k);
    }
    Some(flate(dict, data))
}
