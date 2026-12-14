use crate::model::ScanSnapshot;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Serialize, Deserialize)]
pub struct DeletePreview {
    pub token: String,
    pub path: PathBuf,
    pub name: String,
    pub directory: bool,
    pub allocated_bytes: u64,
    pub fingerprint: u64,
    pub created: i64,
    pub files: u64,
    pub logical_bytes: u64,
    pub sparse: u64,
    pub hardlinked: u64,
}

type TargetDigest = (u64, Vec<(u64, u64)>, [u64; 4]);

fn digest(path: &Path) -> Result<TargetDigest, String> {
    let started = Instant::now();
    let device = std::fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .dev();
    let mut stats = [0u64; 4];
    let mut todo = vec![path.to_path_buf()];
    let mut hash = DefaultHasher::new();
    let mut identities = vec![];
    while let Some(path) = todo.pop() {
        if started.elapsed().as_secs() >= 25 {
            return Err(format!("Timed out checking {}", path.display()));
        }
        let m = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if m.dev() != device {
            return Err("Target contains another mounted volume".into());
        }
        (
            &path,
            m.dev(),
            m.ino(),
            m.size(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
            m.mode(),
        )
            .hash(&mut hash);
        identities.push((m.dev(), m.ino()));
        if m.is_file() {
            stats[0] += 1;
            stats[1] = stats[1].saturating_add(m.size());
            stats[2] += u64::from(m.size() > m.blocks().saturating_mul(512));
            stats[3] += u64::from(m.nlink() > 1);
        }
        if m.is_dir() {
            let mut children = std::fs::read_dir(&path)
                .map_err(|e| e.to_string())?
                .map(|e| e.map(|e| e.path()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            children.sort();
            todo.extend(children);
        }
    }
    Ok((hash.finish(), identities, stats))
}
fn check_handles(identities: &[(u64, u64)]) -> Result<(), String> {
    let wanted: std::collections::HashSet<_> = identities.iter().copied().collect();
    let output = crate::process::output("/usr/sbin/lsof", &["-nP", "-F0pftDi"], 15)?;
    let mut dev = None;
    let mut ino = None;
    for raw in output.split(|b| *b == 0) {
        let field = String::from_utf8_lossy(raw);
        let field = field.trim_start_matches('\n');
        if field.starts_with('f') || field.starts_with('p') {
            dev = None;
            ino = None;
        }
        if let Some(value) = field.strip_prefix('D') {
            dev = u64::from_str_radix(value.trim_start_matches("0x"), 16).ok();
        }
        if let Some(value) = field.strip_prefix('i') {
            ino = value.parse::<u64>().ok();
        }
        if let (Some(d), Some(i)) = (dev, ino) {
            if wanted.contains(&(d, i)) {
                return Err("Target is in use. Close it before deleting.".into());
            }
        }
    }
    Ok(())
}
fn validate(snapshot: &ScanSnapshot, path: &Path) -> Result<(), String> {
    if !path.is_absolute() || !path.starts_with(&snapshot.root_path) {
        return Err("Target is outside the current scan".into());
    }
    let parent = path.parent().ok_or("Cannot resolve target parent")?;
    if std::fs::canonicalize(parent).map_err(|e| e.to_string())? != parent {
        return Err("Parent path changed or is a symbolic link".into());
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.is_dir()
        && std::fs::symlink_metadata(parent)
            .map_err(|e| e.to_string())?
            .dev()
            != meta.dev()
    {
        return Err("Unmount this volume before deleting its mount point".into());
    }
    Ok(())
}
pub fn prepare(snapshot: &ScanSnapshot, path: &Path) -> Result<DeletePreview, String> {
    validate(snapshot, path)?;
    let allocated = if let Some(id) = snapshot.find_node_by_path(&path.to_string_lossy()) {
        let node = &snapshot.nodes[id as usize];
        let metadata = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if !node.alive || metadata.dev() != node.dev || metadata.ino() != node.ino {
            return Err("Target was replaced since scanning; refresh it before deleting".into());
        }
        node.total_allocated_bytes
    } else {
        let parent = path.parent().ok_or("Missing parent")?;
        let id = snapshot
            .find_node_by_path(&parent.to_string_lossy())
            .ok_or("Target is not in the saved map")?;
        snapshot.nodes[id as usize]
            .top_files
            .iter()
            .find(|f| Some(f.name.as_ref()) == path.file_name())
            .ok_or("Target is not in the saved map")?
            .allocated_bytes
    };
    let (fingerprint, identities, stats) = digest(path)?;
    check_handles(&identities)?;
    let mut random = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .map_err(|e| e.to_string())?
        .read_exact(&mut random)
        .map_err(|e| e.to_string())?;
    Ok(DeletePreview {
        token: random.iter().map(|v| format!("{v:02x}")).collect(),
        path: path.to_path_buf(),
        name: path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".into()),
        directory: path.is_dir(),
        allocated_bytes: allocated,
        fingerprint,
        created: crate::macos_scan::unix_now(),
        files: stats[0],
        logical_bytes: stats[1],
        sparse: stats[2],
        hardlinked: stats[3],
    })
}
pub fn execute(
    snapshot: &ScanSnapshot,
    preview: &DeletePreview,
    confirmation: &str,
    permanent: bool,
) -> Result<(), String> {
    if crate::macos_scan::unix_now() - preview.created > 300 {
        return Err("Confirmation expired; select the item again".into());
    }
    if preview.directory && confirmation != preview.name {
        return Err("Type the complete directory name".into());
    }
    validate(snapshot, &preview.path)?;
    let (fingerprint, identities, _) = digest(&preview.path)?;
    if fingerprint != preview.fingerprint {
        return Err("Target changed since confirmation; select it again".into());
    }
    check_handles(&identities)?;
    if permanent {
        if std::fs::symlink_metadata(&preview.path)
            .map_err(|e| e.to_string())?
            .is_dir()
        {
            std::fs::remove_dir_all(&preview.path).map_err(|e| e.to_string())?;
        } else {
            std::fs::remove_file(&preview.path).map_err(|e| e.to_string())?;
        }
    } else {
        trash::delete(&preview.path).map_err(|e| e.to_string())?;
    }
    Ok(())
}
