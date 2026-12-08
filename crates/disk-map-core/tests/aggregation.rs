use disk_map_core::{
    apply_path_removed, expand_directory, load_snapshot, measure_volume, refresh_subtree,
    run_full_scan, run_incremental_scan, save_snapshot, ScanOptions, ScanSnapshot,
};
use std::fs::{self, File};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use tempfile::TempDir;

fn write(path: &Path) {
    fs::write(path, vec![0xAB; 8192]).unwrap();
}

fn id(snapshot: &ScanSnapshot, relative: &str) -> u32 {
    snapshot
        .find_node_by_path(
            &Path::new(&snapshot.root_path)
                .join(relative)
                .to_string_lossy(),
        )
        .unwrap()
}

fn totals(snapshot: &ScanSnapshot) -> (u64, u64, u64) {
    let root = &snapshot.nodes[0];
    (
        root.total_allocated_bytes,
        root.total_file_count,
        root.total_dir_count,
    )
}

#[test]
fn grouping_preserves_totals_hardlinks_and_symlink_exclusions() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    fs::create_dir_all(root.join("node_modules/pkg/deep")).unwrap();
    fs::create_dir_all(root.join("normal")).unwrap();
    write(&root.join("normal/shared"));
    fs::hard_link(
        root.join("normal/shared"),
        root.join("node_modules/pkg/shared"),
    )
    .unwrap();
    write(&root.join("node_modules/pkg/deep/file"));
    symlink(root, root.join("node_modules/loop")).unwrap();

    let grouped = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
    let detailed = run_full_scan(
        root,
        &ScanOptions {
            summarize_small_files: false,
            ..Default::default()
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(totals(&grouped), totals(&detailed));
    assert!(grouped.nodes.len() < detailed.nodes.len());
    assert_eq!(grouped.hardlink_dedup_count, 1);
    assert_eq!(grouped.skipped_symlinks, 1);
    let node = &grouped.nodes[id(&grouped, "node_modules") as usize];
    assert!(node.summary.is_some());
    assert!(node.children.is_empty() && node.top_files.is_empty());

    let cache = TempDir::new().unwrap();
    save_snapshot(cache.path(), &grouped).unwrap();
    let loaded = load_snapshot(cache.path(), root).unwrap();
    assert_eq!(totals(&loaded), totals(&grouped));
    assert!(loaded.nodes[id(&loaded, "node_modules") as usize]
        .summary
        .is_some());
    let view = loaded.build_view(0, 3, measure_volume(root, totals(&loaded).0, false));
    assert!(view
        .direct_rows
        .iter()
        .any(|row| row.name == "node_modules" && row.aggregated));
}

#[test]
fn dense_directories_are_detected_without_collapsing_mixed_large_files() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    fs::create_dir_all(root.join("dense/inner")).unwrap();
    fs::create_dir_all(root.join("mixed/inner")).unwrap();
    write(&root.join("dense/inner/file"));
    for i in 0..1000 {
        fs::write(root.join(format!("dense/{i}")), b"small fixture").unwrap();
        let file = File::create(root.join(format!("mixed/{i}"))).unwrap();
        // Sparse files keep this test small while exercising logical-size classification.
        file.set_len(if i < 900 { 16 } else { 256 * 1024 }).unwrap();
    }
    let grouped = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
    assert!(grouped.nodes[id(&grouped, "dense") as usize]
        .summary
        .is_some());
    assert!(grouped.nodes[id(&grouped, "mixed") as usize]
        .summary
        .is_none());
    assert!(grouped
        .find_node_by_path(
            &Path::new(&grouped.root_path)
                .join("dense/inner")
                .to_string_lossy()
        )
        .is_none());
    let detailed = run_full_scan(
        root,
        &ScanOptions {
            summarize_small_files: false,
            ..Default::default()
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(totals(&grouped), totals(&detailed));
}

#[test]
fn opening_and_refreshing_grouped_directories_preserves_ids_and_other_branches() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    fs::create_dir_all(root.join(".git/objects/deep")).unwrap();
    fs::create_dir_all(root.join("other")).unwrap();
    write(&root.join(".git/objects/deep/file"));
    write(&root.join("other/file"));
    let mut snapshot = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
    let git_id = id(&snapshot, ".git");
    let other_id = id(&snapshot, "other");
    let initial = totals(&snapshot);
    let baseline = snapshot.fsevent_id;
    expand_directory(&mut snapshot, git_id).unwrap();
    assert!(snapshot.nodes[git_id as usize].summary.is_none());
    assert_eq!(id(&snapshot, ".git"), git_id);
    assert_eq!(id(&snapshot, "other"), other_id);
    assert_eq!(snapshot.fsevent_id, baseline);
    assert_eq!(totals(&snapshot), initial);
    assert!(!snapshot.nodes[git_id as usize].children.is_empty());

    write(&root.join(".git/objects/new"));
    refresh_subtree(&mut snapshot, &root.join(".git")).unwrap();
    assert!(snapshot.nodes[git_id as usize].summary.is_some());
    assert_eq!(id(&snapshot, "other"), other_id);
    assert_eq!(snapshot.nodes[0].total_file_count, initial.1 + 1);
    fs::remove_dir_all(root.join(".git")).unwrap();
    let removed = Path::new(&snapshot.root_path).join(".git");
    apply_path_removed(&mut snapshot, &removed);
    assert_eq!(snapshot.nodes[0].total_file_count, 1);
    assert_eq!(id(&snapshot, "other"), other_id);
}

#[test]
fn nested_events_update_grouped_owner_and_unchanged_refresh_reuses_it() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    fs::create_dir_all(root.join("node_modules/pkg/deep")).unwrap();
    write(&root.join("node_modules/pkg/deep/file"));
    let mut snapshot = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
    let owner = id(&snapshot, "node_modules");
    let count = snapshot.nodes.len();
    write(&root.join("node_modules/pkg/deep/new"));
    write(&root.join("node_modules/pkg/new"));
    std::thread::sleep(std::time::Duration::from_millis(300));
    run_incremental_scan(&mut snapshot, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(snapshot.nodes.len(), count);
    assert_eq!(id(&snapshot, "node_modules"), owner);
    assert_eq!(snapshot.nodes[0].total_file_count, 3);
    let before = totals(&snapshot);
    run_incremental_scan(&mut snapshot, &ScanOptions::default(), |_| {}).unwrap();
    assert_eq!(totals(&snapshot), before);
    assert_eq!(snapshot.nodes.len(), count);
    assert_eq!(snapshot.last_dirty_dirs, 0);

    // Opting out must expand an existing grouped cache even without a new event.
    run_incremental_scan(
        &mut snapshot,
        &ScanOptions {
            summarize_small_files: false,
            ..Default::default()
        },
        |_| {},
    )
    .unwrap();
    assert!(snapshot.nodes.iter().all(|node| node.summary.is_none()));
    assert_eq!(totals(&snapshot), before);
}

#[test]
fn permission_errors_inside_summary_stay_incomplete() {
    let fixture = TempDir::new().unwrap();
    let locked = fixture.path().join("node_modules/pkg/locked");
    fs::create_dir_all(&locked).unwrap();
    write(&locked.join("file"));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let snapshot = run_full_scan(fixture.path(), &ScanOptions::default(), |_| {}).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!snapshot.nodes[0].complete);
    assert!(!snapshot.nodes[id(&snapshot, "node_modules") as usize].complete);
    assert!(snapshot
        .errors
        .iter()
        .any(|error| error.path.ends_with("/pkg/locked")));
}

#[test]
fn expanding_a_group_does_not_recount_hardlinks_owned_outside_it() {
    let fixture = TempDir::new().unwrap();
    let root = fixture.path();
    fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
    write(&root.join("outside"));
    fs::hard_link(root.join("outside"), root.join("node_modules/pkg/shared")).unwrap();
    write(&root.join("node_modules/pkg/local"));
    fs::hard_link(
        root.join("node_modules/pkg/local"),
        root.join("node_modules/pkg/alias"),
    )
    .unwrap();
    let mut snapshot = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
    let initial = totals(&snapshot);
    let owner = id(&snapshot, "node_modules");
    expand_directory(&mut snapshot, owner).unwrap();
    assert_eq!(totals(&snapshot), initial);
    refresh_subtree(&mut snapshot, &root.join("node_modules")).unwrap();
    assert_eq!(totals(&snapshot), initial);
}
