//! Zero-dependency CLI argument parser for `minigrep`.

use std::env;
use std::fmt;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Auto,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Lines,
    Count,
    FilesWithMatches,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub pattern: String,
    pub paths: Vec<String>,
    pub ignore_case: bool,
    pub fixed_strings: bool,
    pub word_regexp: bool,
    pub invert_match: bool,
    pub line_number: bool,
    pub output_mode: OutputMode,
    pub color: ColorMode,
    pub before_context: usize,
    pub after_context: usize,
    pub max_count: Option<usize>,
    pub globs: Vec<String>,
    pub include_hidden: bool,
    pub threads: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CliAction {
    Help,
    Version,
    Run(Config),
}

#[derive(Debug, PartialEq, Eq)]
pub struct CliError(pub String);

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CliError {}

impl Config {
    pub fn parse<I>(args: I) -> Result<CliAction, CliError>
    where
        I: IntoIterator<Item = String>,
    {
        let mut iter = args.into_iter().skip(1).peekable();
        let mut cfg = Self::defaults();
        let mut positionals: Vec<String> = Vec::new();
        let mut end_of_flags = false;

        while let Some(arg) = iter.next() {
            if !end_of_flags && arg == "--" {
                end_of_flags = true;
                continue;
            }
            if !end_of_flags && arg.starts_with("--") {
                if let Some(action) = parse_long_flag(&arg, &mut iter, &mut cfg)? {
                    return Ok(action);
                }
                continue;
            }
            if !end_of_flags && arg.starts_with('-') && arg.len() > 1 {
                if let Some(action) = parse_short_flags(&arg[1..], &mut iter, &mut cfg)? {
                    return Ok(action);
                }
                continue;
            }
            positionals.push(arg);
        }

        if positionals.is_empty() {
            return Err(CliError(
                "missing search pattern (run `minigrep --help` for usage)".to_string(),
            ));
        }

        cfg.pattern = positionals.remove(0);
        cfg.paths = positionals;
        Ok(CliAction::Run(cfg))
    }

    fn defaults() -> Self {
        let default_threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        Self {
            pattern: String::new(),
            paths: Vec::new(),
            ignore_case: env::var("IGNORE_CASE").is_ok_and(|v| !v.is_empty() && v != "0"),
            fixed_strings: false,
            word_regexp: false,
            invert_match: false,
            line_number: false,
            output_mode: OutputMode::Lines,
            color: ColorMode::Auto,
            before_context: 0,
            after_context: 0,
            max_count: None,
            globs: Vec::new(),
            include_hidden: false,
            threads: default_threads,
        }
    }
}

fn next_val(
    flag: &str,
    inline: Option<&str>,
    iter: &mut impl Iterator<Item = String>,
) -> Result<String, CliError> {
    if let Some(v) = inline {
        return Ok(v.to_string());
    }
    iter.next()
        .ok_or_else(|| CliError(format!("option '{flag}' requires a value")))
}

fn parse_usize(flag: &str, raw: &str) -> Result<usize, CliError> {
    raw.parse::<usize>()
        .map_err(|_| CliError(format!("invalid numeric value '{raw}' for '{flag}'")))
}

fn parse_color(raw: &str) -> Result<ColorMode, CliError> {
    match raw.to_ascii_lowercase().as_str() {
        "auto" => Ok(ColorMode::Auto),
        "always" => Ok(ColorMode::Always),
        "never" => Ok(ColorMode::Never),
        _ => Err(CliError(format!(
            "invalid --color value '{raw}' (expected auto, always, or never)"
        ))),
    }
}

fn parse_long_flag(
    arg: &str,
    iter: &mut impl Iterator<Item = String>,
    cfg: &mut Config,
) -> Result<Option<CliAction>, CliError> {
    let (name, inline) = match arg.split_once('=') {
        Some((k, v)) => (k, Some(v)),
        None => (arg, None),
    };

    match name {
        "--help" => return Ok(Some(CliAction::Help)),
        "--version" => return Ok(Some(CliAction::Version)),
        "--ignore-case" => cfg.ignore_case = true,
        "--fixed-strings" => cfg.fixed_strings = true,
        "--word-regexp" => cfg.word_regexp = true,
        "--invert-match" => cfg.invert_match = true,
        "--line-number" => cfg.line_number = true,
        "--count" => cfg.output_mode = OutputMode::Count,
        "--files-with-matches" => cfg.output_mode = OutputMode::FilesWithMatches,
        "--json" => cfg.output_mode = OutputMode::Json,
        "--hidden" => cfg.include_hidden = true,
        "--after-context" => {
            let v = next_val(name, inline, iter)?;
            cfg.after_context = parse_usize(name, &v)?;
        }
        "--before-context" => {
            let v = next_val(name, inline, iter)?;
            cfg.before_context = parse_usize(name, &v)?;
        }
        "--context" => {
            let v = next_val(name, inline, iter)?;
            let n = parse_usize(name, &v)?;
            cfg.before_context = n;
            cfg.after_context = n;
        }
        "--max-count" => {
            let v = next_val(name, inline, iter)?;
            cfg.max_count = Some(parse_usize(name, &v)?);
        }
        "--glob" => cfg.globs.push(next_val(name, inline, iter)?),
        "--color" => {
            let v = next_val(name, inline, iter)?;
            cfg.color = parse_color(&v)?;
        }
        "--threads" => {
            let v = next_val(name, inline, iter)?;
            let n = parse_usize(name, &v)?;
            if n == 0 {
                return Err(CliError("--threads must be at least 1".to_string()));
            }
            cfg.threads = n;
        }
        _ => return Err(CliError(format!("unknown option '{name}'"))),
    }
    Ok(None)
}

fn parse_short_flags(
    cluster: &str,
    iter: &mut impl Iterator<Item = String>,
    cfg: &mut Config,
) -> Result<Option<CliAction>, CliError> {
    let chars: Vec<char> = cluster.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let rest = if i + 1 < chars.len() {
            Some(chars[i + 1..].iter().collect::<String>())
        } else {
            None
        };
        let flag = format!("-{ch}");

        match ch {
            'h' => return Ok(Some(CliAction::Help)),
            'V' => return Ok(Some(CliAction::Version)),
            'i' => cfg.ignore_case = true,
            'F' => cfg.fixed_strings = true,
            'w' => cfg.word_regexp = true,
            'v' => cfg.invert_match = true,
            'n' => cfg.line_number = true,
            'c' => cfg.output_mode = OutputMode::Count,
            'l' => cfg.output_mode = OutputMode::FilesWithMatches,
            'A' => {
                let v = next_val(&flag, rest.as_deref(), iter)?;
                cfg.after_context = parse_usize(&flag, &v)?;
                break;
            }
            'B' => {
                let v = next_val(&flag, rest.as_deref(), iter)?;
                cfg.before_context = parse_usize(&flag, &v)?;
                break;
            }
            'C' => {
                let v = next_val(&flag, rest.as_deref(), iter)?;
                let n = parse_usize(&flag, &v)?;
                cfg.before_context = n;
                cfg.after_context = n;
                break;
            }
            'm' => {
                let v = next_val(&flag, rest.as_deref(), iter)?;
                cfg.max_count = Some(parse_usize(&flag, &v)?);
                break;
            }
            'g' => {
                cfg.globs.push(next_val(&flag, rest.as_deref(), iter)?);
                break;
            }
            'j' => {
                let v = next_val(&flag, rest.as_deref(), iter)?;
                let n = parse_usize(&flag, &v)?;
                if n == 0 {
                    return Err(CliError("-j must be at least 1".to_string()));
                }
                cfg.threads = n;
                break;
            }
            _ => return Err(CliError(format!("unknown option '-{ch}'"))),
        }
        i += 1;
    }
    Ok(None)
}

pub fn help_text() -> String {
    format!(
        "minigrep v{VERSION} — Fast zero-dependency regex & literal search CLI\n\
         \n\
         USAGE:\n\
           minigrep [OPTIONS] <PATTERN> [PATH...]\n\
         \n\
         OPTIONS:\n\
           -i, --ignore-case           Case-insensitive matching (or IGNORE_CASE=1)\n\
           -F, --fixed-strings         Treat PATTERN as a literal string, not a regex\n\
           -w, --word-regexp           Match whole words only\n\
           -v, --invert-match          Select non-matching lines\n\
           -n, --line-number           Prefix output with 1-based line numbers\n\
           -c, --count                 Print only the count of matching lines per file\n\
           -l, --files-with-matches    Print only paths of files with matches\n\
           -A, --after-context <N>     Print N lines of trailing context\n\
           -B, --before-context <N>    Print N lines of leading context\n\
           -C, --context <N>           Print N lines of leading and trailing context\n\
           -m, --max-count <N>         Stop reading a file after N matching lines\n\
           -g, --glob <PATTERN>        Include only files whose name matches GLOB\n\
               --hidden                Search hidden files and directories\n\
               --color <MODE>          Color output: auto, always, never (default: auto)\n\
               --json                  Emit structured NDJSON records\n\
           -j, --threads <N>           Number of worker threads for multi-file search\n\
           -h, --help                  Print help information\n\
           -V, --version               Print version information\n\
         \n\
         EXIT CODES:\n\
           0  One or more matches found\n\
           1  No matches found\n\
           2  Error occurred\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_clustered_short_and_long_flags() {
        let act = Config::parse(vec_s(&[
            "minigrep",
            "-inw",
            "-C2",
            "-g",
            "*.rs",
            "--color=always",
            "foo",
            "src",
        ]))
        .unwrap();
        let CliAction::Run(cfg) = act else {
            panic!("expected Run");
        };
        assert!(cfg.ignore_case && cfg.line_number && cfg.word_regexp);
        assert_eq!(cfg.before_context, 2);
        assert_eq!(cfg.after_context, 2);
        assert_eq!(cfg.globs, vec!["*.rs"]);
        assert_eq!(cfg.color, ColorMode::Always);
        assert_eq!(cfg.pattern, "foo");
        assert_eq!(cfg.paths, vec!["src"]);
    }

    #[test]
    fn supports_double_dash_and_help_and_errors() {
        let CliAction::Run(cfg) =
            Config::parse(vec_s(&["minigrep", "--", "-pattern", "file.txt"])).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(cfg.pattern, "-pattern");
        assert_eq!(cfg.paths, vec!["file.txt"]);

        assert_eq!(
            Config::parse(vec_s(&["minigrep", "-h"])).unwrap(),
            CliAction::Help
        );
        assert_eq!(
            Config::parse(vec_s(&["minigrep", "--version"])).unwrap(),
            CliAction::Version
        );
        assert!(Config::parse(vec_s(&["minigrep"])).is_err());
        assert!(Config::parse(vec_s(&["minigrep", "--bogus", "x"])).is_err());
        assert!(Config::parse(vec_s(&["minigrep", "-j0", "x"])).is_err());
    }
}
