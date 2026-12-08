use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::path::Path;

pub const SNAPSHOT_SCHEMA_VERSION: u32 = 7;
pub const MAX_TOP_FILES_PER_DIR: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanMode {
    Full,
    Incremental,
    SubtreeRefresh,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub allocated_bytes: u64,
    pub logical_bytes: u64,
    pub mtime_secs: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub dev: u64,
    pub ino: u64,
    /// Allocated bytes of direct regular files + directory metadata.
    pub self_allocated_bytes: u64,
    pub self_logical_bytes: u64,
    pub self_complete: bool,
    /// Total allocated bytes including all descendant directories.
    pub total_allocated_bytes: u64,
    pub direct_file_count: u32,
    pub total_file_count: u64,
    pub total_dir_count: u64,
    pub mtime_secs: i64,
    pub complete: bool,
    pub alive: bool,
    #[serde(default)]
    pub aggregated: bool,
    #[serde(default)]
    pub fast_summarized: bool,
    #[serde(default)]
    pub self_dir_count: u64,
    /// Child directory node IDs sorted by `total_allocated_bytes` descending.
    pub children: Vec<u32>,
    /// Largest direct files in this directory.
    pub top_files: Vec<FileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessError {
    pub path: String,
    pub reason: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExcludedEntry {
    pub path: String,
    pub reason: String, // "cloud_sync" | "self_cache"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApfsVolumeEntry {
    pub device: String,
    pub name: String,
    pub used_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApfsContainerLedger {
    pub device: String,
    pub capacity_bytes: u64,
    pub free_bytes: u64,
    pub metadata_remainder_bytes: u64,
    pub volumes: Vec<ApfsVolumeEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicalLedger {
    pub physical_device: String,
    pub physical_bytes: u64,
    pub layout_remainder_bytes: u64,
    pub data_volume_device: Option<String>,
    pub data_volume_used_bytes: Option<u64>,
    pub same_data_volume: bool,
    pub containers: Vec<ApfsContainerLedger>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeSummary {
    pub volume_mount: String,
    pub total_bytes: u64,
    pub scanned_bytes: u64,
    pub unlocated_bytes: u64,
    pub system_and_other_bytes: u64,
    pub system_reserved_bytes: u64,
    pub available_bytes: u64,
    pub purgeable_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub mode: ScanMode,
    pub scanned_dirs: u64,
    pub scanned_files: u64,
    pub scanned_bytes: u64,
    pub errors: u64,
    pub current_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSnapshot {
    pub schema_version: u32,
    pub root_path: String,
    pub root_dev: u64,
    pub volume_uuid: Option<[u8; 16]>,
    pub fsevent_id: u64,
    pub scanned_at_unix: i64,
    #[serde(default)]
    pub full_verified_at_unix: i64,
    #[serde(default)]
    pub include_cloud: bool,
    #[serde(default)]
    pub summarize_small: bool,
    #[serde(default)]
    pub excluded_paths: Vec<ExcludedEntry>,
    pub last_mode: ScanMode,
    pub last_duration_ms: u64,
    pub last_dirty_dirs: usize,
    pub nodes: Vec<DirNode>,
    pub errors: Vec<AccessError>,
    pub skipped_other_volumes: u64,
    pub skipped_symlinks: u64,
    pub hardlink_dedup_count: u64,
    #[serde(default)]
    pub hardlink_owners: Vec<(u64, u32)>,
    #[serde(default)]
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BreadcrumbItem {
    pub id: u32,
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeItemKind {
    Directory,
    File,
    Summary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreemapNodeView {
    /// Stable ID (`dir:<id>`, `file:<parent>:<name>`, or `summary:<parent>`).
    pub key: String,
    pub node_id: Option<u32>,
    pub name: String,
    #[serde(default)]
    pub folded_segments: Vec<String>,
    pub path: String,
    pub kind: TreeItemKind,
    pub allocated_bytes: u64,
    #[serde(default)]
    pub logical_bytes: Option<u64>,
    pub file_count: u64,
    pub dir_count: u64,
    pub mtime_secs: i64,
    pub complete: bool,
    #[serde(default)]
    pub aggregated: bool,
    pub children: Vec<TreemapNodeView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeepCulprit {
    pub key: String,
    pub node_id: Option<u32>,
    pub parent_node_id: u32,
    pub name: String,
    pub relative_path: String,
    pub path: String,
    pub kind: TreeItemKind,
    pub allocated_bytes: u64,
    #[serde(default)]
    pub logical_bytes: Option<u64>,
    pub share_pct: f64,
    pub file_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskRowItem {
    pub key: String,
    pub node_id: Option<u32>,
    pub name: String,
    pub path: String,
    pub kind: TreeItemKind,
    pub allocated_bytes: u64,
    #[serde(default)]
    pub logical_bytes: Option<u64>,
    pub share_pct: f64,
    pub file_count: u64,
    pub dir_count: u64,
    pub mtime_secs: i64,
    pub complete: bool,
    #[serde(default)]
    pub aggregated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub key: String,
    pub node_id: Option<u32>,
    pub parent_node_id: u32,
    pub name: String,
    pub path: String,
    pub kind: TreeItemKind,
    pub allocated_bytes: u64,
    #[serde(default)]
    pub logical_bytes: Option<u64>,
    pub complete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewPayload {
    #[serde(default)]
    pub current_logical_bytes: Option<u64>,
    pub root_path: String,
    pub current_node_id: u32,
    pub current_path: String,
    pub current_name: String,
    pub current_allocated_bytes: u64,
    pub current_file_count: u64,
    pub current_dir_count: u64,
    pub current_mtime_secs: i64,
    pub current_complete: bool,
    pub breadcrumbs: Vec<BreadcrumbItem>,
    pub volume: VolumeSummary,
    pub tree: TreemapNodeView,
    pub direct_rows: Vec<DiskRowItem>,
    pub largest_files: Vec<DiskRowItem>,
    pub deep_culprits: Vec<DeepCulprit>,
    pub error_count: usize,
    pub last_mode: ScanMode,
    pub last_duration_ms: u64,
    pub last_dirty_dirs: usize,
    pub scanned_at_unix: i64,
    pub total_dirs: u64,
    pub total_files: u64,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub include_cloud: bool,
    #[serde(default)]
    pub summarize_small: bool,
    #[serde(default)]
    pub excluded_paths: Vec<ExcludedEntry>,
    #[serde(default)]
    pub ledger: Option<PhysicalLedger>,
}

impl ScanSnapshot {
    pub fn logical_size(&self, id: u32) -> Option<u64> {
        let n = self.nodes.get(id as usize)?;
        if !n.alive || !n.complete || n.fast_summarized {
            return None;
        }
        n.children
            .iter()
            .filter(|&&c| self.nodes[c as usize].alive)
            .try_fold(n.self_logical_bytes, |sum, &c| {
                self.logical_size(c).map(|bytes| sum.saturating_add(bytes))
            })
    }

    pub fn node_path(&self, id: u32) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let mut cur = Some(id);
        while let Some(cid) = cur {
            let Some(node) = self.nodes.get(cid as usize) else {
                break;
            };
            if node.parent.is_none() {
                break;
            }
            parts.push(&node.name);
            cur = node.parent;
        }
        parts.reverse();
        let root = self.root_path.trim_end_matches('/');
        if parts.is_empty() {
            if root.is_empty() {
                "/".to_string()
            } else {
                root.to_string()
            }
        } else if root.is_empty() {
            format!("/{}", parts.join("/"))
        } else {
            format!("{}/{}", root, parts.join("/"))
        }
    }

    pub fn find_node_by_path(&self, target: &str) -> Option<u32> {
        let root = Path::new(&self.root_path);
        let path = Path::new(target);
        if path == root {
            return Some(0);
        }
        let rel = path.strip_prefix(root).ok()?;
        let mut cur = 0u32;
        for comp in rel.components() {
            let name = comp.as_os_str().to_str()?;
            let node = self.nodes.get(cur as usize)?;
            if !node.alive {
                return None;
            }
            let next = node.children.iter().copied().find(|&cid| {
                self.nodes
                    .get(cid as usize)
                    .map(|n| n.alive && n.name == name)
                    .unwrap_or(false)
            })?;
            cur = next;
        }
        Some(cur)
    }

    /// Recompute subtree aggregates across the entire arena bottom-up.
    pub fn recompute_all_totals(&mut self) {
        let len = self.nodes.len();
        if len == 0 {
            return;
        }
        // Build depth-ordered post-order traversal from root 0.
        let mut order: Vec<u32> = Vec::with_capacity(len);
        let mut stack: Vec<u32> = vec![0];
        while let Some(id) = stack.pop() {
            if let Some(node) = self.nodes.get(id as usize) {
                if !node.alive {
                    continue;
                }
                order.push(id);
                for &cid in &node.children {
                    stack.push(cid);
                }
            }
        }

        for &id in order.iter().rev() {
            self.recompute_single_node(id);
        }
    }

    /// Recompute a node and bubble up to root.
    pub fn recompute_to_root(&mut self, start_id: u32) {
        let mut cur = Some(start_id);
        while let Some(id) = cur {
            self.recompute_single_node(id);
            cur = self.nodes.get(id as usize).and_then(|n| n.parent);
        }
    }

    fn recompute_single_node(&mut self, id: u32) {
        let Some(node) = self.nodes.get(id as usize) else {
            return;
        };
        if !node.alive {
            return;
        }
        let mut alive_children: Vec<(u32, u64)> = Vec::with_capacity(node.children.len());
        let mut total_bytes = node.self_allocated_bytes;
        let mut total_files = node.direct_file_count as u64;
        let mut total_dirs = node.self_dir_count;
        let mut complete = node.self_complete;

        for &cid in &node.children {
            if let Some(child) = self.nodes.get(cid as usize) {
                if !child.alive {
                    continue;
                }
                total_bytes = total_bytes.saturating_add(child.total_allocated_bytes);
                total_files = total_files.saturating_add(child.total_file_count);
                total_dirs = total_dirs
                    .saturating_add(1)
                    .saturating_add(child.total_dir_count);
                complete = complete && child.complete;
                alive_children.push((cid, child.total_allocated_bytes));
            }
        }
        alive_children.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        if let Some(node_mut) = self.nodes.get_mut(id as usize) {
            node_mut.total_allocated_bytes = total_bytes;
            node_mut.total_file_count = total_files;
            node_mut.total_dir_count = total_dirs;
            node_mut.complete = complete;
            node_mut.children = alive_children.into_iter().map(|(cid, _)| cid).collect();
        }
    }

    pub fn mark_subtree_dead(&mut self, id: u32) {
        let mut stack = vec![id];
        while let Some(cid) = stack.pop() {
            if let Some(node) = self.nodes.get_mut(cid as usize) {
                if !node.alive {
                    continue;
                }
                node.alive = false;
                let children = std::mem::take(&mut node.children);
                stack.extend(children);
            }
        }
    }

    pub fn expand_node(&mut self, node_id: u32) -> bool {
        if let Some(node) = self.nodes.get_mut(node_id as usize) {
            if node.alive && node.aggregated {
                node.aggregated = false;
                return true;
            }
        }
        false
    }

    pub fn build_view(&self, node_id: u32, max_depth: usize, volume: VolumeSummary) -> ViewPayload {
        self.build_view_with_ledger(node_id, max_depth, volume, None)
    }

    pub fn build_view_with_ledger(
        &self,
        node_id: u32,
        max_depth: usize,
        volume: VolumeSummary,
        ledger: Option<PhysicalLedger>,
    ) -> ViewPayload {
        let effective_depth = if max_depth == 0 {
            6
        } else {
            max_depth.clamp(1, 6)
        };
        let safe_id = if self
            .nodes
            .get(node_id as usize)
            .map(|n| n.alive)
            .unwrap_or(false)
        {
            node_id
        } else {
            0
        };
        let current = &self.nodes[safe_id as usize];
        let current_path = self.node_path(safe_id);

        // Breadcrumbs from root down to safe_id
        let mut crumbs = Vec::new();
        let mut cur = Some(safe_id);
        while let Some(cid) = cur {
            let n = &self.nodes[cid as usize];
            crumbs.push(BreadcrumbItem {
                id: cid,
                name: n.name.clone(),
                path: self.node_path(cid),
            });
            cur = n.parent;
        }
        crumbs.reverse();

        let tree = self.build_treemap_best_first(safe_id, effective_depth, 600);
        let direct_rows = self.build_direct_rows(safe_id);
        let largest_files = self.collect_largest_files(safe_id, 60);
        let deep_culprits = self.collect_deep_culprits(safe_id, 6);

        let root_node = &self.nodes[0];

        ViewPayload {
            current_logical_bytes: self.logical_size(safe_id),
            root_path: self.root_path.clone(),
            current_node_id: safe_id,
            current_path,
            current_name: current.name.clone(),
            current_allocated_bytes: current.total_allocated_bytes,
            current_file_count: current.total_file_count,
            current_dir_count: current.total_dir_count,
            current_mtime_secs: current.mtime_secs,
            current_complete: current.complete,
            breadcrumbs: crumbs,
            volume,
            tree,
            direct_rows,
            largest_files,
            deep_culprits,
            error_count: self.errors.len(),
            last_mode: self.last_mode,
            last_duration_ms: self.last_duration_ms,
            last_dirty_dirs: self.last_dirty_dirs,
            scanned_at_unix: self.scanned_at_unix,
            total_dirs: root_node.total_dir_count + 1,
            total_files: root_node.total_file_count,
            cancelled: self.cancelled,
            include_cloud: self.include_cloud,
            summarize_small: self.summarize_small,
            excluded_paths: self.excluded_paths.clone(),
            ledger,
        }
    }

    fn resolve_folded_dir(
        &self,
        head_id: u32,
        depth: usize,
    ) -> (u32, Vec<String>, String, u64, u64, u64) {
        let head_node = &self.nodes[head_id as usize];
        let mut tail_id = head_id;
        let mut hops = 0usize;
        let mut folded_segments: Vec<String> = Vec::new();

        if depth >= 1 {
            let mut segs = vec![head_node.name.clone()];
            while hops < 5 {
                let cur_node = &self.nodes[tail_id as usize];
                if cur_node.total_allocated_bytes == 0 || cur_node.aggregated {
                    break;
                }
                let largest_child = cur_node
                    .children
                    .iter()
                    .copied()
                    .filter_map(|cid| {
                        self.nodes
                            .get(cid as usize)
                            .filter(|n| n.alive)
                            .map(|n| (cid, n.total_allocated_bytes))
                    })
                    .max_by_key(|&(_, bytes)| bytes);

                let Some((next_id, next_bytes)) = largest_child else {
                    break;
                };
                if (next_bytes as f64) / (cur_node.total_allocated_bytes as f64) >= 0.92 {
                    tail_id = next_id;
                    hops += 1;
                    segs.push(self.nodes[tail_id as usize].name.clone());
                    if self.nodes[tail_id as usize].aggregated {
                        break;
                    }
                } else {
                    break;
                }
            }
            if hops >= 1 {
                folded_segments = segs;
            }
        }

        let tail_node = &self.nodes[tail_id as usize];
        let display_name = if hops >= 1 {
            folded_segments.join(" / ")
        } else {
            head_node.name.clone()
        };
        let skipped_bytes = head_node
            .total_allocated_bytes
            .saturating_sub(tail_node.total_allocated_bytes);
        let skipped_files = head_node
            .total_file_count
            .saturating_sub(tail_node.total_file_count);
        let skipped_dirs = head_node
            .total_dir_count
            .saturating_sub(tail_node.total_dir_count)
            .saturating_sub(hops as u64);

        (
            tail_id,
            folded_segments,
            display_name,
            skipped_bytes,
            skipped_files,
            skipped_dirs,
        )
    }

    /// Build the treemap using a largest-bytes-first priority queue so giant siblings
    /// (e.g. `Library` and `dev`) all expand fairly instead of the first deep subtree
    /// starving later siblings of node budget.
    fn build_treemap_best_first(
        &self,
        root_id: u32,
        max_depth: usize,
        node_budget: usize,
    ) -> TreemapNodeView {
        #[derive(Clone, Eq, PartialEq)]
        struct ExpandTask {
            priority_bytes: u64,
            depth: usize,
            tree_idx: usize,
            head_id: u32,
            tail_id: u32,
            skipped_bytes: u64,
            skipped_files: u64,
            skipped_dirs: u64,
        }

        impl Ord for ExpandTask {
            fn cmp(&self, other: &Self) -> Ordering {
                self.priority_bytes
                    .cmp(&other.priority_bytes)
                    .then_with(|| other.depth.cmp(&self.depth))
                    .then_with(|| other.tree_idx.cmp(&self.tree_idx))
            }
        }

        impl PartialOrd for ExpandTask {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        let root_node = &self.nodes[root_id as usize];
        let root_view = TreemapNodeView {
            logical_bytes: self.logical_size(root_node.id),
            key: format!("dir:{}", root_id),
            node_id: Some(root_id),
            name: root_node.name.clone(),
            folded_segments: Vec::new(),
            path: self.node_path(root_id),
            kind: TreeItemKind::Directory,
            allocated_bytes: root_node.total_allocated_bytes,
            file_count: root_node.total_file_count,
            dir_count: root_node.total_dir_count,
            mtime_secs: root_node.mtime_secs,
            complete: root_node.complete,
            aggregated: false,
            children: Vec::new(),
        };

        let mut arena: Vec<Option<TreemapNodeView>> = Vec::with_capacity(node_budget + 1);
        let mut child_indices: Vec<Vec<usize>> = Vec::with_capacity(node_budget + 1);
        arena.push(Some(root_view));
        child_indices.push(Vec::new());

        let mut heap: BinaryHeap<ExpandTask> = BinaryHeap::new();
        if max_depth > 0 && root_node.total_allocated_bytes > 0 {
            heap.push(ExpandTask {
                priority_bytes: root_node.total_allocated_bytes,
                depth: 0,
                tree_idx: 0,
                head_id: root_id,
                tail_id: root_id,
                skipped_bytes: 0,
                skipped_files: 0,
                skipped_dirs: 0,
            });
        }

        let mut remaining_budget = node_budget;

        #[derive(Clone, Copy)]
        enum Candidate {
            Dir(u32, u64),
            File(usize, u64),
        }

        while let Some(task) = heap.pop() {
            if remaining_budget == 0 || task.depth >= max_depth {
                break;
            }
            let head_node = &self.nodes[task.head_id as usize];
            let tail_node = &self.nodes[task.tail_id as usize];
            if head_node.total_allocated_bytes == 0 {
                continue;
            }

            let max_items = match task.depth {
                0 => 48,
                1 => 24,
                2 => 14,
                _ => 10,
            };
            let min_ratio = match task.depth {
                0 => 0.002,
                1 => 0.008,
                2 => 0.02,
                _ => 0.04,
            };
            let min_bytes = ((head_node.total_allocated_bytes as f64) * min_ratio) as u64;

            let mut candidates: Vec<Candidate> =
                Vec::with_capacity(tail_node.children.len() + tail_node.top_files.len());
            let mut top_files_sum = 0u64;
            for &cid in &tail_node.children {
                if let Some(c) = self.nodes.get(cid as usize) {
                    if c.alive && c.total_allocated_bytes > 0 {
                        candidates.push(Candidate::Dir(cid, c.total_allocated_bytes));
                    }
                }
            }
            for (idx, f) in tail_node.top_files.iter().enumerate() {
                if f.allocated_bytes > 0 {
                    top_files_sum = top_files_sum.saturating_add(f.allocated_bytes);
                    candidates.push(Candidate::File(idx, f.allocated_bytes));
                }
            }
            candidates.sort_unstable_by(|a, b| {
                let sa = match a {
                    Candidate::Dir(_, s) | Candidate::File(_, s) => *s,
                };
                let sb = match b {
                    Candidate::Dir(_, s) | Candidate::File(_, s) => *s,
                };
                sb.cmp(&sa)
            });

            let mut other_bytes = tail_node
                .self_allocated_bytes
                .saturating_sub(top_files_sum)
                .saturating_add(task.skipped_bytes);
            let mut other_files = (tail_node
                .direct_file_count
                .saturating_sub(tail_node.top_files.len() as u32)
                as u64)
                .saturating_add(task.skipped_files);
            let mut other_dirs = task.skipped_dirs;

            let parent_path = self.node_path(task.tail_id);
            let next_depth = task.depth + 1;
            let mut emitted_count = 0usize;

            for cand in candidates {
                let size = match cand {
                    Candidate::Dir(_, s) | Candidate::File(_, s) => s,
                };
                let keep = remaining_budget > 0
                    && emitted_count < max_items
                    && (size >= min_bytes || emitted_count < 4);
                if keep {
                    remaining_budget -= 1;
                    emitted_count += 1;

                    match cand {
                        Candidate::Dir(cid, _) => {
                            let (
                                child_tail_id,
                                folded_segments,
                                display_name,
                                skipped_bytes,
                                skipped_files,
                                skipped_dirs,
                            ) = self.resolve_folded_dir(cid, next_depth);
                            let child_head = &self.nodes[cid as usize];
                            let child_tail = &self.nodes[child_tail_id as usize];
                            let suppress_children = next_depth >= 1 && child_tail.aggregated;

                            let child_idx = arena.len();
                            arena.push(Some(TreemapNodeView {
                                logical_bytes: self.logical_size(child_head.id),
                                key: format!("dir:{}", child_tail_id),
                                node_id: Some(child_tail_id),
                                name: display_name,
                                folded_segments,
                                path: self.node_path(child_tail_id),
                                kind: TreeItemKind::Directory,
                                allocated_bytes: child_head.total_allocated_bytes,
                                file_count: child_tail.total_file_count,
                                dir_count: child_tail.total_dir_count,
                                mtime_secs: child_tail.mtime_secs,
                                complete: child_head.complete,
                                aggregated: suppress_children,
                                children: Vec::new(),
                            }));
                            child_indices.push(Vec::new());
                            child_indices[task.tree_idx].push(child_idx);

                            if !suppress_children && next_depth < max_depth {
                                heap.push(ExpandTask {
                                    priority_bytes: child_head.total_allocated_bytes,
                                    depth: next_depth,
                                    tree_idx: child_idx,
                                    head_id: cid,
                                    tail_id: child_tail_id,
                                    skipped_bytes,
                                    skipped_files,
                                    skipped_dirs,
                                });
                            }
                        }
                        Candidate::File(fidx, _) => {
                            let f = &tail_node.top_files[fidx];
                            let fpath = if parent_path == "/" {
                                format!("/{}", f.name)
                            } else {
                                format!("{}/{}", parent_path, f.name)
                            };
                            let child_idx = arena.len();
                            arena.push(Some(TreemapNodeView {
                                logical_bytes: Some(f.logical_bytes),
                                key: format!("file:{}:{}", task.tail_id, f.name),
                                node_id: None,
                                name: f.name.clone(),
                                folded_segments: Vec::new(),
                                path: fpath,
                                kind: TreeItemKind::File,
                                allocated_bytes: f.allocated_bytes,
                                file_count: 1,
                                dir_count: 0,
                                mtime_secs: f.mtime_secs,
                                complete: true,
                                aggregated: false,
                                children: Vec::new(),
                            }));
                            child_indices.push(Vec::new());
                            child_indices[task.tree_idx].push(child_idx);
                        }
                    }
                } else {
                    match cand {
                        Candidate::Dir(cid, s) => {
                            let c = &self.nodes[cid as usize];
                            other_bytes = other_bytes.saturating_add(s);
                            other_files = other_files.saturating_add(c.total_file_count);
                            other_dirs = other_dirs.saturating_add(1 + c.total_dir_count);
                        }
                        Candidate::File(_, s) => {
                            other_bytes = other_bytes.saturating_add(s);
                            other_files = other_files.saturating_add(1);
                        }
                    }
                }
            }

            if other_bytes > 0
                && (other_bytes >= min_bytes || child_indices[task.tree_idx].is_empty())
            {
                remaining_budget = remaining_budget.saturating_sub(1);
                let label = if other_dirs > 0 {
                    format!(
                        "{} · 汇总",
                        if tail_node.name == ".git" {
                            ".git"
                        } else {
                            "其余项目"
                        }
                    )
                } else {
                    "零散文件 · 汇总".to_string()
                };
                let child_idx = arena.len();
                arena.push(Some(TreemapNodeView {
                    logical_bytes: None,
                    key: format!("summary:{}", task.tail_id),
                    node_id: None,
                    name: label,
                    folded_segments: Vec::new(),
                    path: parent_path,
                    kind: TreeItemKind::Summary,
                    allocated_bytes: other_bytes,
                    file_count: other_files,
                    dir_count: other_dirs,
                    mtime_secs: tail_node.mtime_secs,
                    complete: head_node.complete,
                    aggregated: false,
                    children: Vec::new(),
                }));
                child_indices.push(Vec::new());
                child_indices[task.tree_idx].push(child_idx);
            }
        }

        // Assemble nested TreemapNodeView bottom-up (children always have higher indices than parents).
        for idx in (0..arena.len()).rev() {
            let children_list: Vec<TreemapNodeView> = child_indices[idx]
                .iter()
                .filter_map(|&cidx| arena[cidx].take())
                .collect();
            if let Some(ref mut node_view) = arena[idx] {
                node_view.children = children_list;
            }
        }

        arena[0].take().expect("root view must exist")
    }

    fn build_direct_rows(&self, id: u32) -> Vec<DiskRowItem> {
        let node = &self.nodes[id as usize];
        let base_path = self.node_path(id);
        let denom = node.total_allocated_bytes.max(1) as f64;
        let mut rows = Vec::new();

        for &cid in &node.children {
            if let Some(c) = self.nodes.get(cid as usize) {
                if !c.alive {
                    continue;
                }
                rows.push(DiskRowItem {
                    logical_bytes: self.logical_size(c.id),
                    key: format!("dir:{}", cid),
                    node_id: Some(cid),
                    name: c.name.clone(),
                    path: self.node_path(cid),
                    kind: TreeItemKind::Directory,
                    allocated_bytes: c.total_allocated_bytes,
                    share_pct: (c.total_allocated_bytes as f64 / denom) * 100.0,
                    file_count: c.total_file_count,
                    dir_count: c.total_dir_count,
                    mtime_secs: c.mtime_secs,
                    complete: c.complete,
                    aggregated: c.aggregated,
                });
            }
        }
        for f in &node.top_files {
            let fpath = if base_path == "/" {
                format!("/{}", f.name)
            } else {
                format!("{}/{}", base_path, f.name)
            };
            rows.push(DiskRowItem {
                logical_bytes: Some(f.logical_bytes),
                key: format!("file:{}:{}", id, f.name),
                node_id: None,
                name: f.name.clone(),
                path: fpath,
                kind: TreeItemKind::File,
                allocated_bytes: f.allocated_bytes,
                share_pct: (f.allocated_bytes as f64 / denom) * 100.0,
                file_count: 1,
                dir_count: 0,
                mtime_secs: f.mtime_secs,
                complete: true,
                aggregated: false,
            });
        }
        rows.sort_unstable_by(|a, b| b.allocated_bytes.cmp(&a.allocated_bytes));
        rows.truncate(200);
        rows
    }

    fn collect_largest_files(&self, root_id: u32, limit: usize) -> Vec<DiskRowItem> {
        let denom = self.nodes[root_id as usize].total_allocated_bytes.max(1) as f64;
        let mut stack = vec![root_id];
        let mut heap: Vec<(u64, u32, usize)> = Vec::new();

        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(id as usize) else {
                continue;
            };
            if !node.alive {
                continue;
            }
            for (idx, f) in node.top_files.iter().enumerate() {
                if f.allocated_bytes > 0 {
                    heap.push((f.allocated_bytes, id, idx));
                }
            }
            for &cid in &node.children {
                stack.push(cid);
            }
        }
        heap.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        heap.truncate(limit);

        let mut path_cache: HashMap<u32, String> = HashMap::new();
        heap.into_iter()
            .map(|(_, pid, fidx)| {
                let ppath = path_cache
                    .entry(pid)
                    .or_insert_with(|| self.node_path(pid))
                    .clone();
                let f = &self.nodes[pid as usize].top_files[fidx];
                let full_path = if ppath == "/" {
                    format!("/{}", f.name)
                } else {
                    format!("{}/{}", ppath, f.name)
                };
                DiskRowItem {
                    logical_bytes: Some(f.logical_bytes),
                    key: format!("file:{}:{}", pid, f.name),
                    node_id: None,
                    name: f.name.clone(),
                    path: full_path,
                    kind: TreeItemKind::File,
                    allocated_bytes: f.allocated_bytes,
                    share_pct: (f.allocated_bytes as f64 / denom) * 100.0,
                    file_count: 1,
                    dir_count: 0,
                    mtime_secs: f.mtime_secs,
                    complete: true,
                    aggregated: false,
                }
            })
            .collect()
    }

    pub fn collect_deep_culprits(&self, root_id: u32, limit: usize) -> Vec<DeepCulprit> {
        if limit == 0 {
            return Vec::new();
        }
        let Some(root_node) = self.nodes.get(root_id as usize) else {
            return Vec::new();
        };
        if !root_node.alive || root_node.total_allocated_bytes == 0 {
            return Vec::new();
        }

        let denom = root_node.total_allocated_bytes.max(1) as f64;
        let root_path = self.node_path(root_id);

        #[derive(Clone, Copy)]
        enum RawCulprit {
            Dir {
                id: u32,
                bytes: u64,
            },
            File {
                parent_id: u32,
                file_idx: usize,
                bytes: u64,
            },
        }

        impl RawCulprit {
            fn bytes(&self) -> u64 {
                match *self {
                    RawCulprit::Dir { bytes, .. } | RawCulprit::File { bytes, .. } => bytes,
                }
            }

            fn kind_rank(&self) -> u8 {
                match *self {
                    RawCulprit::Dir { .. } => 0,
                    RawCulprit::File { .. } => 1,
                }
            }
        }

        let mut candidates: Vec<RawCulprit> = Vec::new();
        let mut stack: Vec<(u32, usize)> = vec![(root_id, 0)];

        while let Some((id, depth)) = stack.pop() {
            let Some(node) = self.nodes.get(id as usize) else {
                continue;
            };
            if !node.alive {
                continue;
            }

            if depth >= 2 && node.total_allocated_bytes > 0 {
                let has_dominant_child_dir = node.children.iter().any(|&cid| {
                    self.nodes
                        .get(cid as usize)
                        .filter(|c| c.alive)
                        .map(|c| {
                            (c.total_allocated_bytes as f64) / (node.total_allocated_bytes as f64)
                                >= 0.85
                        })
                        .unwrap_or(false)
                });
                if !has_dominant_child_dir {
                    candidates.push(RawCulprit::Dir {
                        id,
                        bytes: node.total_allocated_bytes,
                    });
                }
            }

            if depth >= 1 {
                for (idx, f) in node.top_files.iter().enumerate() {
                    if f.allocated_bytes > 0 {
                        candidates.push(RawCulprit::File {
                            parent_id: id,
                            file_idx: idx,
                            bytes: f.allocated_bytes,
                        });
                    }
                }
            }

            for &cid in &node.children {
                if let Some(c) = self.nodes.get(cid as usize) {
                    if c.alive && c.total_allocated_bytes > 0 {
                        stack.push((cid, depth + 1));
                    }
                }
            }
        }

        candidates.sort_unstable_by(|a, b| {
            b.bytes()
                .cmp(&a.bytes())
                .then_with(|| a.kind_rank().cmp(&b.kind_rank()))
        });

        let mut path_cache: HashMap<u32, String> = HashMap::new();
        let mut selected: Vec<DeepCulprit> = Vec::with_capacity(limit);

        for cand in candidates {
            if selected.len() >= limit {
                break;
            }
            match cand {
                RawCulprit::Dir { id, bytes } => {
                    let full_path = path_cache
                        .entry(id)
                        .or_insert_with(|| self.node_path(id))
                        .clone();
                    if selected.iter().any(|s| paths_overlap(&s.path, &full_path)) {
                        continue;
                    }
                    let node = &self.nodes[id as usize];
                    let relative_path = strip_relative_path(&root_path, &full_path);
                    selected.push(DeepCulprit {
                        logical_bytes: None,
                        key: format!("dir:{}", id),
                        node_id: Some(id),
                        parent_node_id: node.parent.unwrap_or(root_id),
                        name: node.name.clone(),
                        relative_path,
                        path: full_path,
                        kind: TreeItemKind::Directory,
                        allocated_bytes: bytes,
                        share_pct: (bytes as f64 / denom) * 100.0,
                        file_count: node.total_file_count,
                    });
                }
                RawCulprit::File {
                    parent_id,
                    file_idx,
                    bytes,
                } => {
                    let parent_path = path_cache
                        .entry(parent_id)
                        .or_insert_with(|| self.node_path(parent_id))
                        .clone();
                    let f = &self.nodes[parent_id as usize].top_files[file_idx];
                    let full_path = if parent_path == "/" {
                        format!("/{}", f.name)
                    } else {
                        format!("{}/{}", parent_path, f.name)
                    };
                    if selected.iter().any(|s| paths_overlap(&s.path, &full_path)) {
                        continue;
                    }
                    let relative_path = strip_relative_path(&root_path, &full_path);
                    selected.push(DeepCulprit {
                        logical_bytes: None,
                        key: format!("file:{}:{}", parent_id, f.name),
                        node_id: None,
                        parent_node_id: parent_id,
                        name: f.name.clone(),
                        relative_path,
                        path: full_path,
                        kind: TreeItemKind::File,
                        allocated_bytes: bytes,
                        share_pct: (bytes as f64 / denom) * 100.0,
                        file_count: 1,
                    });
                }
            }
        }

        selected
    }

    pub fn search_nodes(&self, query: &str, limit: usize) -> Vec<SearchResult> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let tokens: Vec<String> = trimmed
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .collect();
        if tokens.is_empty() {
            return Vec::new();
        }

        let max_results = limit.clamp(1, 200);
        let mut results: Vec<SearchResult> = Vec::new();

        for (idx, node) in self.nodes.iter().enumerate() {
            if !node.alive {
                continue;
            }
            let id = idx as u32;
            let dir_path = self.node_path(id);
            let dir_path_lower = dir_path.to_lowercase();

            if tokens
                .iter()
                .all(|tok| dir_path_lower.contains(tok.as_str()))
            {
                results.push(SearchResult {
                    logical_bytes: self.logical_size(node.id),
                    key: format!("dir:{}", id),
                    node_id: Some(id),
                    parent_node_id: node.parent.unwrap_or(0),
                    name: node.name.clone(),
                    path: dir_path.clone(),
                    kind: TreeItemKind::Directory,
                    allocated_bytes: node.total_allocated_bytes,
                    complete: node.complete,
                });
            }

            for f in &node.top_files {
                let file_path_lower = if dir_path_lower == "/" {
                    format!("/{}", f.name.to_lowercase())
                } else {
                    format!("{}/{}", dir_path_lower, f.name.to_lowercase())
                };
                if tokens
                    .iter()
                    .all(|tok| file_path_lower.contains(tok.as_str()))
                {
                    let file_path = if dir_path == "/" {
                        format!("/{}", f.name)
                    } else {
                        format!("{}/{}", dir_path, f.name)
                    };
                    results.push(SearchResult {
                        logical_bytes: Some(f.logical_bytes),
                        key: format!("file:{}:{}", id, f.name),
                        node_id: None,
                        parent_node_id: id,
                        name: f.name.clone(),
                        path: file_path,
                        kind: TreeItemKind::File,
                        allocated_bytes: f.allocated_bytes,
                        complete: true,
                    });
                }
            }
        }

        results.sort_unstable_by(|a, b| {
            b.allocated_bytes
                .cmp(&a.allocated_bytes)
                .then_with(|| a.path.cmp(&b.path))
        });
        results.truncate(max_results);
        results
    }
}

fn is_same_or_ancestor(ancestor: &str, candidate: &str) -> bool {
    if ancestor == candidate {
        return true;
    }
    if ancestor == "/" {
        return candidate.starts_with('/');
    }
    candidate
        .strip_prefix(ancestor)
        .map(|rest| rest.starts_with('/'))
        .unwrap_or(false)
}

fn paths_overlap(a: &str, b: &str) -> bool {
    is_same_or_ancestor(a, b) || is_same_or_ancestor(b, a)
}

fn strip_relative_path(root_path: &str, full_path: &str) -> String {
    let base = root_path.trim_end_matches('/');
    if base.is_empty() {
        full_path.trim_start_matches('/').to_string()
    } else if let Some(rest) = full_path.strip_prefix(base) {
        if rest.is_empty() || rest.starts_with('/') {
            rest.trim_start_matches('/').to_string()
        } else {
            full_path.to_string()
        }
    } else {
        full_path.to_string()
    }
}
