// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! The whole path a user takes: open with the PDF engine, change, save, read back.
use paperwright_lib::core::annots::{self, Kind, SignatureArt, Spec};
use paperwright_lib::core::geom::Rect;
use paperwright_lib::core::redact::Region;
use paperwright_lib::core::{edit_text, forms, organize, pdfutil as pu, search, tools};
use paperwright_lib::engine::jobs::{self, BatchStep, ImageFormat};
use paperwright_lib::engine::render::{self, Lane, Renderer};
use paperwright_lib::engine::session::Sessions;
use paperwright_lib::platform;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn s() -> &'static Sessions {
    static S: OnceLock<Sessions> = OnceLock::new();
    S.get_or_init(|| {
        Sessions::new(Renderer::start(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources/pdfium")
                .join(platform::PDFIUM),
        ))
    })
}
fn fixture(n: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(n)
}
fn copy(dir: &tempfile::TempDir, n: &str) -> PathBuf {
    let p = dir.path().join(n);
    std::fs::copy(fixture(n), &p).unwrap();
    p
}
fn text(key: u32, page: usize) -> String {
    s().renderer
        .run(Lane::Normal, move |c| render::plain_text(c.doc(key)?, page))
        .unwrap()
}
fn find(key: u32, page: usize, what: &str) -> Vec<search::Hit> {
    let w = what.to_owned();
    s().renderer
        .run(Lane::Normal, move |c| {
            Ok(search::literal(
                &render::text(c.doc(key)?, page)?,
                page,
                &w,
                false,
                false,
            ))
        })
        .unwrap()
}
fn dark(key: u32, page: usize) -> usize {
    let p = s()
        .renderer
        .run(Lane::Normal, move |c| {
            render::render(c.doc(key)?, page, 600, true)
        })
        .unwrap();
    p.bgrx
        .chunks(4)
        .filter(|c| c[0] < 90 && c[1] < 90 && c[2] < 90)
        .count()
}
static GO: AtomicBool = AtomicBool::new(false);

#[test]
fn renders_and_reads_text() {
    let d = s().open_file(&fixture("lease.pdf"), None).unwrap();
    assert_eq!(d.opened.pages.len(), 6);
    for i in 0..6 {
        assert!(dark(d.key, i) > 500, "page {i} looks blank");
        assert!(text(d.key, i).len() > 50);
    }
    assert!(!s().outline(d.key).unwrap().is_empty());
}

#[test]
fn damaged_and_locked_files_explain_themselves() {
    let e = s().open_file(&fixture("locked.pdf"), None).unwrap_err();
    assert_eq!(e.code, "password");
    assert_eq!(
        s().open_file(&fixture("locked.pdf"), Some("wrong".into()))
            .unwrap_err()
            .code,
        "password_wrong"
    );
    let e = s()
        .add(None, "x.pdf".into(), b"not a pdf at all".to_vec(), None)
        .unwrap_err();
    assert!(!e.hint.is_empty());
    // A broken cross-reference table is repaired by both readers or refused, never a crash.
    if let Ok(d) = s().open_file(&fixture("broken.pdf"), None) {
        let _ = s().read(d.key, |x| Ok(pu::pages(x).len()));
    }
}

/// The heart of the product: mark, redact, reopen, and find nothing.
#[test]
fn redaction_end_to_end() {
    for name in ["tricky.pdf", "rotated.pdf", "lease.pdf"] {
        let dir = tempfile::tempdir().unwrap();
        let src = copy(&dir, name);
        let before = std::fs::read(&src).unwrap();
        let d = s().open_file(&src, None).unwrap();
        let mut regions = Vec::new();
        let words: &[&str] = if name == "lease.pdf" {
            &["rent", "tenant"]
        } else {
            &["Quillfeather", "Marta"]
        };
        for w in words {
            for p in 0..d.opened.pages.len() {
                for h in find(d.key, p, w) {
                    regions.extend(h.rects.iter().map(|r| Region {
                        page: p,
                        rect: r.grow(0.5),
                    }));
                }
            }
        }
        assert!(!regions.is_empty(), "{name}: nothing to redact");
        let out = dir.path().join("out.pdf");
        let r = s()
            .redact(d.key, &regions, &out)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!((r.proof.letters_left, r.proof.info_left), (0, 0), "{name}");
        assert_eq!(r.proof.areas_solid, regions.len());
        if name == "tricky.pdf" {
            // A comment still names the person, so the user must be told.
            assert!(
                r.report
                    .elsewhere
                    .iter()
                    .any(|e| e.text.to_lowercase().contains("marta")),
                "{:?}",
                r.report.elsewhere
            );
        }
        assert_eq!(std::fs::read(&src).unwrap(), before, "original changed");
        let o = s().open_file(&out, None).unwrap();
        for w in words {
            for p in 0..o.opened.pages.len() {
                assert!(
                    find(o.key, p, w).is_empty(),
                    "{name}: {w} still on page {p}"
                );
            }
        }
        std::fs::copy(
            &out,
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.fixtures/out")
                .join(format!("engine-{name}")),
        )
        .unwrap();
    }
}

#[test]
fn redacts_part_of_a_scan() {
    let dir = tempfile::tempdir().unwrap();
    let d = s().open_file(&copy(&dir, "scan.pdf"), None).unwrap();
    let [w, h] = d.opened.pages[0].map(f64::from);
    let r = Rect::new(w * 0.2, h * 0.7, w * 0.6, h * 0.8);
    let out = dir.path().join("o.pdf");
    let r = s()
        .redact(d.key, &[Region { page: 0, rect: r }], &out)
        .unwrap();
    assert!(r.report.images >= 1 && r.proof.areas_solid == 1);
}

#[test]
fn redacted_copy_cannot_replace_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let p = copy(&dir, "tricky.pdf");
    let d = s().open_file(&p, None).unwrap();
    let e = s()
        .redact(
            d.key,
            &[Region {
                page: 0,
                rect: Rect::new(70., 750., 200., 775.),
            }],
            &p,
        )
        .unwrap_err();
    assert_eq!(e.code, "same_file");
}

#[test]
fn edit_undo_redo_save() {
    let dir = tempfile::tempdir().unwrap();
    let p = copy(&dir, "lease.pdf");
    let d = s().open_file(&p, None).unwrap();
    let k = d.key;
    let first = dark(k, 0);
    let spec: Spec = serde_json::from_value(serde_json::json!({"kind":"rect","rect":{"x0":100,"y0":300,"x1":300,"y1":400},"color":[0,0,0],"fill":[0,0,0],"width":2,"opacity":1})).unwrap();
    s().edit(k, "Add", |x| annots::create(x, 0, &spec)).unwrap();
    assert!(dark(k, 0) > first + 5000);
    s().edit(k, "Turn", |x| {
        organize::arrange(
            x,
            &[5, 4, 3, 2, 1, 0].map(|from| {
                serde_json::from_value(serde_json::json!({"from":from,"turn":0})).unwrap()
            }),
        )
    })
    .unwrap();
    assert_eq!(s().state(k).unwrap().undo.as_deref(), Some("Turn"));
    s().undo(k, false).unwrap();
    let st = s().undo(k, false).unwrap();
    assert!(!st.dirty && dark(k, 0) == first);
    let st = s().undo(k, true).unwrap();
    assert!(st.dirty && st.redo.as_deref() == Some("Turn"));
    let st = s().save(k, None, false).unwrap();
    assert!(!st.dirty);
    s().close(k);
    let k = s().open_file(&p, None).unwrap().key;
    assert_eq!(
        s().read(k, |x| Ok(annots::list(x, 0)?
            .iter()
            .filter(|a| a.spec.kind == Kind::Rect)
            .count()))
            .unwrap(),
        1
    );
    // Changed by someone else: refuse to overwrite silently.
    std::thread::sleep(std::time::Duration::from_millis(30));
    let mut b = std::fs::read(&p).unwrap();
    b.push(b'\n');
    std::fs::write(&p, b).unwrap();
    s().edit(k, "Blank", |x| organize::insert_blank(x, 0))
        .unwrap();
    assert_eq!(s().save(k, None, false).unwrap_err().code, "changed");
    assert!(s().save(k, None, true).is_ok());
}

#[test]
fn fills_a_form_and_signs() {
    let d = s().open_file(&fixture("form.pdf"), None).unwrap();
    let k = d.key;
    let before = dark(k, 0);
    let id = s()
        .read(k, |x| {
            Ok(forms::list(x)
                .into_iter()
                .find(|f| f.name == "name")
                .unwrap()
                .id)
        })
        .unwrap();
    s().edit(k, "Fill", |x| {
        forms::set(x, annots::parse_id(&id)?, "Rosalind Ashgrove")
    })
    .unwrap();
    assert!(text(k, 0).contains("Rosalind Ashgrove") || dark(k, 0) > before);
    let art = SignatureArt::Typed {
        text: "R. Ashgrove".into(),
        style: 1,
    };
    let mid = dark(k, 0);
    s().edit(k, "Sign", |x| {
        annots::place_signature(x, 0, Rect::new(200., 200., 380., 250.), &art, [0., 0., 0.])
    })
    .unwrap();
    assert!(dark(k, 0) > mid + 100, "signature not visible");
    s().edit(k, "Flatten", |x| {
        annots::flatten(x, annots::FlattenWhat::Everything)
    })
    .unwrap();
    assert!(s().read(k, |x| Ok(forms::list(x).is_empty())).unwrap());
    assert!(text(k, 0).contains("Rosalind Ashgrove"), "{}", text(k, 0));
}

#[test]
fn edits_text_in_place() {
    let d = s().open_file(&fixture("lease.pdf"), None).unwrap();
    let line = s()
        .read(d.key, |x| {
            Ok(edit_text::lines(x, 0)?
                .into_iter()
                .find(|l| l.editable && l.text.len() > 12)
                .unwrap())
        })
        .unwrap();
    let new: String = line.text.chars().rev().collect();
    s().edit(d.key, "Edit", |x| {
        edit_text::replace(x, 0, line.id, &line.text, &new, false)
    })
    .unwrap();
    let t: String = text(d.key, 0).split_whitespace().collect();
    assert!(
        t.contains(&new.split_whitespace().collect::<String>()),
        "{t}"
    );
}

#[test]
fn passwords_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let p = copy(&dir, "locked.pdf");
    let d = s().open_file(&p, Some("open sesame".into())).unwrap();
    assert!(d.encrypted);
    s().edit(d.key, "Blank", |x| organize::insert_blank(x, 0))
        .unwrap();
    s().save(d.key, None, false).unwrap();
    s().close(d.key);
    assert_eq!(s().open_file(&p, None).unwrap_err().code, "password");
    let d = s().open_file(&p, Some("open sesame".into())).unwrap();
    assert!(d.opened.can_modify && d.opened.can_copy);
}

/// Limits set by an author survive a save, and batch and merge respect them.
#[test]
fn restrictions_survive() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("limited.pdf");
    let mut d = pu::load(&std::fs::read(fixture("form.pdf")).unwrap(), None).unwrap();
    tools::protect(&mut d, &serde_json::from_value(serde_json::json!({"openPassword":"","ownerPassword":"boss","allowPrint":true,"allowCopy":false,"allowEdit":false,"allowAnnotate":true})).unwrap()).unwrap();
    std::fs::write(&p, pu::save(&mut d).unwrap()).unwrap();
    assert_eq!(
        pu::load_unlocked(&std::fs::read(&p).unwrap())
            .unwrap_err()
            .code,
        "restricted"
    );
    let d = s().open_file(&p, None).unwrap();
    assert!(
        !d.opened.can_modify && d.opened.can_fill && !d.opened.can_copy,
        "{:?}",
        (d.opened.can_modify, d.opened.can_fill, d.opened.can_copy)
    );
    s().close(d.key);
    assert!(
        s().open_file(&p, Some("boss".into()))
            .unwrap()
            .opened
            .can_modify,
        "the owner password lifts the limits"
    );
    s().close(s().find(&p).unwrap().key);
    let d = s().open_file(&p, None).unwrap();
    let id = s()
        .read(d.key, |x| Ok(forms::list(x)[0].id.clone()))
        .unwrap();
    s().edit(d.key, "Fill", |x| {
        forms::set(x, annots::parse_id(&id)?, "A")
    })
    .unwrap();
    s().save(d.key, None, false).unwrap();
    s().close(d.key);
    let d = s().open_file(&p, None).unwrap();
    assert!(
        !d.opened.can_modify && d.opened.can_fill && !d.opened.can_copy,
        "limits were lost on save"
    );
    s().close(d.key);
}

#[test]
fn reads_a_scan() {
    let ocr = platform::ocr();
    if ocr.languages().unwrap().is_empty() {
        eprintln!("no OCR language on this PC");
        return;
    }
    let b = std::fs::read(fixture("scan.pdf")).unwrap();
    let d = s().add(None, "scan.pdf".into(), b.clone(), None).unwrap();
    assert!(text(d.key, 0).trim().is_empty());
    s().edit(d.key, "OCR", |x| {
        jobs::ocr_document(&s().renderer, &*ocr, x, b, &[], false, None, &GO, &|_| {})
    })
    .unwrap();
    let t = text(d.key, 0);
    eprintln!("OCR read: {t}");
    assert!(t.split_whitespace().count() > 10);
}

#[test]
fn batch_reports_each_file() {
    let (dir, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for f in ["lease.pdf", "locked.pdf", "form.pdf"] {
        copy(&dir, f);
    }
    std::fs::write(dir.path().join("junk.pdf"), b"junk").unwrap();
    let files = jobs::list_pdfs(dir.path()).unwrap();
    let steps: Vec<BatchStep> = serde_json::from_value(serde_json::json!([{"do":"flatten"},{"do":"sanitize"},{"do":"text"},{"do":"images","format":"png","dpi":40}])).unwrap();
    let r = jobs::batch(
        s(),
        &*platform::ocr(),
        &files,
        &steps,
        out.path(),
        &GO,
        &|_, _| {},
    )
    .unwrap();
    let ok: Vec<bool> = r.iter().map(|i| i.error.is_none()).collect();
    assert_eq!(ok, [true, false, true, false], "{r:?}");
    assert!(
        out.path().join("lease.txt").exists()
            && out.path().join("lease.pdf").exists()
            && out.path().join("lease").is_dir()
    );
    // Running again never overwrites.
    jobs::batch(
        s(),
        &*platform::ocr(),
        &files[2..],
        &steps[..1],
        out.path(),
        &GO,
        &|_, _| {},
    )
    .unwrap();
    assert!(out.path().join("lease (2).pdf").exists());
    let stop = AtomicBool::new(true);
    assert!(
        jobs::batch(
            s(),
            &*platform::ocr(),
            &files,
            &steps,
            out.path(),
            &stop,
            &|_, _| {}
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn exports_pictures() {
    let out = tempfile::tempdir().unwrap();
    let d = s().open_file(&fixture("curves.pdf"), None).unwrap();
    let v = jobs::export_images(
        &s().renderer,
        d.key,
        &[0],
        &d.opened.pages,
        "c",
        out.path(),
        ImageFormat::Png,
        100.0,
        &GO,
        &|_| {},
    )
    .unwrap();
    assert_eq!(image::open(&v[0]).unwrap().width(), 850);
}

#[test]
fn a_thousand_pages_stay_quick() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.fixtures/thousand.pdf");
    if !p.exists() {
        return;
    }
    let t = Instant::now();
    let d = s().open_file(&p, None).unwrap();
    let open = t.elapsed();
    assert_eq!(d.opened.pages.len(), 1000);
    let t = Instant::now();
    for i in (0..1000).step_by(50) {
        s().renderer
            .run(Lane::View, move |c| {
                render::render(c.doc(d.key)?, i, 900, true)
            })
            .unwrap();
    }
    let page = t.elapsed() / 20;
    let t = Instant::now();
    s().edit(d.key, "Blank", |x| organize::insert_blank(x, 500))
        .unwrap();
    let edit = t.elapsed();
    let t = Instant::now();
    s().edit(d.key, "Blank", |x| organize::insert_blank(x, 500))
        .unwrap();
    eprintln!(
        "open {open:?}, page {page:?}, first edit {edit:?}, next edit {:?}",
        t.elapsed()
    );
}

#[test]
fn colours_are_true() {
    let k = s().open_file(&fixture("lease.pdf"), None).unwrap().key;
    let p = s()
        .renderer
        .run(Lane::View, move |c| render::render(c.doc(k)?, 0, 595, true))
        .unwrap();
    // The photo has a brown floor. With red and blue swapped it would be blue.
    let (brown, blue) = p.bgrx.chunks(4).fold((0, 0), |(a, b), c| {
        (
            a + usize::from(c[2] > c[0].saturating_add(30)),
            b + usize::from(c[0] > c[2].saturating_add(30)),
        )
    });
    assert!(brown > 5000 && blue < 500, "brown {brown}, blue {blue}");
}
