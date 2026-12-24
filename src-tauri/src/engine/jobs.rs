// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Long work with progress and a stop button: OCR, exports and folder batches.
use crate::core::{annots, pdfutil as pu, tools};
use crate::engine::files::{free_path, write_checked};
use crate::engine::render::{self, Lane, Renderer};
use crate::engine::session::Sessions;
use crate::error::{AppError, Res};
use crate::platform::Ocr;
use lopdf::Document;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub note: String,
}

/// Handles running jobs so the interface can stop them by name.
#[derive(Default)]
pub struct Stops(Mutex<HashMap<String, Arc<AtomicBool>>>);

impl Stops {
    pub fn start(&self, id: &str) -> Arc<AtomicBool> {
        let f = Arc::new(AtomicBool::new(false));
        if let Ok(mut m) = self.0.lock() {
            m.insert(id.to_owned(), f.clone());
        }
        f
    }
    pub fn stop(&self, id: &str) {
        if let Some(f) = self.0.lock().ok().and_then(|m| m.get(id).cloned()) {
            f.store(true, Ordering::Relaxed);
        }
    }
    pub fn end(&self, id: &str) {
        if let Ok(mut m) = self.0.lock() {
            m.remove(id);
        }
    }
}

pub fn check(stop: &AtomicBool) -> Res<()> {
    if stop.load(Ordering::Relaxed) {
        Err(AppError::cancelled())
    } else {
        Ok(())
    }
}

/// Recognise one page. `bytes` is a complete, unencrypted PDF.
pub fn ocr_page(
    ocr: &dyn Ocr,
    pix: &render::Pixels,
    width_pt: f64,
    height_pt: f64,
    lang: Option<&str>,
) -> Res<Vec<tools::Word>> {
    let (kx, ky) = (width_pt / f64::from(pix.w), height_pt / f64::from(pix.h));
    let mut bgra = pix.bgrx.clone();
    bgra.as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|p| p[3] = 255);
    let words = ocr.read(&bgra, pix.w, pix.h, lang)?;
    Ok(words
        .into_iter()
        .map(|w| tools::Word {
            text: w.text,
            x: w.x * kx,
            y: height_pt - (w.y + w.h) * ky,
            w: w.w * kx,
            h: w.h * ky,
        })
        .collect())
}

/// Add a text layer to pages without text. Returns (pages read, words found).
#[allow(clippy::too_many_arguments)]
pub fn ocr_document(
    r: &Renderer,
    ocr: &dyn Ocr,
    doc: &mut Document,
    bytes: Vec<u8>,
    pages: &[usize],
    redo: bool,
    lang: Option<&str>,
    stop: &AtomicBool,
    tick: &dyn Fn(Progress),
) -> Res<(usize, usize)> {
    let ids = pu::pages(doc);
    let list: Vec<usize> = if pages.is_empty() {
        (0..ids.len()).collect()
    } else {
        pages.iter().copied().filter(|p| *p < ids.len()).collect()
    };
    let list: Vec<usize> = list
        .into_iter()
        .filter(|i| redo || !tools::has_text(doc, ids[*i]))
        .collect();
    let bytes = Arc::new(bytes);
    let max = f64::from(ocr.max_side());
    let mut found = 0;
    // One temporary document stays open on the PDFium thread for the whole job.
    let key = render::job_key();
    r.open(key, (*bytes).clone(), None)?;
    let run = || -> Res<usize> {
        for (n, i) in list.iter().copied().enumerate() {
            check(stop)?;
            tick(Progress {
                done: n,
                total: list.len(),
                note: format!("Reading page {}", i + 1),
            });
            let (pix, w, h) = r.run(Lane::Background, move |c| {
                let d = c.doc(key)?;
                let p = d.pages().get(i as i32).map_err(render::pdf_error)?;
                let (w, h) = (f64::from(p.width().value), f64::from(p.height().value));
                let k = (300.0_f64 / 72.0).min(max / w.max(h));
                Ok((render::render(d, i, (w * k) as u32, false)?, w, h))
            })?;
            let words = ocr_page(ocr, &pix, w, h, lang)?;
            found += words.len();
            tools::add_text_layer(doc, i, &words)?;
        }
        Ok(found)
    };
    let mut run = run;
    let out = run();
    r.close(key);
    Ok((list.len(), out?))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ImageFormat {
    Png,
    Jpeg,
}

/// Save pages as pictures. `key` must be open on the renderer.
#[allow(clippy::too_many_arguments)]
pub fn export_images(
    r: &Renderer,
    key: u32,
    pages: &[usize],
    sizes: &[[f32; 2]],
    stem: &str,
    dir: &Path,
    fmt: ImageFormat,
    dpi: f64,
    stop: &AtomicBool,
    tick: &dyn Fn(Progress),
) -> Res<Vec<PathBuf>> {
    let list: Vec<usize> = if pages.is_empty() {
        (0..sizes.len()).collect()
    } else {
        pages.iter().copied().filter(|p| *p < sizes.len()).collect()
    };
    let digits = sizes.len().to_string().len();
    let mut out = Vec::new();
    for (n, i) in list.iter().copied().enumerate() {
        check(stop)?;
        tick(Progress {
            done: n,
            total: list.len(),
            note: format!("Page {}", i + 1),
        });
        let w = (f64::from(sizes[i][0]) / 72.0 * dpi.clamp(36.0, 600.0)).round() as u32;
        let img = r.run(Lane::Background, move |c| {
            render::render(c.doc(key)?, i, w, true)?.into_rgb()
        })?;
        let mut b = Vec::new();
        let ext = match fmt {
            ImageFormat::Png => {
                img.write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png)
                    .map_err(AppError::internal)?;
                "png"
            }
            ImageFormat::Jpeg => {
                img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
                    &mut b, 90,
                ))
                .map_err(AppError::internal)?;
                "jpg"
            }
        };
        let p = free_path(dir, &format!("{stem} {:0digits$}", i + 1), ext);
        write_checked(&p, &b, |_| Ok(()))?;
        out.push(p);
    }
    Ok(out)
}

pub fn export_text(
    r: &Renderer,
    key: u32,
    pages: usize,
    stop: &AtomicBool,
    tick: &dyn Fn(Progress),
) -> Res<String> {
    let mut s = String::new();
    for i in 0..pages {
        check(stop)?;
        tick(Progress {
            done: i,
            total: pages,
            note: format!("Page {}", i + 1),
        });
        let t = r.run(Lane::Background, move |c| {
            render::plain_text(c.doc(key)?, i)
        })?;
        if i > 0 {
            s.push_str("\r\n\r\n");
        }
        s.push_str(t.trim_end());
    }
    Ok(s)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum BatchStep {
    Compress(tools::Compress),
    Watermark(tools::Watermark),
    Number(tools::Numbering),
    Flatten,
    Sanitize,
    Ocr { language: Option<String> },
    Protect(tools::Protect),
    Images { format: ImageFormat, dpi: f64 },
    Text,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItem {
    pub source: String,
    pub output: Option<String>,
    pub before: u64,
    pub after: u64,
    pub error: Option<AppError>,
}

/// PDFs directly inside a folder, in name order.
pub fn list_pdfs(dir: &Path) -> Res<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf")))
        .collect();
    v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    Ok(v)
}

/// Apply the steps to every file and write results to `out`. Originals are only read.
pub fn batch(
    s: &Sessions,
    ocr: &dyn Ocr,
    files: &[PathBuf],
    steps: &[BatchStep],
    out: &Path,
    stop: &AtomicBool,
    each: &dyn Fn(Progress, Option<BatchItem>),
) -> Res<Vec<BatchItem>> {
    if steps.is_empty() {
        return Err(AppError::new(
            "batch",
            "No steps were chosen.",
            "Add at least one step.",
        ));
    }
    if !out.is_dir() {
        return Err(AppError::new(
            "batch",
            "The output folder does not exist.",
            "Choose another folder.",
        ));
    }
    let mut items = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let p = Progress {
            done: i,
            total: files.len(),
            note: name,
        };
        if stop.load(Ordering::Relaxed) {
            break;
        }
        each(p.clone(), None);
        let before = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
        let r = one(s, ocr, f, steps, out, stop, &|q| {
            each(
                Progress {
                    note: format!("{}: {}", p.note, q.note),
                    ..p.clone()
                },
                None,
            )
        });
        let item = match r {
            Ok(o) => BatchItem {
                source: f.display().to_string(),
                after: std::fs::metadata(&o).map(|m| m.len()).unwrap_or(0),
                output: Some(o.display().to_string()),
                before,
                error: None,
            },
            Err(e) if e.code == "cancelled" => break,
            Err(e) => BatchItem {
                source: f.display().to_string(),
                output: None,
                before,
                after: 0,
                error: Some(e),
            },
        };
        items.push(item.clone());
        each(Progress { done: i + 1, ..p }, Some(item));
    }
    Ok(items)
}

fn one(
    s: &Sessions,
    ocr: &dyn Ocr,
    f: &Path,
    steps: &[BatchStep],
    out: &Path,
    stop: &AtomicBool,
    tick: &dyn Fn(Progress),
) -> Res<PathBuf> {
    let bytes = std::fs::read(f)?;
    let stem = f
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut doc = pu::load_unlocked(&bytes)?;
    let mut last: Option<PathBuf> = None;
    let mut lock = None;
    let mut changed = false;
    let plain = |d: &mut Document| -> Res<Vec<u8>> {
        let mut v = Vec::new();
        d.save_to(&mut v)?;
        Ok(v)
    };
    for st in steps {
        check(stop)?;
        match st {
            BatchStep::Compress(o) => {
                tools::compress(&mut doc, o, &|| stop.load(Ordering::Relaxed))?;
                changed = true;
            }
            BatchStep::Watermark(o) => {
                tools::watermark(&mut doc, o)?;
                changed = true;
            }
            BatchStep::Number(o) => {
                tools::number_pages(&mut doc, o)?;
                changed = true;
            }
            BatchStep::Flatten => {
                annots::flatten(&mut doc, annots::FlattenWhat::Everything)?;
                changed = true;
            }
            BatchStep::Sanitize => {
                tools::sanitize(&mut doc);
                changed = true;
            }
            BatchStep::Ocr { language } => {
                let b = plain(&mut doc)?;
                ocr_document(
                    &s.renderer,
                    ocr,
                    &mut doc,
                    b,
                    &[],
                    false,
                    language.as_deref(),
                    stop,
                    tick,
                )?;
                changed = true;
            }
            BatchStep::Protect(o) => lock = Some(o.clone()),
            BatchStep::Images { .. } | BatchStep::Text => {
                let b = plain(&mut doc)?;
                let key = render::job_key();
                let o = s.renderer.open(key, b, None)?;
                let r = match st {
                    BatchStep::Images { format, dpi } => {
                        let dir = free_dir(out, &stem)?;
                        export_images(
                            &s.renderer,
                            key,
                            &[],
                            &o.pages,
                            &stem,
                            &dir,
                            *format,
                            *dpi,
                            stop,
                            tick,
                        )
                        .map(|_| dir)
                    }
                    _ => export_text(&s.renderer, key, o.pages.len(), stop, tick).and_then(|t| {
                        let p = free_path(out, &stem, "txt");
                        write_checked(&p, t.as_bytes(), |_| Ok(()))?;
                        Ok(p)
                    }),
                };
                s.renderer.close(key);
                last = Some(r?);
            }
        }
    }
    if !changed && lock.is_none() {
        return last.ok_or_else(|| AppError::internal("batch produced nothing"));
    }
    let n = pu::pages(&doc).len();
    let mut pw = None;
    let b = match &lock {
        Some(p) => {
            doc.prune_objects();
            tools::protect(&mut doc, p)?;
            pw = Some(p.open_password.clone());
            pu::save(&mut doc)?
        }
        None => pu::save(&mut doc)?,
    };
    let p = free_path(out, &stem, "pdf");
    s.write(&p, b, pw, n)?;
    Ok(p)
}

fn free_dir(out: &Path, stem: &str) -> Res<PathBuf> {
    let stem = crate::engine::files::safe_name(stem);
    let p = (1..)
        .map(|i| {
            out.join(if i == 1 {
                stem.clone()
            } else {
                format!("{stem} ({i})")
            })
        })
        .find(|p| !p.exists())
        .ok_or_else(|| AppError::internal("folder name"))?;
    std::fs::create_dir(&p)?;
    Ok(p)
}
