# minigrep

A fast, **zero-dependency Rust CLI grep tool** built purely on the Rust standard library — featuring a linear-time Thompson NFA regex engine (immune to ReDoS), recursive parallel directory search, context lines, binary-file skipping, ANSI highlighting, and NDJSON output.

## Features

- **Zero External Crates:** Clean `Cargo.toml` with zero third-party dependencies — compiles in under a second offline.
- **Linear-Time Thompson NFA Regex (`src/regex.rs`):** Supports `.`, `^`, `$`, `\d`/`\w`/`\s` (and negated forms), `[a-z]`/`[^0-9]`, `(...)`, `|`, `*`, `+`, `?` without catastrophic backtracking, plus `-F` literal and `-w` whole-word modes.
- **Parallel Recursive Search (`src/walker.rs`):** Deterministic directory walking using `std::thread::scope`, automatic NUL-byte binary skipping, hidden/build directory filtering (`.git`, `target`, `node_modules`), and `-g` glob filters.
- **Full `grep` CLI Ergonomics (`src/cli.rs`, `src/search.rs`, `src/output.rs`):**
  - `-i` ignore case (`IGNORE_CASE=1` supported), `-v` invert match, `-n` line numbers, `-c` count, `-l` files-with-matches, `-m` max count, `-A`/`-B`/`-C` context lines with `--` separators.
  - Stdin piping (`cat poem.txt | minigrep nobody`), `--color auto|always|never` (honors `NO_COLOR`), `--json` NDJSON output, and standard Unix grep exit codes (`0` match, `1` none, `2` error).

## Architecture

```
src/
├── regex.rs      Thompson NFA regex parser, compiler, and linear-time span matcher
├── matcher.rs    Matcher trait + LiteralMatcher, RegexMatcher, WordBoundaryMatcher decorator
├── glob.rs       Wildcard filename matcher (*, ?)
├── search.rs     Streaming BufRead searcher with -A/-B/-C ring buffer & -v/-m support
├── walker.rs     Deterministic directory walker, binary probe, std::thread::scope parallel runner
├── output.rs     ANSI-highlighted text & NDJSON formatters
├── cli.rs        Zero-dep CLI parser with clustered short flags (-inw) & -- handling
├── lib.rs        Injectable RunEnv execution engine & library API
└── main.rs       Thin binary entrypoint mapping results to Unix exit codes (0/1/2)
```

## Build & Install

```bash
# Build release binary
cargo build --release

# Install locally into ~/.cargo/bin
cargo install --path .
```

## Usage Examples

```bash
# Search a single file with regex & line numbers
minigrep -in 'nobody|somebody' poem.txt

# Recursive search across a codebase with glob filter & context lines
minigrep -C 2 -g '*.rs' 'fn\s+search' src/

# Pipe from stdin with whole-word match
cat poem.txt | minigrep -w nobody

# Structured NDJSON output for scripting with jq
minigrep --json 'pub fn' src/

# Count matches or list matching files only
minigrep -c 'pub' src/
minigrep -l 'Regex' src/
```

## Development & Testing

```bash
make check    # cargo fmt --check + cargo clippy --all-targets -- -D warnings + cargo test
make release  # optimized release binary
```

## License

MIT — see [LICENSE](LICENSE).
