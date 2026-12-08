//! Camera-local visibility and world-space scenery. Only a successfully prepared
//! frame advances the cursor. Missing history forces both passes to resample.
use super::{multiply_transforms, Instance, InstancePatch};
use crate::{camera_projection::CameraProjection, model::ModelLibrary};
use io_types::{Bounds, Vec3};
use io_world::{BodyKind, ChangeSource, Item, WorldView};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Visibility {
    cursor: Option<(u64, u64)>,
    pub view: Option<CameraProjection>,
    pub shadow: Option<(Vec3, Vec3, f32)>,
    pub main_pass: Pass,
    pub shadow_pass: Pass,
    pub scenery: HashMap<u64, Geometry>,
    pub changed: Vec<u64>,
}

impl Visibility {
    pub fn begin(&mut self, world: &dyn WorldView) -> bool {
        self.changed.clear();
        let previous = self.cursor.take();
        let changes = world.changes().and_then(|log| {
            let (identity, cursor) = previous?;
            if identity != log.identity() {
                return None;
            }
            log.since(cursor)
        });
        if let Some(changes) = changes {
            for change in changes {
                match change.source {
                    ChangeSource::Item(id) => {
                        if self.scenery.remove(&id).is_some() {
                            self.changed.push(id);
                        }
                    }
                    ChangeSource::Terrain => {
                        self.reset();
                        return false;
                    }
                }
            }
            true
        } else {
            self.reset();
            false
        }
    }

    fn reset(&mut self) {
        self.view = None;
        self.shadow = None;
        self.scenery.clear();
        self.main_pass.clear();
        self.shadow_pass.clear();
    }

    pub fn commit(&mut self, world: &dyn WorldView, view: CameraProjection) {
        // Avoid keeping every batch a camera has ever visited. Allow some slack
        // near query boundaries so walking back and forth reuses recent geometry.
        let main = &self.main_pass.static_indices;
        let shadow = &self.shadow_pass.static_indices;
        let count = main.len()
            + if self.shadow.is_some() {
                shadow.len()
            } else {
                0
            };
        if self.scenery.len() > 2 * count.max(256) {
            self.scenery.retain(|id, _| {
                main.contains_key(id) || (self.shadow.is_some() && shadow.contains_key(id))
            });
        }
        self.cursor = world.changes().map(|log| (log.identity(), log.cursor()));
        self.view = Some(view);
    }

    pub fn disable_shadow(&mut self) {
        if self.shadow.take().is_some() {
            // Changes while this pass is disabled must be classified on resume.
            self.shadow_pass.clear();
        }
    }
}

pub(super) struct Geometry {
    pub bounds: Bounds,
    pub transform: [f32; 16],
    placements: Vec<Placement>,
    pub version: u64,
}

pub(super) struct Placement {
    pub bounds: Bounds,
    pub transform: [f32; 16],
    pub last_visible: u64,
    pub lod: usize,
}

impl Geometry {
    pub fn new(item: &Item, serial: u64) -> Self {
        Self {
            bounds: item.visibility_bounds(),
            transform: item.render_transform(1.),
            placements: Vec::new(),
            version: serial,
        }
    }

    pub fn placements(
        &mut self,
        item: &Item,
        batch: &crate::model::FoliageBatch,
    ) -> &mut [Placement] {
        if self.placements.is_empty() {
            self.placements
                .extend(batch.instances.iter().map(|p| Placement {
                    bounds: item.transform.bounds(p.bounds),
                    transform: multiply_transforms(self.transform, p.transform),
                    last_visible: 0,
                    lod: 0,
                }));
        }
        &mut self.placements
    }
}

fn live(item: &Item, library: &ModelLibrary) -> bool {
    item.needs_simulation()
        || item.character_body.is_some()
        || item.joint_attachment.is_some()
        || item
            .physics_body
            .as_ref()
            .is_some_and(|b| b.kind != BodyKind::Static)
        || item
            .renderable
            .as_ref()
            .and_then(|r| library.appearance(r.appearance_id))
            .and_then(|a| library.mesh(a.base_mesh))
            .is_some_and(|model| model.joint_count() != 0)
}

/// Visibility and shadow volumes differ. Each keeps its own candidate list,
/// including live candidates that were culled on the previous frame.
#[derive(Default)]
pub(super) struct Pass {
    region: Option<(Vec3, f32, u64)>,
    candidates: Vec<usize>,
    live: Vec<usize>,
    live_batch: bool,
    static_indices: HashMap<u64, usize>,
    pub work: Vec<usize>,
    pub pending: Vec<Instance>,
    pub incremental: bool,
    pub selection: u64,
    previous_models: HashMap<u64, u32>,
    removed: HashSet<u64>,
}

impl Pass {
    fn clear(&mut self) {
        self.region = None;
        self.previous_models.clear();
    }

    pub fn select(
        &mut self,
        world: &dyn WorldView,
        library: &ModelLibrary,
        center: Vec3,
        radius: f32,
        same_view: bool,
        changed: &[u64],
    ) -> usize {
        let region = (center, radius, world.spatial_revision());
        let mut classify = self.region.is_none();
        if self.region != Some(region) {
            let candidates = world.query(center, radius);
            classify |= self.candidates != candidates;
            self.candidates = candidates;
            self.region = Some(region);
        }
        self.work.clear();
        self.pending.clear();
        self.incremental = same_view && !classify && !self.live_batch;
        if !classify {
            for id in changed {
                if let Some(&index) = self.static_indices.get(id) {
                    // A batch owns many generated IDs. Reconcile its complete
                    // selection if its parent moved or changed appearance.
                    if live(&world.items()[index], library) {
                        classify = true;
                        self.incremental = false;
                        break;
                    }
                    self.incremental &= !library.foliage.contains_key(id);
                    self.work.push(index);
                }
            }
        }
        if self.incremental {
            let has_changes = !self.work.is_empty();
            self.work.extend_from_slice(&self.live);
            if has_changes {
                self.work.sort_unstable();
            }
        } else {
            self.selection = self.selection.wrapping_add(1);
            self.work.clone_from(&self.candidates);
        }
        if classify {
            self.live.clear();
            self.live_batch = false;
            self.static_indices.clear();
            for &index in &self.candidates {
                let item = &world.items()[index];
                if live(item, library) {
                    self.live.push(index);
                    self.live_batch |= library.foliage.contains_key(&item.id);
                } else {
                    self.static_indices.insert(item.id, index);
                }
            }
        }
        self.candidates.len()
    }

    pub fn is_static(&self, id: u64) -> bool {
        self.static_indices.contains_key(&id)
    }

    /// Preserve the sorted draw list in place when only record contents change.
    /// A change of model or visibility requires regrouping the affected records.
    pub fn finish(&mut self, world: &dyn WorldView, output: &mut Vec<Instance>) -> InstancePatch {
        if !self.incremental {
            std::mem::swap(output, &mut self.pending);
            self.previous_models.clear();
            output.sort_unstable_by_key(|i| (i.model_id, i.item_id));
            return InstancePatch::between(&self.pending, output);
        }
        if self.previous_models.is_empty() && !self.work.is_empty() {
            self.previous_models
                .extend(output.iter().map(|i| (i.item_id, i.model_id)));
        }
        let mut first = output.len();
        let mut end = 0;
        self.removed.clear();
        for &index in &self.work {
            let id = world.items()[index].id;
            if self.previous_models.contains_key(&id) {
                self.removed.insert(id);
            }
        }
        self.pending.retain(|new| {
            if self.previous_models.get(&new.item_id) != Some(&new.model_id) {
                return true;
            }
            self.removed.remove(&new.item_id);
            let slot = output
                .binary_search_by_key(&(new.model_id, new.item_id), |i| (i.model_id, i.item_id))
                .expect("cached model must reference a visible instance");
            if output[slot] != *new {
                output[slot] = *new;
                first = first.min(slot);
                end = end.max(slot + 1);
            }
            false
        });
        if self.removed.is_empty() && self.pending.is_empty() {
            return InstancePatch {
                first,
                count: end.saturating_sub(first),
            };
        }
        if !self.removed.is_empty() {
            output.retain(|i| !self.removed.contains(&i.item_id));
            for id in &self.removed {
                self.previous_models.remove(id);
            }
        }
        if !self.pending.is_empty() {
            self.previous_models
                .extend(self.pending.iter().map(|i| (i.item_id, i.model_id)));
            output.append(&mut self.pending);
            output.sort_unstable_by_key(|i| (i.model_id, i.item_id));
        }
        InstancePatch {
            first: 0,
            count: output.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{camera::Camera, demo, projection::Frame};
    use std::path::Path;

    fn lighting() -> (ModelLibrary, io_world::World, Camera) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lighting.json");
        let library = ModelLibrary::load(&path).unwrap();
        let world = demo::world(&library).unwrap();
        let mut camera = Camera::new(Vec3::new(20., 20., 1.));
        camera.set_zoom(8.);
        camera.set_distance(15.);
        (library, world, camera)
    }

    fn assert_matches_fresh(
        frame: &Frame,
        world: &dyn WorldView,
        library: &ModelLibrary,
        camera: &Camera,
    ) {
        let mut fresh = Frame::default();
        fresh
            .build(world, camera, frame.serial, library, 1., &[], false)
            .unwrap();
        assert_eq!(frame.candidate_count, fresh.candidate_count);
        assert_eq!(frame.shadow_instances, fresh.shadow_instances);
        assert_eq!(frame.instances.len(), fresh.instances.len());
        for (old, new) in frame.instances.iter().zip(&fresh.instances) {
            assert_eq!(
                Instance {
                    version: new.version,
                    ..*old
                },
                *new
            );
        }
    }

    #[test]
    fn each_camera_consumes_its_own_changes_and_patches_both_passes() {
        let (library, mut world, camera) = lighting();
        let mut a = Frame::default();
        let mut b = Frame::default();
        a.build(&world, &camera, 1, &library, 1., &[], false)
            .unwrap();
        b.build(&world, &camera, 2, &library, 1., &[], false)
            .unwrap();
        a.build(&world, &camera, 3, &library, 1., &[], false)
            .unwrap();
        assert!(a.visibility.main_pass.work.is_empty());
        assert!(a.visibility.shadow_pass.work.is_empty());
        assert_eq!(a.updates.main.count, 0);
        assert_eq!(a.updates.shadow.count, 0);
        for x in [20., 21.] {
            assert!(world.set_pose(2, Vec3::new(x, 19., 0.), 0.));
        }
        let snapshot = world.snapshot();
        for (frame, base) in [(&mut a, 3), (&mut b, 2)] {
            frame
                .build(&snapshot, &camera, base + 2, &library, 1., &[], false)
                .unwrap();
            assert_eq!(frame.visibility.main_pass.work, [1]);
            assert_eq!(frame.visibility.shadow_pass.work, [1]);
            assert_eq!(frame.updates.base_serial, base);
            assert_eq!(frame.updates.main.count, 1);
            assert_eq!(frame.updates.shadow.count, 1);
            assert_matches_fresh(frame, &snapshot, &library, &camera);
        }
        // Cross a view boundary within the same cell, then leave the query entirely.
        for (step, x) in [31., 200., 19.].into_iter().enumerate() {
            assert!(world.set_pose(2, Vec3::new(x, 19., 0.), 0.));
            a.build(&world, &camera, step as u64 + 6, &library, 1., &[], false)
                .unwrap();
            assert_matches_fresh(&a, &world, &library, &camera);
        }
    }

    #[test]
    fn history_gaps_world_changes_and_camera_changes_resample_scenery() {
        let (library, mut world, mut camera) = lighting();
        let mut frame = Frame::default();
        frame
            .build(&world, &camera, 1, &library, 1., &[], false)
            .unwrap();
        for step in 0..4100 {
            assert!(world.set_pose(2, Vec3::new(20. + (step % 2) as f32, 19., 0.), 0.));
        }
        frame
            .build(&world, &camera, 2, &library, 1., &[], false)
            .unwrap();
        assert_eq!(frame.updates.base_serial, 0);
        assert_matches_fresh(&frame, &world, &library, &camera);
        let other = demo::world(&library).unwrap();
        frame
            .build(&other, &camera, 3, &library, 1., &[], false)
            .unwrap();
        assert_eq!(frame.updates.base_serial, 0);
        assert_matches_fresh(&frame, &other, &library, &camera);
        camera.orbit(1., 0.05);
        camera.set_viewport(360, 440);
        frame
            .build(&other, &camera, 4, &library, 1., &[], false)
            .unwrap();
        assert_matches_fresh(&frame, &other, &library, &camera);
    }
}
