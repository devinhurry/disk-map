use crate::fsevents::{self, DirtyPath};
use crate::macos_scan::{scan_full, scan_single_dir, unix_now, ScanOptions};
use crate::model::{AccessError, DirNode, ScanMode, ScanProgress, ScanSnapshot};
use rustc_hash::{FxHashMap, FxHashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// Perform a full scan and capture the FSEvents baseline ID right before scanning.
pub fn run_full_scan<F>(
    root_path: &Path,
    options: &ScanOptions,
    progress_cb: F,
) -> Result<ScanSnapshot, String>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    let baseline_event_id = fsevents::current_event_id();
    scan_full(root_path, options, baseline_event_id, progress_cb)
}

/// Incrementally update an existing snapshot using macOS FSEvents.
/// Falls back cleanly to a full scan if FSEvents history wrapped, root changed, or root was invalidated.
pub fn run_incremental_scan<F>(
    snapshot: &mut ScanSnapshot,
    options: &ScanOptions,
    progress_cb: F,
) -> Result<(), String>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    let started = Instant::now();
    let root = PathBuf::from(&snapshot.root_path);
    if !root.is_dir() {
        return Err(format!("根目录已不存在: {}", root.display()));
    }

    if !options.summarize_small_files
        && snapshot
            .nodes
            .iter()
            .any(|n| n.alive && n.summary.is_some())
    {
        *snapshot = run_full_scan(&root, options, progress_cb)?;
        return Ok(());
    }

    let delta = fsevents::collect_dirty_paths(&root, snapshot.fsevent_id, 4000);
    if delta.needs_full_rescan {
        let fresh = run_full_scan(&root, options, progress_cb)?;
        *snapshot = fresh;
        return Ok(());
    }

    if delta.dirty_paths.is_empty() {
        snapshot.fsevent_id = delta.latest_event_id;
        snapshot.scanned_at_unix = unix_now();
        snapshot.last_mode = ScanMode::Incremental;
        snapshot.last_duration_ms = started.elapsed().as_millis() as u64;
        snapshot.last_dirty_dirs = 0;
        return Ok(());
    }

    // Check if root itself requires recursive rescan.
    if delta
        .dirty_paths
        .iter()
        .any(|d| d.recursive && d.path == snapshot.root_path)
    {
        let fresh = run_full_scan(&root, options, progress_cb)?;
        *snapshot = fresh;
        return Ok(());
    }

    // Apply dirty paths from shallowest to deepest so newly created parents exist first.
    let dirty: Vec<DirtyPath> = delta
        .dirty_paths
        .into_iter()
        .filter(|d| is_within_root(&d.path, &snapshot.root_path))
        .collect();
    let dirty = coalesce_summary_events(snapshot, dirty);

    let mut bulk_buf = vec![0u8; 64 * 1024];
    let hardlinks = Mutex::new(FxHashSet::<(u64, u64)>::default());
    let mut touched_nodes: Vec<u32> = Vec::new();
    let mut processed_dirs = 0usize;

    for item in &dirty {
        processed_dirs += 1;
        progress_cb(ScanProgress {
            mode: ScanMode::Incremental,
            scanned_dirs: processed_dirs as u64,
            scanned_files: 0,
            scanned_bytes: snapshot.nodes[0].total_allocated_bytes,
            errors: snapshot.errors.len() as u64,
            current_path: item.path.clone(),
        });

        let target_path = Path::new(&item.path);
        if let Some(node_id) = snapshot.find_node_by_path(&item.path) {
            if !target_path.exists() {
                // Directory was removed: detach from parent and mark dead.
                if node_id == 0 {
                    let fresh = run_full_scan(&root, options, progress_cb)?;
                    *snapshot = fresh;
                    return Ok(());
                }
                if let Some(pid) = snapshot.nodes[node_id as usize].parent {
                    snapshot.mark_subtree_dead(node_id);
                    snapshot.nodes[pid as usize]
                        .children
                        .retain(|&c| c != node_id);
                    touched_nodes.push(pid);
                }
                continue;
            }

            if item.recursive {
                refresh_node_recursive(
                    snapshot,
                    node_id,
                    &mut bulk_buf,
                    &hardlinks,
                    options,
                    false,
                );
            } else {
                refresh_node_shallow(snapshot, node_id, &mut bulk_buf, &hardlinks, options);
            }
            touched_nodes.push(node_id);
        } else {
            // Path isn't in snapshot yet (maybe a newly created directory whose parent event was coalesced).
            // Find the nearest existing ancestor in snapshot and refresh it shallowly so it discovers new children.
            if let Some(anc_id) = find_nearest_existing_ancestor(snapshot, target_path) {
                refresh_node_shallow(snapshot, anc_id, &mut bulk_buf, &hardlinks, options);
                touched_nodes.push(anc_id);
            }
        }
    }

    // Recompute affected branches upward; if many nodes touched, one full bottom-up pass is cleaner and fast.
    if touched_nodes.len() > 64 {
        snapshot.recompute_all_totals();
    } else {
        for nid in touched_nodes {
            snapshot.recompute_to_root(nid);
        }
    }

    // Prune stale errors whose paths no longer exist or are no longer under dead nodes.
    snapshot.errors.retain(|e| Path::new(&e.path).exists());

    snapshot.fsevent_id = delta.latest_event_id;
    snapshot.scanned_at_unix = unix_now();
    snapshot.last_mode = ScanMode::Incremental;
    snapshot.last_duration_ms = started.elapsed().as_millis() as u64;
    snapshot.last_dirty_dirs = dirty.len();
    Ok(())
}

/// Force a fresh recursive scan of a single directory subtree inside an existing snapshot.
pub fn refresh_subtree(snapshot: &mut ScanSnapshot, target_path: &Path) -> Result<u32, String> {
    let started = Instant::now();
    let canonical =
        std::fs::canonicalize(target_path).unwrap_or_else(|_| target_path.to_path_buf());
    let target_str = canonical.display().to_string();

    let node_id = snapshot
        .find_node_by_path(&target_str)
        .ok_or_else(|| format!("当前扫描结果中未找到目录: {}", target_str))?;

    if !canonical.exists() {
        if node_id == 0 {
            return Err(format!("根目录已不存在: {}", target_str));
        }
        if let Some(pid) = snapshot.nodes[node_id as usize].parent {
            snapshot.mark_subtree_dead(node_id);
            snapshot.nodes[pid as usize]
                .children
                .retain(|&c| c != node_id);
            snapshot.recompute_to_root(pid);
            snapshot.scanned_at_unix = unix_now();
            snapshot.last_mode = ScanMode::SubtreeRefresh;
            snapshot.last_duration_ms = started.elapsed().as_millis() as u64;
            snapshot.last_dirty_dirs = 1;
            return Ok(pid);
        }
    }

    let mut bulk_buf = vec![0u8; 64 * 1024];
    let hardlinks = Mutex::new(FxHashSet::<(u64, u64)>::default());
    refresh_node_recursive(
        snapshot,
        node_id,
        &mut bulk_buf,
        &hardlinks,
        &ScanOptions::default(),
        false,
    );
    snapshot.recompute_to_root(node_id);
    snapshot.fsevent_id = fsevents::current_event_id().max(snapshot.fsevent_id);
    snapshot.scanned_at_unix = unix_now();
    snapshot.last_mode = ScanMode::SubtreeRefresh;
    snapshot.last_duration_ms = started.elapsed().as_millis() as u64;
    snapshot.last_dirty_dirs = 1;
    Ok(node_id)
}

/// Open a grouped directory on demand, keeping its node ID and other branches.
pub fn expand_directory(snapshot: &mut ScanSnapshot, node_id: u32) -> Result<(), String> {
    let node = snapshot
        .nodes
        .get(node_id as usize)
        .filter(|n| n.alive)
        .ok_or_else(|| "目录已不存在".to_string())?;
    if node.summary.is_none() {
        return Ok(());
    }
    let started = Instant::now();
    let mut buf = vec![0; 64 * 1024];
    let hardlinks = Mutex::new(FxHashSet::default());
    refresh_node_recursive(
        snapshot,
        node_id,
        &mut buf,
        &hardlinks,
        &ScanOptions::default(),
        true,
    );
    snapshot.recompute_to_root(node_id);
    snapshot.last_mode = ScanMode::SubtreeRefresh;
    snapshot.last_duration_ms = started.elapsed().as_millis() as u64;
    snapshot.last_dirty_dirs = 1;
    snapshot.scanned_at_unix = unix_now();
    // Do not advance the whole-root event cursor after checking only this subtree.
    Ok(())
}

/// Remove a path from the snapshot immediately after moving it to Trash, without waiting for a full scan.
pub fn apply_path_removed(snapshot: &mut ScanSnapshot, removed_path: &Path) {
    let canonical = removed_path.to_string_lossy().to_string();
    if let Some(node_id) = snapshot.find_node_by_path(&canonical) {
        if node_id != 0 {
            if let Some(pid) = snapshot.nodes[node_id as usize].parent {
                snapshot.mark_subtree_dead(node_id);
                snapshot.nodes[pid as usize]
                    .children
                    .retain(|&c| c != node_id);
                snapshot.recompute_to_root(pid);
                return;
            }
        }
    }
    // Maybe it was a file directly inside a directory -> shallow refresh its parent directory.
    if let Some(parent) = removed_path.parent() {
        if let Some(pid) = snapshot.find_node_by_path(&parent.to_string_lossy()) {
            let mut bulk_buf = vec![0u8; 64 * 1024];
            let hardlinks = Mutex::new(FxHashSet::<(u64, u64)>::default());
            refresh_node_shallow(
                snapshot,
                pid,
                &mut bulk_buf,
                &hardlinks,
                &ScanOptions::default(),
            );
            snapshot.recompute_to_root(pid);
        }
    }
}

/// Refresh only `node_id`'s direct entries; preserve existing child subtrees with matching `(name, ino)`
/// and recursively scan any newly added or moved-in child directories.
fn refresh_node_shallow(
    snapshot: &mut ScanSnapshot,
    node_id: u32,
    bulk_buf: &mut [u8],
    hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
    options: &ScanOptions,
) {
    seed_external_hardlinks(snapshot, node_id, hardlinks);
    if snapshot.nodes[node_id as usize].summary.is_some() {
        refresh_node_recursive(snapshot, node_id, bulk_buf, hardlinks, options, false);
        return;
    }
    let dir_path = PathBuf::from(snapshot.node_path(node_id));
    let root_dev = snapshot.root_dev;
    let direct = scan_single_dir(&dir_path, root_dev, bulk_buf, hardlinks, None);

    // Map existing alive child dirs by name -> (child_id, ino).
    let mut existing: FxHashMap<String, (u32, u64)> = FxHashMap::default();
    for &cid in &snapshot.nodes[node_id as usize].children {
        if let Some(c) = snapshot.nodes.get(cid as usize) {
            if c.alive {
                existing.insert(c.name.clone(), (cid, c.ino));
            }
        }
    }

    let mut new_children: Vec<u32> = Vec::with_capacity(direct.subdirs.len());
    let mut to_scan_recursively: Vec<u32> = Vec::new();

    for sub in direct.subdirs {
        if let Some((cid, old_ino)) = existing.remove(&sub.name) {
            if old_ino == sub.ino {
                if let Some(c) = snapshot.nodes.get_mut(cid as usize) {
                    c.mtime_secs = sub.mtime_secs;
                }
                new_children.push(cid);
                continue;
            } else {
                // Replaced by a different directory inode -> drop old subtree and scan new one.
                snapshot.mark_subtree_dead(cid);
            }
        }
        let cid = snapshot.nodes.len() as u32;
        snapshot.nodes.push(DirNode {
            id: cid,
            parent: Some(node_id),
            name: sub.name,
            dev: sub.dev,
            ino: sub.ino,
            self_allocated_bytes: 0,
            total_allocated_bytes: 0,
            direct_file_count: 0,
            total_file_count: 0,
            total_dir_count: 0,
            mtime_secs: sub.mtime_secs,
            complete: true,
            alive: true,
            children: Vec::new(),
            top_files: Vec::new(),
            summary: None,
            external_hardlinks: Vec::new(),
        });
        new_children.push(cid);
        to_scan_recursively.push(cid);
    }

    // Any remaining entries in `existing` were deleted or moved out.
    for (_, (old_cid, _)) in existing {
        snapshot.mark_subtree_dead(old_cid);
    }

    let mtime = std::fs::symlink_metadata(&dir_path)
        .map(|m| m.mtime())
        .unwrap_or(snapshot.nodes[node_id as usize].mtime_secs);

    // Clear old direct errors for this exact path before recording new ones.
    let dir_str = dir_path.display().to_string();
    snapshot.errors.retain(|e| e.path != dir_str);
    push_errors(&mut snapshot.errors, direct.errors);

    {
        let node = &mut snapshot.nodes[node_id as usize];
        node.self_allocated_bytes = direct.self_allocated_bytes;
        node.direct_file_count = direct.direct_file_count;
        node.top_files = direct.top_files;
        node.complete = direct.complete;
        node.mtime_secs = mtime;
        node.children = new_children;
    }

    for cid in to_scan_recursively {
        refresh_node_recursive(snapshot, cid, bulk_buf, hardlinks, options, false);
    }
}

/// Recursively rescan `node_id` and all its descendants cleanly.
fn refresh_node_recursive(
    snapshot: &mut ScanSnapshot,
    node_id: u32,
    bulk_buf: &mut [u8],
    hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
    options: &ScanOptions,
    expand_root: bool,
) {
    seed_external_hardlinks(snapshot, node_id, hardlinks);
    if expand_root {
        if let Some(summary) = &snapshot.nodes[node_id as usize].summary {
            let exclusions: Vec<_> = summary
                .hardlinks
                .iter()
                .filter_map(|(&key, &counted)| (!counted).then_some(key))
                .collect();
            snapshot.nodes[node_id as usize].external_hardlinks = exclusions;
        }
    }
    // Mark all old children dead.
    let old_children = std::mem::take(&mut snapshot.nodes[node_id as usize].children);
    for cid in old_children {
        snapshot.mark_subtree_dead(cid);
    }

    // Remove old errors under this subtree prefix.
    let root_prefix = snapshot.node_path(node_id);
    snapshot
        .errors
        .retain(|e| !is_within_root(&e.path, &root_prefix));

    let root_dev = snapshot.root_dev;
    let mut visited = FxHashSet::<(u64, u64)>::default();
    visited.insert((
        snapshot.nodes[node_id as usize].dev,
        snapshot.nodes[node_id as usize].ino,
    ));
    let visited_lock = Mutex::new(visited);

    let mut stack: Vec<(u32, PathBuf)> = vec![(node_id, PathBuf::from(&root_prefix))];
    let mut order: Vec<u32> = Vec::new();

    while let Some((cur_id, cur_path)) = stack.pop() {
        order.push(cur_id);
        let direct = crate::aggregation::scan_directory(
            &cur_path,
            root_dev,
            bulk_buf,
            hardlinks,
            Some(&visited_lock),
            options.summarize_small_files && cur_id != 0 && (!expand_root || cur_id != node_id),
            options.cancel.as_deref(),
        );
        push_errors(&mut snapshot.errors, direct.errors);

        let mut child_ids = Vec::with_capacity(direct.subdirs.len());
        for sub in direct.subdirs {
            let cid = snapshot.nodes.len() as u32;
            snapshot.nodes.push(DirNode {
                id: cid,
                parent: Some(cur_id),
                name: sub.name,
                dev: sub.dev,
                ino: sub.ino,
                self_allocated_bytes: 0,
                total_allocated_bytes: 0,
                direct_file_count: 0,
                total_file_count: 0,
                total_dir_count: 0,
                mtime_secs: sub.mtime_secs,
                complete: true,
                alive: true,
                children: Vec::new(),
                top_files: Vec::new(),
                summary: None,
                external_hardlinks: Vec::new(),
            });
            child_ids.push(cid);
            stack.push((cid, sub.path));
        }

        let mtime = std::fs::symlink_metadata(&cur_path)
            .map(|m| m.mtime())
            .unwrap_or(snapshot.nodes[cur_id as usize].mtime_secs);
        let cur = &mut snapshot.nodes[cur_id as usize];
        cur.self_allocated_bytes = direct.self_allocated_bytes;
        cur.direct_file_count = direct.direct_file_count;
        cur.top_files = direct.top_files;
        cur.summary = direct.summary;
        cur.complete = direct.complete;
        cur.mtime_secs = mtime;
        cur.children = child_ids;
    }

    // Use the same aggregation-aware totals as the full scan.
    for &id in order.iter().rev() {
        snapshot.recompute_single_node(id);
    }
}

fn coalesce_summary_events(snapshot: &ScanSnapshot, dirty: Vec<DirtyPath>) -> Vec<DirtyPath> {
    let mut paths = FxHashMap::<String, bool>::default();
    for mut item in dirty {
        let owner = snapshot
            .find_node_by_path(&item.path)
            .or_else(|| find_nearest_existing_ancestor(snapshot, Path::new(&item.path)));
        if let Some(id) = owner {
            if snapshot.nodes[id as usize].summary.is_some() {
                item.path = snapshot.node_path(id);
                item.recursive = true;
            }
        }
        *paths.entry(item.path).or_default() |= item.recursive;
    }
    let mut result: Vec<_> = paths
        .into_iter()
        .map(|(path, recursive)| DirtyPath { path, recursive })
        .collect();
    result.sort_by_key(|d| d.path.matches('/').count());
    result
}

fn seed_external_hardlinks(
    snapshot: &ScanSnapshot,
    node_id: u32,
    hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
) {
    let mut links = hardlinks.lock().unwrap();
    let mut current = Some(node_id);
    while let Some(id) = current {
        let node = &snapshot.nodes[id as usize];
        links.extend(node.external_hardlinks.iter().copied());
        if let Some(summary) = &node.summary {
            links.extend(
                summary
                    .hardlinks
                    .iter()
                    .filter_map(|(&key, &counted)| (!counted).then_some(key)),
            );
        }
        current = node.parent;
    }
}

fn find_nearest_existing_ancestor(snapshot: &ScanSnapshot, path: &Path) -> Option<u32> {
    let mut cur = path.parent();
    while let Some(p) = cur {
        let s = p.to_string_lossy();
        if let Some(id) = snapshot.find_node_by_path(&s) {
            return Some(id);
        }
        if s.as_ref() == snapshot.root_path {
            return Some(0);
        }
        cur = p.parent();
    }
    None
}

fn is_within_root(path: &str, root: &str) -> bool {
    if root == "/" {
        return path.starts_with('/');
    }
    path == root || (path.starts_with(root) && path.as_bytes().get(root.len()) == Some(&b'/'))
}

fn push_errors(target: &mut Vec<AccessError>, incoming: Vec<AccessError>) {
    for err in incoming {
        if target.len() >= 10_000 {
            break;
        }
        target.push(err);
    }
}
