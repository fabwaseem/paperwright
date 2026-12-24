// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! "Is this safe to send?" Finds what a reader of the file could dig out although no page shows it.
use crate::core::geom::Rect;
use crate::core::redact::Region;
use crate::core::search::{self, Personal};
use crate::core::{leaks, pdfutil as pu, tools};
use crate::engine::jobs::{Progress, check};
use crate::engine::render::{self, DocKey, Lane, PageText};
use crate::engine::session::Sessions;
use crate::error::Res;
use pdfium_render::prelude::PdfDocument;
use serde::Serialize;
use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// Under something dark, such as a drawn black box.
    Covered,
    /// The same colour as what is around it, or under something light.
    Blank,
    /// Beyond the edge of the page.
    Outside,
}

/// Words that can be copied out of the page although nobody can see them.
#[derive(Debug, Clone, Serialize)]
pub struct Unseen {
    pub text: String,
    pub why: Why,
    pub regions: Vec<Region>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Versions {
    pub count: usize,
    /// Lines that an earlier version has and this one does not.
    pub lost: usize,
    pub samples: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Visible {
    pub kind: Personal,
    pub count: usize,
    pub pages: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Findings {
    pub unseen: Vec<Unseen>,
    /// All of them, also when the list above was cut short.
    pub unseen_count: usize,
    pub versions: Versions,
    pub files: Vec<String>,
    pub scripts: usize,
    pub details: Vec<[String; 2]>,
    pub xmp: bool,
    /// Photos with camera details, and those that say where they were taken.
    pub photos: usize,
    pub places: usize,
    pub layers: usize,
    pub comments: usize,
    pub hidden_comments: usize,
    /// Pages that are pictures without readable text.
    pub scans: Vec<usize>,
    /// Personal details in plain sight.
    pub visible: Vec<Visible>,
}

const MOST: usize = 500;
/// Channel difference, of 255, that an eye would hardly notice.
const FAINT: u8 = 18;

struct Look {
    unseen: Vec<Unseen>,
    text: PageText,
    scan: bool,
}

/// The lowest and highest value per colour in an area, ignoring a few stray pixels, and the middle brightness.
fn spread(img: &render::Pixels, (x0, y0, x1, y1): (usize, usize, usize, usize)) -> (u8, u8) {
    let mut most = 0;
    let mut bright = 0u32;
    for ch in 0..3 {
        let mut v: Vec<u8> = Vec::with_capacity((x1 - x0) * (y1 - y0));
        for y in y0..y1 {
            v.extend((x0..x1).filter_map(|x| img.bgrx.get((y * img.w as usize + x) * 4 + ch)));
        }
        if v.is_empty() {
            return (0, 255);
        }
        v.sort_unstable();
        let cut = v.len() / 33;
        most = most.max(v[v.len() - 1 - cut] - v[cut]);
        bright += u32::from(v[v.len() / 2]);
    }
    (most, (bright / 3) as u8)
}

/// Compare the letters a program can read with the picture a person sees.
/// It does not matter how something was hidden: a letter whose spot is one flat colour is not visible.
fn unseen(
    t: &PageText,
    img: &render::Pixels,
    page: &Rect,
    rot: i64,
    pictures: &[Rect],
    n: usize,
) -> Vec<Unseen> {
    let (w, h) = (f64::from(img.w), f64::from(img.h));
    let mut out: Vec<Unseen> = Vec::new();
    let mut run: Option<(usize, usize, usize, Why)> = None;
    let mut close = |run: &mut Option<(usize, usize, usize, Why)>| {
        if let Some((a, b, letters, why)) = run.take()
            && letters >= 3
        {
            // A box often misses the edge of the first or last letter. Half a name is still a name.
            let ink = |i: usize| {
                t.text
                    .get(i)
                    .is_some_and(|c| c.chars().any(char::is_alphanumeric))
            };
            let (mut a, mut b) = (a, b);
            for _ in 0..2 {
                if ink(a) && a > 0 && ink(a - 1) {
                    a -= 1;
                }
                if ink(b) && ink(b + 1) {
                    b += 1;
                }
            }
            let text = t.text[a..=b]
                .concat()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            out.push(Unseen {
                text,
                why,
                regions: search::rects(t, a..b + 1)
                    .into_iter()
                    .map(|rect| Region { page: n, rect })
                    .collect(),
            });
        }
    };
    for (i, (c, b)) in t.text.iter().zip(t.boxes.as_chunks::<4>().0).enumerate() {
        if !c.chars().any(char::is_alphanumeric) {
            continue;
        }
        let r = Rect::new(
            f64::from(b[0]),
            f64::from(b[1]),
            f64::from(b[2]),
            f64::from(b[3]),
        );
        if r.w() <= 0.0 || r.h() <= 0.0 {
            continue;
        }
        let (p, q) = (
            render::on_view(page, rot, r.x0, r.y1),
            render::on_view(page, rot, r.x1, r.y0),
        );
        let (x0, x1) = (p.0.min(q.0) * w, p.0.max(q.0) * w);
        let (top, bottom) = (p.1.min(q.1) * h, p.1.max(q.1) * h);
        let why = if x1 <= 0.0 || x0 >= w || bottom <= 0.0 || top >= h {
            Some(Why::Outside)
        } else {
            // Every letter has ink between its foot and half its height. A box drawn over the
            // letters may stop short of the full line, so only this band counts.
            let (y0, y1) = (top + (bottom - top) * 0.44, top + (bottom - top) * 0.76);
            let area = (
                x0.max(0.0) as usize,
                y0.max(0.0) as usize,
                (x1.ceil().min(w)) as usize,
                (y1.ceil().max(y0 + 1.0).min(h)) as usize,
            );
            let (contrast, bright) = spread(img, area);
            let over = pictures
                .iter()
                .any(|x| x.has_point((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0));
            match contrast {
                0..=FAINT if bright < 90 => Some(Why::Covered),
                // The text layer of a scan lies over the picture of the words and never fits perfectly.
                0..=FAINT if !over => Some(Why::Blank),
                _ => None,
            }
        };
        match (why, &mut run) {
            (Some(w), Some((_, end, letters, was))) if *was == w => {
                (*end, *letters) = (i, *letters + 1)
            }
            (Some(w), _) => {
                close(&mut run);
                run = Some((i, i, 1, w));
            }
            (None, _) => close(&mut run),
        }
    }
    close(&mut run);
    out
}

fn look(d: &PdfDocument<'static>, n: usize) -> Res<Look> {
    let text = render::text(d, n)?;
    let (page, rot) = render::frame(d, n)?;
    let pictures = render::pictures(d, n)?;
    let letters = text
        .text
        .iter()
        .filter(|c| c.chars().any(char::is_alphanumeric))
        .count();
    let unseen = if letters == 0 {
        vec![]
    } else {
        unseen(
            &text,
            &render::render(d, n, 1400, true)?,
            &page,
            rot,
            &pictures,
            n,
        )
    };
    let covered: f64 = pictures.iter().map(|p| p.w() * p.h()).fold(0.0, f64::max);
    Ok(Look {
        unseen,
        scan: letters < 12 && covered > page.w() * page.h() * 0.4,
        text,
    })
}

fn lines(s: &str) -> impl Iterator<Item = String> {
    s.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| l.chars().filter(|c| c.is_alphanumeric()).count() >= 3)
}

/// Words that can still be read in earlier states of the file but not in the current one.
fn earlier(s: &Sessions, key: DocKey, now: &BTreeSet<String>, stop: &AtomicBool) -> Res<Versions> {
    let Some((bytes, pw)) = s.on_disk(key)? else {
        return Ok(Versions::default());
    };
    let ends = leaks::earlier_versions(&bytes);
    let mut v = Versions {
        count: ends.len(),
        ..Default::default()
    };
    let mut seen = BTreeSet::new();
    for end in ends.iter().rev().take(4) {
        check(stop)?;
        // An old state that cannot be opened by itself is still counted above.
        let old = s
            .renderer
            .with_temp(Lane::Background, bytes[..*end].to_vec(), pw.clone(), |d| {
                let mut all = Vec::new();
                for i in 0..(d.pages().len() as usize).min(300) {
                    all.extend(lines(&render::plain_text(d, i)?));
                }
                Ok(all)
            });
        for l in old.unwrap_or_default() {
            if !now.contains(&l) && seen.insert(l.clone()) {
                v.lost += 1;
                if v.samples.len() < 6 {
                    v.samples.push(l.chars().take(90).collect());
                }
            }
        }
    }
    Ok(v)
}

pub fn inspect(
    s: &Sessions,
    key: DocKey,
    stop: &AtomicBool,
    tick: &dyn Fn(Progress),
) -> Res<Findings> {
    let n = s.state(key)?.opened.pages.len();
    let kinds = [
        Personal::Email,
        Personal::Phone,
        Personal::Card,
        Personal::Iban,
        Personal::NationalId,
    ];
    let mut f = Findings::default();
    let mut now = BTreeSet::new();
    for i in 0..n {
        check(stop)?;
        if i % 4 == 0 {
            tick(Progress {
                done: i,
                total: n,
                note: format!("Page {} of {n}", i + 1),
            });
        }
        let (l, plain) = s.renderer.run(Lane::Background, move |c| {
            let d = c.doc(key)?;
            Ok((look(d, i)?, render::plain_text(d, i)?))
        })?;
        now.extend(lines(&plain));
        f.unseen_count += l.unseen.len();
        let room = MOST.saturating_sub(f.unseen.len());
        f.unseen.extend(l.unseen.into_iter().take(room));
        if l.scan {
            f.scans.push(i);
        }
        let found = search::personal(&l.text, i, &kinds);
        for k in kinds {
            let c = found.iter().filter(|h| h.kind == Some(k)).count();
            if c > 0 {
                match f.visible.iter_mut().find(|v| v.kind == k) {
                    Some(v) => (v.count, v.pages) = (v.count + c, v.pages + 1),
                    None => f.visible.push(Visible {
                        kind: k,
                        count: c,
                        pages: 1,
                    }),
                }
            }
        }
    }
    s.read(key, |d| {
        (f.files, f.scripts) = leaks::passengers(d);
        f.details = tools::info(d)
            .into_iter()
            .filter(|x| !x.1.trim().is_empty())
            .map(|(k, v)| [k, v.chars().take(200).collect()])
            .collect();
        f.xmp = leaks::has_xmp(d);
        (f.photos, f.places) = leaks::photo_details(d);
        f.layers = leaks::layers_off(d);
        for p in pu::pages(d) {
            for x in leaks::notes(d, p) {
                f.comments += 1;
                f.hidden_comments += usize::from(x.hidden);
            }
        }
        Ok(())
    })?;
    f.versions = earlier(s, key, &now, stop)?;
    Ok(f)
}
