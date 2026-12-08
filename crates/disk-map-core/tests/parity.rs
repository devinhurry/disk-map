use disk_map_core::{
    apply_path_removed, run_full_scan, run_incremental_scan, ScanOptions, ScanSnapshot,
};
use disk_map_core::{
    deletion,
    snapshot::{from_live_preview, load_latest, load_snapshot, save_snapshot},
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{atomic::AtomicBool, Arc};
use tempfile::TempDir;

fn scan(root: &Path) -> ScanSnapshot {
    run_full_scan(
        root,
        &ScanOptions {
            summarize_small: false,
            ..Default::default()
        },
        |_| {},
    )
    .unwrap()
}
fn root(snapshot: &ScanSnapshot) -> PathBuf {
    PathBuf::from(&snapshot.root_path)
}
fn write(path: &Path) {
    fs::write(path, vec![7; 8192]).unwrap();
}

#[test]
fn latest_cache_replaces_other_roots_and_preserves_cancelled_results() {
    let first = TempDir::new().unwrap();
    let second = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    write(&first.path().join("one"));
    write(&second.path().join("two"));
    let one = scan(first.path());
    save_snapshot(cache.path(), &one).unwrap();
    let mut two = scan(second.path());
    two.cancelled = true;
    two.nodes[0].complete = false;
    save_snapshot(cache.path(), &two).unwrap();
    assert!(load_snapshot(cache.path(), first.path()).is_none());
    let latest = load_latest(cache.path()).unwrap();
    assert_eq!(latest.root_path, two.root_path);
    assert!(latest.cancelled);
}

#[test]
fn cancellation_is_not_recorded_as_complete() {
    let fixture = TempDir::new().unwrap();
    write(&fixture.path().join("file"));
    let stopped = run_full_scan(
        fixture.path(),
        &ScanOptions {
            cancel: Some(Arc::new(AtomicBool::new(true))),
            ..Default::default()
        },
        |_| {},
    )
    .unwrap();
    assert!(stopped.cancelled);
    assert!(!stopped.nodes[0].complete);
}

#[test]
fn sparse_file_logical_size_is_separate_from_allocated_size() {
    let fixture = TempDir::new().unwrap();
    let file = fs::File::create(fixture.path().join("sparse")).unwrap();
    file.set_len(32 * 1024 * 1024).unwrap();
    drop(file);
    let snap = scan(fixture.path());
    assert_eq!(snap.logical_size(0), Some(32 * 1024 * 1024));
    assert!(snap.nodes[0].total_allocated_bytes < 32 * 1024 * 1024);
    let volume =
        disk_map_core::measure_volume(fixture.path(), snap.nodes[0].total_allocated_bytes, false);
    let view = snap.build_view(0, 2, volume);
    assert_eq!(view.current_logical_bytes, Some(32 * 1024 * 1024));
}

#[test]
fn replaced_root_and_changed_volume_identity_do_not_reuse_cache() {
    let fixture = TempDir::new().unwrap();
    let folder = fixture.path().join("folder");
    fs::create_dir(&folder).unwrap();
    write(&folder.join("old"));
    let mut snap = scan(&folder);
    let old_ino = snap.nodes[0].ino;
    fs::rename(&folder, fixture.path().join("old-folder")).unwrap();
    fs::create_dir(&folder).unwrap();
    write(&folder.join("new"));
    run_incremental_scan(
        &mut snap,
        &ScanOptions {
            summarize_small: false,
            ..Default::default()
        },
        |_| {},
    )
    .unwrap();
    assert_ne!(snap.nodes[0].ino, old_ino);
    assert_eq!(snap.nodes[0].top_files[0].name, "new");
    snap.volume_uuid = Some([99; 16]);
    run_incremental_scan(
        &mut snap,
        &ScanOptions {
            summarize_small: false,
            ..Default::default()
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(
        snap.volume_uuid,
        disk_map_core::identity::volume_uuid(&folder)
    );
}

#[test]
fn deleting_a_retained_file_only_subtracts_its_cached_contribution() {
    let fixture = TempDir::new().unwrap();
    write(&fixture.path().join("selected"));
    write(&fixture.path().join("sibling"));
    let mut snap = scan(fixture.path());
    let selected = root(&snap).join("selected");
    let sibling = root(&snap).join("sibling");
    let amount = snap.nodes[0]
        .top_files
        .iter()
        .find(|f| f.name == "selected")
        .unwrap()
        .allocated_bytes;
    let before = snap.nodes[0].total_allocated_bytes;
    // An unrelated on-disk change must not be picked up by an implicit parent scan.
    fs::write(&sibling, vec![8; 1024 * 1024]).unwrap();
    fs::remove_file(&selected).unwrap();
    apply_path_removed(&mut snap, &selected);
    assert_eq!(snap.nodes[0].total_allocated_bytes, before - amount);
    assert_eq!(
        snap.nodes[0]
            .top_files
            .iter()
            .find(|f| f.name == "sibling")
            .unwrap()
            .allocated_bytes,
        amount
    );
}

#[test]
fn directory_delete_requires_name_and_rechecks_changed_contents() {
    let fixture = TempDir::new().unwrap();
    fs::create_dir(fixture.path().join("target")).unwrap();
    write(&fixture.path().join("target/file"));
    let snap = scan(fixture.path());
    let target = root(&snap).join("target");
    let preview = deletion::prepare(&snap, &target).unwrap();
    assert!(deletion::execute(&snap, &preview, "wrong", true).is_err());
    assert!(target.exists());
    fs::write(target.join("new"), b"changed").unwrap();
    assert!(deletion::execute(&snap, &preview, "target", true).is_err());
    assert!(target.exists());
    let fresh = deletion::prepare(&snap, &target).unwrap();
    deletion::execute(&snap, &fresh, "target", true).unwrap();
    assert!(!target.exists());
    assert!(deletion::execute(&snap, &fresh, "target", true).is_err());
}

#[test]
fn deleting_the_scan_root_clears_latest_map() {
    let fixture = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    write(&fixture.path().join("file"));
    let mut snap = scan(fixture.path());
    let path = root(&snap);
    let preview = deletion::prepare(&snap, &path).unwrap();
    deletion::execute(&snap, &preview, &preview.name, true).unwrap();
    apply_path_removed(&mut snap, &path);
    assert!(!snap.nodes[0].alive);
    assert_eq!(snap.nodes[0].total_allocated_bytes, 0);
    save_snapshot(cache.path(), &snap).unwrap();
    assert!(load_latest(cache.path()).is_none());
}

#[test]
fn live_preview_roundtrip_stays_partial_and_preserves_observed_totals() {
    let fixture = TempDir::new().unwrap();
    fs::create_dir(fixture.path().join("child")).unwrap();
    let path = fs::canonicalize(fixture.path()).unwrap();
    let preview = disk_map_core::LiveScanPreview {
        root_path: path.display().to_string(),
        root_name: "fixture".into(),
        root_self_bytes: 4096,
        total_allocated_bytes: 12288,
        total_dirs: 3,
        total_files: 4,
        error_count: 0,
        elapsed_ms: 500,
        children: vec![disk_map_core::LiveTopEntry {
            node_id: 7,
            name: "child".into(),
            path: path.join("child").display().to_string(),
            allocated_bytes: 8192,
            file_count: 3,
            dir_count: 1,
            aggregated: false,
        }],
        root_top_files: vec![],
    };
    let snap = from_live_preview(&preview, false, true).unwrap();
    assert!(snap.cancelled);
    assert!(!snap.nodes[0].complete);
    assert_eq!(snap.nodes[0].total_allocated_bytes, 12288);
    assert_eq!(snap.nodes[0].total_file_count, 4);
    assert_eq!(snap.fsevent_id, 0);
    let cache = TempDir::new().unwrap();
    save_snapshot(cache.path(), &snap).unwrap();
    assert!(load_latest(cache.path()).unwrap().cancelled);
}

#[test]
fn subtree_stop_keeps_cursor_and_requires_revalidation() {
    let fixture = TempDir::new().unwrap();
    fs::create_dir(fixture.path().join("child")).unwrap();
    write(&fixture.path().join("child/file"));
    let mut snap = scan(fixture.path());
    let before = snap.fsevent_id;
    let child = root(&snap).join("child");
    let stop = AtomicBool::new(true);
    disk_map_core::refresh_subtree_cancellable(&mut snap, &child, Some(&stop)).unwrap();
    assert!(snap.cancelled);
    assert!(!snap.nodes[0].complete);
    assert_eq!(snap.fsevent_id, before);
}

#[test]
fn repairing_a_child_restores_parent_completeness() {
    let fixture = TempDir::new().unwrap();
    fs::create_dir(fixture.path().join("child")).unwrap();
    write(&fixture.path().join("child/file"));
    let mut snap = scan(fixture.path());
    let child = root(&snap).join("child");
    let id = snap.find_node_by_path(&child.to_string_lossy()).unwrap();
    snap.nodes[id as usize].self_complete = false;
    snap.recompute_to_root(id);
    assert!(!snap.nodes[0].complete);
    let cursor = snap.fsevent_id;
    disk_map_core::refresh_subtree(&mut snap, &child).unwrap();
    assert!(snap.nodes[0].complete);
    assert_eq!(snap.fsevent_id, cursor);
}

#[test]
fn repeated_subtree_refresh_retains_hardlink_ownership() {
    let fixture = TempDir::new().unwrap();
    fs::create_dir(fixture.path().join("first")).unwrap();
    fs::create_dir(fixture.path().join("second")).unwrap();
    write(&fixture.path().join("first/file"));
    fs::hard_link(
        fixture.path().join("first/file"),
        fixture.path().join("second/file"),
    )
    .unwrap();
    let mut snap = scan(fixture.path());
    let total = snap.nodes[0].total_allocated_bytes;
    for _ in 0..3 {
        for name in ["first", "second"] {
            let path = root(&snap).join(name);
            disk_map_core::refresh_subtree(&mut snap, &path).unwrap();
            assert_eq!(snap.nodes[0].total_allocated_bytes, total);
        }
    }
    let ino =
        std::os::unix::fs::MetadataExt::ino(&fs::metadata(root(&snap).join("first/file")).unwrap());
    assert_eq!(
        snap.hardlink_owners
            .iter()
            .filter(|(i, _)| *i == ino)
            .count(),
        1
    );
}

#[test]
fn volume_fallback_preserves_unknown_space_without_guessing_system_share() {
    let fixture = TempDir::new().unwrap();
    let volume = disk_map_core::measure_volume_with_ledger(fixture.path(), 4096, true, None);
    assert_eq!(volume.system_and_other_bytes, 0);
    assert_eq!(
        volume.scanned_bytes
            + volume.unlocated_bytes
            + volume.available_bytes
            + volume.system_reserved_bytes,
        volume.total_bytes
    );
}
