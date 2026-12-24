// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Paperwright: an offline PDF editor.
pub mod commands;
pub mod core;
pub mod db;
pub mod engine;
pub mod error;
pub mod platform;

use commands::App;
use engine::recover::Rescue;
use engine::render::{Lane, Renderer};
use engine::session::Sessions;
use platform::PDFIUM;
use std::sync::{Arc, Mutex};
use tauri::http::{Request, Response, StatusCode};
use tauri::{Emitter, Manager, UriSchemeResponder};

/// Answers a page picture request, even if the work behind it is thrown away.
struct Reply(Option<UriSchemeResponder>);

impl Reply {
    fn send(mut self, status: StatusCode, body: Vec<u8>) {
        if let Some(r) = self.0.take() {
            r.respond(answer(status, body));
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(r) = self.0.take() {
            r.respond(answer(StatusCode::SERVICE_UNAVAILABLE, vec![]));
        }
    }
}

fn answer(status: StatusCode, body: Vec<u8>) -> Response<Vec<u8>> {
    let mut r = Response::new(body);
    *r.status_mut() = status;
    let h = r.headers_mut();
    h.insert(
        "Content-Type",
        tauri::http::HeaderValue::from_static("image/bmp"),
    );
    h.insert(
        "Cache-Control",
        tauri::http::HeaderValue::from_static("no-store"),
    );
    r
}

/// `/{document}/{revision}/{page}/{width}/{annotations}`
fn page_picture(app: &tauri::AppHandle, req: &Request<Vec<u8>>, to: UriSchemeResponder) {
    let reply = Reply(Some(to));
    let p: Vec<u32> = req
        .uri()
        .path()
        .split('/')
        .filter_map(|s| s.parse().ok())
        .collect();
    let (&[key, _, page, width, annots], Some(state)) = (&p[..], app.try_state::<Arc<App>>())
    else {
        return reply.send(StatusCode::BAD_REQUEST, vec![]);
    };
    state.sessions.renderer.submit(
        Lane::View,
        move |c| {
            let (d, i) = (c.doc(key)?, page as usize);
            if i >= d.pages().len() as usize {
                return Ok(None);
            }
            Ok(Some(
                if engine::print::is_copy(key) {
                    engine::render::proof(d, i, width)?
                } else {
                    engine::render::render(d, i, width, annots == 1)?
                }
                .into_bmp(),
            ))
        },
        move |r| match r {
            Ok(Some(b)) => reply.send(StatusCode::OK, b),
            // The page was deleted while its picture was on the way. The next revision asks again.
            Ok(None) => reply.send(StatusCode::NO_CONTENT, vec![]),
            Err(_) => reply.send(StatusCode::NOT_FOUND, vec![]),
        },
    );
}

fn pdf_args<'a>(args: impl Iterator<Item = &'a String>) -> Vec<String> {
    args.skip(1)
        .filter(|a| a.to_lowercase().ends_with(".pdf") && std::path::Path::new(a).is_absolute())
        .cloned()
        .collect()
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = match std::env::var_os("PAPERWRIGHT_DATA_DIR") {
        Some(d) => d.into(),
        None => app.path().app_data_dir()?,
    };
    std::fs::create_dir_all(&data_dir)?;
    let log = std::fs::File::create(data_dir.join("paperwright.log")).ok();
    let sub = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false);
    let _ = match log {
        Some(f) => sub.with_writer(Mutex::new(f)).try_init(),
        None => sub.try_init(),
    };
    // Installed: beside the program. Development: in the project's resources.
    let here = app.path().resource_dir()?;
    // A macOS app keeps its libraries in Contents/Frameworks, beside Contents/Resources.
    let places = [here.clone(), here.join("../Frameworks")];
    #[cfg(debug_assertions)]
    let (here, places) = {
        let dev = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let [a, b] = places;
        let found = here.join("sample.pdf").exists();
        (
            if found { here } else { dev.clone() },
            [a, b, dev.join("pdfium")],
        )
    };
    let engine = places
        .iter()
        .map(|p| p.join(PDFIUM))
        .find(|p| p.exists())
        .unwrap_or_else(|| here.join(PDFIUM));
    let db = db::Db::open(&data_dir.join("paperwright.db")).map_err(|e| e.to_string())?;
    let args: Vec<String> = std::env::args().collect();
    let rescue = Rescue::new(data_dir.join("recovery"));
    let state = Arc::new(App {
        sessions: Sessions::new(Renderer::start(engine)),
        db,
        stops: Default::default(),
        data_dir,
        resource_dir: here,
        waiting: Mutex::new(Some(pdf_args(args.iter()))),
        rescue,
    });
    app.manage(state.clone());
    std::thread::Builder::new()
        .name("rescue".into())
        .spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(5));
                let on = state.db.get("recovery").ok().flatten().as_deref() != Some("off");
                state.rescue.keep(&state.sessions, on);
            }
        })?;
    if let Some(w) = app.get_webview_window("main") {
        platform::snap_button(&w);
        // The interface shows the window once it has drawn; this is the safety net.
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(4));
            let _ = w.show();
        });
    }
    Ok(())
}

/// Files opened from outside go to the window that is already there.
fn hand_over(app: &tauri::AppHandle, files: Vec<String>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    let _ = app.emit("open-files", files);
}

/// The menu at the top of a Mac's screen. Quitting asks about unsaved work first, and the rest of
/// the standard menu is left out, because its keys would take shortcuts away from the document.
#[cfg(target_os = "macos")]
fn mac_menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let quit = MenuItemBuilder::with_id("quit", "Quit Paperwright")
        .accelerator("Cmd+Q")
        .build(app)?;
    let main = SubmenuBuilder::new(app, "Paperwright")
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .cut()
        .copy()
        .paste()
        .build()?;
    let window = SubmenuBuilder::new(app, "Window").minimize().build()?;
    MenuBuilder::new(app)
        .items(&[&main, &edit, &window])
        .build()
}

pub fn run() {
    use tauri_plugin_window_state::StateFlags;
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(mac_menu).on_menu_event(|app, e| {
        if e.id() == "quit" {
            let _ = app.emit("quit", ());
        }
    });
    let built = builder
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            hand_over(app, pdf_args(args.iter()));
        }))
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("page", |ctx, req, to| {
            page_picture(ctx.app_handle(), &req, to)
        })
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            commands::documents::open_file,
            commands::documents::open_sample,
            commands::documents::close_doc,
            commands::documents::save_doc,
            commands::documents::undo,
            commands::documents::page_layer,
            commands::documents::outline,
            commands::documents::page_annots,
            commands::documents::all_annots,
            commands::documents::form_fields,
            commands::documents::text_lines,
            commands::documents::find,
            commands::documents::list_folder,
            commands::edits::annot_create,
            commands::edits::annot_update,
            commands::edits::annot_delete,
            commands::edits::sign,
            commands::edits::field_set,
            commands::edits::flatten,
            commands::edits::arrange,
            commands::edits::insert_files,
            commands::edits::insert_from,
            commands::edits::insert_blank,
            commands::edits::merge_files,
            commands::edits::extract_pages,
            commands::edits::split_doc,
            commands::edits::text_replace,
            commands::edits::redact,
            commands::edits::watermark,
            commands::edits::number_pages,
            commands::edits::sanitize,
            commands::edits::compress_copy,
            commands::edits::protect_copy,
            commands::jobs::stop_job,
            commands::jobs::ocr_languages,
            commands::jobs::ocr_doc,
            commands::jobs::export_images,
            commands::jobs::export_text,
            commands::jobs::images_to_pdf,
            commands::jobs::batch,
            commands::print::printers,
            commands::print::printer_settings,
            commands::print::printer_abilities,
            commands::print::print_open,
            commands::print::print_close,
            commands::print::print_preview,
            commands::print::print_doc,
            commands::share::inspect,
            commands::compare::compare_open,
            commands::compare::compare_close,
            commands::compare::compare_run,
            commands::compare::compare_report,
            commands::compare::review_get,
            commands::compare::review_set,
            commands::settings::interface_size,
            commands::settings::rescued,
            commands::settings::rescue_open,
            commands::settings::rescue_forget,
            commands::settings::leave,
            commands::share::survey,
            commands::share::redact_many,
            commands::share::save_record,
            commands::settings::boot,
            commands::settings::setting_set,
            commands::settings::list_recents,
            commands::settings::forget_recent,
            commands::settings::remember_position,
            commands::settings::signatures,
            commands::settings::signature_add,
            commands::settings::signature_delete,
            commands::settings::export_data,
            commands::settings::show_data_folder,
            commands::settings::show_licences,
            commands::settings::show_in_folder,
            commands::settings::open_link,
        ])
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(|_app, _event| {
            // Finder hands files over as an event, not on the command line.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                let files: Vec<String> = urls
                    .iter()
                    .filter_map(|u| u.to_file_path().ok())
                    .map(|p| p.display().to_string())
                    .collect();
                if let Some(s) = _app.try_state::<Arc<App>>()
                    && let Ok(mut w) = s.waiting.lock()
                    && let Some(w) = w.as_mut()
                {
                    w.extend(files);
                } else {
                    hand_over(_app, files);
                }
            }
        }),
        Err(e) => {
            tracing::error!(%e, "startup");
            eprintln!("Paperwright could not start: {e}");
            std::process::exit(1);
        }
    }
}
