#![forbid(unsafe_code)]
use crate::camera::Camera;
use crate::model::ModelLibrary;
use io_types::{AppearanceId, Vec3, VisualStateId};
use io_world::WorldView;
use std::collections::HashMap;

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
/// Compact per-frame proposal; the matching instance is read only on a miss.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RenderProposal {
    pub item_id: u64,
    pub version: u64,
    pub model_id: u32,
}
#[derive(Default)]
pub struct Frame {
    active_ids: std::collections::HashSet<u64>,
    poses: HashMap<io_types::pose::SkeletonId, PoseScratch>,
    pub instances: Vec<Instance>,
    pub proposals: Vec<RenderProposal>,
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
        if !alpha.is_finite() {
            return Err("frame interpolation must be finite".into());
        }
        self.instances.clear();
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
        self.clip_from_world = view.matrix();
        let candidates = world.query(camera.target(), view.radius);
        static ENABLE_LEDGER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        self.ledger_source = if *ENABLE_LEDGER.get_or_init(|| std::env::var("IO_RENDER_LEDGER").as_deref() == Ok("1")) {
            world.changes().map_or(0, |changes| changes.identity())
        } else {
            0
        };
        if self.ledger_source != 0 {
            self.ledger_records.resize(world.items().len(), None);
        }
        self.candidate_count = candidates.len();
        for id in candidates {
            let item = &world.items()[id];
            let Some(renderable) = &item.renderable else {
                continue;
            };
            if view.sees(item.visibility_bounds()) {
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
                let joint_offset = u32::try_from(self.joint_matrices.len())
                    .map_err(|_| "frame joint offset overflow")?;
                joint_offset
                    .checked_add(
                        u32::try_from(variant.joint_mapping.len())
                            .map_err(|_| "variant joint count overflow")?,
                    )
                    .ok_or("frame joint count overflow")?;
                if !variant.joint_mapping.is_empty() {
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
                    item.render_transform(blend)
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
                self.instances.push(instance);
            }
        }
        std::mem::swap(&mut self.lod_choices, &mut self.next_lod_choices);
        self.instances
            .sort_unstable_by_key(|i| (i.model_id, i.item_id));
        self.proposals.clear();
        if self.ledger_source != 0 {
            self.proposals.extend(self.instances.iter().map(|instance| RenderProposal {
                item_id: instance.item_id,
                version: instance.version,
                model_id: instance.model_id,
            }));
        }
        if grid {
            self.build_grid(world, camera);
        }
        self.serial = serial;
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
