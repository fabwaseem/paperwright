// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
use serde::Serialize;

/// Every failure the user can see: what went wrong, and what to do next.
#[derive(Debug, Clone, thiserror::Error, Serialize)]
#[error("{message} {hint}")]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
    pub hint: String,
}

pub type Res<T> = Result<T, AppError>;

impl AppError {
    pub fn new(code: &'static str, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: hint.into(),
        }
    }
    pub fn damaged(detail: impl std::fmt::Display) -> Self {
        tracing::warn!(%detail, "document structure problem");
        Self::new(
            "damaged",
            "Part of this PDF is damaged or uses an unusual structure.",
            "You can still view it. Try printing it to a new PDF and editing that copy.",
        )
    }
    pub fn internal(detail: impl std::fmt::Display) -> Self {
        tracing::error!(%detail, "internal error");
        Self::new(
            "internal",
            "Something went wrong inside Paperwright.",
            "Your file on disk was not changed. Try again, or reopen the file.",
        )
    }
    pub fn cancelled() -> Self {
        Self::new("cancelled", "Stopped.", "Finished files were kept.")
    }
}

impl From<lopdf::Error> for AppError {
    fn from(e: lopdf::Error) -> Self {
        AppError::damaged(e)
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        tracing::warn!(error = %e, "io error");
        match e.kind() {
            K::NotFound => AppError::new(
                "not_found",
                "That file is no longer there.",
                "Check whether it was moved or renamed.",
            ),
            K::PermissionDenied => AppError::new(
                "denied",
                "The system would not allow access to that file.",
                "Close other programs using it, or choose another folder.",
            ),
            K::StorageFull => AppError::new(
                "disk_full",
                "The disk is full.",
                "Free some space, or save to another drive.",
            ),
            _ => AppError::new(
                "io",
                "The file could not be read or written.",
                "Check that the drive is connected and the file is not open elsewhere.",
            ),
        }
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!(error = %e, "settings database");
        AppError::new(
            "settings",
            "Paperwright could not read or save its settings.",
            "Check that the data folder in Settings is writable.",
        )
    }
}
