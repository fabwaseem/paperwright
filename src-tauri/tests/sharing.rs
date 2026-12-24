// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Making files safe to hand over, on files built to be caught out by.
use paperwright_lib::core::{geom::Rect, pdfutil as pu, record, redact};
use paperwright_lib::engine::check::{self, Why};
use paperwright_lib::engine::compare::{
    self, Comparison, Kind, Matter, Reviewed, Verdict, Version,
};
use paperwright_lib::engine::many::{self, Found, Wanted};
use paperwright_lib::engine::recover::Rescue;
use paperwright_lib::engine::{render::Renderer, session::Sessions};
use paperwright_lib::platform;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;

static GO: AtomicBool = AtomicBool::new(false);
fn s() -> &'static Sessions {
    static S: OnceLock<Sessions> = OnceLock::new();
    S.get_or_init(|| {
        Sessions::new(Renderer::start(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources/pdfium")
                .join(platform::PDFIUM),
        ))
    })
}
fn fixture(n: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(n)
}
fn look(n: &str) -> check::Findings {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture(n), dir.path().join(n)).unwrap();
    let d = s().open_file(&dir.path().join(n), None).unwrap();
    let f = check::inspect(s(), d.key, &GO, &|_| {}).unwrap();
    s().close(d.key);
    f
}

#[test]
fn finds_what_a_careless_sender_left_in() {
    let f = look("leaky.pdf");
    let seen: Vec<(&str, Why)> = f.unseen.iter().map(|u| (u.text.as_str(), u.why)).collect();
    eprintln!("{f:#?}");
    assert!(
        seen.iter()
            .any(|(t, w)| t.contains("Marta Quillfeather") && *w == Why::Covered)
    );
    assert!(
        seen.iter()
            .any(|(t, w)| t.contains("GB82 WEST") && *w == Why::Covered)
    );
    assert!(
        seen.iter()
            .any(|(t, w)| t.contains("raise the deposit") && *w == Why::Blank)
    );
    assert!(
        !seen.iter().any(|(t, _)| t.contains("stays")
            || t.contains("Harrow")
            || t.contains("Tenant")
            || t.contains("nothing")),
        "visible text was reported: {seen:?}"
    );
    assert_eq!(f.versions.count, 2);
    assert!(
        f.versions
            .samples
            .iter()
            .any(|t| t.contains("Previous rent: 1,310.00")),
        "{:?}",
        f.versions
    );
    assert_eq!(f.files, ["inventory.csv"]);
    assert!(f.details.iter().any(|d| d[1] == "Priya Raman"));
}

#[test]
fn ordinary_files_raise_no_alarm() {
    for n in [
        "lease.pdf",
        "rotated.pdf",
        "scan.pdf",
        "curves.pdf",
        "form.pdf",
    ] {
        let f = look(n);
        assert_eq!(f.unseen_count, 0, "{n}: {:?}", f.unseen);
        assert_eq!(
            (f.versions.count, f.files.len(), f.layers),
            (0, 0, 0),
            "{n}"
        );
    }
    assert_eq!(look("scan.pdf").scans, [0]);
    let v = look("lease.pdf").visible;
    assert_eq!(v.iter().map(|x| x.count).sum::<usize>(), 2, "{v:?}");
}

#[test]
fn the_marks_it_offers_clean_the_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture("leaky.pdf"), dir.path().join("leaky.pdf")).unwrap();
    let d = s().open_file(&dir.path().join("leaky.pdf"), None).unwrap();
    let f = check::inspect(s(), d.key, &GO, &|_| {}).unwrap();
    assert_eq!(f.unseen_count, 3, "the first check: {f:?}");
    let regions: Vec<_> = f.unseen.iter().flat_map(|u| u.regions.clone()).collect();
    let out = dir.path().join("clean.pdf");
    let r = s().redact(d.key, &regions, &out).unwrap();
    assert_eq!(
        (
            r.proof.letters_left,
            r.proof.hash.len(),
            r.original_hash.map(|h| h.len())
        ),
        (0, 64, Some(64))
    );
    s().close(d.key);
    let c = s().open_file(&out, None).unwrap();
    let f = check::inspect(s(), c.key, &GO, &|_| {}).unwrap();
    s().close(c.key);
    assert_eq!(
        (
            f.unseen_count,
            f.versions.count,
            f.files.len(),
            f.details.len()
        ),
        (0, 0, 0, 0),
        "{f:?}"
    );
}

fn wanted(words: &[&str], kinds: serde_json::Value) -> Wanted {
    serde_json::from_value(serde_json::json!({"words": words, "kinds": kinds, "language": null}))
        .unwrap()
}

#[test]
fn one_list_cleans_a_pile_of_files() {
    let ocr = platform::ocr();
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.fixtures/out/many");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut files = Vec::new();
    for (n, to) in [
        ("lease.pdf", "Lease Marta Quillfeather.pdf"),
        ("tricky.pdf", "tricky.pdf"),
        ("letter.pdf", "letter.pdf"),
        ("leaky.pdf", "leaky.pdf"),
        ("rotated.pdf", "rotated.pdf"),
        ("locked.pdf", "locked.pdf"),
    ] {
        let p = dir.path().join(to);
        std::fs::copy(fixture(n), &p).unwrap();
        files.push(p);
    }
    let mut w = wanted(
        &["Marta Quillfeather", "quillfeather", " "],
        serde_json::json!(["email", "iban"]),
    );
    let v = many::survey(s(), &*ocr, &files, &w, &GO, &|_| {}).unwrap();
    let found: Vec<(&str, usize)> = v
        .groups
        .iter()
        .map(|g| (g.found.text.as_str(), g.files.len()))
        .collect();
    eprintln!("{found:?}");
    assert!(found.contains(&("Marta Quillfeather", 5)), "{found:?}");
    assert!(
        v.files[5]
            .error
            .as_ref()
            .is_some_and(|e| e.code == "password")
    );
    let reads = !ocr.languages().unwrap().is_empty();
    if reads {
        assert_eq!(v.files[2].read, [0], "the letter is a picture");
        assert!(
            v.groups
                .iter()
                .any(|g| g.picture && g.found.text.contains("GB82")),
            "{found:?}"
        );
    }
    // One address stays, because the person looking at the list said so.
    w.keep = vec![Found {
        kind: Some(paperwright_lib::core::search::Personal::Email),
        text: "OFFICE@example.com".into(),
    }];
    let r = many::redact(
        s(),
        &*ocr,
        &files,
        &w,
        &out,
        "24 December 2026, 11:00",
        &GO,
        &|_, _| {},
    )
    .unwrap();
    for f in &r.files {
        eprintln!("{} {} {:?}", f.scan.source, f.scan.places, f.scan.error);
    }
    assert_eq!(r.files.iter().filter(|f| f.output.is_some()).count(), 5);
    assert!(
        out.join("Lease [removed] redacted.pdf").exists(),
        "the name is still in a file name"
    );
    for f in r.files.iter().filter_map(|f| f.output.as_ref()) {
        let d = pu::load(&std::fs::read(f).unwrap(), None).unwrap();
        for p in pu::pages(&d) {
            assert!(
                !redact::raw_text(&d, p)
                    .to_lowercase()
                    .contains("quillfeather"),
                "{f}"
            );
        }
    }
    let rec = pu::load(&std::fs::read(r.record.unwrap()).unwrap(), None).unwrap();
    let t: String = pu::pages(&rec)
        .iter()
        .map(|p| redact::raw_text(&rec, *p))
        .collect();
    assert!(
        t.contains("Redaction record")
            && t.contains("Words from the list")
            && t.contains("SHA-256")
    );
    // The scanned letter: the name is black, a line below it is still there.
    if reads {
        let d = s()
            .open_file(&out.join("letter redacted.pdf"), None)
            .unwrap();
        let again = many::survey(
            s(),
            &*ocr,
            &[out.join("letter redacted.pdf")],
            &wanted(
                &["Quillfeather", "stays"],
                serde_json::json!(["iban", "email"]),
            ),
            &GO,
            &|_| {},
        )
        .unwrap();
        s().close(d.key);
        let left: Vec<&str> = again.groups.iter().map(|g| g.found.text.as_str()).collect();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(
            left.contains(&"stays") && left.iter().any(|x| x.starts_with("office")),
            "{left:?}"
        );
    }
    // The originals are as they were.
    assert_eq!(
        std::fs::read(&files[1]).unwrap(),
        std::fs::read(fixture("tricky.pdf")).unwrap()
    );
}

#[test]
fn stopping_and_empty_lists() {
    let stop = AtomicBool::new(true);
    let out = tempfile::tempdir().unwrap();
    let f = [fixture("lease.pdf")];
    let w = wanted(&["Marta"], serde_json::json!([]));
    assert_eq!(
        many::survey(s(), &*platform::ocr(), &f, &w, &stop, &|_| {})
            .unwrap_err()
            .code,
        "cancelled"
    );
    let r = many::redact(
        s(),
        &*platform::ocr(),
        &f,
        &w,
        out.path(),
        "now",
        &stop,
        &|_, _| {},
    )
    .unwrap();
    assert!(r.files.is_empty() && r.record.is_none());
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
    assert_eq!(
        many::survey(
            s(),
            &*platform::ocr(),
            &f,
            &wanted(&["  "], serde_json::json!([])),
            &GO,
            &|_| {}
        )
        .unwrap_err()
        .code,
        "many"
    );
}

#[test]
fn values_and_comments_count_as_text() {
    use paperwright_lib::core::{annots, forms};
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("form.pdf");
    std::fs::copy(fixture("form.pdf"), &p).unwrap();
    let d = s().open_file(&p, None).unwrap();
    let id = s()
        .read(d.key, |x| Ok(forms::list(x)[0].id.clone()))
        .unwrap();
    s().edit(d.key, "Fill", |x| {
        forms::set(x, annots::parse_id(&id)?, "Marta Quillfeather")
    })
    .unwrap();
    let note: annots::Spec = serde_json::from_value(serde_json::json!({"kind":"note","rect":Rect::new(400.0,600.0,420.0,620.0),"quads":[],"points":[],"color":[1,1,0],"fill":null,"width":1,"opacity":1,"text":"Ring Quillfeather","fontSize":12,"author":"Office"})).unwrap();
    s().edit(d.key, "Note", |x| annots::create(x, 0, &note))
        .unwrap();
    s().save(d.key, None, false).unwrap();
    s().close(d.key);
    let r = many::redact(
        s(),
        &*platform::ocr(),
        &[p],
        &wanted(&["Quillfeather"], serde_json::json!([])),
        dir.path(),
        "now",
        &GO,
        &|_, _| {},
    )
    .unwrap();
    assert_eq!(r.files[0].scan.places, 2, "{r:?}");
    let back = pu::load(
        &std::fs::read(r.files[0].output.as_ref().unwrap()).unwrap(),
        None,
    )
    .unwrap();
    assert!(annots::list(&back, 0).unwrap().is_empty());
    assert!(
        forms::list(&back)
            .iter()
            .all(|f| !f.value.contains("Quill"))
    );
    let _ = record::kind_name(None);
}

fn versions(a: Vec<u8>, b: Vec<u8>) -> Comparison {
    let r = &s().renderer;
    let (x, y) = (
        compare::open(r, "old.pdf".into(), a.clone(), None).unwrap(),
        compare::open(r, "new.pdf".into(), b.clone(), None).unwrap(),
    );
    let c = compare::compare(
        r,
        &*platform::ocr(),
        &Version {
            side: &x,
            bytes: &a,
            password: None,
        },
        &Version {
            side: &y,
            bytes: &b,
            password: None,
        },
        None,
        &GO,
        &|_| {},
    )
    .unwrap();
    r.close(x.key);
    r.close(y.key);
    c
}
fn read(n: &str) -> Vec<u8> {
    std::fs::read(fixture(n)).unwrap()
}

#[test]
fn a_reset_contract_shows_its_real_changes_and_no_others() {
    let c = versions(read("draft-1.pdf"), read("draft-2.pdf"));
    for x in &c.changes {
        eprintln!(
            "{:?} {:?} [{}] -> [{}] at {:?}",
            x.kind, x.matters, x.before, x.after, x.at
        );
    }
    let has = |k: Kind, a: &str, b: &str, m: &[Matter]| {
        assert!(
            c.changes
                .iter()
                .any(|x| x.kind == k && x.before == a && x.after == b && x.matters == m),
            "{k:?} {a} -> {b}"
        )
    };
    has(Kind::Changed, "£1,450", "£1,540", &[Matter::Money]);
    has(Kind::Changed, "10", "30", &[Matter::Number]);
    has(
        Kind::Changed,
        "can",
        "cannot",
        &[Matter::Limit, Matter::Duty],
    );
    has(Kind::Changed, "March", "April", &[Matter::Date]);
    assert!(
        c.changes
            .iter()
            .any(|x| x.kind == Kind::Removed && x.before.contains("the drains")),
        "a duty of the landlord went"
    );
    assert!(
        c.changes
            .iter()
            .any(|x| x.before.contains("not refused") || x.before.starts_with("is not")),
        "a promise turned around"
    );
    assert!(
        c.changes
            .iter()
            .any(|x| x.kind == Kind::Moved && x.after.contains("noise low between eleven")),
        "a clause moved"
    );
    assert_eq!(
        c.changes.iter().filter(|x| x.kind == Kind::Picture).count(),
        1,
        "the plan on the last page"
    );
    let real = c.changes.iter().filter(|x| x.kind != Kind::Small).count();
    assert!(real <= 9, "{real} changes for 8 edits");
    // Every box lies on its page.
    assert!(
        c.changes
            .iter()
            .flat_map(|x| x.old.iter().chain(&x.new))
            .all(|m| m.x0 >= -0.01 && m.x1 <= 1.01 && m.y0 >= -0.01 && m.y1 <= 1.01 && m.x1 > m.x0)
    );

    let list: Vec<Reviewed> = c
        .changes
        .iter()
        .map(|x| Reviewed {
            change: x.clone(),
            verdict: if x.after == "£1,540" {
                Verdict::Raise
            } else {
                Verdict::Open
            },
            note: String::new(),
        })
        .collect();
    let d = record::changes(
        "draft-1.pdf",
        "draft-2.pdf",
        &list,
        c.unlooked.len(),
        0,
        "today",
    )
    .unwrap();
    let t: String = pu::pages(&d)
        .iter()
        .map(|p| redact::raw_text(&d, *p))
        .collect();
    assert!(
        t.contains("1. To raise: Changed (amount)") && t.contains("£1,540"),
        "{t}"
    );
}

#[test]
fn the_same_file_has_no_changes() {
    for n in [
        "draft-1.pdf",
        "lease.pdf",
        "tricky.pdf",
        "rotated.pdf",
        "form.pdf",
    ] {
        let c = versions(read(n), read(n));
        assert!(c.changes.is_empty(), "{n}: {:?}", c.changes);
    }
}

#[test]
fn a_changed_field_and_a_scan_are_compared() {
    use paperwright_lib::core::{annots, forms};
    let d = s().open_file(&fixture("form.pdf"), None).unwrap();
    let id = s()
        .read(d.key, |x| Ok(forms::list(x)[0].id.clone()))
        .unwrap();
    s().edit(d.key, "Fill", |x| {
        forms::set(x, annots::parse_id(&id)?, "Someone Else")
    })
    .unwrap();
    let new = s().bytes(d.key).unwrap().0.to_vec();
    s().close(d.key);
    let c = versions(read("form.pdf"), new);
    assert!(
        c.changes
            .iter()
            .any(|x| x.kind == Kind::Field && x.after == "Someone Else"),
        "{:?}",
        c.changes
    );
    if !platform::ocr().languages().unwrap().is_empty() {
        let c = versions(read("letter.pdf"), read("letter.pdf"));
        assert_eq!(c.read, [vec![0], vec![0]]);
        assert!(c.changes.is_empty(), "{:?}", c.changes);
    }
}

#[test]
fn a_crash_loses_seconds_only() {
    let dir = tempfile::tempdir().unwrap();
    let kept = dir.path().join("recovery");
    let p = dir.path().join("lease.pdf");
    std::fs::copy(fixture("lease.pdf"), &p).unwrap();
    let sess = Sessions::new(s().renderer.clone());
    let run = Rescue::new(kept.clone());
    let d = sess.open_file(&p, None).unwrap();
    run.keep(&sess, true);
    assert!(!kept.exists(), "nothing changed yet");
    sess.edit(d.key, "Turn", |x| {
        paperwright_lib::core::organize::insert_blank(x, 0)
    })
    .unwrap();
    run.keep(&sess, true);
    assert_eq!(
        run.left().len(),
        0,
        "work of this run is not offered back to it"
    );

    // The program is gone. The next one finds the work.
    let next = Rescue::new(kept.clone());
    let l = next.left();
    assert_eq!((l.len(), l[0].name.as_str()), (1, "lease.pdf"));
    let sess2 = Sessions::new(s().renderer.clone());
    let back = next.open(&sess2, &l[0].id, None).unwrap();
    assert!(back.dirty && back.opened.pages.len() == d.opened.pages.len() + 1);
    assert_eq!(
        std::fs::read(&p).unwrap(),
        read("lease.pdf"),
        "the file on disk was not touched"
    );
    assert!(next.left().is_empty());
    assert_eq!(
        std::fs::read_dir(&kept).unwrap().count(),
        2,
        "the rescued work is still held until it is saved"
    );
    // Once saved, no copy stays behind.
    sess2.save(back.key, None, true).unwrap();
    next.keep(&sess2, true);
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 0);
    assert!(next.open(&sess2, "../../lease", None).is_err());
}

/// Leaving comments and fields out must not change where anything is, on turned pages too.
#[test]
fn a_page_drawn_without_comments_fills_the_same_picture() {
    use paperwright_lib::engine::render::{self, Lane};
    let dir = tempfile::tempdir().unwrap();
    for (n, pages) in [
        ("letter.pdf", 1),
        ("lease.pdf", 2),
        ("rotated.pdf", 4),
        ("curves.pdf", 1),
    ] {
        // A copy of its own, because a file open elsewhere would share its session.
        std::fs::copy(fixture(n), dir.path().join(n)).unwrap();
        let d = s().open_file(&dir.path().join(n), None).unwrap();
        let (key, count) = (d.key, d.opened.pages.len().min(pages));
        for i in 0..count {
            let (a, b) = s()
                .renderer
                .run(Lane::View, move |c| {
                    Ok((
                        render::render(c.doc(key)?, i, 700, true)?,
                        render::render(c.doc(key)?, i, 700, false)?,
                    ))
                })
                .unwrap();
            // Averages over small squares: edges are smoothed differently, places are not.
            const C: usize = 14;
            let (w, h) = (a.w as usize, a.h as usize);
            let mean = |p: &render::Pixels, x: usize, y: usize| -> i64 {
                (0..C * C)
                    .map(|k| i64::from(p.bgrx[((y + k / C) * w + x + k % C) * 4 + 1]))
                    .sum::<i64>()
                    / (C * C) as i64
            };
            for (y, x) in (0..h / C).flat_map(|y| (0..w / C).map(move |x| (y * C, x * C))) {
                let (p, q) = (mean(&a, x, y), mean(&b, x, y));
                assert!((p - q).abs() < 40, "{n} page {i} at {x},{y}: {p} and {q}");
            }
        }
        s().close(key);
    }
}

/// The page that becomes a picture keeps everything that was not marked, in its place.
#[test]
fn a_page_turned_into_a_picture_still_looks_like_the_page() {
    use paperwright_lib::core::redact::Region;
    use paperwright_lib::engine::render::{self, Lane};
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("c.pdf");
    let own = dir.path().join("curves.pdf");
    std::fs::copy(fixture("curves.pdf"), &own).unwrap();
    let d = s().open_file(&own, None).unwrap();
    let r = s()
        .redact(
            d.key,
            &[Region {
                page: 0,
                rect: Rect::new(100.0, 560.0, 160.0, 640.0),
            }],
            &out,
        )
        .unwrap();
    assert_eq!(r.report.flattened.len(), 1);
    let c = s().open_file(&out, None).unwrap();
    let (x, y) = (d.key, c.key);
    let (a, b) = s()
        .renderer
        .run(Lane::View, move |c| {
            Ok((
                render::render(c.doc(x)?, 0, 700, true)?,
                render::render(c.doc(y)?, 0, 700, true)?,
            ))
        })
        .unwrap();
    // The line of text high on the page, far from the mark.
    let dark = |p: &render::Pixels| -> usize {
        (90 * p.w as usize..120 * p.w as usize)
            .filter(|i| p.bgrx[i * 4] < 140)
            .count()
    };
    assert!(
        dark(&a) > 100 && dark(&b) * 10 > dark(&a) * 6,
        "{} then {}",
        dark(&a),
        dark(&b)
    );
    s().close(x);
    s().close(y);
}

/// Every open document has a number of its own, also when text recognition runs twice at once.
#[test]
fn numbers_of_open_documents_never_repeat() {
    use paperwright_lib::engine::render::job_key;
    let two = Sessions::new(s().renderer.clone());
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(fixture("form.pdf"), dir.path().join("f.pdf")).unwrap();
    let a = s().open_file(&dir.path().join("f.pdf"), None).unwrap();
    let b = two.open_file(&dir.path().join("f.pdf"), None).unwrap();
    assert_ne!(a.key, b.key);
    assert_ne!(job_key(), job_key());
    s().close(a.key);
    two.close(b.key);
}
