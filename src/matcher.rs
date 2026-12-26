//! Strategy abstraction for literal, regex, and whole-word line matching.

use crate::regex::{Regex, RegexError};

/// A compiled pattern matcher capable of returning non-overlapping byte spans.
pub trait Matcher: Send + Sync {
    fn find_all(&self, line: &str) -> Vec<(usize, usize)>;

    fn is_match(&self, line: &str) -> bool {
        !self.find_all(line).is_empty()
    }
}

/// Fast literal substring matcher (case-sensitive or ASCII/Unicode case-insensitive).
pub struct LiteralMatcher {
    needle: String,
    ignore_case: bool,
}

impl LiteralMatcher {
    pub fn new(pattern: &str, ignore_case: bool) -> Self {
        let needle = if ignore_case {
            pattern.to_lowercase()
        } else {
            pattern.to_string()
        };
        Self {
            needle,
            ignore_case,
        }
    }
}

impl Matcher for LiteralMatcher {
    fn find_all(&self, line: &str) -> Vec<(usize, usize)> {
        if self.needle.is_empty() {
            return vec![(0, 0)];
        }
        if !self.ignore_case {
            return line
                .match_indices(&self.needle)
                .map(|(start, m)| (start, start + m.len()))
                .collect();
        }

        // Map lowercased character spans back to original byte indices safely.
        let orig_chars: Vec<(usize, char)> = line.char_indices().collect();
        let needle_chars: Vec<char> = self.needle.chars().collect();
        let n_len = needle_chars.len();
        if n_len > orig_chars.len() {
            return Vec::new();
        }

        let mut spans = Vec::new();
        let mut i = 0;
        while i + n_len <= orig_chars.len() {
            let matched = (0..n_len).all(|k| {
                orig_chars[i + k]
                    .1
                    .to_lowercase()
                    .eq(needle_chars[k].to_lowercase())
            });
            if matched {
                let start = orig_chars[i].0;
                let end = orig_chars.get(i + n_len).map_or(line.len(), |&(b, _)| b);
                spans.push((start, end));
                i += n_len;
            } else {
                i += 1;
            }
        }
        spans
    }
}

/// Regex-backed matcher delegating to the Thompson NFA engine.
pub struct RegexMatcher {
    regex: Regex,
}

impl RegexMatcher {
    pub fn compile(pattern: &str, ignore_case: bool) -> Result<Self, RegexError> {
        Ok(Self {
            regex: Regex::compile(pattern, ignore_case)?,
        })
    }
}

impl Matcher for RegexMatcher {
    fn find_all(&self, line: &str) -> Vec<(usize, usize)> {
        self.regex.find_all(line)
    }

    fn is_match(&self, line: &str) -> bool {
        self.regex.is_match(line)
    }
}

/// Decorator restricting matches to whole-word boundaries (`-w`).
pub struct WordBoundaryMatcher {
    inner: Box<dyn Matcher>,
}

impl WordBoundaryMatcher {
    pub fn wrap(inner: Box<dyn Matcher>) -> Self {
        Self { inner }
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn has_word_boundaries(line: &str, start: usize, end: usize) -> bool {
    let left_ok = line[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !is_word_char(c));
    let right_ok = line[end..].chars().next().is_none_or(|c| !is_word_char(c));
    left_ok && right_ok
}

impl Matcher for WordBoundaryMatcher {
    fn find_all(&self, line: &str) -> Vec<(usize, usize)> {
        self.inner
            .find_all(line)
            .into_iter()
            .filter(|&(s, e)| has_word_boundaries(line, s, e))
            .collect()
    }
}

/// Factory building the appropriate Matcher strategy for CLI options.
pub fn build_matcher(
    pattern: &str,
    fixed_strings: bool,
    ignore_case: bool,
    word_regexp: bool,
) -> Result<Box<dyn Matcher>, RegexError> {
    let base: Box<dyn Matcher> = if fixed_strings {
        Box::new(LiteralMatcher::new(pattern, ignore_case))
    } else {
        Box::new(RegexMatcher::compile(pattern, ignore_case)?)
    };

    if word_regexp {
        Ok(Box::new(WordBoundaryMatcher::wrap(base)))
    } else {
        Ok(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_case_sensitive_and_insensitive() {
        let m = LiteralMatcher::new("duct", false);
        assert_eq!(m.find_all("productive duct"), vec![(3, 7), (11, 15)]);

        let ci = LiteralMatcher::new("rUsT", true);
        assert_eq!(ci.find_all("Rust and trust"), vec![(0, 4), (10, 14)]);
    }

    #[test]
    fn word_boundary_decorator_filters_partial_matches() {
        let m = build_matcher("body", true, false, true).unwrap();
        assert!(m.find_all("nobody somebody").is_empty());
        assert_eq!(m.find_all("a body here"), vec![(2, 6)]);
    }
}
