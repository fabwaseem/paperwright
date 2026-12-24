// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Copies of unsaved work, so a crash or a power cut loses seconds and not an afternoon. A copy is
//! protected with the same password as its original and goes as soon as the work is saved or closed.
use crate::engine::files::write_checked;
use crate::engine::render::DocKey;
use crate::engine::session::{DocState, Sessions};
use crate::error::{AppError, Res};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Left {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub path: Option<PathBuf>,
    /// Seconds since 1970.
    pub when: u64,
}

#[derive(Default)]
struct Now {
    written: HashMap<DocKey, u64>,
    over: bool,
}

pub struct Rescue {
    dir: PathBuf,
    /// Tells this run's copies from those of earlier ones.
    run: String,
    now: Mutex<Now>,
}

static RUNS: AtomicU32 = AtomicU32::new(0);
fn secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Rescue {
    pub fn new(dir: PathBuf) -> Rescue {
        Rescue {
            dir,
            run: format!(
                "{:x}{:x}{:x}",
                secs(),
                std::process::id(),
                RUNS.fetch_add(1, Ordering::Relaxed)
            ),
            now: Mutex::default(),
        }
    }

    fn paths(&self, id: &str) -> Option<(PathBuf, PathBuf)> {
        // The name comes back from the interface, so it may only be one of ours.
        (!id.is_empty()
            && id.len() < 60
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .then(|| {
            (
                self.dir.join(format!("{id}.pdf")),
                self.dir.join(format!("{id}.json")),
            )
        })
    }

    /// Bring the copies up to date. Only documents that changed since last time are written.
    pub fn keep(&self, s: &Sessions, on: bool) {
        let Ok(mut now) = self.now.lock() else { return };
        if now.over {
            return;
        }
        let list = if on { s.unsaved(&now.written) } else { vec![] };
        let gone: Vec<DocKey> = now
            .written
            .keys()
            .filter(|k| !list.iter().any(|u| u.key == **k))
            .copied()
            .collect();
        for k in gone {
            self.forget(&format!("{}-{k}", self.run));
            now.written.remove(&k);
        }
        for u in list {
            let Some(bytes) = u.bytes else { continue };
            let left = Left {
                id: String::new(),
                name: u.name,
                path: u.path,
                when: secs(),
            };
            let Some((pdf, json)) = self.paths(&format!("{}-{}", self.run, u.key)) else {
                continue;
            };
            let done = std::fs::create_dir_all(&self.dir)
                .map_err(AppError::from)
                .and_then(|()| write_checked(&pdf, &bytes, |_| Ok(())))
                .and_then(|()| {
                    write_checked(
                        &json,
                        &serde_json::to_vec(&left).map_err(AppError::internal)?,
                        |_| Ok(()),
                    )
                });
            match done {
                Ok(()) => {
                    now.written.insert(u.key, u.state);
                }
                Err(e) => tracing::warn!(code = e.code, "recovery copy"),
            }
        }
    }

    /// What earlier runs left behind, newest first.
    pub fn left(&self) -> Vec<Left> {
        let Ok(d) = std::fs::read_dir(&self.dir) else {
            return vec![];
        };
        let mut v: Vec<Left> = d
            .filter_map(|e| {
                let p = e.ok()?.path();
                let id = p.file_stem()?.to_str()?.to_owned();
                if p.extension()? != "json"
                    || id.starts_with(&self.run)
                    || !p.with_extension("pdf").exists()
                {
                    return None;
                }
                let l: Left = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
                Some(Left { id, ..l })
            })
            .collect();
        v.sort_by_key(|l| std::cmp::Reverse(l.when));
        v
    }

    pub fn open(&self, s: &Sessions, id: &str, password: Option<String>) -> Res<DocState> {
        let gone = || {
            AppError::new(
                "not_found",
                "That recovery copy is no longer there.",
                "Open the file itself.",
            )
        };
        let l = self
            .left()
            .into_iter()
            .find(|l| l.id == id)
            .ok_or_else(gone)?;
        let (pdf, _) = self.paths(id).ok_or_else(gone)?;
        let d = s.add_rescued(l.path, l.name, std::fs::read(pdf)?, password)?;
        // The document is unsaved work of this run now. Its own copy comes first, then the old one goes.
        self.keep(s, true);
        if self
            .now
            .lock()
            .is_ok_and(|n| n.written.contains_key(&d.key))
        {
            self.forget(id);
        } else {
            tracing::warn!("the old recovery copy stays, because no new one could be written");
        }
        Ok(d)
    }

    pub fn forget(&self, id: &str) {
        if let Some((a, b)) = self.paths(id) {
            let _ = std::fs::remove_file(b);
            let _ = std::fs::remove_file(a);
        }
    }

    /// An orderly end: nothing of this run needs rescuing.
    pub fn leave(&self) {
        let Ok(mut now) = self.now.lock() else { return };
        now.over = true;
        for k in now.written.keys() {
            self.forget(&format!("{}-{k}", self.run));
        }
        now.written.clear();
    }
}
