// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! A plain PDF that says what was redacted, when, and how it was checked. It counts what was
//! removed and never repeats it.
use crate::core::geom::Rect;
use crate::core::pdfutil::rect_obj;
use crate::core::redact::Region;
use crate::core::search::Personal;
use crate::core::textfont::{TextFont, winansi};
use crate::engine::compare::{Kind, Matter, Reviewed, Verdict};
use crate::error::Res;
use lopdf::{Dictionary, Document, Object, Stream};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub original: String,
    /// Missing when the document had changes that were never saved.
    pub original_hash: Option<String>,
    pub copy: String,
    pub copy_hash: String,
    pub pages: usize,
    /// Page, counted from zero, and how many areas on it were blacked out.
    pub areas: Vec<(usize, usize)>,
    /// What was looked for, and how often it was found.
    pub what: Vec<(String, usize)>,
    pub comments: usize,
    pub attachments: usize,
    pub scripts: usize,
    /// Pages replaced by a picture of themselves.
    pub pictures: Vec<usize>,
    /// Pages with pictures that were read by text recognition.
    pub read: Vec<usize>,
    pub unread: Vec<usize>,
    /// The copy was searched again for the same words.
    pub searched: bool,
}

pub fn per_page(regions: &[Region]) -> Vec<(usize, usize)> {
    let mut m: BTreeMap<usize, usize> = BTreeMap::new();
    for r in regions {
        *m.entry(r.page).or_default() += 1;
    }
    m.into_iter().collect()
}

pub fn kind_name(k: Option<Personal>) -> &'static str {
    match k {
        None => "Words from the list",
        Some(Personal::Email) => "Email addresses",
        Some(Personal::Phone) => "Phone numbers",
        Some(Personal::Card) => "Card numbers",
        Some(Personal::Iban) => "Bank accounts (IBAN)",
        Some(Personal::NationalId) => "National ID numbers",
        Some(Personal::Date) => "Dates",
    }
}

const W: f64 = 595.28;
const H: f64 = 841.89;
const LEFT: f64 = 64.0;
const VALUE: f64 = 190.0;
const RIGHT: f64 = W - 64.0;

enum Line {
    Title(String),
    Note(String),
    Head(String),
    Pair(&'static str, String),
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn list(p: &[usize]) -> String {
    p.iter()
        .map(|x| (x + 1).to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn lines(entries: &[Entry], when: &str) -> Vec<Line> {
    let mut v = vec![
        Line::Title("Redaction record".into()),
        Line::Note(format!("Made {} with Paperwright {}. {}", when, env!("CARGO_PKG_VERSION"), if entries.len() == 1 { "1 file.".into() } else { format!("{} files.", entries.len()) })),
        Line::Note("Keep this with your own papers. It names your original files, so do not send it along with the copies. It counts what was removed and does not repeat it.".into()),
    ];
    for e in entries {
        v.push(Line::Head(e.copy.clone()));
        v.push(Line::Pair("Made from", e.original.clone()));
        let total: usize = e.areas.iter().map(|a| a.1).sum();
        v.push(Line::Pair(
            "Blacked out",
            if total == 0 {
                format!("Nothing, on {}", count(e.pages, "page"))
            } else {
                format!(
                    "{} on {} of {}",
                    count(total, "area"),
                    e.areas.len(),
                    count(e.pages, "page")
                )
            },
        ));
        if total > 0 {
            v.push(Line::Pair(
                "By page",
                e.areas
                    .iter()
                    .map(|(p, n)| format!("page {}: {n}", p + 1))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
        if !e.what.is_empty() {
            v.push(Line::Pair(
                "Found",
                e.what
                    .iter()
                    .map(|(k, n)| format!("{k}: {n}"))
                    .collect::<Vec<_>>()
                    .join(", "),
            ));
        }
        let mut also = vec!["file details and history".to_owned()];
        for (n, what) in [
            (e.comments, "comment"),
            (e.attachments, "attachment"),
            (e.scripts, "script"),
        ] {
            if n > 0 {
                also.push(count(n, what));
            }
        }
        v.push(Line::Pair("Also removed", also.join(", ")));
        let mut checks = "The saved copy was opened again and read by two separate PDF readers. No text was left under any blacked out area, and every area was solid black.".to_owned();
        if e.searched {
            checks.push_str(if e.unread.is_empty() {
                " A new search of the copy's text, form fields, comments and pictures found none of the removed words."
            } else {
                " A new search of the copy's text, form fields and comments, and of the pictures that could be read, found none of the removed words."
            });
        }
        v.push(Line::Pair("Checked", checks));
        if !e.pictures.is_empty() {
            v.push(Line::Pair("Now pictures", format!("Page {}. These could not be taken apart safely, so each was replaced by a picture of itself.", list(&e.pictures))));
        }
        if !e.read.is_empty() {
            v.push(Line::Pair("Look yourself", format!("Page {}. Words in pictures were found by text recognition, which can miss some.", list(&e.read))));
        }
        if !e.unread.is_empty() {
            v.push(Line::Pair(
                "Not readable",
                format!(
                    "Page {}. No words could be read in the picture.",
                    list(&e.unread)
                ),
            ));
        }
        v.push(Line::Pair(
            "SHA-256, original",
            e.original_hash
                .clone()
                .unwrap_or_else(|| "Not recorded, because the document had unsaved changes".into()),
        ));
        v.push(Line::Pair("SHA-256, copy", e.copy_hash.clone()));
    }
    v
}

pub fn build(entries: &[Entry], when: &str) -> Res<Document> {
    lay_out(lines(entries, when))
}

/// The list of changes between two versions, to file or to send along.
pub fn changes(
    old: &str,
    new: &str,
    list: &[Reviewed],
    left_out: usize,
    unread: usize,
    when: &str,
) -> Res<Document> {
    let n = |k: Kind| list.iter().filter(|r| r.change.kind == k).count();
    let mut v = vec![
        Line::Title("What changed".into()),
        Line::Note(format!(
            "Made {when} with Paperwright {}.",
            env!("CARGO_PKG_VERSION")
        )),
        Line::Pair("Old version", old.into()),
        Line::Pair("New version", new.into()),
    ];
    let counts: Vec<String> = [
        (Kind::Changed, "changed"),
        (Kind::Added, "added"),
        (Kind::Removed, "removed"),
        (Kind::Moved, "moved"),
        (Kind::Field, "form fields"),
        (Kind::Picture, "pictures or drawings"),
        (Kind::Edge, "page headers or footers"),
        (Kind::Small, "capitals or punctuation"),
    ]
    .into_iter()
    .filter(|(k, _)| n(*k) > 0)
    .map(|(k, s)| format!("{} {s}", n(k)))
    .collect();
    v.push(Line::Pair(
        "Changes",
        if counts.is_empty() {
            "None".into()
        } else {
            counts.join(", ")
        },
    ));
    if left_out > 0 {
        v.push(Line::Pair(
            "Not looked at",
            format!(
                "{} of the new version: compared by words only, because the text moved.",
                count(left_out, "page")
            ),
        ));
    }
    if unread > 0 {
        v.push(Line::Pair(
            "Not readable",
            format!(
                "{}, old and new together: a picture whose words could not be read. Compare them yourself.",
                count(unread, "page")
            ),
        ));
    }
    let raised = list.iter().filter(|r| r.verdict == Verdict::Raise).count();
    let fine = list.iter().filter(|r| r.verdict == Verdict::Fine).count();
    if raised + fine > 0 {
        v.push(Line::Pair(
            "Reviewed",
            format!(
                "{raised} to raise, {fine} fine, {} not decided",
                list.len() - raised - fine
            ),
        ));
    }
    // What needs an answer comes first.
    let mut order: Vec<&Reviewed> = list.iter().collect();
    order.sort_by_key(|r| r.verdict != Verdict::Raise);
    for (i, r) in order.into_iter().enumerate() {
        let c = &r.change;
        let what = match c.kind {
            Kind::Changed => "Changed",
            Kind::Added => "Added",
            Kind::Removed => "Removed",
            Kind::Moved => "Moved",
            Kind::Small => "Capitals or punctuation",
            Kind::Edge => "Page header or footer",
            Kind::Picture => "Picture or drawing",
            Kind::Field => "Form field",
        };
        let has = |m: Matter| c.matters.contains(&m);
        let why: Vec<&str> = [
            (Matter::Money, "amount"),
            (Matter::Date, "date"),
            (Matter::Number, "number"),
            (Matter::Limit, "limiting word"),
            (Matter::Duty, "duty"),
        ]
        .into_iter()
        .filter(|x| has(x.0))
        .map(|x| x.1)
        .collect();
        let why = if why.is_empty() {
            String::new()
        } else {
            format!(" ({})", why.join(", "))
        };
        let page = match c.kind {
            Kind::Added => format!("page {} of the new version", c.at[1].0 + 1),
            Kind::Removed => format!("page {} of the old version", c.at[0].0 + 1),
            _ if c.at[0].0 == c.at[1].0 => format!("page {}", c.at[0].0 + 1),
            _ => format!("page {}, now page {}", c.at[0].0 + 1, c.at[1].0 + 1),
        };
        let mark = match r.verdict {
            Verdict::Raise => "To raise: ",
            Verdict::Fine | Verdict::Open => "",
        };
        v.push(Line::Head(format!("{}. {mark}{what}{why}, {page}", i + 1)));
        if !r.note.trim().is_empty() {
            v.push(Line::Pair("Note", r.note.trim().to_owned()));
        }
        if c.kind == Kind::Field && !c.lead.is_empty() {
            v.push(Line::Pair("Field", c.lead.clone()));
        }
        let empty = |s: &str| {
            if s.is_empty() {
                "(empty)".to_owned()
            } else {
                s.to_owned()
            }
        };
        match c.kind {
            Kind::Moved => v.push(Line::Pair("Text", c.after.clone())),
            Kind::Picture => {}
            _ => {
                if !c.before.is_empty() || c.kind == Kind::Field {
                    v.push(Line::Pair("Before", empty(&c.before)));
                }
                if !c.after.is_empty() || c.kind == Kind::Field {
                    v.push(Line::Pair("After", empty(&c.after)));
                }
            }
        }
        if !matches!(c.kind, Kind::Field | Kind::Picture | Kind::Edge)
            && !(c.lead.is_empty() && c.tail.is_empty())
        {
            v.push(Line::Pair(
                "Around it",
                format!("… {} [ ] {} …", c.lead, c.tail),
            ));
        }
        if c.unsure {
            v.push(Line::Pair(
                "Caution",
                "Read from a picture. Compare it with the page, because letters can be misread."
                    .into(),
            ));
        }
    }
    lay_out(v)
}

fn lay_out(mut v: Vec<Line>) -> Res<Document> {
    let mut doc = Document::with_version("1.7");
    let gather = |v: &[Line]| -> String {
        v.iter()
            .map(|l| match l {
                Line::Title(s) | Line::Note(s) | Line::Head(s) => s.clone(),
                Line::Pair(a, b) => format!("{a}{b}"),
            })
            .collect::<String>()
            + "0123456789 Page of"
    };
    // A file name in a script our font lacks must not stop the record.
    if TextFont::add(&mut Document::with_version("1.7"), &gather(&v), false).is_err() {
        let safe = |s: &mut String| {
            *s = s
                .chars()
                .map(|c| if winansi(c).is_some() { c } else { '?' })
                .collect()
        };
        v.iter_mut().for_each(|l| match l {
            Line::Title(s) | Line::Note(s) | Line::Head(s) | Line::Pair(_, s) => safe(s),
        });
    }
    let all = gather(&v);
    let (text, bold) = (
        TextFont::add(&mut doc, &all, false)?,
        TextFont::add(&mut doc, &all, true)?,
    );
    let mut sheets: Vec<String> = vec![String::new()];
    let mut y = H - 80.0;
    let put = |page: &mut String,
               f: &TextFont,
               b: bool,
               size: f64,
               grey: f64,
               x: f64,
               y: f64,
               s: &str| {
        let hex: String = f.encode(s).iter().map(|b| format!("{b:02X}")).collect();
        page.push_str(&format!(
            "BT {grey} g /{} {size} Tf 1 0 0 1 {x:.2} {y:.2} Tm <{hex}> Tj ET\n",
            if b { "B" } else { "R" }
        ));
    };
    for l in &v {
        let (f, b, size, step, x, s, before) = match l {
            Line::Title(s) => (&bold, true, 20.0, 26.0, LEFT, s, 0.0),
            Line::Note(s) => (&text, false, 10.0, 14.0, LEFT, s, 2.0),
            Line::Head(s) => (&bold, true, 12.0, 16.0, LEFT, s, 26.0),
            Line::Pair(_, s) => (&text, false, 9.5, 13.0, VALUE, s, 3.0),
        };
        let rows = f.wrap(s, size, RIGHT - x);
        y -= before;
        // A heading takes its first few facts along to the next page.
        let need = step * rows.len().min(4) as f64
            + if matches!(l, Line::Head(_)) {
                60.0
            } else {
                0.0
            };
        if y - need < 64.0 {
            sheets.push(String::new());
            y = H - 80.0;
        }
        for (i, row) in rows.iter().enumerate() {
            if y < 64.0 {
                sheets.push(String::new());
                y = H - 80.0;
            }
            let Some(page) = sheets.last_mut() else { break };
            if i == 0 {
                match l {
                    Line::Head(_) => page.push_str(&format!(
                        "0.72 G 0.6 w {LEFT} {:.2} m {RIGHT:.2} {:.2} l S\n",
                        y + 18.0,
                        y + 18.0
                    )),
                    Line::Pair(k, _) => put(page, &text, false, size, 0.35, LEFT, y, k),
                    _ => {}
                }
            }
            put(page, f, b, size, 0.08, x, y, row);
            y -= step;
        }
    }
    let root = doc.new_object_id();
    let count = sheets.len();
    let mut kids = Vec::new();
    for (i, mut s) in sheets.into_iter().enumerate() {
        let foot = format!("Page {} of {count}", i + 1);
        put(
            &mut s,
            &text,
            false,
            9.0,
            0.35,
            RIGHT - text.width(&foot) * 9.0,
            40.0,
            &foot,
        );
        let c = doc.add_object(Stream::new(Dictionary::new(), s.into_bytes()));
        let mut fonts = Dictionary::new();
        fonts.set("R", Object::Reference(text.id));
        fonts.set("B", Object::Reference(bold.id));
        let mut res = Dictionary::new();
        res.set("Font", Object::Dictionary(fonts));
        let mut p = Dictionary::new();
        p.set("Type", Object::Name(b"Page".to_vec()));
        p.set("Parent", Object::Reference(root));
        p.set("MediaBox", rect_obj(&Rect::new(0.0, 0.0, W, H)));
        p.set("Resources", Object::Dictionary(res));
        p.set("Contents", Object::Reference(c));
        kids.push(Object::Reference(doc.add_object(p)));
    }
    let mut r = Dictionary::new();
    r.set("Type", Object::Name(b"Pages".to_vec()));
    r.set("Count", count as i64);
    r.set("Kids", Object::Array(kids));
    doc.set_object(root, r);
    let mut c = Dictionary::new();
    c.set("Type", Object::Name(b"Catalog".to_vec()));
    c.set("Pages", Object::Reference(root));
    let c = doc.add_object(c);
    doc.trailer.set("Root", Object::Reference(c));
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_records_flow_over_pages_and_odd_names_do_not_stop_them() {
        let e = Entry {
            original: "契約 Łukasz.pdf".into(),
            copy: "copy redacted.pdf".into(),
            copy_hash: "ab".repeat(32),
            pages: 3,
            areas: vec![(0, 2), (2, 1)],
            searched: true,
            ..Default::default()
        };
        let d = build(&vec![e; 9], "today").unwrap();
        let p = crate::core::pdfutil::pages(&d);
        assert!(p.len() > 1);
        let t = crate::core::redact::raw_text(&d, p[0]);
        assert!(
            t.contains("3 areas on 2 of 3 pages") && t.contains("page 1: 2, page 3: 1"),
            "{t}"
        );
    }
}
