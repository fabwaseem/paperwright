// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
use super::{AppState, file_path, folder, work};
use crate::core::annots::{self, FlattenWhat, SignatureArt, Spec};
use crate::core::geom::Rect;
use crate::core::organize::{self, Slot, SplitBy};
use crate::core::redact::Region;
use crate::core::{edit_text, forms, pdfutil as pu, tools};
use crate::engine::jobs::{Progress, check};
use crate::engine::session::{DocState, RedactResult, split_to};
use crate::error::{AppError, Res};
use serde::Serialize;
use tauri::ipc::Channel;

#[derive(Serialize)]
pub struct Made {
    state: DocState,
    id: String,
}

fn may(ok: bool, what: &str) -> Res<()> {
    if ok {
        Ok(())
    } else {
        Err(AppError::new(
            "restricted",
            format!("The author of this PDF does not allow {what}."),
            "Open it with the owner password to lift this limit.",
        ))
    }
}

fn rights(a: &super::App, key: u32) -> Res<(bool, bool, bool)> {
    let d = a.sessions.get(key)?;
    let g = d.lock().unwrap_or_else(|e| e.into_inner());
    Ok(g.rights())
}

#[tauri::command]
pub async fn annot_create(app: AppState<'_>, key: u32, page: usize, spec: Spec) -> Res<Made> {
    work(&app, move |a| {
        may(rights(&a, key)?.1, "comments")?;
        let (state, id) = a
            .sessions
            .edit(key, "Add annotation", |d| annots::create(d, page, &spec))?;
        Ok(Made {
            state,
            id: annots::fmt_id(id),
        })
    })
    .await
}

#[tauri::command]
pub async fn annot_update(
    app: AppState<'_>,
    key: u32,
    page: usize,
    id: String,
    spec: Spec,
) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.1, "comments")?;
        let id = annots::parse_id(&id)?;
        Ok(a.sessions
            .edit(key, "Change annotation", |d| {
                annots::update(d, page, id, &spec)
            })?
            .0)
    })
    .await
}

#[tauri::command]
pub async fn annot_delete(app: AppState<'_>, key: u32, ids: Vec<String>) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.1, "comments")?;
        let ids = ids
            .iter()
            .map(|i| annots::parse_id(i))
            .collect::<Res<Vec<_>>>()?;
        Ok(a.sessions
            .edit(key, "Delete annotation", |d| annots::delete(d, &ids))?
            .0)
    })
    .await
}

#[tauri::command]
pub async fn sign(
    app: AppState<'_>,
    key: u32,
    page: usize,
    rect: Rect,
    art: SignatureArt,
    color: [f64; 3],
) -> Res<Made> {
    work(&app, move |a| {
        may(rights(&a, key)?.2, "filling in")?;
        let (state, id) = a.sessions.edit(key, "Place signature", |d| {
            annots::place_signature(d, page, rect, &art, color)
        })?;
        Ok(Made {
            state,
            id: annots::fmt_id(id),
        })
    })
    .await
}

#[tauri::command]
pub async fn field_set(app: AppState<'_>, key: u32, id: String, value: String) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.2, "filling in")?;
        let id = annots::parse_id(&id)?;
        Ok(a.sessions
            .edit(key, "Fill field", |d| forms::set(d, id, &value))?
            .0)
    })
    .await
}

#[tauri::command]
pub async fn flatten(app: AppState<'_>, key: u32, what: FlattenWhat) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.2, "filling in")?;
        let label = if what == FlattenWhat::Forms {
            "Flatten form"
        } else {
            "Flatten annotations"
        };
        Ok(a.sessions.edit(key, label, |d| annots::flatten(d, what))?.0)
    })
    .await
}

#[tauri::command]
pub async fn arrange(
    app: AppState<'_>,
    key: u32,
    slots: Vec<Slot>,
    label: String,
) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its pages")?;
        let label: String = label.chars().take(60).collect();
        Ok(a.sessions
            .edit(key, &label, |d| organize::arrange(d, &slots))?
            .0)
    })
    .await
}

fn load_for_merge(p: &str) -> Res<(lopdf::Document, String)> {
    let path = file_path(p, &["pdf"])?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let b = std::fs::read(&path)?;
    let d = pu::load_unlocked(&b).map_err(|e| {
        AppError::new(
            "merge",
            format!("“{name}” could not be added. {}", e.message),
            e.hint,
        )
    })?;
    Ok((d, name))
}

#[tauri::command]
pub async fn insert_files(
    app: AppState<'_>,
    key: u32,
    paths: Vec<String>,
    at: usize,
) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its pages")?;
        let docs = paths
            .iter()
            .map(|p| load_for_merge(p))
            .collect::<Res<Vec<_>>>()?;
        Ok(a.sessions
            .edit(key, "Insert pages", |d| {
                let mut at = at;
                for (src, _) in docs {
                    at += organize::insert(d, src, at, None)?;
                }
                Ok(())
            })?
            .0)
    })
    .await
}

/// Copy pages from another open document.
#[tauri::command]
pub async fn insert_from(
    app: AppState<'_>,
    key: u32,
    source: u32,
    pages: Vec<usize>,
    at: usize,
) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its pages")?;
        may(rights(&a, source)?.0, "taking pages out of it")?;
        let src = organize::extract(&a.sessions.snapshot(source)?.0, &pages)?;
        Ok(a.sessions
            .edit(key, "Insert pages", |d| organize::insert(d, src, at, None))?
            .0)
    })
    .await
}

#[tauri::command]
pub async fn insert_blank(app: AppState<'_>, key: u32, at: usize) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its pages")?;
        Ok(a.sessions
            .edit(key, "Insert blank page", |d| organize::insert_blank(d, at))?
            .0)
    })
    .await
}

/// Join files into a new, unsaved document with a bookmark for each.
#[tauri::command]
pub async fn merge_files(app: AppState<'_>, paths: Vec<String>) -> Res<DocState> {
    work(&app, move |a| {
        let mut docs = paths
            .iter()
            .map(|p| load_for_merge(p))
            .collect::<Res<Vec<_>>>()?
            .into_iter();
        let Some((mut base, first)) = docs.next() else {
            return Err(AppError::new(
                "merge",
                "No files were chosen.",
                "Pick two or more PDFs.",
            ));
        };
        base.encryption_state = None;
        let outline = base
            .catalog()?
            .get(b"Outlines")
            .ok()
            .and_then(|o| o.as_reference().ok());
        if let Ok(c) = base.catalog_mut() {
            c.remove(b"Outlines");
        }
        let p0 = pu::page_id(&base, 0)?;
        organize::add_bookmark(&mut base, &first, p0, outline)?;
        for (d, name) in docs {
            let at = pu::pages(&base).len();
            organize::insert(&mut base, d, at, Some(&name))?;
        }
        base.trailer.remove(b"Info");
        a.sessions.add_new(format!("{first} merged.pdf"), base)
    })
    .await
}

#[tauri::command]
pub async fn extract_pages(
    app: AppState<'_>,
    key: u32,
    pages: Vec<usize>,
    path: String,
) -> Res<String> {
    work(&app, move |a| {
        let out = file_path(&path, &["pdf"])?;
        let (d, pw, _) = a.sessions.snapshot(key)?;
        if a.sessions.find(&out).is_some() {
            return Err(AppError::new(
                "same_file",
                "That file is open right now.",
                "Choose another name for the extracted pages.",
            ));
        }
        let mut d = organize::extract(&d, &pages)?;
        let b = crate::engine::session::finish(&mut d, &pw)?;
        a.sessions.write(&out, b, pw.password, pages.len())?;
        Ok(out.display().to_string())
    })
    .await
}

fn flat_outline(v: &[crate::engine::render::OutlineItem]) -> Vec<(String, usize)> {
    v.iter()
        .filter_map(|o| Some((o.title.clone(), o.page?)))
        .collect()
}

#[tauri::command]
pub async fn split_doc(
    app: AppState<'_>,
    key: u32,
    by: SplitBy,
    dir: String,
    job: String,
    on: Channel<Progress>,
) -> Res<Vec<String>> {
    work(&app, move |a| {
        let dir = folder(&dir)?;
        let (d, pw, name) = a.sessions.snapshot(key)?;
        let outline = flat_outline(&a.sessions.outline(key)?);
        let parts = organize::split_plan(&d, &by, &outline)?;
        let stop = a.stops.start(&job);
        let stem = name
            .trim_end_matches(".pdf")
            .trim_end_matches(".PDF")
            .to_owned();
        let r = split_to(&a.sessions, &d, &parts, &stem, &dir, &pw, &|i, n| {
            check(&stop)?;
            let _ = on.send(Progress {
                done: i,
                total: n,
                note: String::new(),
            });
            Ok(())
        });
        a.stops.end(&job);
        Ok(r?.iter().map(|p| p.display().to_string()).collect())
    })
    .await
}

#[tauri::command]
pub async fn text_replace(
    app: AppState<'_>,
    key: u32,
    page: usize,
    id: usize,
    old: String,
    new: String,
    standin: bool,
) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its text")?;
        Ok(a.sessions
            .edit(key, "Edit text", |d| {
                edit_text::replace(d, page, id, &old, &new, standin)
            })?
            .0)
    })
    .await
}

#[tauri::command]
pub async fn redact(
    app: AppState<'_>,
    key: u32,
    regions: Vec<Region>,
    path: String,
) -> Res<RedactResult> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its content")?;
        if regions.is_empty() {
            return Err(AppError::new(
                "region",
                "Nothing is marked for redaction yet.",
                "Drag over the parts to remove first.",
            ));
        }
        a.sessions
            .redact(key, &regions, &file_path(&path, &["pdf"])?)
    })
    .await
}

#[tauri::command]
pub async fn watermark(app: AppState<'_>, key: u32, opts: tools::Watermark) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its content")?;
        Ok(a.sessions
            .edit(key, "Add watermark", |d| tools::watermark(d, &opts))?
            .0)
    })
    .await
}

#[tauri::command]
pub async fn number_pages(app: AppState<'_>, key: u32, opts: tools::Numbering) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its content")?;
        Ok(a.sessions
            .edit(key, "Add page numbers", |d| tools::number_pages(d, &opts))?
            .0)
    })
    .await
}

#[tauri::command]
pub async fn sanitize(app: AppState<'_>, key: u32) -> Res<DocState> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its content")?;
        Ok(a.sessions
            .edit(key, "Remove hidden information", |d| {
                tools::sanitize(d);
                Ok(())
            })?
            .0)
    })
    .await
}

#[derive(Serialize)]
pub struct Sizes {
    path: String,
    before: usize,
    after: usize,
    images: usize,
}

/// Save a smaller copy. Refuses to write one that is not smaller.
#[tauri::command]
pub async fn compress_copy(
    app: AppState<'_>,
    key: u32,
    opts: tools::Compress,
    path: String,
    job: String,
) -> Res<Sizes> {
    work(&app, move |a| {
        let out = file_path(&path, &["pdf"])?;
        if a.sessions.find(&out).is_some() {
            return Err(AppError::new(
                "same_file",
                "That file is open right now.",
                "Choose another name for the smaller copy.",
            ));
        }
        let before = a.sessions.state(key)?.size;
        let (mut d, pw, _) = a.sessions.snapshot(key)?;
        let stop = a.stops.start(&job);
        let images = tools::compress(&mut d, &opts, &|| {
            stop.load(std::sync::atomic::Ordering::Relaxed)
        });
        a.stops.end(&job);
        let images = images?;
        let n = pu::pages(&d).len();
        let b = crate::engine::session::finish(&mut d, &pw)?;
        let after = b.len();
        if after >= before {
            return Err(AppError::new(
                "no_gain",
                "This PDF is already as small as Paperwright can make it.",
                "Try a lower picture quality, or keep the original.",
            ));
        }
        a.sessions.write(&out, b, pw.password, n)?;
        Ok(Sizes {
            path: out.display().to_string(),
            before,
            after,
            images,
        })
    })
    .await
}

#[tauri::command]
pub async fn protect_copy(
    app: AppState<'_>,
    key: u32,
    opts: tools::Protect,
    path: String,
) -> Res<String> {
    work(&app, move |a| {
        may(rights(&a, key)?.0, "changes to its protection")?;
        let out = file_path(&path, &["pdf"])?;
        if a.sessions.find(&out).is_some() {
            return Err(AppError::new(
                "same_file",
                "That file is open right now.",
                "Choose another name for the protected copy.",
            ));
        }
        let (mut d, ..) = a.sessions.snapshot(key)?;
        d.prune_objects();
        let n = pu::pages(&d).len();
        tools::protect(&mut d, &opts)?;
        let b = pu::save(&mut d)?;
        a.sessions
            .write(&out, b, Some(opts.open_password.clone()), n)?;
        Ok(out.display().to_string())
    })
    .await
}
