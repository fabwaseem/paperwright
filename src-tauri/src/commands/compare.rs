// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Two versions side by side.
use super::{AppState, file_path, work};
use crate::core::pdfutil as pu;
use crate::core::record;
use crate::engine::compare::{self, Comparison, Reviewed, Side, Version};
use crate::engine::jobs::Progress;
use crate::engine::session::hash;
use crate::error::{AppError, Res};
use crate::platform;
use serde::Deserialize;
use tauri::ipc::Channel;

/// A file on disk, or a document that is open with its latest edits.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Path(String),
    Open(u32),
}

fn load(a: &super::App, s: &Source) -> Res<(String, Vec<u8>, Option<String>)> {
    match s {
        Source::Path(p) => {
            let p = file_path(p, &["pdf"])?;
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // An open tab knows the password, and its latest edits are what the user means.
            if let Some(d) = a.sessions.find(&p) {
                let (b, pw) = a.sessions.bytes(d.key)?;
                return Ok((name, (*b).clone(), pw));
            }
            Ok((name, std::fs::read(&p)?, None))
        }
        Source::Open(k) => {
            let (b, pw) = a.sessions.bytes(*k)?;
            Ok((a.sessions.state(*k)?.name, (*b).clone(), pw))
        }
    }
}

#[tauri::command]
pub async fn compare_open(app: AppState<'_>, source: Source) -> Res<Side> {
    work(&app, move |a| {
        let (name, bytes, pw) = load(&a, &source)?;
        compare::open(&a.sessions.renderer, name, bytes, pw).map_err(|e| {
            if e.code.starts_with("password") {
                AppError::new(
                    "password",
                    "This PDF needs a password.",
                    "Open it in a tab first, then choose it from the open documents.",
                )
            } else {
                e
            }
        })
    })
    .await
}

#[tauri::command]
pub async fn compare_close(app: AppState<'_>, key: u32) -> Res<()> {
    if compare::is_side(key) {
        app.sessions.renderer.close(key);
    }
    Ok(())
}

#[tauri::command]
pub async fn compare_run(
    app: AppState<'_>,
    old: Side,
    new: Side,
    sources: [Source; 2],
    language: Option<String>,
    job: String,
    on: Channel<Progress>,
) -> Res<Comparison> {
    work(&app, move |a| {
        if !compare::is_side(old.key) || !compare::is_side(new.key) {
            return Err(AppError::internal("compare key"));
        }
        let (x, y) = (load(&a, &sources[0])?, load(&a, &sources[1])?);
        for (side, bytes) in [(&old, &x.1), (&new, &y.1)] {
            if hash(bytes) != side.hash {
                return Err(AppError::new(
                    "changed",
                    format!("“{}” changed after you chose it.", side.name),
                    "Choose it again to compare the latest version.",
                ));
            }
        }
        let stop = a.stops.start(&job);
        let r = compare::compare(
            &a.sessions.renderer,
            &*platform::ocr(),
            &Version {
                side: &old,
                bytes: &x.1,
                password: x.2.as_deref(),
            },
            &Version {
                side: &new,
                bytes: &y.1,
                password: y.2.as_deref(),
            },
            language.as_deref(),
            &stop,
            &|p| {
                let _ = on.send(p);
            },
        );
        a.stops.end(&job);
        r
    })
    .await
}

#[tauri::command]
pub async fn compare_report(
    app: AppState<'_>,
    old: String,
    new: String,
    changes: Vec<Reviewed>,
    // Pages whose pictures were not compared, and pages whose words could not be read.
    skipped: [usize; 2],
    path: String,
    when: String,
) -> Res<String> {
    work(&app, move |a| {
        if when.len() > 80 {
            return Err(AppError::internal("date"));
        }
        let out = file_path(&path, &["pdf"])?;
        let mut d = record::changes(&old, &new, &changes, skipped[0], skipped[1], &when)?;
        let n = pu::pages(&d).len();
        a.sessions.write(&out, pu::save(&mut d)?, None, n)?;
        Ok(path)
    })
    .await
}

fn review_id(old: &str, new: &str) -> Res<String> {
    let ok = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit());
    if ok(old) && ok(new) {
        Ok(format!("{old}{new}"))
    } else {
        Err(AppError::internal("review id"))
    }
}

/// Decisions and notes made earlier about these two files.
#[tauri::command]
pub async fn review_get(app: AppState<'_>, old: String, new: String) -> Res<Option<String>> {
    work(&app, move |a| a.db.review(&review_id(&old, &new)?)).await
}

#[tauri::command]
pub async fn review_set(app: AppState<'_>, old: String, new: String, body: String) -> Res<()> {
    work(&app, move |a| {
        if body.len() > 4_000_000 {
            return Err(AppError::new(
                "review",
                "These notes are too long to keep.",
                "Shorten them, or save the report.",
            ));
        }
        a.db.set_review(&review_id(&old, &new)?, &body)
    })
    .await
}
