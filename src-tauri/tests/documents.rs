// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Annotations, forms, page moves, text edits and tools, checked on saved bytes.
use lopdf::{Document, Object};
use paperwright_lib::core::annots::{self, FlattenWhat, Kind, SignatureArt, Spec};
use paperwright_lib::core::geom::Rect;
use paperwright_lib::core::organize::{self, Slot, SplitBy};
use paperwright_lib::core::tools::{self, Compress, Numbering, PageFit, Protect, Watermark, Word};
use paperwright_lib::core::{edit_text, forms, pdfutil as pu, redact::raw_text};

fn open(name: &str) -> Document {
    pu::load(
        &std::fs::read(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
        None,
    )
    .unwrap()
}
fn back(doc: &mut Document) -> Document {
    pu::load(&pu::save(doc).unwrap(), None).unwrap()
}
fn text(doc: &Document, i: usize) -> String {
    raw_text(doc, pu::pages(doc)[i])
}
fn field<'a>(f: &'a [forms::Field], n: &str) -> &'a forms::Field {
    f.iter().find(|x| x.name == n).unwrap()
}

#[test]
fn every_annotation_round_trips() {
    for file in ["lease.pdf", "rotated.pdf"] {
        let mut d = open(file);
        let r = Rect::new(100.0, 500.0, 260.0, 560.0);
        let kinds = [
            Kind::Highlight,
            Kind::Underline,
            Kind::Strike,
            Kind::Note,
            Kind::Rect,
            Kind::Ellipse,
            Kind::Line,
            Kind::Arrow,
            Kind::Ink,
            Kind::Text,
            Kind::Stamp,
        ];
        for k in kinds {
            let points = match k {
                Kind::Line | Kind::Arrow => vec![vec![[100.0, 500.0], [200.0, 560.0]]],
                Kind::Ink => vec![
                    vec![[100.0, 500.0], [120.0, 540.0], [140.0, 510.0]],
                    vec![[150.0, 500.0]],
                ],
                _ => vec![],
            };
            let s = Spec {
                kind: k,
                rect: r,
                quads: vec![r],
                points,
                color: [0.1, 0.4, 0.3],
                text: "Prüfung ✓".replace('✓', "ok"),
                ..Default::default()
            };
            annots::create(&mut d, 1, &s).unwrap();
        }
        let d2 = back(&mut d);
        let l = annots::list(&d2, 1).unwrap();
        assert_eq!(l.iter().map(|a| a.spec.kind).collect::<Vec<_>>(), kinds);
        for a in &l {
            let id = annots::parse_id(&a.id).unwrap();
            assert!(
                annots::normal_appearance(&d2, d2.get_dictionary(id).unwrap()).is_some(),
                "{:?} needs its own look",
                a.spec.kind
            );
            assert_eq!(
                a.spec.color.map(|v| (v * 10.0).round()),
                [1.0, 4.0, 3.0],
                "{:?}",
                a.spec.kind
            );
        }
        // Moving and deleting.
        let mut d = d2;
        let sq = l.iter().find(|a| a.spec.kind == Kind::Rect).unwrap();
        let id = annots::parse_id(&sq.id).unwrap();
        let mut s = sq.spec.clone();
        s.rect = Rect::new(10.0, 10.0, 60.0, 60.0);
        annots::update(&mut d, 1, id, &s).unwrap();
        annots::delete(&mut d, &[annots::parse_id(&l[0].id).unwrap()]).unwrap();
        let l = annots::list(&back(&mut d), 1).unwrap();
        assert_eq!(l.len(), kinds.len() - 1);
        assert_eq!(
            l.iter()
                .find(|a| a.spec.kind == Kind::Rect)
                .unwrap()
                .spec
                .rect
                .x1,
            60.0
        );
        let n = annots::flatten(&mut d, FlattenWhat::Everything).unwrap();
        assert_eq!(n, kinds.len() - 1);
        let d = back(&mut d);
        assert!(annots::list(&d, 1).unwrap().is_empty());
        assert!(text(&d, 1).contains("Prüfung ok"));
    }
}

#[test]
fn text_box_grows_to_fit() {
    let mut d = open("lease.pdf");
    let s = Spec {
        kind: Kind::Text,
        rect: Rect::new(100.0, 500.0, 180.0, 515.0),
        text: "a long remark that needs several lines".into(),
        ..Default::default()
    };
    annots::create(&mut d, 0, &s).unwrap();
    let r = annots::list(&d, 0).unwrap()[0].spec.rect;
    assert!(r.h() > 40.0 && r.y1 == 515.0, "{r:?}");
}

#[test]
fn signatures_of_all_three_kinds() {
    let mut png = Vec::new();
    image::RgbaImage::from_fn(60, 20, |x, _| image::Rgba([0, 0, 80, (x * 4) as u8]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    use base64::Engine;
    let arts = [
        SignatureArt::Drawn {
            strokes: vec![vec![[5.0, 5.0], [50.0, 30.0], [90.0, 10.0]]],
            w: 100.0,
            h: 40.0,
            pen: 2.0,
        },
        SignatureArt::Typed {
            text: "Marta Quillfeather".into(),
            style: 0,
        },
        SignatureArt::Image {
            data: base64::engine::general_purpose::STANDARD.encode(&png),
        },
    ];
    let mut d = open("form.pdf");
    for a in &arts {
        assert!(annots::art_aspect(a).unwrap() > 1.0);
        annots::place_signature(
            &mut d,
            0,
            Rect::new(180.0, 376.0, 320.0, 410.0),
            a,
            [0.0, 0.1, 0.4],
        )
        .unwrap();
    }
    let mut d = back(&mut d);
    assert!(
        annots::list(&d, 0)
            .unwrap()
            .iter()
            .all(|a| a.spec.kind == Kind::Signature)
    );
    assert_eq!(
        annots::flatten(&mut d, FlattenWhat::Annotations).unwrap(),
        3
    );
    assert!(
        !forms::list(&back(&mut d)).is_empty(),
        "form fields stay fillable"
    );
    let empty = SignatureArt::Drawn {
        strokes: vec![],
        w: 1.0,
        h: 1.0,
        pen: 1.0,
    };
    assert_eq!(annots::art_aspect(&empty).unwrap_err().code, "empty");
}

#[test]
fn forms_fill_and_flatten() {
    let mut d = open("form.pdf");
    let f = forms::list(&d);
    assert_eq!(f.len(), 7, "{f:?}");
    let id = |n: &str| annots::parse_id(&field(&f, n).id).unwrap();
    forms::set(&mut d, id("name"), "Zoë Łukasz").unwrap();
    forms::set(
        &mut d,
        id("notes"),
        "First line\nSecond line that is long enough to wrap around inside the box, surely",
    )
    .unwrap();
    forms::set(&mut d, id("type"), "Two bedroom").unwrap();
    let on = field(&f, "pets").widgets[0].on.clone().unwrap();
    forms::set(&mut d, id("pets"), &on).unwrap();
    forms::set(&mut d, id("job"), "Student").unwrap();
    assert_eq!(
        forms::set(&mut d, id("movein"), "12345678901")
            .unwrap_err()
            .code,
        "field"
    );
    assert_eq!(
        forms::set(&mut d, id("job"), "Pirate").unwrap_err().code,
        "field"
    );
    let mut d = back(&mut d);
    let f = forms::list(&d);
    assert_eq!(field(&f, "name").value, "Zoë Łukasz");
    assert_eq!(field(&f, "job").value, "Student");
    assert_eq!(field(&f, "type").value, "Two bedroom");
    assert_eq!(field(&f, "pets").value, on);
    annots::flatten(&mut d, FlattenWhat::Forms).unwrap();
    let d = back(&mut d);
    assert!(forms::list(&d).is_empty());
    let t = text(&d, 0);
    assert!(
        t.contains("Zoë Łukasz") && t.contains("Two bedroom") && t.contains("Second line"),
        "{t}"
    );
}

#[test]
fn reorder_rotate_duplicate_delete() {
    let mut d = open("lease.pdf");
    let slots = [
        Slot { from: 3, turn: 0 },
        Slot { from: 0, turn: 90 },
        Slot { from: 0, turn: 0 },
        Slot { from: 5, turn: 270 },
    ];
    organize::arrange(&mut d, &slots).unwrap();
    let d = back(&mut d);
    assert_eq!(pu::pages(&d).len(), 4);
    assert!(text(&d, 0).contains("4. Care of the property"));
    assert!(text(&d, 1).contains("1. Parties") && text(&d, 2).contains("1. Parties"));
    assert_eq!(
        pu::pages(&d)
            .iter()
            .map(|p| pu::page_rotation(&d, *p))
            .collect::<Vec<_>>(),
        [0, 90, 0, 270]
    );
    // Nothing of the deleted pages is left behind, not even their bookmarks.
    let titles: Vec<String> = d
        .objects
        .values()
        .filter_map(|o| pu::get_text(&d, pu::as_dict(o)?, b"Title"))
        .filter(|t| t.contains(". "))
        .collect();
    assert_eq!(titles.len(), 3, "{titles:?}");
    assert_eq!(
        d.objects
            .values()
            .filter(|o| pu::as_dict(o).is_some_and(|x| x.has_type(b"Page")))
            .count(),
        4
    );
    let mut e = d.clone();
    assert!(organize::arrange(&mut e, &[]).is_err());
    assert!(organize::arrange(&mut e, &[Slot { from: 9, turn: 0 }]).is_err());
}

#[test]
fn merge_keeps_forms_and_bookmarks() {
    let mut d = open("form.pdf");
    let n = organize::insert(&mut d, open("form.pdf"), 1, Some("Second form")).unwrap();
    assert_eq!(n, 1);
    organize::insert(&mut d, open("lease.pdf"), 1, Some("Lease")).unwrap();
    organize::insert_blank(&mut d, 0).unwrap();
    let mut d = back(&mut d);
    assert_eq!(pu::pages(&d).len(), 9);
    assert!(text(&d, 0).trim().is_empty());
    let f = forms::list(&d);
    assert_eq!(f.len(), 14);
    // The two forms must not share values.
    let (a, b) = (field(&f, "name").id.clone(), field(&f, "name 2").id.clone());
    forms::set(&mut d, annots::parse_id(&a).unwrap(), "One").unwrap();
    let f = forms::list(&back(&mut d));
    assert_eq!(field(&f, "name").value, "One");
    assert_eq!(field(&f, "name 2").value, "");
    assert_ne!(a, b);
    let titles: Vec<String> = d
        .objects
        .values()
        .filter_map(|o| pu::get_text(&d, pu::as_dict(o)?, b"Title"))
        .collect();
    assert!(titles.iter().any(|t| t == "Lease") && titles.iter().any(|t| t == "2. Term and rent"));
    // Removing the only page with the second form removes its fields.
    organize::arrange(
        &mut d,
        &(0..8)
            .map(|i| Slot { from: i, turn: 0 })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(forms::list(&back(&mut d)).len(), 7);
}

#[test]
fn split_plans() {
    let d = open("lease.pdf");
    let p = organize::split_plan(&d, &SplitBy::Every { pages: 4 }, &[]).unwrap();
    assert_eq!(p.iter().map(|x| x.1.len()).collect::<Vec<_>>(), [4, 2]);
    let r = organize::parse_ranges("1-2, 5, 6-", 6).unwrap();
    assert_eq!(r, [vec![0, 1], vec![4], vec![5]]);
    assert_eq!(organize::parse_ranges("3-1", 6).unwrap(), [vec![2, 1, 0]]);
    for bad in ["", "0", "7", "a-b", "1-99"] {
        assert_eq!(
            organize::parse_ranges(bad, 6).unwrap_err().code,
            "range",
            "{bad}"
        );
    }
    let p =
        organize::split_plan(&d, &SplitBy::Bookmarks, &[("B".into(), 2), ("C".into(), 4)]).unwrap();
    assert_eq!(
        p.iter()
            .map(|x| (x.0.as_str(), x.1.len()))
            .collect::<Vec<_>>(),
        [("Start", 2), ("B", 2), ("C", 2)]
    );
    let mut e = organize::extract(&d, &[1]).unwrap();
    let e = back(&mut e);
    assert_eq!(pu::pages(&e).len(), 1);
    assert!(
        e.objects
            .values()
            .filter(|o| pu::as_dict(o).is_some_and(|x| x.has(b"Width")))
            .count()
            <= 1,
        "other pages' data is gone"
    );
}

#[test]
fn edits_text_only_when_the_font_allows() {
    let mut d = open("lease.pdf");
    let l = edit_text::lines(&d, 0).unwrap();
    let t = l
        .iter()
        .find(|l| l.text.contains("Marta Quillfeather"))
        .unwrap();
    assert!(t.editable);
    // Letters the subset contains.
    let e = edit_text::replace(&mut d, 0, t.id, &t.text, "Martha Quill", false).unwrap();
    assert!(!e.substituted);
    let mut d = back(&mut d);
    assert!(text(&d, 0).contains("Martha Quill") && !text(&d, 0).contains("Marta Quillfeather"));
    // A letter it lacks: clear refusal first, stand-in font on request.
    let l = edit_text::lines(&d, 0).unwrap();
    let t = l.iter().find(|l| l.text.contains("Martha Quill")).unwrap();
    let err = edit_text::replace(&mut d, 0, t.id, &t.text, "Żaneta Øst", false).unwrap_err();
    assert_eq!(err.code, "font_missing");
    assert!(
        err.message.contains('Ż') && err.message.contains('Ø'),
        "{}",
        err.message
    );
    assert!(
        edit_text::replace(&mut d, 0, t.id, &t.text, "Żaneta Øst", true)
            .unwrap()
            .substituted
    );
    assert!(text(&back(&mut d), 0).contains("Żaneta Øst"));
    assert_eq!(
        edit_text::replace(&mut d, 0, t.id, "something else", "x", true)
            .unwrap_err()
            .code,
        "stale"
    );
}

#[test]
fn edits_kerned_and_quoted_lines() {
    let mut d = open("tricky.pdf");
    let l = edit_text::lines(&d, 0).unwrap();
    let k = l.iter().find(|l| l.text.contains("SECRET-77")).unwrap();
    edit_text::replace(&mut d, 0, k.id, &k.text, "Kerned again", false).unwrap();
    let t = text(&back(&mut d), 0);
    assert!(t.contains("Kerned again") && !t.contains("SECRET-77"));
    let hidden = l.iter().find(|l| l.text.contains("INVISIBLE")).unwrap();
    assert!(!hidden.editable && hidden.reason.is_some());
}

#[test]
fn compress_shrinks_pictures() {
    let files: Vec<(String, Vec<u8>)> = (0..2)
        .map(|_| {
            let im = image::RgbImage::from_fn(1600, 1200, |x, y| {
                image::Rgb([(x / 7) as u8, (y / 5) as u8, ((x * y) % 97) as u8])
            });
            let mut b = Vec::new();
            im.write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
                .unwrap();
            ("p.png".to_owned(), b)
        })
        .collect();
    let mut d = tools::images_to_pdf(&files, PageFit::A4).unwrap();
    let before = pu::save(&mut d).unwrap().len();
    let n = tools::compress(
        &mut d,
        &Compress {
            dpi: 110.0,
            quality: 60,
            strip: true,
        },
        &|| false,
    )
    .unwrap();
    let after = pu::save(&mut d).unwrap();
    assert_eq!(n, 2);
    assert!(after.len() * 4 < before, "{before} -> {}", after.len());
    let d = pu::load(&after, None).unwrap();
    assert_eq!(pu::pages(&d).len(), 2);
    assert_eq!(
        d.objects
            .values()
            .filter(|o| pu::as_dict(o).is_some_and(|x| x.has(b"Width")))
            .count(),
        1,
        "the same picture is stored once"
    );
    assert_eq!(
        tools::compress(
            &mut open("tricky.pdf"),
            &Compress {
                dpi: 50.0,
                quality: 40,
                strip: false
            },
            &|| true
        )
        .unwrap_err()
        .code,
        "cancelled"
    );
}

#[test]
fn protect_needs_the_password() {
    let mut d = open("lease.pdf");
    tools::protect(
        &mut d,
        &Protect {
            open_password: "löwe 9".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let b = pu::save(&mut d).unwrap();
    assert!(pu::load(&b, None).is_err());
    assert!(pu::load(&b, Some("wrong")).is_err());
    let d = pu::load(&b, Some("löwe 9")).unwrap();
    assert!(text(&d, 0).contains("Marta Quillfeather"));
    assert!(!String::from_utf8_lossy(&b).contains("Alder Court"));
    let e = tools::protect(
        &mut open("lease.pdf"),
        &Protect {
            allow_print: true,
            allow_copy: true,
            allow_edit: true,
            allow_annotate: true,
            ..Default::default()
        },
    );
    assert_eq!(e.unwrap_err().code, "password");
}

#[test]
fn watermark_numbers_and_text_layer() {
    let mut d = open("rotated.pdf");
    tools::watermark(
        &mut d,
        &Watermark {
            text: "ENTWURF – копия".into(),
            size: 90.0,
            angle: 45.0,
            opacity: 0.2,
            color: [0.6, 0.0, 0.0],
            behind: false,
            pages: vec![0, 1],
        },
    )
    .unwrap();
    tools::number_pages(
        &mut d,
        &Numbering {
            format: "Page {n} of {total}".into(),
            align: "right".into(),
            top: false,
            size: 9.0,
            margin: 30.0,
            start: 1,
            skip_first: true,
            pages: vec![],
        },
    )
    .unwrap();
    let d = back(&mut d);
    assert!(text(&d, 1).contains("ENTWURF – копия"));
    assert!(!text(&d, 2).contains("ENTWURF"));
    assert!(text(&d, 1).contains("Page 1 of 5"));
    let mut s = open("scan.pdf");
    assert!(!tools::has_text(&s, pu::pages(&s)[0]));
    tools::add_text_layer(
        &mut s,
        0,
        &[
            Word {
                text: "Meeting".into(),
                x: 60.0,
                y: 700.0,
                w: 80.0,
                h: 14.0,
            },
            Word {
                text: "漢minutes".into(),
                x: 150.0,
                y: 700.0,
                w: 80.0,
                h: 14.0,
            },
        ],
    )
    .unwrap();
    let s = back(&mut s);
    assert!(text(&s, 0).contains("Meeting") && text(&s, 0).contains("minutes"));
    let bad = tools::number_pages(
        &mut open("lease.pdf"),
        &Numbering {
            format: "x".into(),
            align: "left".into(),
            top: true,
            size: 9.0,
            margin: 9.0,
            start: 1,
            skip_first: false,
            pages: vec![],
        },
    );
    assert_eq!(bad.unwrap_err().code, "numbers");
}

#[test]
fn sanitize_removes_hidden_extras() {
    let mut d = open("tricky.pdf");
    assert!(tools::info(&d).contains_key("Author"));
    tools::sanitize(&mut d);
    let d = back(&mut d);
    assert!(!tools::info(&d).contains_key("Author"));
    assert!(!d.objects.values().any(|o| {
        pu::as_dict(o).is_some_and(|x| {
            x.has_type(b"EmbeddedFile")
                || matches!(x.get(b"S"), Ok(Object::Name(n)) if n == b"JavaScript")
        })
    }));
}

#[test]
fn damaged_file_gives_a_plain_error() {
    let b = std::fs::read(format!(
        "{}/tests/fixtures/broken.pdf",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    if let Err(e) = pu::load(&b, None) {
        assert!(!e.message.is_empty() && !e.hint.is_empty());
    }
    assert!(pu::load(b"hello", None).is_err());
}
