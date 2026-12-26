use minigrep::{execute, RunEnv};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_in_memory(args: &[&str], stdin_data: &str, stdin_is_tty: bool) -> (i32, String, String) {
    let argv: Vec<String> = std::iter::once("minigrep")
        .chain(args.iter().copied())
        .map(String::from)
        .collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = execute(
        argv,
        RunEnv {
            stdin: Cursor::new(stdin_data.as_bytes()),
            stdout: &mut out,
            stderr: &mut err,
            stdin_is_tty,
            stdout_is_tty: false,
        },
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn searches_stdin_with_regex_invert_context_and_count() {
    let input = "alpha 10\nbeta 20\nALPHA 30\ngamma\ndelta 40\n";

    // Case-insensitive regex with line numbers
    let (code, out, err) = run_in_memory(&["-in", r"^alpha\s+\d+$"], input, false);
    assert_eq!(code, 0, "stderr={err}");
    assert_eq!(out, "1:alpha 10\n3:ALPHA 30\n");

    // Count mode
    let (code, out, _) = run_in_memory(&["-ic", "alpha"], input, false);
    assert_eq!(code, 0);
    assert_eq!(out, "2\n");

    // Invert match + max-count
    let (code, out, _) = run_in_memory(&["-iv", "-m1", "alpha"], input, false);
    assert_eq!(code, 0);
    assert_eq!(out, "beta 20\n");

    // No match returns Unix grep exit code 1
    let (code, out, err) = run_in_memory(&["zzz-nomatch"], input, false);
    assert_eq!(code, 1);
    assert!(out.is_empty() && err.is_empty());

    // Invalid regex returns exit code 2
    let (code, _, err) = run_in_memory(&["(unclosed"], input, false);
    assert_eq!(code, 2);
    assert!(err.contains("invalid regex"));
}

#[test]
fn recursive_directory_walk_filters_globs_hidden_and_binary_files() {
    let root = temp_dir("minigrep_walk");
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::create_dir_all(root.join(".hidden_dir")).unwrap();

    fs::write(root.join("a.rs"), "fn hello() {}\nfn world() {}\n").unwrap();
    fs::write(root.join("b.txt"), "hello text\n").unwrap();
    fs::write(root.join("sub/c.rs"), "let greeting = \"hello\";\n").unwrap();
    fs::write(root.join(".hidden_dir/secret.rs"), "hello hidden\n").unwrap();
    fs::write(root.join("binary.rs"), b"hello\0binary\n").unwrap();

    let root_s = root.to_str().unwrap();

    // Default walk skips hidden & binary files, deterministic sorted order across threads
    let (code, out, err) = run_in_memory(&["-j4", "-g", "*.rs", "hello", root_s], "", true);
    assert_eq!(code, 0, "stderr={err}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2, "got: {out}");
    assert!(lines[0].contains("a.rs:1:fn hello() {}"));
    assert!(lines[1].contains("c.rs:1:let greeting = \"hello\";"));

    // --hidden includes hidden directory
    let (code, out, _) = run_in_memory(&["--hidden", "-l", "hello", root_s], "", true);
    assert_eq!(code, 0);
    assert!(out.contains("secret.rs"));
    assert!(!out.contains("binary.rs"));

    // --json outputs valid NDJSON records
    let (code, out, _) = run_in_memory(&["--json", "-F", "world", root_s], "", true);
    assert_eq!(code, 0);
    assert!(out.contains("\"line_number\":2"));
    assert!(out.contains("\"matches\":[{\"start\":3,\"end\":8}]"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn compiled_binary_works_end_to_end_with_pipes_and_poem() {
    let bin = env!("CARGO_BIN_EXE_minigrep");

    // Help & version
    let v = Command::new(bin).arg("--version").output().unwrap();
    assert!(v.status.success());
    assert!(String::from_utf8_lossy(&v.stdout).starts_with("minigrep "));

    // Search poem.txt with context & word boundary
    let out = Command::new(bin)
        .args(["-nw", "-C1", "nobody", "poem.txt"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("1:I'm nobody! Who are you?"));
    assert!(stdout.contains("2:Are you nobody, too?"));
    assert!(stdout.contains("3-Then there's a pair of us"));

    // Pipe via stdin
    let mut child = Command::new(bin)
        .args(["-i", "rust|cargo"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(b"hello\nRustacean\nCargo build\n")
            .unwrap();
    }
    let piped = child.wait_with_output().unwrap();
    assert_eq!(piped.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(piped.stdout).unwrap(),
        "Rustacean\nCargo build\n"
    );

    // Missing file returns exit code 2
    let miss = Command::new(bin)
        .args(["foo", "/nonexistent/path/minigrep.txt"])
        .output()
        .unwrap();
    assert_eq!(miss.status.code(), Some(2));
}
