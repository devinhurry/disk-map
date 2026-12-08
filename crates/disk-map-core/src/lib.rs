pub mod actions;
pub mod aggregation;
pub mod compat;
pub mod fsevents;
pub mod incremental;
pub mod macos_scan;
pub mod model;
pub mod snapshot;
pub mod volume;

pub use actions::{move_to_trash, open_full_disk_access_settings, reveal_in_finder};
pub use compat::export_disk_audit_compat;
pub use incremental::{
    apply_path_removed, expand_directory, refresh_subtree, run_full_scan, run_incremental_scan,
};
pub use macos_scan::ScanOptions;
pub use model::{
    AccessError, BreadcrumbItem, DeepCulprit, DirNode, DiskRowItem, FileEntry, ScanMode,
    ScanProgress, ScanSnapshot, TreeItemKind, TreemapNodeView, ViewPayload, VolumeSummary,
};
pub use snapshot::{default_cache_dir, load_snapshot, save_snapshot, snapshot_file_for_root};
pub use volume::measure_volume;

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
        assert_eq!(
            snap.nodes[0].total_allocated_bytes,
            initial_bytes + f2_alloc
        );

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
        assert_eq!(
            view.tree.children[0].folded_segments,
            vec!["big_dir", "inner"]
        );

        let compat = export_disk_audit_compat(&snap, 6, 0, 0);
        assert_eq!(compat.kind, "disk-cleanup-audit");
        assert!(!compat.root_children.is_empty());
    }

    fn max_tree_depth(node: &TreemapNodeView) -> usize {
        if node.children.is_empty() {
            0
        } else {
            1 + node.children.iter().map(max_tree_depth).max().unwrap_or(0)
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
        assert_eq!(
            folded.allocated_bytes,
            snap.nodes[a_id as usize].total_allocated_bytes
        );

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
}
