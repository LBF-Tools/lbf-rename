// SPDX-License-Identifier: MIT
//! The rename pipeline (pure functions; the window only edits `Rules`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Case {
    #[default]
    Keep,
    Lower,
    Upper,
    Title,
    Sentence,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub match_case: bool,
    pub remove_first: usize,
    pub remove_last: usize,
    pub trim: bool,
    pub case: Case,
    /// May contain tokens: {date} {date:jalali} {taken} {w} {h} {parent} {name}.
    pub prefix: String,
    pub suffix: String,
    pub number: bool,
    pub start: i64,
    pub step: i64,
    pub digits: usize,
    pub number_suffix: bool,
    pub separator: String,
    /// Empty = keep the extension.
    pub new_ext: String,
    pub ext_lower: bool,
    pub translit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Ok,
    Unchanged,
    Invalid(&'static str),
    Conflict,
}

fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if start {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        start = !c.is_alphanumeric() && !matches!(c, '\'' | '’');
    }
    out
}

/// Replaces every `find`, whatever its case. Compared letter by letter: lower-casing can change a text's length
/// (İ → i̇), so positions in a lower-cased copy do not fit the original.
fn replace_ignoring_case(s: &str, find: &str, with: &str) -> String {
    let want: Vec<char> = find.chars().flat_map(char::to_lowercase).collect();
    // The length of a match at the start of `rest`.
    let matched = |rest: &str| -> Option<usize> {
        let mut left = want.as_slice();
        for (i, c) in rest.char_indices() {
            if left.is_empty() {
                return Some(i);
            }
            for l in c.to_lowercase() {
                left = left.strip_prefix(&[l])?;
            }
        }
        left.is_empty().then_some(rest.len())
    };
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        match matched(rest) {
            Some(n) if n > 0 => {
                out.push_str(with);
                rest = &rest[n..];
            }
            _ => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

/// Computes the new file name for item `index` (`stem` + `.ext`). `token` resolves metadata tokens.
pub fn new_name(stem: &str, ext: &str, index: usize, r: &Rules, re: Option<&regex_lite::Regex>, token: &dyn Fn(&str) -> String) -> String {
    let mut s = stem.to_string();
    if r.translit {
        s = lbf_text::translit::to_latin(&s);
    }
    if !r.find.is_empty() {
        s = match re {
            Some(re) => re.replace_all(&s, r.replace.as_str()).into_owned(),
            None if r.match_case => s.replace(&r.find, &r.replace),
            None => replace_ignoring_case(&s, &r.find, &r.replace),
        };
    }
    let chars: Vec<char> = s.chars().collect();
    let (a, b) = (r.remove_first.min(chars.len()), chars.len().saturating_sub(r.remove_last));
    s = if a < b { chars[a..b].iter().collect() } else { String::new() };
    if r.trim {
        s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    s = match r.case {
        Case::Keep => s,
        Case::Lower => s.to_lowercase(),
        Case::Upper => s.to_uppercase(),
        Case::Title => title_case(&s),
        Case::Sentence => {
            let l = s.to_lowercase();
            let mut cs = l.chars();
            cs.next().map(|f| f.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
        }
    };
    let expand = |t: &str| -> String {
        let mut out = t.to_string();
        for k in ["{date:jalali}", "{date}", "{taken}", "{size}", "{w}", "{h}", "{parent}", "{name}"] {
            if out.contains(k) {
                let v = if k == "{name}" { stem.to_string() } else { token(k) };
                out = out.replace(k, &v);
            }
        }
        out
    };
    s = format!("{}{s}{}", expand(&r.prefix), expand(&r.suffix));
    if r.number {
        let n = r.start.saturating_add(r.step.saturating_mul(index as i64));
        let num = format!("{n:0width$}", width = r.digits.max(1));
        s = if r.number_suffix { format!("{s}{}{num}", r.separator) } else { format!("{num}{}{s}", r.separator) };
    }
    let mut e = if r.new_ext.is_empty() { ext.to_string() } else { r.new_ext.trim_start_matches('.').to_string() };
    if r.ext_lower {
        e = e.to_lowercase();
    }
    if e.is_empty() { s } else { format!("{s}.{e}") }
}

/// Which targets clash, for items (path, target, will be renamed): two with the same target, or a target that is
/// taken by something that keeps its name. An item that clashes keeps its name too, which can make others clash.
/// Paths in lower case. `exists` looks at the disk.
pub fn conflicts(items: &[(String, String, bool)], exists: &dyn Fn(usize) -> bool) -> Vec<bool> {
    let mut clash = vec![false; items.len()];
    let mut targets: std::collections::HashMap<&str, usize> = Default::default();
    for (_, t, moves) in items {
        *targets.entry(t).or_default() += usize::from(*moves);
    }
    let mut stays: std::collections::HashSet<&str> = items.iter().filter(|i| !i.2).map(|i| i.0.as_str()).collect();
    let sources: std::collections::HashSet<&str> = items.iter().map(|i| i.0.as_str()).collect();
    loop {
        let mut changed = false;
        for (i, (path, target, moves)) in items.iter().enumerate() {
            if !*moves || clash[i] {
                continue;
            }
            let taken = path != target && (stays.contains(target.as_str()) || (!sources.contains(target.as_str()) && exists(i)));
            if taken || targets[target.as_str()] > 1 {
                clash[i] = true;
                stays.insert(path);
                changed = true;
            }
        }
        if !changed {
            return clash;
        }
    }
}

/// Why a name is not allowed (a key for the UI's texts).
pub fn validate(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        return Some("bad-empty");
    }
    if name.encode_utf16().count() > 255 {
        return Some("bad-long");
    }
    if name.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || (c as u32) < 32) {
        return Some("bad-character");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some("bad-end");
    }
    let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6",
        "LPT7", "LPT8", "LPT9",
    ];
    reserved.contains(&base.trim_end()).then_some("bad-reserved")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nn(stem: &str, ext: &str, i: usize, r: &Rules) -> String {
        let re = if r.regex { regex_lite::Regex::new(&r.find).ok() } else { None };
        new_name(stem, ext, i, r, re.as_ref(), &|k| match k {
            "{date}" => "2026-12-22".into(),
            "{date:jalali}" => "1405-10-01".into(),
            _ => String::new(),
        })
    }

    #[test]
    fn pipeline() {
        let r = Rules { find: "IMG_".into(), replace: "Trip ".into(), ..Default::default() };
        assert_eq!(nn("IMG_0001", "JPG", 0, &r), "Trip 0001.JPG");
        let r = Rules {
            find: "img_".into(),
            replace: String::new(),
            ext_lower: true,
            number: true,
            start: 1,
            step: 1,
            digits: 3,
            separator: " - ".into(),
            prefix: "{date} ".into(),
            ..Default::default()
        };
        assert_eq!(nn("IMG_9", "JPG", 4, &r), "005 - 2026-12-22 9.jpg");
        let r = Rules { regex: true, find: r"(\d+)-(\d+)".into(), replace: "$2-$1".into(), ..Default::default() };
        assert_eq!(nn("ep 01-02", "mkv", 0, &r), "ep 02-01.mkv");
        let r = Rules { case: Case::Title, trim: true, ..Default::default() };
        assert_eq!(nn("  the  great   gatsby ", "txt", 0, &r), "The Great Gatsby.txt");
        let r = Rules { translit: true, case: Case::Lower, ..Default::default() };
        assert_eq!(nn("سفر Москва", "jpg", 0, &r), "sfr moskva.jpg");
        let r = Rules { remove_first: 2, remove_last: 1, new_ext: ".md".into(), ..Default::default() };
        assert_eq!(nn("xxnamey", "txt", 0, &r), "name.md");
    }

    #[test]
    fn ignoring_case() {
        let f = |s: &str, find: &str, with: &str| replace_ignoring_case(s, find, with);
        assert_eq!(f("IMG_1 img_2", "Img_", ""), "1 2");
        assert_eq!(f("İİb1", "b", "x"), "İİx1");
        assert_eq!(f("ẞẞB", "ß", "s"), "ssB");
        assert_eq!(f("МОСКВА москва", "Москва", "M"), "M M");
        assert_eq!(f("aaa", "aa", "b"), "ba");
        assert_eq!(f("سلام", "x", "y"), "سلام");
    }

    #[test]
    fn numbers_do_not_overflow() {
        let r = Rules { number: true, start: i64::MAX, step: 2, digits: 1, ..Default::default() };
        assert!(nn("a", "", 5, &r).starts_with("9223372036854775807"));
    }

    #[test]
    fn clashes() {
        let run = |v: &[(&str, &str, bool)], disk: &[&str]| {
            let items: Vec<(String, String, bool)> = v.iter().map(|(a, b, m)| (a.to_string(), b.to_string(), *m)).collect();
            conflicts(&items, &|i| disk.contains(&items[i].1.as_str()))
        };
        assert_eq!(run(&[("a", "b", true), ("b", "a", true)], &["a", "b"]), [false, false], "a swap is fine");
        assert_eq!(run(&[("a", "x", true), ("b", "x", true)], &[]), [true, true], "same target");
        assert_eq!(run(&[("a", "b", true), ("b", "c", true)], &["a", "b", "c"]), [true, true], "c is taken, so b stays, so a cannot be b");
        assert_eq!(run(&[("a", "b", true), ("b", "b", false)], &["a", "b"]), [true, false], "b keeps its name");
        assert_eq!(run(&[("a", "a", true)], &["a"]), [false], "only the case changes");
    }

    #[test]
    fn validation() {
        assert_eq!(validate(&"x".repeat(256)), Some("bad-long"));
        assert!(validate("CON .txt").is_some());
        assert!(validate("a:b").is_some());
        assert!(validate("CON.txt").is_some());
        assert!(validate("name.").is_some());
        assert!(validate("ok name.txt").is_none());
    }
}
