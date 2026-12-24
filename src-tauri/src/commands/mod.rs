// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Thin commands: check arguments, hand over to the engine, return plain data.
pub mod compare;
pub mod documents;
pub mod edits;
pub mod jobs;
pub mod print;
pub mod settings;
pub mod share;

use crate::db::Db;
use crate::engine::jobs::Stops;
use crate::engine::recover::Rescue;
use crate::engine::session::Sessions;
use crate::error::{AppError, Res};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct App {
    pub sessions: Sessions,
    pub db: Db,
    pub stops: Stops,
    pub data_dir: PathBuf,
    pub resource_dir: PathBuf,
    pub rescue: Rescue,
    /// Files opened before the interface was ready. `None` once it has asked for them.
    pub waiting: Mutex<Option<Vec<String>>>,
}

pub type AppState<'a> = tauri::State<'a, Arc<App>>;

/// Run blocking work away from the interface thread.
pub async fn work<T: Send + 'static>(
    app: &AppState<'_>,
    f: impl FnOnce(Arc<App>) -> Res<T> + Send + 'static,
) -> Res<T> {
    let a = Arc::clone(app);
    tauri::async_runtime::spawn_blocking(move || f(a))
        .await
        .map_err(AppError::internal)?
}

/// A path from the interface: absolute, ordinary, with one of these endings.
pub fn file_path(p: &str, ext: &[&str]) -> Res<PathBuf> {
    let path = PathBuf::from(p);
    let bad = |m: &str| AppError::new("path", m, "Choose the file again with the file picker.");
    if !path.is_absolute()
        || p.starts_with(r"\\.\")
        || p.starts_with(r"\\?\GLOBALROOT")
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(bad("That file location is not valid."));
    }
    let ok = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ext.iter().any(|x| x.eq_ignore_ascii_case(e)));
    if !ok {
        return Err(bad(&format!(
            "That file is not a {} file.",
            ext.first().unwrap_or(&"known").to_uppercase()
        )));
    }
    Ok(path)
}

pub fn folder(p: &str) -> Res<PathBuf> {
    let path = PathBuf::from(p);
    if !path.is_absolute() || !Path::is_dir(&path) {
        return Err(AppError::new(
            "path",
            "That folder does not exist.",
            "Choose another folder.",
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn paths_are_checked() {
        assert!(file_path("/a/b.PDF", &["pdf"]).is_ok());
        for p in ["b.pdf", "/a/../b.pdf", "/a/b.exe", "/dev/null", ""] {
            assert!(file_path(p, &["pdf"]).is_err(), "{p}");
        }
        assert!(folder("/definitely/not/here").is_err());
    }
    #[cfg(windows)]
    #[test]
    fn paths_are_checked() {
        assert!(file_path(r"C:\a\b.PDF", &["pdf"]).is_ok());
        for p in [
            r"b.pdf",
            r"C:\a\..\b.pdf",
            r"\\.\PhysicalDrive0",
            r"C:\a\b.exe",
            "",
        ] {
            assert!(file_path(p, &["pdf"]).is_err(), "{p}");
        }
        assert!(folder(r"C:\definitely\not\here").is_err());
    }
}
