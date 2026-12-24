// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
fn main() {
    if std::path::Path::new("tauri.conf.json").exists() {
        tauri_build::build()
    }
}
