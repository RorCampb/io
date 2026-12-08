#![forbid(unsafe_code)]
use io_types::{Bounds, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

const CELL: f32 = 32.;
type Row = BTreeMap<i32, Arc<Vec<usize>>>;

#[derive(Clone, Default)]
pub struct SpatialIndex {
    rows: Arc<BTreeMap<i32, Arc<Row>>>,
    large: Arc<Vec<(usize, Bounds)>>,
}

#[derive(Clone, Copy, PartialEq)]
struct Cells {
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
}

impl Cells {
    // Oversized objects are filtered by their exact bounds at query time.
    fn for_bounds(b: Bounds) -> Option<Self> {
        let cells = Self {
            x0: (b.min.x / CELL).floor() as i32,
            x1: (b.max.x / CELL).floor() as i32,
            y0: (b.min.y / CELL).floor() as i32,
            y1: (b.max.y / CELL).floor() as i32,
        };
        let width = i64::from(cells.x1) - i64::from(cells.x0) + 1;
        let height = i64::from(cells.y1) - i64::from(cells.y0) + 1;
        (width <= 64 && height <= 64 && width * height <= 64).then_some(cells)
    }

    fn except(self, other: Option<Self>, mut visit: impl FnMut(i32, i32)) {
        for x in self.x0..=self.x1 {
            for y in self.y0..=self.y1 {
                if !other.is_some_and(|c| c.x0 <= x && x <= c.x1 && c.y0 <= y && y <= c.y1) {
                    visit(x, y);
                }
            }
        }
    }
}

impl SpatialIndex {
    fn add_cell(&mut self, id: usize, x: i32, y: i32) {
        let row = Arc::make_mut(&mut self.rows).entry(x).or_default();
        let ids = Arc::make_mut(row).entry(y).or_default();
        Arc::make_mut(ids).push(id);
    }

    fn remove_cell(&mut self, id: usize, x: i32, y: i32) {
        let rows = Arc::make_mut(&mut self.rows);
        let row = Arc::make_mut(rows.get_mut(&x).expect("missing spatial row"));
        let ids = Arc::make_mut(row.get_mut(&y).expect("missing spatial cell"));
        ids.retain(|&i| i != id);
        if ids.is_empty() {
            row.remove(&y);
        }
        if row.is_empty() {
            rows.remove(&x);
        }
    }

    pub fn insert(&mut self, id: usize, b: Bounds) {
        if let Some(cells) = Cells::for_bounds(b) {
            cells.except(None, |x, y| self.add_cell(id, x, y));
        } else {
            Arc::make_mut(&mut self.large).push((id, b));
        }
    }

    /// Preserve overlapping cells, including their shared ID lists.
    pub fn relocate(&mut self, id: usize, before: Bounds, after: Bounds) {
        if before == after {
            return;
        }
        let old = Cells::for_bounds(before);
        let new = Cells::for_bounds(after);
        if old.is_some() && old == new {
            return;
        }
        if let Some(cells) = old {
            cells.except(new, |x, y| self.remove_cell(id, x, y));
        } else {
            Arc::make_mut(&mut self.large).retain(|&(i, _)| i != id);
        }
        if let Some(cells) = new {
            cells.except(old, |x, y| self.add_cell(id, x, y));
        } else {
            Arc::make_mut(&mut self.large).push((id, after));
        }
    }
    pub fn query(&self, center: Vec3, radius: f32) -> Vec<usize> {
        let x0 = ((center.x - radius) / CELL).floor() as i32;
        let x1 = ((center.x + radius) / CELL).floor() as i32;
        let y0 = ((center.y - radius) / CELL).floor() as i32;
        let y1 = ((center.y + radius) / CELL).floor() as i32;
        let mut found = Vec::new();
        for (_, row) in self.rows.range(x0..=x1) {
            for (_, ids) in row.range(y0..=y1) {
                found.extend_from_slice(ids);
            }
        }
        for &(id, b) in self.large.iter() {
            if b.within_radius(center, radius) {
                found.push(id);
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extreme_finite_bounds_use_overflow_storage_without_integer_overflow() {
        let mut index = SpatialIndex::default();
        index.insert(
            7,
            Bounds {
                min: Vec3::new(-1e30, -1e30, 0.),
                max: Vec3::new(1e30, 1e30, 1.),
            },
        );
        assert_eq!(index.query(Vec3::default(), 1.), vec![7]);
        assert!(index.rows.is_empty());
    }
    #[test]
    fn crossing_cells_and_large_items_are_found_once() {
        let mut index = SpatialIndex::default();
        index.insert(
            0,
            Bounds {
                min: Vec3::new(30., 30., 0.),
                max: Vec3::new(35., 35., 2.),
            },
        );
        index.insert(
            1,
            Bounds {
                min: Vec3::new(-1000., -1000., 0.),
                max: Vec3::new(1000., 1000., 1.),
            },
        );
        assert_eq!(index.query(Vec3::new(34., 34., 0.), 1.), vec![0, 1]);
        assert_eq!(index.query(Vec3::new(-500., -500., 0.), 1.), vec![1]);
    }

    fn span(x0: f32, x1: f32) -> Bounds {
        Bounds {
            min: Vec3::new(x0, 1., 0.),
            max: Vec3::new(x1, 2., 1.),
        }
    }

    #[test]
    fn relocation_preserves_unchanged_cells_and_old_readers() {
        let mut index = SpatialIndex::default();
        index.insert(1, span(1., 40.));
        index.insert(2, span(97., 98.));
        let frozen = index.clone();
        index.relocate(1, span(1., 40.), span(5., 43.));
        assert!(Arc::ptr_eq(&index.rows, &frozen.rows));
        index.relocate(1, span(5., 43.), span(33., 70.));
        assert!(Arc::ptr_eq(&index.rows[&1][&0], &frozen.rows[&1][&0]));
        assert!(Arc::ptr_eq(&index.rows[&3], &frozen.rows[&3]));
        assert_eq!(frozen.query(Vec3::new(1., 1., 0.), 0.), [1]);
        assert!(index.query(Vec3::new(1., 1., 0.), 0.).is_empty());
        assert_eq!(index.query(Vec3::new(68., 1., 0.), 0.), [1]);
        assert!(frozen.query(Vec3::new(68., 1., 0.), 0.).is_empty());
    }

    #[test]
    fn relocation_matches_fresh_index_for_negative_and_oversized_bounds() {
        let mut index = SpatialIndex::default();
        let mut old = span(1., 31.);
        index.insert(7, old);
        for new in [
            span(-32., 32.),
            span(-10000., 10.),
            span(0., 9999.),
            span(64., 65.),
        ] {
            let frozen = index.clone();
            index.relocate(7, old, new);
            let mut fresh = SpatialIndex::default();
            fresh.insert(7, new);
            let mut previous = SpatialIndex::default();
            previous.insert(7, old);
            for x in [-50., -32., -1., 0., 31., 32., 64., 3000.] {
                let p = Vec3::new(x, 1., 0.);
                assert_eq!(index.query(p, 0.), fresh.query(p, 0.));
                assert_eq!(frozen.query(p, 0.), previous.query(p, 0.));
            }
            old = new;
        }
    }
}
