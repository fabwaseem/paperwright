// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Pretend printers, to test what no test may do to a real one: being absent,
//! offline or failing halfway. Compiled into development builds only.
use crate::engine::print::{Abilities, Paper, PrintJob, PrintSystem, Printer, Setup, Sheet};
use crate::engine::render::Piece;
use crate::error::{AppError, Res};
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Standin {
    pub names: Vec<String>,
    pub trouble: Option<String>,
    /// The side, counted from one, on which the job breaks.
    pub breaks_at: Option<usize>,
    pub slow_ms: u64,
}

impl Standin {
    /// Set up by the end-to-end tests through a file in their own data folder.
    pub fn read(dir: &Path) -> Option<Standin> {
        serde_json::from_slice(&std::fs::read(dir.join("standin-printers.json")).ok()?).ok()
    }
}

impl PrintSystem for Standin {
    fn printers(&self) -> Res<Vec<Printer>> {
        let trouble = match self.trouble.as_deref() {
            Some("offline") => Some("offline"),
            Some("paper") => Some("paper"),
            _ => None,
        };
        Ok(self
            .names
            .iter()
            .enumerate()
            .map(|(i, n)| Printer {
                name: n.clone(),
                default: i == 0,
                trouble,
                waiting: 0,
                to_file: false,
            })
            .collect())
    }
    fn abilities(&self, _: &str) -> Res<Abilities> {
        Ok(Abilities {
            color: true,
            two_sided: true,
            copies: 99,
            collate: true,
            papers: vec![
                Paper {
                    id: 9,
                    name: "A4".into(),
                    w: 595.0,
                    h: 842.0,
                },
                Paper {
                    id: 11,
                    name: "A5".into(),
                    w: 420.0,
                    h: 595.0,
                },
            ],
            paper: Some(9),
        })
    }
    fn sheet(&self, setup: &Setup, landscape: bool) -> Res<Sheet> {
        let (w, h) = if setup.paper == Some(11) {
            (420.0, 595.0)
        } else {
            (595.0, 842.0)
        };
        let (w, h) = if landscape { (h, w) } else { (w, h) };
        Ok(Sheet {
            w,
            h,
            left: 12.0,
            top: 12.0,
            width: w - 24.0,
            height: h - 24.0,
            dpi_x: 150.0,
            dpi_y: 150.0,
        })
    }
    fn start(&self, setup: &Setup, _: u32, _: &str, _: Option<&Path>) -> Res<Box<dyn PrintJob>> {
        Ok(Box::new(Job {
            me: self.clone(),
            setup: setup.clone(),
            side: 0,
        }))
    }
}

struct Job {
    me: Standin,
    setup: Setup,
    side: usize,
}

impl PrintJob for Job {
    fn begin(&mut self, landscape: bool) -> Res<Sheet> {
        self.side += 1;
        std::thread::sleep(std::time::Duration::from_millis(self.me.slow_ms));
        if self.me.breaks_at == Some(self.side) {
            return Err(AppError::new(
                "print_failed",
                "The printer did not accept the job.",
                "Check the printer and its queue in Windows Settings, then print again.",
            ));
        }
        self.me.sheet(&self.setup, landscape)
    }
    fn draw(&mut self, _: &Piece, _: [i32; 4]) -> Res<()> {
        Ok(())
    }
    fn end(&mut self) -> Res<()> {
        Ok(())
    }
    fn finish(self: Box<Self>) -> Res<()> {
        Ok(())
    }
}
