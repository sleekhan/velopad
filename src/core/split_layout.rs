//! Recursive binary split-pane layout tree for VeloPad.
//!
//! Supports arbitrary combinations of Left/Right (`Horizontal`) and Top/Bottom
//! (`Vertical`) splits, draggable splitter ratios, layout presets (1, 2-H, 2-V,
//! 3-Col, 1+2, 2+1, 2x2 Grid), direction flipping, and clean pane removal.

use serde::{Deserialize, Serialize};

pub const MIN_SPLIT_RATIO: f32 = 0.15;
pub const MAX_SPLIT_RATIO: f32 = 0.85;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplitDir {
    /// Side-by-side (Left | Right)
    Horizontal,
    /// Stacked (Top / Bottom)
    Vertical,
}

impl SplitDir {
    pub fn flipped(self) -> Self {
        match self {
            SplitDir::Horizontal => SplitDir::Vertical,
            SplitDir::Vertical => SplitDir::Horizontal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitPreset {
    Single,
    TwoHorizontal,
    TwoVertical,
    ThreeColumns,
    LeftOneRightTwo,
    TopOneBottomTwo,
    Grid2x2,
}

impl SplitPreset {
    pub fn pane_count(self) -> usize {
        match self {
            SplitPreset::Single => 1,
            SplitPreset::TwoHorizontal | SplitPreset::TwoVertical => 2,
            SplitPreset::ThreeColumns
            | SplitPreset::LeftOneRightTwo
            | SplitPreset::TopOneBottomTwo => 3,
            SplitPreset::Grid2x2 => 4,
        }
    }

    /// Build a `SplitNode` tree using the provided `pane_ids` (must have at least `pane_count()` IDs).
    pub fn build_tree(self, ids: &[usize]) -> SplitNode {
        match self {
            SplitPreset::Single => SplitNode::Leaf(ids[0]),
            SplitPreset::TwoHorizontal => SplitNode::Split {
                dir: SplitDir::Horizontal,
                ratio: 0.5,
                first: Box::new(SplitNode::Leaf(ids[0])),
                second: Box::new(SplitNode::Leaf(ids[1])),
            },
            SplitPreset::TwoVertical => SplitNode::Split {
                dir: SplitDir::Vertical,
                ratio: 0.5,
                first: Box::new(SplitNode::Leaf(ids[0])),
                second: Box::new(SplitNode::Leaf(ids[1])),
            },
            SplitPreset::ThreeColumns => SplitNode::Split {
                dir: SplitDir::Horizontal,
                ratio: 1.0 / 3.0,
                first: Box::new(SplitNode::Leaf(ids[0])),
                second: Box::new(SplitNode::Split {
                    dir: SplitDir::Horizontal,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(ids[1])),
                    second: Box::new(SplitNode::Leaf(ids[2])),
                }),
            },
            SplitPreset::LeftOneRightTwo => SplitNode::Split {
                dir: SplitDir::Horizontal,
                ratio: 0.5,
                first: Box::new(SplitNode::Leaf(ids[0])),
                second: Box::new(SplitNode::Split {
                    dir: SplitDir::Vertical,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(ids[1])),
                    second: Box::new(SplitNode::Leaf(ids[2])),
                }),
            },
            SplitPreset::TopOneBottomTwo => SplitNode::Split {
                dir: SplitDir::Vertical,
                ratio: 0.5,
                first: Box::new(SplitNode::Leaf(ids[0])),
                second: Box::new(SplitNode::Split {
                    dir: SplitDir::Horizontal,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(ids[1])),
                    second: Box::new(SplitNode::Leaf(ids[2])),
                }),
            },
            SplitPreset::Grid2x2 => SplitNode::Split {
                dir: SplitDir::Vertical,
                ratio: 0.5,
                first: Box::new(SplitNode::Split {
                    dir: SplitDir::Horizontal,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(ids[0])),
                    second: Box::new(SplitNode::Leaf(ids[1])),
                }),
                second: Box::new(SplitNode::Split {
                    dir: SplitDir::Horizontal,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(ids[2])),
                    second: Box::new(SplitNode::Leaf(ids[3])),
                }),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SplitNode {
    Leaf(usize),
    Split {
        dir: SplitDir,
        ratio: f32,
        first: Box<SplitNode>,
        second: Box<SplitNode>,
    },
}

impl SplitNode {
    pub fn leaf_ids(&self) -> Vec<usize> {
        let mut out = Vec::new();
        self.collect_leaves(&mut out);
        out
    }

    fn collect_leaves(&self, out: &mut Vec<usize>) {
        match self {
            SplitNode::Leaf(id) => out.push(*id),
            SplitNode::Split { first, second, .. } => {
                first.collect_leaves(out);
                second.collect_leaves(out);
            }
        }
    }

    pub fn leaf_count(&self) -> usize {
        match self {
            SplitNode::Leaf(_) => 1,
            SplitNode::Split { first, second, .. } => first.leaf_count() + second.leaf_count(),
        }
    }

    pub fn first_leaf(&self) -> usize {
        match self {
            SplitNode::Leaf(id) => *id,
            SplitNode::Split { first, .. } => first.first_leaf(),
        }
    }

    pub fn contains(&self, pane_id: usize) -> bool {
        match self {
            SplitNode::Leaf(id) => *id == pane_id,
            SplitNode::Split { first, second, .. } => {
                first.contains(pane_id) || second.contains(pane_id)
            }
        }
    }

    /// Split `target_pane` into `(target_pane, new_pane)` along `dir`.
    pub fn split_pane(&mut self, target_pane: usize, new_pane: usize, dir: SplitDir) -> bool {
        match self {
            SplitNode::Leaf(id) if *id == target_pane => {
                *self = SplitNode::Split {
                    dir,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(target_pane)),
                    second: Box::new(SplitNode::Leaf(new_pane)),
                };
                true
            }
            SplitNode::Leaf(_) => false,
            SplitNode::Split { first, second, .. } => {
                first.split_pane(target_pane, new_pane, dir)
                    || second.split_pane(target_pane, new_pane, dir)
            }
        }
    }

    /// Remove `target_pane` from the tree, collapsing its parent split into its sibling.
    /// Returns `Some(surviving_neighbor_pane_id)` if removed, or `None` if not found / root leaf.
    pub fn remove_pane(&mut self, target_pane: usize) -> Option<usize> {
        match self {
            SplitNode::Leaf(_) => None,
            SplitNode::Split { first, second, .. } => {
                if matches!(first.as_ref(), SplitNode::Leaf(id) if *id == target_pane) {
                    let survivor = std::mem::replace(second.as_mut(), SplitNode::Leaf(0));
                    let neighbor = survivor.first_leaf();
                    *self = survivor;
                    return Some(neighbor);
                }
                if matches!(second.as_ref(), SplitNode::Leaf(id) if *id == target_pane) {
                    let survivor = std::mem::replace(first.as_mut(), SplitNode::Leaf(0));
                    let neighbor = survivor.first_leaf();
                    *self = survivor;
                    return Some(neighbor);
                }
                first
                    .remove_pane(target_pane)
                    .or_else(|| second.remove_pane(target_pane))
            }
        }
    }

    /// Flip the split direction (`Horizontal <-> Vertical`) of the parent split containing `target_pane`.
    pub fn flip_parent_dir(&mut self, target_pane: usize) -> bool {
        match self {
            SplitNode::Leaf(_) => false,
            SplitNode::Split {
                dir, first, second, ..
            } => {
                let direct_child = matches!(first.as_ref(), SplitNode::Leaf(id) if *id == target_pane)
                    || matches!(second.as_ref(), SplitNode::Leaf(id) if *id == target_pane);
                if direct_child {
                    *dir = dir.flipped();
                    return true;
                }
                first.flip_parent_dir(target_pane) || second.flip_parent_dir(target_pane)
            }
        }
    }

    /// Update the split ratio at a binary path (`false` = first child, `true` = second child).
    pub fn set_ratio_at_path(&mut self, path: &[bool], new_ratio: f32) {
        let clamped = new_ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
        match self {
            SplitNode::Leaf(_) => {}
            SplitNode::Split {
                ratio,
                first,
                second,
                ..
            } => {
                if let Some((&go_second, rest)) = path.split_first() {
                    if go_second {
                        second.set_ratio_at_path(rest, clamped);
                    } else {
                        first.set_ratio_at_path(rest, clamped);
                    }
                } else {
                    *ratio = clamped;
                }
            }
        }
    }

    /// Reset all split ratios across the entire tree to balanced proportions.
    pub fn reset_ratios(&mut self) {
        if let SplitNode::Split {
            ratio,
            first,
            second,
            ..
        } = self
        {
            *ratio = 0.5;
            first.reset_ratios();
            second.reset_ratios();
        }
    }

    /// Cycle to the next leaf pane ID in visual order.
    pub fn next_pane(&self, current: usize) -> usize {
        let ids = self.leaf_ids();
        if ids.is_empty() {
            return current;
        }
        if let Some(pos) = ids.iter().position(|&id| id == current) {
            ids[(pos + 1) % ids.len()]
        } else {
            ids[0]
        }
    }

    /// Cycle to the previous leaf pane ID in visual order.
    pub fn prev_pane(&self, current: usize) -> usize {
        let ids = self.leaf_ids();
        if ids.is_empty() {
            return current;
        }
        if let Some(pos) = ids.iter().position(|&id| id == current) {
            ids[(pos + ids.len() - 1) % ids.len()]
        } else {
            ids[0]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_nested_and_remove_collapses_cleanly() {
        let mut tree = SplitNode::Leaf(0);
        assert!(tree.split_pane(0, 1, SplitDir::Horizontal));
        assert!(tree.split_pane(1, 2, SplitDir::Vertical));
        assert_eq!(tree.leaf_ids(), vec![0, 1, 2]);
        assert_eq!(tree.leaf_count(), 3);

        // Flip parent of pane 1 (Vertical -> Horizontal)
        assert!(tree.flip_parent_dir(1));
        if let SplitNode::Split { second, .. } = &tree {
            assert!(matches!(
                second.as_ref(),
                SplitNode::Split {
                    dir: SplitDir::Horizontal,
                    ..
                }
            ));
        } else {
            panic!("expected root Split");
        }

        // Remove pane 1 -> pane 2 survives as sibling
        assert_eq!(tree.remove_pane(1), Some(2));
        assert_eq!(tree.leaf_ids(), vec![0, 2]);

        // Remove pane 0 -> collapses back to single Leaf(2)
        assert_eq!(tree.remove_pane(0), Some(2));
        assert_eq!(tree, SplitNode::Leaf(2));
    }

    #[test]
    fn presets_ratios_and_cycling() {
        let mut grid = SplitPreset::Grid2x2.build_tree(&[10, 20, 30, 40]);
        assert_eq!(grid.leaf_ids(), vec![10, 20, 30, 40]);
        assert_eq!(grid.next_pane(20), 30);
        assert_eq!(grid.next_pane(40), 10);
        assert_eq!(grid.prev_pane(10), 40);

        grid.set_ratio_at_path(&[false], 0.99);
        if let SplitNode::Split { first, .. } = &grid {
            if let SplitNode::Split { ratio, .. } = first.as_ref() {
                assert!((ratio - MAX_SPLIT_RATIO).abs() < 1e-5);
            }
        }
        grid.reset_ratios();
        if let SplitNode::Split { first, .. } = &grid {
            if let SplitNode::Split { ratio, .. } = first.as_ref() {
                assert!((ratio - 0.5).abs() < 1e-5);
            }
        }
    }
}
