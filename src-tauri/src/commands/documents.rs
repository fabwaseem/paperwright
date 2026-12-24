// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
use super::{AppState, file_path, folder, work};
use crate::core::annots::{self, Info};
use crate::core::search::{self, Hit, Personal};
use crate::core::{edit_text, forms, pdfutil as pu};
use crate::engine::jobs::{Progress, check};
use crate::engine::render::{self, Lane, OutlineItem};
use crate::engine::session::{DocState, Layer};
use crate::error::{AppError, Res};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

#[tauri::command]
pub async fn open_file(app: AppState<'_>, path: String, password: Option<String>) -> Res<DocState> {
    work(&app, move |a| {
        let p = file_path(&path, &["pdf"])?;
        let s = a.sessions.open_file(&p, password)?;
        a.db.touch_recent(&p.display().to_string(), &s.name, s.opened.pages.len())?;
        Ok(s)
    })
    .await
}

#[tauri::command]
pub async fn open_sample(app: AppState<'_>) -> Res<DocState> {
    work(&app, |a| {
        let b = std::fs::read(a.resource_dir.join("sample.pdf"))?;
        a.sessions.add(None, "Sample lease.pdf".into(), b, None)
    })
    .await
}

#[tauri::command]
pub async fn close_doc(app: AppState<'_>, key: u32) -> Res<()> {
    app.sessions.close(key);
    Ok(())
}

#[tauri::command]
pub async fn save_doc(
    app: AppState<'_>,
    key: u32,
    path: Option<String>,
    force: bool,
) -> Res<DocState> {
    work(&app, move |a| {
        let p = path.map(|p| file_path(&p, &["pdf"])).transpose()?;
        let s = a.sessions.save(key, p, force)?;
        if let Some(p) = &s.path {
            a.db.touch_recent(p, &s.name, s.opened.pages.len())?;
        }
        Ok(s)
    })
    .await
}

#[tauri::command]
pub async fn undo(app: AppState<'_>, key: u32, redo: bool) -> Res<DocState> {
    work(&app, move |a| a.sessions.undo(key, redo)).await
}

#[tauri::command]
pub async fn page_layer(app: AppState<'_>, key: u32, page: usize) -> Res<Layer> {
    work(&app, move |a| a.sessions.layer(key, page)).await
}

#[tauri::command]
pub async fn outline(app: AppState<'_>, key: u32) -> Res<Vec<OutlineItem>> {
    work(&app, move |a| a.sessions.outline(key)).await
}

#[tauri::command]
pub async fn page_annots(app: AppState<'_>, key: u32, page: usize) -> Res<Vec<Info>> {
    work(&app, move |a| {
        a.sessions.read(key, |d| annots::list(d, page))
    })
    .await
}

#[derive(Serialize)]
pub struct PageInfo {
    page: usize,
    items: Vec<Info>,
}

#[tauri::command]
pub async fn all_annots(app: AppState<'_>, key: u32) -> Res<Vec<PageInfo>> {
    work(&app, move |a| {
        a.sessions.read(key, |d| {
            let n = pu::pages(d).len();
            let mut v = Vec::new();
            for page in 0..n {
                let items = annots::list(d, page)?;
                if !items.is_empty() {
                    v.push(PageInfo { page, items });
                }
            }
            Ok(v)
        })
    })
    .await
}

#[derive(Serialize)]
pub struct FormInfo {
    fields: Vec<forms::Field>,
    xfa: bool,
}

#[tauri::command]
pub async fn form_fields(app: AppState<'_>, key: u32) -> Res<FormInfo> {
    work(&app, move |a| {
        a.sessions.read(key, |d| {
            Ok(FormInfo {
                fields: forms::list(d),
                xfa: forms::is_xfa(d),
            })
        })
    })
    .await
}

#[tauri::command]
pub async fn text_lines(app: AppState<'_>, key: u32, page: usize) -> Res<Vec<edit_text::Line>> {
    work(&app, move |a| {
        a.sessions.read(key, |d| edit_text::lines(d, page))
    })
    .await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "for", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Query {
    Text {
        text: String,
        case: bool,
        whole: bool,
    },
    Pattern {
        text: String,
    },
    Personal {
        kinds: Vec<Personal>,
    },
}

#[derive(Clone, Serialize)]
pub struct Found {
    progress: Progress,
    hits: Vec<Hit>,
}

/// Search every page, sending results as they are found.
#[tauri::command]
pub async fn find(
    app: AppState<'_>,
    key: u32,
    job: String,
    query: Query,
    on: Channel<Found>,
) -> Res<usize> {
    work(&app, move |a| {
        let stop = a.stops.start(&job);
        let n = a.sessions.state(key)?.opened.pages.len();
        let run = || -> Res<usize> {
            let mut count = 0;
            for from in (0..n).step_by(12) {
                check(&stop)?;
                let q = query.clone();
                let to = (from + 12).min(n);
                let hits = a.sessions.renderer.run(Lane::Background, move |c| {
                    let d = c.doc(key)?;
                    let mut v = Vec::new();
                    for i in from..to {
                        let t = render::text(d, i)?;
                        v.extend(match &q {
                            Query::Text { text, case, whole } => {
                                search::literal(&t, i, text, *case, *whole)
                            }
                            Query::Pattern { text } => search::pattern(&t, i, text)?,
                            Query::Personal { kinds } => search::personal(&t, i, kinds),
                        });
                    }
                    Ok(v)
                })?;
                count += hits.len();
                let _ = on.send(Found {
                    progress: Progress {
                        done: to,
                        total: n,
                        note: String::new(),
                    },
                    hits,
                });
                if count > 20_000 {
                    return Err(AppError::new(
                        "many",
                        "There are more than 20,000 matches.",
                        "Search for something longer.",
                    ));
                }
            }
            Ok(count)
        };
        let r = run();
        a.stops.end(&job);
        r
    })
    .await
}

#[tauri::command]
pub async fn list_folder(app: AppState<'_>, path: String) -> Res<Vec<String>> {
    work(&app, move |_| {
        Ok(crate::engine::jobs::list_pdfs(&folder(&path)?)?
            .iter()
            .map(|p| p.display().to_string())
            .collect())
    })
    .await
}
