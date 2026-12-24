// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Writing without ever leaving a half-written or broken file behind.
use crate::error::{AppError, Res};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Write to a temporary file beside the target, read it back, let `check`
/// approve it, and only then swap it in.
pub fn write_checked(path: &Path, bytes: &[u8], check: impl FnOnce(Vec<u8>) -> Res<()>) -> Res<()> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .ok_or_else(|| {
            AppError::new(
                "path",
                "That location cannot be used.",
                "Choose a folder on your computer.",
            )
        })?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".paperwright-")
        .suffix(".tmp")
        .tempfile_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    let back = std::fs::read(tmp.path())?;
    if back != bytes {
        return Err(AppError::new(
            "verify",
            "The file did not arrive on the disk correctly.",
            "Your original is unchanged. Try saving to another drive.",
        ));
    }
    check(back)?;
    tmp.persist(path).map_err(|e| AppError::from(e.error))?;
    Ok(())
}

/// `name.pdf`, then `name (2).pdf`, and so on: batch output never overwrites.
pub fn free_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let stem = safe_name(stem);
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|i| dir.join(format!("{stem} ({i}).{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

pub fn safe_name(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(120)
        .collect();
    let t = t.trim().trim_end_matches('.').to_owned();
    let up = t.split('.').next().unwrap_or("").to_uppercase();
    let reserved = matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (up.len() == 4 && (up.starts_with("COM") || up.starts_with("LPT")));
    if t.is_empty() {
        "document".into()
    } else if reserved {
        format!("_{t}")
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_check_keeps_the_original() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.pdf");
        std::fs::write(&p, b"original").unwrap();
        let e = write_checked(&p, b"new", |_| Err(AppError::internal("no"))).unwrap_err();
        assert_eq!(e.code, "internal");
        assert_eq!(std::fs::read(&p).unwrap(), b"original");
        assert_eq!(
            std::fs::read_dir(d.path()).unwrap().count(),
            1,
            "temporary file is gone"
        );
        write_checked(&p, b"new", |_| Ok(())).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"new");
    }
    #[test]
    fn names() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.pdf"), b"").unwrap();
        assert!(free_path(d.path(), "a", "pdf").ends_with("a (2).pdf"));
        assert_eq!(safe_name("a/b:c?"), "a_b_c_");
        assert_eq!(safe_name("NUL"), "_NUL");
        assert_eq!(safe_name(" .. "), "document");
    }
}
