// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Making files safe to hand over: the check, redaction of many files, and the record.
use super::{AppState, file_path, folder, work};
use crate::core::record::Entry;
use crate::engine::check::{self, Findings};
use crate::engine::jobs::Progress;
use crate::engine::many::{self, Done, Finished, Survey, Wanted};
use crate::error::{AppError, Res};
use crate::platform;
use serde::Serialize;
use tauri::ipc::Channel;

#[tauri::command]
pub async fn inspect(
    app: AppState<'_>,
    key: u32,
    job: String,
    on: Channel<Progress>,
) -> Res<Findings> {
    work(&app, move |a| {
        let stop = a.stops.start(&job);
        let r = check::inspect(&a.sessions, key, &stop, &|p| {
            let _ = on.send(p);
        });
        a.stops.end(&job);
        r
    })
    .await
}

fn files(paths: &[String]) -> Res<Vec<std::path::PathBuf>> {
    paths.iter().map(|f| file_path(f, &["pdf"])).collect()
}

#[tauri::command]
pub async fn survey(
    app: AppState<'_>,
    paths: Vec<String>,
    wanted: Wanted,
    job: String,
    on: Channel<Progress>,
) -> Res<Survey> {
    work(&app, move |a| {
        let files = files(&paths)?;
        let stop = a.stops.start(&job);
        let r = many::survey(
            &a.sessions,
            &*platform::ocr(),
            &files,
            &wanted,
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

#[derive(Clone, Serialize)]
pub struct Tick {
    progress: Progress,
    item: Option<Done>,
}

fn moment(when: &str) -> Res<&str> {
    if when.len() > 80 || when.chars().any(char::is_control) {
        Err(AppError::internal("date"))
    } else {
        Ok(when)
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn redact_many(
    app: AppState<'_>,
    paths: Vec<String>,
    wanted: Wanted,
    out: String,
    when: String,
    job: String,
    on: Channel<Tick>,
) -> Res<Finished> {
    work(&app, move |a| {
        let (files, out) = (files(&paths)?, folder(&out)?);
        let stop = a.stops.start(&job);
        let r = many::redact(
            &a.sessions,
            &*platform::ocr(),
            &files,
            &wanted,
            &out,
            moment(&when)?,
            &stop,
            &|progress, item| {
                let _ = on.send(Tick { progress, item });
            },
        );
        a.stops.end(&job);
        r
    })
    .await
}

#[tauri::command]
pub async fn save_record(
    app: AppState<'_>,
    entry: Entry,
    path: String,
    when: String,
) -> Res<String> {
    work(&app, move |a| {
        let p = file_path(&path, &["pdf"])?;
        many::save_record(&a.sessions, &[entry], moment(&when)?, &p)?;
        Ok(path)
    })
    .await
}
