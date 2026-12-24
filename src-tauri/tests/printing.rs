// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Prints for real, but only ever to "Microsoft Print to PDF" and into `.fixtures/printed`.
//! Nothing here may reach a physical printer or change the default one.
#![cfg(windows)]
use paperwright_lib::core::annots::{self, Kind, SignatureArt, Spec};
use paperwright_lib::core::geom::Rect;
use paperwright_lib::core::{forms, pdfutil as pu, tools};
use paperwright_lib::engine::print::{self, Parity, PrintSystem, Scale, Setup, Sheet, Sides, Turn};
use paperwright_lib::engine::render::{self, Lane, Pixels, Renderer};
use paperwright_lib::engine::session::Sessions;
use paperwright_lib::error::Res;
use paperwright_lib::platform::{self, standin::Standin};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

const VIRTUAL: &str = "Microsoft Print to PDF";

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
fn out(n: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.fixtures/printed");
    std::fs::create_dir_all(&d).unwrap();
    let p = d.canonicalize().unwrap().join(n);
    let _ = std::fs::remove_file(&p);
    PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))
}
fn setup() -> Setup {
    Setup {
        printer: VIRTUAL.into(),
        copies: 1,
        collate: true,
        pages: vec![],
        parity: Parity::All,
        color: true,
        sides: Sides::One,
        paper: Some(9),
        turn: Turn::Auto,
        scale: Scale::Fit,
    }
}
fn sizes(key: u32) -> Vec<[f32; 2]> {
    s().state(key).unwrap().opened.pages
}
/// None when this computer has no virtual printer.
fn printer() -> Option<(Box<dyn PrintSystem>, MutexGuard<'static, ()>)> {
    // One job at a time, so a job left in the queue is the fault of the test that sees it.
    static ONE: Mutex<()> = Mutex::new(());
    let turn = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let p = platform::printing();
    let all = p.printers().unwrap();
    all.iter().find(|x| x.name == VIRTUAL && x.to_file)?;
    Some((p, turn))
}
fn run(
    sys: &dyn PrintSystem,
    key: u32,
    set: &Setup,
    to: &Path,
    stop: &AtomicBool,
    tick: &dyn Fn(usize, usize),
) -> Res<print::Printed> {
    assert_eq!(
        set.printer, VIRTUAL,
        "tests may only use the virtual printer"
    );
    let c = print::prepare(s(), key)?;
    let r = print::print(
        sys,
        &s().renderer,
        &c,
        &sizes(key),
        "Paperwright test",
        set,
        Some(to),
        stop,
        &|p| tick(p.done, p.total),
    );
    s().renderer.close(c.key);
    r
}
fn go(sys: &dyn PrintSystem, key: u32, set: &Setup, name: &str) -> u32 {
    let to = out(name);
    run(sys, key, set, &to, &AtomicBool::new(false), &|_, _| {}).unwrap();
    s().open_file(&to, None).unwrap().key
}
fn picture(key: u32, page: usize, width: u32) -> Pixels {
    s().renderer
        .run(Lane::Normal, move |c| {
            render::proof(c.doc(key)?, page, width)
        })
        .unwrap()
}

/// The page must fit best exactly where it belongs, and no other page may fit as well.
fn matches(
    original: (u32, usize),
    printed: (u32, usize),
    sheet: &Sheet,
    scale: Scale,
    grey: bool,
    what: &str,
) {
    let k = 800.0 / sheet.w;
    let z = sizes(original.0)[original.1];
    let at = print::place([f64::from(z[0]), f64::from(z[1])], sheet, scale);
    let paper = sizes(printed.0)[printed.1];
    assert!(
        (f64::from(paper[0]) - sheet.w).abs() < 1.5 && (f64::from(paper[1]) - sheet.h).abs() < 1.5,
        "paper {paper:?} is not {sheet:?}"
    );
    let (a, b) = (
        picture(original.0, original.1, (at.w * k).round() as u32),
        picture(printed.0, printed.1, 800),
    );
    let from = ((at.x * k).round() as i64, (at.y * k).round() as i64);
    let near = |dx, dy| compare(&a, &b, (from.0 + dx, from.1 + dy), grey);
    let (worst, mean) = near(0, 0);
    println!("{what} worst {worst:.1} mean {mean:.3}");
    assert!(
        mean < 3.0,
        "{what} differs: worst {worst:.1} mean {mean:.3}"
    );
    for s in [(2, 0), (-2, 0), (0, 2), (0, -2)] {
        assert!(near(s.0, s.1).1 > mean, "{what} is off by {s:?}");
    }
    let all = sizes(original.0);
    let other = (original.1 + 1) % all.len();
    if other != original.1 && all[other] == all[original.1] {
        assert!(
            compare(&picture(original.0, other, a.w), &b, from, grey).1 > mean,
            "{what} could be another page"
        );
    }
}

/// Compare in cells of 4 by 4 pixels, so that different smoothing of letters hardly counts.
/// `from` is where the corner of the original lies on the paper. Returns the worst and mean cell.
fn compare(a: &Pixels, b: &Pixels, (ox, oy): (i64, i64), grey: bool) -> (f64, f64) {
    let look = |p: &Pixels, x: i64, y: i64| -> [f64; 3] {
        if x < 0 || y < 0 || x >= i64::from(p.w) || y >= i64::from(p.h) {
            return [255.0; 3];
        }
        let i = (y as usize * p.w as usize + x as usize) * 4;
        [0, 1, 2].map(|c| f64::from(p.bgrx[i + c]))
    };
    let (mut worst, mut sum, mut n) = (0.0f64, 0.0, 0.0);
    for cy in 0..i64::from(b.h) / 4 {
        for cx in 0..i64::from(b.w) / 4 {
            let mut d = [0.0; 3];
            for (x, y) in (0..16).map(|i| (cx * 4 + i % 4, cy * 4 + i / 4)) {
                let mut o = look(a, x - ox, y - oy);
                if grey {
                    o = [o[2] * 0.299 + o[1] * 0.587 + o[0] * 0.114; 3];
                }
                let q = look(b, x, y);
                (0..3).for_each(|c| d[c] += (o[c] - q[c]) / 16.0);
            }
            let e = d.iter().map(|v| v.abs()).fold(0.0, f64::max);
            worst = worst.max(e);
            sum += e;
            n += 1.0;
        }
    }
    (worst, sum / n)
}

#[test]
fn printed_pages_match_the_originals() {
    let Some((sys, _turn)) = printer() else {
        return eprintln!("skipped: no virtual printer");
    };
    let before = sys
        .printers()
        .unwrap()
        .into_iter()
        .find(|p| p.default)
        .map(|p| p.name);
    for name in [
        "lease.pdf",
        "rotated.pdf",
        "scan.pdf",
        "curves.pdf",
        "tricky.pdf",
    ] {
        let d = s().open_file(&fixture(name), None).unwrap();
        for (scale, tag) in [
            (Scale::Fit, "fit"),
            (Scale::Actual, "actual"),
            (Scale::Custom { percent: 60.0 }, "60"),
        ] {
            let set = Setup { scale, ..setup() };
            let k = go(&*sys, d.key, &set, &format!("{tag}-{name}"));
            let n = sizes(d.key).len();
            assert_eq!(sizes(k).len(), n, "{name}");
            for i in 0..n {
                let z = sizes(d.key)[i];
                let sheet = sys.sheet(&set, z[0] > z[1]).unwrap();
                matches(
                    (d.key, i),
                    (k, i),
                    &sheet,
                    scale,
                    false,
                    &format!("{name} {tag} page {}", i + 1),
                );
            }
            s().close(k);
        }
    }
    assert_eq!(
        before,
        sys.printers()
            .unwrap()
            .into_iter()
            .find(|p| p.default)
            .map(|p| p.name),
        "the default printer changed"
    );
}

#[test]
fn comments_fields_and_signatures_print() {
    let Some((sys, _turn)) = printer() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("form.pdf");
    std::fs::copy(fixture("form.pdf"), &p).unwrap();
    let k = s().open_file(&p, None).unwrap().key;
    let blank = picture(k, 0, 800).bgrx;
    let f = s().read(k, |d| Ok(forms::list(d))).unwrap();
    let id = f[0].id.clone();
    s().edit(k, "Fill", |d| {
        forms::set(d, annots::parse_id(&id)?, "Rosalind")
    })
    .unwrap();
    let spec: Spec = serde_json::from_value(serde_json::json!({"kind":"rect","rect":{"x0":60.0,"y0":80.0,"x1":240.0,"y1":150.0},"quads":[],"points":[],"color":[0.9,0.1,0.1],"fill":[1.0,0.9,0.2],"width":4.0,"opacity":1.0,"text":"","fontSize":12.0})).unwrap();
    assert_eq!(spec.kind, Kind::Rect);
    s().edit(k, "Draw", |d| annots::create(d, 0, &spec))
        .unwrap();
    s().edit(k, "Sign", |d| {
        annots::place_signature(
            d,
            0,
            Rect::new(300., 80., 500., 150.),
            &SignatureArt::Typed {
                text: "R. Ashgrove".into(),
                style: 1,
            },
            [0., 0., 0.6],
        )
    })
    .unwrap();
    assert_ne!(blank, picture(k, 0, 800).bgrx);
    let out = go(&*sys, k, &setup(), "marked.pdf");
    let sheet = sys.sheet(&setup(), false).unwrap();
    matches((k, 0), (out, 0), &sheet, Scale::Fit, false, "marked form");
    // And each of them on its own, so a missing one cannot hide in the average.
    let (px, at) = (
        picture(out, 0, 800),
        print::place(sizes(k)[0].map(f64::from), &sheet, Scale::Fit),
    );
    let (z, u) = (sizes(k)[0], 800.0 / sheet.w);
    let count = |r: [f64; 4], ink: &dyn Fn(&[u8]) -> bool| {
        let m = at.w / f64::from(z[0]);
        let (x0, x1) = ((at.x + r[0] * m) * u, (at.x + r[2] * m) * u);
        let (y0, y1) = (
            (at.y + (f64::from(z[1]) - r[3]) * m) * u,
            (at.y + (f64::from(z[1]) - r[1]) * m) * u,
        );
        (y0 as usize..y1 as usize)
            .flat_map(|y| (x0 as usize..x1 as usize).map(move |x| (y * 800 + x) * 4))
            .filter(|i| ink(&px.bgrx[*i..i + 4]))
            .count()
    };
    assert!(
        count([60., 80., 240., 150.], &|c| c[0] < 120
            && c[1] > 180
            && c[2] > 200)
            > 5000,
        "the yellow box is missing"
    );
    assert!(
        count([300., 80., 500., 150.], &|c| c[2] < 120 && c[0] > 100) > 100,
        "the signature is missing"
    );
    let r = f[0].widgets[0].rect;
    assert!(
        count([r.x0, r.y0, r.x1, r.y1], &|c| c[0] < 110
            && c[1] < 110
            && c[2] < 110)
            > 20,
        "the field value is missing"
    );
}

#[test]
fn grey_range_parity_copies_and_paper() {
    let Some((sys, _turn)) = printer() else {
        return;
    };
    let d = s().open_file(&fixture("lease.pdf"), None).unwrap();
    // Pages 2 to 6, even ones only, grey, A5.
    let set = Setup {
        color: false,
        pages: vec![1, 2, 3, 4, 5],
        parity: Parity::Even,
        paper: Some(11),
        ..setup()
    };
    let k = go(&*sys, d.key, &set, "grey-even-a5.pdf");
    assert_eq!(sizes(k).len(), 3);
    let sheet = sys.sheet(&set, false).unwrap();
    for (n, page) in [1, 3, 5].into_iter().enumerate() {
        matches((d.key, page), (k, n), &sheet, Scale::Fit, true, "grey");
        assert!(
            picture(k, n, 600)
                .bgrx
                .chunks(4)
                .all(|c| c[0].abs_diff(c[1]) < 6 && c[1].abs_diff(c[2]) < 6),
            "colour in a grey print"
        );
    }
    let set = Setup {
        copies: 2,
        pages: vec![0, 1],
        ..setup()
    };
    let k = go(&*sys, d.key, &set, "two-copies.pdf");
    assert_eq!(sizes(k).len(), 4, "two copies of two pages");
    let sheet = sys.sheet(&set, false).unwrap();
    for (n, page) in [0, 1, 0, 1].into_iter().enumerate() {
        matches(
            (d.key, page),
            (k, n),
            &sheet,
            Scale::Fit,
            false,
            &format!("copy order at {n}"),
        );
    }
    let set = Setup {
        turn: Turn::Landscape,
        pages: vec![0],
        ..setup()
    };
    let k = go(&*sys, d.key, &set, "landscape.pdf");
    assert!(sizes(k)[0][0] > sizes(k)[0][1]);
    matches(
        (d.key, 0),
        (k, 0),
        &sys.sheet(&set, true).unwrap(),
        Scale::Fit,
        false,
        "landscape",
    );
    let none = Setup {
        pages: vec![0],
        parity: Parity::Even,
        ..setup()
    };
    assert_eq!(
        run(
            &*sys,
            d.key,
            &none,
            &out("none.pdf"),
            &AtomicBool::new(false),
            &|_, _| {}
        )
        .unwrap_err()
        .code,
        "no_pages"
    );
}

#[test]
fn stopping_a_print_leaves_nothing_behind() {
    let Some((sys, _turn)) = printer() else {
        return;
    };
    let d = s().open_file(&fixture("lease.pdf"), None).unwrap();
    let (stop, to) = (AtomicBool::new(false), out("stopped.pdf"));
    std::fs::write(&to, "an earlier file").unwrap();
    let e = run(&*sys, d.key, &setup(), &to, &stop, &|done, _| {
        if done == 2 {
            stop.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(e.unwrap_err().code, "cancelled");
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert_eq!(
        std::fs::read(&to).unwrap(),
        b"an earlier file",
        "stopping ruined the file that was there"
    );
    assert!(
        !std::fs::read_dir(to.parent().unwrap()).unwrap().any(|f| f
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".printing.")),
        "half a file was left"
    );
    assert_eq!(
        sys.printers()
            .unwrap()
            .iter()
            .find(|p| p.name == VIRTUAL)
            .unwrap()
            .waiting,
        0,
        "a job is stuck in the queue"
    );
}

#[test]
fn protected_files_keep_their_print_limits() {
    let dir = tempfile::tempdir().unwrap();
    for (print, coarse) in [(false, false), (true, true)] {
        let p = dir.path().join(format!("limited-{print}.pdf"));
        let mut d = pu::load(&std::fs::read(fixture("form.pdf")).unwrap(), None).unwrap();
        tools::protect(&mut d, &serde_json::from_value(serde_json::json!({"ownerPassword":"boss","allowPrint":print,"coarsePrint":coarse,"allowCopy":true,"allowEdit":true,"allowAnnotate":true})).unwrap()).unwrap();
        std::fs::write(&p, pu::save(&mut d).unwrap()).unwrap();
        let owner = s().open_file(&p, Some("boss".into())).unwrap();
        assert!(
            owner.opened.can_print && owner.opened.can_print_fine,
            "the owner password lifts the limits"
        );
        s().close(owner.key);
        s().open_file(&p, None).unwrap();
        for round in ["opened", "saved"] {
            let k = s().find(&p).unwrap().key;
            match print::prepare(s(), k) {
                Ok(r) => assert!(print && r.coarse == coarse, "{round}"),
                Err(e) => assert!(!print && e.code == "no_print", "{round}: {e}"),
            }
            if round == "opened" {
                // Saving through the app must not lift the limit.
                let id = s().read(k, |x| Ok(forms::list(x)[0].id.clone())).unwrap();
                s().edit(k, "Fill", |x| forms::set(x, annots::parse_id(&id)?, "A"))
                    .unwrap();
                s().save(k, None, false).unwrap();
                s().close(k);
                s().open_file(&p, None).unwrap();
            }
        }
        s().close(s().find(&p).unwrap().key);
    }
}

#[test]
fn marks_from_other_programs_never_print() {
    let mut d = pu::load(&std::fs::read(fixture("lease.pdf")).unwrap(), None).unwrap();
    let spec: Spec = serde_json::from_value(serde_json::json!({"kind":"rect","rect":{"x0":60.0,"y0":300.0,"x1":400.0,"y1":500.0},"quads":[],"points":[],"color":[0.0,0.0,0.0],"fill":[0.0,0.0,0.0],"width":1.0,"opacity":1.0,"text":"","fontSize":12.0})).unwrap();
    let id = annots::create(&mut d, 0, &spec).unwrap();
    d.get_object_mut(id)
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .set("Subtype", lopdf::Object::Name(b"Redact".to_vec()));
    let k = s()
        .add(None, "marked.pdf".into(), pu::save(&mut d).unwrap(), None)
        .unwrap()
        .key;
    let plain = s().open_file(&fixture("lease.pdf"), None).unwrap().key;
    let r = print::prepare(s(), k).unwrap();
    assert_eq!(r.foreign_marks, 1);
    assert_eq!(
        picture(r.key, 0, 700).bgrx,
        picture(plain, 0, 700).bgrx,
        "an unapplied mark would print as a black box"
    );
}

#[test]
fn failures_are_reported() {
    let d = s().open_file(&fixture("lease.pdf"), None).unwrap();
    let c = print::prepare(s(), d.key).unwrap();
    let bad = Standin {
        names: vec!["Pretend".into()],
        breaks_at: Some(3),
        ..Default::default()
    };
    let seen = std::cell::Cell::new(0);
    let e = print::print(
        &bad,
        &s().renderer,
        &c,
        &sizes(d.key),
        "t",
        &setup(),
        None,
        &AtomicBool::new(false),
        &|p| seen.set(p.done),
    )
    .unwrap_err();
    assert_eq!((e.code, seen.get()), ("print_failed", 2));
    let sys = platform::printing();
    let gone = Setup {
        printer: "No Such Printer 4711".into(),
        ..setup()
    };
    assert_eq!(sys.sheet(&gone, false).unwrap_err().code, "printer_gone");
    assert_eq!(
        sys.abilities("No Such Printer 4711").unwrap_err().code,
        "printer_gone"
    );
}

/// Slow and large, so it runs only when asked for: `cargo test --test printing -- --ignored`.
#[test]
#[ignore]
fn a_thousand_pages_print_in_steady_memory() {
    let Some((sys, _turn)) = printer() else {
        return;
    };
    let d = s()
        .open_file(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../.fixtures/thousand.pdf"),
            None,
        )
        .unwrap();
    // PRINTED=1 checks the file from the last run without printing it again.
    let again = std::env::var_os("PRINTED").is_some();
    let (from, peak) = (
        std::time::Instant::now(),
        std::cell::Cell::new((0u64, 0u64)),
    );
    if !again {
        run(
            &*sys,
            d.key,
            &setup(),
            &out("thousand.pdf"),
            &AtomicBool::new(false),
            &|n, _| {
                if n % 20 == 0 {
                    let m = memory();
                    let p = peak.get();
                    peak.set(if n == 40 { (m, m) } else { (p.0, p.1.max(m)) });
                }
            },
        )
        .unwrap();
    }
    println!(
        "1000 pages in {:?}; private memory after 40 pages {} MB, highest {} MB",
        from.elapsed(),
        peak.get().0 >> 20,
        peak.get().1 >> 20
    );
    let k = s().open_file(&out_path("thousand.pdf"), None).unwrap().key;
    assert_eq!(sizes(k).len(), sizes(d.key).len());
    let sheet = sys.sheet(&setup(), false).unwrap();
    for i in [0, 499, 999] {
        matches(
            (d.key, i),
            (k, i),
            &sheet,
            Scale::Fit,
            false,
            &format!("page {}", i + 1),
        );
    }
    assert!(
        again || peak.get().1 < peak.get().0 + (150 << 20),
        "memory grows with the document"
    );
}
fn out_path(n: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.fixtures/printed")
        .join(n)
}
fn memory() -> u64 {
    let o = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!(
                "(Get-Process -Id {}).PrivateMemorySize64",
                std::process::id()
            ),
        ])
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap()
}
