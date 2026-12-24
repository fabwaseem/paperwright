// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Printing and text recognition on systems where Paperwright has neither yet.
//! The interface hides both there; these answers are the safety net behind it.
use super::{Ocr, SeenWord};
use crate::engine::print::{Abilities, PrintJob, PrintSystem, Printer, Setup, Sheet};
use crate::error::{AppError, Res};
use std::path::Path;

pub struct Missing;

fn no_printing<T>() -> Res<T> {
    Err(AppError::new(
        "print",
        "Paperwright can only print on Windows for now.",
        "Save the PDF and print it from another program.",
    ))
}

impl PrintSystem for Missing {
    fn printers(&self) -> Res<Vec<Printer>> {
        no_printing()
    }
    fn abilities(&self, _: &str) -> Res<Abilities> {
        no_printing()
    }
    fn sheet(&self, _: &Setup, _: bool) -> Res<Sheet> {
        no_printing()
    }
    fn start(&self, _: &Setup, _: u32, _: &str, _: Option<&Path>) -> Res<Box<dyn PrintJob>> {
        no_printing()
    }
}

impl Ocr for Missing {
    fn available(&self) -> bool {
        false
    }
    fn languages(&self) -> Res<Vec<(String, String)>> {
        Ok(vec![])
    }
    fn max_side(&self) -> u32 {
        4000
    }
    fn read(&self, _: &[u8], _: u32, _: u32, _: Option<&str>) -> Res<Vec<SeenWord>> {
        Err(AppError::new(
            "ocr",
            "Paperwright can only recognise text in pictures on Windows for now.",
            "Read these pages yourself.",
        ))
    }
}
