// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Content-stream lexer. Keeps each operation's byte span so anything we do not
//! touch is copied through unchanged.
use lopdf::{Dictionary, Object, StringFormat};

#[derive(Debug, Clone)]
pub struct Op {
    pub name: Vec<u8>,
    pub args: Vec<Object>,
    pub start: usize,
    pub end: usize,
}

impl Op {
    pub fn num(&self, i: usize) -> Option<f64> {
        self.args.get(i).and_then(num)
    }
    pub fn nums<const N: usize>(&self) -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for (i, o) in out.iter_mut().enumerate() {
            *o = self.num(i)?;
        }
        Some(out)
    }
}

pub fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r),
        _ => None,
    }
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}

enum Tok {
    Obj(Object),
    Word(Vec<u8>),
    Close(u8),
}

fn is_ws(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

impl Lexer<'_> {
    fn peek(&self, o: usize) -> u8 {
        self.b.get(self.i + o).copied().unwrap_or(0)
    }
    fn skip(&mut self) {
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if is_ws(c) {
                self.i += 1;
            } else if c == b'%' {
                while self.i < self.b.len() && !matches!(self.b[self.i], 10 | 13) {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }
    fn next(&mut self, depth: u32) -> Option<Tok> {
        self.skip();
        if self.i >= self.b.len() {
            return None;
        }
        let c = self.b[self.i];
        Some(match c {
            b'/' => Tok::Obj(Object::Name(self.name())),
            b'(' => Tok::Obj(Object::String(self.literal(), StringFormat::Literal)),
            b'<' if self.peek(1) == b'<' => {
                self.i += 2;
                Tok::Obj(Object::Dictionary(self.dict(depth + 1)))
            }
            b'<' => Tok::Obj(Object::String(self.hex(), StringFormat::Hexadecimal)),
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                if depth < 40 {
                    while let Some(t) = self.next(depth + 1) {
                        match t {
                            Tok::Obj(o) => v.push(o),
                            Tok::Close(b']') => break,
                            _ => {}
                        }
                    }
                }
                Tok::Obj(Object::Array(v))
            }
            b'>' if self.peek(1) == b'>' => {
                self.i += 2;
                Tok::Close(b'>')
            }
            b']' | b')' | b'>' | b'{' | b'}' => {
                self.i += 1;
                Tok::Close(c)
            }
            _ => {
                let s = self.i;
                while self.i < self.b.len() && !is_ws(self.b[self.i]) && !is_delim(self.b[self.i]) {
                    self.i += 1;
                }
                let w = &self.b[s..self.i];
                match w {
                    b"true" => Tok::Obj(Object::Boolean(true)),
                    b"false" => Tok::Obj(Object::Boolean(false)),
                    b"null" => Tok::Obj(Object::Null),
                    _ if matches!(c, b'0'..=b'9' | b'+' | b'-' | b'.') => Tok::Obj(number(w)),
                    _ => Tok::Word(w.to_vec()),
                }
            }
        })
    }
    fn name(&mut self) -> Vec<u8> {
        self.i += 1;
        let mut out = Vec::new();
        while self.i < self.b.len() && !is_ws(self.b[self.i]) && !is_delim(self.b[self.i]) {
            let c = self.b[self.i];
            if c == b'#'
                && let (Some(h), Some(l)) = (hexv(self.peek(1)), hexv(self.peek(2)))
            {
                out.push(h << 4 | l);
                self.i += 3;
                continue;
            }
            out.push(c);
            self.i += 1;
        }
        out
    }
    fn literal(&mut self) -> Vec<u8> {
        self.i += 1;
        let mut depth = 1;
        let mut out = Vec::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c)
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c)
                }
                b'\r' => {
                    if self.peek(0) == b'\n' {
                        self.i += 1;
                    }
                    out.push(b'\n')
                }
                b'\\' => {
                    let e = self.peek(0);
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\n' => {}
                        b'\r' => {
                            if self.peek(0) == b'\n' {
                                self.i += 1;
                            }
                        }
                        b'0'..=b'7' => {
                            let mut v = u32::from(e - b'0');
                            for _ in 0..2 {
                                let d = self.peek(0);
                                if self.i < self.b.len() && (b'0'..=b'7').contains(&d) {
                                    v = v * 8 + u32::from(d - b'0');
                                    self.i += 1;
                                } else {
                                    break;
                                }
                            }
                            out.push(v as u8)
                        }
                        _ => out.push(e),
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }
    fn hex(&mut self) -> Vec<u8> {
        self.i += 1;
        let mut out = Vec::new();
        let mut hi = None;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            if c == b'>' {
                break;
            }
            if let Some(v) = hexv(c) {
                match hi.take() {
                    Some(h) => out.push(h << 4 | v),
                    None => hi = Some(v),
                }
            }
        }
        if let Some(h) = hi {
            out.push(h << 4);
        }
        out
    }
    fn dict(&mut self, depth: u32) -> Dictionary {
        let mut d = Dictionary::new();
        let mut key: Option<Vec<u8>> = None;
        if depth > 40 {
            return d;
        }
        while let Some(t) = self.next(depth) {
            match t {
                Tok::Obj(Object::Name(n)) if key.is_none() => key = Some(n),
                Tok::Obj(o) => {
                    if let Some(k) = key.take() {
                        d.set(k, o);
                    }
                }
                Tok::Close(b'>') => break,
                _ => {}
            }
        }
        d
    }
}

fn hexv(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|v| v as u8)
}

fn number(w: &[u8]) -> Object {
    let s = std::str::from_utf8(w).unwrap_or("0");
    if let Ok(i) = s.parse::<i64>() {
        return Object::Integer(i);
    }
    if let Ok(f) = s.parse::<f64>()
        && f.is_finite()
        && !s.contains(['e', 'E'])
    {
        return Object::Real(f);
    }
    // Malformed numbers such as "--5" or "1.2-3": read the leading part, as other viewers do.
    let mut t = String::new();
    for ch in s.trim_start_matches('-').chars() {
        if ch.is_ascii_digit() || (ch == '.' && !t.contains('.')) {
            t.push(ch);
        } else {
            break;
        }
    }
    let v = t.parse::<f64>().unwrap_or(0.0);
    Object::Real(if s.starts_with('-') { -v } else { v })
}

/// Split a content stream into operations. An inline image becomes one `BI`
/// operation whose only argument is its dictionary and whose span reaches `EI`.
pub fn parse(b: &[u8]) -> Vec<Op> {
    let mut lx = Lexer { b, i: 0 };
    let mut ops = Vec::new();
    let mut args = Vec::new();
    let mut start: Option<usize> = None;
    loop {
        lx.skip();
        let at = lx.i;
        let Some(t) = lx.next(0) else { break };
        match t {
            Tok::Obj(o) => {
                start.get_or_insert(at);
                args.push(o);
            }
            Tok::Word(w) if w == b"BI" => {
                let s = start.take().unwrap_or(at);
                args.clear();
                let mut d = Dictionary::new();
                let mut key: Option<Vec<u8>> = None;
                while let Some(t) = lx.next(0) {
                    match t {
                        Tok::Obj(Object::Name(n)) if key.is_none() => key = Some(n),
                        Tok::Obj(o) => {
                            if let Some(k) = key.take() {
                                d.set(k, o);
                            }
                        }
                        Tok::Word(w) if w == b"ID" => break,
                        _ => {}
                    }
                }
                lx.i = end_of_inline_image(b, lx.i + 1);
                ops.push(Op {
                    name: b"BI".to_vec(),
                    args: vec![Object::Dictionary(d)],
                    start: s,
                    end: lx.i,
                });
            }
            Tok::Word(w) => {
                ops.push(Op {
                    name: w,
                    args: std::mem::take(&mut args),
                    start: start.take().unwrap_or(at),
                    end: lx.i,
                });
            }
            Tok::Close(_) => {}
        }
    }
    ops
}

fn end_of_inline_image(b: &[u8], from: usize) -> usize {
    let mut i = from;
    while i + 1 < b.len() {
        if b[i] == b'E'
            && b[i + 1] == b'I'
            && (i == 0 || is_ws(b[i - 1]))
            && b.get(i + 2).is_none_or(|c| is_ws(*c))
        {
            // Binary data can contain "EI" by chance: what follows must look like content.
            let tail = &b[(i + 2).min(b.len())..(i + 12).min(b.len())];
            if tail.iter().all(|c| (32..127).contains(c) || is_ws(*c)) {
                return i + 2;
            }
        }
        i += 1;
    }
    b.len()
}

pub fn write_num(out: &mut Vec<u8>, v: f64) {
    let v = if v.is_finite() { v } else { 0.0 };
    if (v - v.round()).abs() < 1e-7 && v.abs() < 1e15 {
        out.extend(format!("{}", v.round() as i64).bytes());
    } else {
        let s = format!("{v:.5}");
        out.extend(s.trim_end_matches('0').trim_end_matches('.').bytes());
    }
}

pub fn write_hex(out: &mut Vec<u8>, s: &[u8]) {
    out.push(b'<');
    for b in s {
        out.extend(format!("{b:02X}").bytes());
    }
    out.push(b'>');
}

pub fn write_name(out: &mut Vec<u8>, n: &[u8]) {
    out.push(b'/');
    for &c in n {
        if is_ws(c) || is_delim(c) || c == b'#' || !(33..127).contains(&c) {
            out.extend(format!("#{c:02X}").bytes());
        } else {
            out.push(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_and_strings() {
        let src = b"q 1 0 0 1 5 -.5 cm (a\\(b\\051\\n) Tj [<414> 12 (x)] TJ /N#20a gs Q";
        let ops = parse(src);
        let names: Vec<_> = ops
            .iter()
            .map(|o| String::from_utf8_lossy(&o.name).to_string())
            .collect();
        assert_eq!(names, ["q", "cm", "Tj", "TJ", "gs", "Q"]);
        assert_eq!(ops[1].num(5), Some(-0.5));
        assert_eq!(ops[2].args[0].as_str().unwrap(), b"a(b)\n");
        assert_eq!(&src[ops[2].start..ops[2].end], b"(a\\(b\\051\\n) Tj");
        assert_eq!(ops[4].args[0].as_name().unwrap(), b"N a");
    }
    #[test]
    fn inline_image_is_one_op() {
        let ops = parse(b"q BI /W 2 /H 2 /BPC 8 /CS /G ID \x01EI\xff\x02 EI Q");
        assert_eq!(ops.len(), 3);
        assert_eq!(
            ops[1].args[0].as_dict().unwrap().get(b"W").unwrap(),
            &Object::Integer(2)
        );
    }
    #[test]
    fn never_panics_on_junk() {
        for s in [
            &b"((("[..],
            b"<<<<",
            b"[[[[",
            b"BI ID",
            b"BI",
            b"\\",
            b"<4",
            b"--5 1.2-3 m",
            b"/#4",
            b"(\\",
        ] {
            parse(s);
        }
    }
}
