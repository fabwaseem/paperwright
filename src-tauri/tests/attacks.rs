// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Files made to hurt. Any of them may be refused, but none may crash, hang or slip past a check.
use paperwright_lib::core::geom::Rect;
use paperwright_lib::core::redact::Region;
use paperwright_lib::engine::{
    check, compare, render, render::Lane, render::Renderer, session::Sessions,
};
use paperwright_lib::platform;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

static GO: AtomicBool = AtomicBool::new(false);

fn here(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)
}
/// One engine for both tests, as in the app: PDFium must never run on two threads at once.
fn sessions() -> &'static Sessions {
    static S: std::sync::LazyLock<Sessions> = std::sync::LazyLock::new(|| {
        Sessions::new(Renderer::start(
            here("resources/pdfium").join(platform::PDFIUM),
        ))
    });
    &S
}

/// Everything the app does with a file somebody was sent.
fn handle(s: &Sessions, dir: &std::path::Path, bytes: &[u8], name: &str) -> bool {
    let p = dir.join("in.pdf");
    std::fs::write(&p, bytes).unwrap();
    let d = match s.open_file(&p, None) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{name}: {} {}", e.code, e.message);
            return false;
        }
    };
    let key = d.key;
    let _ = s.renderer.run(Lane::View, move |c| {
        render::render(c.doc(key)?, 0, 300, true)
    });
    let _ = check::inspect(s, key, &GO, &|_| {});
    let side = compare::open(&s.renderer, "a".into(), bytes.to_vec(), None);
    if let Ok(a) = side {
        let v = || compare::Version {
            side: &a,
            bytes,
            password: None,
        };
        let _ = compare::compare(
            &s.renderer,
            &*platform::ocr(),
            &v(),
            &v(),
            None,
            &GO,
            &|_| {},
        );
        s.renderer.close(a.key);
    }
    let out = dir.join("out.pdf");
    let _ = std::fs::remove_file(&out);
    match s.redact(
        key,
        &[Region {
            page: 0,
            rect: Rect::new(60.0, 600.0, 400.0, 780.0),
        }],
        &out,
    ) {
        Ok(r) => assert_eq!(r.proof.letters_left, 0, "{name}: letters left under a mark"),
        Err(_) => assert!(!out.exists(), "{name}: a failed redaction left a file"),
    }
    s.close(key);
    true
}

/// A PDF put together by hand, so it can break the rules.
fn pdf(objects: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut b = b"%PDF-1.7\n".to_vec();
    let mut at = Vec::new();
    for (n, o) in objects {
        at.push((*n, b.len()));
        b.extend(format!("{n} 0 obj\n").bytes());
        b.extend(o);
        b.extend(b"\nendobj\n");
    }
    let x = b.len();
    let max = objects.iter().map(|o| o.0).max().unwrap_or(0) + 1;
    b.extend(format!("xref\n0 {max}\n0000000000 65535 f \n").bytes());
    for n in 1..max {
        match at.iter().find(|a| a.0 == n) {
            Some((_, o)) => b.extend(format!("{o:010} 00000 n \n").bytes()),
            None => b.extend(b"0000000000 65535 f \n"),
        }
    }
    b.extend(format!("trailer\n<< /Size {max} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n").bytes());
    b
}
fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    [
        format!("<< {dict} /Length {} >>\nstream\n", data.len()).as_bytes(),
        data,
        b"\nendstream",
    ]
    .concat()
}
fn page(size: &str, resources: &str, content: Vec<u8>) -> Vec<(u32, Vec<u8>)> {
    vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
        (3, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {size}] /Resources << {resources} >> /Contents 4 0 R >>").into_bytes()),
        (4, content),
        (5, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec()),
    ]
}

#[test]
fn files_built_to_exhaust_are_survived() {
    let s = sessions();
    let dir = tempfile::tempdir().unwrap();
    let text = b"BT /F 12 Tf 72 700 Td (secret) Tj ET".to_vec();
    let font = "/Font << /F 5 0 R >>";
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    let block = vec![b' '; 1 << 20];
    for _ in 0..700 {
        std::io::Write::write_all(&mut z, &block).unwrap();
    }
    let bomb = z.finish().unwrap();
    let deep = |a: &str, b: &str| [a.repeat(60_000), b.repeat(60_000)].concat();
    let mut looped = page("612 792", "/XObject << /X 6 0 R >>", stream("", b"/X Do"));
    looped.push((6, stream("/Type /XObject /Subtype /Form /BBox [0 0 600 700] /Resources << /XObject << /X 6 0 R >> /Font << /F 5 0 R >> >>", b"/X Do BT /F 12 Tf 72 650 Td (inner) Tj ET")));
    let mut circle = page("612 792", font, stream("", &text));
    circle[1].1 = b"<< /Type /Pages /Kids [3 0 R 2 0 R] /Count 2 >>".to_vec();
    let mut many = page("612 792", font, stream("", &text));
    many[1].1 = b"<< /Type /Pages /Kids [3 0 R] /Count 2000000000 >>".to_vec();
    let mut picture = page(
        "612 792",
        "/XObject << /X 6 0 R >>",
        stream("", b"q 500 0 0 500 50 200 cm /X Do Q"),
    );
    picture.push((6, stream("/Type /XObject /Subtype /Image /Width 100000 /Height 100000 /BitsPerComponent 8 /ColorSpace /DeviceRGB", b"abc")));
    let cases: Vec<(&str, Vec<u8>)> = vec![
        (
            "700 MB of blanks in one stream",
            pdf(&page(
                "612 792",
                font,
                stream("/Filter /FlateDecode", &bomb),
            )),
        ),
        (
            "60,000 nested states",
            pdf(&page(
                "612 792",
                font,
                stream("", deep("q ", "Q ").as_bytes()),
            )),
        ),
        (
            "60,000 nested arrays",
            pdf(&page(
                "612 792",
                font,
                stream("", deep("[", "]").as_bytes()),
            )),
        ),
        (
            "nested arrays in an object",
            pdf(&[
                page("612 792", font, stream("", &text)),
                vec![(6, deep("[", "]").into_bytes())],
            ]
            .concat()),
        ),
        ("a form that draws itself", pdf(&looped)),
        ("a page tree that contains itself", pdf(&circle)),
        ("two billion pages", pdf(&many)),
        (
            "a page the size of a city",
            pdf(&page("99999999 99999999", font, stream("", &text))),
        ),
        (
            "a page without a size",
            pdf(&page("0 0", font, stream("", &text))),
        ),
        (
            "sizes that are not numbers",
            pdf(&page("1e999 -1e999", font, stream("", &text))),
        ),
        ("a picture of 30 gigabytes", pdf(&picture)),
        ("an empty file", vec![]),
        ("only a header", b"%PDF-1.7".to_vec()),
    ];
    for (name, bytes) in cases {
        let t = Instant::now();
        let opened = handle(s, dir.path(), &bytes, name);
        let took = t.elapsed();
        eprintln!(
            "{name}: {} in {took:?}",
            if opened { "opened" } else { "refused" }
        );
        assert!(took < Duration::from_secs(120), "{name} took {took:?}");
        // The engine is still there for the next file.
        assert!(
            handle(
                s,
                dir.path(),
                &pdf(&page("612 792", font, stream("", &text))),
                "plain"
            ),
            "{name} broke the engine"
        );
    }
}

#[test]
fn damaged_copies_never_crash_the_app() {
    let s = sessions();
    let dir = tempfile::tempdir().unwrap();
    // A small fixed generator, so a failure can be repeated.
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    let mut opened = 0;
    let mut total = 0;
    for f in [
        "curves.pdf",
        "form.pdf",
        "leaky.pdf",
        "locked.pdf",
        "tricky.pdf",
    ] {
        let good = std::fs::read(here("tests/fixtures").join(f)).unwrap();
        for round in 0..24 {
            let mut b = good.clone();
            for _ in 0..1 + next(12) {
                let at = next(b.len());
                match next(5) {
                    0 => b[at] = next(256) as u8,
                    1 => b[at] ^= 1 << next(8),
                    2 => b.truncate(b.len() - next(b.len() / 8)),
                    3 => {
                        // Swap a digit, which sends references and lengths astray.
                        if let Some(i) = b[at..].iter().position(u8::is_ascii_digit) {
                            b[at + i] = b'0' + next(10) as u8;
                        }
                    }
                    _ => {
                        let end = (at + next(400)).min(b.len());
                        let part = b[at..end].to_vec();
                        let to = next(b.len());
                        b.splice(to..to, part);
                    }
                }
            }
            total += 1;
            opened += usize::from(handle(s, dir.path(), &b, &format!("{f} round {round}")));
        }
    }
    eprintln!("{opened} of {total} damaged files still opened");
    assert!(
        opened > 0
            && handle(
                s,
                dir.path(),
                &std::fs::read(here("tests/fixtures/lease.pdf")).unwrap(),
                "lease"
            )
    );
}
