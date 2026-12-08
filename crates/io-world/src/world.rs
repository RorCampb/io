use crate::spatial::SpatialIndex;
use crate::{Axis, BodyKind, ContactEvent, Effect, Item, PhysicsSettings, PhysicsStats, Space};
use io_types::{Rotation, Vec3, VisualStateId};
use std::collections::HashMap;

pub struct World {
    pub(crate) poses: std::sync::Arc<HashMap<u64, crate::PosePublication>>,
    pub(crate) pose_recycle: HashMap<u64, Vec<std::sync::Arc<Vec<io_types::pose::LocalPose>>>>,
    pub(crate) animation_runtime: crate::animation::AnimationRuntime,
    pub(crate) animation_error: Option<(u64, io_types::pose::PoseError)>,
    pub(crate) pose_time: f64,
    changes: std::sync::Arc<crate::ChangeLog>,
    interiors: std::sync::Arc<[crate::Interior]>,
    portals: std::sync::Arc<[crate::Portal]>,
    locations: std::sync::Arc<[crate::SpaceLocation]>,
    terrain: Option<std::sync::Arc<crate::HeightField>>,
    lighting: std::sync::Arc<crate::Lighting>,
    space: Space,
    items: crate::ItemStore,
    index: SpatialIndex,
    physical_index: SpatialIndex,
    revision: u64,
    spatial_revision: u64,
    navigation_revision: u64,
    by_id: std::sync::Arc<HashMap<u64, usize>>,
    physics_indices: Vec<usize>,
    // Stable superset; depletion can start an animation on an otherwise static item.
    simulation_candidates: Vec<usize>,
    physics_settings: PhysicsSettings,
    physics_stats: PhysicsStats,
    contacts: Vec<ContactEvent>,
    physics_error: Option<String>,
    physics_runtime: crate::physics::Runtime,
    // Deduplicate change counts for publication diagnostics. Snapshot correctness
    // is independent of these marks, including for concurrent planning jobs.
    publication_dirty: Vec<bool>,
    publication_items: Vec<usize>,
}
impl World {
    fn mark_publication_item(&mut self, index: usize) {
        if !self.publication_dirty[index] {
            self.publication_dirty[index] = true;
            self.publication_items.push(index);
        }
    }
    pub(crate) fn set_joint_attachment(&mut self, child: u64, attachment: Option<std::sync::Arc<crate::JointAttachment>>) {
        if let Some(&index) = self.by_id.get(&child) {
            let old_bounds = self.items[index].spatial_bounds();
            match &attachment {
                Some(binding) => { self.animation_runtime.attached_items.insert(child, binding.clone()); }
                None => { self.animation_runtime.attached_items.remove(&child); }
            }
            self.items[index].joint_attachment = attachment;
            let new_bounds = self.items[index].spatial_bounds();
            if old_bounds != new_bounds {
                self.index.relocate(index, old_bounds, new_bounds);
                self.spatial_revision = self.spatial_revision.wrapping_add(1);
            }
            self.record_item(index, old_bounds, false);
            self.revision = self.revision.wrapping_add(1);
        }
    }
    pub fn snapshot(&self) -> crate::WorldSnapshot {
        #[cfg(feature = "snapshot-profiling")]
        if io_profiler::enabled() { return self.profiled_snapshot(); }
        crate::WorldSnapshot {
            #[cfg(feature = "snapshot-profiling")]
            profile_origin: io_profiler::Context::Other,
            #[cfg(feature = "snapshot-profiling")]
            profile_tick: 0,
            poses: self.poses.clone(),
            animation_error: self.animation_error.clone(),
            changes: self.changes.clone(),
            interiors: self.interiors.clone(),
            portals: self.portals.clone(),
            locations: self.locations.clone(),
            terrain: self.terrain.clone(),
            lighting: self.lighting.clone(),
            space: self.space.clone(),
            items: self.items.clone(),
            index: self.index.clone(),
            physical_index: self.physical_index.clone(),
            by_id: self.by_id.clone(),
            revision: self.revision,
            spatial_revision: self.spatial_revision,
            navigation_revision: self.navigation_revision,
            physics_stats: self.physics_stats,
            physics_error: self.physics_error.clone(),
        }
    }
    /// Publish the current version and reset the unique item count for the
    /// next publication. Other readers can call snapshot() without draining it.
    pub fn take_publication_update(&mut self) -> crate::WorldUpdate {
        let changed_item_count = self.publication_items.len();
        for index in self.publication_items.drain(..) {
            self.publication_dirty[index] = false;
        }
        crate::WorldUpdate { snapshot: self.snapshot(), changed_item_count }
    }
    #[cfg(feature = "snapshot-profiling")]
    fn profiled_snapshot(&self) -> crate::WorldSnapshot {
        use io_profiler::{measure, Phase};
        let poses=measure(Phase::ClonePoses, || self.poses.clone());
        let (animation_error,changes,interiors,portals,locations,terrain,lighting,space,by_id,physics_error)=
            measure(Phase::CloneOther, || (self.animation_error.clone(),self.changes.clone(),
                self.interiors.clone(),self.portals.clone(),self.locations.clone(),self.terrain.clone(),
                self.lighting.clone(),self.space.clone(),self.by_id.clone(),self.physics_error.clone()));
        let items=measure(Phase::CloneItems, || self.items.clone());
        let index=measure(Phase::CloneVisualIndex, || self.index.clone());
        let physical_index=measure(Phase::ClonePhysicalIndex, || self.physical_index.clone());
        crate::WorldSnapshot {
            profile_origin:io_profiler::context(),profile_tick:io_profiler::tick(),poses,animation_error,changes,interiors,portals,
            locations,terrain,lighting,space,items,index,physical_index,by_id,
            revision:self.revision,spatial_revision:self.spatial_revision,
            navigation_revision:self.navigation_revision,physics_stats:self.physics_stats,physics_error,
        }
    }
    pub fn new(space: Space, items: Vec<Item>) -> Self {
        Self::try_new(space, items).expect("invalid initial world")
    }
    pub fn try_new(space: Space, mut items: Vec<Item>) -> Result<Self, String> {
        let mut index = SpatialIndex::default();
        let mut physical_index = SpatialIndex::default();
        let mut by_id = HashMap::new();
        for item in &mut items {
            if item.joint_attachment.is_some() { return Err("bind joint attachments after registering poses".into()); }
            item.transform.snap();
            item.validate()
                .map_err(|e| format!("item {}: {e}", item.id))?;
            if let Some(body) = &mut item.physics_body {
                body.wake();
            }
            if item.durability.as_ref().is_some_and(|d| d.current() == 0) {
                item.apply_depletion();
            }
            item.transform.snap();
        }
        for (id, item) in items.iter().enumerate() {
            if by_id.insert(item.id, id).is_some() {
                return Err(format!("duplicate item ID: {}", item.id));
            }
            index.insert(id, item.spatial_bounds());
            if item.collider.is_some() || item.character_body.is_some() {
                physical_index.insert(id, item.spatial_bounds());
            }
        }
        let physics_indices: Vec<_> = items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| item.physics_body.as_ref().map(|_| i))
            .collect();
        let simulation_candidates = items.iter().enumerate()
            .filter_map(|(i,item)| (item.needs_simulation() || item.depletion_response.as_ref()
                .is_some_and(|response|matches!(response.animation,crate::DepletionAnimation::PlayOnce(_)))).then_some(i))
            .collect();
        let items = crate::ItemStore::from(items);
        let physics_runtime = crate::physics::Runtime::from_items(&items, &physics_indices);
        let item_count = items.len();
        Ok(Self {
            poses: Default::default(),
            pose_recycle: HashMap::new(),
            animation_runtime: Default::default(),
            animation_error: None,
            pose_time: 0.,
            changes: Default::default(),
            interiors: Default::default(),
            portals: Default::default(),
            locations: Default::default(),
            terrain: None,
            lighting: Default::default(),
            space,
            items,
            index,
            physical_index,
            revision: 0,
            spatial_revision: 0,
            navigation_revision: 0,
            by_id: by_id.into(),
            physics_indices,
            simulation_candidates,
            physics_settings: PhysicsSettings::default(),
            physics_stats: PhysicsStats::default(),
            contacts: Vec::new(),
            physics_error: None,
            physics_runtime,
            publication_dirty: vec![false; item_count],
            publication_items: Vec::new(),
        })
    }
    pub fn physics_indices(&self) -> &[usize] {
        &self.physics_indices
    }
    /// Items which can need animation/motion, plus dynamically registered poses.
    /// The caller must still check the current component state and region bounds.
    pub fn simulation_candidates(&self) -> impl Iterator<Item = usize> + '_ {
        self.simulation_candidates.iter().copied().chain(
            self.poses.keys().filter_map(|id| self.by_id.get(id).copied()))
    }
    pub fn lighting(&self) -> &crate::Lighting { &self.lighting }
    pub fn set_lighting(&mut self, lighting: crate::Lighting) {
        self.lighting = std::sync::Arc::new(lighting);
        self.revision = self.revision.wrapping_add(1);
    }
    pub(crate) fn animation_changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub(crate) fn animation_binding_changed(&mut self) {
        self.animation_changed();
        self.spatial_revision = self.spatial_revision.wrapping_add(1);
    }
    pub fn changes(&self) -> &crate::ChangeLog {
        &self.changes
    }
    fn record_item(&mut self, index: usize, before: io_types::Bounds, occlusion: bool) {
        self.mark_publication_item(index);
        let item = &self.items[index];
        std::sync::Arc::make_mut(&mut self.changes).record(
            crate::ChangeSource::Item(item.id),
            Some(before),
            Some(item.spatial_bounds()),
            occlusion,
        );
    }
    pub fn terrain(&self) -> Option<&crate::HeightField> {
        self.terrain.as_deref()
    }
    pub fn interiors(&self) -> &[crate::Interior] {
        &self.interiors
    }
    pub fn set_interiors(&mut self, values: Vec<crate::Interior>) -> Result<(), String> {
        self.set_space_layout(values, Vec::new())
    }
    pub fn set_space_layout(
        &mut self,
        regions: Vec<crate::Interior>,
        portals: Vec<crate::Portal>,
    ) -> Result<(), String> {
        crate::validate_layout(&regions, &portals)?;
        self.locations = if regions.is_empty() {
            Default::default()
        } else {
            self.items
                .iter()
                .map(|i| crate::locate_space(&regions, i.transform.anchor))
                .collect()
        };
        self.interiors = regions.into();
        self.portals = portals.into();
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
    pub fn portals(&self) -> &[crate::Portal] {
        &self.portals
    }
    pub fn space_location(&self, id: u64) -> Option<crate::SpaceLocation> {
        self.by_id
            .get(&id)
            .map(|&i| self.locations.get(i).copied().unwrap_or_default())
    }
    fn moved_location(&mut self, index: usize, start: Vec3, end: Vec3) {
        if start == end {
            return;
        }
        if let Some(&old) = self.locations.get(index) {
            let next = if self.portals.is_empty() {
                crate::locate_space(&self.interiors, end)
            } else {
                crate::advance_location(&self.portals, old, start, end)
            };
            if old != next { std::sync::Arc::make_mut(&mut self.locations)[index] = next; }
        }
    }
    /// Teleports reclassify containment; ordinary set_pose follows portal crossings.
    pub fn teleport_pose(&mut self, id: u64, anchor: Vec3, rotation: Rotation) -> bool {
        if !self.set_pose_3d(id, anchor, rotation) {
            return false;
        }
        if !self.locations.is_empty() {
            std::sync::Arc::make_mut(&mut self.locations)[self.by_id[&id]] = crate::locate_space(&self.interiors, anchor);
        }
        true
    }
    pub fn set_terrain(&mut self, terrain: crate::HeightField) {
        std::sync::Arc::make_mut(&mut self.changes).record(
            crate::ChangeSource::Terrain,
            None,
            None,
            true,
        );
        self.terrain = Some(std::sync::Arc::new(terrain));
        self.navigation_revision = self.navigation_revision.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn physics_stats(&self) -> PhysicsStats {
        self.physics_stats
    }
    pub fn physics_settings(&self) -> PhysicsSettings {
        self.physics_settings
    }
    /// Fresh geometry check, including sleeping bodies, independent of solver anchors.
    pub fn physics_overlap_audit(&self) -> crate::PhysicsOverlapAudit {
        crate::physics::overlap_audit(
            &self.items,
            &self.physics_indices,
            self.physics_settings.cell_size,
        )
    }
    /// Enables expensive observational contact replay, not an adaptive solver.
    pub fn set_contact_diagnostics(&mut self, enabled: bool) {
        self.physics_runtime.diagnostics = enabled.then(Default::default);
    }
    pub fn contact_diagnostics(&self) -> Option<&crate::ContactDiagnostics> {
        self.physics_runtime.diagnostics.as_ref()
    }
    pub fn contacts(&self) -> &[ContactEvent] {
        &self.contacts
    }
    pub fn physics_error(&self) -> Option<&str> {
        self.physics_error.as_deref()
    }
    pub fn set_physics_settings(&mut self, settings: PhysicsSettings) -> Result<(), String> {
        settings.validate()?;
        if settings != self.physics_settings {
            self.physics_runtime.invalidate_contacts();
            for &i in &self.physics_indices {
                self.items[i].physics_body.as_mut().unwrap().wake();
            }
            for position in 0..self.physics_indices.len() {
                self.mark_publication_item(self.physics_indices[position]);
            }
            self.physics_runtime.wake_all();
            self.revision = self.revision.wrapping_add(1);
        }
        self.physics_settings = settings;
        Ok(())
    }
    pub fn apply_impulse(&mut self, id: u64, impulse: Vec3, point: Vec3) -> bool {
        let Some(&index) = self.by_id.get(&id) else {
            return false;
        };
        if !self.physics_runtime.apply_impulse(index, impulse, point) {
            return false;
        }
        self.physics_runtime
            .write_velocity(index, self.items[index].physics_body.as_mut().unwrap());
        self.mark_publication_item(index);
        self.revision = self.revision.wrapping_add(1);
        true
    }
    /// Atomically transfers a non-physical item's pose to a new dynamic body.
    /// The physics topology changes, so index-based solver caches are rebuilt.
    pub fn attach_dynamic_body(
        &mut self,
        id: u64,
        body: crate::PhysicsBody,
        collider: crate::Collider,
        impulse: Vec3,
        point: Vec3,
    ) -> Result<(), String> {
        let &index = self.by_id.get(&id).ok_or("unknown item")?;
        if self.items[index].physics_body.is_some() || body.kind != BodyKind::Dynamic {
            return Err("dynamic attachment requires a non-physical item".into());
        }
        let mut candidate = self.items[index].clone();
        candidate.character_body = None;
        candidate.physics_body = Some(body);
        candidate.collider = Some(collider);
        candidate.transform.snap();
        candidate.validate()?;
        if !crate::physics::apply_impulse(&mut candidate, impulse, point) {
            return Err("invalid initial impulse".into());
        }
        let old = self.items[index].spatial_bounds();
        let new = candidate.spatial_bounds();
        self.index.relocate(index, old, new);
        if self.items[index].collider.is_some() || self.items[index].character_body.is_some() {
            self.physical_index.relocate(index, old, new);
        } else {
            self.physical_index.insert(index, new);
        }
        self.items[index] = candidate;
        self.record_item(index, old, true);
        self.physics_indices.push(index);
        self.physics_indices.sort_unstable();
        for &i in &self.physics_indices {
            self.items[i].physics_body.as_mut().unwrap().wake();
        }
        for position in 0..self.physics_indices.len() {
            self.mark_publication_item(self.physics_indices[position]);
        }
        let diagnostics = self.physics_runtime.diagnostics.take();
        self.physics_runtime =
            crate::physics::Runtime::from_items(&self.items, &self.physics_indices);
        self.physics_runtime.diagnostics = diagnostics;
        self.contacts.clear();
        self.physics_stats = PhysicsStats::default();
        self.navigation_revision = self.navigation_revision.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
        self.spatial_revision = self.spatial_revision.wrapping_add(1);
        Ok(())
    }
    pub fn set_gravity_scale(&mut self, id: u64, scale: f32) -> bool {
        if !scale.is_finite() || !(-10.0..=10.).contains(&scale) {
            return false;
        }
        let Some(&index) = self.by_id.get(&id) else {
            return false;
        };
        let Some(body) = &mut self.items[index].physics_body else {
            return false;
        };
        if body.kind != BodyKind::Dynamic {
            return false;
        }
        let changed = body.gravity_scale != scale;
        if changed {
            self.physics_runtime.invalidate_body_contacts(id);
            body.wake();
        }
        body.gravity_scale = scale;
        self.physics_runtime.set_gravity_scale(index, scale, changed);
        self.mark_publication_item(index);
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn set_kinematic_target(&mut self, id: u64, anchor: Vec3, rotation: Rotation) -> bool {
        if !crate::physics::bounded(anchor, 1e6) {
            return false;
        }
        let Some(&index) = self.by_id.get(&id) else {
            return false;
        };
        let Some(body) = &mut self.items[index].physics_body else {
            return false;
        };
        if body.kind != BodyKind::Kinematic {
            return false;
        }
        body.target = Some((anchor, rotation));
        self.mark_publication_item(index);
        true
    }
    pub fn space(&self) -> &Space {
        &self.space
    }
    pub fn items(&self) -> &crate::ItemStore {
        &self.items
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn spatial_revision(&self) -> u64 {
        self.spatial_revision
    }
    /// Physical scenery changes invalidate navigation; actor movement and animation do not.
    pub fn navigation_revision(&self) -> u64 {
        self.navigation_revision
    }
    pub fn item(&self, id: u64) -> Option<&Item> {
        self.by_id.get(&id).map(|&index| &self.items[index])
    }
    pub fn damage(&mut self, target: u64, amount: u32) -> bool {
        let Some(&index) = self.by_id.get(&target) else {
            return false;
        };
        let item = &mut self.items[index];
        let old_bounds = item.spatial_bounds();
        let Some(durability) = &mut item.durability else {
            return false;
        };
        if !durability.damage(amount) {
            return false;
        }
        if durability.current() == 0 {
            item.apply_depletion();
            let new_bounds = item.spatial_bounds();
            if new_bounds != old_bounds {
                self.index.relocate(index, old_bounds, new_bounds);
                if item.collider.is_some() || item.character_body.is_some() {
                    self.physical_index.relocate(index, old_bounds, new_bounds);
                }
                self.spatial_revision = self.spatial_revision.wrapping_add(1);
            }
        }
        self.record_item(index, old_bounds, false);
        self.revision = self.revision.wrapping_add(1);
        true
    }
    /// Restore durability on an intact item. This does not reverse depletion effects.
    pub fn restore_durability(&mut self, target: u64, amount: u32) -> bool {
        let Some(&index) = self.by_id.get(&target) else { return false; };
        let item = &mut self.items[index];
        let Some(value) = &item.durability else { return false; };
        if value.current() == 0 || amount == 0 { return false; }
        let next = value.current().saturating_add(amount).min(value.maximum());
        if next == value.current() { return false; }
        item.durability = Some(crate::Durability::new(next, value.maximum()).expect("bounded durability"));
        let bounds = item.spatial_bounds();
        self.record_item(index, bounds, false);
        self.revision = self.revision.wrapping_add(1);
        true
    }
    /// The caller resolves a valid state through the appearance catalog first.
    pub fn set_visual_state(&mut self, target: u64, state: VisualStateId) -> bool {
        let Some(&index) = self.by_id.get(&target) else {
            return false;
        };
        let Some(renderable) = &mut self.items[index].renderable else {
            return false;
        };
        if state.0 >= renderable.visual_state_count || renderable.visual_state == state {
            return false;
        }
        renderable.visual_state = state;
        let bounds = self.items[index].spatial_bounds();
        self.record_item(index, bounds, false);
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn set_pose(&mut self, item_id: u64, anchor: Vec3, yaw: f32) -> bool {
        let Ok(rotation) = Rotation::yaw(yaw) else {
            return false;
        };
        self.set_pose_3d(item_id, anchor, rotation)
    }
    /// Ensures the requested body height. An unchanged height succeeds without
    /// clearance queries or publication; this is not an overlap test.
    pub fn set_character_height(&mut self, id: u64, height: f32) -> bool {
        let Some(item) = self.item(id) else {
            return false;
        };
        let Some(mut shape) = item.character_body else {
            return false;
        };
        if item.motion.is_some() || item.physics_body.is_some() {
            return false;
        }
        if shape.height == height {
            return true;
        }
        shape.height = height;
        if !crate::character_fits(self, id, item.transform.anchor, shape) {
            return false;
        }
        let index = self.by_id[&id];
        let old = self.items[index].spatial_bounds();
        self.items[index].character_body = Some(shape);
        self.index.relocate(index, old, self.items[index].spatial_bounds());
        self.physical_index.relocate(index, old, self.items[index].spatial_bounds());
        self.record_item(index, old, false);
        self.spatial_revision = self.spatial_revision.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
        true
    }
    /// Clips are resolved by the asset adapter; this operation retains component ownership.
    pub fn set_animation(&mut self, id: u64, animation: crate::AnimationState) -> bool {
        let Some(&index) = self.by_id.get(&id) else {
            return false;
        };
        if self.items[index].animation.is_none() {
            return false;
        }
        self.items[index].animation = Some(animation);
        self.mark_publication_item(index);
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn set_pose_3d(&mut self, item_id: u64, anchor: Vec3, rotation: Rotation) -> bool {
        if self.item(item_id).is_some_and(|i| i.joint_attachment.is_some()) { return false; }
        self.set_attachment_pose(item_id, anchor, rotation, None)
    }
    pub(crate) fn set_attachment_pose(&mut self, item_id: u64, anchor: Vec3, rotation: Rotation, scale: Option<Vec3>) -> bool {
        let Some(&id) = self.by_id.get(&item_id) else {
            return false;
        };
        if !anchor.finite() || self.items[id].physics_body.is_some() {
            return false;
        }
        let previous = self.items[id].transform;
        let mut next = previous;
        next.snap();
        next.anchor = anchor;
        next.rotation = rotation;
        if let Some(scale) = scale { next.size = scale; }
        // Include the interpolation history. The first stationary tick after
        // motion must still publish the snapped pose and shrink swept bounds.
        if next == previous {
            return true;
        }
        let old = self.items[id].spatial_bounds();
        let item = &mut self.items[id];
        item.transform = next;
        if item.validate().is_err() {
            item.transform = previous;
            return false;
        }
        if item.collider.is_some()
            && item.character_body.is_none()
            && (previous.anchor != anchor || previous.rotation != rotation)
        {
            self.navigation_revision = self.navigation_revision.wrapping_add(1);
        }
        self.index.relocate(id, old, item.spatial_bounds());
        if item.collider.is_some() || item.character_body.is_some() {
            self.physical_index.relocate(id, old, item.spatial_bounds());
        }
        if previous.anchor != anchor || previous.rotation != rotation || previous.size != self.items[id].transform.size {
            let occlusion =
                self.items[id].collider.is_some() && self.items[id].character_body.is_none();
            self.record_item(id, old, occlusion);
        }
        self.moved_location(id, previous.anchor, anchor);
        self.mark_publication_item(id);
        self.spatial_revision = self.spatial_revision.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn query(&self, center: Vec3, radius: f32) -> Vec<usize> {
        if !center.finite() || !radius.is_finite() || radius < 0. {
            return Vec::new();
        }
        self.index.query(center, radius)
    }
    pub fn query_physical(&self, center: Vec3, radius: f32) -> Vec<usize> {
        if !center.finite() || !radius.is_finite() || radius < 0. { return Vec::new(); }
        self.physical_index.query(center, radius)
    }
    pub fn resize_units(&mut self, axis: Axis, delta: i32) {
        if self.space.resize_subdivisions(axis, delta) {
            self.revision = self.revision.wrapping_add(1);
        }
    }
    pub fn simulate(&mut self, active: &[usize], dt: f32) {
        self.simulate_with(active, dt, |_| ());
    }
    /// Completes pose evaluation after a plugin's post-physics updates, exactly once per tick.
    pub fn simulate_with(&mut self, active: &[usize], dt: f32, after: impl FnOnce(&mut Self)) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        #[cfg(feature = "snapshot-profiling")]
        io_profiler::measure(io_profiler::Phase::WorldState, || self.simulate_state(active,dt));
        #[cfg(not(feature = "snapshot-profiling"))]
        self.simulate_state(active, dt);
        self.pose_time += f64::from(dt);
        #[cfg(feature = "snapshot-profiling")]
        io_profiler::measure(io_profiler::Phase::PluginUpdate, || after(self));
        #[cfg(not(feature = "snapshot-profiling"))]
        after(self);
        #[cfg(feature = "snapshot-profiling")]
        io_profiler::measure(io_profiler::Phase::Animation, || self.run_animators(active,dt));
        #[cfg(not(feature = "snapshot-profiling"))]
        self.run_animators(active, dt);
    }
    fn simulate_state(&mut self, active: &[usize], dt: f32) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        let mut changed = false;
        let mut queue = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut selected;
        let active = if self.physics_indices.is_empty() {
            active
        } else {
            selected = active.to_vec();
            selected.extend(&self.physics_indices);
            selected.sort_unstable();
            selected.dedup();
            &selected
        };
        for &id in active {
            if id >= self.items.len() || !seen.insert(id) {
                continue;
            }
            if self.items[id].needs_simulation() || self.poses.contains_key(&self.items[id].id)
                || self.items[id].physics_body.is_some() {
                self.mark_publication_item(id);
            }
            if self.items[id].motion.is_some() {
                let motion = self.items[id].motion.as_mut().unwrap();
                let (anchor, yaw) = motion.advance(dt);
                if self.items[id].physics_body.is_some() {
                    if let Ok(rotation) = Rotation::yaw(yaw) {
                        self.set_kinematic_target(self.items[id].id, anchor, rotation);
                    }
                } else {
                    self.set_pose(self.items[id].id, anchor, yaw);
                }
                changed = true;
            }
            if self.items[id].animation.is_some() {
                changed |= self.items[id].animation.as_mut().unwrap().advance(dt);
            }
            let item = &self.items[id];
            if let Some(animation) = &item.animation {
                if let Some(events) = animation.events() {
                    events.enqueue(
                        item.id,
                        animation.previous_time(),
                        animation.time(),
                        f64::from(animation.speed()),
                        &mut queue,
                    );
                }
            }
            if self.items[id].needs_simulation()
                || self.poses.contains_key(&self.items[id].id)
                || self.items[id]
                    .physics_body
                    .as_ref()
                    .is_some_and(|b| b.kind != BodyKind::Static && !b.is_sleeping())
            {
                self.items[id].simulated_ticks = self.items[id].simulated_ticks.wrapping_add(1);
                changed = true;
            }
        }
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
        // Apply only after all item updates, in tick-time order with stable tie breaks.
        queue.sort_by(|a, b| {
            a.offset
                .total_cmp(&b.offset)
                .then(a.source.cmp(&b.source))
                .then(a.event_index.cmp(&b.event_index))
        });
        for pending in queue {
            pending.effect.apply(pending.target, self);
        }
        self.contacts.clear();
        if !self.physics_indices.is_empty() && self.physics_error.is_none() {
            let old_bounds: Vec<_> = self
                .physics_indices
                .iter()
                .map(|&i| (self.items[i].spatial_bounds(), self.items[i].transform))
                .collect();
            let result = if dt > crate::MAX_PHYSICS_STEP_SECONDS {
                Err(format!(
                    "physics ticks must not exceed {} seconds",
                    crate::MAX_PHYSICS_STEP_SECONDS
                ))
            } else {
                crate::physics::step(
                    &mut self.items,
                    &self.physics_indices,
                    self.physics_settings,
                    dt,
                    &mut self.physics_runtime,
                )
            };
            match result {
                Ok((stats, contacts)) => {
                    for position in 0..self.physics_indices.len() {
                        self.mark_publication_item(self.physics_indices[position]);
                    }
                    self.physics_stats = stats;
                    self.contacts = contacts;
                    let mut poses_changed = false;
                    for (position, (old, transform)) in old_bounds.into_iter().enumerate() {
                        let i = self.physics_indices[position];
                        if transform.anchor != self.items[i].transform.anchor
                            || transform.rotation != self.items[i].transform.rotation
                        {
                            let item = &self.items[i];
                            std::sync::Arc::make_mut(&mut self.changes).record(
                                crate::ChangeSource::Item(item.id),
                                Some(old),
                                Some(item.spatial_bounds()),
                                item.character_body.is_none() && item.collider.is_some(),
                            );
                        }
                        poses_changed |= transform != self.items[i].transform;
                        if self.items[i].character_body.is_none()
                            && self.items[i].collider.is_some()
                            && (transform.anchor != self.items[i].transform.anchor
                                || transform.rotation != self.items[i].transform.rotation)
                        {
                            self.navigation_revision = self.navigation_revision.wrapping_add(1);
                        }
                        let new = self.items[i].spatial_bounds();
                        if old != new {
                            self.index.relocate(i, old, new);
                            if self.items[i].collider.is_some() || self.items[i].character_body.is_some() {
                                self.physical_index.relocate(i, old, new);
                            }
                            self.spatial_revision = self.spatial_revision.wrapping_add(1);
                        }
                        self.moved_location(i, transform.anchor, self.items[i].transform.anchor);
                    }
                    if poses_changed || stats.integrated > 0 || stats.woken > 0 {
                        self.revision = self.revision.wrapping_add(1);
                    }
                }
                Err(error) => {
                    // The solver may have partially changed bodies or its
                    // caches. Items are only published after validation, so
                    // rebuild from them before exposing the paused world.
                    let diagnostics = self.physics_runtime.diagnostics.take();
                    self.physics_runtime =
                        crate::physics::Runtime::from_items(&self.items, &self.physics_indices);
                    self.physics_runtime.diagnostics = diagnostics;
                    eprintln!("Physics paused: {error}");
                    self.physics_error = Some(error);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Renderable, Transform};
    #[test]
    fn invalid_items_and_mutations_cannot_enter_the_spatial_index() {
        let space = || Space::new(Vec3::new(100., 100., 100.));
        let item = Item {
            id: 1,
            ..Item::default()
        };
        assert!(World::try_new(space(), vec![item.clone(), item.clone()]).is_err());
        for invalid in [
            Item {
                id: 0,
                ..item.clone()
            },
            Item {
                transform: Transform {
                    size: Vec3::new(-1., 1., 1.),
                    ..Transform::default()
                },
                ..item.clone()
            },
            Item {
                transform: Transform {
                    anchor: Vec3::new(f32::NAN, 0., 0.),
                    ..Transform::default()
                },
                ..item.clone()
            },
            Item {
                renderable: Some(Renderable {
                    visual_state: VisualStateId(1),
                    ..Renderable::default()
                }),
                ..item.clone()
            },
        ] {
            assert!(World::try_new(space(), vec![invalid]).is_err());
        }
        let mut world = World::try_new(space(), vec![item.clone()]).unwrap();
        let revision = world.revision();
        assert!(!world.set_visual_state(1, VisualStateId(99)));
        assert!(!world.set_pose(1, Vec3::new(f32::NAN, 0., 0.), 0.));
        assert!(world.query(Vec3::default(), -1.).is_empty());
        assert_eq!(world.items()[0], item);
        assert_eq!(world.revision(), revision);
    }
    #[test]
    fn moving_an_item_updates_queries_and_removes_stale_entries() {
        let item = Item {
            id: 42,
            transform: Transform::new(Vec3::new(5., 5., 0.), Vec3::new(1., 1., 1.), 0.).unwrap(),
            ..Item::default()
        };
        let mut world = World::new(Space::new(Vec3::new(1000., 1000., 20.)), vec![item]);
        for step in 1..10 {
            let old = world.items()[0].transform.anchor;
            let new = Vec3::new(100. * step as f32, 100., 0.);
            assert!(world.set_pose(42, new, 0.));
            assert!(!world.query(old, 1.).contains(&0));
            assert_eq!(world.query(new, 1.), vec![0]);
        }
        let saved = world.items()[0].clone();
        assert!(!world.set_pose(42, Vec3::new(f32::NAN, 0., 0.), 0.));
        assert!(!world.set_pose(999, Vec3::default(), 0.));
        assert_eq!(world.item(42), Some(&saved));
    }
    #[test]
    fn subdivisions_do_not_move_or_resize_items() {
        let mut w = World::new(
            Space::new(Vec3::new(10000., 10000., 256.)),
            vec![Item {
                id: 1,
                transform: Transform::new(Vec3::new(10., 10., 0.), Vec3::new(2., 3., 4.), 0.)
                    .unwrap(),
                simulated_ticks: 0,
                ..Item::default()
            }],
        );
        let before = w.items.clone();
        w.resize_units(Axis::A, 15);
        w.resize_units(Axis::B, -200);
        assert_eq!(before, w.items);
        assert_eq!(w.space.dimensions(), Vec3::new(10000., 10000., 256.));
        assert_eq!(w.space.subdivisions(), [16, 1, 1]);
    }
    #[test]
    fn rotated_bounds_contain_all_box_vertices() {
        let item = Item {
            id: 1,
            transform: Transform::new(Vec3::new(10., 10., 0.), Vec3::new(2., 3., 4.), 1.2).unwrap(),
            simulated_ticks: 0,
            ..Item::default()
        };
        let m = item.transform();
        let b = item.bounds();
        let corners = [0., 1.].into_iter().flat_map(|x| {
            [0., 1.]
                .into_iter()
                .flat_map(move |y| [0., 1.].into_iter().map(move |z| Vec3::new(x, y, z)))
        });
        for v in corners {
            let p = Vec3::new(
                m[0] * v.x + m[4] * v.y + m[12],
                m[1] * v.x + m[5] * v.y + m[13],
                m[10] * v.z + m[14],
            );
            assert!(
                p.x >= b.min.x - 0.001
                    && p.x <= b.max.x + 0.001
                    && p.y >= b.min.y - 0.001
                    && p.y <= b.max.y + 0.001
            );
        }
    }
}
