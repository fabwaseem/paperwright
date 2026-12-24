// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Printing: which page lands where, in which order, and the job itself.
//! Pages are drawn a strip at a time, so memory does not grow with the document.
use crate::core::pdfutil as pu;
use crate::engine::jobs::{Progress, check};
use crate::engine::render::{self, DocKey, Lane, Piece, Renderer};
use crate::engine::session::Sessions;
use crate::error::{AppError, Res};
use lopdf::Object;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sides {
    One,
    /// Two-sided, turning like a book.
    Long,
    /// Two-sided, turning like a notepad.
    Short,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Turn {
    /// Each page decides for itself.
    Auto,
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Parity {
    All,
    Odd,
    Even,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Scale {
    Fit,
    Actual,
    Custom { percent: f64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub printer: String,
    pub copies: u32,
    pub collate: bool,
    /// Zero-based, in the order asked for. Empty means every page.
    pub pages: Vec<usize>,
    pub parity: Parity,
    pub color: bool,
    pub sides: Sides,
    /// Windows paper number. None is the printer's own default.
    pub paper: Option<i16>,
    pub turn: Turn,
    pub scale: Scale,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Printer {
    pub name: String,
    pub default: bool,
    /// Why it may not print right now: "offline", "paused", "paper" and so on. None is ready.
    pub trouble: Option<&'static str>,
    pub waiting: u32,
    /// Writes a file, and must be told where.
    pub to_file: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paper {
    pub id: i16,
    pub name: String,
    /// Points, upright.
    pub w: f64,
    pub h: f64,
}

/// What a printer can do.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Abilities {
    pub color: bool,
    pub two_sided: bool,
    pub copies: u32,
    pub collate: bool,
    pub papers: Vec<Paper>,
    pub paper: Option<i16>,
}

/// One side of paper as the printer sees it. Points, from the top left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub w: f64,
    pub h: f64,
    /// The part ink can reach.
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub dpi_x: f64,
    pub dpi_y: f64,
}

/// Where a page goes on the paper, in points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Part of the page falls where the printer cannot print.
    pub cut: bool,
}

pub trait PrintSystem: Send + Sync {
    fn printers(&self) -> Res<Vec<Printer>>;
    fn abilities(&self, printer: &str) -> Res<Abilities>;
    fn sheet(&self, setup: &Setup, landscape: bool) -> Res<Sheet>;
    /// `copies` is how many the printer itself should make of each side or set.
    fn start(
        &self,
        setup: &Setup,
        copies: u32,
        title: &str,
        output: Option<&Path>,
    ) -> Res<Box<dyn PrintJob>>;
}

/// Dropping a job that was not finished cancels it.
pub trait PrintJob {
    fn begin(&mut self, landscape: bool) -> Res<Sheet>;
    /// `to` is left, top, width and height in printer dots from the corner of the printable area.
    fn draw(&mut self, piece: &Piece, to: [i32; 4]) -> Res<()>;
    fn end(&mut self) -> Res<()>;
    fn finish(self: Box<Self>) -> Res<()>;
}

pub fn place(page: [f64; 2], s: &Sheet, scale: Scale) -> Place {
    let [pw, ph] = page;
    let k = match scale {
        Scale::Fit => (s.width / pw).min(s.height / ph),
        Scale::Actual => 1.0,
        Scale::Custom { percent } => percent.clamp(1.0, 1000.0) / 100.0,
    };
    let (w, h) = (pw * k, ph * k);
    // Fitted pages sit in the middle of what can be printed, others in the middle of the paper.
    let (x, y) = if scale == Scale::Fit {
        (s.left + (s.width - w) / 2.0, s.top + (s.height - h) / 2.0)
    } else {
        ((s.w - w) / 2.0, (s.h - h) / 2.0)
    };
    // Half a point is less than anyone can see.
    let cut = x < s.left - 0.5
        || y < s.top - 0.5
        || x + w > s.left + s.width + 0.5
        || y + h > s.top + s.height + 0.5;
    Place { x, y, w, h, cut }
}

pub fn chosen(setup: &Setup, total: usize) -> Vec<usize> {
    let all: Vec<usize> = if setup.pages.is_empty() {
        (0..total).collect()
    } else {
        setup.pages.iter().copied().filter(|p| *p < total).collect()
    };
    all.into_iter()
        .filter(|p| match setup.parity {
            Parity::All => true,
            Parity::Odd => p % 2 == 0,
            Parity::Even => p % 2 == 1,
        })
        .collect()
}

/// Every side to print in order, `None` being left blank, and the copies left to the printer.
/// Printers that cannot make copies get each one sent. Two-sided copies always start on a new sheet.
pub fn order(pages: &[usize], setup: &Setup, can: &Abilities) -> (Vec<Option<usize>>, u32) {
    let copies = setup.copies.clamp(1, 999);
    let two = setup.sides != Sides::One && can.two_sided;
    let list: Vec<Option<usize>> = pages.iter().copied().map(Some).collect();
    if copies == 1 || (can.copies >= copies && (!setup.collate || can.collate)) {
        return (list, copies);
    }
    let step = if two { 2 } else { 1 };
    let mut out = Vec::new();
    let mut push = |part: &[Option<usize>]| {
        out.extend_from_slice(part);
        if two && part.len() % 2 == 1 {
            out.push(None);
        }
    };
    if setup.collate {
        (0..copies).for_each(|_| push(&list));
    } else {
        list.chunks(step)
            .for_each(|c| (0..copies).for_each(|_| push(c)));
    }
    if out.last() == Some(&None) {
        out.pop();
    }
    (out, 1)
}

pub fn landscape(turn: Turn, page: [f64; 2]) -> bool {
    match turn {
        Turn::Auto => page[0] > page[1],
        Turn::Portrait => false,
        Turn::Landscape => true,
    }
}

/// A private copy of the document that preview and paper are both made from.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ready {
    pub key: DocKey,
    /// Redaction marks left in the file by another program. They are not printed.
    pub foreign_marks: usize,
    /// The author only allows a coarse print.
    pub coarse: bool,
}

const COPIES_FROM: u32 = 0x4000_0000;

pub fn prepare(s: &Sessions, key: DocKey) -> Res<Ready> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(COPIES_FROM);
    let state = s.state(key)?;
    if !state.opened.can_print {
        return Err(AppError::new(
            "no_print",
            "The author of this PDF does not allow printing.",
            "Open it with the owner password to lift this limit.",
        ));
    }
    let (mut bytes, password) = s.bytes(key)?;
    let is_mark = |o: &Object| {
        pu::as_dict(o).is_some_and(|d| {
            d.get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"Redact")
        })
    };
    let foreign = s
        .read(key, |d| {
            Ok(d.objects
                .iter()
                .filter(|(_, o)| is_mark(o))
                .map(|(i, _)| *i)
                .collect::<Vec<_>>())
        })
        .unwrap_or_default();
    let mut password = password;
    if !foreign.is_empty() {
        let (mut d, _, _) = s.snapshot(key)?;
        for i in &foreign {
            // Hidden, not deleted, so nothing that points at the mark breaks.
            if let Some(Object::Dictionary(x)) = d.objects.get_mut(i) {
                x.set("F", 2);
            }
        }
        bytes = std::sync::Arc::new(pu::save(&mut d)?);
        password = None;
    }
    let copy = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    s.renderer.open(copy, (*bytes).clone(), password)?;
    Ok(Ready {
        key: copy,
        foreign_marks: foreign.len(),
        coarse: !state.opened.can_print_fine,
    })
}

pub fn is_copy(key: DocKey) -> bool {
    (COPIES_FROM..0x8000_0000).contains(&key)
}

/// Sharpest picture sent. Finer than this no office printer shows.
const DPI: f64 = 600.0;
/// Long jobs use less, which keeps the print queue on disk to a reasonable size.
const DPI_LONG: f64 = 300.0;
const LONG: usize = 60;
/// For files whose author only allows a low quality print.
const COARSE: f64 = 150.0;
/// Pixels per strip, about 12 MB.
const STRIP: f64 = 4e6;

/// Send one page to a side that has begun.
#[allow(clippy::too_many_arguments)]
fn send(
    r: &Renderer,
    key: DocKey,
    page: usize,
    size: [f64; 2],
    s: &Sheet,
    setup: &Setup,
    limit: f64,
    job: &mut dyn PrintJob,
    stop: &AtomicBool,
) -> Res<()> {
    let p = place(size, s, setup.scale);
    let (rx, ry) = (s.dpi_x.min(limit) / 72.0, s.dpi_y.min(limit) / 72.0);
    let (full_w, full_h) = ((p.w * rx).round().max(1.0), (p.h * ry).round().max(1.0));
    // The part of the page picture that lands on printable paper.
    let clip = |at: f64, from: f64, len: f64, r: f64, full: f64| {
        let a = ((from - at) * r).floor().clamp(0.0, full);
        (a, ((from + len - at) * r).ceil().clamp(a, full))
    };
    let (x0, x1) = clip(p.x, s.left, s.width, rx, full_w);
    let (y0, y1) = clip(p.y, s.top, s.height, ry, full_h);
    if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
        return Ok(());
    }
    let rows = (STRIP / (x1 - x0)).floor().max(16.0);
    let dot = |v: f64, at: f64, r: f64, from: f64, dpi: f64| {
        ((at + v / r - from) / 72.0 * dpi).round() as i32
    };
    let grey = !setup.color;
    let mut y = y0;
    while y < y1 {
        check(stop)?;
        let next = (y + rows).min(y1);
        let (w, h) = ((x1 - x0) as i32, (next - y) as i32);
        let pieces = r.run(Lane::Background, move |c| {
            render::strip(
                c.doc(key)?,
                page,
                [full_w as i32, full_h as i32],
                [x0 as i32, y as i32],
                [w, h],
                grey,
            )
        })?;
        for q in &pieces {
            let (px, py) = (x0 + f64::from(q.x), y + f64::from(q.y));
            let (l, t) = (
                dot(px, p.x, rx, s.left, s.dpi_x),
                dot(py, p.y, ry, s.top, s.dpi_y),
            );
            let (e, b) = (
                dot(px + f64::from(q.w), p.x, rx, s.left, s.dpi_x),
                dot(py + f64::from(q.h), p.y, ry, s.top, s.dpi_y),
            );
            job.draw(q, [l, t, (e - l).max(1), (b - t).max(1)])?;
        }
        y = next;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Printed {
    pub pages: usize,
    pub copies: u32,
}

/// Print, or cancel cleanly. A printer that writes a file gets a temporary name first, so
/// stopping never leaves half a file or ruins the one that was there.
#[allow(clippy::too_many_arguments)]
pub fn print(
    sys: &dyn PrintSystem,
    r: &Renderer,
    copy: &Ready,
    sizes: &[[f32; 2]],
    title: &str,
    setup: &Setup,
    output: Option<&Path>,
    stop: &AtomicBool,
    tick: &dyn Fn(Progress),
) -> Res<Printed> {
    let Some(out) = output else {
        return send_all(sys, r, copy, sizes, title, setup, None, stop, tick);
    };
    let ext = out
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let part = out.with_extension(format!("{}.printing.{ext}", std::process::id()));
    let done = send_all(sys, r, copy, sizes, title, setup, Some(&part), stop, tick).and_then(|p| {
        if std::fs::metadata(&part)?.len() == 0 {
            return Err(AppError::new(
                "print_failed",
                "The printer made an empty file.",
                "Try again, or choose another folder.",
            ));
        }
        std::fs::rename(&part, out)?;
        Ok(p)
    });
    if done.is_err() {
        // The spooler may hold the file for a moment after a job is cancelled.
        for _ in 0..20 {
            match std::fs::remove_file(&part) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    std::thread::sleep(std::time::Duration::from_millis(100))
                }
                _ => break,
            }
        }
    }
    done
}

#[allow(clippy::too_many_arguments)]
fn send_all(
    sys: &dyn PrintSystem,
    r: &Renderer,
    copy: &Ready,
    sizes: &[[f32; 2]],
    title: &str,
    setup: &Setup,
    output: Option<&Path>,
    stop: &AtomicBool,
    tick: &dyn Fn(Progress),
) -> Res<Printed> {
    let pages = chosen(setup, sizes.len());
    if pages.is_empty() {
        return Err(AppError::new(
            "no_pages",
            "No pages match this choice.",
            "Change the page range, or print odd and even pages.",
        ));
    }
    let can = sys.abilities(&setup.printer)?;
    let (sides, copies) = order(&pages, setup, &can);
    let size = |i: usize| {
        [
            f64::from(sizes[i][0]).max(1.0),
            f64::from(sizes[i][1]).max(1.0),
        ]
    };
    let total = sides.len();
    tick(Progress {
        done: 0,
        total,
        note: "Starting the printer".into(),
    });
    let mut job = sys.start(setup, copies, title, output)?;
    let limit = if copy.coarse {
        COARSE
    } else if total > LONG {
        DPI_LONG
    } else {
        DPI
    };
    let mut wide = false;
    for (n, side) in sides.iter().enumerate() {
        check(stop)?;
        tick(Progress {
            done: n,
            total,
            note: side
                .map(|i| format!("Page {}", i + 1))
                .unwrap_or_else(|| "Blank side".into()),
        });
        wide = side.map_or(wide, |i| landscape(setup.turn, size(i)));
        let sheet = job.begin(wide)?;
        if let Some(i) = *side {
            send(
                r,
                copy.key,
                i,
                size(i),
                &sheet,
                setup,
                limit,
                &mut *job,
                stop,
            )?;
        }
        job.end()?;
    }
    check(stop)?;
    tick(Progress {
        done: total,
        total,
        note: "Handing over to Windows".into(),
    });
    job.finish()?;
    Ok(Printed {
        pages: pages.len(),
        copies: setup.copies.max(1),
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// Sides that will be printed, blank ones included.
    pub sides: usize,
    /// Sheets of paper used, all copies counted.
    pub papers: usize,
    /// Pages chosen, once each.
    pub pages: usize,
    pub sheet: Option<Sheet>,
    pub page: Option<usize>,
    pub place: Option<Place>,
}

/// What side `at` of the first copy will look like.
pub fn preview(
    sys: &dyn PrintSystem,
    sizes: &[[f32; 2]],
    setup: &Setup,
    at: usize,
) -> Res<Preview> {
    let pages = chosen(setup, sizes.len());
    let can = sys.abilities(&setup.printer)?;
    let two = setup.sides != Sides::One && can.two_sided;
    let each = if two {
        pages.len().div_ceil(2)
    } else {
        pages.len()
    };
    let copies = setup.copies.clamp(1, 999) as usize;
    let page = pages.get(at.min(pages.len().saturating_sub(1))).copied();
    let (sheet, spot) = match page {
        Some(i) => {
            let size = [
                f64::from(sizes[i][0]).max(1.0),
                f64::from(sizes[i][1]).max(1.0),
            ];
            let s = sys.sheet(setup, landscape(setup.turn, size))?;
            (Some(s), Some(place(size, &s, setup.scale)))
        }
        None => (None, None),
    };
    Ok(Preview {
        sides: pages.len() * copies,
        papers: each * copies,
        pages: pages.len(),
        sheet,
        page,
        place: spot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: Sheet = Sheet {
        w: 595.0,
        h: 842.0,
        left: 12.0,
        top: 12.0,
        width: 571.0,
        height: 818.0,
        dpi_x: 600.0,
        dpi_y: 600.0,
    };
    fn setup() -> Setup {
        Setup {
            printer: "p".into(),
            copies: 1,
            collate: true,
            pages: vec![],
            parity: Parity::All,
            color: true,
            sides: Sides::One,
            paper: None,
            turn: Turn::Auto,
            scale: Scale::Fit,
        }
    }

    #[test]
    fn places_pages() {
        let f = place([595.0, 842.0], &A4, Scale::Fit);
        assert!(!f.cut && (f.w - 571.0).abs() < 1.0 && f.x >= 12.0);
        let a = place([595.0, 842.0], &A4, Scale::Actual);
        assert!(
            a.cut && a.x == 0.0 && a.w == 595.0,
            "the edge of a full page cannot be reached"
        );
        let c = place([595.0, 842.0], &A4, Scale::Custom { percent: 50.0 });
        assert!(!c.cut && c.w == 297.5 && (c.x - 148.75).abs() < 0.01);
        assert!(
            place([200.0, 300.0], &A4, Scale::Fit).w > 200.0,
            "small pages grow to fit"
        );
    }

    #[test]
    fn picks_pages() {
        let mut s = setup();
        s.parity = Parity::Odd;
        assert_eq!(chosen(&s, 5), [0, 2, 4]);
        s.parity = Parity::Even;
        s.pages = vec![4, 3, 1, 99];
        assert_eq!(chosen(&s, 5), [3, 1]);
    }

    #[test]
    fn orders_copies() {
        let plain = Abilities {
            copies: 1,
            two_sided: true,
            ..Default::default()
        };
        let able = Abilities {
            copies: 99,
            collate: true,
            two_sided: true,
            ..Default::default()
        };
        let mut s = setup();
        s.copies = 2;
        assert_eq!(
            order(&[0, 1, 2], &s, &able),
            (vec![Some(0), Some(1), Some(2)], 2)
        );
        assert_eq!(
            order(&[0, 1, 2], &s, &plain).0,
            [0, 1, 2, 0, 1, 2].map(Some)
        );
        s.collate = false;
        assert_eq!(
            order(&[0, 1, 2], &s, &plain).0,
            [0, 0, 1, 1, 2, 2].map(Some)
        );
        s.sides = Sides::Long;
        assert_eq!(
            order(&[0, 1, 2], &s, &plain).0,
            [Some(0), Some(1), Some(0), Some(1), Some(2), None, Some(2)]
        );
        s.collate = true;
        assert_eq!(
            order(&[0, 1, 2], &s, &plain).0,
            [Some(0), Some(1), Some(2), None, Some(0), Some(1), Some(2)]
        );
    }

    #[test]
    fn turns_with_the_page() {
        assert!(landscape(Turn::Auto, [842.0, 595.0]) && !landscape(Turn::Auto, [595.0, 842.0]));
        assert!(
            landscape(Turn::Landscape, [595.0, 842.0])
                && !landscape(Turn::Portrait, [842.0, 595.0])
        );
    }
}
