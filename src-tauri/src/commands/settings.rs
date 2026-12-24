// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
use super::{AppState, file_path, work};
use crate::core::annots::{self, SignatureArt};
use crate::db::{Recent, SavedSignature};
use crate::engine::recover::Left;
use crate::engine::session::DocState;
use crate::error::{AppError, Res};
use serde::Serialize;
use std::collections::BTreeMap;
use tauri_plugin_opener::OpenerExt;

/// Settings the interface may read and write. Anything else in the table is left alone.
const KEYS: &[&str] = &[
    "theme",
    "layout",
    "leftPanel",
    "leftWidth",
    "rightWidth",
    "author",
    "annotStyle",
    "onboarded",
    "ocrLanguage",
    "batch",
    "print",
    "recovery",
    "size",
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    settings: BTreeMap<String, String>,
    recents: Vec<Recent>,
    version: &'static str,
    data_dir: String,
    open: Vec<String>,
    engine_error: Option<AppError>,
    able: crate::platform::Able,
}

fn recents(a: &super::App) -> Res<Vec<Recent>> {
    let mut v = a.db.recents()?;
    // Network folders can take many seconds to answer, so only local files are checked.
    for r in &mut v {
        r.missing = !r.path.starts_with(r"\\") && !std::path::Path::new(&r.path).exists();
    }
    Ok(v)
}

#[tauri::command]
pub async fn boot(app: AppState<'_>) -> Res<Boot> {
    work(&app, |a| {
        let engine_error = a
            .sessions
            .renderer
            .run(crate::engine::render::Lane::View, |c| {
                Ok(c.pdfium.as_ref().err().cloned())
            })?;
        Ok(Boot {
            settings: a
                .db
                .all_settings()?
                .into_iter()
                .filter(|s| KEYS.contains(&s.0.as_str()))
                .collect(),
            recents: recents(&a)?,
            version: env!("CARGO_PKG_VERSION"),
            data_dir: a.data_dir.display().to_string(),
            open: a
                .waiting
                .lock()
                .ok()
                .and_then(|mut w| w.take())
                .unwrap_or_default(),
            engine_error,
            able: crate::platform::ABLE,
        })
    })
    .await
}

#[tauri::command]
pub async fn setting_set(app: AppState<'_>, key: String, value: String) -> Res<()> {
    work(&app, move |a| {
        if !KEYS.contains(&key.as_str()) || value.len() > 20_000 {
            return Err(AppError::internal("unknown setting"));
        }
        a.db.set(&key, &value)
    })
    .await
}

#[tauri::command]
pub async fn list_recents(app: AppState<'_>) -> Res<Vec<Recent>> {
    work(&app, |a| recents(&a)).await
}

#[tauri::command]
pub async fn forget_recent(app: AppState<'_>, path: Option<String>) -> Res<Vec<Recent>> {
    work(&app, move |a| {
        a.db.forget_recent(path.as_deref())?;
        recents(&a)
    })
    .await
}

#[tauri::command]
pub async fn remember_position(
    app: AppState<'_>,
    path: String,
    page: i64,
    zoom: String,
) -> Res<()> {
    work(&app, move |a| a.db.set_position(&path, page, &zoom)).await
}

#[tauri::command]
pub async fn signatures(app: AppState<'_>) -> Res<Vec<SavedSignature>> {
    work(&app, |a| a.db.signatures()).await
}

#[tauri::command]
pub async fn signature_add(
    app: AppState<'_>,
    art: SignatureArt,
    color: [f64; 3],
) -> Res<Vec<SavedSignature>> {
    work(&app, move |a| {
        let aspect = annots::art_aspect(&art)?;
        a.db.add_signature(
            &serde_json::to_string(&art).map_err(AppError::internal)?,
            &serde_json::to_string(&color).map_err(AppError::internal)?,
            aspect,
        )?;
        a.db.signatures()
    })
    .await
}

#[tauri::command]
pub async fn signature_delete(app: AppState<'_>, id: i64) -> Res<Vec<SavedSignature>> {
    work(&app, move |a| {
        a.db.delete_signature(id)?;
        a.db.signatures()
    })
    .await
}

/// Everything Paperwright stores, as one readable JSON file. Your PDFs are not part of it.
#[tauri::command]
pub async fn export_data(app: AppState<'_>, path: String) -> Res<()> {
    work(&app, move |a| {
        let out = file_path(&path, &["json"])?;
        let j = serde_json::json!({ "app": "Paperwright", "version": env!("CARGO_PKG_VERSION"), "settings": a.db.all_settings()?.into_iter().filter(|s| KEYS.contains(&s.0.as_str())).collect::<BTreeMap<_, _>>(), "recentFiles": a.db.recents()?, "signatures": a.db.signatures()? });
        let b = serde_json::to_vec_pretty(&j).map_err(AppError::internal)?;
        crate::engine::files::write_checked(&out, &b, |_| Ok(()))
    })
    .await
}

#[tauri::command]
pub fn show_data_folder(app: tauri::AppHandle, state: AppState<'_>) -> Res<()> {
    app.opener()
        .open_path(state.data_dir.display().to_string(), None::<&str>)
        .map_err(AppError::internal)
}

/// The licence of Paperwright and the notices of everything it is built with.
#[tauri::command]
pub fn show_licences(app: tauri::AppHandle, state: AppState<'_>) -> Res<()> {
    app.opener()
        .open_path(
            state.resource_dir.join("licences").display().to_string(),
            None::<&str>,
        )
        .map_err(AppError::internal)
}

#[tauri::command]
pub fn show_in_folder(app: tauri::AppHandle, path: String) -> Res<()> {
    let p = std::path::PathBuf::from(&path);
    if !p.is_absolute() || !p.exists() {
        return Err(AppError::new(
            "not_found",
            "That file is no longer there.",
            "It may have been moved or renamed.",
        ));
    }
    app.opener()
        .reveal_item_in_dir(p)
        .map_err(AppError::internal)
}

/// Open a web or mail link in the user's own browser. Nothing else is allowed.
#[tauri::command]
pub fn open_link(app: tauri::AppHandle, url: String) -> Res<()> {
    let ok = ["https://", "http://", "mailto:"]
        .iter()
        .any(|p| url.starts_with(p))
        && url.len() < 4000
        && !url.chars().any(char::is_control);
    if !ok {
        return Err(AppError::new(
            "link",
            "That link cannot be opened.",
            "Only web and email links are supported.",
        ));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(AppError::internal)
}

/// Draw the whole interface larger, for people who need bigger text.
#[tauri::command]
pub async fn interface_size(window: tauri::WebviewWindow, percent: i32) -> Res<()> {
    let percent = percent.clamp(90, 200);
    window
        .set_zoom(f64::from(percent) / 100.0)
        .map_err(AppError::internal)?;
    crate::platform::interface_size(percent);
    Ok(())
}

/// Unsaved work left behind by a crash or a power cut.
#[tauri::command]
pub async fn rescued(app: AppState<'_>) -> Res<Vec<Left>> {
    work(&app, |a| Ok(a.rescue.left())).await
}

#[tauri::command]
pub async fn rescue_open(app: AppState<'_>, id: String, password: Option<String>) -> Res<DocState> {
    work(&app, move |a| a.rescue.open(&a.sessions, &id, password)).await
}

#[tauri::command]
pub async fn rescue_forget(app: AppState<'_>, id: String) -> Res<()> {
    work(&app, move |a| {
        a.rescue.forget(&id);
        Ok(())
    })
    .await
}

/// The user has decided about all unsaved work and is closing the app.
#[tauri::command]
pub async fn leave(app: AppState<'_>) -> Res<()> {
    work(&app, |a| {
        a.rescue.leave();
        Ok(())
    })
    .await
}
