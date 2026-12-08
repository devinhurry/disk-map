//! Measure dense subtrees without keeping their internal directory/file records.
use crate::macos_scan::{scan_direct, DirDirectScan};
use crate::model::{AccessError, DirectorySummary};
use rustc_hash::FxHashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const SMALL_FILE_BYTES: u64 = 128 * 1024;
const MIN_FILES: u32 = 1000;
const KNOWN_DIRECTORIES: &[&str] = &[
    ".git",
    "node_modules",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    "site-packages",
    "Index.noindex",
    "ModuleCache.noindex",
    "SDKStatCaches.noindex",
    "CompilationCache.noindex",
];

pub(crate) fn scan_shallow(
    path: &Path,
    root_dev: u64,
    buf: &mut [u8],
    hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
    visited_dirs: Option<&Mutex<FxHashSet<(u64, u64)>>>,
    summarize: bool,
) -> DirDirectScan {
    let known = summarize
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| KNOWN_DIRECTORIES.contains(&name));
    let mut direct = scan_direct(path, root_dev, buf, hardlinks, visited_dirs, !known);
    let dense = direct.direct_file_count >= MIN_FILES
        && u64::from(direct.small_file_count) * 100 >= u64::from(direct.direct_file_count) * 95;
    if !summarize || !(known || dense) {
        return direct;
    }

    direct.summary = Some(DirectorySummary {
        allocated_bytes: direct.self_allocated_bytes,
        file_count: direct.direct_file_count as u64,
        dir_count: direct.subdirs.len() as u64,
        hardlinks: Default::default(),
    });
    direct
        .summary
        .as_mut()
        .unwrap()
        .record_hardlinks(&direct.hardlinks);
    direct.top_files.clear();
    direct
}

pub(crate) fn scan_directory(
    path: &Path,
    root_dev: u64,
    buf: &mut [u8],
    hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
    visited_dirs: Option<&Mutex<FxHashSet<(u64, u64)>>>,
    summarize: bool,
    cancel: Option<&AtomicBool>,
) -> DirDirectScan {
    let mut direct = scan_shallow(path, root_dev, buf, hardlinks, visited_dirs, summarize);
    let Some(mut summary) = direct.summary.take() else {
        return direct;
    };
    let mut pending = std::mem::take(&mut direct.subdirs);
    while let Some(subdir) = pending.pop() {
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            direct.complete = false;
            direct.errors.push(AccessError {
                path: subdir.path.display().to_string(),
                reason: "cancelled".to_string(),
                detail: "Scan stopped before this directory was measured".to_string(),
            });
            break;
        }
        // Same bulk metadata engine and shared hard-link set as the detailed scan;
        // no second traversal via du and no snapshot nodes or top-file lists here.
        let child = scan_direct(&subdir.path, root_dev, buf, hardlinks, visited_dirs, false);
        summary.allocated_bytes = summary
            .allocated_bytes
            .saturating_add(child.self_allocated_bytes);
        summary.file_count = summary
            .file_count
            .saturating_add(child.direct_file_count as u64);
        summary.dir_count = summary.dir_count.saturating_add(child.subdirs.len() as u64);
        summary.record_hardlinks(&child.hardlinks);
        direct.complete &= child.complete;
        direct.skipped_other_volumes += child.skipped_other_volumes;
        direct.skipped_symlinks += child.skipped_symlinks;
        direct.hardlink_dedup_count += child.hardlink_dedup_count;
        direct.errors.extend(child.errors);
        pending.extend(child.subdirs);
    }
    direct.summary = Some(summary);
    direct
}
