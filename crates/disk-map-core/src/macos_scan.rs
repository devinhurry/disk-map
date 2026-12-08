use crate::model::{
    AccessError, DirNode, DirectorySummary, FileEntry, ScanMode, ScanProgress, ScanSnapshot,
    MAX_TOP_FILES_PER_DIR, SNAPSHOT_SCHEMA_VERSION,
};
use crossbeam_deque::{Injector, Steal, Worker};
use rustc_hash::FxHashSet;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub threads: usize,
    pub cancel: Option<Arc<AtomicBool>>,
    pub summarize_small_files: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        Self {
            threads: cores.clamp(4, 8),
            cancel: None,
            summarize_small_files: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RawSubdir {
    pub name: String,
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
    pub mtime_secs: i64,
}

#[derive(Debug, Clone)]
pub struct DirDirectScan {
    pub self_allocated_bytes: u64,
    pub direct_file_count: u32,
    pub small_file_count: u32,
    pub top_files: Vec<FileEntry>,
    pub subdirs: Vec<RawSubdir>,
    pub errors: Vec<AccessError>,
    pub skipped_other_volumes: u64,
    pub skipped_symlinks: u64,
    pub hardlink_dedup_count: u64,
    pub complete: bool,
    pub summary: Option<DirectorySummary>,
    pub hardlinks: Vec<((u64, u64), bool)>,
}

#[cfg(target_os = "macos")]
mod macos_bulk {
    use super::*;
    use std::ffi::CStr;

    const ATTR_BIT_MAP_COUNT: u16 = 5;
    const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
    const ATTR_CMN_NAME: u32 = 0x0000_0001;
    const ATTR_CMN_DEVID: u32 = 0x0000_0002;
    const ATTR_CMN_OBJTYPE: u32 = 0x0000_0008;
    const ATTR_CMN_MODTIME: u32 = 0x0000_0400;
    const ATTR_CMN_FILEID: u32 = 0x0200_0000;
    const ATTR_CMN_ERROR: u32 = 0x2000_0000;

    const ATTR_FILE_LINKCOUNT: u32 = 0x0000_0001;
    const ATTR_FILE_ALLOCSIZE: u32 = 0x0000_0004;
    const ATTR_FILE_DATALENGTH: u32 = 0x0000_0200;

    const FSOPT_NOFOLLOW: u64 = 0x1;
    const VREG: u32 = 1;
    const VDIR: u32 = 2;
    const VLNK: u32 = 5;

    #[repr(C)]
    struct AttrList {
        bitmapcount: u16,
        reserved: u16,
        commonattr: u32,
        volattr: u32,
        dirattr: u32,
        fileattr: u32,
        forkattr: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AttributeSet {
        commonattr: u32,
        volattr: u32,
        dirattr: u32,
        fileattr: u32,
        forkattr: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AttrReference {
        data_offset: i32,
        length: u32,
    }

    extern "C" {
        fn getattrlistbulk(
            dirfd: libc::c_int,
            attr_list: *mut AttrList,
            attr_buf: *mut libc::c_void,
            buf_size: libc::size_t,
            options: u64,
        ) -> libc::c_int;
    }

    pub fn scan_dir_entries(
        dir_path: &Path,
        root_dev: u64,
        buf: &mut [u8],
        hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
        visited_dirs: Option<&Mutex<FxHashSet<(u64, u64)>>>,
        collect_files: bool,
    ) -> DirDirectScan {
        let mut out = DirDirectScan {
            self_allocated_bytes: 0,
            direct_file_count: 0,
            small_file_count: 0,
            top_files: Vec::new(),
            subdirs: Vec::new(),
            errors: Vec::new(),
            skipped_other_volumes: 0,
            skipped_symlinks: 0,
            hardlink_dedup_count: 0,
            complete: true,
            summary: None,
            hardlinks: Vec::new(),
        };

        let Ok(cpath) = CString::new(dir_path.as_os_str().as_bytes()) else {
            out.complete = false;
            out.errors.push(AccessError {
                path: dir_path.display().to_string(),
                reason: "invalid_path".to_string(),
                detail: "Path contains interior NUL byte".to_string(),
            });
            return out;
        };

        let fd = unsafe {
            libc::open(
                cpath.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            out.complete = false;
            out.errors.push(AccessError {
                path: dir_path.display().to_string(),
                reason: classify_errno(err.raw_os_error()),
                detail: err.to_string(),
            });
            return out;
        }

        let mut attr_list = AttrList {
            bitmapcount: ATTR_BIT_MAP_COUNT,
            reserved: 0,
            commonattr: ATTR_CMN_RETURNED_ATTRS
                | ATTR_CMN_NAME
                | ATTR_CMN_DEVID
                | ATTR_CMN_OBJTYPE
                | ATTR_CMN_MODTIME
                | ATTR_CMN_FILEID
                | ATTR_CMN_ERROR,
            volattr: 0,
            dirattr: 0,
            fileattr: ATTR_FILE_LINKCOUNT | ATTR_FILE_ALLOCSIZE | ATTR_FILE_DATALENGTH,
            forkattr: 0,
        };

        loop {
            let ret = unsafe {
                getattrlistbulk(
                    fd,
                    &mut attr_list,
                    buf.as_mut_ptr() as *mut libc::c_void,
                    buf.len(),
                    FSOPT_NOFOLLOW,
                )
            };
            if ret < 0 {
                let err = std::io::Error::last_os_error();
                out.complete = false;
                out.errors.push(AccessError {
                    path: dir_path.display().to_string(),
                    reason: classify_errno(err.raw_os_error()),
                    detail: err.to_string(),
                });
                break;
            }
            if ret == 0 {
                break;
            }

            let count = ret as usize;
            let mut offset = 0usize;
            for _ in 0..count {
                if offset + 4 > buf.len() {
                    break;
                }
                let entry_start = offset;
                let entry_len = unsafe {
                    std::ptr::read_unaligned(buf.as_ptr().add(entry_start) as *const u32)
                } as usize;
                if entry_len == 0 || entry_start + entry_len > buf.len() {
                    break;
                }
                offset += entry_len;

                let mut cursor = entry_start + 4;
                if cursor + std::mem::size_of::<AttributeSet>() > entry_start + entry_len {
                    continue;
                }
                let returned = unsafe {
                    std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const AttributeSet)
                };
                cursor += std::mem::size_of::<AttributeSet>();

                let mut name_str: Option<String> = None;
                let mut dev_id: u64 = root_dev;
                let mut obj_type: u32 = 0;
                let mut mtime_secs: i64 = 0;
                let mut file_id: u64 = 0;
                let mut entry_err: u32 = 0;

                if returned.commonattr & ATTR_CMN_NAME != 0 {
                    let ref_pos = cursor;
                    let aref = unsafe {
                        std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const AttrReference)
                    };
                    cursor += std::mem::size_of::<AttrReference>();
                    let name_start = (ref_pos as isize + aref.data_offset as isize) as usize;
                    let name_end = name_start.saturating_add(aref.length as usize);
                    if name_start >= entry_start && name_end <= entry_start + entry_len {
                        let slice = &buf[name_start..name_end];
                        let s = if let Ok(cstr) = CStr::from_bytes_until_nul(slice) {
                            cstr.to_string_lossy().into_owned()
                        } else {
                            String::from_utf8_lossy(slice)
                                .trim_end_matches('\0')
                                .to_string()
                        };
                        name_str = Some(s);
                    }
                }
                if returned.commonattr & ATTR_CMN_DEVID != 0 {
                    let d =
                        unsafe { std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const i32) };
                    dev_id = d as u32 as u64;
                    cursor += 4;
                }
                if returned.commonattr & ATTR_CMN_OBJTYPE != 0 {
                    obj_type =
                        unsafe { std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const u32) };
                    cursor += 4;
                }
                if returned.commonattr & ATTR_CMN_MODTIME != 0 {
                    let ts = unsafe {
                        std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const libc::timespec)
                    };
                    mtime_secs = ts.tv_sec as i64;
                    cursor += std::mem::size_of::<libc::timespec>();
                }
                if returned.commonattr & ATTR_CMN_FILEID != 0 {
                    file_id =
                        unsafe { std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const u64) };
                    cursor += 8;
                }
                if returned.commonattr & ATTR_CMN_ERROR != 0 {
                    entry_err =
                        unsafe { std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const u32) };
                    cursor += 4;
                }

                let mut link_count: u32 = 1;
                let mut alloc_size: u64 = 0;
                let mut data_len: u64 = 0;

                if returned.fileattr & ATTR_FILE_LINKCOUNT != 0 {
                    link_count =
                        unsafe { std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const u32) };
                    cursor += 4;
                }
                if returned.fileattr & ATTR_FILE_ALLOCSIZE != 0 {
                    let v =
                        unsafe { std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const i64) };
                    alloc_size = v.max(0) as u64;
                    cursor += 8;
                }
                if returned.fileattr & ATTR_FILE_DATALENGTH != 0 {
                    let v =
                        unsafe { std::ptr::read_unaligned(buf.as_ptr().add(cursor) as *const i64) };
                    data_len = v.max(0) as u64;
                    let _ = cursor;
                }

                let Some(name) = name_str else {
                    continue;
                };
                if name == "." || name == ".." {
                    continue;
                }

                let child_path = dir_path.join(&name);

                if entry_err != 0 {
                    out.complete = false;
                    let err = std::io::Error::from_raw_os_error(entry_err as i32);
                    out.errors.push(AccessError {
                        path: child_path.display().to_string(),
                        reason: classify_errno(Some(entry_err as i32)),
                        detail: err.to_string(),
                    });
                    continue;
                }

                if dev_id != root_dev {
                    out.skipped_other_volumes += 1;
                    continue;
                }

                match obj_type {
                    VREG => {
                        out.direct_file_count = out.direct_file_count.saturating_add(1);
                        if data_len <= crate::aggregation::SMALL_FILE_BYTES {
                            out.small_file_count = out.small_file_count.saturating_add(1);
                        }
                        if link_count > 1 && file_id != 0 {
                            let mut set = hardlinks.lock().unwrap();
                            let counted = set.insert((dev_id, file_id));
                            out.hardlinks.push(((dev_id, file_id), counted));
                            if !counted {
                                out.hardlink_dedup_count += 1;
                                continue;
                            }
                        }
                        out.self_allocated_bytes =
                            out.self_allocated_bytes.saturating_add(alloc_size);
                        if collect_files {
                            insert_top_file(
                                &mut out.top_files,
                                FileEntry {
                                    name,
                                    allocated_bytes: alloc_size,
                                    logical_bytes: data_len,
                                    mtime_secs,
                                },
                            );
                        }
                    }
                    VDIR => {
                        if let Some(visited) = visited_dirs {
                            if file_id != 0 {
                                let mut v = visited.lock().unwrap();
                                if !v.insert((dev_id, file_id)) {
                                    // Avoid firmlink / directory hardlink cycles.
                                    continue;
                                }
                            }
                        }
                        out.subdirs.push(RawSubdir {
                            name,
                            path: child_path,
                            dev: dev_id,
                            ino: file_id,
                            mtime_secs,
                        });
                    }
                    VLNK => {
                        out.skipped_symlinks += 1;
                    }
                    _ => {}
                }
            }
        }

        unsafe {
            libc::close(fd);
        }

        out.top_files
            .sort_unstable_by(|a, b| b.allocated_bytes.cmp(&a.allocated_bytes));
        out
    }
}

#[cfg(not(target_os = "macos"))]
mod fallback_scan {
    use super::*;
    use std::fs;

    pub fn scan_dir_entries(
        dir_path: &Path,
        root_dev: u64,
        _buf: &mut [u8],
        hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
        visited_dirs: Option<&Mutex<FxHashSet<(u64, u64)>>>,
        collect_files: bool,
    ) -> DirDirectScan {
        let mut out = DirDirectScan {
            self_allocated_bytes: 0,
            direct_file_count: 0,
            small_file_count: 0,
            top_files: Vec::new(),
            subdirs: Vec::new(),
            errors: Vec::new(),
            skipped_other_volumes: 0,
            skipped_symlinks: 0,
            hardlink_dedup_count: 0,
            complete: true,
            summary: None,
            hardlinks: Vec::new(),
        };
        let entries = match fs::read_dir(dir_path) {
            Ok(e) => e,
            Err(err) => {
                out.complete = false;
                out.errors.push(AccessError {
                    path: dir_path.display().to_string(),
                    reason: classify_errno(err.raw_os_error()),
                    detail: err.to_string(),
                });
                return out;
            }
        };
        for entry in entries.flatten() {
            let child_path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let meta = match fs::symlink_metadata(&child_path) {
                Ok(m) => m,
                Err(err) => {
                    out.complete = false;
                    out.errors.push(AccessError {
                        path: child_path.display().to_string(),
                        reason: classify_errno(err.raw_os_error()),
                        detail: err.to_string(),
                    });
                    continue;
                }
            };
            if meta.dev() != root_dev {
                out.skipped_other_volumes += 1;
                continue;
            }
            let ft = meta.file_type();
            if ft.is_symlink() {
                out.skipped_symlinks += 1;
                continue;
            }
            if ft.is_dir() {
                if let Some(visited) = visited_dirs {
                    let mut v = visited.lock().unwrap();
                    if !v.insert((meta.dev(), meta.ino())) {
                        continue;
                    }
                }
                out.subdirs.push(RawSubdir {
                    name,
                    path: child_path,
                    dev: meta.dev(),
                    ino: meta.ino(),
                    mtime_secs: meta.mtime(),
                });
            } else if ft.is_file() {
                out.direct_file_count = out.direct_file_count.saturating_add(1);
                if meta.len() <= crate::aggregation::SMALL_FILE_BYTES {
                    out.small_file_count = out.small_file_count.saturating_add(1);
                }
                if meta.nlink() > 1 {
                    let mut set = hardlinks.lock().unwrap();
                    let counted = set.insert((meta.dev(), meta.ino()));
                    out.hardlinks.push(((meta.dev(), meta.ino()), counted));
                    if !counted {
                        out.hardlink_dedup_count += 1;
                        continue;
                    }
                }
                let alloc = meta.blocks().saturating_mul(512);
                out.self_allocated_bytes = out.self_allocated_bytes.saturating_add(alloc);
                if collect_files {
                    insert_top_file(
                        &mut out.top_files,
                        FileEntry {
                            name,
                            allocated_bytes: alloc,
                            logical_bytes: meta.len(),
                            mtime_secs: meta.mtime(),
                        },
                    );
                }
            }
        }
        out.top_files
            .sort_unstable_by(|a, b| b.allocated_bytes.cmp(&a.allocated_bytes));
        out
    }
}

pub fn scan_single_dir(
    dir_path: &Path,
    root_dev: u64,
    buf: &mut [u8],
    hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
    visited_dirs: Option<&Mutex<FxHashSet<(u64, u64)>>>,
) -> DirDirectScan {
    scan_direct(dir_path, root_dev, buf, hardlinks, visited_dirs, true)
}

pub(crate) fn scan_direct(
    dir_path: &Path,
    root_dev: u64,
    buf: &mut [u8],
    hardlinks: &Mutex<FxHashSet<(u64, u64)>>,
    visited_dirs: Option<&Mutex<FxHashSet<(u64, u64)>>>,
    collect_files: bool,
) -> DirDirectScan {
    #[cfg(target_os = "macos")]
    {
        macos_bulk::scan_dir_entries(
            dir_path,
            root_dev,
            buf,
            hardlinks,
            visited_dirs,
            collect_files,
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        fallback_scan::scan_dir_entries(
            dir_path,
            root_dev,
            buf,
            hardlinks,
            visited_dirs,
            collect_files,
        )
    }
}

fn insert_top_file(list: &mut Vec<FileEntry>, entry: FileEntry) {
    if entry.allocated_bytes == 0 {
        return;
    }
    if list.len() < MAX_TOP_FILES_PER_DIR {
        list.push(entry);
        return;
    }
    if let Some((min_idx, min_item)) = list
        .iter()
        .enumerate()
        .min_by_key(|(_, f)| f.allocated_bytes)
    {
        if entry.allocated_bytes > min_item.allocated_bytes {
            list[min_idx] = entry;
        }
    }
}

fn classify_errno(code: Option<i32>) -> String {
    match code {
        Some(libc::EACCES) | Some(libc::EPERM) => "permission_denied".to_string(),
        Some(libc::ENOENT) => "not_found".to_string(),
        Some(libc::ENOTDIR) => "not_a_directory".to_string(),
        Some(libc::ELOOP) => "symlink_loop".to_string(),
        _ => "io_error".to_string(),
    }
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug)]
struct Job {
    node_id: u32,
    path: PathBuf,
    aggregated: bool,
}

/// Full parallel scan of `root_path` using macOS `getattrlistbulk`.
pub fn scan_full<F>(
    root_path: &Path,
    options: &ScanOptions,
    fsevent_id: u64,
    progress_cb: F,
) -> Result<ScanSnapshot, String>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    let started = Instant::now();
    let canonical = std::fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    let root_meta = std::fs::symlink_metadata(&canonical)
        .map_err(|e| format!("无法访问根目录 {}: {}", canonical.display(), e))?;
    if !root_meta.is_dir() {
        return Err(format!("路径不是目录: {}", canonical.display()));
    }
    let root_dev = root_meta.dev();
    let root_ino = root_meta.ino();
    let root_name = canonical
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| canonical.display().to_string());

    let root_node = DirNode {
        id: 0,
        parent: None,
        name: root_name,
        dev: root_dev,
        ino: root_ino,
        self_allocated_bytes: 0,
        total_allocated_bytes: 0,
        direct_file_count: 0,
        total_file_count: 0,
        total_dir_count: 0,
        mtime_secs: root_meta.mtime(),
        complete: true,
        alive: true,
        children: Vec::new(),
        top_files: Vec::new(),
        summary: None,
        external_hardlinks: Vec::new(),
    };

    let nodes = Arc::new(Mutex::new(vec![root_node]));
    let errors = Arc::new(Mutex::new(Vec::<AccessError>::new()));
    let hardlinks = Arc::new(Mutex::new(FxHashSet::<(u64, u64)>::default()));
    let visited_dirs = Arc::new(Mutex::new({
        let mut s = FxHashSet::default();
        s.insert((root_dev, root_ino));
        s
    }));

    let scanned_dirs = Arc::new(AtomicU64::new(0));
    let scanned_files = Arc::new(AtomicU64::new(0));
    let scanned_bytes = Arc::new(AtomicU64::new(0));
    let error_count = Arc::new(AtomicU64::new(0));
    let skipped_other_volumes = Arc::new(AtomicU64::new(0));
    let skipped_symlinks = Arc::new(AtomicU64::new(0));
    let hardlink_dedup = Arc::new(AtomicU64::new(0));

    let injector = Arc::new(Injector::<Job>::new());
    injector.push(Job {
        node_id: 0,
        path: canonical.clone(),
        aggregated: false,
    });
    let pending = Arc::new(AtomicUsize::new(1));

    let num_workers = options.threads.max(1);
    let mut workers: Vec<Worker<Job>> = (0..num_workers).map(|_| Worker::new_fifo()).collect();
    let stealers: Arc<Vec<_>> = Arc::new(workers.iter().map(|w| w.stealer()).collect());
    let last_emit = Arc::new(Mutex::new(Instant::now()));
    let progress_ref = &progress_cb;

    std::thread::scope(|scope| {
        for _ in 0..num_workers {
            let local = workers.pop().unwrap();
            let injector = Arc::clone(&injector);
            let stealers = Arc::clone(&stealers);
            let pending = Arc::clone(&pending);
            let nodes = Arc::clone(&nodes);
            let errors = Arc::clone(&errors);
            let hardlinks = Arc::clone(&hardlinks);
            let visited_dirs = Arc::clone(&visited_dirs);
            let scanned_dirs = Arc::clone(&scanned_dirs);
            let scanned_files = Arc::clone(&scanned_files);
            let scanned_bytes = Arc::clone(&scanned_bytes);
            let error_count = Arc::clone(&error_count);
            let skipped_other_volumes = Arc::clone(&skipped_other_volumes);
            let skipped_symlinks = Arc::clone(&skipped_symlinks);
            let hardlink_dedup = Arc::clone(&hardlink_dedup);
            let last_emit = Arc::clone(&last_emit);
            let cancel = options.cancel.clone();
            let summarize_small_files = options.summarize_small_files;

            scope.spawn(move || {
                let mut bulk_buf = vec![0u8; 64 * 1024];
                loop {
                    if let Some(ref c) = cancel {
                        if c.load(Ordering::Relaxed) {
                            break;
                        }
                    }

                    let job = local.pop().or_else(|| {
                        loop {
                            match injector.steal_batch_and_pop(&local) {
                                Steal::Success(j) => return Some(j),
                                Steal::Retry => continue,
                                Steal::Empty => break,
                            }
                        }
                        for s in stealers.iter() {
                            loop {
                                match s.steal_batch_and_pop(&local) {
                                    Steal::Success(j) => return Some(j),
                                    Steal::Retry => continue,
                                    Steal::Empty => break,
                                }
                            }
                        }
                        None
                    });

                    let Some(job) = job else {
                        if pending.load(Ordering::Acquire) == 0 {
                            break;
                        }
                        std::thread::yield_now();
                        continue;
                    };

                    let direct = if job.aggregated {
                        scan_direct(
                            &job.path,
                            root_dev,
                            &mut bulk_buf,
                            &hardlinks,
                            Some(&visited_dirs),
                            false,
                        )
                    } else {
                        crate::aggregation::scan_shallow(
                            &job.path,
                            root_dev,
                            &mut bulk_buf,
                            &hardlinks,
                            Some(&visited_dirs),
                            summarize_small_files && job.node_id != 0,
                        )
                    };

                    let (bytes, files) =
                        (direct.self_allocated_bytes, direct.direct_file_count as u64);
                    let dirs_now = scanned_dirs.fetch_add(1, Ordering::Relaxed) + 1;
                    let files_now = scanned_files.fetch_add(files, Ordering::Relaxed) + files;
                    let bytes_now = scanned_bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
                    if direct.skipped_other_volumes > 0 {
                        skipped_other_volumes
                            .fetch_add(direct.skipped_other_volumes, Ordering::Relaxed);
                    }
                    if direct.skipped_symlinks > 0 {
                        skipped_symlinks.fetch_add(direct.skipped_symlinks, Ordering::Relaxed);
                    }
                    if direct.hardlink_dedup_count > 0 {
                        hardlink_dedup.fetch_add(direct.hardlink_dedup_count, Ordering::Relaxed);
                    }

                    if !direct.errors.is_empty() {
                        let added = direct.errors.len() as u64;
                        error_count.fetch_add(added, Ordering::Relaxed);
                        let mut err_guard = errors.lock().unwrap();
                        if err_guard.len() < 10_000 {
                            let remain = 10_000 - err_guard.len();
                            err_guard.extend(direct.errors.into_iter().take(remain));
                        }
                    }

                    let mut new_jobs: Vec<Job> = Vec::with_capacity(direct.subdirs.len());
                    {
                        let mut arena = nodes.lock().unwrap();
                        let aggregated = job.aggregated || direct.summary.is_some();
                        if job.aggregated {
                            let cur = &mut arena[job.node_id as usize];
                            let summary = cur.summary.as_mut().expect("summary owner exists");
                            summary.allocated_bytes = summary
                                .allocated_bytes
                                .saturating_add(direct.self_allocated_bytes);
                            summary.file_count = summary
                                .file_count
                                .saturating_add(direct.direct_file_count as u64);
                            summary.dir_count = summary
                                .dir_count
                                .saturating_add(direct.subdirs.len() as u64);
                            summary.record_hardlinks(&direct.hardlinks);
                            cur.complete &= direct.complete;
                        }
                        let mut child_ids = Vec::with_capacity(direct.subdirs.len());
                        for sub in direct.subdirs {
                            if aggregated {
                                new_jobs.push(Job {
                                    node_id: job.node_id,
                                    path: sub.path,
                                    aggregated: true,
                                });
                                continue;
                            }
                            let cid = arena.len() as u32;
                            arena.push(DirNode {
                                id: cid,
                                parent: Some(job.node_id),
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
                            new_jobs.push(Job {
                                node_id: cid,
                                path: sub.path,
                                aggregated: false,
                            });
                        }
                        if let Some(cur) = arena
                            .get_mut(job.node_id as usize)
                            .filter(|_| !job.aggregated)
                        {
                            cur.self_allocated_bytes = direct.self_allocated_bytes;
                            cur.direct_file_count = direct.direct_file_count;
                            cur.top_files = direct.top_files;
                            cur.summary = direct.summary;
                            cur.complete = direct.complete;
                            cur.children = child_ids;
                        }
                    }

                    if !new_jobs.is_empty() {
                        pending.fetch_add(new_jobs.len(), Ordering::Release);
                        for (idx, nj) in new_jobs.into_iter().enumerate() {
                            // Push first few globally when queue is young so idle workers pick up fast.
                            if idx % 2 == 1 {
                                injector.push(nj);
                            } else {
                                local.push(nj);
                            }
                        }
                    }

                    pending.fetch_sub(1, Ordering::AcqRel);

                    // Emit throttled progress roughly every 120ms.
                    if dirs_now % 64 == 0 {
                        if let Ok(mut last) = last_emit.try_lock() {
                            if last.elapsed().as_millis() >= 120 {
                                *last = Instant::now();
                                progress_ref(ScanProgress {
                                    mode: ScanMode::Full,
                                    scanned_dirs: dirs_now,
                                    scanned_files: files_now,
                                    scanned_bytes: bytes_now,
                                    errors: error_count.load(Ordering::Relaxed),
                                    current_path: job.path.display().to_string(),
                                });
                            }
                        }
                    }
                }
            });
        }
    });

    let mut nodes = Arc::try_unwrap(nodes)
        .map_err(|_| "internal lock error".to_string())?
        .into_inner()
        .unwrap();
    let mut errors = Arc::try_unwrap(errors)
        .map_err(|_| "internal lock error".to_string())?
        .into_inner()
        .unwrap();

    if options
        .cancel
        .as_ref()
        .is_some_and(|flag| flag.load(Ordering::Relaxed))
    {
        for node in &mut nodes {
            node.complete = false;
        }
        errors.push(AccessError {
            path: canonical.display().to_string(),
            reason: "cancelled".to_string(),
            detail: "Scan stopped before all directories were measured".to_string(),
        });
    }

    let mut snapshot = ScanSnapshot {
        schema_version: SNAPSHOT_SCHEMA_VERSION,
        root_path: canonical.display().to_string(),
        root_dev,
        fsevent_id,
        scanned_at_unix: unix_now(),
        last_mode: ScanMode::Full,
        last_duration_ms: started.elapsed().as_millis() as u64,
        last_dirty_dirs: nodes.len(),
        nodes,
        errors,
        skipped_other_volumes: skipped_other_volumes.load(Ordering::Relaxed),
        skipped_symlinks: skipped_symlinks.load(Ordering::Relaxed),
        hardlink_dedup_count: hardlink_dedup.load(Ordering::Relaxed),
    };
    snapshot.recompute_all_totals();
    snapshot.last_duration_ms = started.elapsed().as_millis() as u64;
    Ok(snapshot)
}
