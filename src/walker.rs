//! Deterministic recursive file walker, binary skipping, and scoped multi-thread search.

use crate::glob::glob_match;
use crate::matcher::Matcher;
use crate::search::{search_reader, FileSearchResult, SearchOptions};
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const BINARY_PROBE_BYTES: usize = 8192;
const DEFAULT_SKIP_DIRS: &[&str] = &[".git", "target", "node_modules"];

#[derive(Debug, Clone)]
pub struct WalkOptions {
    pub globs: Vec<String>,
    pub include_hidden: bool,
}

/// Collect all searchable files from the given roots in deterministic sorted order.
pub fn collect_files(roots: &[String], opts: &WalkOptions) -> (Vec<PathBuf>, Vec<String>) {
    let mut files = Vec::new();
    let mut errors = Vec::new();

    for root in roots {
        let path = PathBuf::from(root);
        match fs::metadata(&path) {
            Ok(meta) if meta.is_file() => {
                if matches_globs(&path, &opts.globs) {
                    files.push(path);
                }
            }
            Ok(meta) if meta.is_dir() => walk_dir(&path, opts, &mut files, &mut errors),
            Ok(_) => {}
            Err(err) => errors.push(format!("{root}: {err}")),
        }
    }

    (files, errors)
}

fn walk_dir(dir: &Path, opts: &WalkOptions, files: &mut Vec<PathBuf>, errors: &mut Vec<String>) {
    let read_dir = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(err) => {
            errors.push(format!("{}: {err}", dir.display()));
            return;
        }
    };

    let mut entries: Vec<PathBuf> = read_dir
        .filter_map(|res| match res {
            Ok(entry) => Some(entry.path()),
            Err(err) => {
                errors.push(format!("{}: {err}", dir.display()));
                None
            }
        })
        .collect();
    entries.sort();

    for path in entries {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !opts.include_hidden && name.starts_with('.') {
            continue;
        }
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(err) => {
                errors.push(format!("{}: {err}", path.display()));
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if !opts.include_hidden && DEFAULT_SKIP_DIRS.contains(&name) {
                continue;
            }
            walk_dir(&path, opts, files, errors);
        } else if meta.is_file() && matches_globs(&path, &opts.globs) {
            files.push(path);
        }
    }
}

fn matches_globs(path: &Path, globs: &[String]) -> bool {
    if globs.is_empty() {
        return true;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let full = path.to_string_lossy();
    globs
        .iter()
        .any(|g| glob_match(g, name) || glob_match(g, &full))
}

fn is_probably_binary(path: &Path) -> io::Result<bool> {
    let mut f = File::open(path)?;
    let mut probe = [0u8; BINARY_PROBE_BYTES];
    let n = f.read(&mut probe)?;
    Ok(probe[..n].contains(&0))
}

type FileOutcome = Result<Option<FileSearchResult>, String>;

fn search_single_file(path: &Path, matcher: &dyn Matcher, opts: &SearchOptions) -> FileOutcome {
    match is_probably_binary(path) {
        Ok(true) => return Ok(None),
        Ok(false) => {}
        Err(err) => return Err(format!("{}: {err}", path.display())),
    }

    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let reader = BufReader::new(file);
    let res = search_reader(path.display().to_string(), reader, matcher, opts)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(res))
}

/// Search `files` in parallel using stdlib scoped threads while preserving input order.
pub fn search_files_parallel(
    files: &[PathBuf],
    matcher: &dyn Matcher,
    opts: &SearchOptions,
    threads: usize,
) -> (Vec<FileSearchResult>, Vec<String>) {
    if files.len() <= 1 || threads <= 1 {
        let mut results = Vec::new();
        let mut errors = Vec::new();
        for p in files {
            match search_single_file(p, matcher, opts) {
                Ok(Some(r)) => results.push(r),
                Ok(None) => {}
                Err(e) => errors.push(e),
            }
        }
        return (results, errors);
    }

    let worker_count = threads.min(files.len());
    let next_idx = AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<FileOutcome>>> = (0..files.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();

    std::thread::scope(|s| {
        for _ in 0..worker_count {
            s.spawn(|| loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= files.len() {
                    break;
                }
                let outcome = search_single_file(&files[idx], matcher, opts);
                if let Ok(mut guard) = slots[idx].lock() {
                    *guard = Some(outcome);
                }
            });
        }
    });

    let mut results = Vec::new();
    let mut errors = Vec::new();
    for slot in slots {
        if let Ok(mut guard) = slot.into_inner() {
            if let Some(outcome) = guard.take() {
                match outcome {
                    Ok(Some(r)) => results.push(r),
                    Ok(None) => {}
                    Err(e) => errors.push(e),
                }
            }
        }
    }
    (results, errors)
}
