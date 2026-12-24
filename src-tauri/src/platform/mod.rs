// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Everything that depends on the operating system sits behind a trait.
use crate::engine::print::PrintSystem;
use crate::error::Res;

/// A word in pixels from the top left corner.
#[derive(Debug, Clone)]
pub struct SeenWord {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub trait Ocr: Send + Sync {
    /// Whether this system has text recognition at all. Where it has none, pictures are reported as unread.
    fn available(&self) -> bool {
        true
    }
    /// Installed languages: tag and display name.
    fn languages(&self) -> Res<Vec<(String, String)>>;
    /// Longest picture side the engine accepts.
    fn max_side(&self) -> u32;
    fn read(&self, bgrx: &[u8], w: u32, h: u32, language: Option<&str>) -> Res<Vec<SeenWord>>;
}

/// Offer the system's window layouts over the drawn maximise button.
#[cfg(windows)]
pub fn snap_button(w: &tauri::WebviewWindow) {
    use tauri::Emitter;
    if let Ok(h) = w.hwnd() {
        let app = w.clone();
        snap::attach(
            h.0 as isize,
            Box::new(move |on| {
                let _ = app.emit("maximise-hover", on);
            }),
        );
    }
}
#[cfg(not(windows))]
pub fn snap_button(_: &tauri::WebviewWindow) {}

/// The interface is drawn at this size now, so native parts over it must follow.
pub fn interface_size(percent: i32) {
    #[cfg(windows)]
    snap::resized(percent);
    #[cfg(not(windows))]
    let _ = percent;
}

/// The PDF engine's file name on this system.
pub const PDFIUM: &str = if cfg!(windows) {
    "pdfium.dll"
} else if cfg!(target_os = "macos") {
    "libpdfium.dylib"
} else {
    "libpdfium.so"
};

/// What this system can do, so the interface never offers a button that cannot work.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Able {
    pub print: bool,
    pub ocr: bool,
}
pub const ABLE: Able = Able {
    print: cfg!(windows),
    ocr: cfg!(windows),
};

/// The printers of this computer.
#[cfg(windows)]
pub fn printing() -> Box<dyn PrintSystem> {
    Box::new(windows_print::WindowsPrint)
}
#[cfg(windows)]
pub fn ocr() -> Box<dyn Ocr> {
    Box::new(windows_ocr::WindowsOcr)
}
#[cfg(not(windows))]
pub fn printing() -> Box<dyn PrintSystem> {
    Box::new(missing::Missing)
}
#[cfg(not(windows))]
pub fn ocr() -> Box<dyn Ocr> {
    Box::new(missing::Missing)
}

#[cfg(not(windows))]
mod missing;
#[cfg(windows)]
mod snap;
#[cfg(debug_assertions)]
pub mod standin;
#[cfg(windows)]
mod windows_ocr;
#[cfg(windows)]
mod windows_print;
