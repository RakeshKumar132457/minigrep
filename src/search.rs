//! Streaming line-by-line searcher with context ring buffer and match limits.

use crate::matcher::Matcher;
use std::collections::VecDeque;
use std::io::{self, BufRead};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchOptions {
    pub invert_match: bool,
    pub before_context: usize,
    pub after_context: usize,
    pub max_count: Option<usize>,
    pub stop_after_first: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputLine {
    pub line_number: usize,
    pub text: String,
    pub spans: Vec<(usize, usize)>,
    pub is_match: bool,
    pub group_break: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSearchResult {
    pub path: String,
    pub match_count: usize,
    pub lines: Vec<OutputLine>,
}

/// Stream lines from `reader` and collect matching lines plus configured context.
pub fn search_reader<R: BufRead>(
    path: String,
    mut reader: R,
    matcher: &dyn Matcher,
    opts: &SearchOptions,
) -> io::Result<FileSearchResult> {
    let mut result = FileSearchResult {
        path,
        match_count: 0,
        lines: Vec::new(),
    };

    let mut before_buf: VecDeque<(usize, String)> = VecDeque::with_capacity(opts.before_context);
    let mut after_remaining = 0usize;
    let mut last_emitted_line: Option<usize> = None;
    let mut line_number = 0usize;
    let mut raw_buf = Vec::new();

    loop {
        raw_buf.clear();
        let n = reader.read_until(b'\n', &mut raw_buf)?;
        if n == 0 {
            break;
        }
        line_number += 1;

        while matches!(raw_buf.last(), Some(b'\n' | b'\r')) {
            raw_buf.pop();
        }
        let line = String::from_utf8_lossy(&raw_buf).into_owned();

        let spans = matcher.find_all(&line);
        let matched = if opts.invert_match {
            spans.is_empty()
        } else {
            !spans.is_empty()
        };

        if matched {
            result.match_count += 1;
            if opts.stop_after_first {
                break;
            }

            let has_context = opts.before_context > 0 || opts.after_context > 0;
            // Flush leading context lines buffered before this match.
            while let Some((ctx_num, ctx_text)) = before_buf.pop_front() {
                let group_break =
                    has_context && last_emitted_line.is_some_and(|prev| ctx_num > prev + 1);
                result.lines.push(OutputLine {
                    line_number: ctx_num,
                    text: ctx_text,
                    spans: Vec::new(),
                    is_match: false,
                    group_break,
                });
                last_emitted_line = Some(ctx_num);
            }

            let group_break =
                has_context && last_emitted_line.is_some_and(|prev| line_number > prev + 1);
            result.lines.push(OutputLine {
                line_number,
                text: line,
                spans: if opts.invert_match { Vec::new() } else { spans },
                is_match: true,
                group_break,
            });
            last_emitted_line = Some(line_number);
            after_remaining = opts.after_context;

            if let Some(limit) = opts.max_count {
                if result.match_count >= limit {
                    break;
                }
            }
        } else if after_remaining > 0 {
            result.lines.push(OutputLine {
                line_number,
                text: line,
                spans: Vec::new(),
                is_match: false,
                group_break: false,
            });
            last_emitted_line = Some(line_number);
            after_remaining -= 1;
        } else if opts.before_context > 0 {
            if before_buf.len() == opts.before_context {
                before_buf.pop_front();
            }
            before_buf.push_back((line_number, line));
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::LiteralMatcher;
    use std::io::Cursor;

    #[test]
    fn emits_before_and_after_context_with_group_breaks() {
        let data = "l1\nl2\nhit1\nl4\nl5\nl6\nhit2\nl8\n";
        let m = LiteralMatcher::new("hit", false);
        let opts = SearchOptions {
            invert_match: false,
            before_context: 1,
            after_context: 1,
            max_count: None,
            stop_after_first: false,
        };

        let res = search_reader("demo.txt".into(), Cursor::new(data), &m, &opts).unwrap();
        assert_eq!(res.match_count, 2);
        let nums: Vec<(usize, bool, bool)> = res
            .lines
            .iter()
            .map(|l| (l.line_number, l.is_match, l.group_break))
            .collect();
        assert_eq!(
            nums,
            vec![
                (2, false, false),
                (3, true, false),
                (4, false, false),
                (6, false, true),
                (7, true, false),
                (8, false, false),
            ]
        );
    }

    #[test]
    fn respects_invert_match_and_max_count() {
        let data = "a\nb\na\nc\n";
        let m = LiteralMatcher::new("a", false);
        let opts = SearchOptions {
            invert_match: true,
            before_context: 0,
            after_context: 0,
            max_count: Some(1),
            stop_after_first: false,
        };
        let res = search_reader("x".into(), Cursor::new(data), &m, &opts).unwrap();
        assert_eq!(res.match_count, 1);
        assert_eq!(res.lines[0].text, "b");
    }
}
