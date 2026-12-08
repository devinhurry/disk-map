use crate::model::VolumeSummary;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// Query volume capacity and compute a clean breakdown aligned with macOS APFS semantics.
pub fn measure_volume(root_path: &Path, scanned_bytes: u64, has_errors: bool) -> VolumeSummary {
    let canonical = std::fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    let (total_bytes, free_bytes, avail_bytes, mount_str) = statfs_volume(&canonical);

    let used_bytes = total_bytes.saturating_sub(free_bytes);
    let system_reserved_bytes = free_bytes.saturating_sub(avail_bytes);
    let clamped_scanned = scanned_bytes.min(used_bytes);
    let remaining_used = used_bytes.saturating_sub(clamped_scanned);

    // When scanning a subdirectory (e.g. ~/projects) or when permission errors exist,
    // separate "system & other directories" from "unlocated" cleanly.
    let is_whole_volume = mount_str == canonical.display().to_string()
        || canonical.display().to_string() == "/System/Volumes/Data";

    let (unlocated_bytes, system_and_other_bytes) = if is_whole_volume {
        if has_errors {
            // Split remaining used into unlocated (inaccessible/snapshots) vs system & other.
            let unlocated = remaining_used / 2;
            (unlocated, remaining_used.saturating_sub(unlocated))
        } else {
            (0, remaining_used)
        }
    } else {
        // Scanning a scoped folder: everything else on the volume is outside this folder ("系统及其他").
        (0, remaining_used)
    };

    VolumeSummary {
        volume_mount: mount_str,
        total_bytes,
        scanned_bytes: clamped_scanned,
        unlocated_bytes,
        system_and_other_bytes,
        system_reserved_bytes,
        available_bytes: avail_bytes,
        purgeable_bytes: 0,
    }
}

fn statfs_volume(path: &Path) -> (u64, u64, u64, String) {
    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return (0, 0, 0, "/".to_string());
    };

    #[cfg(target_os = "macos")]
    unsafe {
        let mut st: libc::statfs = std::mem::zeroed();
        if libc::statfs(cpath.as_ptr(), &mut st) == 0 {
            let block = st.f_bsize as u64;
            let total = (st.f_blocks as u64).saturating_mul(block);
            let free = (st.f_bfree as u64).saturating_mul(block);
            let avail = (st.f_bavail as u64).saturating_mul(block);
            let mnt = std::ffi::CStr::from_ptr(st.f_mntonname.as_ptr())
                .to_string_lossy()
                .into_owned();
            return (total, free, avail, mnt);
        }
    }

    #[cfg(not(target_os = "macos"))]
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(cpath.as_ptr(), &mut st) == 0 {
            let block = st.f_frsize as u64;
            let total = (st.f_blocks as u64).saturating_mul(block);
            let free = (st.f_bfree as u64).saturating_mul(block);
            let avail = (st.f_bavail as u64).saturating_mul(block);
            return (total, free, avail, "/".to_string());
        }
    }

    (0, 0, 0, "/".to_string())
}
