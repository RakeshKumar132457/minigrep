//! `minigrep` — zero-dependency Rust CLI grep tool with linear-time Thompson NFA regex,
//! context lines, parallel directory traversal, ANSI highlights, and NDJSON output.

pub mod cli;
pub mod glob;
pub mod matcher;
pub mod output;
pub mod regex;
pub mod search;
pub mod walker;

use crate::cli::{help_text, CliAction, ColorMode, Config, OutputMode, VERSION};
use crate::matcher::build_matcher;
use crate::output::{write_result, FormatConfig};
use crate::search::{search_reader, SearchOptions};
use crate::walker::{collect_files, search_files_parallel, WalkOptions};
use std::env;
use std::io::{BufRead, Write};

/// Runtime I/O environment injected for clean testing and TTY detection.
pub struct RunEnv<'a, R: BufRead, W: Write, E: Write> {
    pub stdin: R,
    pub stdout: &'a mut W,
    pub stderr: &'a mut E,
    pub stdin_is_tty: bool,
    pub stdout_is_tty: bool,
}

/// Execute `minigrep` end-to-end and return standard Unix grep exit code (0=match, 1=none, 2=error).
pub fn execute<I, R, W, E>(args: I, run_env: RunEnv<'_, R, W, E>) -> i32
where
    I: IntoIterator<Item = String>,
    R: BufRead,
    W: Write,
    E: Write,
{
    let cfg = match Config::parse(args) {
        Ok(CliAction::Help) => {
            let _ = write!(run_env.stdout, "{}", help_text());
            return 0;
        }
        Ok(CliAction::Version) => {
            let _ = writeln!(run_env.stdout, "minigrep {VERSION}");
            return 0;
        }
        Ok(CliAction::Run(c)) => c,
        Err(err) => {
            let _ = writeln!(run_env.stderr, "minigrep: {err}");
            return 2;
        }
    };

    let matcher = match build_matcher(
        &cfg.pattern,
        cfg.fixed_strings,
        cfg.ignore_case,
        cfg.word_regexp,
    ) {
        Ok(m) => m,
        Err(err) => {
            let _ = writeln!(run_env.stderr, "minigrep: {err}");
            return 2;
        }
    };

    let search_opts = SearchOptions {
        invert_match: cfg.invert_match,
        before_context: if cfg.output_mode == OutputMode::Lines {
            cfg.before_context
        } else {
            0
        },
        after_context: if cfg.output_mode == OutputMode::Lines {
            cfg.after_context
        } else {
            0
        },
        max_count: cfg.max_count,
        stop_after_first: cfg.output_mode == OutputMode::FilesWithMatches,
    };

    let use_color = resolve_color(cfg.color, run_env.stdout_is_tty);
    let read_stdin =
        (cfg.paths.is_empty() && !run_env.stdin_is_tty) || cfg.paths.as_slice() == ["-"];

    if read_stdin {
        return run_stdin(&cfg, &*matcher, &search_opts, use_color, run_env);
    }

    let roots = if cfg.paths.is_empty() {
        vec![".".to_string()]
    } else {
        cfg.paths.clone()
    };

    let walk_opts = WalkOptions {
        globs: cfg.globs.clone(),
        include_hidden: cfg.include_hidden,
    };
    let (files, mut errors) = collect_files(&roots, &walk_opts);
    let (results, search_errs) =
        search_files_parallel(&files, &*matcher, &search_opts, cfg.threads);
    errors.extend(search_errs);

    let multi_target = files.len() > 1 || roots.iter().any(|r| std::path::Path::new(r).is_dir());
    let fmt_cfg = FormatConfig {
        mode: cfg.output_mode,
        show_filename: multi_target,
        show_line_number: cfg.line_number || multi_target,
        use_color,
    };

    let mut total_matches = 0usize;
    for res in &results {
        total_matches += res.match_count;
        let should_emit =
            res.match_count > 0 || (cfg.output_mode == OutputMode::Count && !multi_target);
        if should_emit {
            if let Err(err) = write_result(run_env.stdout, res, &fmt_cfg) {
                let _ = writeln!(run_env.stderr, "minigrep: write error: {err}");
                return 2;
            }
        }
    }

    for err in &errors {
        let _ = writeln!(run_env.stderr, "minigrep: {err}");
    }

    if !errors.is_empty() && total_matches == 0 {
        2
    } else if total_matches > 0 {
        0
    } else {
        1
    }
}

fn run_stdin<R: BufRead, W: Write, E: Write>(
    cfg: &Config,
    matcher: &dyn matcher::Matcher,
    opts: &SearchOptions,
    use_color: bool,
    run_env: RunEnv<'_, R, W, E>,
) -> i32 {
    match search_reader("(standard input)".to_string(), run_env.stdin, matcher, opts) {
        Ok(res) => {
            let fmt_cfg = FormatConfig {
                mode: cfg.output_mode,
                show_filename: false,
                show_line_number: cfg.line_number,
                use_color,
            };
            if res.match_count > 0 || cfg.output_mode == OutputMode::Count {
                let _ = write_result(run_env.stdout, &res, &fmt_cfg);
            }
            if res.match_count > 0 {
                0
            } else {
                1
            }
        }
        Err(err) => {
            let _ = writeln!(run_env.stderr, "minigrep: {err}");
            2
        }
    }
}

fn resolve_color(mode: ColorMode, stdout_is_tty: bool) -> bool {
    match mode {
        ColorMode::Always => true,
        ColorMode::Never => false,
        ColorMode::Auto => stdout_is_tty && env::var_os("NO_COLOR").is_none(),
    }
}

/// Simple library helper: case-sensitive literal substring line filter.
pub fn search<'a>(query: &str, contents: &'a str) -> Vec<&'a str> {
    contents
        .lines()
        .filter(|line| line.contains(query))
        .collect()
}

/// Simple library helper: case-insensitive literal substring line filter.
pub fn search_case_insensitive<'a>(query: &str, contents: &'a str) -> Vec<&'a str> {
    let query = query.to_lowercase();
    contents
        .lines()
        .filter(|line| line.to_lowercase().contains(&query))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_helpers_preserved() {
        let contents = "Rust:\nsafe, fast, productive.\nPick three.\nDuct tape\nTrust me.";
        assert_eq!(search("duct", contents), vec!["safe, fast, productive."]);
        assert_eq!(
            search_case_insensitive("rUsT", contents),
            vec!["Rust:", "Trust me."]
        );
    }
}
