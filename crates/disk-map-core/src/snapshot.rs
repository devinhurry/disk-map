use crate::model::{ScanSnapshot, SNAPSHOT_SCHEMA_VERSION};
use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{BufReader, BufWriter, Seek, Write};
use std::path::{Path, PathBuf};

pub fn default_cache_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        #[cfg(target_os = "macos")]
        {
            return PathBuf::from(home)
                .join("Library")
                .join("Caches")
                .join("disk-map");
        }
        #[cfg(not(target_os = "macos"))]
        {
            return PathBuf::from(home).join(".cache").join("disk-map");
        }
    }
    std::env::temp_dir().join("disk-map")
}

pub fn snapshot_file_for_root(cache_dir: &Path, root_path: &Path) -> PathBuf {
    let canonical = fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    let mut hasher = DefaultHasher::new();
    canonical.to_string_lossy().hash(&mut hasher);
    let digest = hasher.finish();
    cache_dir.join(format!("snap-{:016x}.bin", digest))
}

pub fn save_snapshot(cache_dir: &Path, snapshot: &ScanSnapshot) -> Result<PathBuf, String> {
    fs::create_dir_all(cache_dir)
        .map_err(|e| format!("无法创建缓存目录 {}: {}", cache_dir.display(), e))?;
    let target = snapshot_file_for_root(cache_dir, Path::new(&snapshot.root_path));
    let tmp = target.with_extension("bin.tmp");

    {
        let file =
            File::create(&tmp).map_err(|e| format!("写入快照失败 {}: {}", tmp.display(), e))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);
        bincode::serialize_into(&mut writer, snapshot)
            .map_err(|e| format!("序列化快照失败: {}", e))?;
        writer.flush().map_err(|e| format!("写入快照失败: {e}"))?;
    }

    fs::rename(&tmp, &target).map_err(|e| format!("提交快照失败: {}", e))?;
    let pointer = cache_dir.join("latest-root.json.tmp");
    fs::write(
        &pointer,
        serde_json::to_vec(&snapshot.root_path).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(pointer, cache_dir.join("latest-root.json")).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(cache_dir)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let path = entry.path();
        if path != target
            && entry.file_name().to_string_lossy().starts_with("snap-")
            && path.extension().is_some_and(|e| e == "bin")
        {
            let _ = fs::remove_file(path);
        }
    }
    Ok(target)
}

pub fn load_snapshot(cache_dir: &Path, root_path: &Path) -> Option<ScanSnapshot> {
    let target = snapshot_file_for_root(cache_dir, root_path);
    let file = File::open(&target).ok()?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    // Reject older layouts before decoding their arena with a different schema.
    let schema: u32 = bincode::deserialize_from(&mut reader).ok()?;
    if schema != SNAPSHOT_SCHEMA_VERSION {
        return None;
    }
    reader.rewind().ok()?;
    let snap: ScanSnapshot = bincode::deserialize_from(reader).ok()?;
    if snap.schema_version != SNAPSHOT_SCHEMA_VERSION {
        return None;
    }
    let canonical = fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    if snap.root_path != canonical.display().to_string() {
        return None;
    }
    Some(snap)
}

pub fn load_latest(cache_dir: &Path) -> Option<ScanSnapshot> {
    let root: String =
        serde_json::from_slice(&fs::read(cache_dir.join("latest-root.json")).ok()?).ok()?;
    load_snapshot(cache_dir, Path::new(&root)).filter(|s| s.nodes.first().is_some_and(|n| n.alive))
}

/// Persist only observed top-level summaries while the native scanner is running.
/// This record is explicitly interrupted and can never pass incremental validation.
pub fn from_live_preview(
    preview: &crate::macos_scan::LiveScanPreview,
    include_cloud: bool,
    summarize_small: bool,
) -> Option<ScanSnapshot> {
    use crate::model::{DirNode, ScanMode};
    use std::os::unix::fs::MetadataExt;
    let meta = fs::symlink_metadata(&preview.root_path).ok()?;
    let max = preview
        .children
        .iter()
        .map(|c| c.node_id as usize)
        .max()
        .unwrap_or(0);
    if max > 100_000 {
        return None;
    }
    let placeholder = DirNode {
        self_logical_bytes: 0,
        self_complete: false,
        id: 0,
        parent: None,
        name: String::new(),
        dev: meta.dev(),
        ino: 0,
        self_allocated_bytes: 0,
        total_allocated_bytes: 0,
        direct_file_count: 0,
        total_file_count: 0,
        total_dir_count: 0,
        mtime_secs: 0,
        complete: false,
        alive: false,
        aggregated: false,
        fast_summarized: false,
        self_dir_count: 0,
        children: vec![],
        top_files: vec![],
    };
    let mut nodes = vec![placeholder; max + 1];
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut dirs = 0u64;
    for child in &preview.children {
        bytes = bytes.saturating_add(child.allocated_bytes);
        files = files.saturating_add(child.file_count);
        dirs = dirs.saturating_add(1 + child.dir_count);
        let mut node = nodes[0].clone();
        node.id = child.node_id;
        node.parent = Some(0);
        node.name = child.name.clone();
        node.alive = true;
        node.self_allocated_bytes = child.allocated_bytes;
        node.total_allocated_bytes = child.allocated_bytes;
        node.direct_file_count = child.file_count.min(u32::MAX as u64) as u32;
        node.total_file_count = child.file_count;
        node.total_dir_count = child.dir_count;
        node.self_dir_count = child.dir_count;
        node.aggregated = true;
        node.fast_summarized = true;
        nodes[child.node_id as usize] = node;
    }
    let root = &mut nodes[0];
    root.name = preview.root_name.clone();
    root.ino = meta.ino();
    root.alive = true;
    root.children = preview.children.iter().map(|c| c.node_id).collect();
    root.top_files = preview.root_top_files.clone();
    root.mtime_secs = meta.mtime();
    root.total_allocated_bytes = preview.total_allocated_bytes.max(bytes);
    root.self_allocated_bytes = root.total_allocated_bytes.saturating_sub(bytes);
    root.total_file_count = preview.total_files.max(files);
    root.direct_file_count = root
        .total_file_count
        .saturating_sub(files)
        .min(u32::MAX as u64) as u32;
    root.total_dir_count = preview.total_dirs.saturating_sub(1).max(dirs);
    root.self_dir_count = root.total_dir_count.saturating_sub(dirs);
    Some(ScanSnapshot {
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        root_path: preview.root_path.clone(),
        root_dev: meta.dev(),
        volume_uuid: crate::identity::volume_uuid(Path::new(&preview.root_path)),
        fsevent_id: 0,
        scanned_at_unix: crate::macos_scan::unix_now(),
        full_verified_at_unix: 0,
        include_cloud,
        summarize_small,
        excluded_paths: vec![],
        last_mode: ScanMode::Full,
        last_duration_ms: preview.elapsed_ms,
        last_dirty_dirs: 0,
        nodes,
        errors: vec![],
        skipped_other_volumes: 0,
        skipped_symlinks: 0,
        hardlink_dedup_count: 0,
        hardlink_owners: vec![],
        cancelled: true,
    })
}
