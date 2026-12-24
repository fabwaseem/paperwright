// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Redaction is only as good as what is left in the saved file, so every check
//! here works on bytes that were written out and read back.
use lopdf::{Document, Object};
use paperwright_lib::core::geom::Rect;
use paperwright_lib::core::pdfutil as pu;
use paperwright_lib::core::redact::{self, Region};

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// Everything in the file, decoded: streams inflated, strings unescaped.
fn all_bytes(doc: &Document) -> Vec<u8> {
    fn walk(o: &Object, out: &mut Vec<u8>) {
        match o {
            Object::String(s, _) => {
                out.extend(s);
                if s.starts_with(&[0xfe, 0xff]) {
                    out.extend(s[2..].iter().filter(|b| **b != 0));
                }
                out.push(b'\n');
            }
            Object::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Object::Dictionary(d) => d.iter().for_each(|x| walk(x.1, out)),
            Object::Stream(s) => {
                s.dict.iter().for_each(|x| walk(x.1, out));
                out.extend(pu::stream_data(s).unwrap_or_else(|_| s.content.clone()));
                out.push(b'\n');
            }
            _ => {}
        }
    }
    let mut out = vec![];
    doc.objects.values().for_each(|o| walk(o, &mut out));
    doc.trailer.iter().for_each(|x| walk(x.1, &mut out));
    out
}

fn has(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

fn text(doc: &Document, page: usize) -> String {
    redact::raw_text(doc, pu::pages(doc)[page])
}

fn run(name: &str, regions: &[(usize, Rect)]) -> (Document, redact::Report, Vec<Region>) {
    let mut doc = pu::load(&fixture(name), None).unwrap();
    let regions: Vec<Region> = regions
        .iter()
        .map(|(p, r)| Region { page: *p, rect: *r })
        .collect();
    let white = |_: usize| {
        Ok(image::RgbImage::from_pixel(
            850,
            1100,
            image::Rgb([255, 255, 255]),
        ))
    };
    let rep = redact::redact(&mut doc, &regions, Some(&white)).unwrap();
    let bytes = pu::save(&mut doc).unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.fixtures/out");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(
        out.join(format!(
            "redacted-{}-{name}",
            std::thread::current().name().unwrap_or("")
        )),
        &bytes,
    )
    .unwrap();
    let back = pu::load(&bytes, None).unwrap();
    assert_eq!(redact::leftovers(&back, &regions).unwrap(), 0);
    (back, rep, regions)
}

fn r(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
    Rect::new(x0, y0, x1, y1)
}

#[test]
fn removes_text_of_every_kind() {
    let before = pu::load(&fixture("tricky.pdf"), None).unwrap();
    let t0 = text(&before, 0);
    let secrets = [
        "Marta Quillfeather",
        "ZX-99-4471",
        "SECRET-77",
        "HUSH-1",
        "HUSH-2",
        "INVISIBLE-55",
        "ROTATED-31",
        "FORMTEXT-64",
    ];
    for s in secrets {
        assert!(t0.contains(s), "fixture should contain {s}: {t0}");
    }
    let (doc, rep, _) = run(
        "tricky.pdf",
        &[
            (0, r(116.5, 756.0, 211.5, 772.0)), // name in a plain line
            (0, r(119.0, 696.0, 183.6, 713.0)), // embedded subset font
            (0, r(114.0, 666.0, 176.0, 682.0)), // kerned array
            (0, r(70.0, 608.0, 112.0, 638.0)),  // ' and " operators
            (0, r(70.0, 586.0, 160.0, 602.0)),  // invisible layer
            (0, r(395.0, 555.0, 480.0, 625.0)), // rotated
            (0, r(70.0, 516.0, 190.0, 532.0)),  // first use of a shared form
        ],
    );
    let t = text(&doc, 0);
    for s in &secrets[..7] {
        assert!(!t.contains(s), "{s} survived: {t}");
    }
    assert!(t.contains("Tenant: "));
    assert!(t.contains(", Flat 4"), "{t}");
    assert!(t.contains("This line stays exactly as it is."));
    assert!(t.contains(" is overdue"));
    assert!(t.contains(" tail"));
    assert_eq!(
        t.matches("FORMTEXT-64").count(),
        1,
        "the second use of the form stays"
    );
    assert!(rep.flattened.is_empty(), "{:?}", rep.flattened);
    assert!(rep.glyphs > 80);

    let raw = all_bytes(&doc);
    for s in [
        "ACTUAL-88",
        "078-05-1120",
        "private notes",
        "app.alert",
        "NOTE-12",
    ] {
        assert!(!has(&raw, s) || s == "NOTE-12", "{s} is still in the file");
    }
    // The bookmark repeated the name; page 2 still shows it and must be reported.
    assert_eq!(rep.bookmarks, 1);
    assert_eq!(rep.attachments, 1);
    assert!(rep.metadata);
    assert!(
        rep.elsewhere
            .iter()
            .any(|e| e.text.contains("Marta Quillfeather") && e.pages.contains(&1)),
        "{:?}",
        rep.elsewhere
    );
}

#[test]
fn kept_text_does_not_move() {
    let pos = |doc: &Document| {
        use paperwright_lib::core::{content, geom::Matrix, gstate::*};
        let page = pu::pages(doc)[0];
        let res = pu::page_resources(doc, page);
        let mut st = State::new(doc, &res, Matrix::ID);
        let mut v = vec![];
        for op in content::parse(&pu::page_content(doc, page).unwrap()) {
            st.apply(&op);
            if is_show(&op) {
                for e in st.show(&op).unwrap() {
                    if let Elem::Glyph { text, quad, .. } = e {
                        v.push((text, quad.0[0]));
                    }
                }
            }
        }
        v
    };
    let a = pos(&pu::load(&fixture("tricky.pdf"), None).unwrap());
    let (doc, ..) = run(
        "tricky.pdf",
        &[
            (0, r(116.5, 756.0, 222.0, 772.0)),
            (0, r(114.0, 666.0, 176.0, 682.0)),
            (0, r(70.0, 608.0, 112.0, 638.0)),
        ],
    );
    let b = pos(&doc);
    assert!(b.len() < a.len());
    for (t, p) in &b {
        assert!(
            a.iter()
                .any(|(t2, q)| t == t2 && (p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01),
            "{t} moved to {p:?}"
        );
    }
}

/// Is any pixel still close to the magenta secret patch?
fn magenta(doc: &Document) -> usize {
    let mut n = 0;
    for o in doc.objects.values() {
        let Object::Stream(s) = o else { continue };
        if !s.dict.has(b"Width") {
            continue;
        }
        let rgb = if s.filters().is_ok_and(|f| f.contains(&&b"DCTDecode"[..])) {
            image::load_from_memory(&pu::jpeg_data(s).unwrap())
                .unwrap()
                .to_rgb8()
                .into_raw()
        } else {
            pu::stream_data(s).unwrap()
        };
        if pu::get_name(doc, &s.dict, b"ColorSpace") == Some(b"DeviceGray") {
            continue;
        }
        n += rgb
            .chunks(3)
            .filter(|p| p.len() == 3 && p[0] > 180 && p[1] < 90 && p[2] > 180)
            .count();
    }
    n
}

#[test]
fn overwrites_image_pixels() {
    let before = pu::load(&fixture("tricky.pdf"), None).unwrap();
    assert!(magenta(&before) > 1000);
    // The patch covers the middle of each picture: x 25-50 %, y 50-75 % from the bottom.
    let (doc, rep, _) = run(
        "tricky.pdf",
        &[
            (0, r(120.0, 378.0, 174.0, 422.0)),
            (0, r(368.0, 378.0, 422.0, 422.0)),
            (1, r(170.0, 548.0, 274.0, 627.0)),
        ],
    );
    assert_eq!(rep.images, 3);
    assert!(rep.flattened.is_empty(), "{:?}", rep.flattened);
    assert_eq!(magenta(&doc), 0, "secret pixels are still in the file");
}

#[test]
fn partial_image_mark_leaves_the_rest() {
    let (doc, ..) = run("tricky.pdf", &[(0, r(120.0, 378.0, 147.0, 422.0))]);
    let left = magenta(&doc);
    let all = magenta(&pu::load(&fixture("tricky.pdf"), None).unwrap());
    assert!(left > 0 && left < all);
}

#[test]
fn unsure_page_becomes_a_picture() {
    let (doc, rep, _) = run("curves.pdf", &[(0, r(100.0, 580.0, 200.0, 640.0))]);
    assert_eq!(rep.flattened.len(), 1);
    assert!(!text(&doc, 0).contains("CURVE-19"));
    // Without a renderer the job must fail instead of guessing.
    let mut d = pu::load(&fixture("curves.pdf"), None).unwrap();
    let e = redact::redact(
        &mut d,
        &[Region {
            page: 0,
            rect: r(100.0, 580.0, 200.0, 640.0),
        }],
        None,
    )
    .unwrap_err();
    assert_eq!(e.code, "redact_unsure");
}

#[test]
fn table_rules_survive() {
    let (doc, rep, _) = run("lease.pdf", &[(1, r(280.0, 270.0, 365.0, 286.0))]);
    assert!(rep.flattened.is_empty(), "{:?}", rep.flattened);
    let t = text(&doc, 1);
    assert!(!t.contains("1,450.00"), "{t}");
    assert!(t.contains("1,670.00") && t.contains("Monthly rent"));
}

#[test]
fn form_values_go_with_their_field() {
    let mut doc = pu::load(&fixture("form.pdf"), None).unwrap();
    let id = *doc
        .objects
        .iter()
        .find(|(_, o)| {
            pu::as_dict(o).is_some_and(|d| pu::get_text(&doc, d, b"T").as_deref() == Some("name"))
        })
        .unwrap()
        .0;
    doc.get_dictionary_mut(id)
        .unwrap()
        .set("V", lopdf::text_string("Marta Hidden"));
    let rep = redact::redact(
        &mut doc,
        &[Region {
            page: 0,
            rect: r(200.0, 730.0, 240.0, 740.0),
        }],
        None,
    )
    .unwrap();
    let doc = pu::load(&pu::save(&mut doc).unwrap(), None).unwrap();
    assert_eq!(rep.fields, 1);
    assert!(!has(&all_bytes(&doc), "Marta Hidden"));
}

#[test]
fn bad_regions_are_refused() {
    let mut doc = pu::load(&fixture("lease.pdf"), None).unwrap();
    for (p, q) in [
        (99, r(0.0, 0.0, 5.0, 5.0)),
        (0, r(0.0, 0.0, 0.0, 5.0)),
        (
            0,
            Rect {
                x0: f64::NAN,
                y0: 0.0,
                x1: 1.0,
                y1: 1.0,
            },
        ),
    ] {
        assert_eq!(
            redact::redact(&mut doc, &[Region { page: p, rect: q }], None)
                .unwrap_err()
                .code,
            "region"
        );
    }
}
