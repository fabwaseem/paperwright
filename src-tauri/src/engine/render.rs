// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! One thread owns PDFium and every document it has open. Work arrives as
//! closures in three lanes; page pictures the user is looking at go first.
use crate::core::geom::Rect;
use crate::error::{AppError, Res};
use pdfium_render::prelude::*;
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};

pub type DocKey = u32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    /// Newest first: what is on screen now beats what scrolled past.
    View,
    Normal,
    Background,
}

/// A key that no other open document has, for a job's own copy.
/// Two documents under one key would show, or save, each other's pages.
pub fn job_key() -> DocKey {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    0x8000_0000 | (NEXT.fetch_add(1, Ordering::Relaxed) & 0x7FFF_FFFF)
}

pub struct Ctx {
    pub pdfium: Result<&'static Pdfium, AppError>,
    pub docs: HashMap<DocKey, PdfDocument<'static>>,
}

type Job = Box<dyn FnOnce(&mut Ctx) + Send>;

#[derive(Default)]
struct Queue {
    view: Vec<Job>,
    normal: VecDeque<Job>,
    background: VecDeque<Job>,
    closed: bool,
}

#[derive(Clone)]
pub struct Renderer(Arc<(Mutex<Queue>, Condvar)>);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    /// Page width and height in points, after rotation.
    pub pages: Vec<[f32; 2]>,
    pub can_modify: bool,
    pub can_annotate: bool,
    pub can_fill: bool,
    pub can_copy: bool,
    pub can_print: bool,
    /// At full sharpness. Without it only a coarse print is allowed.
    pub can_print_fine: bool,
}

/// One run of text on a page: characters and their boxes, in PDF points.
#[derive(Debug, Clone, Default, Serialize)]
pub struct PageText {
    pub text: Vec<String>,
    /// Four numbers per character: x0, y0, x1, y1.
    pub boxes: Vec<f32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineItem {
    pub title: String,
    pub page: Option<usize>,
    pub children: Vec<OutlineItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkInfo {
    pub rect: Rect,
    pub page: Option<usize>,
    pub url: Option<String>,
}

fn gone() -> AppError {
    AppError::new(
        "closed",
        "This document is no longer open.",
        "Open the file again.",
    )
}

pub fn pdf_error(e: PdfiumError) -> AppError {
    match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            AppError::new(
                "password",
                "This PDF is protected with a password.",
                "Enter the password to open it.",
            )
        }
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::FormatError) => AppError::new(
            "not_pdf",
            "This file is damaged or is not a PDF.",
            "If you downloaded it, try downloading it again.",
        ),
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::SecurityError) => {
            AppError::new(
                "security",
                "This PDF uses a kind of protection Paperwright cannot open.",
                "Ask the sender for an unprotected copy.",
            )
        }
        e => AppError::damaged(format!("{e:?}")),
    }
}

impl Renderer {
    pub fn start(library: PathBuf) -> Renderer {
        let q = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let q2 = q.clone();
        let spawned = std::thread::Builder::new()
            .name("pdfium".into())
            .stack_size(16 << 20)
            .spawn(move || {
                let pdfium = Pdfium::bind_to_library(&library)
                    .map(|b| &*Box::leak(Box::new(Pdfium::new(b))))
                    .map_err(|e| {
                        tracing::error!(?e, path = %library.display(), "pdfium");
                        AppError::new(
                            "engine",
                            "The page viewer (pdfium.dll) could not be started.",
                            "Reinstall Paperwright to restore the missing file.",
                        )
                    });
                let mut ctx = Ctx {
                    pdfium,
                    docs: HashMap::new(),
                };
                loop {
                    let job = {
                        let Ok(mut g) = q2.0.lock() else { return };
                        loop {
                            if let Some(j) = g
                                .view
                                .pop()
                                .or_else(|| g.normal.pop_front())
                                .or_else(|| g.background.pop_front())
                            {
                                break j;
                            }
                            if g.closed {
                                return;
                            }
                            let Ok(n) = q2.1.wait(g) else { return };
                            g = n;
                        }
                    };
                    // A crash on one strange page must not take the viewer down.
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&mut ctx)))
                        .is_err()
                    {
                        tracing::error!("render job panicked");
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::error!(%e, "render thread");
        }
        Renderer(q)
    }

    /// Run `f` on the PDFium thread and call `done` with the outcome.
    pub fn submit<T: Send + 'static>(
        &self,
        lane: Lane,
        f: impl FnOnce(&mut Ctx) -> Res<T> + Send + 'static,
        done: impl FnOnce(Res<T>) + Send + 'static,
    ) {
        let job: Job = Box::new(move |c| done(f(c)));
        if let Ok(mut g) = self.0.0.lock() {
            match lane {
                Lane::View => g.view.push(job),
                Lane::Normal => g.normal.push_back(job),
                Lane::Background => g.background.push_back(job),
            }
        }
        self.0.1.notify_one();
    }

    /// Same, but wait for the result. Never call this from the PDFium thread.
    pub fn run<T: Send + 'static>(
        &self,
        lane: Lane,
        f: impl FnOnce(&mut Ctx) -> Res<T> + Send + 'static,
    ) -> Res<T> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.submit(lane, f, move |r| {
            let _ = tx.send(r);
        });
        rx.recv()
            .unwrap_or_else(|_| Err(AppError::damaged("render job failed")))
    }

    pub fn open(&self, key: DocKey, bytes: Vec<u8>, password: Option<String>) -> Res<Opened> {
        self.run(Lane::Normal, move |c| {
            c.open(key, bytes, password.as_deref())
        })
    }

    pub fn close(&self, key: DocKey) {
        self.submit(
            Lane::Normal,
            move |c| {
                c.docs.remove(&key);
                Ok(())
            },
            |_| {},
        );
    }

    /// Open bytes just for the duration of `f`.
    pub fn with_temp<T: Send + 'static>(
        &self,
        lane: Lane,
        bytes: Vec<u8>,
        password: Option<String>,
        f: impl FnOnce(&PdfDocument<'static>) -> Res<T> + Send + 'static,
    ) -> Res<T> {
        self.run(lane, move |c| {
            let p = c.pdfium.clone()?;
            let d = p
                .load_pdf_from_byte_vec(bytes, password.as_deref())
                .map_err(pdf_error)?;
            f(&d)
        })
    }
}

impl Ctx {
    pub fn doc(&self, key: DocKey) -> Res<&PdfDocument<'static>> {
        self.docs.get(&key).ok_or_else(gone)
    }

    pub fn open(&mut self, key: DocKey, bytes: Vec<u8>, password: Option<&str>) -> Res<Opened> {
        let p = self.pdfium.clone()?;
        let limits = limits(p, &bytes, password);
        let d = p.load_pdf_from_byte_vec(bytes, password).map_err(|e| {
            let e = pdf_error(e);
            if e.code == "password" && password.is_some_and(|p| !p.is_empty()) {
                AppError::new(
                    "password_wrong",
                    "That password does not open this PDF.",
                    "Check capital letters and try again.",
                )
            } else {
                e
            }
        })?;
        let info = describe(&d, limits)?;
        self.docs.insert(key, d);
        Ok(info)
    }
}

/// Permission bits of a protected file, asked of PDFium directly: its wrapper
/// gives up on the newest encryption. The owner password sets every bit.
fn limits(p: &Pdfium, bytes: &[u8], password: Option<&str>) -> u32 {
    if !bytes.windows(8).any(|w| w == b"/Encrypt") {
        return u32::MAX;
    }
    let b = p.bindings();
    // SAFETY: `bytes` outlives the handle, which is closed before returning.
    unsafe {
        let d = b.FPDF_LoadMemDocument64(bytes, password);
        if d.is_null() {
            return u32::MAX;
        }
        let bits = b.FPDF_GetDocPermissions(d);
        b.FPDF_CloseDocument(d);
        // C's `unsigned long` has 32 bits on Windows and 64 elsewhere.
        #[allow(clippy::unnecessary_cast)]
        {
            bits as u32
        }
    }
}

fn describe(d: &PdfDocument, limits: u32) -> Res<Opened> {
    let pages: Vec<[f32; 2]> = d
        .pages()
        .page_sizes()
        .map_err(pdf_error)?
        .iter()
        .map(|r| [r.width().value, r.height().value])
        .collect();
    if pages.is_empty() {
        return Err(AppError::new(
            "empty",
            "This PDF has no pages.",
            "Choose another file.",
        ));
    }
    // Bit numbers are from the PDF specification, table 22, counted from 1.
    let may = |bit: u32| limits & (1 << (bit - 1)) != 0;
    Ok(Opened {
        pages,
        can_modify: may(4),
        can_annotate: may(6),
        can_fill: may(6) || may(9),
        can_copy: may(5),
        can_print: may(3),
        can_print_fine: may(12),
    })
}

fn page<'a>(d: &'a PdfDocument<'static>, i: usize) -> Res<PdfPage<'a>> {
    d.pages().get(i as PdfPageIndex).map_err(pdf_error)
}

/// The most pixels one page picture may have.
const MAX_PIXELS: f64 = 40e6;

pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub bgrx: Vec<u8>,
}

/// Page picture `width` pixels wide, upright as the reader sees it.
pub fn render(d: &PdfDocument<'static>, i: usize, width: u32, annots: bool) -> Res<Pixels> {
    let p = page(d, i)?;
    let (pw, ph) = (
        f64::from(p.width().value).max(1.0),
        f64::from(p.height().value).max(1.0),
    );
    let mut w = f64::from(width.clamp(8, 20_000));
    let mut h = (w * ph / pw).max(1.0);
    if w * h > MAX_PIXELS {
        let k = (MAX_PIXELS / (w * h)).sqrt();
        w *= k;
        h *= k;
    }
    let (w, h) = (w.round().max(1.0) as i32, h.round().max(1.0) as i32);
    let mut bmp = PdfBitmap::empty(w, h, PdfBitmapFormat::BGRx).map_err(pdf_error)?;
    let cfg = PdfRenderConfig::new()
        // Off, or red and blue trade places.
        .set_reverse_byte_order(false)
        .set_fixed_size(w, h)
        .set_clear_color(PdfColor::WHITE)
        .clear_before_rendering(true)
        .render_form_data(annots)
        .render_annotations(annots)
        .use_lcd_text_rendering(false);
    // Without form data PDFium takes the matrix path, which ignores the size and draws at 72 dpi.
    let cfg = if annots {
        cfg
    } else {
        cfg.reset_matrix(PdfMatrix::new(
            (f64::from(w) / pw) as f32,
            0.0,
            0.0,
            (f64::from(h) / ph) as f32,
            0.0,
            0.0,
        ))
        .map_err(pdf_error)?
    };
    p.render_into_bitmap_with_config(&mut bmp, &cfg)
        .map_err(pdf_error)?;
    Ok(Pixels {
        w: w as u32,
        h: h as u32,
        bgrx: bmp.as_raw_bytes(),
    })
}

/// A part of a strip with something on it. Rows from the top, padded to four bytes.
pub struct Piece {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// One byte per pixel instead of BGR.
    pub grey: bool,
    pub rows: Vec<u8>,
}

/// Blank rows that split one piece from the next.
const GAP: usize = 24;

/// Part of a page for paper: `full` is the whole page in pixels, `at` and `size` the part wanted.
/// Only the areas with ink come back, so white paper costs the print queue nothing.
pub fn strip(
    d: &PdfDocument<'static>,
    i: usize,
    full: [i32; 2],
    at: [i32; 2],
    size: [i32; 2],
    grey: bool,
) -> Res<Vec<Piece>> {
    let p = page(d, i)?;
    let [w, h] = size;
    let mut bmp = PdfBitmap::empty(w, h, PdfBitmapFormat::BGRx).map_err(pdf_error)?;
    let cfg = paper(
        PdfRenderConfig::new()
            .set_fixed_size(full[0], full[1])
            .set_origin(-at[0], -at[1]),
    );
    p.render_into_bitmap_with_config(&mut bmp, &cfg)
        .map_err(pdf_error)?;
    let px = bmp.as_raw_bytes();
    let rows: Vec<&[[u8; 4]]> = px
        .chunks_exact(w as usize * 4)
        .map(|r| r.as_chunks::<4>().0)
        .collect();
    let ink = |c: &[u8; 4]| c[0] & c[1] & c[2] != 255;
    let mut out = Vec::new();
    let mut open: Option<(usize, usize, usize, usize)> = None; // top, bottom, left, right; last two and bottom included
    for (y, r) in rows.iter().enumerate() {
        if let Some(l) = r.iter().position(ink) {
            let e = r.iter().rposition(ink).unwrap_or(l);
            open = Some(match open {
                Some((t, _, a, b)) => (t, y, a.min(l), b.max(e)),
                None => (y, y, l, e),
            });
        }
        if let Some(o) = open.filter(|o| y - o.1 >= GAP || y + 1 == rows.len()) {
            out.push(cut(&rows, o, grey));
            open = None;
        }
    }
    Ok(out)
}

fn cut(rows: &[&[[u8; 4]]], (t, b, l, r): (usize, usize, usize, usize), grey: bool) -> Piece {
    let part = || rows[t..=b].iter().map(|x| &x[l..=r]);
    let (w, h) = (r - l + 1, b - t + 1);
    let grey = grey || part().all(|x| x.iter().all(|c| c[0] == c[1] && c[1] == c[2]));
    let line = (w * if grey { 1 } else { 3 }).next_multiple_of(4);
    let mut out = vec![0; line * h];
    for (from, to) in part().zip(out.chunks_exact_mut(line)) {
        if grey {
            for (c, t) in from.iter().zip(to) {
                *t = ((u32::from(c[2]) * 299 + u32::from(c[1]) * 587 + u32::from(c[0]) * 114 + 500)
                    / 1000) as u8;
            }
        } else {
            for (c, t) in from.iter().zip(to.as_chunks_mut::<3>().0) {
                *t = [c[0], c[1], c[2]];
            }
        }
    }
    Piece {
        x: l as i32,
        y: t as i32,
        w: w as i32,
        h: h as i32,
        grey,
        rows: out,
    }
}

/// The look of a page on paper: comments and form values that are meant to print, nothing else.
fn paper(c: PdfRenderConfig) -> PdfRenderConfig {
    c.set_reverse_byte_order(false)
        .set_clear_color(PdfColor::WHITE)
        .clear_before_rendering(true)
        .render_form_data(true)
        .render_annotations(true)
        .use_lcd_text_rendering(false)
        .use_print_quality(true)
}

/// The same look as a small picture, for the print preview.
pub fn proof(d: &PdfDocument<'static>, i: usize, width: u32) -> Res<Pixels> {
    let p = page(d, i)?;
    let w = width.clamp(8, 2400) as i32;
    let h = (f64::from(w) * f64::from(p.height().value) / f64::from(p.width().value).max(1.0))
        .round()
        .clamp(1.0, 8000.0) as i32;
    let mut bmp = PdfBitmap::empty(w, h, PdfBitmapFormat::BGRx).map_err(pdf_error)?;
    p.render_into_bitmap_with_config(
        &mut bmp,
        &paper(PdfRenderConfig::new().set_fixed_size(w, h)),
    )
    .map_err(pdf_error)?;
    Ok(Pixels {
        w: w as u32,
        h: h as u32,
        bgrx: bmp.as_raw_bytes(),
    })
}

impl Pixels {
    /// An uncompressed BMP: no encoding time, and the webview decodes it off its main thread.
    pub fn into_bmp(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bgrx.len() + 54);
        out.extend(b"BM");
        out.extend((self.bgrx.len() as u32 + 54).to_le_bytes());
        out.extend([0; 4]);
        out.extend(54u32.to_le_bytes());
        out.extend(40u32.to_le_bytes());
        out.extend((self.w as i32).to_le_bytes());
        out.extend((-(self.h as i32)).to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend([0; 24]);
        out.extend(self.bgrx);
        out
    }
    pub fn into_rgb(self) -> Res<image::RgbImage> {
        let rgb = self
            .bgrx
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect();
        image::RgbImage::from_raw(self.w, self.h, rgb)
            .ok_or_else(|| AppError::internal("bitmap size"))
    }
}

/// Characters in reading order with boxes in unrotated page space.
pub fn text(d: &PdfDocument<'static>, i: usize) -> Res<PageText> {
    let p = page(d, i)?;
    let t = p.text().map_err(pdf_error)?;
    let mut out = PageText::default();
    for c in t.chars().iter() {
        let s = c.unicode_string().unwrap_or_default();
        if s.is_empty() || s == "\0" || s == "\u{fffe}" {
            continue;
        }
        let b = c.loose_bounds().or_else(|_| c.tight_bounds());
        let q = b
            .map(|r| {
                [
                    r.left().value,
                    r.bottom().value,
                    r.right().value,
                    r.top().value,
                ]
            })
            .unwrap_or([0.0; 4]);
        out.text.push(s);
        out.boxes.extend(q);
    }
    Ok(out)
}

/// Where pictures sit on the page, in page space. Pictures inside grouped content count too.
pub fn pictures(d: &PdfDocument<'static>, i: usize) -> Res<Vec<Rect>> {
    let p = page(d, i)?;
    let mut v = Vec::new();
    for o in p.objects().iter() {
        // Looking inside a group would need its own coordinates, so the whole group counts.
        let picture = match &o {
            PdfPageObject::Image(_) => true,
            PdfPageObject::XObjectForm(f) => f.iter().any(|x| matches!(x, PdfPageObject::Image(_))),
            _ => false,
        };
        if let (true, Ok(b)) = (picture, o.bounds()) {
            v.push(Rect::new(
                b.left().value.into(),
                b.bottom().value.into(),
                b.right().value.into(),
                b.top().value.into(),
            ));
        }
    }
    Ok(v)
}

/// The visible box of a page and how far it is turned.
pub fn frame(d: &PdfDocument<'static>, i: usize) -> Res<(Rect, i64)> {
    let p = page(d, i)?;
    let rot = match p.rotation().map_err(pdf_error)? {
        PdfPageRenderRotation::None => 0,
        PdfPageRenderRotation::Degrees90 => 90,
        PdfPageRenderRotation::Degrees180 => 180,
        PdfPageRenderRotation::Degrees270 => 270,
    };
    let b = p.boundaries().bounding().map_err(pdf_error)?.bounds;
    Ok((
        Rect::new(
            b.left().value.into(),
            b.bottom().value.into(),
            b.right().value.into(),
            b.top().value.into(),
        ),
        rot,
    ))
}

/// A spot in page space as fractions of the upright picture, from its top left corner.
pub fn on_view(page: &Rect, rot: i64, x: f64, y: f64) -> (f64, f64) {
    let (a, b) = ((x - page.x0) / page.w(), (page.y1 - y) / page.h());
    match rot {
        90 => (1.0 - b, a),
        180 => (1.0 - a, 1.0 - b),
        270 => (b, 1.0 - a),
        _ => (a, b),
    }
}

pub fn plain_text(d: &PdfDocument<'static>, i: usize) -> Res<String> {
    let p = page(d, i)?;
    let t = p.text().map_err(pdf_error)?;
    Ok(t.all())
}

pub fn outline(d: &PdfDocument<'static>) -> Vec<OutlineItem> {
    fn level(first: Option<PdfBookmark>, depth: u32, left: &mut u32) -> Vec<OutlineItem> {
        let mut v = Vec::new();
        let mut cur = first;
        while let Some(b) = cur {
            if *left == 0 || depth > 32 {
                break;
            }
            *left -= 1;
            let page = b
                .destination()
                .and_then(|d| d.page_index().ok())
                .or_else(|| {
                    let a = b.action()?;
                    let d = a.as_local_destination_action()?.destination().ok()?;
                    d.page_index().ok()
                });
            v.push(OutlineItem {
                title: b.title().unwrap_or_default(),
                page: page.map(|p| p as usize),
                children: level(b.first_child(), depth + 1, left),
            });
            cur = b.next_sibling();
        }
        v
    }
    level(d.bookmarks().root(), 0, &mut 20_000)
}

pub fn links(d: &PdfDocument<'static>, i: usize) -> Res<Vec<LinkInfo>> {
    let p = page(d, i)?;
    let mut v = Vec::new();
    for l in p.links().iter() {
        let Ok(r) = l.rect() else { continue };
        let act = l.action();
        let url = act
            .as_ref()
            .and_then(|a| a.as_uri_action().and_then(|u| u.uri().ok()))
            .filter(|u| {
                u.starts_with("http://") || u.starts_with("https://") || u.starts_with("mailto:")
            });
        let page = l
            .destination()
            .and_then(|d| d.page_index().ok())
            .or_else(|| {
                act.as_ref()
                    .and_then(|a| a.as_local_destination_action())
                    .and_then(|a| a.destination().ok())
                    .and_then(|d| d.page_index().ok())
            })
            .map(|p| p as usize);
        if url.is_some() || page.is_some() {
            v.push(LinkInfo {
                rect: Rect::new(
                    f64::from(r.left().value),
                    f64::from(r.bottom().value),
                    f64::from(r.right().value),
                    f64::from(r.top().value),
                ),
                page,
                url,
            });
        }
    }
    Ok(v)
}
