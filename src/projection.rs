#![forbid(unsafe_code)]
use crate::camera::Camera;
use crate::model::ModelLibrary;
use io_types::{AppearanceId, Vec3, VisualStateId};
use io_world::WorldView;
use std::collections::HashMap;

mod visibility;
use visibility::{Geometry, Visibility};

// Must match IO_DIRECTIONAL_SHADOW_MAP_SIZE in include/io.h.
const SHADOW_MAP_SIZE: f32 = 2048.;

fn multiply_transforms(a:[f32;16],b:[f32;16])->[f32;16] {
    let mut out=[0.;16];
    for column in 0..4 {for row in 0..4 {
        out[column*4+row]=(0..4).map(|k|a[k*4+row]*b[column*4+k]).sum();
    }}out
}

fn stable_shadow_center(center: Vec3, right: Vec3, up: Vec3, extent: f32) -> Vec3 {
    let texel = 2. * extent / SHADOW_MAP_SIZE;
    center
        + right.scaled((center.dot(right) / texel).round() * texel - center.dot(right))
        + up.scaled((center.dot(up) / texel).round() * texel - center.dot(up))
}

#[cfg(test)]
mod shadow_tests {
    use super::*;

    #[test]
    fn shadow_grid_remains_world_aligned_under_small_camera_movements() {
        let (right, up) = (Vec3::new(1., 0., 0.), Vec3::new(0., 1., 0.));
        let extent = 100.;
        let texel = 2. * extent / SHADOW_MAP_SIZE;
        let target = Vec3::new(100. * texel, -200. * texel, 5.);
        let base = stable_shadow_center(target, right, up, extent);
        let moved = stable_shadow_center(target + Vec3::new(0.3 * texel, -0.3 * texel, 0.), right, up, extent);
        assert!((base.x-moved.x).abs() < 1e-5 && (base.y-moved.y).abs() < 1e-5);
        let next = stable_shadow_center(target + Vec3::new(1.1 * texel, 0., 0.), right, up, extent);
        assert!((next.x-base.x-texel).abs() < 1e-5);
        assert_eq!(base.z, 5.);
    }

    #[test]
    fn grass_grid_includes_characters_and_other_moving_items() {
        let library = ModelLibrary::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/grass-rendering.json")).unwrap();
        let body = io_world::CharacterBody { radius: 0.35, height: 1.8, max_slope: 0.8 };
        let make = |id, x| io_world::Item {
            id, transform: io_world::Transform::new(Vec3::new(x,20.,0.),Vec3::new(1.,1.,1.),0.).unwrap(),
            ..io_world::Item::default()
        };
        let actor = io_world::Item { character_body: Some(body), ..make(1,20.) };
        let moving = io_world::Item { motion: Some(io_world::PathMotion::new(
            vec![Vec3::new(26.,20.,0.),Vec3::new(28.,20.,0.)],1.,0.).unwrap()), ..make(2,26.) };
        let scenery = make(3,23.);
        let world = io_world::World::new(io_world::Space::new(Vec3::new(100.,100.,30.)),vec![actor,moving,scenery]);
        let mut frame = Frame::default();
        frame.build_grass_grid(&world,Vec3::new(20.,20.,0.),80.,1.,&[0,1,2],&library);
        let contacts = &frame.grass_grid[1024..];
        assert!(contacts.iter().any(|c| c[0]==20. && c[1]==20.));
        assert!(contacts.iter().any(|c| c[0]==26. && c[1]==20.));
        assert!(!contacts.iter().any(|c| c[0]==23. && c[1]==20.));
    }
    #[test]
    fn seeded_foliage_is_repeatable_and_uses_world_batch_bounds() {
        let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/seeded-foliage.json");
        let first=ModelLibrary::load(&path).unwrap();
        let second=ModelLibrary::load(&path).unwrap();
        let a=&first.foliage[&1];let b=&second.foliage[&1];
        assert_eq!(a.instances.len(),3);
        for (left,right) in a.instances.iter().zip(&b.instances) {
            assert_eq!(left.id,right.id);assert_eq!(left.transform,right.transform);
            assert_eq!(left.bounds,right.bounds);
            assert!(a.bounds.min.x<=left.bounds.min.x && a.bounds.max.x>=left.bounds.max.x);
        }
        let text=std::fs::read_to_string(&path).unwrap().replace("\"seed\": 123","\"seed\": 124");
        let config:crate::config::SceneConfig=serde_json::from_str(&text).unwrap();
        let different=ModelLibrary::from_config(config,path.parent().unwrap()).unwrap();
        assert_ne!(a.instances[0].transform,different.foliage[&1].instances[0].transform);
        let mut world=crate::demo::world(&first).unwrap();
        let mut camera=Camera::new(Vec3::new(12.,12.,0.));camera.set_distance(50.);
        let mut frame=Frame::default();frame.build(&world,&camera,1,&first,1.,&[],false).unwrap();
        assert_eq!(frame.instances.len(),3);
        assert!(frame.instances.iter().all(|i|i.item_id>1));
        let original = frame.instances.clone();
        frame.build(&world,&camera,2,&first,1.,&[],false).unwrap();
        assert!(frame.visibility.main_pass.work.is_empty());
        assert_eq!(frame.updates.main.count, 0);
        assert_eq!(frame.instances, original);
        let before=frame.instances[0].transform;
        assert!(world.set_pose(1,Vec3::new(11.,10.,0.),0.));
        frame.build(&world,&camera,3,&first,1.,&[],false).unwrap();
        assert_eq!(frame.updates.main.count, 3);
        assert!((frame.instances[0].transform[12]-before[12]-1.).abs()<1e-4);
    }

    #[test]
    fn baked_foliage_cutoff_only_omits_distant_instances() {
        let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/seeded-foliage.json");
        let text=std::fs::read_to_string(&path).unwrap().replace("\"seed\": 123", "\"bake_distance\": 1.0, \"seed\": 123");
        let config:crate::config::SceneConfig=serde_json::from_str(&text).unwrap();
        let library=ModelLibrary::from_config(config,path.parent().unwrap()).unwrap();
        let placement=library.foliage[&1].instances[0].bounds.center();
        let world=crate::demo::world(&library).unwrap();
        let mut camera=Camera::new(Vec3::new(10.+placement.x,10.+placement.y,0.));camera.set_distance(50.);
        let mut frame=Frame::default();
        frame.build(&world,&camera,1,&library,1.,&[],false).unwrap();
        assert_eq!(frame.instances.len(),1);
        camera.set_target(Vec3::new(25.,25.,0.));
        frame.build(&world,&camera,2,&library,1.,&[],false).unwrap();
        assert!(frame.instances.is_empty());
        let invalid=text.replace("\"bake_distance\": 1.0", "\"bake_distance\": 0.0");
        let config:crate::config::SceneConfig=serde_json::from_str(&invalid).unwrap();
        assert!(ModelLibrary::from_config(config,path.parent().unwrap()).is_err());
    }
}

#[derive(Clone, Copy)]
struct LodChoice {
    appearance: AppearanceId,
    state: VisualStateId,
    index: usize,
}
struct PoseScratch {
    local: io_types::pose::PoseBuffer,
    globals: Vec<[f32; 16]>,
    palette: Vec<[f32; 16]>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub item_id: u64,
    pub model_id: u32,
    pub transform: [f32; 16],
    pub color: [f32; 3],
    pub joint_offset: u32,
    pub version: u64,
}
/// Range of changed records in a model-sorted instance stream.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct InstancePatch {
    pub first: usize,
    pub count: usize,
}
impl InstancePatch {
    fn between(old: &[Instance], new: &[Instance]) -> Self {
        let first = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let mut end = new.len();
        if old.len() == new.len() {
            while end > first && old[end - 1] == new[end - 1] {
                end -= 1;
            }
        }
        Self { first, count: end - first }
    }
}

/// Only valid relative to a successfully submitted frame of the same world.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct InstanceUpdates {
    pub world: u64,
    pub base_serial: u64,
    pub main: InstancePatch,
    pub shadow: InstancePatch,
}

/// Compact per-frame proposal; the matching instance is read only on a miss.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RenderProposal {
    pub item_id: u64,
    pub version: u64,
    pub model_id: u32,
}
impl From<&Instance> for RenderProposal {
    fn from(instance: &Instance) -> Self {
        Self {
            item_id: instance.item_id,
            version: instance.version,
            model_id: instance.model_id,
        }
    }
}
/// Four RGBA32F texels. `direction_type.w` is 0 directional, 1 point, 2 spot, 3 ambient box.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderLight {
    pub position_range: [f32; 4],
    pub direction_type: [f32; 4],
    pub color_intensity: [f32; 4],
    pub cone: [f32; 4],
}
#[derive(Default)]
pub struct Frame {
    visibility: Visibility,
    pub updates: InstanceUpdates,
    active_ids: std::collections::HashSet<u64>,
    poses: HashMap<io_types::pose::SkeletonId, PoseScratch>,
    pub instances: Vec<Instance>,
    pub proposals: Vec<RenderProposal>,
    pub lights: Vec<RenderLight>,
    pub ambient: [f32; 3],
    pub light_tiles: Vec<u32>,
    tile_lists: Vec<Vec<u32>>,
    pub light_tile_columns: u32,
    pub light_tile_rows: u32,
    pub light_viewport: [f32; 2],
    /// 32x32 headers followed by local moving-object influence records.
    pub grass_grid: Vec<[f32; 4]>,
    pub grass_grid_mapping: [f32; 4],
    grass_cells: Vec<Vec<[f32; 4]>>,
    pub view_target: [f32; 3],
    pub view_forward_convergence: [f32; 4],
    pub shadow_instances: Vec<Instance>,
    pub shadow_joints: Vec<[f32; 16]>,
    pub shadow_matrix: [f32; 16],
    pub shadow_light: i32,
    pub grid: Vec<Vec3>,
    pub guide_ends: [usize; 3],
    pub clip_from_world: [f32; 16],
    pub candidate_count: usize,
    pub serial: u64,
    pub joint_matrices: Vec<[f32; 16]>,
    lod_choices: HashMap<u64, LodChoice>,
    next_lod_choices: HashMap<u64, LodChoice>,
    ledger_records: Vec<Option<Instance>>,
    pub ledger_source: u64,
}
impl Frame {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &mut self,
        world: &dyn WorldView,
        camera: &Camera,
        serial: u64,
        library: &ModelLibrary,
        alpha: f32,
        active: &[usize],
        grid: bool,
    ) -> Result<(), String> {
        self.build_with_palm(world, camera, serial, library, alpha, active, grid, None)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn build_with_palm(
        &mut self, world: &dyn WorldView, camera: &Camera, serial: u64,
        library: &ModelLibrary, alpha: f32, active: &[usize], grid: bool,
        mut palm: Option<&mut crate::palm_light::PalmLight>,
    ) -> Result<(), String> {
        if !alpha.is_finite() {
            return Err("frame interpolation must be finite".into());
        }
        let continuous = self.visibility.begin(world);
        self.updates = InstanceUpdates {
            world: world.changes().map_or(0, |log| log.identity()),
            base_serial: if continuous { self.serial } else { 0 },
            ..InstanceUpdates::default()
        };
        if !continuous {
            self.lod_choices.clear();
            self.ledger_records.clear();
        }
        self.joint_matrices.clear();
        self.grid.clear();
        self.guide_ends = [0; 3];
        self.next_lod_choices.clear();
        self.active_ids.clear();
        self.active_ids.extend(
            active
                .iter()
                .filter_map(|&i| world.items().get(i).map(|item| item.id)),
        );
        let view = camera.view();
        self.build_grass_grid(world, camera.target(), view.radius, alpha, active, library);
        self.clip_from_world = view.matrix();
        self.view_target = [view.target.x, view.target.y, view.target.z];
        self.view_forward_convergence = [view.forward.x, view.forward.y, view.forward.z, view.convergence];
        self.lights.clear();
        self.shadow_joints.clear();
        self.shadow_light = -1;
        let mut shadow_direction = None;
        if let Some(lighting) = world.lighting() {
            self.ambient = lighting.ambient();
            for index in world.query_lights(camera.target(), view.radius) {
                let light = &lighting.lights()[index];
                if light.casts_shadows {
                    if let io_world::LightKind::Directional { direction } = light.kind {
                        self.shadow_light = self.lights.len() as i32;
                        shadow_direction = Some(direction);
                    }
                }
                let (position_range, direction_type, cone) = match light.kind {
                    io_world::LightKind::AmbientBox { position, rotation, half_extents: h, fade } => {
                        // Reuse the light buffer and conservative tile bounds. Store inverse
                        // rotation across two texels and precompute the target radiance.
                        let [x, y, z, w] = rotation.xyzw();
                        let [r, g, b] = light.color.map(|c| c * light.intensity);
                        self.lights.push(RenderLight {
                            position_range: [position.x, position.y, position.z, h.dot(h).sqrt()],
                            direction_type: [-x, -y, -z, 3.],
                            color_intensity: [r, g, b, fade],
                            cone: [h.x, h.y, h.z, w],
                        });
                        continue;
                    }
                    io_world::LightKind::Directional { direction } => (
                        [0.; 4], [direction.x, direction.y, direction.z, 0.], [0.; 4]),
                    io_world::LightKind::Point { position, range } => {
                        let r = Vec3::new(range, range, range);
                        if !view.sees(io_types::Bounds { min: position-r, max: position+r }) { continue; }
                        ([position.x, position.y, position.z, range], [0.,0.,0.,1.], [0.; 4])
                    }
                    io_world::LightKind::Spot { position, direction, range, inner_angle, outer_angle } => {
                        let r = Vec3::new(range, range, range);
                        if !view.sees(io_types::Bounds { min: position-r, max: position+r }) { continue; }
                        ([position.x,position.y,position.z,range], [direction.x,direction.y,direction.z,2.],
                         [inner_angle.cos(), outer_angle.cos(),0.,0.])
                    }
                };
                self.lights.push(RenderLight { position_range, direction_type,
                    color_intensity: [light.color[0],light.color[1],light.color[2],light.intensity], cone });
            }
        } else {
            // Adapters that don't publish lighting retain the existing default sun.
            self.ambient = [0.3; 3];
            self.lights.push(RenderLight { position_range: [0.; 4], direction_type: [0.4,-0.6,1.,0.],
                color_intensity: [1.,1.,1.,0.7], cone: [0.; 4] });
        }
        if let Some(spell) = palm.as_deref_mut() {
            let blend = if self.active_ids.contains(&spell.actor) { alpha } else { 1. };
            self.lights.push(spell.prepare(world, library, blend)?);
        }
        let palm = palm.as_deref();
        self.build_light_tiles(&view);
        let visibility = &mut self.visibility;
        let pass = &mut visibility.main_pass;
        self.candidate_count = pass.select(
            world, library, camera.target(), view.radius,
            visibility.view == Some(view), &visibility.changed,
        );
        // A changing subset of a foliage batch shifts the sorted instance array.
        // Stable GPU slots let those scenes update the small draw list instead.
        static LEDGER_OVERRIDE: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
        let ledger = LEDGER_OVERRIDE.get_or_init(|| {
            std::env::var("IO_RENDER_LEDGER").ok().map(|value| value == "1")
        }).unwrap_or(!library.foliage.is_empty());
        self.ledger_source = if ledger { self.updates.world } else { 0 };
        if self.ledger_source != 0 {
            self.ledger_records.resize(world.items().len(), None);
        }
        for &id in &pass.work {
            let item = &world.items()[id];
            let Some(renderable) = &item.renderable else {
                continue;
            };
            let mut geometry = pass.is_static(item.id).then(|| {
                visibility.scenery.entry(item.id).or_insert_with(|| Geometry::new(item, serial))
            });
            let bounds = geometry.as_ref().map_or_else(|| item.visibility_bounds(), |g| g.bounds);
            if view.sees(bounds) {
                if let Some(batch)=library.foliage.get(&item.id) {
                    let appearance=library.appearance(renderable.appearance_id).ok_or("unresolved foliage appearance")?;
                    let group=appearance.states.get(renderable.visual_state.0 as usize).ok_or("unresolved foliage state")?;
                    // Authored batches are static. A dynamically attached parent
                    // still needs a fresh placement transform each frame.
                    let mut temporary;
                    let parent = match geometry.as_mut() {
                        Some(parent) => &mut **parent,
                        None => {
                            temporary = Geometry::new(item, serial);
                            &mut temporary
                        }
                    };
                    let version = if self.ledger_source != 0 { parent.version } else { 0 };
                    let placements = parent.placements(item, batch);
                    for (placement, cached) in batch.instances.iter().zip(placements) {
                        let bounds = cached.bounds;
                        if let Some(distance) = batch.bake_distance {
                            let center = bounds.center();
                            let target = camera.target();
                            if (center.x-target.x).powi(2)+(center.y-target.y).powi(2) > distance*distance {
                                continue;
                            }
                        }
                        if !view.sees(bounds){continue}
                        let previous = (cached.last_visible != 0 &&
                            cached.last_visible == pass.selection.wrapping_sub(1)).then_some(cached.lod);
                        let pixels=view.projected_diameter(bounds,Vec3::new(1.,1.,1.),bounds.center());
                        let lod=group.select(pixels,previous,appearance.hysteresis);
                        cached.lod = lod;
                        cached.last_visible = pass.selection;
                        let Some(variant)=group.variants.get(lod) else{continue};
                        pass.pending.push(Instance{item_id:placement.id,model_id:variant.mesh_id,
                            transform:cached.transform,color:renderable.tint,joint_offset:0,version});
                    }
                    continue;
                }
                let blend = if active.binary_search(&id).is_ok() {
                    alpha.clamp(0., 1.)
                } else {
                    1.
                };
                let appearance = library
                    .appearance(renderable.appearance_id)
                    .ok_or_else(|| format!("item {} has an unresolved appearance", item.id))?;
                let group = appearance
                    .states
                    .get(renderable.visual_state.0 as usize)
                    .ok_or_else(|| format!("item {} has an unresolved visual state", item.id))?;
                let index = if group.variants.len() == 1
                    && group.variants[0].min_screen_pixels == 0.
                {
                    0
                } else {
                    let previous = self
                        .lod_choices
                        .get(&item.id)
                        .filter(|c| {
                            c.appearance == renderable.appearance_id
                                && c.state == renderable.visual_state
                        })
                        .map(|c| c.index);
                    let (anchor, rotation) = item.render_pose(blend);
                    let center = appearance.render_bounds.center();
                    let scale = item.transform.size;
                    let center = anchor
                        + rotation.rotate(Vec3::new(
                            center.x * scale.x,
                            center.y * scale.y,
                            center.z * scale.z,
                        ));
                    let pixels = view.projected_diameter(appearance.render_bounds, scale, center);
                    let index = group.select(pixels, previous, appearance.hysteresis);
                    self.next_lod_choices.insert(
                        item.id,
                        LodChoice {
                            appearance: renderable.appearance_id,
                            state: renderable.visual_state,
                            index,
                        },
                    );
                    index
                };
                let Some(variant) = group.variants.get(index) else {
                    continue;
                };
                let joint_offset = if variant.joint_mapping.is_empty() {
                    0
                } else {
                    u32::try_from(self.joint_matrices.len()).map_err(|_| "frame joint offset overflow")?
                };
                joint_offset
                    .checked_add(
                        u32::try_from(variant.joint_mapping.len())
                            .map_err(|_| "variant joint count overflow")?,
                    )
                    .ok_or("frame joint count overflow")?;
                if let Some(spell) = palm.filter(|s| s.actor == item.id) {
                    self.joint_matrices.extend(variant.joint_mapping.iter().map(|&i| spell.palette[i]));
                } else if !variant.joint_mapping.is_empty() {
                    let model = library
                        .mesh(appearance.base_mesh)
                        .ok_or("unresolved animation source")?;
                    let skeleton = model.skeleton().map_err(|e| e.to_string())?;
                    let scratch = self
                        .poses
                        .entry(skeleton.id())
                        .or_insert_with(|| PoseScratch {
                            local: io_types::pose::PoseBuffer::new(skeleton),
                            globals: Vec::new(),
                            palette: Vec::new(),
                        });
                    let pose = match world.pose(item.id) {
                        Some(publication) => {
                            if publication.appearance() != Some(renderable.appearance_id) {
                                return Err("pose appearance binding mismatch".into());
                            }
                            publication
                                .sample_into(blend, &mut scratch.local)
                                .map_err(|e| e.to_string())?
                        }
                        None => {
                            // An unbound skeleton has its authored rest pose, not an implicit animator.
                            scratch.local.reset_rest();
                            scratch.local.finish(0.).map_err(|e| e.to_string())?
                        }
                    };
                    model
                        .skin_pose(pose, &mut scratch.globals, &mut scratch.palette)
                        .map_err(|e| e.to_string())?;
                    let palette = &scratch.palette;
                    if variant.mesh_id == appearance.base_mesh {
                        self.joint_matrices.extend_from_slice(palette);
                    } else {
                        self.joint_matrices
                            .extend(variant.joint_mapping.iter().map(|&i| palette[i]));
                    }
                }
                let transform = if let Some(binding) = &item.joint_attachment {
                    let publication = world
                        .pose(binding.parent)
                        .ok_or("attachment parent pose missing")?;
                    let parent_blend = if self.active_ids.contains(&binding.parent) {
                        alpha.clamp(0., 1.)
                    } else {
                        1.
                    };
                    let scratch =
                        self.poses
                            .entry(binding.skeleton)
                            .or_insert_with(|| PoseScratch {
                                local: io_types::pose::PoseBuffer::new(
                                    publication.skeleton().clone(),
                                ),
                                globals: Vec::new(),
                                palette: Vec::new(),
                            });
                    io_world::attachment_matrix(
                        world,
                        binding,
                        parent_blend,
                        &mut scratch.local,
                        &mut scratch.globals,
                    )
                    .map_err(|e| e.to_string())?
                } else {
                    geometry.map_or_else(|| item.render_transform(blend), |g| g.transform)
                };
                let mut instance = Instance {
                    item_id: item.id,
                    model_id: variant.mesh_id,
                    transform,
                    color: renderable.color(item.simulated_ticks),
                    joint_offset,
                    version: 0,
                };
                if self.ledger_source != 0 {
                    if let Some(previous) = self.ledger_records[id] {
                        let mut comparable = previous;
                        comparable.version = 0;
                        instance.version = if comparable == instance { previous.version } else { serial };
                    } else {
                        instance.version = serial;
                    }
                    self.ledger_records[id] = Some(instance);
                }
                pass.pending.push(instance);
            }
        }
        if pass.incremental {
            for &index in &pass.work {
                self.lod_choices.remove(&world.items()[index].id);
            }
            self.lod_choices.extend(self.next_lod_choices.drain());
        } else {
            std::mem::swap(&mut self.lod_choices, &mut self.next_lod_choices);
        }
        self.updates.main = pass.finish(world, &mut self.instances);
        if let Some(direction) = shadow_direction {
            self.build_shadow(world, camera.target(), view.radius, direction, library, alpha, active, serial, palm)?;
        } else {
            self.visibility.disable_shadow();
            self.shadow_instances.clear();
        }
        if self.ledger_source != 0 {
            let patch = self.updates.main;
            if self.updates.base_serial == 0 || self.proposals.len() != self.instances.len() {
                self.proposals.clear();
                self.proposals.extend(self.instances.iter().map(RenderProposal::from));
            } else {
                let range = patch.first..patch.first + patch.count;
                for (proposal, instance) in self.proposals[range.clone()].iter_mut().zip(&self.instances[range]) {
                    *proposal = RenderProposal::from(instance);
                }
            }
        } else {
            self.proposals.clear();
        }
        if grid {
            self.build_grid(world, camera);
        }
        self.visibility.commit(world, view);
        self.serial = serial;
        Ok(())
    }
    fn build_light_tiles(&mut self, view: &crate::camera_projection::CameraProjection) {
        self.light_tiles.clear();
        self.light_tile_columns = 0;
        self.light_tile_rows = 0;
        self.light_viewport = [view.width, view.height];
        // A single light has no per-pixel list to narrow.
        if self.lights.len() <= 1 { return; }
        let columns = (view.width / 64.).ceil() as usize;
        let rows = (view.height / 64.).ceil() as usize;
        let Some(count) = columns.checked_mul(rows).filter(|&n| n > 0 && n <= 65536) else { return; };
        self.tile_lists.resize_with(count, Vec::new);
        for tile in &mut self.tile_lists { tile.clear(); }
        for (i, light) in self.lights.iter().enumerate() {
            let (mut lo_x, mut lo_y, mut hi_x, mut hi_y) = (0., 0., view.width, view.height);
            if light.direction_type[3] >= 0.5 {
                let [x,y,z,r] = light.position_range;
                let mut low = [f32::INFINITY; 2];
                let mut high = [f32::NEG_INFINITY; 2];
                let mut bounded = true;
                for dx in [-r,r] { for dy in [-r,r] { for dz in [-r,r] {
                    if let Some((px,py)) = view.project(Vec3::new(x+dx,y+dy,z+dz)) {
                        low[0]=low[0].min(px);low[1]=low[1].min(py);
                        high[0]=high[0].max(px);high[1]=high[1].max(py);
                    } else { bounded=false; }
                }}}
                // A near/far-plane intersection can expand without bound; keep it conservative.
                if bounded { lo_x=low[0];lo_y=low[1];hi_x=high[0];hi_y=high[1]; }
            }
            if hi_x < 0. || hi_y < 0. || lo_x > view.width || lo_y > view.height { continue; }
            let x0=((lo_x.max(0.) / 64.).floor() as usize).min(columns-1);
            let x1=((hi_x.max(0.) / 64.).floor() as usize).min(columns-1);
            let y0=((lo_y.max(0.) / 64.).floor() as usize).min(rows-1);
            let y1=((hi_y.max(0.) / 64.).floor() as usize).min(rows-1);
            let Ok(index) = u32::try_from(i) else { self.light_tiles.clear();return; };
            for y in y0..=y1 { for x in x0..=x1 { self.tile_lists[y*columns+x].push(index); } }
        }
        let Some(header) = count.checked_mul(2) else { return; };
        let Some(total) = self.tile_lists.iter().try_fold(header, |sum,tile| sum.checked_add(tile.len())) else { return; };
        if total > u32::MAX as usize { return; }
        self.light_tiles.resize(header,0);
        for (i, tile) in self.tile_lists.iter().enumerate() {
            self.light_tiles[i*2]=self.light_tiles.len() as u32;
            self.light_tiles[i*2+1]=tile.len() as u32;
            self.light_tiles.extend_from_slice(tile);
        }
        self.light_tile_columns=columns as u32;
        self.light_tile_rows=rows as u32;
    }
    fn build_grass_grid(&mut self, world: &dyn WorldView, center: Vec3, radius: f32,
                        alpha: f32, active: &[usize], library: &ModelLibrary) {
        self.grass_grid.clear();
        self.grass_grid_mapping = [0.;4];
        if !library.config.assets.iter().any(|a| a.vegetation) { return; }
        const SIDE: usize = 32;
        let cell = (2. * radius.max(80.) / SIDE as f32).max(1.);
        let origin = [center.x - cell * SIDE as f32 * 0.5, center.y - cell * SIDE as f32 * 0.5];
        self.grass_cells.resize_with(SIDE*SIDE, Vec::new);
        for cell in &mut self.grass_cells { cell.clear(); }
        for &index in active {
            let Some(item) = world.items().get(index) else { continue; };
            let dynamic = item.character_body.is_some() || item.motion.is_some() ||
                item.physics_body.as_ref().is_some_and(|body| body.kind != io_world::BodyKind::Static);
            if !dynamic { continue; }
            let position = item.render_pose(alpha.clamp(0.,1.)).0;
            let extent = item.spatial_bounds().extent();
            let influence = item.character_body.map_or(extent.x.max(extent.y).clamp(0.25,3.), |body| body.radius) + 0.65;
            let x0 = ((position.x-influence-origin[0])/cell).floor() as i32;
            let x1 = ((position.x+influence-origin[0])/cell).floor() as i32;
            let y0 = ((position.y-influence-origin[1])/cell).floor() as i32;
            let y1 = ((position.y+influence-origin[1])/cell).floor() as i32;
            if x1 < 0 || y1 < 0 || x0 >= SIDE as i32 || y0 >= SIDE as i32 { continue; }
            let record = [position.x, position.y, position.z, influence];
            for y in y0.max(0)..=y1.min(SIDE as i32-1) {
                for x in x0.max(0)..=x1.min(SIDE as i32-1) {
                    self.grass_cells[y as usize*SIDE+x as usize].push(record);
                }
            }
        }
        let total = SIDE*SIDE + self.grass_cells.iter().map(Vec::len).sum::<usize>();
        // Header offsets are represented exactly by f32 integers up to 2^24.
        if total >= (1 << 24) { return; }
        self.grass_grid.resize(SIDE*SIDE, [0.;4]);
        for (i, entries) in self.grass_cells.iter().enumerate() {
            self.grass_grid[i] = [self.grass_grid.len() as f32, entries.len() as f32, 0., 0.];
            self.grass_grid.extend_from_slice(entries);
        }
        self.grass_grid_mapping = [origin[0],origin[1],cell,SIDE as f32];
    }
    #[allow(clippy::too_many_arguments)]
    fn build_shadow(&mut self, world: &dyn WorldView, center: Vec3, radius: f32,
                    direction: Vec3, library: &ModelLibrary, alpha: f32,
                    active: &[usize], serial: u64, palm: Option<&crate::palm_light::PalmLight>) -> Result<(), String> {
        let sun = direction.scaled(1. / direction.dot(direction).sqrt());
        let seed = if sun.z.abs() > 0.95 { Vec3::new(0., 1., 0.) } else { Vec3::new(0., 0., 1.) };
        let right = seed.cross(sun);
        let right = right.scaled(1. / right.dot(right).sqrt());
        let up = sun.cross(right);
        // A finite shadow volume bounds both work and shadow-map resolution.
        let extent = (radius + 30.).clamp(30., 120.);
        // Anchor the light-space grid to world-space texels. Otherwise even a
        // tiny camera-follow movement resamples every static shadow each frame.
        let snapped = stable_shadow_center(center, right, up, extent);
        let x = right.scaled(1. / extent);
        let y = up.scaled(1. / extent);
        let z = sun.scaled(-1. / extent);
        self.shadow_matrix = [x.x,y.x,z.x,0., x.y,y.y,z.y,0., x.z,y.z,z.z,0.,
            -x.dot(snapped),-y.dot(snapped),-z.dot(snapped),1.];
        let volume = (snapped, direction, extent);
        let visibility = &mut self.visibility;
        let pass = &mut visibility.shadow_pass;
        pass.select(world, library, snapped, extent * 3_f32.sqrt(),
                    visibility.shadow == Some(volume), &visibility.changed);
        for &index in &pass.work {
            let item = &world.items()[index];
            let Some(renderable) = &item.renderable else { continue; };
            let geometry = pass.is_static(item.id).then(|| {
                visibility.scenery.entry(item.id).or_insert_with(|| Geometry::new(item, serial))
            });
            let bounds = geometry.as_ref().map_or_else(|| item.visibility_bounds(), |g| g.bounds);
            let delta = bounds.center()-snapped;
            if [right,up,sun].into_iter().any(|axis|
                delta.dot(axis).abs() > extent+bounds.projected_radius(axis)) { continue; }
            let appearance = library.appearance(renderable.appearance_id).ok_or("unresolved shadow appearance")?;
            let variant = appearance.states.get(renderable.visual_state.0 as usize)
                .and_then(|group| group.variants.first()).ok_or("unresolved shadow visual state")?;
            if !library.config.assets[(variant.mesh_id - 1) as usize].casts_shadows { continue; }
            let model = library.mesh(appearance.base_mesh).ok_or("unresolved shadow model")?;
            let blend = if active.binary_search(&index).is_ok() { alpha.clamp(0.,1.) } else { 1. };
            let offset = if variant.joint_mapping.is_empty() {
                0
            } else {
                u32::try_from(self.shadow_joints.len()).map_err(|_| "shadow joint offset overflow")?
            };
            if let Some(spell) = palm.filter(|s| s.actor == item.id) {
                self.shadow_joints.extend(variant.joint_mapping.iter().map(|&i| spell.palette[i]));
            } else if !variant.joint_mapping.is_empty() {
                let skeleton = model.skeleton().map_err(|e| e.to_string())?;
                let scratch = self.poses.entry(skeleton.id()).or_insert_with(|| PoseScratch {
                    local: io_types::pose::PoseBuffer::new(skeleton), globals: Vec::new(), palette: Vec::new(),
                });
                let pose = match world.pose(item.id) {
                    Some(publication) => {
                        if publication.appearance() != Some(renderable.appearance_id) { return Err("shadow pose binding mismatch".into()); }
                        publication.sample_into(blend, &mut scratch.local).map_err(|e| e.to_string())?
                    }
                    None => { scratch.local.reset_rest(); scratch.local.finish(0.).map_err(|e| e.to_string())? }
                };
                model.skin_pose(pose, &mut scratch.globals, &mut scratch.palette).map_err(|e| e.to_string())?;
                self.shadow_joints.extend(variant.joint_mapping.iter().map(|&i| scratch.palette[i]));
            }
            let transform = if let Some(binding) = &item.joint_attachment {
                let publication = world.pose(binding.parent).ok_or("shadow attachment pose missing")?;
                let blend = if self.active_ids.contains(&binding.parent) { alpha.clamp(0.,1.) } else { 1. };
                let scratch = self.poses.entry(binding.skeleton).or_insert_with(|| PoseScratch {
                    local: io_types::pose::PoseBuffer::new(publication.skeleton().clone()), globals: Vec::new(), palette: Vec::new(),
                });
                io_world::attachment_matrix(world, binding, blend, &mut scratch.local, &mut scratch.globals)
                    .map_err(|e| e.to_string())?
            } else {
                geometry.map_or_else(|| item.render_transform(blend), |g| g.transform)
            };
            pass.pending.push(Instance { item_id: item.id, model_id: variant.mesh_id,
                transform, color: [1.;3], joint_offset: offset, version: 0 });
        }
        self.updates.shadow = pass.finish(world, &mut self.shadow_instances);
        visibility.shadow = Some(volume);
        Ok(())
    }
    fn build_grid(&mut self, world: &dyn WorldView, camera: &Camera) {
        let r2 =
            camera.render_radius() * camera.render_radius() - camera.target().z * camera.target().z;
        if r2 <= 0. {
            return;
        }
        let radius = r2.sqrt();
        let space = world.space();
        let subs = space.subdivisions();
        // Debug grid detail adapts to screen density; world units and item occupancy never change.
        for (axis, subdivision) in subs.iter().enumerate().take(2) {
            let mut step = 1. / *subdivision as f32;
            let minimum = (12. / camera.pixels_per_unit()).max(radius / 100.);
            while step < minimum {
                step *= 2.;
            }
            let (center, other, limit, other_limit) = if axis == 0 {
                (
                    camera.target().x,
                    camera.target().y,
                    space.dimensions().x,
                    space.dimensions().y,
                )
            } else {
                (
                    camera.target().y,
                    camera.target().x,
                    space.dimensions().y,
                    space.dimensions().x,
                )
            };
            let first = ((center - radius).max(0.) / step).ceil() as i32;
            let last = ((center + radius).min(limit) / step).floor() as i32;
            for i in first..=last {
                let value = i as f32 * step;
                let length = (r2 - (value - center).powi(2)).max(0.).sqrt();
                let lo = (other - length).max(0.);
                let hi = (other + length).min(other_limit);
                if lo >= hi {
                    continue;
                }
                if axis == 0 {
                    self.grid
                        .extend([Vec3::new(value, lo, 0.), Vec3::new(value, hi, 0.)]);
                } else {
                    self.grid
                        .extend([Vec3::new(lo, value, 0.), Vec3::new(hi, value, 0.)]);
                }
            }
        }
    }
}
