use crate::model::{ScanSnapshot, SNAPSHOT_SCHEMA_VERSION};
use lz4_flex::frame::{FrameDecoder, FrameEncoder};
use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

pub const SNAPSHOT_MAGIC: &[u8; 4] = b"DMAP";
pub const SNAPSHOT_FLAG_LZ4: u32 = 1;
const SNAPSHOT_HEADER_LEN: usize = 16;

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
const STALE_TMP_AGE: Duration = Duration::from_secs(3600);

fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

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

fn snapshot_digest_for_root(root_path: &Path) -> u64 {
    let canonical = fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    fnv1a_64(canonical.to_string_lossy().as_bytes())
}

pub fn snapshot_file_for_root(cache_dir: &Path, root_path: &Path) -> PathBuf {
    let digest = snapshot_digest_for_root(root_path);
    cache_dir.join(format!("snap-{:016x}.bin", digest))
}

fn legacy_snapshot_file_for_root(cache_dir: &Path, root_path: &Path) -> PathBuf {
    let canonical = fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    let mut hasher = DefaultHasher::new();
    canonical.to_string_lossy().hash(&mut hasher);
    let digest = hasher.finish();
    cache_dir.join(format!("snap-{:016x}.bin", digest))
}

// --cache-dir can point at a shared directory. Only consider names generated
// by our snapshot writer, never every *.tmp file in that directory.
fn is_snapshot_temp(name: &str) -> bool {
    let Some(stem) = name
        .strip_prefix("snap-")
        .and_then(|s| s.strip_suffix(".tmp"))
    else {
        return false;
    };
    let mut parts = stem.split('.');
    let Some(digest) = parts.next() else {
        return false;
    };
    digest.len() == 16
        && digest.bytes().all(|b| b.is_ascii_hexdigit())
        && parts.next().is_some_and(|s| s.parse::<u32>().is_ok())
        && parts.next().is_some_and(|s| s.parse::<u64>().is_ok())
        && parts.next().is_none()
}

/// Write privately beside the destination and publish only a complete file.
/// A collision must never truncate or unlink a file we didn't create.
pub(crate) fn write_cache_atomically(
    target: &Path,
    write: impl FnOnce(File) -> Result<(), String>,
) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let (tmp, file) = loop {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = target.with_extension(format!("{}.{seq}.tmp", std::process::id()));
        match options.open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("无法创建缓存临时文件 {}: {}", tmp.display(), e)),
        }
    };
    let result = write(file).and_then(|()| {
        fs::rename(&tmp, target).map_err(|e| format!("提交缓存失败 {}: {}", target.display(), e))
    });
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn cleanup_stale_tmp_files(cache_dir: &Path) {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        if !entry.file_name().to_str().is_some_and(is_snapshot_temp) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if let Ok(age) = now.duration_since(modified) {
            if age >= STALE_TMP_AGE {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

pub fn save_snapshot(cache_dir: &Path, snapshot: &ScanSnapshot) -> Result<PathBuf, String> {
    fs::create_dir_all(cache_dir)
        .map_err(|e| format!("无法创建缓存目录 {}: {}", cache_dir.display(), e))?;
    let digest = snapshot_digest_for_root(Path::new(&snapshot.root_path));
    let target = cache_dir.join(format!("snap-{:016x}.bin", digest));
    write_cache_atomically(&target, |file| {
        let mut writer = BufWriter::with_capacity(256 * 1024, file);

        let mut header = [0u8; SNAPSHOT_HEADER_LEN];
        header[0..4].copy_from_slice(SNAPSHOT_MAGIC);
        header[4..8].copy_from_slice(&SNAPSHOT_SCHEMA_VERSION.to_le_bytes());
        header[8..12].copy_from_slice(&SNAPSHOT_FLAG_LZ4.to_le_bytes());
        header[12..16].copy_from_slice(&0u32.to_le_bytes());
        writer
            .write_all(&header)
            .map_err(|e| format!("写入快照头失败: {}", e))?;

        let mut encoder = FrameEncoder::new(writer);
        bincode::serialize_into(&mut encoder, snapshot)
            .map_err(|e| format!("序列化快照失败: {}", e))?;
        let mut writer = encoder
            .finish()
            .map_err(|e| format!("完成快照压缩失败: {}", e))?;
        writer
            .flush()
            .map_err(|e| format!("刷新快照缓冲区失败: {}", e))?;
        let file = writer
            .into_inner()
            .map_err(|e| format!("提交快照缓冲区失败: {}", e.error()))?;
        file.sync_data()
            .map_err(|e| format!("同步快照到磁盘失败: {}", e))?;
        Ok(())
    })?;

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pointer = cache_dir.join(format!("latest-root.{}.{}.tmp", std::process::id(), seq));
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
    cleanup_stale_tmp_files(cache_dir);
    Ok(target)
}

fn load_snapshot_from_file(path: &Path, canonical_root: &str) -> Option<ScanSnapshot> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);

    let mut header = [0u8; SNAPSHOT_HEADER_LEN];
    reader.read_exact(&mut header).ok()?;
    if &header[0..4] != SNAPSHOT_MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(header[4..8].try_into().ok()?);
    if version != SNAPSHOT_SCHEMA_VERSION && version != 8 {
        return None;
    }
    let flags = u32::from_le_bytes(header[8..12].try_into().ok()?);
    if flags != SNAPSHOT_FLAG_LZ4 {
        return None;
    }

    let decoder = FrameDecoder::new(reader);
    // Version 8 has identical fields up to the appended clone index.
    let mut snap: ScanSnapshot = if version == 8 {
        let empty = bincode::serialize(&crate::clones::CloneIndex::default()).ok()?;
        bincode::deserialize_from(decoder.chain(empty.as_slice())).ok()?
    } else {
        bincode::deserialize_from(decoder).ok()?
    };
    if snap.schema_version != version {
        return None;
    }
    snap.schema_version = SNAPSHOT_SCHEMA_VERSION;
    if snap.root_path != canonical_root {
        return None;
    }
    Some(snap)
}

pub fn load_snapshot(cache_dir: &Path, root_path: &Path) -> Option<ScanSnapshot> {
    let canonical = fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    let canonical_str = canonical.display().to_string();
    let target = snapshot_file_for_root(cache_dir, root_path);
    if target.exists() {
        return load_snapshot_from_file(&target, &canonical_str);
    }
    let legacy = legacy_snapshot_file_for_root(cache_dir, root_path);
    if legacy != target {
        return load_snapshot_from_file(&legacy, &canonical_str);
    }
    None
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
        clones: Default::default(),
        hardlink_owners: vec![],
        dataless_file_count: 0,
        file_categories: vec![],
        cancelled: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_write_preserves_previous_cache_and_cleans_temp() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("sample.bin");
        fs::write(&target, b"original").unwrap();
        let result = write_cache_atomically(&target, |mut file| {
            file.write_all(b"partial").unwrap();
            Err("interrupted".to_string())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }
}
