// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! The same names and numbers out of a whole pile of files: look first, let a person decide, then
//! redact every file, prove each one, and write down what was done.
use crate::core::geom::Rect;
use crate::core::redact::Region;
use crate::core::search::{self, Hit, Personal};
use crate::core::{annots, forms, leaks, pdfutil as pu, record, tools};
use crate::engine::files::{free_path, write_checked};
use crate::engine::jobs::{Progress, check, ocr_page};
use crate::engine::render::{self, DocKey, Lane, PageText, Renderer};
use crate::engine::session::{Keep, Sessions, hash};
use crate::error::{AppError, Res};
use crate::platform::Ocr;
use lopdf::{Document, ObjectId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

/// What to look for. `None` as a kind stands for the words typed by the user.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wanted {
    pub words: Vec<String>,
    pub kinds: Vec<Personal>,
    /// Found things that must stay, as the list showed them.
    #[serde(default)]
    pub keep: Vec<Found>,
    pub language: Option<String>,
}

/// One thing to remove, however often it appears.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Found {
    pub kind: Option<Personal>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    #[serde(flatten)]
    pub found: Found,
    pub count: usize,
    /// Which files, by position in the list.
    pub files: Vec<usize>,
    /// The first place it was seen, with the words around it.
    pub around: [String; 3],
    /// Some of it was read from a picture.
    pub picture: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scanned {
    pub source: String,
    pub places: usize,
    pub pages: usize,
    /// Pages with pictures whose words were read by text recognition.
    pub read: Vec<usize>,
    /// Pages with a large picture in which no words could be read.
    pub unread: Vec<usize>,
    pub error: Option<AppError>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Survey {
    pub files: Vec<Scanned>,
    pub groups: Vec<Group>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Done {
    #[serde(flatten)]
    pub scan: Scanned,
    pub output: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Finished {
    pub files: Vec<Done>,
    pub record: Option<String>,
}

enum Spot {
    /// On the page itself.
    Page(Vec<Region>),
    /// A comment, which goes completely.
    Note(ObjectId),
}
struct Place {
    found: Found,
    spot: Spot,
    around: [String; 3],
    picture: bool,
}

const KEYS_FROM: u32 = 0x3F00_0000;
static NEXT: AtomicU32 = AtomicU32::new(0);

/// A file opened for one job, closed again whatever happens.
struct Opened<'a> {
    s: &'a Sessions,
    key: DocKey,
    doc: Document,
    pages: usize,
}
impl Drop for Opened<'_> {
    fn drop(&mut self) {
        self.s.renderer.close(self.key);
    }
}

fn open<'a>(s: &'a Sessions, bytes: &[u8]) -> Res<Opened<'a>> {
    let doc = pu::load_unlocked(bytes)?;
    let key = KEYS_FROM + NEXT.fetch_add(1, Ordering::Relaxed) % 0x00FF_FFFF;
    let pages = s.renderer.open(key, bytes.to_vec(), None)?.pages.len();
    let o = Opened { s, key, doc, pages };
    if pu::pages(&o.doc).len() != pages {
        return Err(AppError::damaged("page count differs between readers"));
    }
    Ok(o)
}

fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Letters that differ, or `most + 1` when it is more than that.
fn distance(a: &[char], b: &[char], most: usize) -> usize {
    if a.len().abs_diff(b.len()) > most {
        return most + 1;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (corner + usize::from(x != y)).min(up + 1).min(row[j] + 1);
            corner = up;
        }
    }
    row[b.len()]
}

/// Words read from a picture, as text with boxes in page space.
fn seen(words: &[tools::Word], page: &Rect, rot: i64) -> PageText {
    let (m, ..) = tools::view_matrix(page, rot);
    let mut t = PageText::default();
    for w in words {
        let n = w.text.chars().count().max(1) as f64;
        for (i, c) in w.text.chars().enumerate() {
            let (x0, x1) = (w.x + w.w * i as f64 / n, w.x + w.w * (i + 1) as f64 / n);
            let b = m.quad(x0, w.y, x1, w.y + w.h).bbox();
            t.text.push(c.to_string());
            t.boxes
                .extend([b.x0 as f32, b.y0 as f32, b.x1 as f32, b.y1 as f32]);
        }
        t.text.push(" ".into());
        t.boxes.extend([0.0; 4]);
    }
    t
}

/// Text recognition mixes up letters, so a longer name also counts when a letter is off.
fn nearly(t: &PageText, page: usize, q: &str) -> Vec<Hit> {
    let want: Vec<Vec<char>> = q
        .split_whitespace()
        .map(|w| plain(w).chars().collect())
        .filter(|w: &Vec<char>| !w.is_empty())
        .collect();
    let mut words = Vec::new();
    let mut at = None;
    for (i, c) in t.text.iter().enumerate() {
        match (c.trim().is_empty(), at) {
            (false, None) => at = Some(i),
            (true, Some(a)) => {
                words.push(a..i);
                at = None;
            }
            _ => {}
        }
    }
    words.extend(at.map(|a| a..t.text.len()));
    if want.is_empty() || words.len() < want.len() {
        return vec![];
    }
    let read: Vec<Vec<char>> = words
        .iter()
        .map(|r| plain(&t.text[r.clone()].concat()).chars().collect())
        .collect();
    (0..=words.len() - want.len())
        .filter(|i| {
            want.iter()
                .zip(&read[*i..])
                .all(|(a, b)| distance(a, b, a.len() / 6) <= a.len() / 6)
        })
        .map(|i| search::hit(t, page, words[i].start..words[i + want.len() - 1].end))
        .collect()
}

fn unique(words: &[String]) -> Vec<String> {
    let mut had = BTreeSet::new();
    words
        .iter()
        .map(|w| w.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|w| !plain(w).is_empty() && had.insert(w.to_lowercase()))
        .collect()
}

fn hits(t: &PageText, page: usize, w: &Wanted, picture: bool) -> Vec<(Found, Hit)> {
    let mut v = Vec::new();
    for q in unique(&w.words) {
        let mut h = search::literal(t, page, &q, false, true);
        if picture {
            let more = nearly(t, page, &q);
            h.extend(
                more.into_iter()
                    .filter(|m| !h.iter().any(|x| x.start < m.end && m.start < x.end))
                    .collect::<Vec<_>>(),
            );
        }
        v.extend(h.into_iter().map(|h| {
            (
                Found {
                    kind: None,
                    text: q.clone(),
                },
                h,
            )
        }));
    }
    v.extend(search::personal(t, page, &w.kinds).into_iter().map(|h| {
        (
            Found {
                kind: h.kind,
                text: h.text.split_whitespace().collect::<Vec<_>>().join(" "),
            },
            h,
        )
    }));
    v
}

/// The same search over a value that has no letters on the page.
fn within(value: &str, w: &Wanted) -> Vec<Found> {
    let t = PageText {
        text: value.chars().map(|c| c.to_string()).collect(),
        boxes: value
            .chars()
            .enumerate()
            .flat_map(|(i, _)| [i as f32, 0.0, i as f32 + 1.0, 1.0])
            .collect(),
    };
    hits(&t, 0, w, false)
        .into_iter()
        .map(|x| x.0)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn stays(f: &Found, w: &Wanted) -> bool {
    w.keep
        .iter()
        .any(|k| k.kind == f.kind && k.text.to_lowercase() == f.text.to_lowercase())
}

/// Several files at a time. Text recognition is most of the work and leaves cores idle.
/// Gives back what was finished, in the order of the files.
fn side_by_side<T: Send>(n: usize, work: &(dyn Fn(usize) -> Option<T> + Sync)) -> Vec<T> {
    let hands = std::thread::available_parallelism()
        .map_or(1, |c| c.get() / 2)
        .clamp(1, 4)
        .min(n.max(1));
    let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(n)));
    std::thread::scope(|sc| {
        for _ in 0..hands {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    if let Some(t) = work(i) {
                        done.lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push((i, t));
                    }
                }
            });
        }
    });
    let mut v = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// What text recognition said about a picture, by the exact pixels and the language. Looking, redacting
/// and proving see the same untouched pages, and only a changed pixel can change the answer.
/// Kept in memory for this run of the program, never written down.
type Heard = BTreeMap<String, Vec<tools::Word>>;
static HEARD: LazyLock<Mutex<Heard>> = LazyLock::new(Mutex::default);

fn recognise(
    ocr: &dyn Ocr,
    pix: &render::Pixels,
    w: f64,
    h: f64,
    lang: Option<&str>,
) -> Res<Vec<tools::Word>> {
    let id = format!("{}x{} {w}x{h} {lang:?} {}", pix.w, pix.h, hash(&pix.bgrx));
    if let Some(v) = HEARD
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&id)
    {
        return Ok(v.clone());
    }
    let words = ocr_page(ocr, pix, w, h, lang)?;
    let mut m = HEARD.lock().unwrap_or_else(PoisonError::into_inner);
    if m.len() >= 2000 {
        m.clear();
    }
    m.insert(id, words.clone());
    Ok(words)
}

/// Read the pictures of one page. Gives nothing when the page has none worth reading.
pub fn read_pictures(
    r: &Renderer,
    key: DocKey,
    ocr: &dyn Ocr,
    n: usize,
    text: &PageText,
    lang: Option<&str>,
) -> Res<Option<(PageText, bool)>> {
    let max = f64::from(ocr.max_side());
    let got = r.run(Lane::Background, move |c| {
        let d = c.doc(key)?;
        let (page, rot) = render::frame(d, n)?;
        let pictures: Vec<Rect> = render::pictures(d, n)?
            .into_iter()
            .filter(|p| p.w() * p.h() > page.w() * page.h() * 0.03)
            .collect();
        if pictures.is_empty() {
            return Ok(None);
        }
        let (w, h) = if rot % 180 == 0 {
            (page.w(), page.h())
        } else {
            (page.h(), page.w())
        };
        let k = (300.0_f64 / 72.0).min(max / w.max(h));
        Ok(Some((
            render::render(d, n, (w * k) as u32, false)?,
            page,
            rot,
            w,
            h,
            pictures,
        )))
    })?;
    let Some((pix, page, rot, w, h, pictures)) = got else {
        return Ok(None);
    };
    if !ocr.available() {
        return Ok(Some((PageText::default(), false)));
    }
    let words = recognise(ocr, &pix, w, h, lang)?;
    let mut t = seen(&words, &page, rot);
    // Keep what lies in a picture and is not also there as real text.
    let real: Vec<Rect> = text
        .boxes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| Rect::new(b[0].into(), b[1].into(), b[2].into(), b[3].into()))
        .filter(|r| r.w() > 0.0)
        .collect();
    let (mut a, mut keep) = (0, PageText::default());
    let mut any = false;
    for word in t.text.split_inclusive(|c| c == " ") {
        let boxes = &t.boxes[a * 4..(a + word.len()) * 4];
        a += word.len();
        let mid = boxes.as_chunks::<4>().0[(word.len() - 1) / 2];
        let (x, y) = (
            f64::from(mid[0] + mid[2]) / 2.0,
            f64::from(mid[1] + mid[3]) / 2.0,
        );
        if pictures.iter().any(|p| p.has_point(x, y)) && !real.iter().any(|r| r.has_point(x, y)) {
            keep.text.extend(word.iter().cloned());
            keep.boxes.extend(boxes);
            any = true;
        }
    }
    t = keep;
    let large = pictures
        .iter()
        .any(|p| p.w() * p.h() > page.w() * page.h() * 0.4);
    Ok(Some((t, any || !large)))
}

/// Every place in a file that holds something wanted.
#[allow(clippy::too_many_arguments)]
fn places(
    o: &Opened,
    ocr: &dyn Ocr,
    w: &Wanted,
    scan: &mut Scanned,
    stop: &AtomicBool,
    tick: &dyn Fn(usize),
) -> Res<Vec<Place>> {
    let mut v = Vec::new();
    let ids = pu::pages(&o.doc);
    scan.pages = o.pages;
    for (n, id) in ids.iter().enumerate() {
        check(stop)?;
        tick(n);
        let key = o.key;
        let text =
            o.s.renderer
                .run(Lane::Background, move |c| render::text(c.doc(key)?, n))?;
        let mut add = |t: &PageText, picture: bool| {
            for (found, h) in hits(t, n, w, picture) {
                // Recognised boxes hug the letters, so give them a little room.
                let grow = if picture { 1.5 } else { 0.0 };
                let regions = h
                    .rects
                    .iter()
                    .map(|r| Region {
                        page: n,
                        rect: r.grow(grow),
                    })
                    .collect();
                v.push(Place {
                    found,
                    spot: Spot::Page(regions),
                    around: [h.before, h.text, h.after],
                    picture,
                });
            }
        };
        add(&text, false);
        if let Some((t, readable)) =
            read_pictures(&o.s.renderer, o.key, ocr, n, &text, w.language.as_deref())?
        {
            if !t.text.is_empty() {
                scan.read.push(n);
                add(&t, true);
            } else if !readable {
                scan.unread.push(n);
            }
        }
        for note in leaks::notes(&o.doc, *id) {
            for found in within(&note.text, w) {
                let around = ["Comment: ".to_owned(), found.text.clone(), String::new()];
                v.push(Place {
                    found,
                    spot: Spot::Note(note.id),
                    around,
                    picture: false,
                });
            }
        }
    }
    for f in forms::list(&o.doc) {
        for found in within(&f.value, w) {
            let regions = f
                .widgets
                .iter()
                .map(|x| Region {
                    page: x.page,
                    rect: x.rect,
                })
                .collect();
            let label = if f.label.is_empty() {
                &f.name
            } else {
                &f.label
            };
            v.push(Place {
                around: [format!("{label}: "), found.text.clone(), String::new()],
                found,
                spot: Spot::Page(regions),
                picture: false,
            });
        }
    }
    Ok(v)
}

fn wanted(w: &Wanted) -> Res<()> {
    if unique(&w.words).is_empty() && w.kinds.is_empty() {
        return Err(AppError::new(
            "many",
            "There is nothing to look for yet.",
            "Type a name, or tick a kind of personal detail.",
        ));
    }
    if w.words.len() > 500 {
        return Err(AppError::new(
            "many",
            "The list has more than 500 lines.",
            "Split it and run it twice.",
        ));
    }
    Ok(())
}

/// What would go, over all files. Nothing is written.
pub fn survey(
    s: &Sessions,
    ocr: &dyn Ocr,
    files: &[PathBuf],
    w: &Wanted,
    stop: &AtomicBool,
    tick: &(dyn Fn(Progress) + Sync),
) -> Res<Survey> {
    wanted(w)?;
    let mut out = Survey::default();
    let mut groups: BTreeMap<(Option<Personal>, String), Group> = BTreeMap::new();
    let finished = AtomicUsize::new(0);
    let looked = side_by_side(files.len(), &|i| {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let f = &files[i];
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut scan = Scanned {
            source: f.display().to_string(),
            ..Default::default()
        };
        let r = (|| {
            let o = open(s, &std::fs::read(f)?)?;
            places(&o, ocr, w, &mut scan, stop, &|n| {
                tick(Progress {
                    done: finished.load(Ordering::Relaxed),
                    total: files.len(),
                    note: format!("{name}, page {}", n + 1),
                })
            })
        })();
        finished.fetch_add(1, Ordering::Relaxed);
        Some((i, scan, r))
    });
    check(stop)?;
    for (i, mut scan, r) in looked {
        match r {
            Ok(v) => {
                scan.places = v.len();
                for p in v {
                    let g = groups
                        .entry((p.found.kind, p.found.text.to_lowercase()))
                        .or_insert_with(|| Group {
                            found: p.found,
                            count: 0,
                            files: vec![],
                            around: p.around,
                            picture: false,
                        });
                    g.count += 1;
                    g.picture |= p.picture;
                    if g.files.last() != Some(&i) {
                        g.files.push(i);
                    }
                }
            }
            Err(e) => scan.error = Some(e),
        }
        out.files.push(scan);
    }
    out.groups = groups.into_values().collect();
    Ok(out)
}

/// A file name without the names that were taken out of the file.
fn clean_stem(stem: &str, w: &Wanted) -> String {
    let mut s = stem.to_owned();
    for q in unique(&w.words).into_iter().filter(|q| {
        !stays(
            &Found {
                kind: None,
                text: q.clone(),
            },
            w,
        )
    }) {
        let p = q
            .split_whitespace()
            .map(regex::escape)
            .collect::<Vec<_>>()
            .join(r"[\s_.,-]*");
        if let Ok(re) = regex::RegexBuilder::new(&p).case_insensitive(true).build() {
            s = re.replace_all(&s, "[removed]").into_owned();
        }
    }
    for f in within(
        &s,
        &Wanted {
            words: vec![],
            ..w.clone()
        },
    )
    .into_iter()
    .filter(|f| !stays(f, w))
    {
        s = s.replace(&f.text, "[removed]");
    }
    s
}

#[allow(clippy::too_many_arguments)]
fn one(
    s: &Sessions,
    ocr: &dyn Ocr,
    f: &Path,
    w: &Wanted,
    claim: &dyn Fn(&str) -> PathBuf,
    scan: &mut Scanned,
    stop: &AtomicBool,
    tick: &dyn Fn(usize),
) -> Res<(PathBuf, record::Entry)> {
    let bytes = std::fs::read(f)?;
    let mut o = open(s, &bytes)?;
    let found: Vec<Place> = places(&o, ocr, w, scan, stop, tick)?
        .into_iter()
        .filter(|p| !stays(&p.found, w))
        .collect();
    scan.places = found.len();
    let mut what: BTreeMap<Option<Personal>, usize> = BTreeMap::new();
    let mut regions = Vec::new();
    let mut notes = BTreeSet::new();
    for p in found {
        *what.entry(p.found.kind).or_default() += 1;
        match p.spot {
            Spot::Page(r) => regions.extend(r),
            Spot::Note(id) => {
                notes.insert(id);
            }
        }
    }
    annots::delete(&mut o.doc, &notes.iter().copied().collect::<Vec<_>>())?;
    check(stop)?;
    let stem = f
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let path = claim(&format!("{} redacted", clean_stem(&stem, w)));
    let mut doc = std::mem::take(&mut o.doc);
    let open_rights = Keep {
        password: None,
        modify: true,
        annotate: true,
        copy: true,
        print: true,
        print_fine: true,
    };
    // Before the file gets its name, search it again from scratch.
    let again = |bytes: &[u8]| -> Res<()> {
        let o = open(s, bytes)?;
        let left = places(&o, ocr, w, &mut Scanned::default(), stop, &|_| {})?;
        match left.iter().find(|p| !stays(&p.found, w)) {
            Some(_) => Err(AppError::new(
                "redact_failed",
                "A second search still found one of the words, so no copy was saved.",
                "Open this file and redact it by hand.",
            )),
            None => Ok(()),
        }
    };
    let r = s.seal(&mut doc, o.key, &regions, &open_rights, &path, again)?;
    let entry = record::Entry {
        original: f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        original_hash: Some(hash(&bytes)),
        copy: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        copy_hash: r.proof.hash,
        pages: r.pages,
        areas: record::per_page(&regions),
        what: what
            .into_iter()
            .map(|(k, n)| (record::kind_name(k).to_owned(), n))
            .collect(),
        comments: notes.len() + r.report.annotations,
        attachments: r.report.attachments,
        scripts: r.report.scripts,
        pictures: r.report.flattened.iter().map(|x| x.page).collect(),
        read: scan.read.clone(),
        unread: scan.unread.clone(),
        searched: true,
    };
    Ok((path, entry))
}

/// Write a redacted copy of every file, then one record of all of it.
#[allow(clippy::too_many_arguments)]
pub fn redact(
    s: &Sessions,
    ocr: &dyn Ocr,
    files: &[PathBuf],
    w: &Wanted,
    out: &Path,
    when: &str,
    stop: &AtomicBool,
    each: &(dyn Fn(Progress, Option<Done>) + Sync),
) -> Res<Finished> {
    wanted(w)?;
    if !out.is_dir() {
        return Err(AppError::new(
            "batch",
            "The output folder does not exist.",
            "Choose another folder.",
        ));
    }
    // Two files of the same name may finish together, so a name is taken as soon as it is chosen.
    let taken = Mutex::new(BTreeSet::new());
    let claim = |stem: &str| {
        let mut t = taken.lock().unwrap_or_else(PoisonError::into_inner);
        let mut p = free_path(out, stem, "pdf");
        for i in 2.. {
            if t.insert(p.to_string_lossy().to_lowercase()) {
                break;
            }
            p = free_path(out, &format!("{stem} ({i})"), "pdf");
        }
        p
    };
    let finished = AtomicUsize::new(0);
    let all = side_by_side(files.len(), &|i| {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let f = &files[i];
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let at = |note: String| Progress {
            done: finished.load(Ordering::Relaxed),
            total: files.len(),
            note,
        };
        each(at(name.clone()), None);
        let mut d = Done {
            scan: Scanned {
                source: f.display().to_string(),
                ..Default::default()
            },
            output: None,
        };
        let entry = match one(s, ocr, f, w, &claim, &mut d.scan, stop, &|n| {
            each(at(format!("{name}, page {}", n + 1)), None)
        }) {
            Ok((path, e)) => {
                d.output = Some(path.display().to_string());
                Some(e)
            }
            Err(e) if e.code == "cancelled" => return None,
            Err(e) => {
                d.scan.error = Some(e);
                None
            }
        };
        finished.fetch_add(1, Ordering::Relaxed);
        each(at(name), Some(d.clone()));
        Some((d, entry))
    });
    let mut end = Finished::default();
    let mut entries = Vec::new();
    for (d, e) in all {
        end.files.push(d);
        entries.extend(e);
    }
    if !entries.is_empty() {
        let path = free_path(out, "Redaction record", "pdf");
        save_record(s, &entries, when, &path)?;
        end.record = Some(path.display().to_string());
    }
    Ok(end)
}

pub fn save_record(s: &Sessions, entries: &[record::Entry], when: &str, path: &Path) -> Res<()> {
    let mut doc = record::build(entries, when)?;
    let n = pu::pages(&doc).len();
    let bytes = pu::save(&mut doc)?;
    let r = s.renderer.clone();
    write_checked(path, &bytes, move |back| {
        r.with_temp(Lane::Normal, back, None, move |d| {
            if d.pages().len() as usize == n {
                Ok(())
            } else {
                Err(AppError::internal("record pages"))
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(words: &[&str], kinds: &[Personal]) -> Wanted {
        Wanted {
            words: words.iter().map(|x| (*x).to_owned()).collect(),
            kinds: kinds.to_vec(),
            ..Default::default()
        }
    }

    #[test]
    fn misread_letters_still_match_long_names_only() {
        let word = |t: &str, x: f64| tools::Word {
            text: t.into(),
            x,
            y: 10.0,
            w: 50.0,
            h: 10.0,
        };
        let t = seen(
            &[
                word("Tenant:", 0.0),
                word("Marta", 60.0),
                word("Qui1lfeather,", 120.0),
                word("Mara", 180.0),
            ],
            &Rect::new(0.0, 0.0, 300.0, 100.0),
            0,
        );
        let h = nearly(&t, 0, "Marta Quillfeather");
        assert_eq!(h.len(), 1);
        assert!(
            h[0].rects[0].x0 >= 59.0 && h[0].rects[0].x1 <= 171.0,
            "{:?}",
            h[0].rects
        );
        assert_eq!(
            nearly(&t, 0, "Marta").len(),
            1,
            "a short name must match exactly"
        );
    }

    #[test]
    fn recognised_words_sit_where_they_are_on_the_page() {
        let ocr = crate::platform::ocr();
        if ocr.languages().unwrap().is_empty() {
            return;
        }
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let r = Renderer::start(here.join("resources/pdfium/pdfium.dll"));
        r.open(
            1,
            std::fs::read(here.join("tests/fixtures/letter.pdf")).unwrap(),
            None,
        )
        .unwrap();
        let (t, _) = read_pictures(&r, 1, &*ocr, 0, &PageText::default(), None)
            .unwrap()
            .unwrap();
        let h = search::literal(&t, 0, "Quillfeather", false, true);
        let b = h[0].rects[0];
        // Drawn at 170 to 700 of 1654 pixels across and 400 of 2339 down.
        assert!(
            b.x0 > 90.0 && b.x1 < 260.0 && b.y1 > 675.0 && b.y0 < 700.0,
            "{b:?}"
        );
    }

    #[test]
    fn names_leave_the_file_name_too() {
        let w = w(&["Marta Quillfeather"], &[Personal::Email]);
        assert_eq!(
            clean_stem("Lease marta_quillfeather 2026", &w),
            "Lease [removed] 2026"
        );
        assert_eq!(
            clean_stem("mail from a.b@example.com", &w),
            "mail from [removed]"
        );
        assert_eq!(clean_stem("Alder Court", &w), "Alder Court");
    }
}
