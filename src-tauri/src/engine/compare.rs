// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! What truly changed between two versions of a document. Words are compared in reading order, so
//! new line breaks, hyphens, page numbers and moved page ends do not count. Numbers, dates and the
//! words that turn a sentence around are pointed out. Pages whose text sits in the same place are
//! also compared as pictures, which finds a swapped photo or signature.
use crate::core::geom::Rect;
use crate::core::{forms, pdfutil as pu};
use crate::engine::jobs::{Progress, check};
use crate::engine::many::read_pictures;
use crate::engine::render::{self, DocKey, Lane, PageText, Renderer};
use crate::error::{AppError, Res};
use crate::platform::Ocr;
use serde::{Deserialize, Serialize};
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

const KEYS_FROM: u32 = 0x3E00_0000;
static NEXT: AtomicU32 = AtomicU32::new(0);
pub fn is_side(key: DocKey) -> bool {
    (KEYS_FROM..KEYS_FROM + 0x0100_0000).contains(&key)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Side {
    pub key: DocKey,
    pub name: String,
    pub pages: Vec<[f32; 2]>,
    /// Fingerprint, to notice a file that changed and to find earlier notes again.
    pub hash: String,
}

/// Open a frozen copy of a document for the comparison.
pub fn open(r: &Renderer, name: String, bytes: Vec<u8>, password: Option<String>) -> Res<Side> {
    let key = KEYS_FROM + NEXT.fetch_add(1, Ordering::Relaxed) % 0x00FF_FFFF;
    let hash = crate::engine::session::hash(&bytes);
    let o = r.open(key, bytes, password)?;
    Ok(Side {
        key,
        name,
        pages: o.pages,
        hash,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Changed,
    Added,
    Removed,
    /// The same words in another place.
    Moved,
    /// Only capitals or punctuation.
    Small,
    /// A line that repeats at the top or bottom of the pages.
    Edge,
    Picture,
    Field,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Matter {
    Money,
    Date,
    Number,
    /// "not", "unless", "only" and the like.
    Limit,
    /// "shall", "must", "may".
    Duty,
}

/// A box on a page as fractions of the page picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub page: usize,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Change {
    pub kind: Kind,
    pub before: String,
    pub after: String,
    /// A few words on either side, for finding it on paper.
    pub lead: String,
    pub tail: String,
    /// Empty where there is nothing to frame. `at` still says where it would be.
    pub old: Vec<Mark>,
    pub new: Vec<Mark>,
    pub at: [(usize, f64); 2],
    pub matters: Vec<Matter>,
    /// Read from a picture, so a misread letter can look like a change.
    pub unsure: bool,
}

/// What the reader decided about a change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    #[default]
    Open,
    Fine,
    Raise,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Reviewed {
    pub change: Change,
    #[serde(default)]
    pub verdict: Verdict,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Comparison {
    pub changes: Vec<Change>,
    /// Places that belong together: page and height in the old one, page and height in the new one.
    pub anchors: Vec<(usize, f64, usize, f64)>,
    /// Pages read from pictures, old and new.
    pub read: [Vec<usize>; 2],
    /// Pages that are pictures and gave no words, old and new.
    pub unread: [Vec<usize>; 2],
    /// Pages of the new version that were not compared as pictures, because their text moved.
    pub unlooked: Vec<usize>,
    /// How many words were compared.
    pub words: [usize; 2],
}

#[derive(Debug, Clone)]
struct Word {
    /// As printed, with quotes, dashes and ligatures made plain.
    shown: String,
    /// What has to match for two words to be the same.
    core: String,
    mark: Mark,
    line: usize,
    /// Spaces follow, or for scripts without spaces, nothing.
    glue: bool,
}

fn simple(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2018}' | '\u{2019}' | '\u{201b}' | '\u{2032}' => "'",
        '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{2033}' => "\"",
        '\u{2010}'..='\u{2015}' | '\u{2212}' => "-",
        '\u{ad}' | '\u{2}' | '\u{200b}'..='\u{200d}' | '\u{feff}' => "",
        '\u{fb00}' => "ff",
        '\u{fb01}' => "fi",
        '\u{fb02}' => "fl",
        '\u{fb03}' => "ffi",
        '\u{fb04}' => "ffl",
        '\u{2026}' => "...",
        '\u{a0}' | '\u{202f}' | '\u{2009}' => " ",
        _ => return None,
    })
}

fn tidy(s: &str) -> String {
    s.chars().fold(String::new(), |mut o, c| {
        match simple(c) {
            Some(x) => o.push_str(x),
            None => o.push(c),
        }
        o
    })
}

fn is_money_sign(c: char) -> bool {
    matches!(
        c,
        '$' | '£' | '€' | '¥' | '₹' | '¢' | '₽' | '₩' | '₺' | '₴' | '₪' | '%' | '§'
    )
}

/// Marks that only decorate: bullets, leaders and rules.
fn is_ornament(c: char) -> bool {
    c.is_ascii_punctuation() || "•·●▪■◦‣…–—-¬|_*".contains(c)
}

/// The part of a word that carries meaning. Inside numbers every sign counts: 1,450 is not 14.50.
fn core(shown: &str) -> String {
    if shown.chars().any(|c| c.is_numeric()) {
        let t = shown.trim_matches(|c: char| !c.is_alphanumeric() && !is_money_sign(c) && c != '-');
        return t.trim_end_matches('-').to_lowercase();
    }
    let s: String = shown
        .chars()
        .filter(|c| c.is_alphanumeric() || is_money_sign(*c))
        .flat_map(char::to_lowercase)
        .collect();
    if s.is_empty() && !shown.chars().all(is_ornament) {
        shown.to_owned()
    } else {
        s
    }
}

fn stands_alone(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xf900..=0xfaff)
}

/// Words of one page in reading order. `line` numbers go on from `first`.
fn words(t: &PageText, page: usize, frame: &(Rect, i64), first: usize) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let mut line = first;
    let mut open = false;
    // A word cut in two by the end of a line goes on in the next one.
    let mut cut = false;
    for (i, c) in t.text.iter().enumerate() {
        if c == "\r" || c == "\n" {
            if open {
                cut = out.last().is_some_and(|w| {
                    w.shown.ends_with('-')
                        && w.shown.chars().filter(|c| c.is_alphabetic()).count() > 1
                });
            }
            if t.text.get(i.wrapping_sub(1)).is_none_or(|p| p != "\r") {
                line += 1;
            }
            open = false;
            continue;
        }
        let shown = tidy(c);
        if c == "\u{2}" || c == "\u{ad}" {
            // The hyphen PDFium found to be a word break.
            if let Some(w) = out.last_mut().filter(|_| open) {
                w.shown.push('-');
            }
            continue;
        }
        if shown.trim().is_empty() {
            open &= shown.is_empty();
            continue;
        }
        let Some(b) = t.boxes.get(i * 4..i * 4 + 4) else {
            continue;
        };
        let (p, q) = (
            render::on_view(&frame.0, frame.1, b[0].into(), b[3].into()),
            render::on_view(&frame.0, frame.1, b[2].into(), b[1].into()),
        );
        let m = Mark {
            page,
            x0: p.0.min(q.0),
            y0: p.1.min(q.1),
            x1: p.0.max(q.0),
            y1: p.1.max(q.1),
        };
        let alone = shown.chars().all(stands_alone);
        if cut && !open {
            cut = false;
            if shown.starts_with(char::is_lowercase)
                && let Some(w) = out.last_mut()
            {
                w.shown.pop();
                w.shown.push_str(&shown);
                open = true;
                continue;
            }
        }
        match out.last_mut().filter(|w| open && !alone && w.glue) {
            Some(w) => {
                w.shown.push_str(&shown);
                if w.line == line {
                    let k = &mut w.mark;
                    (k.x0, k.y0, k.x1, k.y1) = (
                        k.x0.min(m.x0),
                        k.y0.min(m.y0),
                        k.x1.max(m.x1),
                        k.y1.max(m.y1),
                    );
                }
            }
            None => out.push(Word {
                shown,
                core: String::new(),
                mark: m,
                line,
                glue: !alone,
            }),
        }
        open = true;
    }
    for w in &mut out {
        w.core = core(&w.shown);
    }
    out.retain(|w| !w.core.is_empty());
    out
}

struct Text {
    words: Vec<Word>,
    /// Repeated lines at the page edges: how they read, and where the first one is.
    edges: BTreeMap<String, Mark>,
    read: Vec<usize>,
    unread: Vec<usize>,
}

fn join(w: &[Word]) -> String {
    let mut s = String::new();
    for (i, x) in w.iter().enumerate() {
        s.push_str(&x.shown);
        if x.glue && i + 1 < w.len() {
            s.push(' ');
        }
    }
    s
}

fn around(w: &[Word]) -> Mark {
    let mut m = w[0].mark;
    for x in w {
        (m.x0, m.y0, m.x1, m.y1) = (
            m.x0.min(x.mark.x0),
            m.y0.min(x.mark.y0),
            m.x1.max(x.mark.x1),
            m.y1.max(x.mark.y1),
        );
    }
    m
}

/// Take running heads and page numbers out of the text, so they do not break up sentences.
fn split_edges(all: Vec<Word>, pages: usize) -> (Vec<Word>, BTreeMap<String, Mark>) {
    if pages < 2 {
        return (all, BTreeMap::new());
    }
    let mut lines: Vec<Range<usize>> = Vec::new();
    for (i, w) in all.iter().enumerate() {
        match lines.last_mut() {
            Some(l) if all[l.start].line == w.line && all[l.start].mark.page == w.mark.page => {
                l.end = i + 1
            }
            _ => lines.push(i..i + 1),
        }
    }
    let shape = |s: &str| {
        s.chars()
            .map(|c| if c.is_numeric() { '#' } else { c })
            .collect::<String>()
            .replace("##", "#")
            .replace("##", "#")
    };
    let mut by: HashMap<String, Vec<usize>> = HashMap::new();
    for (n, l) in lines.iter().enumerate() {
        let m = around(&all[l.clone()]);
        if m.y1 < 0.1 || m.y0 > 0.9 {
            by.entry(shape(&join(&all[l.clone()]))).or_default().push(n);
        }
    }
    let mut gone = BTreeSet::new();
    let mut edges = BTreeMap::new();
    for (k, v) in by {
        let on: BTreeSet<usize> = v.iter().map(|n| all[lines[*n].start].mark.page).collect();
        if on.len() < 2.max(pages / 3) {
            continue;
        }
        let texts: BTreeSet<String> = v.iter().map(|n| join(&all[lines[*n].clone()])).collect();
        // The same text on every page is compared as it is, a counting number only by its shape.
        let name = if texts.len() == 1 {
            texts.into_iter().next().unwrap_or_default()
        } else {
            k
        };
        edges.insert(name, around(&all[lines[v[0]].clone()]));
        gone.extend(v.iter().flat_map(|n| lines[*n].clone()));
    }
    let body = all
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !gone.contains(i))
        .map(|x| x.1)
        .collect();
    (body, edges)
}

fn read(
    r: &Renderer,
    ocr: &dyn Ocr,
    s: &Side,
    lang: Option<&str>,
    stop: &AtomicBool,
    tick: &dyn Fn(usize),
) -> Res<Text> {
    let mut all = Vec::new();
    let mut seen = Vec::new();
    let mut unread = Vec::new();
    for n in 0..s.pages.len() {
        check(stop)?;
        tick(n);
        let key = s.key;
        let (mut t, frame) = r.run(Lane::Background, move |c| {
            let d = c.doc(key)?;
            Ok((render::text(d, n)?, render::frame(d, n)?))
        })?;
        if t.text
            .iter()
            .filter(|c| c.chars().any(char::is_alphanumeric))
            .count()
            < 12
            && let Some((x, readable)) = read_pictures(r, key, ocr, n, &t, lang)?
        {
            if !x.text.is_empty() {
                t = x;
                seen.push(n);
            } else if !readable {
                unread.push(n);
            }
        }
        let first = all.last().map_or(0, |w: &Word| w.line + 1);
        all.extend(words(&t, n, &frame, first));
    }
    let (words, edges) = split_edges(all, s.pages.len());
    Ok(Text {
        words,
        edges,
        read: seen,
        unread,
    })
}

const LIMITS: &[&str] = &[
    "not",
    "no",
    "never",
    "without",
    "unless",
    "except",
    "only",
    "nor",
    "none",
    "neither",
    "cannot",
    "excluding",
    "including",
    "nicht",
    "kein",
    "keine",
    "ohne",
    "pas",
    "sans",
    "sauf",
    "sin",
    "salvo",
];
const DUTIES: &[&str] = &[
    "shall", "must", "may", "will", "should", "can", "might", "muss", "darf", "soll", "doit",
    "peut", "debe", "puede",
];
/// Numbers written out. "Two months" matters as much as "2 months".
const COUNTS: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "fourteen",
    "fifteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "ninety",
    "hundred",
    "thousand",
    "million",
    "half",
    "third",
    "quarter",
    "double",
    "twice",
    "once",
    "daily",
    "weekly",
    "monthly",
    "quarterly",
    "yearly",
    "annual",
    "annually",
];
const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "sept",
    "oct",
    "nov",
    "dec",
];

fn sorts(w: &[Word]) -> BTreeMap<Matter, BTreeSet<&str>> {
    let mut m: BTreeMap<Matter, BTreeSet<&str>> = BTreeMap::new();
    for (i, x) in w.iter().enumerate() {
        let c = x.core.as_str();
        let digits = c.chars().any(|c| c.is_ascii_digit());
        let month = |k: Option<&Word>| k.is_some_and(|w| MONTHS.contains(&w.core.as_str()));
        let kind = if x.shown.contains("n't") || LIMITS.contains(&c) {
            Matter::Limit
        } else if DUTIES.contains(&c) {
            Matter::Duty
        } else if MONTHS.contains(&c) {
            Matter::Date
        } else if COUNTS.contains(&c) {
            Matter::Number
        } else if !digits {
            continue;
        } else if c.chars().any(|c| is_money_sign(c) && c != '%' && c != '§')
            || w.get(i.wrapping_sub(1)).is_some_and(|p| {
                matches!(
                    p.core.as_str(),
                    "usd" | "eur" | "gbp" | "chf" | "$" | "£" | "€"
                )
            })
        {
            Matter::Money
        } else if month(w.get(i.wrapping_sub(1)))
            || month(w.get(i + 1))
            || (c.matches(['/', '-', '.']).count() == 2
                && c.chars().all(|c| c.is_ascii_digit() || "/-.".contains(c)))
        {
            Matter::Date
        } else {
            Matter::Number
        };
        m.entry(kind).or_default().insert(c);
    }
    m
}

fn matters(a: &[Word], b: &[Word]) -> Vec<Matter> {
    let (x, y) = (sorts(a), sorts(b));
    x.keys()
        .chain(y.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| x.get(k) != y.get(k))
        .copied()
        .collect()
}

/// One box per line of words.
fn marks(w: &[Word]) -> Vec<Mark> {
    let mut v: Vec<(usize, Mark)> = Vec::new();
    for x in w {
        match v.last_mut() {
            Some((l, m)) if *l == x.line && m.page == x.mark.page => {
                (m.x0, m.y0, m.x1, m.y1) = (
                    m.x0.min(x.mark.x0),
                    m.y0.min(x.mark.y0),
                    m.x1.max(x.mark.x1),
                    m.y1.max(x.mark.y1),
                )
            }
            _ => v.push((x.line, x.mark)),
        }
    }
    v.into_iter().map(|x| x.1).collect()
}

fn spot(all: &[Word], at: usize) -> (usize, f64) {
    all.get(at)
        .or_else(|| all.last())
        .map_or((0, 0.0), |w| (w.mark.page, w.mark.y0))
}

type Pair = (Range<usize>, Range<usize>);

struct Both<'a> {
    a: &'a [Word],
    b: &'a [Word],
    x: Vec<u32>,
    y: Vec<u32>,
    until: Instant,
}

impl Both<'_> {
    fn change(&self, kind: Kind, (o, n): &Pair) -> Change {
        let (a, b) = (&self.a[o.clone()], &self.b[n.clone()]);
        // Words around it come from the newer version when it is there.
        let (all, r) = if n.is_empty() && kind != Kind::Added {
            (self.a, o)
        } else {
            (self.b, n)
        };
        Change {
            kind,
            before: join(a),
            after: join(b),
            lead: join(&all[r.start.saturating_sub(7)..r.start]),
            tail: join(&all[r.end..(r.end + 7).min(all.len())]),
            old: marks(a),
            new: marks(b),
            at: [spot(self.a, o.start), spot(self.b, n.start)],
            matters: if matches!(kind, Kind::Moved | Kind::Small) {
                vec![]
            } else {
                matters(a, b)
            },
            unsure: false,
        }
    }

    /// Differences between two stretches, with crumbs of equal words between them swept up.
    fn diff(&self, (o, n): Pair, same: &mut dyn FnMut(usize, usize, usize)) -> Vec<Pair> {
        let mut v: Vec<Pair> = Vec::new();
        for op in capture_diff_slices_deadline(
            Algorithm::Patience,
            &self.x[o.clone()],
            &self.y[n.clone()],
            Some(self.until),
        ) {
            if let DiffOp::Equal {
                old_index,
                new_index,
                len,
            } = op
            {
                same(o.start + old_index, n.start + new_index, len);
                continue;
            }
            let (p, q) = (op.old_range(), op.new_range());
            let (p, q) = (
                p.start + o.start..p.end + o.start,
                q.start + n.start..q.end + n.start,
            );
            if let Some(l) = v.last_mut() {
                let gap = p.start - l.0.end;
                let size = |r: &Pair| r.0.len().max(r.1.len());
                if gap <= 1 || (gap <= 3 && gap < size(l).min(size(&(p.clone(), q.clone())))) {
                    (l.0.end, l.1.end) = (p.end, q.end);
                    continue;
                }
            }
            v.push((p, q));
        }
        v
    }

    /// Split a lopsided replacement: a stretch that also stands elsewhere on the other side is a
    /// clause of its own, and what is left is the real replacement.
    fn part(&self, o: Range<usize>, n: Range<usize>) -> Vec<Pair> {
        let old_longer = o.len() >= n.len();
        let (long, from, other) = if old_longer {
            (o.clone(), &self.x, &self.y)
        } else {
            (n.clone(), &self.y, &self.x)
        };
        let mut best = 0..0;
        // Six words in a row are enough to find the start; the match then grows as far as it goes.
        let mut starts: HashMap<&[u32], usize> = HashMap::new();
        for i in 0..other.len().saturating_sub(MOVED - 1) {
            starts.entry(&other[i..i + MOVED]).or_insert(i);
        }
        let mut i = long.start;
        while i + MOVED <= long.end {
            if let Some(&j) = starts.get(&from[i..i + MOVED]) {
                let len = (0..long.end - i)
                    .take_while(|k| other.get(j + k) == Some(&from[i + k]))
                    .count();
                if len > best.len() {
                    best = i..i + len;
                }
                i += len;
            } else {
                i += 1;
            }
        }
        if best.is_empty() {
            return if o.len().min(n.len()) >= MOVED {
                vec![(o.clone(), n.start..n.start), (o.end..o.end, n)]
            } else {
                vec![(o, n)]
            };
        }
        let (rest_a, rest_b) = (long.start..best.start, best.end..long.end);
        let mut v = Vec::new();
        if old_longer {
            v.push((rest_a, n.clone()));
            v.push((best, n.end..n.end));
            v.push((rest_b, n.end..n.end));
        } else {
            v.push((o.clone(), rest_a));
            v.push((o.end..o.end, best));
            v.push((o.end..o.end, rest_b));
        }
        v.retain(|p| !(p.0.is_empty() && p.1.is_empty()));
        v
    }

    /// Share of words two stretches have in common, in order.
    fn alike(&self, o: &Range<usize>, n: &Range<usize>) -> f64 {
        let same: usize = capture_diff_slices_deadline(
            Algorithm::Myers,
            &self.x[o.clone()],
            &self.y[n.clone()],
            Some(self.until),
        )
        .iter()
        .map(|op| {
            if let DiffOp::Equal { len, .. } = op {
                *len
            } else {
                0
            }
        })
        .sum();
        2.0 * same as f64 / (o.len() + n.len()).max(1) as f64
    }
}

/// Shortest stretch, in words, that can count as moved. Shorter ones match by chance.
const MOVED: usize = 6;

fn compare_words(a: &[Word], b: &[Word]) -> (Vec<Change>, Vec<(usize, usize)>) {
    let mut ids: HashMap<&str, u32> = HashMap::new();
    let (mut x, mut y) = (vec![0; a.len()], vec![0; b.len()]);
    for (w, out) in [(a, &mut x), (b, &mut y)] {
        for (w, o) in w.iter().zip(out.iter_mut()) {
            let n = ids.len() as u32;
            *o = *ids.entry(w.core.as_str()).or_insert(n);
        }
    }
    let t = Both {
        a,
        b,
        x,
        y,
        until: Instant::now() + Duration::from_secs(25),
    };
    let mut pairs = Vec::new();
    let mut found = t.diff((0..a.len(), 0..b.len()), &mut |i, j, n| {
        pairs.extend((0..n).map(|k| (i + k, j + k)))
    });
    // Two stretches that share next to nothing, or differ a lot in length, are one text taken out
    // and another put in. Apart they can still be recognised as a clause that moved.
    found = found
        .into_iter()
        .flat_map(|(o, n)| {
            let (few, lots) = (o.len().min(n.len()), o.len().max(n.len()));
            let apart = few >= MOVED && t.alike(&o, &n) < 0.3;
            if !apart && !(few > 0 && lots >= MOVED * 2 && lots > few * 4) {
                return vec![(o, n)];
            }
            // Cut the longer one where a clause that exists on the other side begins.
            t.part(o, n)
        })
        .collect();
    let mut out: Vec<Change> = Vec::new();
    let mut taken = BTreeSet::new();
    let gone: Vec<usize> = (0..found.len())
        .filter(|i| found[*i].1.is_empty() && found[*i].0.len() >= MOVED)
        .collect();
    let come: Vec<usize> = (0..found.len())
        .filter(|i| found[*i].0.is_empty() && found[*i].1.len() >= MOVED)
        .collect();
    if gone.len() * come.len() <= 40_000 {
        for &g in &gone {
            let o = found[g].0.clone();
            let best = come
                .iter()
                .filter(|c| !taken.contains(*c))
                .map(|c| (*c, found[*c].1.clone()))
                .filter(|(_, n)| n.len().abs_diff(o.len()) * 4 <= o.len().max(n.len()))
                .map(|(c, n)| (c, t.alike(&o, &n)))
                .max_by(|p, q| p.1.total_cmp(&q.1));
            if let Some((c, likeness)) = best
                && likeness >= 0.75
            {
                taken.extend([g, c]);
                let pair = (o, found[c].1.clone());
                out.push(t.change(Kind::Moved, &pair));
                // A moved clause that was also touched must not pass as merely moved.
                for p in t.diff(pair, &mut |_, _, _| {}) {
                    out.push(t.change(kind_of(&p), &p));
                }
            }
        }
    }
    for (i, p) in found.iter().enumerate() {
        if !taken.contains(&i) {
            out.push(t.change(kind_of(p), p));
        }
    }
    let mut small: Vec<Pair> = Vec::new();
    for &(i, j) in &pairs {
        if a[i].shown != b[j].shown {
            match small.last_mut() {
                Some(l) if l.0.end == i && l.1.end == j => (l.0.end, l.1.end) = (i + 1, j + 1),
                _ => small.push((i..i + 1, j..j + 1)),
            }
        }
    }
    out.extend(small.iter().map(|p| t.change(Kind::Small, p)));
    (out, pairs)
}

fn kind_of(p: &Pair) -> Kind {
    if p.0.is_empty() {
        Kind::Added
    } else if p.1.is_empty() {
        Kind::Removed
    } else {
        Kind::Changed
    }
}

/// Areas where two page pictures differ, as fractions, leaving out what is already explained.
fn differing(a: &render::Pixels, b: &render::Pixels, known: &[Mark]) -> Vec<Rect> {
    const CELL: usize = 8;
    if a.w != b.w || a.h.abs_diff(b.h) > 2 {
        return vec![];
    }
    let (w, h) = (a.w as usize, a.h.min(b.h) as usize);
    let (cw, ch) = (w / CELL, h / CELL);
    let mut on = vec![false; cw * ch];
    for cy in 0..ch {
        for cx in 0..cw {
            let mid = ((cx as f64 + 0.5) / cw as f64, (cy as f64 + 0.5) / ch as f64);
            if known.iter().any(|m| {
                mid.0 > m.x0 - 0.02
                    && mid.0 < m.x1 + 0.02
                    && mid.1 > m.y0 - 0.012
                    && mid.1 < m.y1 + 0.012
            }) {
                continue;
            }
            // Averages forgive a shift of a fraction of a pixel. Real changes survive them.
            let mut d = [0i64; 3];
            for y in cy * CELL..(cy + 1) * CELL {
                for x in cx * CELL..(cx + 1) * CELL {
                    let k = (y * w + x) * 4;
                    for (c, d) in d.iter_mut().enumerate() {
                        *d += i64::from(a.bgrx[k + c]) - i64::from(b.bgrx[k + c]);
                    }
                }
            }
            on[cy * cw + cx] = d.iter().any(|d| d.abs() / (CELL * CELL) as i64 > 22);
        }
    }
    let mut out: Vec<Rect> = Vec::new();
    let mut queue = Vec::new();
    for start in 0..on.len() {
        if !std::mem::take(&mut on[start]) {
            continue;
        }
        let (mut r, mut n) = ([cw, ch, 0, 0], 0);
        queue.push(start);
        while let Some(i) = queue.pop() {
            let (x, y) = (i % cw, i / cw);
            n += 1;
            r = [r[0].min(x), r[1].min(y), r[2].max(x + 1), r[3].max(y + 1)];
            // Reach over small gaps, so a signature is one change and not twenty.
            for ny in y.saturating_sub(3)..(y + 4).min(ch) {
                for nx in x.saturating_sub(3)..(x + 4).min(cw) {
                    if std::mem::take(&mut on[ny * cw + nx]) {
                        queue.push(ny * cw + nx);
                    }
                }
            }
        }
        if n >= 3 {
            out.push(Rect::new(
                r[0] as f64 / cw as f64,
                r[1] as f64 / ch as f64,
                r[2] as f64 / cw as f64,
                r[3] as f64 / ch as f64,
            ));
        }
    }
    // Parts of one drawing belong together.
    let mut i = 0;
    while i < out.len() {
        let near = out[i].grow(0.08);
        match (i + 1..out.len()).find(|j| {
            near.x0 < out[*j].x1
                && out[*j].x0 < near.x1
                && near.y0 < out[*j].y1
                && out[*j].y0 < near.y1
        }) {
            Some(j) => {
                let o = out.remove(j);
                out[i] = out[i].union(&o);
                i = 0;
            }
            None => i += 1,
        }
    }
    if out.len() > 12 {
        let all = out.iter().skip(1).fold(out[0], |a, b| a.union(b));
        return vec![all];
    }
    out
}

fn fields(
    a: &lopdf::Document,
    b: &lopdf::Document,
    frames: &dyn Fn(usize, &Rect, bool) -> Option<Mark>,
) -> Vec<Change> {
    let list = |d| {
        forms::list(d)
            .into_iter()
            .map(|f| (f.name.clone(), f))
            .collect::<BTreeMap<_, _>>()
    };
    let (x, y) = (list(a), list(b));
    let mut out = Vec::new();
    for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
        let (p, q) = (x.get(k), y.get(k));
        let value = |f: Option<&forms::Field>| f.map(|f| f.value.clone()).unwrap_or_default();
        if value(p) == value(q) {
            continue;
        }
        let at = |f: Option<&forms::Field>, new: bool| -> Vec<Mark> {
            f.map(|f| {
                f.widgets
                    .iter()
                    .filter_map(|w| frames(w.page, &w.rect, new))
                    .collect()
            })
            .unwrap_or_default()
        };
        let (old, new) = (at(p, false), at(q, true));
        let first =
            |m: &[Mark], n: &[Mark]| m.first().or(n.first()).map_or((0, 0.0), |m| (m.page, m.y0));
        let label = p
            .or(q)
            .map(|f| {
                if f.label.is_empty() {
                    f.name.clone()
                } else {
                    f.label.clone()
                }
            })
            .unwrap_or_default();
        out.push(Change {
            kind: Kind::Field,
            before: value(p),
            after: value(q),
            lead: label,
            tail: String::new(),
            at: [first(&old, &new), first(&new, &old)],
            old,
            new,
            matters: vec![],
            unsure: false,
        });
    }
    out
}

/// Fields of both files. Failing to read them is not a reason to give up on the text.
fn form_changes(a: (&Side, &[u8], Option<&str>), b: (&Side, &[u8], Option<&str>)) -> Vec<Change> {
    let (Ok(x), Ok(y)) = (pu::load(a.1, a.2), pu::load(b.1, b.2)) else {
        return vec![];
    };
    let place = |page: usize, rect: &Rect, new: bool| -> Option<Mark> {
        let d = if new { &y } else { &x };
        let id = *pu::pages(d).get(page)?;
        let (f, rot) = (pu::page_box(d, id), pu::page_rotation(d, id));
        let (p, q) = (
            render::on_view(&f, rot, rect.x0, rect.y1),
            render::on_view(&f, rot, rect.x1, rect.y0),
        );
        Some(Mark {
            page,
            x0: p.0.min(q.0),
            y0: p.1.min(q.1),
            x1: p.0.max(q.0),
            y1: p.1.max(q.1),
        })
    };
    fields(&x, &y, &place)
}

/// One of the two versions, with what is needed to read its form.
pub struct Version<'a> {
    pub side: &'a Side,
    pub bytes: &'a [u8],
    pub password: Option<&'a str>,
}

pub fn compare(
    r: &Renderer,
    ocr: &dyn Ocr,
    old: &Version,
    new: &Version,
    lang: Option<&str>,
    stop: &AtomicBool,
    tick: &dyn Fn(Progress),
) -> Res<Comparison> {
    let (a, b) = (old.side, new.side);
    let total = a.pages.len() + 2 * b.pages.len();
    let say = |done: usize, note: String| {
        if done.is_multiple_of(3) {
            tick(Progress { done, total, note });
        }
    };
    let x = read(r, ocr, a, lang, stop, &|n| {
        say(n, format!("Reading the old version, page {}", n + 1))
    })?;
    let y = read(r, ocr, b, lang, stop, &|n| {
        say(
            a.pages.len() + n,
            format!("Reading the new version, page {}", n + 1),
        )
    })?;
    check(stop)?;
    let (mut changes, pairs) = compare_words(&x.words, &y.words);
    let form = form_changes((a, old.bytes, old.password), (b, new.bytes, new.password));
    let mut out = Comparison {
        words: [x.words.len(), y.words.len()],
        read: [x.read, y.read],
        unread: [x.unread, y.unread],
        ..Default::default()
    };

    // Which page went where, and whether its words kept their places.
    let mut to: BTreeMap<usize, BTreeMap<usize, Vec<f64>>> = BTreeMap::new();
    let mut line = usize::MAX;
    for &(i, j) in &pairs {
        let (p, q) = (&x.words[i], &y.words[j]);
        to.entry(q.mark.page)
            .or_default()
            .entry(p.mark.page)
            .or_default()
            .push(
                (p.mark.x0 - q.mark.x0)
                    .abs()
                    .max((p.mark.y0 - q.mark.y0).abs()),
            );
        if q.line != line {
            line = q.line;
            out.anchors
                .push((p.mark.page, p.mark.y0, q.mark.page, q.mark.y0));
        }
    }
    // Moved text would make the two panes jump back and forth.
    let mut top = ((0, 0.0), (0, 0.0));
    out.anchors.retain(|x| {
        let at = ((x.0, x.1), (x.2, x.3));
        let ok = at.0 >= top.0 && at.1 >= top.1;
        if ok {
            top = at;
        }
        ok
    });

    for n in 0..b.pages.len() {
        check(stop)?;
        say(
            a.pages.len() + b.pages.len() + n,
            format!("Looking at page {}", n + 1),
        );
        let wordless = !y.words.iter().any(|w| w.mark.page == n);
        let twin = match to.get(&n).and_then(|m| m.iter().max_by_key(|x| x.1.len())) {
            Some((p, d)) if d.iter().filter(|x| **x < 0.004).count() * 10 >= d.len() * 9 => {
                Some(*p)
            }
            Some(_) => None,
            None if wordless && n < a.pages.len() && !x.words.iter().any(|w| w.mark.page == n) => {
                Some(n)
            }
            None => None,
        };
        let Some(p) = twin.filter(|p| !out.read[1].contains(&n) && !out.read[0].contains(p)) else {
            out.unlooked.push(n);
            continue;
        };
        let (ka, kb) = (a.key, b.key);
        let (pa, pb) = r.run(Lane::Background, move |c| {
            Ok((
                render::render(c.doc(ka)?, p, 900, true)?,
                render::render(c.doc(kb)?, n, 900, true)?,
            ))
        })?;
        let known: Vec<Mark> = changes
            .iter()
            .chain(&form)
            .flat_map(|c| {
                c.old
                    .iter()
                    .filter(|m| m.page == p)
                    .chain(c.new.iter().filter(|m| m.page == n))
            })
            .chain(x.edges.values().chain(y.edges.values()))
            .copied()
            .collect();
        for f in differing(&pa, &pb, &known) {
            let m = |page| {
                vec![Mark {
                    page,
                    x0: f.x0,
                    y0: f.y0,
                    x1: f.x1,
                    y1: f.y1,
                }]
            };
            changes.push(Change {
                kind: Kind::Picture,
                before: String::new(),
                after: String::new(),
                lead: String::new(),
                tail: String::new(),
                old: m(p),
                new: m(n),
                at: [(p, f.y0), (n, f.y0)],
                matters: vec![],
                unsure: false,
            });
        }
    }
    changes.extend(form);
    let lost: Vec<_> = x
        .edges
        .iter()
        .filter(|e| !y.edges.contains_key(e.0))
        .collect();
    let come: Vec<_> = y
        .edges
        .iter()
        .filter(|e| !x.edges.contains_key(e.0))
        .collect();
    for i in 0..lost.len().max(come.len()) {
        let (p, q) = (lost.get(i), come.get(i));
        // A counting line is shown by its shape, which nobody needs to see.
        let say =
            |e: Option<&(&String, &Mark)>| e.map(|e| e.0.replace('#', "…")).unwrap_or_default();
        let at = |e: Option<&(&String, &Mark)>| e.map(|e| vec![*e.1]).unwrap_or_default();
        let place = |e: Option<&(&String, &Mark)>| e.map_or((0, 0.0), |e| (e.1.page, e.1.y0));
        changes.push(Change {
            kind: Kind::Edge,
            before: say(p),
            after: say(q),
            lead: String::new(),
            tail: String::new(),
            old: at(p),
            new: at(q),
            at: [place(p.or(q)), place(q.or(p))],
            matters: vec![],
            unsure: false,
        });
    }
    for c in &mut changes {
        c.unsure = c.old.iter().any(|m| out.read[0].contains(&m.page))
            || c.new.iter().any(|m| out.read[1].contains(&m.page));
    }
    changes.sort_by(|p, q| {
        p.at[1]
            .0
            .cmp(&q.at[1].0)
            .then(p.at[1].1.total_cmp(&q.at[1].1))
    });
    if changes.len() > 20_000 {
        return Err(AppError::new(
            "compare",
            "These two documents have almost nothing in common.",
            "Check that both are versions of the same document.",
        ));
    }
    out.changes = changes;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text set in lines of `wide` letters, `deep` lines to a page.
    fn set(s: &str, wide: usize, deep: usize) -> Vec<Word> {
        let mut pages: Vec<PageText> = vec![PageText::default()];
        let (mut x, mut row) = (0, 0);
        for w in s.split(' ') {
            if x + w.len() > wide {
                (x, row) = (0, row + 1);
                pages.last_mut().unwrap().text.push("\n".into());
                pages.last_mut().unwrap().boxes.extend([0.0; 4]);
                if row == deep {
                    row = 0;
                    pages.push(PageText::default());
                }
            }
            let p = pages.last_mut().unwrap();
            for c in w.chars().chain([' ']) {
                p.text.push(c.to_string());
                let (a, b) = (x as f32 * 5.0, 700.0 - row as f32 * 14.0);
                p.boxes.extend([a, b, a + 5.0, b + 10.0]);
                x += 1;
            }
        }
        let frame = (Rect::new(0.0, 0.0, 600.0, 800.0), 0);
        let mut v = Vec::new();
        for (i, p) in pages.iter().enumerate() {
            let first = v.last().map_or(0, |w: &Word| w.line + 1);
            v.extend(words(p, i, &frame, first));
        }
        v
    }
    fn run(a: &str, b: &str) -> Vec<Change> {
        compare_words(&set(a, 60, 8), &set(b, 41, 5)).0
    }
    const BASE: &str = "The tenant shall pay the rent of £1,450 each month in advance. The deposit is held by a scheme. Either party may end this agreement with two months of written notice. The landlord keeps the roof and the drains in good repair at all times during the term.";

    #[test]
    fn new_line_breaks_are_not_changes() {
        assert!(run(BASE, BASE).is_empty());
        let t = |s: &str| PageText {
            text: s.chars().map(|c| c.to_string()).collect(),
            boxes: s.chars().flat_map(|_| [1.0, 1.0, 2.0, 2.0]).collect(),
        };
        let f = (Rect::new(0.0, 0.0, 100.0, 100.0), 0);
        let w = words(
            &t("the agree-\r\nment is \u{201c}\u{fb01}nal\u{201d}"),
            0,
            &f,
            0,
        );
        assert_eq!(
            w.iter().map(|w| w.core.as_str()).collect::<Vec<_>>(),
            ["the", "agreement", "is", "final"]
        );
    }

    #[test]
    fn amounts_and_turned_sentences_stand_out() {
        let c = run(
            BASE,
            &BASE
                .replace("£1,450", "£1,540")
                .replace("may end", "may not end")
                .replace("two months", "three months"),
        );
        let got: Vec<_> = c
            .iter()
            .map(|c| {
                (
                    c.kind,
                    c.before.as_str(),
                    c.after.as_str(),
                    c.matters.as_slice(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                (Kind::Changed, "£1,450", "£1,540", &[Matter::Money][..]),
                (Kind::Added, "", "not", &[Matter::Limit][..]),
                (Kind::Changed, "two", "three", &[Matter::Number][..])
            ]
        );
        assert_eq!(core("1,450.00."), "1,450.00");
        assert_ne!(core("1,450"), core("14,50"));
    }

    #[test]
    fn a_moved_clause_is_moved_and_its_edit_is_still_shown() {
        let clause = "Either party may end this agreement with two months of written notice.";
        let moved = format!(
            "{} {}",
            BASE.replace(&format!("{clause} "), ""),
            clause.replace("two", "six")
        );
        let c = run(BASE, &moved);
        assert_eq!(
            c.iter().filter(|c| c.kind == Kind::Moved).count(),
            1,
            "{c:#?}"
        );
        assert!(
            c.iter()
                .any(|c| c.kind == Kind::Changed && c.before == "two" && c.after == "six"),
            "{c:#?}"
        );
        assert_eq!(c.len(), 2, "{c:#?}");
    }

    #[test]
    fn capitals_and_commas_are_small() {
        let c = run("The tenant pays, on time", "The Tenant pays on time");
        assert!(c.iter().all(|c| c.kind == Kind::Small), "{c:?}");
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn unrelated_texts_do_not_hang() {
        let long = |k: usize| {
            (0..60_000)
                .map(|i| format!("w{}", (i * k) % 7919))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let t = Instant::now();
        let _ = compare_words(&set(&long(3), 60, 50), &set(&long(5), 60, 50));
        assert!(t.elapsed() < Duration::from_secs(60));
    }
}
