use crate::spatial::SpatialIndex;
use crate::{Item, PhysicsStats, Space, World};
use io_types::Vec3;
use std::collections::HashMap;

/// Common read-only surface for synchronous worlds and immutable publications.
pub trait WorldView {
    /// Scene illumination; custom adapters may omit it and use the default.
    fn lighting(&self) -> Option<&crate::Lighting> { None }
    fn query_lights(&self, center: Vec3, radius: f32) -> Vec<usize> {
        self.lighting().map_or_else(Vec::new, |lighting| lighting.query(center, radius))
    }
    fn pose(&self, _item: u64) -> Option<&crate::PosePublication> {
        None
    }
    fn animation_error(&self) -> Option<&(u64, io_types::pose::PoseError)> {
        None
    }
    /// Custom world adapters can omit this; perception then resamples conservatively.
    fn changes(&self) -> Option<&crate::ChangeLog> {
        None
    }
    fn portals(&self) -> &[crate::Portal] {
        &[]
    }
    fn space_location(&self, id: u64) -> Option<crate::SpaceLocation> {
        self.item(id).map(|_| crate::SpaceLocation::Exterior)
    }
    fn interiors(&self) -> &[crate::Interior] {
        &[]
    }
    fn terrain(&self) -> Option<&crate::HeightField> {
        None
    }
    fn space(&self) -> &Space;
    fn items(&self) -> &crate::ItemStore;
    fn item(&self, id: u64) -> Option<&Item>;
    fn query(&self, center: Vec3, radius: f32) -> Vec<usize>;
    /// Conservative candidates with colliders or character bodies. Adapters may
    /// fall back to the general query without changing collision semantics.
    fn query_physical(&self, center: Vec3, radius: f32) -> Vec<usize> {
        self.query(center, radius)
    }
    fn revision(&self) -> u64;
    fn spatial_revision(&self) -> u64;
    fn navigation_revision(&self) -> u64 {
        self.spatial_revision()
    }
    fn physics_stats(&self) -> PhysicsStats;
    fn physics_error(&self) -> Option<&str>;
}

/// Immutable world version. Writers detach shared pages and index cells on
/// mutation. Capturing a view never walks the items or either spatial index.
#[derive(Clone)]
pub struct WorldSnapshot {
    #[cfg(feature = "snapshot-profiling")]
    pub(crate) profile_origin: io_profiler::Context,
    #[cfg(feature = "snapshot-profiling")]
    pub(crate) profile_tick: u64,
    pub(crate) poses: std::sync::Arc<HashMap<u64, crate::PosePublication>>,
    pub(crate) animation_error: Option<(u64, io_types::pose::PoseError)>,
    pub(crate) changes: std::sync::Arc<crate::ChangeLog>,
    pub(crate) interiors: std::sync::Arc<[crate::Interior]>,
    pub(crate) portals: std::sync::Arc<[crate::Portal]>,
    pub(crate) locations: std::sync::Arc<[crate::SpaceLocation]>,
    pub(crate) terrain: Option<std::sync::Arc<crate::HeightField>>,
    pub(crate) lighting: std::sync::Arc<crate::Lighting>,
    pub(crate) space: Space,
    pub(crate) items: crate::ItemStore,
    pub(crate) index: SpatialIndex,
    pub(crate) physical_index: SpatialIndex,
    pub(crate) by_id: std::sync::Arc<HashMap<u64, usize>>,
    pub(crate) revision: u64,
    pub(crate) spatial_revision: u64,
    pub(crate) navigation_revision: u64,
    pub(crate) physics_stats: PhysicsStats,
    pub(crate) physics_error: Option<String>,
}

/// A self-contained publication. The count describes the producer's marks
/// since the last drain, even when a consumer skips intermediate versions.
#[derive(Clone)]
pub struct WorldUpdate {
    pub(crate) snapshot: WorldSnapshot,
    pub(crate) changed_item_count: usize,
}

impl WorldUpdate {
    pub fn changed_item_count(&self) -> usize { self.changed_item_count }

    pub fn into_snapshot(self) -> WorldSnapshot { self.snapshot }
}

impl WorldSnapshot {
    /// Move to the supplied version without replaying intervening changes.
    pub fn apply_update(&mut self, update: WorldUpdate) {
        assert_eq!(self.changes.identity(), update.snapshot.changes.identity(),
                   "world update belongs to another world");
        *self = update.into_snapshot();
    }
}

// In the dedicated profiler, time cleanup on whichever thread owns the last
// reference. Remaining shared/small fields still drop normally afterward.
#[cfg(feature = "snapshot-profiling")]
impl Drop for WorldSnapshot {
    fn drop(&mut self) {
        if !io_profiler::enabled() { return; }
        io_profiler::with_tick(self.profile_tick, || io_profiler::with_context(self.profile_origin, || {
            use io_profiler::{measure,Phase};
            measure(Phase::DropPoses, || drop(std::mem::take(&mut self.poses)));
            measure(Phase::DropItems, || drop(std::mem::take(&mut self.items)));
            measure(Phase::DropVisualIndex, || drop(std::mem::take(&mut self.index)));
            measure(Phase::DropPhysicalIndex, || drop(std::mem::take(&mut self.physical_index)));
        }));
    }
}

impl WorldView for WorldSnapshot {
    fn lighting(&self) -> Option<&crate::Lighting> { Some(&self.lighting) }
    fn pose(&self, item: u64) -> Option<&crate::PosePublication> {
        self.poses.get(&item)
    }
    fn animation_error(&self) -> Option<&(u64, io_types::pose::PoseError)> {
        self.animation_error.as_ref()
    }
    fn changes(&self) -> Option<&crate::ChangeLog> {
        Some(&self.changes)
    }
    fn portals(&self) -> &[crate::Portal] {
        &self.portals
    }
    fn space_location(&self, id: u64) -> Option<crate::SpaceLocation> {
        self.by_id
            .get(&id)
            .map(|&i| self.locations.get(i).copied().unwrap_or_default())
    }
    fn interiors(&self) -> &[crate::Interior] {
        &self.interiors
    }
    fn terrain(&self) -> Option<&crate::HeightField> {
        self.terrain.as_deref()
    }
    fn space(&self) -> &Space {
        &self.space
    }
    fn items(&self) -> &crate::ItemStore {
        &self.items
    }
    fn item(&self, id: u64) -> Option<&Item> {
        self.by_id.get(&id).map(|&i| &self.items[i])
    }
    fn query(&self, center: Vec3, radius: f32) -> Vec<usize> {
        if !center.finite() || !radius.is_finite() || radius < 0. {
            return Vec::new();
        }
        self.index.query(center, radius)
    }
    fn query_physical(&self, center: Vec3, radius: f32) -> Vec<usize> {
        if !center.finite() || !radius.is_finite() || radius < 0. { return Vec::new(); }
        self.physical_index.query(center, radius)
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn spatial_revision(&self) -> u64 {
        self.spatial_revision
    }
    fn navigation_revision(&self) -> u64 {
        self.navigation_revision
    }
    fn physics_stats(&self) -> PhysicsStats {
        self.physics_stats
    }
    fn physics_error(&self) -> Option<&str> {
        self.physics_error.as_deref()
    }
}

impl WorldView for World {
    fn lighting(&self) -> Option<&crate::Lighting> { Some(self.lighting()) }
    fn pose(&self, item: u64) -> Option<&crate::PosePublication> {
        self.pose(item)
    }
    fn animation_error(&self) -> Option<&(u64, io_types::pose::PoseError)> {
        self.animation_error()
    }
    fn changes(&self) -> Option<&crate::ChangeLog> {
        Some(self.changes())
    }
    fn portals(&self) -> &[crate::Portal] {
        self.portals()
    }
    fn space_location(&self, id: u64) -> Option<crate::SpaceLocation> {
        self.space_location(id)
    }
    fn interiors(&self) -> &[crate::Interior] {
        self.interiors()
    }
    fn terrain(&self) -> Option<&crate::HeightField> {
        self.terrain()
    }
    fn space(&self) -> &Space {
        self.space()
    }
    fn items(&self) -> &crate::ItemStore {
        self.items()
    }
    fn item(&self, id: u64) -> Option<&Item> {
        self.item(id)
    }
    fn query(&self, center: Vec3, radius: f32) -> Vec<usize> {
        self.query(center, radius)
    }
    fn query_physical(&self, center: Vec3, radius: f32) -> Vec<usize> {
        self.query_physical(center, radius)
    }
    fn revision(&self) -> u64 {
        self.revision()
    }
    fn spatial_revision(&self) -> u64 {
        self.spatial_revision()
    }
    fn navigation_revision(&self) -> u64 {
        self.navigation_revision()
    }
    fn physics_stats(&self) -> PhysicsStats {
        self.physics_stats()
    }
    fn physics_error(&self) -> Option<&str> {
        self.physics_error()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_retains_item_and_spatial_state_after_world_changes() {
        let mut world = World::new(
            Space::new(Vec3::new(1000., 1000., 1000.)),
            vec![Item {
                id: 1,
                ..Item::default()
            }],
        );
        let snapshot = world.snapshot();
        let old_revision = snapshot.revision();
        assert!(world.set_pose(1, Vec3::new(100., 100., 0.), 0.));
        assert_eq!(snapshot.item(1).unwrap().transform.anchor, Vec3::default());
        assert_eq!(snapshot.revision(), old_revision);
        assert!(snapshot.query(Vec3::new(100., 100., 0.), 1.).is_empty());
        assert_eq!(world.query(Vec3::new(100., 100., 0.), 1.), vec![0]);
        assert!(snapshot.query(Vec3::default(), f32::NAN).is_empty());
    }

    #[test]
    fn physical_query_excludes_decor_and_tracks_movement_in_each_snapshot() {
        let mut world = World::new(Space::new(Vec3::new(1000.,1000.,100.)), vec![
            Item { id: 1, ..Item::default() },
            Item { id: 2, character_body: Some(crate::CharacterBody {
                radius: 0.35, height: 1.8, max_slope: 0.8,
            }), ..Item::default() },
        ]);
        let old = world.snapshot();
        assert_eq!(world.query_physical(Vec3::default(), 2.), vec![1]);
        assert!(world.set_pose(2, Vec3::new(100.,100.,0.), 0.));
        assert_eq!(world.query_physical(Vec3::new(100.,100.,0.), 2.), vec![1]);
        // A swept/interpolated bound may conservatively retain the old position.
        assert!(world.set_pose(2, Vec3::new(100.,100.,0.), 0.));
        assert!(world.query_physical(Vec3::default(), 2.).is_empty());
        assert_eq!(old.query_physical(Vec3::default(), 2.), vec![1]);
        assert!(old.query_physical(Vec3::new(100.,100.,0.), 2.).is_empty());
    }
}
