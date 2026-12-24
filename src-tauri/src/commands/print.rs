// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
use super::{App, AppState, file_path, work};
use crate::engine::jobs::Progress;
use crate::engine::print::{self, Abilities, Preview, PrintSystem, Printed, Printer, Ready, Setup};
use crate::error::{AppError, Res};
use crate::platform;
use tauri::ipc::Channel;
use tauri_plugin_opener::OpenerExt;

fn system(_app: &App) -> Box<dyn PrintSystem> {
    #[cfg(debug_assertions)]
    if let Some(s) = platform::standin::Standin::read(&_app.data_dir) {
        return Box::new(s);
    }
    platform::printing()
}

#[tauri::command]
pub async fn printers(app: AppState<'_>) -> Res<Vec<Printer>> {
    work(&app, |a| system(&a).printers()).await
}

#[tauri::command]
pub fn printer_settings(app: tauri::AppHandle) -> Res<()> {
    if !platform::ABLE.print {
        return Err(AppError::internal("printer settings"));
    }
    app.opener()
        .open_url("ms-settings:printers", None::<&str>)
        .map_err(AppError::internal)
}

#[tauri::command]
pub async fn printer_abilities(app: AppState<'_>, printer: String) -> Res<Abilities> {
    work(&app, move |a| system(&a).abilities(&printer)).await
}

/// Freeze the document as it is now. Preview and paper both come from this copy.
#[tauri::command]
pub async fn print_open(app: AppState<'_>, key: u32) -> Res<Ready> {
    work(&app, move |a| print::prepare(&a.sessions, key)).await
}

#[tauri::command]
pub async fn print_close(app: AppState<'_>, copy: u32) -> Res<()> {
    if print::is_copy(copy) {
        app.sessions.renderer.close(copy);
    }
    Ok(())
}

#[tauri::command]
pub async fn print_preview(app: AppState<'_>, key: u32, setup: Setup, at: usize) -> Res<Preview> {
    work(&app, move |a| {
        print::preview(
            &*system(&a),
            &a.sessions.state(key)?.opened.pages,
            &setup,
            at,
        )
    })
    .await
}

/// Print, from a fresh copy so the document can be edited or closed meanwhile.
#[tauri::command]
pub async fn print_doc(
    app: AppState<'_>,
    key: u32,
    setup: Setup,
    output: Option<String>,
    job: String,
    on: Channel<Progress>,
) -> Res<Printed> {
    work(&app, move |a| {
        let sys = system(&a);
        let to_file = sys
            .printers()?
            .into_iter()
            .find(|p| p.name == setup.printer)
            .map(|p| p.to_file);
        let out = match (to_file, output) {
            (None, _) => {
                return Err(AppError::new(
                    "printer_gone",
                    format!("The printer “{}” is no longer there.", setup.printer),
                    "Choose another printer.",
                ));
            }
            (Some(true), Some(o)) => Some(file_path(&o, &["pdf", "xps", "oxps", "prn"])?),
            (Some(true), None) => {
                return Err(AppError::new(
                    "path",
                    "This printer makes a file and needs a name for it.",
                    "Choose where to save it.",
                ));
            }
            (Some(false), _) => None,
        };
        let st = a.sessions.state(key)?;
        if out.is_some() && out.as_deref() == st.path.as_deref().map(std::path::Path::new) {
            return Err(AppError::new(
                "same_file",
                "The printed file needs its own name.",
                "Choose another file name, so the original stays as it is.",
            ));
        }
        let copy = print::prepare(&a.sessions, key)?;
        let stop = a.stops.start(&job);
        let r = print::print(
            &*sys,
            &a.sessions.renderer,
            &copy,
            &st.opened.pages,
            &st.name,
            &setup,
            out.as_deref(),
            &stop,
            &|p| {
                let _ = on.send(p);
            },
        );
        a.stops.end(&job);
        a.sessions.renderer.close(copy.key);
        r
    })
    .await
}
