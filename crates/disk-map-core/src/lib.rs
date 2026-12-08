pub mod actions;
pub mod deletion;
pub mod process;
pub mod compat;
pub mod export;
pub mod fsevents;
pub mod identity;
pub mod incremental;
pub mod macos_scan;
pub mod model;
pub mod policy;
pub mod snapshot;
pub mod volume;

pub use actions::{
    inspect_trash_target, move_to_trash, open_full_disk_access_settings, reveal_in_finder,
    ActiveHandle, TrashPreflight,
};
pub use compat::export_disk_audit_compat;
pub use export::render_offline_html;
pub use incremental::{
    apply_path_removed, expand_node_subtree, expand_node_subtree_cancellable, refresh_subtree, refresh_subtree_cancellable, run_full_scan,
    run_full_scan_with_live, run_incremental_scan, run_incremental_scan_with_live,
    MAX_FULL_AGE_SECS,
};
pub use macos_scan::{
    build_live_view_payload, fast_sum_subtree, scan_full, scan_full_with_live, FastSubtreeSummary,
    LiveScanPreview, LiveTopEntry, ScanOptions, ShardedInodeSet,
};
pub use model::{
    AccessError, ApfsContainerLedger, ApfsVolumeEntry, BreadcrumbItem, DeepCulprit, DirNode,
    DiskRowItem, ExcludedEntry, FileEntry, PhysicalLedger, ScanMode, ScanProgress, ScanSnapshot,
    SearchResult, TreeItemKind, TreemapNodeView, ViewPayload, VolumeSummary,
};
pub use policy::{
    canonical_data_path, classify_path_purpose, default_cloud_exclusions,
    is_known_small_file_component, should_aggregate_dir, PathPurpose, DENSE_SMALL_MIN_FILES,
    DENSE_SMALL_RATIO, SMALL_FILE_BYTES,
};
pub use snapshot::{default_cache_dir, load_snapshot, save_snapshot, snapshot_file_for_root};
pub use volume::{
    measure_volume, measure_volume_and_ledger, measure_volume_with_ledger, probe_physical_ledger,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
    use tempfile::TempDir;

    fn write_bytes(path: &std::path::Path, size: usize) {
        let mut f = File::create(path).unwrap();
        let buf = vec![0xABu8; size];
        f.write_all(&buf).unwrap();
        f.sync_all().unwrap();
    }

    #[test]
    fn full_scan_matches_allocated_sizes_and_dedups_hardlinks_and_skips_symlinks() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        let dir_a = root.join("alpha");
        let dir_b = root.join("beta");
        let nested = dir_a.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let f1 = dir_a.join("f1.bin");
        let f2 = nested.join("f2.bin");
        let f3 = dir_b.join("f3.bin");
        write_bytes(&f1, 64 * 1024);
        write_bytes(&f2, 128 * 1024);
        write_bytes(&f3, 32 * 1024);

        // Hardlink to f2 inside dir_b: must only be counted once!
        let hl = dir_b.join("f2_hardlink.bin");
        fs::hard_link(&f2, &hl).unwrap();

        // Symlink to dir_a inside dir_b: must NOT be followed!
        symlink(&dir_a, dir_b.join("loop_link")).unwrap();

        let snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let expected_f1 = fs::symlink_metadata(&f1).unwrap().blocks() * 512;
        let expected_f2 = fs::symlink_metadata(&f2).unwrap().blocks() * 512;
        let expected_f3 = fs::symlink_metadata(&f3).unwrap().blocks() * 512;
        let expected_total = expected_f1 + expected_f2 + expected_f3;

        assert_eq!(snap.nodes[0].total_allocated_bytes, expected_total);
        assert_eq!(snap.skipped_symlinks, 1);
        assert_eq!(snap.hardlink_dedup_count, 1);
        assert!(snap.errors.is_empty());

        // Snapshot round-trip persistence check.
        let cache = TempDir::new().unwrap();
        save_snapshot(cache.path(), &snap).unwrap();
        let loaded = load_snapshot(cache.path(), root).expect("snapshot should reload");
        assert_eq!(
            loaded.nodes[0].total_allocated_bytes,
            snap.nodes[0].total_allocated_bytes
        );
        assert_eq!(loaded.nodes.len(), snap.nodes.len());
    }

    #[test]
    fn handles_unreadable_directory_gracefully() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let ok_dir = root.join("readable");
        let locked = root.join("locked");
        fs::create_dir_all(&ok_dir).unwrap();
        fs::create_dir_all(&locked).unwrap();
        write_bytes(&ok_dir.join("data.bin"), 16 * 1024);
        write_bytes(&locked.join("secret.bin"), 16 * 1024);

        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        // Restore perms so TempDir cleanup succeeds.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

        assert!(!snap.errors.is_empty());
        assert!(!snap.nodes[0].complete);
        assert!(snap.nodes[0].total_allocated_bytes >= 16 * 1024);
    }

    #[test]
    fn incremental_and_subtree_refresh_detect_added_and_deleted_files() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let sub = root.join("work");
        fs::create_dir_all(&sub).unwrap();
        let f1 = sub.join("a.bin");
        write_bytes(&f1, 32 * 1024);

        let mut snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let initial_bytes = snap.nodes[0].total_allocated_bytes;
        assert!(initial_bytes >= 32 * 1024);

        // Add a brand new file and a new nested folder with a file.
        let added_dir = sub.join("new_sub");
        fs::create_dir_all(&added_dir).unwrap();
        let f2 = added_dir.join("big.bin");
        write_bytes(&f2, 256 * 1024);
        let f2_alloc = fs::symlink_metadata(&f2).unwrap().blocks() * 512;

        // Small sleep so macOS FSEvents daemon flushes the event into history.
        std::thread::sleep(std::time::Duration::from_millis(250));
        run_incremental_scan(&mut snap, &ScanOptions::default(), |_| {}).unwrap();
        assert_eq!(snap.nodes[0].total_allocated_bytes, initial_bytes + f2_alloc);

        // Delete the added folder and test targeted subtree refresh.
        fs::remove_dir_all(&added_dir).unwrap();
        refresh_subtree(&mut snap, &sub).unwrap();
        assert_eq!(snap.nodes[0].total_allocated_bytes, initial_bytes);
    }

    #[test]
    fn view_payload_builds_treemap_and_compat_audit() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("big_dir/inner")).unwrap();
        fs::create_dir_all(root.join("small_dir")).unwrap();
        write_bytes(&root.join("big_dir/inner/asset.bin"), 200 * 1024);
        write_bytes(&root.join("small_dir/note.bin"), 16 * 1024);

        let snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let vol = measure_volume(root, snap.nodes[0].total_allocated_bytes, false);
        let view = snap.build_view(0, 3, vol);
        assert_eq!(view.current_node_id, 0);
        assert!(!view.tree.children.is_empty());
        assert_eq!(view.tree.children[0].name, "big_dir / inner");
        assert_eq!(view.tree.children[0].folded_segments, vec!["big_dir", "inner"]);

        let compat = export_disk_audit_compat(&snap, 6, 0, 0);
        assert_eq!(compat.kind, "disk-cleanup-audit");
        assert!(!compat.root_children.is_empty());
    }

    fn max_tree_depth(node: &TreemapNodeView) -> usize {
        if node.children.is_empty() {
            0
        } else {
            1 + node
                .children
                .iter()
                .map(max_tree_depth)
                .max()
                .unwrap_or(0)
        }
    }

    #[test]
    fn single_dominant_chain_folds_with_exact_byte_conservation() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let chain_tail = root.join("a/b/c/d");
        fs::create_dir_all(&chain_tail).unwrap();
        fs::create_dir_all(root.join("other")).unwrap();

        // Dominant tail gets 512 KB total, small skipped file along chain gets 16 KB (~3%).
        write_bytes(&chain_tail.join("x.bin"), 256 * 1024);
        write_bytes(&chain_tail.join("y.bin"), 256 * 1024);
        write_bytes(&root.join("a/tiny.bin"), 16 * 1024);
        write_bytes(&root.join("other/z.bin"), 128 * 1024);

        let snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let snap_root = std::path::Path::new(&snap.root_path);
        let a_id = snap
            .find_node_by_path(&snap_root.join("a").to_string_lossy())
            .unwrap();
        let d_id = snap
            .find_node_by_path(&snap_root.join("a/b/c/d").to_string_lossy())
            .unwrap();

        let vol = measure_volume(root, snap.nodes[0].total_allocated_bytes, false);
        let view = snap.build_view(0, 0, vol);

        // Root itself never folds.
        assert!(view.tree.folded_segments.is_empty());

        let folded = &view.tree.children[0];
        assert_eq!(folded.name, "a / b / c / d");
        assert_eq!(folded.folded_segments, vec!["a", "b", "c", "d"]);
        assert_eq!(folded.node_id, Some(d_id));
        assert_eq!(folded.path, snap.node_path(d_id));
        assert_eq!(folded.allocated_bytes, snap.nodes[a_id as usize].total_allocated_bytes);

        // Exact byte conservation: children of the folded node (including summary for skipped bytes)
        // must sum to head_node.total_allocated_bytes.
        let children_sum: u64 = folded.children.iter().map(|c| c.allocated_bytes).sum();
        assert_eq!(children_sum, folded.allocated_bytes);
        assert!(folded
            .children
            .iter()
            .any(|c| matches!(c.kind, TreeItemKind::Summary)));
    }

    #[test]
    fn auto_depth_expands_beyond_three_levels_on_deep_nested_tree() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // Balanced 50/50 split at each level so no directory folds (>= 92%) and auto-depth expands > 3 levels.
        fs::create_dir_all(root.join("l1_a/l2_a/l3_a/l4_a/l5_a")).unwrap();
        fs::create_dir_all(root.join("l1_a/l2_a/l3_a/l4_a/l5_b")).unwrap();
        fs::create_dir_all(root.join("l1_a/l2_a/l3_a/l4_b")).unwrap();
        fs::create_dir_all(root.join("l1_a/l2_a/l3_b")).unwrap();
        fs::create_dir_all(root.join("l1_a/l2_b")).unwrap();
        fs::create_dir_all(root.join("l1_b")).unwrap();

        write_bytes(&root.join("l1_a/l2_a/l3_a/l4_a/l5_a/leaf1.bin"), 16 * 1024);
        write_bytes(&root.join("l1_a/l2_a/l3_a/l4_a/l5_b/leaf2.bin"), 16 * 1024);
        write_bytes(&root.join("l1_a/l2_a/l3_a/l4_b/pad4.bin"), 32 * 1024);
        write_bytes(&root.join("l1_a/l2_a/l3_b/pad3.bin"), 64 * 1024);
        write_bytes(&root.join("l1_a/l2_b/pad2.bin"), 128 * 1024);
        write_bytes(&root.join("l1_b/pad1.bin"), 256 * 1024);

        let snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let vol = measure_volume(root, snap.nodes[0].total_allocated_bytes, false);

        let auto_view = snap.build_view(0, 0, vol.clone());
        let auto_depth = max_tree_depth(&auto_view.tree);
        assert!(
            auto_depth > 3,
            "expected auto depth mode to expand beyond 3 levels, got {}",
            auto_depth
        );

        let clamped_view = snap.build_view(0, 2, vol);
        assert_eq!(max_tree_depth(&clamped_view.tree), 2);
    }

    #[test]
    fn collect_deep_culprits_skips_passthrough_ancestors_and_deduplicates_overlap() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        fs::create_dir_all(root.join("Library/Developer/Xcode/DerivedData/AppA")).unwrap();
        fs::create_dir_all(root.join("Library/Developer/Xcode/DerivedData/AppB")).unwrap();
        fs::create_dir_all(root.join("Library/Caches/Homebrew")).unwrap();
        fs::create_dir_all(root.join("Downloads")).unwrap();

        write_bytes(
            &root.join("Library/Developer/Xcode/DerivedData/AppA/build.bin"),
            200 * 1024,
        );
        write_bytes(
            &root.join("Library/Developer/Xcode/DerivedData/AppB/build.bin"),
            180 * 1024,
        );
        write_bytes(&root.join("Library/Caches/Homebrew/pkg.tar"), 150 * 1024);
        write_bytes(&root.join("Downloads/installer.dmg"), 250 * 1024);

        let snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let snap_root = std::path::Path::new(&snap.root_path);
        let library_id = snap
            .find_node_by_path(&snap_root.join("Library").to_string_lossy())
            .unwrap();
        let downloads_id = snap
            .find_node_by_path(&snap_root.join("Downloads").to_string_lossy())
            .unwrap();

        let culprits = snap.collect_deep_culprits(0, 6);
        let names: Vec<&str> = culprits.iter().map(|c| c.name.as_str()).collect();

        // Pass-through ancestors skipped; descendants of DerivedData deduplicated.
        assert!(!names.contains(&"Developer"));
        assert!(!names.contains(&"Xcode"));
        assert!(!names.contains(&"Caches"));
        assert!(!names.contains(&"AppA"));
        assert!(!names.contains(&"AppB"));

        assert_eq!(names, vec!["DerivedData", "installer.dmg", "Homebrew"]);
        assert_eq!(
            culprits[0].relative_path,
            "Library/Developer/Xcode/DerivedData"
        );
        assert!(matches!(culprits[0].kind, TreeItemKind::Directory));

        assert_eq!(culprits[1].relative_path, "Downloads/installer.dmg");
        assert!(matches!(culprits[1].kind, TreeItemKind::File));
        assert_eq!(culprits[1].node_id, None);
        assert_eq!(culprits[1].parent_node_id, downloads_id);

        assert_eq!(culprits[2].relative_path, "Library/Caches/Homebrew");

        // Relative paths strip against the queried root_id.
        let lib_culprits = snap.collect_deep_culprits(library_id, 6);
        assert_eq!(lib_culprits[0].name, "DerivedData");
        assert_eq!(lib_culprits[0].relative_path, "Developer/Xcode/DerivedData");
    }

    #[test]
    fn search_nodes_matches_dirs_and_files_multi_token_sorted_and_skips_dead() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        fs::create_dir_all(root.join("Library/Caches/Xcode")).unwrap();
        fs::create_dir_all(root.join("Projects/xcode-demo")).unwrap();
        fs::create_dir_all(root.join("Obsolete/XcodeDead")).unwrap();

        write_bytes(&root.join("Library/Caches/Xcode/index.bin"), 256 * 1024);
        write_bytes(&root.join("Projects/xcode-demo/archive.bin"), 64 * 1024);
        write_bytes(&root.join("Obsolete/XcodeDead/ghost.bin"), 512 * 1024);

        let mut snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let snap_root = std::path::PathBuf::from(&snap.root_path);
        let cache_xcode_id = snap
            .find_node_by_path(&snap_root.join("Library/Caches/Xcode").to_string_lossy())
            .unwrap();
        let caches_id = snap
            .find_node_by_path(&snap_root.join("Library/Caches").to_string_lossy())
            .unwrap();
        let dead_id = snap
            .find_node_by_path(&snap_root.join("Obsolete/XcodeDead").to_string_lossy())
            .unwrap();

        // Mark one matching subtree dead; neither the dir nor its file should appear in search.
        snap.mark_subtree_dead(dead_id);

        // Empty/whitespace query returns empty.
        assert!(snap.search_nodes("   ", 50).is_empty());

        // Single token case-insensitive search matches both dirs and files, sorted by allocated_bytes desc.
        let hits = snap.search_nodes("xcode", 50);
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| !h.path.contains("XcodeDead")));
        assert!(hits
            .windows(2)
            .all(|w| w[0].allocated_bytes >= w[1].allocated_bytes));
        assert!(hits
            .iter()
            .any(|h| matches!(h.kind, TreeItemKind::Directory) && h.node_id == Some(cache_xcode_id)));
        assert!(hits.iter().any(|h| {
            matches!(h.kind, TreeItemKind::File)
                && h.node_id.is_none()
                && h.parent_node_id == cache_xcode_id
                && h.key == format!("file:{}:index.bin", cache_xcode_id)
        }));

        // Multi-token path substring matching narrows to Library/Caches/Xcode and its file.
        let multi = snap.search_nodes("caches index", 50);
        assert_eq!(multi.len(), 1);
        assert!(matches!(multi[0].kind, TreeItemKind::File));
        assert_eq!(multi[0].name, "index.bin");
        assert_eq!(multi[0].node_id, None);
        assert_eq!(multi[0].parent_node_id, cache_xcode_id);
        assert_eq!(multi[0].key, format!("file:{}:index.bin", cache_xcode_id));

        // Verify directory metadata fields on a directory hit.
        let dir_hits = snap.search_nodes("library xcode", 50);
        let dir_hit = dir_hits
            .iter()
            .find(|h| matches!(h.kind, TreeItemKind::Directory))
            .expect("expected directory hit");
        assert_eq!(dir_hit.node_id, Some(cache_xcode_id));
        assert_eq!(dir_hit.parent_node_id, caches_id);
        assert_eq!(dir_hit.key, format!("dir:{}", cache_xcode_id));
        assert!(dir_hit.complete);
    }

    #[test]
    fn scan_full_with_preset_cancel_exits_cleanly_and_marks_cancelled() {
        use std::sync::atomic::AtomicBool;
        use std::sync::Arc;

        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("a/b/c")).unwrap();
        write_bytes(&root.join("a/b/c/data.bin"), 64 * 1024);

        let opts = ScanOptions {
            threads: 4,
            cancel: Some(Arc::new(AtomicBool::new(true))),
            ..ScanOptions::default()
        };
        let snap = macos_scan::scan_full(root, &opts, 0, |_| {}).unwrap();
        assert!(snap.cancelled);
        assert!(!snap.nodes[0].complete);

        let vol = measure_volume(root, snap.nodes[0].total_allocated_bytes, false);
        let view = snap.build_view(0, 3, vol);
        assert!(view.cancelled);
        assert!(!view.current_complete);
    }

    #[test]
    fn small_file_dirs_aggregate_and_expand_on_demand() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        fs::create_dir_all(root.join(".git/objects/pack")).unwrap();
        fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();

        write_bytes(&root.join(".git/objects/pack/pack.bin"), 128 * 1024);
        write_bytes(&root.join("node_modules/pkg/index.js"), 128 * 1024);
        write_bytes(&root.join("src/app.bin"), 128 * 1024);

        let full_opts = ScanOptions {
            summarize_small: false,
            ..ScanOptions::default()
        };
        let snap_full = run_full_scan(root, &full_opts, |_| {}).unwrap();

        let mut snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let snap_root = std::path::PathBuf::from(&snap.root_path);
        let git_id = snap
            .find_node_by_path(&snap_root.join(".git").to_string_lossy())
            .unwrap();
        let nm_id = snap
            .find_node_by_path(&snap_root.join("node_modules").to_string_lossy())
            .unwrap();
        let src_id = snap
            .find_node_by_path(&snap_root.join("src").to_string_lossy())
            .unwrap();

        assert!(snap.nodes[git_id as usize].aggregated);
        assert!(snap.nodes[git_id as usize].fast_summarized);
        assert!(snap.nodes[git_id as usize].children.is_empty());
        assert!(snap.nodes[nm_id as usize].aggregated);
        assert!(snap.nodes[nm_id as usize].fast_summarized);
        assert!(snap.nodes[nm_id as usize].children.is_empty());
        assert!(!snap.nodes[src_id as usize].aggregated);
        assert!(!snap.nodes[src_id as usize].fast_summarized);
        assert!(!snap.nodes[0].aggregated);
        assert!(!snap.nodes[0].fast_summarized);

        // Byte-for-byte parity with summarize_small: false across bytes, file count, and dir count.
        assert_eq!(
            snap.nodes[0].total_allocated_bytes,
            snap_full.nodes[0].total_allocated_bytes
        );
        assert_eq!(
            snap.nodes[0].total_file_count,
            snap_full.nodes[0].total_file_count
        );
        assert_eq!(
            snap.nodes[0].total_dir_count,
            snap_full.nodes[0].total_dir_count
        );

        let vol = measure_volume(root, snap.nodes[0].total_allocated_bytes, false);
        let view = snap.build_view(0, 0, vol.clone());

        let git_tile = view
            .tree
            .children
            .iter()
            .find(|c| c.node_id == Some(git_id))
            .expect(".git tile should exist");
        assert!(git_tile.aggregated);
        assert!(git_tile.children.is_empty());

        let nm_tile = view
            .tree
            .children
            .iter()
            .find(|c| c.node_id == Some(nm_id))
            .expect("node_modules tile should exist");
        assert!(nm_tile.aggregated);
        assert!(nm_tile.children.is_empty());

        // On-demand expand clears fast_summarized & aggregated, populates real child DirNodes,
        // and preserves exact allocated_bytes, file count, and dir count.
        assert!(expand_node_subtree(&mut snap, git_id).unwrap());
        assert!(!snap.nodes[git_id as usize].aggregated);
        assert!(!snap.nodes[git_id as usize].fast_summarized);
        assert!(!snap.nodes[git_id as usize].children.is_empty());
        assert!(snap
            .find_node_by_path(&snap_root.join(".git/objects/pack").to_string_lossy())
            .is_some());
        assert_eq!(
            snap.nodes[0].total_allocated_bytes,
            snap_full.nodes[0].total_allocated_bytes
        );
        assert_eq!(
            snap.nodes[0].total_file_count,
            snap_full.nodes[0].total_file_count
        );
        assert_eq!(
            snap.nodes[0].total_dir_count,
            snap_full.nodes[0].total_dir_count
        );

        let expanded_view = snap.build_view(0, 0, vol.clone());
        let git_expanded = expanded_view
            .tree
            .children
            .iter()
            .find(|c| {
                c.node_id == Some(git_id)
                    || c.folded_segments.first().map(|s| s.as_str()) == Some(".git")
            })
            .expect(".git expanded tile should exist");
        assert!(!git_expanded.aggregated);
        assert!(!git_expanded.children.is_empty());

        // Expanding node_modules also populates its real children when drilling in.
        assert!(expand_node_subtree(&mut snap, nm_id).unwrap());
        assert!(!snap.nodes[nm_id as usize].fast_summarized);
        let drilled_nm = snap.build_view(nm_id, 0, vol);
        assert!(!drilled_nm.tree.children.is_empty());
        assert!(snap
            .find_node_by_path(&snap_root.join("node_modules/pkg").to_string_lossy())
            .is_some());
    }

    #[test]
    fn seven_day_staleness_triggers_full_rescan() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("work")).unwrap();
        write_bytes(&root.join("work/data.bin"), 32 * 1024);

        let mut snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        assert!(snap.full_verified_at_unix > 1);

        // Simulate a snapshot older than 7 days.
        snap.full_verified_at_unix = 1;
        snap.last_mode = ScanMode::Incremental;

        run_incremental_scan(&mut snap, &ScanOptions::default(), |_| {}).unwrap();
        assert_eq!(snap.last_mode, ScanMode::Full);
        assert!(snap.full_verified_at_unix > 1);

        // Option mismatch should also force a full rescan.
        snap.last_mode = ScanMode::Incremental;
        let opts_cloud = ScanOptions {
            include_cloud: true,
            ..ScanOptions::default()
        };
        run_incremental_scan(&mut snap, &opts_cloud, |_| {}).unwrap();
        assert_eq!(snap.last_mode, ScanMode::Full);
        assert!(snap.include_cloud);
    }

    #[test]
    fn measure_volume_and_ledger_returns_valid_summary_and_macos_ledger() {
        let tmp = TempDir::new().unwrap();
        let (summary, ledger) = measure_volume_and_ledger(tmp.path(), 64 * 1024, false);
        assert!(summary.total_bytes > 0);
        assert!(summary.scanned_bytes <= summary.total_bytes);

        #[cfg(target_os = "macos")]
        {
            let ledger = ledger.expect("macOS should probe APFS physical ledger");
            assert_eq!(ledger.physical_device, "disk0");
            assert!(ledger.physical_bytes > 0);
            assert!(!ledger.containers.is_empty());
            if ledger.same_data_volume {
                let sum = summary.scanned_bytes
                    + summary.unlocated_bytes
                    + summary.system_and_other_bytes
                    + summary.system_reserved_bytes
                    + summary.available_bytes;
                assert_eq!(sum, summary.total_bytes);
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = ledger;
        }
    }

    #[test]
    fn classify_path_purpose_detects_cache_build_app_and_models() {
        use std::path::Path;

        // ModelWeights (including priority over RebuildableCache for ~/.cache/huggingface)
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/Downloads/qwen2.5-7b.gguf")),
            PathPurpose::ModelWeights
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/models/llama.safetensors")),
            PathPurpose::ModelWeights
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/.cache/huggingface/hub/models--foo")),
            PathPurpose::ModelWeights
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/ollama/blobs")),
            PathPurpose::ModelWeights
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/train/checkpoints/step-1000")),
            PathPurpose::ModelWeights
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/ai/weights/model.bin")),
            PathPurpose::ModelWeights
        );

        // RebuildableCache
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/Library/Caches/Homebrew")),
            PathPurpose::RebuildableCache
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/Library/Developer/Xcode/DerivedData")),
            PathPurpose::RebuildableCache
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/.cargo/registry/cache")),
            PathPurpose::RebuildableCache
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/.bun/install/cache")),
            PathPurpose::RebuildableCache
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/project/__pycache__")),
            PathPurpose::RebuildableCache
        );

        // BuildOutput
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/dev/disk-map/target/release")),
            PathPurpose::BuildOutput
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/web/node_modules")),
            PathPurpose::BuildOutput
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/web/.next/static")),
            PathPurpose::BuildOutput
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/ios/Pods/Alamofire")),
            PathPurpose::BuildOutput
        );

        // AppData
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/Library/Containers/com.apple.Safari")),
            PathPurpose::AppData
        );
        assert_eq!(
            classify_path_purpose(Path::new(
                "/Users/alice/Library/Group Containers/group.com.example"
            )),
            PathPurpose::AppData
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/Library/Application Support/Slack")),
            PathPurpose::AppData
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/Library/Mail/V10")),
            PathPurpose::AppData
        );
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/Library/Messages/Attachments")),
            PathPurpose::AppData
        );

        // General
        assert_eq!(
            classify_path_purpose(Path::new("/Users/alice/Pictures/vacation.jpg")),
            PathPurpose::General
        );
    }

    #[test]
    fn inspect_trash_target_detects_hardlinks_and_open_handle() {
        let tmp = TempDir::new().unwrap();
        let target_dir = tmp.path().join("target_cache");
        fs::create_dir_all(&target_dir).unwrap();

        let f1 = target_dir.join("active.bin");
        let f2 = target_dir.join("active_hardlink.bin");
        write_bytes(&f1, 64 * 1024);
        fs::hard_link(&f1, &f2).unwrap();

        // Keep a real open File handle inside the inspected directory.
        let _open_handle = File::open(&f1).unwrap();

        let preflight = inspect_trash_target(&target_dir).unwrap();
        assert!(preflight.is_dir);
        assert_eq!(preflight.name, "target_cache");
        assert_eq!(preflight.file_count, 2);
        assert!(preflight.allocated_bytes > 0);
        assert!(preflight.logical_bytes >= 64 * 1024);
        assert!(
            preflight.hardlinked_files >= 1,
            "expected hardlinked_files >= 1, got {}",
            preflight.hardlinked_files
        );

        if preflight.lsof_checked {
            let current_pid = std::process::id().to_string();
            assert!(
                preflight
                    .active_handles
                    .iter()
                    .any(|h| h.pid == current_pid),
                "expected active_handles to include current PID {}, got {:?}",
                current_pid,
                preflight.active_handles
            );
        }

        drop(_open_handle);
    }

    #[test]
    fn render_offline_html_escapes_script_tags_and_embeds_view() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();
        let sub_dir = root.join("sample_dir");
        fs::create_dir_all(&sub_dir).unwrap();
        write_bytes(&sub_dir.join("payload.bin"), 64 * 1024);

        let snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let vol = measure_volume(root, snap.nodes[0].total_allocated_bytes, false);
        let mut view = snap.build_view(0, 3, vol);

        // Inject a malicious directory name containing `</script><img src=x>` into both
        // the tree node and header fields to verify script JSON escaping and HTML escaping.
        let malicious_name = "</script><img src=x>";
        view.current_name = malicious_name.to_string();
        if let Some(first) = view.tree.children.first_mut() {
            first.name = malicious_name.to_string();
            first.path = format!("{}/{}", view.root_path, malicious_name);
        }

        let html_zh = render_offline_html(&view, "zh-CN");
        assert!(html_zh.starts_with("<!DOCTYPE html>"));
        assert!(html_zh.contains("</html>"));
        assert!(html_zh.contains("lang=\"zh-CN\""));
        assert!(html_zh.contains("离线只读快照"));
        assert!(
            !html_zh.contains("</script><img"),
            "raw </script><img tag must never appear in exported HTML"
        );
        assert!(
            html_zh.contains("\\u003c/script\\u003e\\u003cimg src=x\\u003e"),
            "expected escaped directory name in embedded JSON"
        );
        assert!(
            html_zh.contains("&lt;/script&gt;&lt;img src=x&gt;"),
            "expected HTML-escaped title/header text"
        );

        let html_en = render_offline_html(&view, "en");
        assert!(html_en.contains("lang=\"en\""));
        assert!(html_en.contains("Offline snapshot (read-only)"));
        assert!(!html_en.contains("</script><img"));
    }

    #[test]
    fn best_first_budget_expands_all_large_siblings_without_starvation() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // First giant sibling (`library`) has many nested subdirs that would starve a depth-first budget.
        for i in 0..12 {
            for j in 0..8 {
                let d = root.join(format!("library/sub_{:02}/leaf_{:02}", i, j));
                fs::create_dir_all(&d).unwrap();
                write_bytes(&d.join("chunk.bin"), 16 * 1024);
            }
        }
        // Second giant sibling (`dev`) has two large repos.
        fs::create_dir_all(root.join("dev/repo_a")).unwrap();
        fs::create_dir_all(root.join("dev/repo_b")).unwrap();
        write_bytes(&root.join("dev/repo_a/bundle.bin"), 512 * 1024);
        write_bytes(&root.join("dev/repo_b/bundle.bin"), 512 * 1024);

        let snap = run_full_scan(root, &ScanOptions::default(), |_| {}).unwrap();
        let vol = measure_volume(root, snap.nodes[0].total_allocated_bytes, false);
        let view = snap.build_view(0, 0, vol);

        let lib_tile = view
            .tree
            .children
            .iter()
            .find(|c| c.name == "library")
            .expect("library should appear");
        let dev_tile = view
            .tree
            .children
            .iter()
            .find(|c| c.name == "dev")
            .expect("dev should appear");
        assert!(!lib_tile.children.is_empty(), "library should expand");
        assert!(
            !dev_tile.children.is_empty(),
            "dev must not be starved of node budget by library"
        );
    }

    #[test]
    fn live_scan_preview_emits_and_matches_known_components() {
        for comp in [
            "pnpm",
            ".pnpm",
            ".venv",
            "venv",
            "target",
            "vendor",
            "Pods",
            "DerivedData",
            ".next",
            ".nuxt",
            ".turbo",
            ".git",
            "node_modules",
        ] {
            assert!(
                is_known_small_file_component(comp),
                "expected '{}' to be recognized as a known small-file component",
                comp
            );
        }
        assert!(!is_known_small_file_component("src"));
        assert!(!is_known_small_file_component("Downloads"));

        let preview = LiveScanPreview {
            root_path: "/Users/alice".to_string(),
            root_name: "alice".to_string(),
            root_self_bytes: 256 * 1024,
            total_allocated_bytes: 1_756 * 1024,
            total_dirs: 42,
            total_files: 350,
            error_count: 1,
            elapsed_ms: 520,
            children: vec![
                LiveTopEntry {
                    node_id: 1,
                    name: "Projects".to_string(),
                    path: "/Users/alice/Projects".to_string(),
                    allocated_bytes: 400 * 1024,
                    file_count: 100,
                    dir_count: 10,
                    aggregated: false,
                },
                LiveTopEntry {
                    node_id: 2,
                    name: "Library".to_string(),
                    path: "/Users/alice/Library".to_string(),
                    allocated_bytes: 1_000 * 1024,
                    file_count: 200,
                    dir_count: 25,
                    aggregated: false,
                },
                LiveTopEntry {
                    node_id: 3,
                    name: "node_modules".to_string(),
                    path: "/Users/alice/node_modules".to_string(),
                    allocated_bytes: 100 * 1024,
                    file_count: 45,
                    dir_count: 6,
                    aggregated: true,
                },
            ],
            root_top_files: vec![FileEntry {
                name: "archive.tar".to_string(),
                allocated_bytes: 200 * 1024,
                logical_bytes: 200 * 1024,
                mtime_secs: 1_700_000_000,
            }],
        };

        let vol = VolumeSummary {
            volume_mount: "/".to_string(),
            total_bytes: 500_000_000_000,
            scanned_bytes: preview.total_allocated_bytes,
            unlocated_bytes: 100_000_000_000,
            system_and_other_bytes: 50_000_000_000,
            system_reserved_bytes: 10_000_000_000,
            available_bytes: 339_000_000_000,
            purgeable_bytes: 0,
        };

        let view = build_live_view_payload(&preview, vol, None, false, true);
        assert_eq!(view.current_node_id, 0);
        assert_eq!(view.root_path, "/Users/alice");
        assert_eq!(view.current_allocated_bytes, 1_756 * 1024);
        assert_eq!(view.tree.allocated_bytes, 1_756 * 1024);
        assert!(!view.current_complete);
        assert!(!view.tree.complete);
        assert_eq!(view.last_mode, ScanMode::Full);
        assert_eq!(view.last_duration_ms, 520);
        assert_eq!(view.error_count, 1);
        assert_eq!(view.total_dirs, 42);
        assert_eq!(view.total_files, 350);
        assert!(!view.tree.children.is_empty());

        // Non-summary children must be sorted descending by allocated_bytes.
        let non_summary: Vec<&TreemapNodeView> = view
            .tree
            .children
            .iter()
            .filter(|c| !matches!(c.kind, TreeItemKind::Summary))
            .collect();
        assert_eq!(non_summary.len(), 4);
        assert_eq!(non_summary[0].name, "Library");
        assert_eq!(non_summary[1].name, "Projects");
        assert_eq!(non_summary[2].name, "archive.tar");
        assert_eq!(non_summary[3].name, "node_modules");
        assert!(non_summary[3].aggregated);
        assert!(non_summary
            .windows(2)
            .all(|w| w[0].allocated_bytes >= w[1].allocated_bytes));

        // Loose root bytes (256 KB - 200 KB = 56 KB) should be rolled up into a Summary node,
        // conserving the exact total_allocated_bytes across all children.
        let summary = view
            .tree
            .children
            .iter()
            .find(|c| matches!(c.kind, TreeItemKind::Summary))
            .expect("loose root files should be rolled up into summary tile");
        assert_eq!(summary.allocated_bytes, 56 * 1024);
        let children_sum: u64 = view.tree.children.iter().map(|c| c.allocated_bytes).sum();
        assert_eq!(children_sum, view.current_allocated_bytes);
    }
}
