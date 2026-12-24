// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Graphics and text state while walking a content stream.
use crate::core::content::{Op, num};
use crate::core::font::{Font, FontIssue};
use crate::core::geom::{Matrix, Quad};
use crate::core::pdfutil::{deref, get, get_dict};
use lopdf::{Dictionary, Document, Object};
use std::collections::HashMap;
use std::rc::Rc;

pub type FontRef<'a> = Rc<Result<Font<'a>, FontIssue>>;

#[derive(Clone)]
pub struct Gs<'a> {
    pub ctm: Matrix,
    pub font: Option<FontRef<'a>>,
    pub font_name: Vec<u8>,
    pub size: f64,
    pub tc: f64,
    pub tw: f64,
    pub th: f64,
    pub tl: f64,
    pub rise: f64,
    pub mode: i64,
    pub line_width: f64,
    /// The current fill is a tiling pattern, which could itself contain text.
    pub tiling: bool,
}

pub struct State<'a> {
    pub doc: &'a Document,
    pub res: &'a Dictionary,
    pub g: Gs<'a>,
    stack: Vec<Gs<'a>>,
    pub tm: Matrix,
    pub tlm: Matrix,
    fonts: HashMap<Vec<u8>, FontRef<'a>>,
}

#[derive(Debug, Clone)]
pub enum Elem {
    Glyph {
        code: Vec<u8>,
        text: String,
        quad: Quad,
        w0: f64,
        advance: f64,
    },
    Adjust(f64),
}

impl<'a> State<'a> {
    pub fn new(doc: &'a Document, res: &'a Dictionary, ctm: Matrix) -> Self {
        let g = Gs {
            ctm,
            font: None,
            font_name: vec![],
            size: 0.0,
            tc: 0.0,
            tw: 0.0,
            th: 1.0,
            tl: 0.0,
            rise: 0.0,
            mode: 0,
            line_width: 1.0,
            tiling: false,
        };
        State {
            doc,
            res,
            g,
            stack: vec![],
            tm: Matrix::ID,
            tlm: Matrix::ID,
            fonts: HashMap::new(),
        }
    }

    fn font(&mut self, name: &[u8]) -> Option<FontRef<'a>> {
        if let Some(f) = self.fonts.get(name) {
            return Some(f.clone());
        }
        let d = get_dict(self.doc, get_dict(self.doc, self.res, b"Font")?, name)?;
        let f = Rc::new(Font::load(self.doc, d));
        self.fonts.insert(name.to_vec(), f.clone());
        Some(f)
    }

    fn next_line(&mut self, x: f64, y: f64) {
        self.tlm = Matrix::translate(x, y).then(&self.tlm);
        self.tm = self.tlm;
    }

    /// Update state for everything except painting. `'` and `"` get their line
    /// movement here; the caller then handles the string they show.
    pub fn apply(&mut self, op: &Op) {
        match op.name.as_slice() {
            b"q" if self.stack.len() < 512 => self.stack.push(self.g.clone()),
            b"Q" => {
                if let Some(g) = self.stack.pop() {
                    self.g = g;
                }
            }
            b"cm" => {
                if let Some(m) = op.nums::<6>() {
                    self.g.ctm = Matrix(m).then(&self.g.ctm);
                }
            }
            b"w" => self.g.line_width = op.num(0).unwrap_or(1.0),
            b"BT" => {
                self.tm = Matrix::ID;
                self.tlm = Matrix::ID;
            }
            b"Tf" => {
                if let Some(Object::Name(n)) = op.args.first() {
                    self.g.font = self.font(n);
                    self.g.font_name = n.clone();
                }
                self.g.size = op.num(1).unwrap_or(self.g.size);
            }
            b"Tc" => self.g.tc = op.num(0).unwrap_or(0.0),
            b"Tw" => self.g.tw = op.num(0).unwrap_or(0.0),
            b"Tz" => self.g.th = op.num(0).unwrap_or(100.0) / 100.0,
            b"TL" => self.g.tl = op.num(0).unwrap_or(0.0),
            b"Ts" => self.g.rise = op.num(0).unwrap_or(0.0),
            b"Tr" => self.g.mode = op.num(0).unwrap_or(0.0) as i64,
            b"Td" => {
                if let Some([x, y]) = op.nums() {
                    self.next_line(x, y);
                }
            }
            b"TD" => {
                if let Some([x, y]) = op.nums() {
                    self.g.tl = -y;
                    self.next_line(x, y);
                }
            }
            b"Tm" => {
                if let Some(m) = op.nums::<6>() {
                    self.tlm = Matrix(m);
                    self.tm = self.tlm;
                }
            }
            b"T*" | b"'" => self.next_line(0.0, -self.g.tl),
            b"\"" => {
                self.g.tw = op.num(0).unwrap_or(0.0);
                self.g.tc = op.num(1).unwrap_or(0.0);
                self.next_line(0.0, -self.g.tl);
            }
            b"g" | b"rg" | b"k" | b"cs" | b"sc" => {
                self.g.tiling = false;
            }
            b"scn" => {
                self.g.tiling = false;
                if let Some(Object::Name(n)) = op.args.last() {
                    let p = get_dict(self.doc, self.res, b"Pattern")
                        .and_then(|d| get_dict(self.doc, d, n));
                    let kind = p
                        .and_then(|p| get(self.doc, p, b"PatternType"))
                        .and_then(num);
                    self.g.tiling = kind != Some(2.0);
                }
            }
            b"gs" => {
                let d = op
                    .args
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|n| {
                        get_dict(self.doc, get_dict(self.doc, self.res, b"ExtGState")?, n)
                    });
                if let Some(d) = d {
                    if let Some(w) = get(self.doc, d, b"LW").and_then(num) {
                        self.g.line_width = w;
                    }
                    if let Some(Object::Array(a)) = get(self.doc, d, b"Font")
                        && let [f, s] = a.as_slice()
                        && let Ok(fd) = deref(self.doc, f).as_dict()
                    {
                        self.g.font = Some(Rc::new(Font::load(self.doc, fd)));
                        self.g.size = num(s).unwrap_or(self.g.size);
                    }
                }
            }
            _ => {}
        }
    }

    /// Lay out the string of a text-showing operator and advance the text matrix.
    pub fn show(&mut self, op: &Op) -> Result<Vec<Elem>, FontIssue> {
        let arg = match op.name.as_slice() {
            b"\"" => op.args.get(2),
            _ => op.args.first(),
        };
        let mut out = Vec::new();
        let items: &[Object] = match arg {
            Some(Object::Array(a)) => a,
            Some(o) => std::slice::from_ref(o),
            None => return Ok(out),
        };
        let font = self.g.font.clone().ok_or("text without a font")?;
        let font = font.as_ref().as_ref().map_err(|e| *e)?;
        let g = &self.g;
        for it in items {
            match it {
                Object::String(s, _) => {
                    for code in s.chunks(font.code_len()) {
                        let w0 = font.width(code);
                        let space = if code == [32] { g.tw } else { 0.0 };
                        let advance = w0 * g.size + g.tc + space;
                        let m = Matrix([g.size * g.th, 0.0, 0.0, g.size, 0.0, g.rise])
                            .then(&self.tm)
                            .then(&g.ctm);
                        // Zero-width marks still occupy a sliver, so they can be hit.
                        let quad = m.quad(0.0, font.descent, w0.max(0.05), font.ascent);
                        out.push(Elem::Glyph {
                            code: code.to_vec(),
                            text: font.text(code),
                            quad,
                            w0,
                            advance,
                        });
                        self.tm = Matrix::translate(advance * g.th, 0.0).then(&self.tm);
                    }
                }
                o => {
                    if let Some(n) = num(o) {
                        out.push(Elem::Adjust(n));
                        self.tm =
                            Matrix::translate(-n / 1000.0 * g.size * g.th, 0.0).then(&self.tm);
                    }
                }
            }
        }
        Ok(out)
    }
}

pub fn is_show(op: &Op) -> bool {
    matches!(op.name.as_slice(), b"Tj" | b"TJ" | b"'" | b"\"")
}
