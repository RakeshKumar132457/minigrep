//! Output formatters for human-readable ANSI text and structured NDJSON.

use crate::cli::OutputMode;
use crate::search::{FileSearchResult, OutputLine};
use std::io::{self, Write};

const ANSI_RESET: &str = "\x1b[0m";
const ANSI_MATCH: &str = "\x1b[1;31m";
const ANSI_PATH: &str = "\x1b[35m";
const ANSI_LINE_NO: &str = "\x1b[32m";

pub struct FormatConfig {
    pub mode: OutputMode,
    pub show_filename: bool,
    pub show_line_number: bool,
    pub use_color: bool,
}

/// Write a single file's search result according to `cfg`.
pub fn write_result<W: Write>(
    out: &mut W,
    res: &FileSearchResult,
    cfg: &FormatConfig,
) -> io::Result<()> {
    match cfg.mode {
        OutputMode::Count => write_count(out, res, cfg),
        OutputMode::FilesWithMatches => write_filename_only(out, res, cfg),
        OutputMode::Json => write_json(out, res),
        OutputMode::Lines => write_lines(out, res, cfg),
    }
}

fn write_count<W: Write>(
    out: &mut W,
    res: &FileSearchResult,
    cfg: &FormatConfig,
) -> io::Result<()> {
    if cfg.show_filename {
        write_path(out, &res.path, cfg.use_color)?;
        write!(out, ":")?;
    }
    writeln!(out, "{}", res.match_count)
}

fn write_filename_only<W: Write>(
    out: &mut W,
    res: &FileSearchResult,
    cfg: &FormatConfig,
) -> io::Result<()> {
    if res.match_count > 0 {
        write_path(out, &res.path, cfg.use_color)?;
        writeln!(out)?;
    }
    Ok(())
}

fn write_lines<W: Write>(
    out: &mut W,
    res: &FileSearchResult,
    cfg: &FormatConfig,
) -> io::Result<()> {
    for line in &res.lines {
        if line.group_break {
            writeln!(out, "--")?;
        }
        let sep = if line.is_match { ':' } else { '-' };
        if cfg.show_filename {
            write_path(out, &res.path, cfg.use_color)?;
            write!(out, "{sep}")?;
        }
        if cfg.show_line_number {
            if cfg.use_color {
                write!(out, "{ANSI_LINE_NO}{}{ANSI_RESET}{sep}", line.line_number)?;
            } else {
                write!(out, "{}{sep}", line.line_number)?;
            }
        }
        write_highlighted(out, line, cfg.use_color)?;
        writeln!(out)?;
    }
    Ok(())
}

fn write_path<W: Write>(out: &mut W, path: &str, use_color: bool) -> io::Result<()> {
    if use_color {
        write!(out, "{ANSI_PATH}{path}{ANSI_RESET}")
    } else {
        write!(out, "{path}")
    }
}

fn write_highlighted<W: Write>(out: &mut W, line: &OutputLine, use_color: bool) -> io::Result<()> {
    if !use_color || line.spans.is_empty() {
        return out.write_all(line.text.as_bytes());
    }

    let mut cursor = 0usize;
    for &(start, end) in &line.spans {
        if start > cursor && start <= line.text.len() {
            out.write_all(&line.text.as_bytes()[cursor..start])?;
        }
        if end > start && end <= line.text.len() {
            write!(out, "{ANSI_MATCH}{}{ANSI_RESET}", &line.text[start..end])?;
            cursor = end;
        }
    }
    if cursor < line.text.len() {
        out.write_all(&line.text.as_bytes()[cursor..])?;
    }
    Ok(())
}

fn write_json<W: Write>(out: &mut W, res: &FileSearchResult) -> io::Result<()> {
    for line in &res.lines {
        if !line.is_match {
            continue;
        }
        write!(out, "{{\"path\":\"")?;
        write_json_escaped(out, &res.path)?;
        write!(out, "\",\"line_number\":{},\"line\":\"", line.line_number)?;
        write_json_escaped(out, &line.text)?;
        write!(out, "\",\"matches\":[")?;
        for (idx, &(start, end)) in line.spans.iter().enumerate() {
            if idx > 0 {
                write!(out, ",")?;
            }
            write!(out, "{{\"start\":{start},\"end\":{end}}}")?;
        }
        writeln!(out, "]}}")?;
    }
    Ok(())
}

fn write_json_escaped<W: Write>(out: &mut W, s: &str) -> io::Result<()> {
    for ch in s.chars() {
        match ch {
            '"' => write!(out, "\\\"")?,
            '\\' => write!(out, "\\\\")?,
            '\n' => write!(out, "\\n")?,
            '\r' => write!(out, "\\r")?,
            '\t' => write!(out, "\\t")?,
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32)?,
            c => write!(out, "{c}")?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_ansi_highlights_and_ndjson() {
        let res = FileSearchResult {
            path: "poem.txt".into(),
            match_count: 1,
            lines: vec![OutputLine {
                line_number: 2,
                text: "Are you \"nobody\"?".into(),
                spans: vec![(9, 15)],
                is_match: true,
                group_break: false,
            }],
        };

        let mut ansi_buf = Vec::new();
        write_result(
            &mut ansi_buf,
            &res,
            &FormatConfig {
                mode: OutputMode::Lines,
                show_filename: true,
                show_line_number: true,
                use_color: true,
            },
        )
        .unwrap();
        let ansi_str = String::from_utf8(ansi_buf).unwrap();
        assert!(ansi_str.contains("\x1b[1;31mnobody\x1b[0m"));

        let mut json_buf = Vec::new();
        write_result(
            &mut json_buf,
            &res,
            &FormatConfig {
                mode: OutputMode::Json,
                show_filename: true,
                show_line_number: true,
                use_color: false,
            },
        )
        .unwrap();
        let json_str = String::from_utf8(json_buf).unwrap();
        assert!(json_str.contains(r#""path":"poem.txt""#));
        assert!(json_str.contains(r#""line":"Are you \"nobody\"?""#));
        assert!(json_str.contains(r#""matches":[{"start":9,"end":15}]"#));
    }
}
