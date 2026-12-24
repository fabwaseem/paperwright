// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
use super::{AppState, file_path, folder, work};
use crate::core::tools::{self, PageFit};
use crate::engine::jobs::{self, BatchItem, BatchStep, ImageFormat, Progress};
use crate::engine::session::DocState;
use crate::error::{AppError, Res};
use crate::platform;
use serde::Serialize;
use std::path::Path;
use tauri::ipc::Channel;

#[tauri::command]
pub fn stop_job(app: AppState<'_>, job: String) {
    app.stops.stop(&job);
}

#[tauri::command]
pub async fn ocr_languages(app: AppState<'_>) -> Res<Vec<(String, String)>> {
    work(&app, |_| platform::ocr().languages()).await
}

#[derive(Serialize)]
pub struct OcrDone {
    state: DocState,
    pages: usize,
    words: usize,
}

#[tauri::command]
pub async fn ocr_doc(
    app: AppState<'_>,
    key: u32,
    pages: Vec<usize>,
    redo: bool,
    language: Option<String>,
    job: String,
    on: Channel<Progress>,
) -> Res<OcrDone> {
    work(&app, move |a| {
        let stop = a.stops.start(&job);
        let r = a.sessions.edit(key, "Recognise text", |d| {
            let mut b = Vec::new();
            d.save_to(&mut b)?;
            let r = jobs::ocr_document(
                &a.sessions.renderer,
                &*platform::ocr(),
                d,
                b,
                &pages,
                redo,
                language.as_deref(),
                &stop,
                &|p| {
                    let _ = on.send(p);
                },
            )?;
            if r.0 == 0 {
                return Err(AppError::new(
                    "ocr_none",
                    "Every page already has text you can select.",
                    "Tick “Read pages that already have text” to run it anyway.",
                ));
            }
            Ok(r)
        });
        a.stops.end(&job);
        let (state, (pages, words)) = r?;
        Ok(OcrDone {
            state,
            pages,
            words,
        })
    })
    .await
}

fn stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "page".into())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn export_images(
    app: AppState<'_>,
    key: u32,
    pages: Vec<usize>,
    dir: String,
    format: ImageFormat,
    dpi: f64,
    job: String,
    on: Channel<Progress>,
) -> Res<Vec<String>> {
    work(&app, move |a| {
        let dir = folder(&dir)?;
        let s = a.sessions.state(key)?;
        let stop = a.stops.start(&job);
        let r = jobs::export_images(
            &a.sessions.renderer,
            key,
            &pages,
            &s.opened.pages,
            &stem(&s.name),
            &dir,
            format,
            dpi,
            &stop,
            &|p| {
                let _ = on.send(p);
            },
        );
        a.stops.end(&job);
        Ok(r?.iter().map(|p| p.display().to_string()).collect())
    })
    .await
}

#[tauri::command]
pub async fn export_text(
    app: AppState<'_>,
    key: u32,
    path: String,
    job: String,
    on: Channel<Progress>,
) -> Res<usize> {
    work(&app, move |a| {
        let out = file_path(&path, &["txt"])?;
        let s = a.sessions.state(key)?;
        if !s.opened.can_copy {
            return Err(AppError::new(
                "restricted",
                "The author of this PDF does not allow copying text.",
                "Open it with the owner password to lift this limit.",
            ));
        }
        let stop = a.stops.start(&job);
        let r = jobs::export_text(
            &a.sessions.renderer,
            key,
            s.opened.pages.len(),
            &stop,
            &|p| {
                let _ = on.send(p);
            },
        );
        a.stops.end(&job);
        let t = r?;
        if t.trim().is_empty() {
            return Err(AppError::new(
                "no_text",
                "This PDF has no text to export.",
                "If it is a scan, recognise its text first.",
            ));
        }
        crate::engine::files::write_checked(&out, t.as_bytes(), |_| Ok(()))?;
        Ok(t.chars().count())
    })
    .await
}

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"];

#[tauri::command]
pub async fn images_to_pdf(app: AppState<'_>, paths: Vec<String>, fit: PageFit) -> Res<DocState> {
    work(&app, move |a| {
        let mut files = Vec::new();
        for p in &paths {
            let p = file_path(p, PICTURES)?;
            files.push((
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                std::fs::read(&p)?,
            ));
        }
        let name = files.first().map(|f| stem(&f.0)).unwrap_or_default();
        a.sessions
            .add_new(format!("{name}.pdf"), tools::images_to_pdf(&files, fit)?)
    })
    .await
}

#[derive(Clone, Serialize)]
pub struct BatchTick {
    progress: Progress,
    item: Option<BatchItem>,
}

#[tauri::command]
pub async fn batch(
    app: AppState<'_>,
    files: Vec<String>,
    steps: Vec<BatchStep>,
    out: String,
    job: String,
    on: Channel<BatchTick>,
) -> Res<Vec<BatchItem>> {
    work(&app, move |a| {
        let out = folder(&out)?;
        let files = files
            .iter()
            .map(|f| file_path(f, &["pdf"]))
            .collect::<Res<Vec<_>>>()?;
        let stop = a.stops.start(&job);
        let r = jobs::batch(
            &a.sessions,
            &*platform::ocr(),
            &files,
            &steps,
            &out,
            &stop,
            &|progress, item| {
                let _ = on.send(BatchTick { progress, item });
            },
        );
        a.stops.end(&job);
        r
    })
    .await
}
