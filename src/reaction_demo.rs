//! Native exercise policy only: timed hits, Mixamo bone selection and tuning are not engine rules.
use crate::model::ModelLibrary;
use crate::projection::Frame;
use io_game::{animation::ClipPoseStage, stage::Stage};
use io_locomotion::reactions::PhysicalAnimation;
use io_types::{
    pose::{PoseError, PoseFrame, Skeleton},
    Vec3,
};
use io_world::{
    parts::{AngularDrive, PartDefinition, PartHandle, PartRig, PhysicalParts},
    AnimationInput, Collider, ColliderShape, Item, World, WorldView,
};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Scene-owned exercise policy, not a World/physics component.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub members: Vec<MemberDefinition>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberDefinition {
    pub item: String,
    /// World-space impulse; later hits alternate its sign.
    pub impulse: [f32; 3],
    #[serde(default)]
    pub phase_seconds: f64,
}
impl Definition {
    pub fn validate(&self) -> Result<(), String> {
        if self.members.is_empty() || self.members.len() > 1024 {
            return Err("reaction exercise requires 1..1024 members".into());
        }
        let mut names = HashSet::new();
        for member in &self.members {
            let impulse = Vec3::new(member.impulse[0], member.impulse[1], member.impulse[2]);
            let strength = impulse.dot(impulse).sqrt();
            if member.item.is_empty()
                || !names.insert(&member.item)
                || !strength.is_finite()
                || !(0.01..=30.).contains(&strength)
                || !member.phase_seconds.is_finite()
                || !(0. ..PERIOD).contains(&member.phase_seconds)
            {
                return Err("invalid/duplicate reaction member, impulse or phase".into());
            }
        }
        Ok(())
    }
}

const FIRST_HIT: f64 = 1.;
const PERIOD: f64 = 3.;
const FLIGHT: f64 = 0.8;
const FLASH: f64 = 0.25;
const RECOVERY: f64 = 1.5;

#[derive(Clone, Copy)]
struct Schedule {
    start: f64,
}
impl Schedule {
    fn next(&self, time: f64) -> (u64, f64) {
        let first = self.start + FIRST_HIT;
        let index = ((time - first) / PERIOD).floor().max(-1.) as i64 + 1;
        (index as u64, first + index as f64 * PERIOD)
    }
    fn last(&self, time: f64) -> Option<(u64, f64)> {
        if time + 1e-7 < self.start + FIRST_HIT {
            return None;
        }
        let index = ((time - self.start - FIRST_HIT + 1e-7) / PERIOD)
            .floor()
            .max(0.) as u64;
        Some((index, self.start + FIRST_HIT + index as f64 * PERIOD))
    }
}
fn direction(index: u64) -> Vec3 {
    Vec3::new(if index % 2 == 0 { 1. } else { -1. }, 0., 0.)
}
fn bone_world_point(
    item: &Item,
    skeleton: &Skeleton,
    pose: PoseFrame<'_>,
    node: usize,
    globals: &mut Vec<[f32; 16]>,
) -> Result<Vec3, PoseError> {
    skeleton.resolve(pose, globals)?;
    let matrix = globals.get(node).ok_or(PoseError::InvalidSkeleton)?;
    let size = item.transform.size;
    Ok(item.transform.anchor
        + item.transform.rotation.rotate(Vec3::new(
            matrix[12] * size.x,
            matrix[13] * size.y,
            matrix[14] * size.z,
        )))
}
fn surface_contact(chest: Vec3, impulse: Vec3) -> Vec3 {
    // Demo torso cross-section: approach the near chest surface, not its embedded joint.
    chest - impulse.scaled(0.18 / impulse.dot(impulse).sqrt())
}

/// Read-only visualization of the same deterministic test schedule, not another simulator.
pub struct Presentation {
    members: Vec<MemberPresentation>,
    shared_rigs: usize,
}
struct MemberPresentation {
    actor: u64,
    contact_node: usize,
    driven_node: usize,
    skeleton: Arc<Skeleton>,
    schedule: Schedule,
    globals: Vec<[f32; 16]>,
    impulse: Vec3,
}
impl Presentation {
    pub fn actor(&self) -> u64 {
        self.members[0].actor
    }
    pub fn is_crowd(&self) -> bool {
        self.members.len() > 1
    }
    pub fn lines(&self, world: &dyn WorldView) -> Vec<String> {
        if self.members.len() == 1 {
            return self.members[0].lines(world);
        }
        if let Some((item, error)) = world.animation_error() {
            return vec![
                "PHYSICAL REACTION CROWD - ERROR".into(),
                format!("ITEM {item}: {error}"),
            ];
        }
        let mut hits = 0;
        let mut incoming = 0;
        let mut recovering = 0;
        let mut missing = 0;
        for member in &self.members {
            let Some(pose) = world.pose(member.actor) else {
                missing += 1;
                continue;
            };
            let time = pose.time();
            let (_, next) = member.schedule.next(time);
            incoming += usize::from(next - time < FLIGHT);
            if let Some((index, at)) = member.schedule.last(time) {
                hits += index + 1;
                recovering += usize::from(time - at < RECOVERY);
            }
        }
        let (min, max) = self
            .members
            .iter()
            .map(|m| m.impulse.dot(m.impulse).sqrt())
            .fold((f32::INFINITY, 0_f32), |(min, max), v| {
                (min.min(v), max.max(v))
            });
        vec![
            format!("PHYSICAL REACTION LAB - {} CHARACTERS", self.members.len()),
            format!("IMPULSES {:.1} TO {:.1} KG M/S - HITS {hits}", min, max),
            format!("INCOMING {incoming} - RECOVERING {recovering} - MISSING {missing}"),
            "COLUMNS: WEAK TO STRONG - ROWS: IMPACT DIRECTION".into(),
            format!(
                "{} PARTS - {} SHARED RIGS",
                self.members.len() * 3,
                self.shared_rigs
            ),
            "ORBIT / PAN / ZOOM TO INSPECT - WASD FIRST ACTOR".into(),
            "ANCHORED ROTATION - NOT 200 FREE BODY RAGDOLLS".into(),
        ]
    }
    pub fn append(&mut self, world: &dyn WorldView, frame: &mut Frame) -> Result<(), String> {
        for member in &mut self.members {
            member.append(world, frame)?;
        }
        Ok(())
    }
}
impl MemberPresentation {
    pub fn lines(&self, world: &dyn WorldView) -> Vec<String> {
        let Some(pose) = world.pose(self.actor) else {
            return vec!["PHYSICAL REACTION LAB - MISSING POSE".into()];
        };
        if let Some((item, error)) = world.animation_error() {
            return vec![
                "PHYSICAL REACTION LAB - ERROR".into(),
                format!("ITEM {item}: {error}"),
            ];
        }
        let time = pose.time();
        let (_, next) = self.schedule.next(time);
        let last = self.schedule.last(time);
        let age = last.map_or(f64::INFINITY, |(_, at)| time - at);
        let phase = if age < FLASH {
            "HIT - PHYSICAL RECOIL"
        } else if age < RECOVERY {
            "RECOVERING TO ANIMATION"
        } else if next - time < FLIGHT {
            "INCOMING BOLT"
        } else {
            "READY"
        };
        vec![
            "PHYSICAL REACTION LAB - ENABLED".into(),
            phase.into(),
            format!(
                "HITS {} - NEXT IN {:.1}S",
                last.map_or(0, |(index, _)| index + 1),
                (next - time).max(0.)
            ),
            "GOLD BOLT HITS UPPER TORSO - FLASH MARKS IMPACT".into(),
            format!(
                "DRIVE {} - CONTACT {}",
                self.skeleton.nodes()[self.driven_node]
                    .name
                    .as_deref()
                    .unwrap_or("unnamed"),
                self.skeleton.nodes()[self.contact_node]
                    .name
                    .as_deref()
                    .unwrap_or("unnamed")
            ),
            "WASD MOVE - ORBIT / ZOOM TO INSPECT".into(),
            "ANIMATION CONTINUES - ROOT IS NOT KNOCKED BACK".into(),
        ]
    }
    pub fn append(&mut self, world: &dyn WorldView, frame: &mut Frame) -> Result<(), String> {
        let item = world.item(self.actor).ok_or("reaction actor is absent")?;
        let pose = world.pose(self.actor).ok_or("reaction pose is absent")?;
        let current = PoseFrame::checked(
            self.skeleton.id(),
            &self.skeleton,
            pose.current(),
            pose.time(),
        )
        .map_err(|e| e.to_string())?;
        let chest = bone_world_point(
            item,
            &self.skeleton,
            current,
            self.contact_node,
            &mut self.globals,
        )
        .map_err(|e| e.to_string())?;
        let time = pose.time();
        let (index, next) = self.schedule.next(time);
        let remaining = next - time;
        if (0. ..=FLIGHT).contains(&remaining) {
            let strength = self.impulse.dot(self.impulse).sqrt();
            let direction = self.impulse.scaled(direction(index).x / strength);
            let impact = surface_contact(chest, direction);
            let from = impact - direction.scaled(2.2);
            let progress = (1. - remaining / FLIGHT) as f32;
            let position = from + (impact - from).scaled(progress);
            orb(frame, position, 0.07);
            frame
                .grid
                .extend([position - direction.scaled(0.65), position]);
        }
        if let Some((index, at)) = self.schedule.last(time) {
            let age = time - at;
            if (0. ..FLASH).contains(&age) {
                let impact = surface_contact(chest, self.impulse.scaled(direction(index).x));
                let radius = 0.05 + age as f32 * 0.4;
                orb(frame, impact, radius);
                // A small contact pin makes the actual anatomical target unambiguous.
                orb(frame, impact, 0.025);
                for axis in [
                    Vec3::new(1., 0., 0.),
                    Vec3::new(0., 1., 0.),
                    Vec3::new(0., 0., 1.),
                ] {
                    frame.grid.extend([
                        impact - axis.scaled(radius * 1.5),
                        impact + axis.scaled(radius * 1.5),
                    ]);
                }
            }
        }
        frame.guide_ends = [frame.grid.len(); 3];
        Ok(())
    }
}
fn orb(frame: &mut Frame, center: Vec3, radius: f32) {
    for plane in 0..3 {
        for i in 0..24 {
            let p = |angle: f32| {
                let (s, c) = angle.sin_cos();
                center
                    + match plane {
                        0 => Vec3::new(c, s, 0.),
                        1 => Vec3::new(c, 0., s),
                        _ => Vec3::new(0., c, s),
                    }
                    .scaled(radius)
            };
            frame.grid.extend([
                p(i as f32 * std::f32::consts::TAU / 24.),
                p((i + 1) as f32 * std::f32::consts::TAU / 24.),
            ]);
        }
    }
}

struct Exercise {
    animation: PhysicalAnimation<ClipPoseStage>,
    torso: PartHandle,
    schedule: Schedule,
    last_hit: Option<u64>,
    impulse: Vec3,
    log_hits: bool,
    contact_node: usize,
    globals: Vec<[f32; 16]>,
}
impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for Exercise {
    type Output = PoseFrame<'b>;
    type Error = PoseError;
    fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
        let time = input.time;
        if let Some((index, _)) = self
            .schedule
            .last(time)
            .filter(|(index, _)| self.last_hit != Some(*index))
        {
            if self
                .animation
                .parts
                .frame(self.torso)
                .map_err(|e| PoseError::Sampling(e.to_string()))?
                .is_some()
            {
                let item = input.world.item(input.item).ok_or(PoseError::UnknownItem)?;
                let publication = input
                    .world
                    .pose(input.item)
                    .ok_or(PoseError::UnknownAnimator)?;
                let skeleton = publication.skeleton();
                let previous = PoseFrame::checked(
                    skeleton.id(),
                    skeleton,
                    publication.current(),
                    publication.time(),
                )?;
                let chest = bone_world_point(
                    item,
                    skeleton,
                    previous,
                    self.contact_node,
                    &mut self.globals,
                )?;
                let point = surface_contact(chest, self.impulse.scaled(direction(index).x));
                // Visual bolt and physical impulse share the same schedule and impact mapping.
                self.animation
                    .parts
                    .apply_impulse(self.torso, self.impulse.scaled(direction(index).x), point)
                    .map_err(|e| PoseError::Sampling(e.to_string()))?;
                self.last_hit = Some(index);
                if self.log_hits {
                    eprintln!(
                        "Physical reaction {}: Item {}, torso impulse; animation/movement continue",
                        index + 1,
                        self.animation.parts.item()
                    );
                }
            }
        }
        self.animation.run(input)
    }
}

pub fn install(
    library: &ModelLibrary,
    world: &mut World,
    name: &str,
) -> Result<Presentation, String> {
    install_definition(
        library,
        world,
        &Definition {
            members: vec![MemberDefinition {
                item: name.into(),
                impulse: [6., 0., 0.],
                phase_seconds: 0.,
            }],
        },
    )
}

pub fn install_definition(
    library: &ModelLibrary,
    world: &mut World,
    definition: &Definition,
) -> Result<Presentation, String> {
    definition.validate()?;
    let mut rigs = HashMap::new();
    let mut members = Vec::with_capacity(definition.members.len());
    for member in &definition.members {
        members.push(install_member(
            library,
            world,
            member,
            &mut rigs,
            definition.members.len() == 1,
        )?);
    }
    eprintln!(
        "Physical reaction exercise: {} actors, {} shared rigs; scheduled hits every {PERIOD}s",
        members.len(),
        rigs.len()
    );
    Ok(Presentation {
        members,
        shared_rigs: rigs.len(),
    })
}

fn install_member(
    library: &ModelLibrary,
    world: &mut World,
    member: &MemberDefinition,
    rigs: &mut HashMap<u32, Arc<PartRig>>,
    log_hits: bool,
) -> Result<MemberPresentation, String> {
    let name = &member.item;
    let index = library
        .config
        .items
        .iter()
        .position(|i| i.name == *name)
        .ok_or_else(|| format!("unknown physical-reaction item: {name}"))?;
    let item = world.items().get(index).ok_or("reaction item is absent")?;
    let actor = item.id;
    let appearance = library
        .appearance(
            item.renderable
                .as_ref()
                .ok_or("reaction item has no appearance")?
                .appearance_id,
        )
        .ok_or("unresolved reaction appearance")?;
    let model = library.models[appearance.base_mesh as usize - 1].clone();
    let skeleton = model.skeleton().map_err(|e| e.to_string())?;
    let rig = match rigs.entry(appearance.base_mesh) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
        std::collections::hash_map::Entry::Vacant(entry) => {
            let mut definitions = Vec::new();
            for (suffix, mass, radius, stiffness, damping) in [
                ("Spine", 8., 0.2, 6., 1.5),
                ("LeftArm", 2., 0.12, 10., 1.5),
                ("RightArm", 2., 0.12, 10., 1.5),
            ] {
                let matches: Vec<_> = skeleton
                    .nodes()
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.name.as_deref().is_some_and(|name| name.ends_with(suffix)))
                    .map(|(i, _)| i)
                    .collect();
                let [node] = matches.as_slice() else {
                    return Err(format!("reaction demo requires one {suffix} bone"));
                };
                let mut collider = Collider::new(ColliderShape::Sphere { radius });
                collider.offset = if suffix == "Spine" {
                    Vec3::new(0., 0., 0.12)
                } else {
                    Vec3::new(0., 0.2, 0.)
                };
                definitions.push(PartDefinition {
                    node: *node,
                    mass,
                    collider,
                    drive: AngularDrive {
                        stiffness,
                        damping,
                        max_angle: 0.85,
                        max_speed: 24.,
                        ..Default::default()
                    },
                });
            }
            let rig = PartRig::new(skeleton.clone(), definitions).map_err(|e| e.to_string())?;
            entry.insert(rig).clone()
        }
    };
    let torso_node = rig.definitions()[0].node;
    let contacts: Vec<_> = skeleton
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            n.name
                .as_deref()
                .is_some_and(|name| name.ends_with("Spine2"))
        })
        .map(|(i, _)| i)
        .collect();
    let [contact_node] = contacts.as_slice() else {
        return Err("reaction demo requires one Spine2 chest contact".into());
    };
    let contact_node = *contact_node;
    let parts = PhysicalParts::bind(actor, rig).map_err(|e| e.to_string())?;
    let torso = parts.part(torso_node).ok_or("missing torso part")?;
    let previous = world
        .pose(actor)
        .ok_or("reaction demo requires a bound animator")?
        .binding();
    let schedule = Schedule {
        start: world.animation_time() + member.phase_seconds,
    };
    let impulse = Vec3::new(member.impulse[0], member.impulse[1], member.impulse[2]);
    let stage = Exercise {
        animation: PhysicalAnimation::new(ClipPoseStage::new(model), parts),
        torso,
        schedule,
        last_hit: None,
        impulse,
        log_hits,
        contact_node,
        globals: Vec::new(),
    };
    let source = world
        .register_animator(skeleton.clone(), stage)
        .map_err(|e| e.to_string())?;
    world.unbind_animator(previous).map_err(|e| e.to_string())?;
    world
        .bind_animator(source, actor)
        .map_err(|e| e.to_string())?;
    world
        .evaluate_animations(&[index])
        .map_err(|e| e.to_string())?;
    Ok(MemberPresentation {
        actor,
        contact_node,
        driven_node: torso_node,
        skeleton,
        schedule,
        globals: Vec::new(),
        impulse,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use io_types::pose::PoseBuffer;
    #[test]
    fn imported_character_recoils_then_recovers_without_changing_its_movement_or_other_actors() {
        let library = ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/dodge.json"),
        )
        .unwrap();
        let mut world = crate::demo::world(&library).unwrap();
        let mut plain_world = crate::demo::world(&library).unwrap();
        let mut presentation = install(&library, &mut world, "hero").unwrap();
        let index = library
            .config
            .items
            .iter()
            .position(|i| i.name == "hero")
            .unwrap();
        let actor = world.items()[index].id;
        let skeleton = world.pose(actor).unwrap().skeleton().clone();
        let spine = skeleton
            .nodes()
            .iter()
            .position(|n| n.name.as_deref().is_some_and(|n| n.ends_with("Spine")))
            .unwrap();
        let mut max_difference = 0_f32;
        let mut buffer = PoseBuffer::new(skeleton.clone());
        let mut plain_buffer = PoseBuffer::new(skeleton);
        let mut globals = Vec::new();
        let mut palette = Vec::new();
        let mut plain_palette = Vec::new();
        let mut max_vertex_motion = 0_f32;
        let mut max_chest_motion = 0_f32;
        let appearance = library
            .appearance(
                world
                    .item(actor)
                    .unwrap()
                    .renderable
                    .as_ref()
                    .unwrap()
                    .appearance_id,
            )
            .unwrap();
        let model = library.mesh(appearance.base_mesh).unwrap();
        for n in 1..=210 {
            world.simulate(&[index], 1. / 60.);
            plain_world.simulate(&[index], 1. / 60.);
            assert_eq!(world.animation_error(), None);
            assert_eq!(world.items(), plain_world.items());
            let a = world.pose(actor).unwrap().current()[spine].rotation;
            let b = plain_world.pose(actor).unwrap().current()[spine].rotation;
            let delta = a.angular_velocity_to(b, 1.);
            let difference = delta.dot(delta).sqrt();
            if n < 60 {
                assert!(difference < 1e-5);
            }
            max_difference = max_difference.max(difference);
            if n == 210 {
                assert!(
                    difference < max_difference * 0.03,
                    "{difference}/{max_difference}"
                );
            }
            let pose = world
                .pose(actor)
                .unwrap()
                .sample_into(1., &mut buffer)
                .unwrap();
            model.skin_pose(pose, &mut globals, &mut palette).unwrap();
            assert!(palette.iter().flatten().all(|v| v.is_finite()));
            if n == 30 || n == 66 {
                let mut frame = Frame::default();
                presentation.append(&world, &mut frame).unwrap();
                assert!(
                    !frame.grid.is_empty(),
                    "incoming bolt and impact must be visible"
                );
                let lines = presentation.lines(&world);
                assert!(lines.iter().any(|line| line.contains(if n == 30 {
                    "INCOMING BOLT"
                } else {
                    "HIT - PHYSICAL RECOIL"
                })));
                assert!(frame.grid.iter().all(|p| p.finite()));
            }
            if n == 75 {
                model
                    .skin_pose(
                        plain_world
                            .pose(actor)
                            .unwrap()
                            .sample_into(1., &mut plain_buffer)
                            .unwrap(),
                        &mut globals,
                        &mut plain_palette,
                    )
                    .unwrap();
                let skin = |vertex: &io_assets::Vertex, palette: &[[f32; 16]]| {
                    let mut p = Vec3::default();
                    for (&joint, &weight) in vertex.joints.iter().zip(&vertex.weights) {
                        let m = palette[joint as usize];
                        let v = vertex.position;
                        p = p + Vec3::new(
                            m[0] * v.x + m[4] * v.y + m[8] * v.z + m[12],
                            m[1] * v.x + m[5] * v.y + m[9] * v.z + m[13],
                            m[2] * v.x + m[6] * v.y + m[10] * v.z + m[14],
                        )
                        .scaled(weight);
                    }
                    p
                };
                let neck = presentation.members[0]
                    .skeleton
                    .nodes()
                    .iter()
                    .position(|node| {
                        node.name
                            .as_deref()
                            .is_some_and(|name| name.ends_with("Neck"))
                    })
                    .unwrap();
                let waist_z = globals[spine][14];
                let neck_z = globals[neck][14];
                let chest = globals[presentation.members[0].contact_node];
                for vertex in model.vertices() {
                    let baseline = skin(vertex, &plain_palette);
                    let delta = skin(vertex, &palette) - baseline;
                    max_vertex_motion = max_vertex_motion.max(delta.dot(delta).sqrt());
                    let dx = baseline.x - chest[12];
                    let dy = baseline.y - chest[13];
                    if baseline.z > waist_z + 0.01
                        && baseline.z < neck_z - 0.03
                        && dx * dx + dy * dy < 0.22_f32.powi(2)
                    {
                        max_chest_motion = max_chest_motion.max(delta.dot(delta).sqrt());
                    }
                }
            }
        }
        assert!(
            max_difference > 0.35,
            "expected visible physical recoil, got {max_difference}"
        );
        assert!(
            max_vertex_motion > 0.15,
            "expected visible skin displacement, got {max_vertex_motion}m"
        );
        assert!(
            max_chest_motion > 0.08,
            "reaction must move chest vertices, not just head: {max_chest_motion}m"
        );
        assert_eq!(world.items().len(), plain_world.items().len());
    }

    #[test]
    fn bolt_and_hit_schedules_share_boundaries_without_drift() {
        let schedule = Schedule { start: 5. };
        assert_eq!(schedule.last(5.), None);
        assert_eq!(schedule.next(5.), (0, 6.));
        assert_eq!(schedule.next(5.9), (0, 6.));
        assert_eq!(schedule.last(6.), Some((0, 6.)));
        assert_eq!(schedule.next(6.), (1, 9.));
        assert_eq!(schedule.last(9.), Some((1, 9.)));
        assert_eq!(direction(0), direction(2));
        assert_eq!(direction(0), direction(1).scaled(-1.));
    }

    #[test]
    fn contact_is_at_chest_geometry_and_old_world_offset_would_land_at_head() {
        let library = ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/dodge.json"),
        )
        .unwrap();
        let mut world = crate::demo::world(&library).unwrap();
        let mut presentation = install(&library, &mut world, "hero").unwrap();
        let member = &mut presentation.members[0];
        let skeleton = member.skeleton.clone();
        let head = skeleton
            .nodes()
            .iter()
            .position(|n| n.name.as_deref().is_some_and(|name| name.ends_with("Head")))
            .unwrap();
        let neck = skeleton
            .nodes()
            .iter()
            .position(|n| n.name.as_deref().is_some_and(|name| name.ends_with("Neck")))
            .unwrap();
        let rest = PoseBuffer::new(skeleton.clone());
        let item = world.item(member.actor).unwrap();
        let contact = bone_world_point(
            item,
            &skeleton,
            rest.finish(0.).unwrap(),
            member.contact_node,
            &mut member.globals,
        )
        .unwrap();
        let head = bone_world_point(
            item,
            &skeleton,
            rest.finish(0.).unwrap(),
            head,
            &mut member.globals,
        )
        .unwrap();
        let neck = bone_world_point(
            item,
            &skeleton,
            rest.finish(0.).unwrap(),
            neck,
            &mut member.globals,
        )
        .unwrap();
        let length = |v: Vec3| v.dot(v).sqrt();
        assert!(contact.z < neck.z && neck.z < head.z);
        let old_hit = contact + Vec3::new(0., 0., 0.35);
        assert!(
            length(old_hit - head) < length(old_hit - contact),
            "old contact was closer to head than torso"
        );
        assert!(length(contact - head) > 0.2);
        let visible_contact = surface_contact(contact, Vec3::new(1., 0., 0.));
        assert_eq!(visible_contact.z, contact.z);
        assert!((length(visible_contact - contact) - 0.18).abs() < 1e-5);
        assert!(length(visible_contact - head) > 0.2);
        let drive = &skeleton.nodes()[member.driven_node];
        assert!(drive.name.as_deref().unwrap().ends_with("Spine"));
        assert!(skeleton.nodes()[member.contact_node]
            .name
            .as_deref()
            .unwrap()
            .ends_with("Spine2"));
    }

    #[test]
    fn crowd_advances_all_200_independent_poses_at_144_ticks_and_varies_reactions() {
        let library = ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/dungeon/reactions-200.json"),
        )
        .unwrap();
        assert_eq!(library.config.simulation.tick_hz(), 144);
        let (mut world, mut presentation) = crate::demo::world_with_reactions(&library).unwrap();
        let presentation = presentation.as_mut().unwrap();
        assert_eq!(presentation.members.len(), 200);
        assert_eq!(presentation.shared_rigs, 1);
        let indices: Vec<_> = world
            .items()
            .iter()
            .enumerate()
            .filter_map(|(i, item)| world.pose(item.id).map(|_| i))
            .collect();
        assert_eq!(indices.len(), 200);
        let model = library
            .models
            .iter()
            .find(|model| model.joint_count() > 0)
            .unwrap()
            .clone();
        let mut plain = ClipPoseStage::new(model.clone());
        let mut target = PoseBuffer::new(model.skeleton().unwrap());
        let spine = presentation.members[0].driven_node;
        let mut peaks = vec![0_f32; 200];
        let dt = library.config.simulation.seconds() as f32;
        for _ in 0..456 {
            world.simulate(&indices, dt);
            assert_eq!(world.animation_error(), None);
            let baseline = plain
                .run(AnimationInput {
                    world: &world,
                    item: presentation.actor(),
                    time: world.animation_time(),
                    seconds: dt,
                    output: &mut target,
                })
                .unwrap();
            for (peak, member) in peaks.iter_mut().zip(&presentation.members) {
                let pose = world.pose(member.actor).unwrap();
                assert_eq!(pose.time(), world.animation_time());
                let delta = baseline.locals()[spine]
                    .rotation
                    .angular_velocity_to(pose.current()[spine].rotation, 1.);
                *peak = peak.max(delta.dot(delta).sqrt());
            }
        }
        assert!(
            peaks.iter().all(|peak| *peak > 0.001),
            "every actor must actually react: {peaks:?}"
        );
        for row in 0..10 {
            assert!(
                peaks[row * 20 + 19] > peaks[row * 20] * 3.,
                "stronger hit should exceed weak hit in row {row}"
            );
        }
        for member in &presentation.members {
            assert_eq!(world.item(member.actor).unwrap().simulated_ticks, 456);
        }
        let mut frame = Frame::default();
        presentation.append(&world, &mut frame).unwrap();
        assert!(frame.grid.iter().all(|p| p.finite()));
        assert!(presentation.lines(&world)[0].contains("200 CHARACTERS"));
    }

    #[test]
    fn reaction_definition_rejects_duplicate_missing_or_invalid_settings() {
        let member = MemberDefinition {
            item: "test".into(),
            impulse: [1., 0., 0.],
            phase_seconds: 0.,
        };
        assert!(Definition { members: vec![] }.validate().is_err());
        assert!(Definition {
            members: vec![member.clone(), member.clone()]
        }
        .validate()
        .is_err());
        assert!(Definition {
            members: vec![MemberDefinition {
                impulse: [0.; 3],
                ..member.clone()
            }]
        }
        .validate()
        .is_err());
        assert!(Definition {
            members: vec![MemberDefinition {
                phase_seconds: 3.,
                ..member.clone()
            }]
        }
        .validate()
        .is_err());
        assert!(Definition {
            members: vec![member]
        }
        .validate()
        .is_ok());
        assert!(serde_json::from_str::<Definition>(r#"{"members":[],"unknown":true}"#).is_err());
    }
}
