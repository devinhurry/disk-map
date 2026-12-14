//! APFS full clones share a data stream. Split its allocated blocks across
//! observed copies only, keeping private resource forks and metadata intact.
use crate::model::{FileCategory, ScanSnapshot};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CopyInfo {
    pub stream: u64,
    pub inode: u64,
    pub data: u64,
    pub name: Option<String>,
    pub category: FileCategory,
    pub discount: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct CloneIndex {
    pub ready: bool,
    pub enabled: bool,
    pub dirs: FxHashMap<u32, Vec<CopyInfo>>,
    category_discounts: [u64; FileCategory::COUNT],
}

impl CloneIndex {
    pub fn replace(&mut self, id: u32, copies: Vec<CopyInfo>) {
        if copies.is_empty() {
            self.dirs.remove(&id);
        } else {
            self.dirs.insert(id, copies);
        }
    }

    pub fn remap(&mut self, ids: &[u32]) {
        self.dirs = self
            .dirs
            .drain()
            .filter_map(|(id, copies)| {
                let new = *ids.get(id as usize)?;
                (new != u32::MAX).then_some((new, copies))
            })
            .collect();
    }
}

impl ScanSnapshot {
    pub fn has_clone_index(&self) -> bool {
        self.clones.ready
    }

    pub fn clone_mode(&self) -> bool {
        self.clones.enabled
    }

    /// False means the cached scan predates clone tracking.
    pub fn set_clone_mode(&mut self, enabled: bool) -> bool {
        if enabled && !self.clones.ready {
            return false;
        }
        if self.clones.enabled != enabled {
            self.clones.enabled = enabled;
            self.rebalance_clones();
        }
        true
    }

    pub(crate) fn rebalance_clones(&mut self) {
        let index = &mut self.clones;
        index
            .dirs
            .retain(|id, _| self.nodes.get(*id as usize).is_some_and(|n| n.alive));
        let mut groups = FxHashMap::default();
        if index.enabled {
            for copy in index.dirs.values().flatten() {
                // Require matching data allocation as well as the volume-local stream ID.
                let group = groups
                    .entry((copy.stream, copy.data))
                    .or_insert((0u64, u64::MAX));
                group.0 += 1;
                group.1 = group.1.min(copy.inode);
            }
        }
        let mut changed = Vec::new();
        let mut discounts = [0u64; FileCategory::COUNT];
        for (&id, copies) in &mut index.dirs {
            let node = &mut self.nodes[id as usize];
            let mut dirty = false;
            for copy in copies {
                let mut discount = 0;
                if let Some(&(count, first)) = groups.get(&(copy.stream, copy.data)) {
                    let remainder = if copy.inode == first {
                        copy.data % count
                    } else {
                        0
                    };
                    discount = copy.data - copy.data / count - remainder;
                }
                discounts[copy.category.index()] += discount;
                if copy.discount == discount {
                    continue;
                }
                let adjust =
                    |value: u64| value.saturating_add(copy.discount).saturating_sub(discount);
                node.self_allocated_bytes = adjust(node.self_allocated_bytes);
                if let Some(name) = &copy.name {
                    if let Some(file) = node.top_files.iter_mut().find(|f| f.name == *name) {
                        file.allocated_bytes = adjust(file.allocated_bytes);
                    }
                }
                copy.discount = discount;
                dirty = true;
            }
            if dirty {
                node.top_files
                    .sort_by_key(|f| std::cmp::Reverse(f.allocated_bytes));
                changed.push(id);
            }
        }
        for stat in &mut self.file_categories {
            let i = stat.category.index();
            let raw = stat
                .allocated_bytes
                .saturating_add(index.category_discounts[i]);
            index.category_discounts[i] = discounts[i].min(raw);
            stat.allocated_bytes = raw - index.category_discounts[i];
        }
        if changed.len() > 32 {
            self.recompute_all_totals();
        } else {
            for id in changed {
                self.recompute_to_root(id);
            }
        }
    }
}
