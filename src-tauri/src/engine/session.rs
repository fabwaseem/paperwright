// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Open documents, their undo history, and saving.
use crate::core::{geom::Rect, organize, pdfutil as pu, redact, tools};
use crate::engine::files::write_checked;
use crate::engine::render::{
    self, DocKey, Lane, LinkInfo, Opened, OutlineItem, PageText, Renderer,
};
use crate::error::{AppError, Res};
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

const MAX_UNDO: usize = 80;

/// What an edit changed, stored as the old values.
struct Patch {
    objects: Vec<(ObjectId, Option<Object>)>,
    trailer: Dictionary,
    max_id: u32,
}

struct Step {
    label: String,
    patch: Patch,
    /// The state this step leads back to.
    from: u64,
}

pub struct OpenDoc {
    pub key: DocKey,
    pub path: Option<PathBuf>,
    pub name: String,
    bytes: Arc<Vec<u8>>,
    password: Option<String>,
    doc: Option<Document>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    state: u64,
    saved: u64,
    counter: u64,
    rev: u32,
    opened: Opened,
    stamp: Option<(SystemTime, u64)>,
    signed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocState {
    pub key: DocKey,
    pub rev: u32,
    pub name: String,
    pub path: Option<String>,
    pub dirty: bool,
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub encrypted: bool,
    /// Carries a certificate signature that any change would break.
    pub signed: bool,
    pub size: usize,
    #[serde(flatten)]
    pub opened: Opened,
}

/// Everything the page view needs besides the picture.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    /// Visible box in page space.
    pub bounds: Rect,
    pub rotation: i64,
    pub text: PageText,
    pub links: Vec<LinkInfo>,
}

fn stamp(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn diff(old: Document, new: &Document) -> Patch {
    let mut objects = Vec::new();
    for (id, o) in old.objects {
        if new.objects.get(&id) != Some(&o) {
            objects.push((id, Some(o)));
        }
    }
    Patch {
        objects,
        trailer: old.trailer,
        max_id: old.max_id,
    }
}

impl OpenDoc {
    fn doc(&mut self) -> Res<&mut Document> {
        if self.doc.is_none() {
            let d = pu::load(&self.bytes, self.password.as_deref())?;
            if pu::pages(&d).len() != self.opened.pages.len() {
                return Err(AppError::damaged("page count differs between readers"));
            }
            self.doc = Some(d);
        }
        self.doc
            .as_mut()
            .ok_or_else(|| AppError::internal("document"))
    }

    pub fn state(&self) -> DocState {
        DocState {
            key: self.key,
            rev: self.rev,
            name: self.name.clone(),
            path: self.path.as_ref().map(|p| p.display().to_string()),
            dirty: self.state != self.saved,
            undo: self.undo.last().map(|s| s.label.clone()),
            redo: self.redo.last().map(|s| s.label.clone()),
            encrypted: self.password.is_some(),
            signed: self.signed,
            size: self.bytes.len(),
            opened: self.opened.clone(),
        }
    }

    fn apply(&mut self, p: Patch) -> Res<Patch> {
        let d = self.doc()?;
        let mut back = Vec::with_capacity(p.objects.len());
        for (id, o) in p.objects {
            let was = match o {
                Some(o) => d.objects.insert(id, o),
                None => d.objects.remove(&id),
            };
            back.push((id, was));
        }
        let trailer = std::mem::replace(&mut d.trailer, p.trailer);
        // Keep the higher number so ids are never reused across undo.
        let max_id = d.max_id;
        d.max_id = d.max_id.max(p.max_id);
        Ok(Patch {
            objects: back,
            trailer,
            max_id,
        })
    }
}

pub struct Sessions {
    pub renderer: Renderer,
    docs: Mutex<HashMap<DocKey, Arc<Mutex<OpenDoc>>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while holding the lock leaves the previous state in place, which is still usable.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn plain(doc: &mut Document) -> Res<Vec<u8>> {
    let mut v = Vec::new();
    doc.save_to(&mut v).map_err(AppError::from)?;
    Ok(v)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactResult {
    pub path: String,
    pub pages: usize,
    /// SHA-256 of the file it was made from, unless that had unsaved changes.
    pub original_hash: Option<String>,
    #[serde(flatten)]
    pub report: redact::Report,
    pub proof: Proof,
}

/// What was found when the finished file was opened again.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proof {
    pub areas: usize,
    pub letters_left: usize,
    pub areas_solid: usize,
    pub info_left: usize,
    pub bytes: usize,
    /// SHA-256 of the finished file.
    pub hash: String,
}

impl Sessions {
    pub fn new(renderer: Renderer) -> Self {
        Sessions {
            renderer,
            docs: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, key: DocKey) -> Res<Arc<Mutex<OpenDoc>>> {
        lock(&self.docs).get(&key).cloned().ok_or_else(|| {
            AppError::new(
                "closed",
                "This document is no longer open.",
                "Open the file again.",
            )
        })
    }

    pub fn state(&self, key: DocKey) -> Res<DocState> {
        Ok(lock(&*self.get(key)?).state())
    }

    /// An already open document with this path, so one file never has two editors.
    pub fn find(&self, path: &Path) -> Option<DocState> {
        let all: Vec<_> = lock(&self.docs).values().cloned().collect();
        all.iter()
            .map(|d| lock(d))
            .find(|d| d.path.as_deref() == Some(path))
            .map(|d| d.state())
    }

    pub fn open_file(&self, path: &Path, password: Option<String>) -> Res<DocState> {
        if let Some(s) = self.find(path) {
            return Ok(s);
        }
        let bytes = std::fs::read(path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.add(Some(path.to_owned()), name, bytes, password)
    }

    pub fn add(
        &self,
        path: Option<PathBuf>,
        name: String,
        bytes: Vec<u8>,
        password: Option<String>,
    ) -> Res<DocState> {
        // One count for the whole program, so a number never means two documents.
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let key = NEXT.fetch_add(1, Ordering::Relaxed);
        let opened = self.renderer.open(key, bytes.clone(), password.clone())?;
        let signed = bytes.windows(10).any(|w| w == b"/ByteRange");
        let d = OpenDoc {
            key,
            stamp: path.as_deref().and_then(stamp),
            path,
            name,
            bytes: Arc::new(bytes),
            password,
            doc: None,
            undo: vec![],
            redo: vec![],
            state: 0,
            saved: 0,
            counter: 0,
            rev: 0,
            opened,
            signed,
        };
        let s = d.state();
        lock(&self.docs).insert(key, Arc::new(Mutex::new(d)));
        Ok(s)
    }

    /// Open a document that exists only in memory until it is saved.
    pub fn add_new(&self, name: String, mut doc: Document) -> Res<DocState> {
        let b = pu::save(&mut doc)?;
        let key = self.add(None, name, b, None)?.key;
        let d = self.get(key)?;
        let mut d = lock(&*d);
        // Nothing on disk holds this yet, so no state counts as saved.
        d.saved = u64::MAX;
        Ok(d.state())
    }

    pub fn close(&self, key: DocKey) {
        lock(&self.docs).remove(&key);
        self.renderer.close(key);
    }

    pub fn dirty(&self) -> usize {
        let all: Vec<_> = lock(&self.docs).values().cloned().collect();
        all.iter().filter(|d| lock(d).state().dirty).count()
    }

    pub fn read<T>(&self, key: DocKey, f: impl FnOnce(&Document) -> Res<T>) -> Res<T> {
        let d = self.get(key)?;
        let mut g = lock(&d);
        f(g.doc()?)
    }

    /// Run an edit as one undo step. If anything fails the document is untouched.
    pub fn edit<T>(
        &self,
        key: DocKey,
        label: &str,
        f: impl FnOnce(&mut Document) -> Res<T>,
    ) -> Res<(DocState, T)> {
        let d = self.get(key)?;
        let mut g = lock(&d);
        if !g.opened.can_modify && !g.opened.can_annotate && !g.opened.can_fill {
            return Err(AppError::new(
                "restricted",
                "The author of this PDF does not allow changes.",
                "Open it with the owner password to edit it.",
            ));
        }
        let mut new = g.doc()?.clone();
        let out = f(&mut new)?;
        let bytes = plain(&mut new)?;
        // The view must accept the result before we do.
        let opened = self.renderer.open(key, bytes.clone(), None)?;
        let old = g
            .doc
            .replace(new)
            .ok_or_else(|| AppError::internal("document"))?;
        let added: Vec<ObjectId> = g
            .doc
            .as_ref()
            .map(|n| {
                n.objects
                    .keys()
                    .filter(|k| !old.objects.contains_key(k))
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        let mut patch = match g.doc.as_ref() {
            Some(n) => diff(old, n),
            None => return Err(AppError::internal("document")),
        };
        patch.objects.extend(added.into_iter().map(|k| (k, None)));
        let from = g.state;
        g.counter += 1;
        g.state = g.counter;
        g.undo.push(Step {
            label: label.to_owned(),
            patch,
            from,
        });
        if g.undo.len() > MAX_UNDO {
            g.undo.remove(0);
        }
        g.redo.clear();
        g.after(opened, bytes);
        Ok((g.state(), out))
    }

    pub fn undo(&self, key: DocKey, redo: bool) -> Res<DocState> {
        let d = self.get(key)?;
        let mut g = lock(&d);
        let step = if redo { g.redo.pop() } else { g.undo.pop() };
        let Some(step) = step else {
            return Ok(g.state());
        };
        let back = g.apply(step.patch)?;
        let other = Step {
            label: step.label,
            patch: back,
            from: g.state,
        };
        g.state = step.from;
        if redo {
            g.undo.push(other)
        } else {
            g.redo.push(other)
        }
        let bytes = plain(g.doc()?)?;
        let opened = self.renderer.open(key, bytes.clone(), None)?;
        g.after(opened, bytes);
        Ok(g.state())
    }

    pub fn save(&self, key: DocKey, to: Option<PathBuf>, force: bool) -> Res<DocState> {
        let d = self.get(key)?;
        let mut g = lock(&d);
        let path = to.or_else(|| g.path.clone()).ok_or_else(|| {
            AppError::new(
                "path",
                "Choose where to save this document.",
                "Use Save as.",
            )
        })?;
        let same = g.path.as_deref() == Some(&*path);
        if same && !force && g.stamp.is_some() && stamp(&path).is_some_and(|s| Some(s) != g.stamp) {
            return Err(AppError::new(
                "changed",
                "Another program changed this file after you opened it.",
                "Save a copy under a new name, or overwrite it.",
            ));
        }
        if let Some(other) = self.docs.lock().ok().and_then(|m| {
            m.values()
                .filter(|x| !Arc::ptr_eq(x, &d))
                .filter_map(|x| x.try_lock().ok())
                .find(|x| x.path.as_deref() == Some(&*path))
                .map(|x| x.name.clone())
        }) {
            return Err(AppError::new(
                "open_elsewhere",
                format!("“{other}” is open in another tab."),
                "Close that tab first, or choose another name.",
            ));
        }
        let keep = g.keep();
        let bytes = if g.state == 0 && g.undo.is_empty() && g.redo.is_empty() {
            (*g.bytes).clone()
        } else {
            let mut out = g.doc()?.clone();
            out.prune_objects();
            finish(&mut out, &keep)?
        };
        let pages = g.opened.pages.len();
        self.write(&path, bytes, keep.password, pages)?;
        g.stamp = stamp(&path);
        g.name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        g.path = Some(path);
        g.saved = g.state;
        Ok(g.state())
    }

    /// Validated, atomic write. The file must open and have the right page count.
    pub fn write(
        &self,
        path: &Path,
        bytes: Vec<u8>,
        password: Option<String>,
        pages: usize,
    ) -> Res<()> {
        let r = self.renderer.clone();
        write_checked(path, &bytes, move |back| {
            r.with_temp(Lane::Normal, back, password, move |d| {
                let n = d.pages().len() as usize;
                if n != pages {
                    return Err(AppError::internal(format!(
                        "wrote {n} pages, expected {pages}"
                    )));
                }
                for i in [0, n / 2, n - 1] {
                    render::render(d, i, 64, true)?;
                }
                Ok(())
            })
        })
    }

    pub fn layer(&self, key: DocKey, page: usize) -> Res<Layer> {
        self.renderer.run(Lane::View, move |c| {
            let d = c.doc(key)?;
            let (bounds, rotation) = render::frame(d, page)?;
            Ok(Layer {
                bounds,
                rotation,
                text: render::text(d, page)?,
                links: render::links(d, page)?,
            })
        })
    }

    pub fn outline(&self, key: DocKey) -> Res<Vec<OutlineItem>> {
        self.renderer
            .run(Lane::Normal, move |c| Ok(render::outline(c.doc(key)?)))
    }

    /// The document as it is now, edits included, and what opens it.
    pub fn bytes(&self, key: DocKey) -> Res<(Arc<Vec<u8>>, Option<String>)> {
        let d = self.get(key)?;
        let g = lock(&d);
        Ok((g.bytes.clone(), g.password.clone()))
    }

    /// An editable copy of an open document, detached from its session.
    pub fn snapshot(&self, key: DocKey) -> Res<(Document, Keep, String)> {
        let d = self.get(key)?;
        let mut g = lock(&d);
        let keep = g.keep();
        let name = g.name.clone();
        Ok((g.doc()?.clone(), keep, name))
    }

    /// Redact into a new file, then open that file again and look for leftovers.
    pub fn redact(&self, key: DocKey, regions: &[redact::Region], out: &Path) -> Res<RedactResult> {
        let (mut doc, pw, _) = self.snapshot(key)?;
        if lock(&*self.get(key)?).path.as_deref() == Some(out) {
            return Err(AppError::new(
                "same_file",
                "The redacted copy needs its own name.",
                "Your original stays untouched, so choose another file name.",
            ));
        }
        let original = self.on_disk(key)?.map(|x| hash(&x.0));
        let mut r = self.seal(&mut doc, key, regions, &pw, out, |_| Ok(()))?;
        r.original_hash = original;
        Ok(r)
    }

    /// Take the regions out of `doc`, whose pages PDFium has open as `key`, and write the result once
    /// it has been read back and found clean. `also` gets the finished file for checks of its own.
    pub fn seal(
        &self,
        doc: &mut Document,
        key: DocKey,
        regions: &[redact::Region],
        pw: &Keep,
        out: &Path,
        also: impl FnOnce(&[u8]) -> Res<()>,
    ) -> Res<RedactResult> {
        let rot: Vec<i64> = pu::pages(doc)
            .iter()
            .map(|p| pu::page_rotation(doc, *p))
            .collect();
        let r = self.renderer.clone();
        let raster = |i: usize| -> Res<image::RgbImage> {
            let turn = rot.get(i).copied().unwrap_or(0);
            let img = r.run(Lane::Normal, move |c| {
                let d = c.doc(key)?;
                let w = d
                    .pages()
                    .get(i as i32)
                    .map_err(render::pdf_error)?
                    .width()
                    .value;
                render::render(d, i, (f64::from(w) / 72.0 * 220.0) as u32, false)?.into_rgb()
            })?;
            Ok(match turn {
                90 => image::imageops::rotate270(&img),
                180 => image::imageops::rotate180(&img),
                270 => image::imageops::rotate90(&img),
                _ => img,
            })
        };
        let report = redact::redact(doc, regions, Some(&raster))?;
        let n = pu::pages(doc).len();
        let bytes = finish(doc, pw)?;
        let mut proof = Proof::default();
        let regs = regions.to_vec();
        let r = self.renderer.clone();
        write_checked(out, &bytes, |back| {
            also(&back)?;
            proof = prove(&r, back, pw.password.clone(), regs, n)?;
            if proof.letters_left > 0 || proof.areas_solid != proof.areas || proof.info_left > 0 {
                return Err(AppError::new(
                    "redact_failed",
                    "The check after redaction still found something under a mark, so no file was saved.",
                    "Try a slightly larger mark, or print the page to a new PDF first.",
                ));
            }
            Ok(())
        })?;
        proof.bytes = bytes.len();
        proof.hash = hash(&bytes);
        Ok(RedactResult {
            path: out.display().to_string(),
            pages: n,
            original_hash: None,
            report,
            proof,
        })
    }

    /// Unsaved work as it would be saved right now: a mark of its state, and its bytes, protected as the original is.
    pub fn unsaved(&self, seen: &HashMap<DocKey, u64>) -> Vec<Unsaved> {
        let all: Vec<_> = lock(&self.docs).values().cloned().collect();
        let mut v = Vec::new();
        for d in all {
            // Only a copy is made under the lock, so typing never waits for the disk.
            let (key, state, name, path, copy, keep) = {
                let mut g = lock(&d);
                let sample = g.path.is_none() && g.state == 0 && g.name == "Sample lease.pdf";
                if g.state == g.saved || sample {
                    continue;
                }
                let known = seen.get(&g.key) == Some(&g.state);
                let copy = if known {
                    None
                } else {
                    g.doc().ok().map(|d| d.clone())
                };
                (
                    g.key,
                    g.state,
                    g.name.clone(),
                    g.path.clone(),
                    copy,
                    g.keep(),
                )
            };
            let bytes = copy.and_then(|mut c| finish(&mut c, &keep).ok());
            v.push(Unsaved {
                key,
                state,
                name,
                path,
                bytes,
            });
        }
        v
    }

    /// Open work that was rescued. It counts as unsaved until the user saves it.
    pub fn add_rescued(
        &self,
        path: Option<PathBuf>,
        name: String,
        bytes: Vec<u8>,
        password: Option<String>,
    ) -> Res<DocState> {
        // The untouched sample closes without a question. A changed one that was rescued must not.
        let name = if path.is_none() && name == "Sample lease.pdf" {
            "Sample lease, recovered.pdf".into()
        } else {
            name
        };
        let key = self.add(path, name, bytes, password)?.key;
        let d = self.get(key)?;
        let mut g = lock(&d);
        g.saved = u64::MAX;
        Ok(g.state())
    }

    /// The file as it lies on the disk, or nothing when there are changes that a save would write afresh.
    pub fn on_disk(&self, key: DocKey) -> Res<Option<(Vec<u8>, Option<String>)>> {
        let d = self.get(key)?;
        let (path, pw) = {
            let g = lock(&d);
            if g.state != g.saved {
                return Ok(None);
            }
            (g.path.clone(), g.password.clone())
        };
        Ok(path.and_then(|p| std::fs::read(p).ok()).map(|b| (b, pw)))
    }
}

pub struct Unsaved {
    pub key: DocKey,
    pub state: u64,
    pub name: String,
    pub path: Option<PathBuf>,
    /// Missing when this state was handed out before.
    pub bytes: Option<Vec<u8>>,
}

/// SHA-256, the fingerprint that shows two files are the same.
pub fn hash(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Protection a file came with, put back on whatever is saved from it.
#[derive(Debug, Clone, Default)]
pub struct Keep {
    pub password: Option<String>,
    pub modify: bool,
    pub annotate: bool,
    pub copy: bool,
    pub print: bool,
    pub print_fine: bool,
}

/// Final bytes for disk, protected again the way the original was.
pub fn finish(doc: &mut Document, keep: &Keep) -> Res<Vec<u8>> {
    let pw = keep.password.clone().unwrap_or_default();
    if !pw.is_empty()
        || !(keep.modify && keep.annotate && keep.copy && keep.print && keep.print_fine)
    {
        tools::protect(
            doc,
            &tools::Protect {
                open_password: pw,
                owner_password: String::new(),
                allow_print: keep.print,
                coarse_print: !keep.print_fine,
                allow_copy: keep.copy,
                allow_edit: keep.modify,
                allow_annotate: keep.annotate,
            },
        )?;
    }
    pu::save(doc)
}

/// Read a finished file with both readers and check every redacted area.
pub fn prove(
    r: &Renderer,
    bytes: Vec<u8>,
    password: Option<String>,
    regions: Vec<redact::Region>,
    pages: usize,
) -> Res<Proof> {
    let doc = pu::load(&bytes, password.as_deref())?;
    let mut p = Proof {
        areas: regions.len(),
        letters_left: redact::leftovers(&doc, &regions)?,
        ..Default::default()
    };
    p.info_left = usize::from(doc.trailer.has(b"Info"))
        + doc
            .objects
            .values()
            .filter(|o| {
                pu::as_dict(o).is_some_and(|d| d.has(b"Metadata") || d.has_type(b"EmbeddedFile"))
            })
            .count();
    let boxes: Vec<(Rect, i64)> = pu::pages(&doc)
        .iter()
        .map(|i| (pu::page_box(&doc, *i), pu::page_rotation(&doc, *i)))
        .collect();
    let (letters, solid) = r.with_temp(Lane::Normal, bytes, password, move |d| {
        if d.pages().len() as usize != pages {
            return Err(AppError::internal("page count after redaction"));
        }
        let mut by_page: HashMap<usize, Vec<Rect>> = HashMap::new();
        for g in &regions {
            by_page.entry(g.page).or_default().push(g.rect);
        }
        let (mut letters, mut solid) = (0, 0);
        for (i, rects) in by_page {
            let t = render::text(d, i)?;
            for (c, b) in t.text.iter().zip(t.boxes.as_chunks::<4>().0) {
                let (x, y) = (f64::from(b[0] + b[2]) / 2.0, f64::from(b[1] + b[3]) / 2.0);
                letters += usize::from(
                    !c.trim().is_empty() && rects.iter().any(|r| r.grow(-0.2).has_point(x, y)),
                );
            }
            let (bx, rot) = boxes[i];
            let img = render::render(d, i, 1400, true)?;
            for r in rects {
                solid += usize::from(is_solid(&img, &r, &bx, rot));
            }
        }
        Ok((letters, solid))
    })?;
    p.letters_left += letters;
    p.areas_solid = solid;
    Ok(p)
}

/// Every pixel well inside the area is black.
fn is_solid(img: &render::Pixels, r: &Rect, page: &Rect, rot: i64) -> bool {
    let u = |x: f64, y: f64| render::on_view(page, rot, x, y);
    let (p, q) = (u(r.x0, r.y1), u(r.x1, r.y0));
    let (w, h) = (f64::from(img.w), f64::from(img.h));
    let (x0, x1) = (p.0.min(q.0) * w + 1.5, p.0.max(q.0) * w - 1.5);
    let (y0, y1) = (p.1.min(q.1) * h + 1.5, p.1.max(q.1) * h - 1.5);
    for y in y0.max(0.0).ceil() as usize..(y1.max(0.0) as usize).min(img.h as usize) {
        for x in x0.max(0.0).ceil() as usize..(x1.max(0.0) as usize).min(img.w as usize) {
            let k = (y * img.w as usize + x) * 4;
            if img
                .bgrx
                .get(k..k + 3)
                .is_none_or(|c| c.iter().any(|v| *v > 24))
            {
                return false;
            }
        }
    }
    true
}

impl OpenDoc {
    fn after(&mut self, opened: Opened, bytes: Vec<u8>) {
        // Rights come from the original file, not from the decrypted working copy.
        self.opened.pages = opened.pages;
        self.bytes = Arc::new(bytes);
        self.rev += 1;
    }
    fn keep(&self) -> Keep {
        Keep {
            password: self.password.clone(),
            modify: self.opened.can_modify,
            annotate: self.opened.can_annotate,
            copy: self.opened.can_copy,
            print: self.opened.can_print,
            print_fine: self.opened.can_print_fine,
        }
    }
    pub fn rights(&self) -> (bool, bool, bool) {
        (
            self.opened.can_modify,
            self.opened.can_annotate,
            self.opened.can_fill,
        )
    }
}

/// Split into files inside `dir`. Returns the paths written.
pub fn split_to(
    s: &Sessions,
    doc: &Document,
    parts: &[(String, Vec<usize>)],
    stem: &str,
    dir: &Path,
    keep: &Keep,
    step: &dyn Fn(usize, usize) -> Res<()>,
) -> Res<Vec<PathBuf>> {
    let mut out = Vec::new();
    for (i, (label, pages)) in parts.iter().enumerate() {
        step(i, parts.len())?;
        let mut d = organize::extract(doc, pages)?;
        let b = finish(&mut d, keep)?;
        let p = crate::engine::files::free_path(dir, &format!("{stem} - {label}"), "pdf");
        s.write(&p, b, keep.password.clone(), pages.len())?;
        out.push(p);
    }
    Ok(out)
}
