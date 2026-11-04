//! Shared sparse cells for static support and wall broad phases.
use std::collections::BTreeMap;

pub(super) struct Cells<T> {
    local: BTreeMap<[i32; 2], Vec<T>>,
    large: Vec<T>,
}
impl<T> Default for Cells<T> {
    fn default() -> Self {
        Self {
            local: BTreeMap::new(),
            large: Vec::new(),
        }
    }
}
/// Limit cell enumeration for both giant colliders and long-distance queries.
/// Falling back to the full set preserves geometry; this never limits AI work.
fn compact(min: [i32; 2], max: [i32; 2]) -> bool {
    let size = |axis| i64::from(max[axis]) - i64::from(min[axis]) + 1;
    size(0)
        .checked_mul(size(1))
        .is_some_and(|n| (0..=4096).contains(&n))
}
impl<T: Copy + Ord> Cells<T> {
    pub fn insert(&mut self, item: T, min: [i32; 2], max: [i32; 2]) {
        if !compact(min, max) {
            self.large.push(item);
            return;
        }
        for x in min[0]..=max[0] {
            for z in min[1]..=max[1] {
                self.local.entry([x, z]).or_default().push(item);
            }
        }
    }
    pub fn at(&self, point: [i32; 2]) -> impl Iterator<Item = T> + '_ {
        self.local
            .get(&point)
            .into_iter()
            .flatten()
            .chain(&self.large)
            .copied()
    }
    /// None requests a full scan instead of enumerating an enormous rectangle.
    pub fn within(&self, min: [i32; 2], max: [i32; 2]) -> Option<Vec<T>> {
        if !compact(min, max) {
            return None;
        }
        let mut items = self.large.clone();
        for x in min[0]..=max[0] {
            for z in min[1]..=max[1] {
                if let Some(cell) = self.local.get(&[x, z]) {
                    items.extend(cell);
                }
            }
        }
        items.sort_unstable();
        items.dedup();
        Some(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_queries_deduplicate_multi_cell_items_and_include_giant_items() {
        let mut cells = Cells::default();
        cells.insert(1, [-1, -1], [1, 1]);
        cells.insert(2, [10, 10], [10, 10]);
        cells.insert(3, [-1000, -1000], [1000, 1000]);
        assert_eq!(cells.within([-1, -1], [1, 1]), Some(vec![1, 3]));
        assert_eq!(cells.at([10, 10]).collect::<Vec<_>>(), vec![2, 3]);
        assert!(cells.within([i32::MIN; 2], [i32::MAX; 2]).is_none());
    }
}
