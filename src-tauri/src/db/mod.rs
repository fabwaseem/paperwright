// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Settings, recent files and saved signatures in one SQLite file.
use crate::error::Res;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

pub struct Db(Mutex<Connection>);

const MIGRATIONS: &[&str] = &[
    "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
     CREATE TABLE recents (path TEXT PRIMARY KEY, name TEXT NOT NULL, opened INTEGER NOT NULL, pages INTEGER NOT NULL, page INTEGER NOT NULL DEFAULT 0, zoom TEXT NOT NULL DEFAULT '') STRICT;
     CREATE TABLE signatures (id INTEGER PRIMARY KEY, art TEXT NOT NULL, color TEXT NOT NULL, aspect REAL NOT NULL, created INTEGER NOT NULL) STRICT;",
    "CREATE TABLE reviews (id TEXT PRIMARY KEY, body TEXT NOT NULL, at INTEGER NOT NULL) STRICT;",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub path: String,
    pub name: String,
    pub opened: i64,
    pub pages: i64,
    pub page: i64,
    pub zoom: String,
    pub missing: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SavedSignature {
    pub id: i64,
    pub art: serde_json::Value,
    pub color: serde_json::Value,
    pub aspect: f64,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Db {
    pub fn open(path: &Path) -> Res<Db> {
        Self::init(Connection::open(path)?)
    }
    pub fn memory() -> Res<Db> {
        Self::init(Connection::open_in_memory()?)
    }
    fn init(mut c: Connection) -> Res<Db> {
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.pragma_update(None, "synchronous", "NORMAL")?;
        let v: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        for (i, m) in MIGRATIONS.iter().enumerate().skip(v) {
            let t = c.transaction()?;
            t.execute_batch(m)?;
            t.pragma_update(None, "user_version", i as i64 + 1)?;
            t.commit()?;
        }
        Ok(Db(Mutex::new(c)))
    }
    fn c(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn get(&self, key: &str) -> Res<Option<String>> {
        Ok(self
            .c()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }
    pub fn set(&self, key: &str, value: &str) -> Res<()> {
        self.c().execute(
            "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2",
            [key, value],
        )?;
        Ok(())
    }
    pub fn unset(&self, key: &str) -> Res<()> {
        self.c()
            .execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }
    pub fn all_settings(&self) -> Res<Vec<(String, String)>> {
        let c = self.c();
        let mut s = c.prepare("SELECT key, value FROM settings ORDER BY key")?;
        Ok(s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?)
    }
    pub fn touch_recent(&self, path: &str, name: &str, pages: usize) -> Res<()> {
        let c = self.c();
        c.execute("INSERT INTO recents (path, name, opened, pages) VALUES (?1, ?2, ?3, ?4) ON CONFLICT(path) DO UPDATE SET name = ?2, opened = ?3, pages = ?4", params![path, name, now(), pages as i64])?;
        c.execute("DELETE FROM recents WHERE path NOT IN (SELECT path FROM recents ORDER BY opened DESC LIMIT 40)", [])?;
        Ok(())
    }
    pub fn set_position(&self, path: &str, page: i64, zoom: &str) -> Res<()> {
        self.c().execute(
            "UPDATE recents SET page = ?2, zoom = ?3 WHERE path = ?1",
            params![path, page, zoom],
        )?;
        Ok(())
    }
    pub fn recents(&self) -> Res<Vec<Recent>> {
        let c = self.c();
        let mut s = c.prepare("SELECT path, name, opened, pages, page, zoom FROM recents ORDER BY opened DESC, rowid DESC")?;
        let v: Vec<Recent> = s
            .query_map([], |r| {
                Ok(Recent {
                    path: r.get(0)?,
                    name: r.get(1)?,
                    opened: r.get(2)?,
                    pages: r.get(3)?,
                    page: r.get(4)?,
                    zoom: r.get(5)?,
                    missing: false,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }
    pub fn forget_recent(&self, path: Option<&str>) -> Res<()> {
        match path {
            Some(p) => self
                .c()
                .execute("DELETE FROM recents WHERE path = ?1", [p])?,
            None => self.c().execute("DELETE FROM recents", [])?,
        };
        Ok(())
    }
    pub fn review(&self, id: &str) -> Res<Option<String>> {
        Ok(self
            .c()
            .query_row("SELECT body FROM reviews WHERE id = ?1", [id], |r| r.get(0))
            .optional()?)
    }
    /// An empty body forgets the review.
    pub fn set_review(&self, id: &str, body: &str) -> Res<()> {
        let c = self.c();
        if body.is_empty() {
            c.execute("DELETE FROM reviews WHERE id = ?1", [id])?;
            return Ok(());
        }
        c.execute("INSERT INTO reviews VALUES (?1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET body = ?2, at = ?3", params![id, body, now()])?;
        c.execute("DELETE FROM reviews WHERE id NOT IN (SELECT id FROM reviews ORDER BY at DESC, rowid DESC LIMIT 200)", [])?;
        Ok(())
    }
    pub fn signatures(&self) -> Res<Vec<SavedSignature>> {
        let c = self.c();
        let mut s = c.prepare("SELECT id, art, color, aspect FROM signatures ORDER BY id DESC")?;
        let rows = s
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(id, a, c, aspect)| {
                Some(SavedSignature {
                    id,
                    art: serde_json::from_str(&a).ok()?,
                    color: serde_json::from_str(&c).ok()?,
                    aspect,
                })
            })
            .collect())
    }
    pub fn add_signature(&self, art: &str, color: &str, aspect: f64) -> Res<i64> {
        let c = self.c();
        c.execute(
            "INSERT INTO signatures (art, color, aspect, created) VALUES (?1, ?2, ?3, ?4)",
            params![art, color, aspect, now()],
        )?;
        Ok(c.last_insert_rowid())
    }
    pub fn delete_signature(&self, id: i64) -> Res<()> {
        self.c()
            .execute("DELETE FROM signatures WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recents_keep_position_and_order() {
        let d = Db::memory().unwrap();
        d.touch_recent("a", "a", 3).unwrap();
        d.set_position("a", 2, "fit").unwrap();
        d.touch_recent("a", "a", 4).unwrap();
        let r = d.recents().unwrap();
        assert_eq!(
            (r.len(), r[0].page, r[0].pages, r[0].zoom.as_str()),
            (1, 2, 4, "fit")
        );
        for i in 0..60 {
            d.touch_recent(&format!("f{i}"), "f", 1).unwrap();
        }
        assert_eq!(d.recents().unwrap().len(), 40);
        d.forget_recent(None).unwrap();
        assert!(d.recents().unwrap().is_empty());
    }
    #[test]
    fn an_old_database_gains_reviews_and_keeps_its_data() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.db");
        let c = Connection::open(&p).unwrap();
        c.execute_batch(MIGRATIONS[0]).unwrap();
        c.execute_batch("INSERT INTO settings VALUES ('theme', 'dark'); PRAGMA user_version = 1;")
            .unwrap();
        drop(c);
        let d = Db::open(&p).unwrap();
        d.set_review("x", "{}").unwrap();
        assert_eq!(
            (
                d.get("theme").unwrap().as_deref(),
                d.review("x").unwrap().as_deref()
            ),
            (Some("dark"), Some("{}"))
        );
        d.set_review("x", "").unwrap();
        assert!(d.review("x").unwrap().is_none());
    }
    #[test]
    fn migrations_are_repeatable() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.db");
        Db::open(&p).unwrap().set("theme", "dark").unwrap();
        assert_eq!(
            Db::open(&p).unwrap().get("theme").unwrap().as_deref(),
            Some("dark")
        );
    }
}
