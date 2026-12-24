// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
//! Finding words and personal data in extracted page text.
use crate::core::geom::Rect;
use crate::engine::render::PageText;
use crate::error::{AppError, Res};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub page: usize,
    /// Character positions in the page's text.
    pub start: usize,
    pub end: usize,
    pub rects: Vec<Rect>,
    pub before: String,
    pub text: String,
    pub after: String,
    /// Which pattern matched, when looking for personal details.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Personal>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Personal {
    Email,
    Phone,
    Card,
    Iban,
    NationalId,
    Date,
}

/// Text as one string plus the character index each byte came from.
struct Flat {
    s: String,
    at: Vec<usize>,
}

fn flat(t: &PageText, fold: bool) -> Flat {
    let mut f = Flat {
        s: String::new(),
        at: vec![],
    };
    for (i, c) in t.text.iter().enumerate() {
        let c: String = if fold {
            c.chars().flat_map(char::to_lowercase).collect()
        } else {
            c.clone()
        };
        // Line ends count as spaces so a phrase can run over two lines.
        let c = if c == "\r" || c == "\n" {
            " ".to_owned()
        } else {
            c
        };
        if c == " " && f.s.ends_with(' ') {
            continue;
        }
        f.at.extend(std::iter::repeat_n(i, c.len()));
        f.s.push_str(&c);
    }
    f
}

/// One rectangle per line of the range.
pub fn rects(t: &PageText, r: Range<usize>) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for i in r {
        let Some(b) = t.boxes.get(i * 4..i * 4 + 4) else {
            continue;
        };
        let b = Rect::new(
            f64::from(b[0]),
            f64::from(b[1]),
            f64::from(b[2]),
            f64::from(b[3]),
        );
        if b.w() <= 0.0 && b.h() <= 0.0 || t.text[i] == "\r" || t.text[i] == "\n" {
            continue;
        }
        if let Some(l) = out.last_mut() {
            let same =
                (l.y0.max(b.y0) - l.y1.min(b.y1)) < -0.4 * l.h().min(b.h()) && b.x0 > l.x0 - 1.0;
            let same_v = (l.x0.max(b.x0) - l.x1.min(b.x1)) < -0.4 * l.w().min(b.w())
                && b.h() > 0.0
                && l.h() > l.w();
            if same || same_v {
                *l = l.union(&b);
                continue;
            }
        }
        out.push(b);
    }
    out
}

pub fn hit(t: &PageText, page: usize, r: Range<usize>) -> Hit {
    let grab = |a: usize, b: usize| {
        t.text[a.min(t.text.len())..b.min(t.text.len())]
            .concat()
            .replace(['\r', '\n'], " ")
    };
    Hit {
        page,
        start: r.start,
        end: r.end,
        rects: rects(t, r.clone()),
        before: grab(r.start.saturating_sub(28), r.start),
        text: grab(r.start, r.end),
        after: grab(r.end, r.end + 44),
        kind: None,
    }
}

fn range(f: &Flat, a: usize, b: usize) -> Range<usize> {
    f.at[a]..f.at[b - 1] + 1
}

pub fn literal(t: &PageText, page: usize, q: &str, case: bool, whole: bool) -> Vec<Hit> {
    let q: String = q.split_whitespace().collect::<Vec<_>>().join(" ");
    let q = if case { q } else { q.to_lowercase() };
    if q.is_empty() {
        return vec![];
    }
    let f = flat(t, !case);
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    f.s.match_indices(&q)
        .filter(|(i, m)| {
            !whole
                || !(word(f.s[..*i].chars().next_back()) || word(f.s[i + m.len()..].chars().next()))
        })
        .map(|(i, m)| hit(t, page, range(&f, i, i + m.len())))
        .collect()
}

static PATTERNS: LazyLock<Vec<(Personal, Regex)>> = LazyLock::new(|| {
    [
        (Personal::Email, r"(?i)\b[a-z0-9._%+'-]+@[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,}\b"),
        (Personal::Phone, r"(?:\+\d{1,3}[ .-]?)?(?:\(\d{1,5}\)[ .-]?)?\d{2,5}(?:[ .-]\d{2,5}){1,4}\b"),
        (Personal::Card, r"\b\d(?:[ -]?\d){12,18}\b"),
        (Personal::Iban, r"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,4})?\b"),
        (Personal::NationalId, r"\b(?:\d{3}-\d{2}-\d{4}|[A-CEGHJ-PR-TW-Z][A-CEGHJ-NPR-TW-Z] ?\d{2} ?\d{2} ?\d{2} ?[A-D])\b"),
        (Personal::Date, r"(?i)\b(?:\d{1,2}[./-]\d{1,2}[./-]\d{2,4}|\d{4}-\d{2}-\d{2}|\d{1,2}(?:st|nd|rd|th)? (?:january|february|march|april|may|june|july|august|september|october|november|december) \d{4}|(?:january|february|march|april|may|june|july|august|september|october|november|december) \d{1,2},? \d{4})\b"),
    ]
    .into_iter()
    .filter_map(|(k, r)| Regex::new(r).ok().map(|r| (k, r)))
    .collect()
});

fn luhn(s: &str) -> bool {
    let d: Vec<u32> = s.chars().filter_map(|c| c.to_digit(10)).collect();
    let sum: u32 = d
        .iter()
        .rev()
        .enumerate()
        .map(|(i, v)| {
            if i % 2 == 1 {
                if v * 2 > 9 { v * 2 - 9 } else { v * 2 }
            } else {
                *v
            }
        })
        .sum();
    (13..=19).contains(&d.len()) && sum.is_multiple_of(10) && sum > 0
}

/// Check digits of an IBAN (ISO 7064, mod 97).
fn iban(s: &str) -> bool {
    let c: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !(15..=34).contains(&c.len()) {
        return false;
    }
    let mut m = 0u32;
    for ch in c[4..].chars().chain(c[..4].chars()) {
        let Some(v) = ch.to_digit(36) else {
            return false;
        };
        m = if v > 9 {
            (m * 100 + v) % 97
        } else {
            (m * 10 + v) % 97
        };
    }
    m == 1
}

fn plausible_phone(s: &str) -> bool {
    let n = s.chars().filter(char::is_ascii_digit).count();
    (9..=15).contains(&n) || (s.starts_with('+') && n >= 8)
}

pub fn personal(t: &PageText, page: usize, kinds: &[Personal]) -> Vec<Hit> {
    let f = flat(t, false);
    let mut out: Vec<Hit> = Vec::new();
    let mut taken: Vec<Range<usize>> = Vec::new();
    // Stricter kinds first, so a card number is not also reported as a phone number.
    for want in [
        Personal::Email,
        Personal::Iban,
        Personal::Card,
        Personal::NationalId,
        Personal::Date,
        Personal::Phone,
    ] {
        if !kinds.contains(&want) {
            continue;
        }
        let Some((_, re)) = PATTERNS.iter().find(|p| p.0 == want) else {
            continue;
        };
        for m in re.find_iter(&f.s) {
            let ok = match want {
                Personal::Card => luhn(m.as_str()),
                Personal::Iban => iban(m.as_str()),
                Personal::Phone => plausible_phone(m.as_str()),
                _ => true,
            };
            if ok && !taken.iter().any(|r| r.start < m.end() && m.start() < r.end) {
                taken.push(m.range());
                out.push(Hit {
                    kind: Some(want),
                    ..hit(t, page, range(&f, m.start(), m.end()))
                });
            }
        }
    }
    out.sort_by_key(|h| h.start);
    out
}

pub fn pattern(t: &PageText, page: usize, re: &str) -> Res<Vec<Hit>> {
    let re = regex::RegexBuilder::new(re)
        .size_limit(1 << 20)
        .build()
        .map_err(|_| {
            AppError::new(
                "pattern",
                "That search pattern is not valid.",
                "Check the brackets, or switch off pattern search.",
            )
        })?;
    let f = flat(t, false);
    Ok(re
        .find_iter(&f.s)
        .filter(|m| !m.is_empty())
        .map(|m| hit(t, page, range(&f, m.start(), m.end())))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(s: &str) -> PageText {
        let mut t = PageText::default();
        let (mut x, mut y) = (0.0, 100.0);
        for c in s.chars() {
            t.text.push(c.to_string());
            t.boxes.extend([x, y, x + 5.0, y + 10.0]);
            x += 5.0;
            if c == '\n' {
                (x, y) = (0.0, y - 14.0);
            }
        }
        t
    }

    #[test]
    fn phrase_over_two_lines_gives_two_boxes() {
        let t = page("the quick\r\nbrown fox");
        let h = literal(&t, 3, "QUICK  brown", false, true);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].rects.len(), 2);
        assert_eq!(h[0].page, 3);
        assert!(literal(&t, 0, "qui", false, true).is_empty());
        assert!(literal(&t, 0, "QUICK", true, false).is_empty());
    }
    #[test]
    fn personal_data() {
        let t = page(
            "mail marta.q@example.com or +44 20 7946 0123, card 4111 1111 1111 1111, not 4111 1111 1111 1112. IBAN GB82 WEST 1234 5698 7654 32, SSN 078-05-1120, born 3 March 1984. Rent 1,450.00",
        );
        let find = |k| {
            personal(&t, 0, &[k])
                .iter()
                .map(|h| h.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(find(Personal::Email), ["marta.q@example.com"]);
        assert_eq!(find(Personal::Card), ["4111 1111 1111 1111"]);
        assert_eq!(find(Personal::Iban), ["GB82 WEST 1234 5698 7654 32"]);
        assert_eq!(find(Personal::NationalId), ["078-05-1120"]);
        assert_eq!(find(Personal::Date), ["3 March 1984"]);
        assert!(find(Personal::Phone).contains(&"+44 20 7946 0123".to_owned()));
        let all = personal(
            &t,
            0,
            &[
                Personal::Email,
                Personal::Phone,
                Personal::Card,
                Personal::Iban,
                Personal::NationalId,
                Personal::Date,
            ],
        );
        assert_eq!(
            all.iter()
                .filter(|h| h.text.contains("4111 1111 1111 1111"))
                .count(),
            1
        );
    }
    #[test]
    fn bad_pattern_is_a_plain_error() {
        assert_eq!(pattern(&page("x"), 0, "(").unwrap_err().code, "pattern");
    }
}
