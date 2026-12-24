// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! What a file carries that its pages do not show. Read only: nothing here changes a document.
use crate::core::pdfutil::*;
use lopdf::{Document, Object, ObjectId, Stream};

/// Copies of the file as it was before later changes were added at the end.
/// PDF programs may save by appending, and then every earlier state stays readable.
pub fn earlier_versions(bytes: &[u8]) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut at = 0;
    while let Some(i) = find(&bytes[at..], b"startxref") {
        let from = at + i + 9;
        let tail = &bytes[from..bytes.len().min(from + 40)];
        let digits: String = tail
            .iter()
            .map(|b| *b as char)
            .skip_while(|c| c.is_whitespace())
            .take_while(char::is_ascii_digit)
            .collect();
        // A file arranged for the web starts with a pointer to nowhere. That is not a version.
        if digits.parse::<u64>().is_ok_and(|n| n > 0)
            && let Some(e) = find(tail, b"%%EOF")
        {
            ends.push(from + e + 5);
        }
        at = from;
    }
    ends.pop();
    ends
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let first = *needle.first()?;
    let mut at = 0;
    while let Some(i) = hay.get(at..)?.iter().position(|b| *b == first) {
        if hay[at + i..].starts_with(needle) {
            return Some(at + i);
        }
        at += i + 1;
    }
    None
}

/// Names of attached files, and how many scripts there are.
pub fn passengers(doc: &Document) -> (Vec<String>, usize) {
    /// A file entry is often written right inside the name tree, so look into everything.
    fn walk(doc: &Document, o: &Object, depth: u32, files: &mut Vec<String>, scripts: &mut usize) {
        let d = match o {
            Object::Array(a) if depth < 24 => {
                return a
                    .iter()
                    .for_each(|x| walk(doc, x, depth + 1, files, scripts));
            }
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => return,
        };
        if get_dict(doc, d, b"EF").is_some() {
            files.push(
                get_text(doc, d, b"UF")
                    .or_else(|| get_text(doc, d, b"F"))
                    .unwrap_or_else(|| "Unnamed file".into()),
            );
        }
        *scripts += usize::from(get_name(doc, d, b"S") == Some(b"JavaScript"));
        if depth < 24 {
            d.iter()
                .for_each(|(_, x)| walk(doc, x, depth + 1, files, scripts));
        }
    }
    let mut files = Vec::new();
    let mut scripts = 0;
    for o in doc.objects.values() {
        walk(doc, o, 0, &mut files, &mut scripts);
    }
    (files, scripts)
}

/// A comment on a page, with every word it stores, author included.
pub struct Note {
    pub id: ObjectId,
    pub text: String,
    /// The file says not to show it.
    pub hidden: bool,
}

pub fn notes(doc: &Document, page: ObjectId) -> Vec<Note> {
    let Some(Object::Array(a)) = doc
        .get_dictionary(page)
        .ok()
        .and_then(|d| get(doc, d, b"Annots"))
    else {
        return vec![];
    };
    a.iter()
        .filter_map(|o| {
            let (id, d) = (o.as_reference().ok()?, as_dict(deref(doc, o))?);
            if matches!(
                get_name(doc, d, b"Subtype"),
                None | Some(b"Widget" | b"Link" | b"Popup")
            ) {
                return None;
            }
            let text = [&b"T"[..], b"Subj", b"Contents", b"RC"]
                .iter()
                .filter_map(|k| get_text(doc, d, k))
                .collect::<Vec<_>>()
                .join(" ");
            Some(Note {
                id,
                text,
                hidden: get_num(doc, d, b"F").unwrap_or(0.0) as i64 & 0b10_0010 != 0,
            })
        })
        .collect()
}

/// Layers that are switched off when the file opens.
pub fn layers_off(doc: &Document) -> usize {
    doc.catalog()
        .ok()
        .and_then(|c| get_dict(doc, c, b"OCProperties"))
        .and_then(|p| get_dict(doc, p, b"D"))
        .and_then(|d| get(doc, d, b"OFF"))
        .and_then(|o| o.as_array().ok())
        .map_or(0, Vec::len)
}

pub fn has_xmp(doc: &Document) -> bool {
    doc.catalog().is_ok_and(|c| c.has(b"Metadata"))
}

fn is_jpeg(s: &Stream) -> bool {
    s.content.starts_with(&[0xff, 0xd8])
}

/// The segments of a JPEG before its picture data: marker, start, end.
fn segments(b: &[u8]) -> Vec<(u8, usize, usize)> {
    let mut v = Vec::new();
    let mut at = 2;
    while at + 4 <= b.len() && b[at] == 0xff {
        let m = b[at + 1];
        if m == 0xda {
            break;
        }
        let end = at + 2 + usize::from(u16::from_be_bytes([b[at + 2], b[at + 3]]));
        if end > b.len() || end < at + 4 {
            break;
        }
        v.push((m, at, end));
        at = end;
    }
    v
}

/// Does this Exif block say where the photo was taken?
fn has_place(exif: &[u8]) -> bool {
    let Some(t) = exif.strip_prefix(b"Exif\0\0") else {
        return false;
    };
    let little = t.starts_with(b"II");
    let two = |i: usize| {
        t.get(i..i + 2).map(|b| {
            if little {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        })
    };
    let Some(start) = t.get(4..8).map(|b| {
        if little {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        }
    }) else {
        return false;
    };
    let start = start as usize;
    let n = usize::from(two(start).unwrap_or(0));
    (0..n).any(|i| two(start + 2 + i * 12) == Some(0x8825))
}

/// Photos that still hold camera details, and how many of those hold a location.
pub fn photo_details(doc: &Document) -> (usize, usize) {
    let (mut any, mut place) = (0, 0);
    for o in doc.objects.values() {
        let Object::Stream(s) = o else { continue };
        if !is_jpeg(s) {
            continue;
        }
        let exif: Vec<_> = segments(&s.content)
            .into_iter()
            .filter(|x| x.0 == 0xe1)
            .collect();
        any += usize::from(!exif.is_empty());
        place += usize::from(
            exif.iter()
                .any(|(_, a, b)| has_place(&s.content[a + 4..*b])),
        );
    }
    (any, place)
}

/// Take camera details, captions and thumbnails out of photos. The picture itself is not touched.
pub fn strip_photo_details(doc: &mut Document) -> usize {
    let mut n = 0;
    for o in doc.objects.values_mut() {
        let Object::Stream(s) = o else { continue };
        if !is_jpeg(s) {
            continue;
        }
        // Exif and XMP, Photoshop captions, and free comments.
        let gone: Vec<_> = segments(&s.content)
            .into_iter()
            .filter(|x| matches!(x.0, 0xe1 | 0xed | 0xfe))
            .collect();
        if gone.is_empty() {
            continue;
        }
        let mut out = Vec::with_capacity(s.content.len());
        let mut at = 0;
        for (_, a, b) in gone {
            out.extend(&s.content[at..a]);
            at = b;
        }
        out.extend(&s.content[at..]);
        s.set_content(out);
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_counted() {
        let one = b"%PDF-1.7\nabc\nstartxref\n120\n%%EOF\n".to_vec();
        assert!(earlier_versions(&one).is_empty());
        let two = [one.clone(), b"more\nstartxref\r\n300\r\n%%EOF".to_vec()].concat();
        assert_eq!(earlier_versions(&two), [one.len() - 1]);
        let web = [b"%PDF-1.7\nstartxref\n0\n%%EOF\n".to_vec(), one].concat();
        assert!(earlier_versions(&web).is_empty());
    }

    #[test]
    fn photo_details_go_and_the_picture_stays() {
        let mut jpg = Vec::new();
        image::RgbImage::from_fn(16, 16, |x, y| image::Rgb([x as u8 * 9, y as u8 * 9, 40]))
            .write_with_encoder(image::codecs::jpeg::JpegEncoder::new(&mut jpg))
            .unwrap();
        // One directory entry: the pointer to the location block.
        let exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x25\x88\x04\0\x01\0\0\0\x1a\0\0\0\0\0\0\0";
        let mut tagged = jpg[..2].to_vec();
        tagged.extend([0xff, 0xe1]);
        tagged.extend((exif.len() as u16 + 2).to_be_bytes());
        tagged.extend(exif);
        tagged.extend(&jpg[2..]);
        let mut d = Document::new();
        let id = d.add_object(Stream::new(lopdf::Dictionary::new(), tagged));
        assert_eq!(photo_details(&d), (1, 1));
        assert_eq!(strip_photo_details(&mut d), 1);
        assert_eq!(photo_details(&d), (0, 0));
        assert_eq!(d.get_object(id).unwrap().as_stream().unwrap().content, jpg);
    }
}
