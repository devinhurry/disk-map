use crate::model::{ScanSnapshot, SNAPSHOT_SCHEMA_VERSION};
use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{BufReader, BufWriter, Seek};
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
    }

    fs::rename(&tmp, &target).map_err(|e| format!("提交快照失败: {}", e))?;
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
