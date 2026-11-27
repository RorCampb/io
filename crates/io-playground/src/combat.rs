//! Playground combat policy composed with existing locomotion, perception and pose stages.
use crate::{BattleDiagnostic, BattlePhase, Error, Event};
use io_assets::{Model, PoseSample, PoseWorkspace};
use io_game::{animation::ClipPoseStage, stage::Stage, PluginWorld};
use io_locomotion::reactions::PhysicalAnimation;
use io_types::{
    pose::{PoseBuffer, PoseError, PoseFrame},
    RootMotion, Vec3,
};
use io_world::{
    parts::{AngularDrive, PartDefinition, PartHandle, PartRig, PhysicalParts},
    AnimationInput, Collider, ColliderShape, WorldCommand, WorldView,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
pub mod weapon;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CombatSettings {
    pub weapon: Option<weapon::WeaponSettings>,
    pub punch_clip: String,
    pub block_clip: String,
    pub torso_bone: String,
    pub hand_bone: String,
    pub aim_bone: String,
    pub hand_radius: f32,
    pub punch_start_seconds: f32,
    pub speed: f32,
    pub block_seconds: f32,
    pub blend_in_seconds: f32,
    pub blend_out_seconds: f32,
    pub impact_seconds: f32,
    pub strike_seconds: f32,
    pub input_buffer_seconds: f32,
    pub reach: f32,
    pub damage: u32,
    pub impulse: f32,
    pub cooldown_seconds: f32,
    pub guard_chance: f32,
    pub reset_player_health: bool,
}
impl Default for CombatSettings {
    fn default() -> Self {
        Self {
            weapon: None,
            punch_clip: "punching".into(),
            block_clip: "body_block".into(),
            torso_bone: "mixamorig:Spine".into(),
            hand_bone: "mixamorig:LeftHand".into(),
            aim_bone: "mixamorig:LeftArm".into(),
            hand_radius: 0.09,
            punch_start_seconds: 0.15,
            speed: 1.8,
            block_seconds: 0.65,
            blend_in_seconds: 0.035,
            blend_out_seconds: 0.08,
            impact_seconds: 0.2,
            strike_seconds: 0.06,
            input_buffer_seconds: 0.18,
            reach: 2.,
            damage: 18,
            impulse: 5.,
            cooldown_seconds: 0.04,
            guard_chance: 0.3,
            reset_player_health: true,
        }
    }
}
impl CombatSettings {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(weapon) = &self.weapon {
            weapon.validate()?;
        }
        if self.punch_clip.is_empty()
            || self.block_clip.is_empty()
            || self.torso_bone.is_empty()
            || self.hand_bone.is_empty()
            || self.aim_bone.is_empty()
            || self.damage == 0
            || self.damage > 10000
            || [
                (self.speed, 0.1, 4.),
                (self.hand_radius, 0.01, 0.3),
                (self.punch_start_seconds, 0., 1.),
                (self.impact_seconds, 0.01, 3.),
                (self.strike_seconds, 0.01, 0.5),
                (self.input_buffer_seconds, 0., 0.5),
                (self.reach, 0.5, 4.),
                (self.impulse, 0.01, 40.),
                (self.cooldown_seconds, 0., 10.),
                (self.block_seconds, 0.15, 5.),
                (self.blend_in_seconds, 0.001, 0.2),
                (self.blend_out_seconds, 0.001, 0.2),
                (self.guard_chance, 0., 1.),
            ]
            .iter()
            .any(|&(v, lo, hi)| !v.is_finite() || v < lo || v > hi)
        {
            return Err("invalid playground combat settings".into());
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug)]
pub enum CombatInput {
    AttackHeld(bool),
    WeaponCombo,
    WeaponAttack {
        horizontal: f32,
        distance: f32,
        moving: bool,
    },
    ToggleTrace,
    Aim(Option<crate::combat_camera::CombatAim>),
    Punch,
    Block,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionPhase {
    Ready,
    Windup,
    Strike,
    Recovery,
    Block,
}
#[derive(Clone, Copy, Debug)]
struct Visual {
    clip: usize,
    start: f64,
    duration: f64,
    speed: f32,
    offset: f32,
}
// Reach the authored strike sooner while leaving more time for its follow-through.
fn weapon_clip_progress(progress: f32) -> f32 {
    let p = progress.clamp(0., 1.);
    if p < 0.18 { p * (0.32 / 0.18) }
    else { 0.32 + (p - 0.18) * (0.68 / 0.82) }
}
fn swing_impulse(progress: f32, moving: bool) -> f32 {
    let p = progress.clamp(0., 1.);
    4. * p * (1. - p) * if moving { 14. } else { 6. }
}
#[cfg(test)]
mod swing_force_tests {
    use super::swing_impulse;
    #[test]
    fn force_peaks_halfway_and_moving_swings_hit_harder() {
        for moving in [false, true] {
            assert_eq!(swing_impulse(0., moving), 0.);
            assert_eq!(swing_impulse(1., moving), 0.);
            assert!(swing_impulse(0.5, moving) > swing_impulse(0.25, moving));
            assert_eq!(swing_impulse(0.25, moving), swing_impulse(0.75, moving));
        }
        assert!(swing_impulse(0.5, true) > swing_impulse(0.5, false));
    }
}
#[derive(Debug, Default)]
struct Signal {
    attack_held: bool,
    attack_request: Option<weapon::AttackIntent>,
    weapon_visual: Option<Visual>,
    last_weapon_attack: Option<(weapon::AttackIntent, f64)>,
    combo_until: Option<f64>,
    last_weapon_press: Option<f64>,
    thrust: Option<(f64, f64)>,
    swing_force: Option<(f64, f64, bool)>,
    weapon_impulse: Option<(u64, Vec3, Vec3)>,
    trace_visible: bool,
    blade_trace: std::collections::VecDeque<(Vec3, Vec3)>,
    hand: Option<HandSample>,
    strike: Option<Strike>,
    contact: Option<(u64, io_world::CastContact, Vec3)>,
    aim: Option<crate::combat_camera::CombatAim>,
    aim_point: Option<Vec3>,
    aim_anchor: Option<AimAnchor>,
    visual: Option<Visual>,
    impulses: Vec<(Vec3, Vec3)>,
    weakness: f32,
}
#[derive(Clone, Copy, Debug)]
struct AimAnchor {
    time: f64,
    previous: Vec3,
    current: Vec3,
}
#[derive(Clone, Copy, Debug)]
struct HandSample {
    time: f64,
    point: Vec3,
}
#[derive(Clone)]
struct Fighter {
    model: Arc<Model>,
    signal: Arc<Mutex<Signal>>,
    installed: bool,
    punch: usize,
    block: usize,
    weapon_clips: Option<[usize; 3]>,
    until: f64,
    ready: f64,
    blocking: bool,
    impact_at: f64,
    strike_end: f64,
}
impl Fighter {
    fn accepts(&self, block: bool, time: f64) -> bool {
        (self.blocking && !block) || time >= self.ready
    }
    fn phase(&self, time: f64) -> ActionPhase {
        if self.blocking && time < self.until {
            ActionPhase::Block
        } else if !self.blocking && time < self.impact_at {
            ActionPhase::Windup
        } else if !self.blocking && time < self.strike_end {
            ActionPhase::Strike
        } else if time < self.until.max(self.ready) {
            ActionPhase::Recovery
        } else {
            ActionPhase::Ready
        }
    }
}
impl std::fmt::Debug for Fighter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fighter")
            .field("installed", &self.installed)
            .field("until", &self.until)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug)]
struct Strike {
    sequence: u64,
    attacker: u64,
    at: f64,
    end: f64,
}
#[derive(Clone, Debug)]
pub struct Combat {
    weapon_item: Option<u64>,
    settings: CombatSettings,
    player: u64,
    fighters: BTreeMap<u64, Fighter>,
    pending: Vec<Strike>,
    sequence: u64,
    pub resets: u64,
    buffered_punch: Option<f64>,
    pub last_hit: Option<(u64, u32, bool)>,
}
impl Combat {
    pub fn new(
        settings: CombatSettings,
        player: u64,
        models: Vec<(u64, Arc<Model>)>,
        world: &dyn WorldView,
    ) -> Result<Self, String> {
        settings.validate()?;
        let mut fighters = BTreeMap::new();
        for (id, model) in models {
            let find = |name: &str| {
                model
                    .clips()
                    .iter()
                    .position(|c| c.name() == name)
                    .ok_or_else(|| format!("missing combat clip {name}"))
            };
            let punch = find(&settings.punch_clip)?;
            let block = find(&settings.block_clip)?;
            let weapon_clips = if id == player {
                match settings
                    .weapon
                    .as_ref()
                    .and_then(|w| w.idle_clip.as_ref().map(|idle| (w, idle)))
                {
                    Some((w, idle)) => Some([
                        find(idle)?,
                        find(w.left_clip.as_ref().ok_or("missing left weapon clip")?)?,
                        find(w.right_clip.as_ref().ok_or("missing right weapon clip")?)?,
                    ]),
                    None => None,
                }
            } else {
                None
            };
            if f64::from(settings.impact_seconds + settings.strike_seconds)
                >= f64::from(model.clips()[punch].duration() - settings.punch_start_seconds)
                    / f64::from(settings.speed)
            {
                return Err("combat strike must end before punch completion".into());
            }
            if world.item(id).is_none_or(|i| i.durability.is_none()) {
                return Err("combat actors need durability".into());
            }
            if !model
                .skeleton()
                .map_err(|e| e.to_string())?
                .nodes()
                .iter()
                .any(|n| n.name.as_deref() == Some(&settings.torso_bone))
            {
                return Err("missing combat torso binding".into());
            }
            if model
                .skeleton()
                .map_err(|e| e.to_string())?
                .node(&settings.hand_bone)
                .is_none()
            {
                return Err("missing combat hand binding".into());
            }
            let skeleton = model.skeleton().map_err(|e| e.to_string())?;
            let aim_root = skeleton
                .node(&settings.aim_bone)
                .ok_or("missing combat aim binding")?;
            let torso = skeleton
                .node(&settings.torso_bone)
                .ok_or("missing combat torso binding")?;
            let descendant = |child: usize, ancestor: usize| {
                let mut next = skeleton.nodes()[child].parent;
                while let Some(node) = next {
                    if node == ancestor {
                        return true;
                    }
                    next = skeleton.nodes()[node].parent;
                }
                false
            };
            if !descendant(aim_root, torso)
                || !descendant(
                    skeleton.node(&settings.hand_bone).ok_or("missing hand")?,
                    aim_root,
                )
            {
                return Err("combat aim bone must lie between torso and hand".into());
            }
            fighters.insert(
                id,
                Fighter {
                    model,
                    signal: Arc::new(Mutex::new(Signal::default())),
                    installed: false,
                    punch,
                    block,
                    weapon_clips,
                    until: 0.,
                    ready: 0.,
                    blocking: false,
                    impact_at: 0.,
                    strike_end: 0.,
                },
            );
        }
        if !fighters.contains_key(&player) {
            return Err("combat player missing".into());
        }
        Ok(Self {
            weapon_item: None,
            settings,
            player,
            fighters,
            pending: vec![],
            sequence: 0,
            resets: 0,
            buffered_punch: None,
            last_hit: None,
        })
    }
    pub fn actors(&self) -> impl Iterator<Item = u64> + '_ {
        self.fighters.keys().copied()
    }
    pub fn has_weapon(&self) -> bool {
        self.weapon_item.is_some()
    }
    /// The currently selected imported swing and its requested playback duration.
    pub fn weapon_animation(&self) -> Option<(String, f32)> {
        let fighter = self.fighters.get(&self.player)?;
        let signal = fighter.signal.lock().ok()?;
        let visual = signal.weapon_visual?;
        Some((
            fighter.model.clips().get(visual.clip)?.name().to_owned(),
            visual.duration as f32,
        ))
    }
    pub fn weapon_trace(&self) -> Vec<Vec3> {
        let Ok(signal) = self.fighters[&self.player].signal.lock() else {
            return Vec::new();
        };
        if !signal.trace_visible {
            return Vec::new();
        }
        signal
            .blade_trace
            .iter()
            .flat_map(|&(a, b)| [a, b])
            .collect()
    }
    pub fn bind_weapon(&mut self, item: u64, world: &dyn WorldView) -> Result<(), String> {
        let target = world.item(item).ok_or("unknown weapon Item")?;
        if self.settings.weapon.is_none()
            || self.fighters.contains_key(&item)
            || target.physics_body.is_some()
            || target.character_body.is_some()
            || target.motion.is_some()
        {
            return Err("weapon requires a separate, pose-owned Item".into());
        }
        self.weapon_item = Some(item);
        Ok(())
    }
    pub fn hand_position(&self, actor: u64) -> Option<Vec3> {
        self.fighters
            .get(&actor)?
            .signal
            .lock()
            .ok()?
            .hand
            .map(|h| h.point)
    }
    pub fn action_phase(&self, actor: u64, time: f64) -> Option<ActionPhase> {
        self.fighters.get(&actor).map(|f| f.phase(time))
    }
    pub fn aim_point(&self, actor: u64) -> Option<Vec3> {
        self.fighters.get(&actor)?.signal.lock().ok()?.aim_point
    }
    /// Presentation only: interpolate the local anchor with the rendered actor.
    /// The simulated world-space point and physical hand contacts remain unchanged.
    pub fn render_aim_offset(&self, actor: u64, alpha: f32) -> Option<Vec3> {
        if !alpha.is_finite() {
            return None;
        }
        let anchor = self.fighters.get(&actor)?.signal.lock().ok()?.aim_anchor?;
        Some(anchor.previous + (anchor.current - anchor.previous).scaled(alpha.clamp(0., 1.)))
    }
    /// Next other actor's strike-window opening, not a guaranteed hit or perception source.
    pub fn next_impact(&self, observer: u64) -> Option<f64> {
        self.pending
            .iter()
            .filter(|s| s.attacker != observer)
            .map(|s| s.at)
            .min_by(f64::total_cmp)
    }
    pub fn incapacitated(&self, actor: u64, world: &dyn WorldView) -> bool {
        self.fighters.contains_key(&actor) && !alive(world, actor)
    }
    pub fn install(&mut self, world: &mut PluginWorld<Event>) -> Result<(), Error> {
        if self.settings.weapon.is_some() && self.weapon_item.is_none() {
            return Err(Error::InvalidWorld);
        }
        let mut rigs: Vec<Arc<PartRig>> = Vec::new();
        for (&id, fighter) in &mut self.fighters {
            if fighter.installed {
                continue;
            }
            let skeleton = fighter.model.skeleton().map_err(|_| Error::InvalidWorld)?;
            let node = skeleton
                .nodes()
                .iter()
                .position(|n| n.name.as_deref() == Some(&self.settings.torso_bone))
                .ok_or(Error::InvalidWorld)?;
            let mut collider = Collider::new(ColliderShape::Sphere { radius: 0.2 });
            collider.offset = Vec3::new(0., 0., 0.12);
            let rig = if let Some(rig) = rigs.iter().find(|r| r.skeleton().id() == skeleton.id()) {
                rig.clone()
            } else {
                let rig = PartRig::new(
                    skeleton.clone(),
                    vec![PartDefinition {
                        node,
                        mass: 8.,
                        collider,
                        drive: AngularDrive {
                            stiffness: 8.,
                            damping: 1.5,
                            max_angle: 1.1,
                            ..Default::default()
                        },
                    }],
                )
                .map_err(|_| Error::InvalidWorld)?;
                rigs.push(rig.clone());
                rig
            };
            let parts = PhysicalParts::bind(id, rig).map_err(|_| Error::InvalidWorld)?;
            let part = parts.part(node).ok_or(Error::InvalidWorld)?;
            let mut reference_pose = PoseBuffer::new(skeleton.clone());
            let reference = fighter
                .model
                .sample_local_pose(
                    Some(PoseSample {
                        clip: fighter.punch,
                        time: self.settings.punch_start_seconds
                            + (self.settings.impact_seconds + self.settings.strike_seconds * 0.5)
                                * self.settings.speed,
                        looping: false,
                        root_motion: RootMotion::InPlaceFixedHeight,
                    }),
                    None,
                    &mut fighter.model.pose_workspace(),
                    &mut reference_pose,
                    0.,
                )
                .map_err(|_| Error::InvalidWorld)?;
            let _ = reference;
            let hand = skeleton
                .node(&self.settings.hand_bone)
                .ok_or(Error::InvalidWorld)?;
            let weapon = if id == self.player {
                self.settings
                    .weapon
                    .as_ref()
                    .map(|settings| {
                        weapon::WeaponPose::new(
                            settings.clone(),
                            &skeleton,
                            &self.settings.aim_bone,
                            &self.settings.hand_bone,
                        )
                    })
                    .transpose()
                    .map_err(|_| Error::InvalidWorld)?
            } else {
                None
            };
            let source = CombatPose {
                armed: id == self.player && self.settings.weapon.is_some(),
                weapon_idle: fighter.weapon_clips.map(|clips| clips[0]),
                base: ClipPoseStage::new(fighter.model.clone()),
                model: fighter.model.clone(),
                scratch: fighter.model.pose_workspace(),
                signal: fighter.signal.clone(),
                overlay: PoseBuffer::new(skeleton.clone()),
                mask: skeleton
                    .nodes()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, _)| {
                        let mut ancestor = Some(i);
                        while let Some(a) = ancestor {
                            if a == node {
                                return Some(i);
                            }
                            ancestor = skeleton.nodes()[a].parent;
                        }
                        None
                    })
                    .collect(),
                blend_in: self.settings.blend_in_seconds,
                blend_out: self.settings.blend_out_seconds,
                previous: PoseBuffer::new(skeleton.clone()),
                from: PoseBuffer::new(skeleton.clone()),
                active_start: None,
                weapon_marker: None,
                weapon_blend_start: 0.,
                sampled: false,
                torso: node,
                aim_root: skeleton
                    .node(&self.settings.aim_bone)
                    .ok_or(Error::InvalidWorld)?,
                globals: Vec::new(),
                reference_pose,
                predicted: PoseBuffer::new(skeleton.clone()),
                hand,
            };
            let stage = ReactionPose {
                weapon,
                weapon_length: (id == self.player)
                    .then(|| self.settings.weapon.as_ref().map(|w| w.length))
                    .flatten(),
                animation: PhysicalAnimation::new(source, parts),
                part,
                signal: fighter.signal.clone(),
                hand_node: skeleton
                    .node(&self.settings.hand_bone)
                    .ok_or(Error::InvalidWorld)?,
                globals: Vec::new(),
                previous_hand: None,
                hand_radius: self.settings.hand_radius,
                contacted: None,
            };
            let old = world.pose(id).ok_or(Error::InvalidWorld)?.binding();
            let animator = world
                .register_animator(skeleton, stage)
                .map_err(|_| Error::InvalidWorld)?;
            world
                .unbind_animator(old)
                .map_err(|_| Error::InvalidWorld)?;
            world
                .bind_animator(animator, id)
                .map_err(|_| Error::InvalidWorld)?;
            if id == self.player {
                if let Some(item) = self.weapon_item {
                    world
                        .bind_joint_attachment(
                            item,
                            io_world::JointAttachment::new(
                                id,
                                fighter
                                    .model
                                    .skeleton()
                                    .map_err(|_| Error::InvalidWorld)?
                                    .id(),
                                hand,
                                if fighter.weapon_clips.is_some() {
                                    io_types::pose::LocalPose {
                                        translation: io_types::Vec3::new(
                                            weapon::PALM_OFFSET.x,
                                            weapon::PALM_OFFSET.y,
                                            weapon::PALM_OFFSET.z,
                                        ),
                                        rotation: io_types::Rotation::from_xyzw(
                                            glam::Quat::from_rotation_arc(
                                                glam::Vec3::Y,
                                                glam::Vec3::X,
                                            )
                                            .to_array(),
                                        )
                                        .map_err(|_| Error::InvalidWorld)?,
                                        ..Default::default()
                                    }
                                } else {
                                    io_types::pose::LocalPose::default()
                                },
                            ),
                        )
                        .map_err(|_| Error::InvalidWorld)?;
                }
            }
            fighter.installed = true;
        }
        Ok(())
    }
    pub fn input(
        &mut self,
        command: CombatInput,
        world: &mut PluginWorld<Event>,
    ) -> Result<(), Error> {
        let time = world.animation_time();
        match command {
            CombatInput::ToggleTrace => {
                let mut signal = self.fighters[&self.player]
                    .signal
                    .lock()
                    .map_err(|_| Error::InvalidWorld)?;
                signal.trace_visible = !signal.trace_visible;
                Ok(())
            }
            CombatInput::AttackHeld(held) => {
                let mut signal = self.fighters[&self.player]
                    .signal
                    .lock()
                    .map_err(|_| Error::InvalidWorld)?;
                if signal.combo_until.is_some() || signal.thrust.is_some() { return Ok(()); }
                signal.attack_held = held;
                if !held {
                    signal.attack_request = None;
                    signal.weapon_visual = None;
                    signal.swing_force = None;
                }
                Ok(())
            }
            CombatInput::WeaponAttack {
                horizontal,
                distance,
                moving,
            } => {
                let Some(settings) = self.settings.weapon.as_ref() else { return Err(Error::InvalidInput); };
                if !horizontal.is_finite()
                    || !distance.is_finite()
                    || !(0. ..=1.).contains(&distance)
                {
                    return Err(Error::InvalidInput);
                }
                let mut signal = self.fighters[&self.player]
                    .signal
                    .lock()
                    .map_err(|_| Error::InvalidWorld)?;
                if !signal.attack_held {
                    if signal.last_weapon_press.is_some_and(|last| time >= last && time - last <= 0.3) {
                        signal.last_weapon_press = None;
                        signal.last_weapon_attack = None;
                        signal.combo_until = None;
                        signal.weapon_visual = None;
                        signal.attack_request = None;
                        signal.swing_force = None;
                        signal.attack_held = true;
                        signal.thrust = Some((time, time + 0.6));
                        return Ok(());
                    }
                    signal.last_weapon_press = Some(time);
                    let attack = weapon::AttackIntent {
                        horizontal,
                        distance,
                        moving,
                    };
                    signal.attack_request = Some(attack);
                    let duration = attack.duration() / settings.swing_speed;
                    signal.swing_force = Some((time, f64::from(duration), moving));
                    signal.last_weapon_attack = Some((attack, time + f64::from(duration) + 0.35));
                    if let Some(clips) = self.fighters[&self.player].weapon_clips {
                        let clip = clips[if horizontal < 0. { 1 } else { 2 }];
                        signal.weapon_visual = Some(Visual {
                            clip,
                            start: time,
                            duration: f64::from(duration),
                            speed: self.fighters[&self.player].model.clips()[clip].duration()
                                / duration,
                            offset: 0.,
                        });
                    }
                    signal.attack_held = true;
                }
                Ok(())
            }
            CombatInput::WeaponCombo => {
                let Some(settings) = self.settings.weapon.as_ref() else { return Ok(()); };
                let fighter = &self.fighters[&self.player];
                let mut signal = fighter.signal.lock().map_err(|_| Error::InvalidWorld)?;
                signal.last_weapon_press = None;
                if signal.thrust.is_some() { return Ok(()); }
                let Some((mut attack, expires)) = signal.last_weapon_attack.take() else { return Ok(()); };
                if time > expires { return Ok(()); }
                attack.horizontal = if attack.horizontal < 0. { 1. } else { -1. };
                let duration = attack.duration() / settings.swing_speed;
                signal.attack_request = Some(attack);
                signal.attack_held = true;
                signal.combo_until = Some(time + f64::from(duration));
                signal.swing_force = Some((time, f64::from(duration), attack.moving));
                if let Some(clips) = fighter.weapon_clips {
                    let clip = clips[if attack.horizontal < 0. { 1 } else { 2 }];
                    signal.weapon_visual = Some(Visual { clip, start: time, duration: f64::from(duration),
                        speed: fighter.model.clips()[clip].duration() / duration, offset: 0. });
                }
                Ok(())
            }
            CombatInput::Aim(aim) => {
                if aim.is_some_and(|a| !a.valid()) {
                    return Err(Error::InvalidInput);
                }
                let mut signal = self.fighters[&self.player]
                    .signal
                    .lock()
                    .map_err(|_| Error::InvalidWorld)?;
                signal.aim = aim;
                if aim.is_none() {
                    signal.attack_held = false;
                    signal.attack_request = None;
                    signal.weapon_visual = None;
                    signal.last_weapon_attack = None;
                    signal.combo_until = None;
                    signal.last_weapon_press = None;
                    signal.thrust = None;
                    signal.swing_force = None;
                }
                Ok(())
            }
            CombatInput::Block => {
                self.buffered_punch = None;
                self.begin(self.player, true, world, time)
            }
            CombatInput::Punch => {
                if self.has_weapon() {
                    return Ok(());
                }
                if !alive(world, self.player) {
                    self.buffered_punch = None;
                    return Ok(());
                }
                if !self.fighters[&self.player].accepts(false, time) {
                    self.buffered_punch =
                        Some(time + f64::from(self.settings.input_buffer_seconds));
                    return Ok(());
                }
                self.buffered_punch = None;
                self.begin(self.player, false, world, time)
            }
        }
    }
    fn begin(
        &mut self,
        actor: u64,
        block: bool,
        world: &mut PluginWorld<Event>,
        time: f64,
    ) -> Result<(), Error> {
        let fighter = self.fighters.get_mut(&actor).ok_or(Error::InvalidInput)?;
        if !fighter.accepts(block, time) || !alive(world, actor) {
            return Ok(());
        }
        let clip = if block { fighter.block } else { fighter.punch };
        let authored_duration = f64::from(
            fighter.model.clips()[clip].duration()
                - if block {
                    0.
                } else {
                    self.settings.punch_start_seconds
                },
        ) / f64::from(self.settings.speed);
        let duration = if block {
            authored_duration.min(f64::from(self.settings.block_seconds))
        } else {
            authored_duration
        };
        fighter.until = time + duration;
        fighter.impact_at = time + f64::from(self.settings.impact_seconds);
        fighter.strike_end = fighter.impact_at + f64::from(self.settings.strike_seconds);
        fighter.ready = if block {
            fighter.until + 0.15
        } else {
            fighter.strike_end + f64::from(self.settings.cooldown_seconds)
        };
        fighter.blocking = block;
        fighter
            .signal
            .lock()
            .map_err(|_| Error::InvalidWorld)?
            .visual = Some(Visual {
            clip,
            start: time,
            duration,
            speed: self.settings.speed,
            offset: if block {
                0.
            } else {
                self.settings.punch_start_seconds
            },
        });
        if !block {
            self.sequence = self.sequence.wrapping_add(1);
            let strike = Strike {
                sequence: self.sequence,
                attacker: actor,
                at: time + f64::from(self.settings.impact_seconds),
                end: fighter.strike_end,
            };
            fighter
                .signal
                .lock()
                .map_err(|_| Error::InvalidWorld)?
                .strike = Some(strike);
            self.pending.push(strike);
        }
        Ok(())
    }
    pub(crate) fn update(
        &mut self,
        world: &mut PluginWorld<Event>,
        squad: &[BattleDiagnostic],
        battle: &mut crate::battle::Battle,
    ) -> Result<(), Error> {
        let time = world.animation_time();
        if let Some(expires) = self.buffered_punch {
            if time > expires || !alive(world, self.player) {
                self.buffered_punch = None;
            } else if self.fighters[&self.player].accepts(false, time) {
                self.input(CombatInput::Punch, world)?;
            }
        }
        for npc in squad {
            if matches!(npc.phase, BattlePhase::Idle | BattlePhase::Preparing)
                || !alive(world, npc.actor)
            {
                continue;
            }
            if let Some(threat) = self.pending.iter().find(|s| {
                s.attacker == self.player
                    && time < s.at
                    && distance(world, self.player, npc.actor) < self.settings.reach
            }) {
                // One deterministic roll per attack, independent of simulation frequency.
                let roll = threat
                    .sequence
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(npc.actor.wrapping_mul(1442695040888963407));
                if time >= threat.at - f64::from(self.settings.impact_seconds) + 0.12
                    && npc.age < 0.25
                    && matches!(npc.source, Some(crate::ObservationSource::Direct { .. }))
                    && (roll >> 32) as f64 / f64::from(u32::MAX)
                        < f64::from(self.settings.guard_chance)
                {
                    self.begin(npc.actor, true, world, time)?;
                }
                continue;
            }
            if in_attack_range(world, npc.actor, self.player, self.settings.reach) {
                self.begin(npc.actor, false, world, time)?;
            }
        }
        let mut remaining = Vec::new();
        for strike in std::mem::take(&mut self.pending) {
            let contact = {
                let mut signal = self.fighters[&strike.attacker]
                    .signal
                    .lock()
                    .map_err(|_| Error::InvalidWorld)?;
                if signal.contact.is_some_and(|c| c.0 == strike.sequence) {
                    signal.contact.take()
                } else {
                    None
                }
            };
            let Some((sequence, contact, delta)) = contact.filter(|c| c.0 == strike.sequence)
            else {
                if time <= strike.end + 0.25 {
                    remaining.push(strike);
                }
                continue;
            };
            debug_assert_eq!(sequence, strike.sequence);
            if !alive(world, strike.attacker) {
                continue;
            }
            let target = contact.item;
            if !self.fighters.contains_key(&target)
                || !alive(world, target)
                || (strike.attacker != self.player && target != self.player)
            {
                continue;
            }
            let blocked = self
                .fighters
                .get(&target)
                .is_some_and(|f| f.blocking && time < f.until);
            let damage = if blocked {
                (self.settings.damage / 5).max(1)
            } else {
                self.settings.damage
            };
            let item = world.item(target).ok_or(Error::InvalidWorld)?;
            let health = item.durability.as_ref().ok_or(Error::InvalidWorld)?;
            let fraction = health.current().saturating_sub(damage) as f32 / health.maximum() as f32;
            let reset = target == self.player
                && self.settings.reset_player_health
                && damage >= health.current();
            let amount = if reset {
                health.current().saturating_sub(1)
            } else {
                damage
            };
            let length = delta.dot(delta).sqrt().max(0.001);
            let impulse =
                delta.scaled(self.settings.impulse / length * if blocked { 0.25 } else { 1. });
            let point = contact.point;
            world.apply(WorldCommand::Damage { target, amount });
            if reset {
                world.restore_durability(target, u32::MAX);
                self.resets += 1;
            }
            let fighter = self.fighters.get_mut(&target).ok_or(Error::InvalidWorld)?;
            let mut signal = fighter.signal.lock().map_err(|_| Error::InvalidWorld)?;
            signal.weakness = 1. - fraction;
            if signal.impulses.len() < 16 {
                signal.impulses.push((impulse, point));
            }
            self.last_hit = Some((target, damage, blocked));
            battle.notice_hit(target, strike.attacker, world)?;
        }
        self.pending = remaining;
        Ok(())
    }
    pub(crate) fn apply_weapon_impact(&mut self, world: &mut PluginWorld<Event>) -> Result<(), Error> {
        let impact = self.fighters[&self.player].signal.lock().map_err(|_| Error::InvalidWorld)?.weapon_impulse.take();
        if let Some((target, impulse, point)) = impact {
            world.apply(io_world::WorldCommand::ApplyImpulse { target, impulse, point });
        }
        Ok(())
    }
}
fn alive(world: &dyn WorldView, id: u64) -> bool {
    world
        .item(id)
        .and_then(|i| i.durability.as_ref())
        .is_some_and(|h| h.current() > 0)
}
fn distance(world: &dyn WorldView, a: u64, b: u64) -> f32 {
    match (world.item(a), world.item(b)) {
        (Some(a), Some(b)) => {
            let d = a.transform.anchor - b.transform.anchor;
            d.dot(d).sqrt()
        }
        _ => f32::INFINITY,
    }
}
fn in_attack_range(world: &dyn WorldView, a: u64, b: u64, reach: f32) -> bool {
    if distance(world, a, b) > reach {
        return false;
    }
    let (Some(a), Some(b)) = (world.item(a), world.item(b)) else {
        return false;
    };
    let chest = Vec3::new(0., 0., 1.2);
    io_world::sight_segment_clear(
        world,
        a.transform.anchor + chest,
        b.transform.anchor + chest,
    )
    .unwrap_or(false)
}
struct CombatPose {
    armed: bool,
    weapon_idle: Option<usize>,
    base: ClipPoseStage,
    model: Arc<Model>,
    scratch: PoseWorkspace,
    signal: Arc<Mutex<Signal>>,
    overlay: PoseBuffer,
    mask: Vec<usize>,
    blend_in: f32,
    blend_out: f32,
    previous: PoseBuffer,
    from: PoseBuffer,
    active_start: Option<f64>,
    weapon_marker: Option<f64>,
    weapon_blend_start: f64,
    sampled: bool,
    torso: usize,
    aim_root: usize,
    globals: Vec<[f32; 16]>,
    reference_pose: PoseBuffer,
    predicted: PoseBuffer,
    hand: usize,
}
impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for CombatPose {
    type Output = PoseFrame<'b>;
    type Error = PoseError;
    fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
        {
            let mut signal = self.signal.lock().map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?;
            if signal.combo_until.is_some_and(|end| input.time >= end) {
                signal.combo_until = None;
                signal.attack_held = false;
                signal.attack_request = None;
                signal.weapon_visual = None;
                signal.swing_force = None;
            }
            if signal.thrust.is_some_and(|(_, end)| input.time >= end) {
                signal.thrust = None;
                signal.attack_held = false;
            }
        }
        let visual = self
            .signal
            .lock()
            .map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?
            .visual;
        self.base.run(AnimationInput {
            world: input.world,
            item: input.item,
            time: input.time,
            seconds: input.seconds,
            output: &mut *input.output,
        })?;
        if let Some(idle) = self.weapon_idle {
            let weapon_visual = self
                .signal
                .lock()
                .map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?
                .weapon_visual;
            let marker = weapon_visual.map_or(-1., |v| v.start);
            if self.active_start != Some(marker) {
                self.from.locals_mut().copy_from_slice(if self.sampled {
                    self.previous.locals()
                } else {
                    input.output.locals()
                });
                self.active_start = Some(marker);
            }
            // Track transition age separately: the attack start is a world timestamp,
            // while entering idle needs its own timestamp on every interruption.
            if self.weapon_marker != Some(marker) {
                self.weapon_marker = Some(marker);
                self.weapon_blend_start = input.time;
            }
            let sample = match weapon_visual {
                Some(v) => PoseSample {
                    clip: v.clip,
                    time: weapon_clip_progress(((input.time - v.start) / v.duration) as f32)
                        * self.model.clips()[v.clip].duration(),
                    looping: false,
                    root_motion: RootMotion::InPlaceFixedHeight,
                },
                None => PoseSample {
                    clip: idle,
                    time: input.time as f32,
                    looping: true,
                    root_motion: RootMotion::InPlaceFixedHeight,
                },
            };
            let overlay = self.model.sample_local_pose(
                Some(sample),
                None,
                &mut self.scratch,
                &mut self.overlay,
                input.time,
            )?;
            let blend = ((input.time - self.weapon_blend_start) / 0.06).clamp(0., 1.) as f32;
            for &node in &self.mask {
                input.output.locals_mut()[node].rotation = self.from.locals()[node]
                    .rotation
                    .interpolate(overlay.locals()[node].rotation, blend);
            }
        } else if let Some(v) = visual.filter(|v| input.time < v.start + v.duration) {
            if self.active_start != Some(v.start) {
                self.from.locals_mut().copy_from_slice(if self.sampled {
                    self.previous.locals()
                } else {
                    input.output.locals()
                });
                self.active_start = Some(v.start);
            }
            let current = PoseSample {
                clip: v.clip,
                time: v.offset + ((input.time - v.start).max(0.) * f64::from(v.speed)) as f32,
                looping: false,
                root_motion: RootMotion::InPlaceFixedHeight,
            };
            let blend_in = ((input.time - v.start) / f64::from(self.blend_in)).clamp(0., 1.) as f32;
            let weight = ((v.start + v.duration - input.time) / f64::from(self.blend_out))
                .clamp(0., 1.) as f32;
            let overlay = self.model.sample_local_pose(
                Some(current),
                None,
                &mut self.scratch,
                &mut self.overlay,
                input.time,
            )?;
            // A cached torso subtree mask leaves hips/legs/root entirely with locomotion.
            // Transfer only rotation: attack clips cannot pull the body off its support.
            for &node in &self.mask {
                let base = &mut input.output.locals_mut()[node];
                base.rotation = base.rotation.interpolate(
                    self.from.locals()[node]
                        .rotation
                        .interpolate(overlay.locals()[node].rotation, blend_in),
                    weight,
                );
            }
        }
        // Cache before physical recoil, so interrupts don't feed impulses back into animation.
        self.previous
            .locals_mut()
            .copy_from_slice(input.output.locals());
        self.sampled = true;
        let aim = self
            .signal
            .lock()
            .map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?
            .aim;
        if let Some(aim) = aim.filter(|_| !self.armed) {
            let skeleton = input.output.skeleton().clone();
            skeleton.resolve(input.output.finish(input.time)?, &mut self.globals)?;
            if let Some(parent) = skeleton.nodes()[self.torso].parent {
                let m = self.globals[parent];
                let component = |i: usize| {
                    let v = Vec3::new(m[i], m[i + 1], m[i + 2]);
                    v.z * aim.twist / v.dot(v).sqrt().max(1e-6)
                };
                let torso = &mut input.output.locals_mut()[self.torso];
                torso.rotation = torso
                    .rotation
                    .integrate(Vec3::new(component(0), component(4), component(8)), 1.)
                    .map_err(|_| PoseError::InvalidTransform)?;
            }
            // Calibrate the authored strike against this locomotion pose's hips,
            // rather than the source clip's root orientation or translations.
            self.predicted
                .locals_mut()
                .copy_from_slice(input.output.locals());
            for &node in &self.mask {
                if node != self.torso {
                    self.predicted.locals_mut()[node].rotation =
                        self.reference_pose.locals()[node].rotation;
                }
            }
            skeleton.resolve(self.predicted.finish(input.time)?, &mut self.globals)?;
            let position = |node: usize| {
                Vec3::new(
                    self.globals[node][12],
                    self.globals[node][13],
                    self.globals[node][14],
                )
            };
            let reach = position(self.hand) - position(self.aim_root);
            skeleton.resolve(input.output.finish(input.time)?, &mut self.globals)?;
            if let Some(parent) = skeleton.nodes()[self.aim_root].parent {
                let m = self.globals[parent];
                let length = reach.dot(reach).sqrt().max(1e-6);
                let from = reach.scaled(1. / length);
                let pitch = aim.pitch;
                let to = Vec3::new(
                    aim.twist.sin() * pitch.cos(),
                    -aim.twist.cos() * pitch.cos(),
                    pitch.sin(),
                );
                let cross = Vec3::new(
                    from.y * to.z - from.z * to.y,
                    from.z * to.x - from.x * to.z,
                    from.x * to.y - from.y * to.x,
                );
                let sin = cross.dot(cross).sqrt();
                let axis = cross.scaled(sin.atan2(from.dot(to)) / sin.max(1e-6));
                let component = |offset: usize| {
                    let basis = Vec3::new(m[offset], m[offset + 1], m[offset + 2]);
                    axis.dot(basis) / basis.dot(basis).sqrt().max(1e-6)
                };
                let pose = &mut input.output.locals_mut()[self.aim_root];
                pose.rotation = pose
                    .rotation
                    .integrate(Vec3::new(component(0), component(4), component(8)), 1.)
                    .map_err(|_| PoseError::InvalidTransform)?;
                let pivot = self.globals[self.aim_root];
                let target = Vec3::new(pivot[12], pivot[13], pivot[14]) + to.scaled(length);
                let item = input.world.item(input.item).ok_or(PoseError::UnknownItem)?;
                let local = Vec3::new(
                    target.x * item.transform.size.x,
                    target.y * item.transform.size.y,
                    target.z * item.transform.size.z,
                );
                let target = item.transform.anchor + item.transform.rotation.rotate(local);
                let mut signal = self
                    .signal
                    .lock()
                    .map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?;
                let previous = match signal.aim_anchor {
                    Some(a) if input.time > a.time => a.current,
                    Some(a) if input.time == a.time => a.previous,
                    _ => local,
                };
                signal.aim_anchor = Some(AimAnchor {
                    time: input.time,
                    previous,
                    current: local,
                });
                signal.aim_point = Some(target);
            }
        } else if !self.armed {
            let mut signal = self
                .signal
                .lock()
                .map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?;
            signal.aim_point = None;
            signal.aim_anchor = None;
        }
        input.output.finish(input.time)
    }
}
struct ReactionPose {
    weapon: Option<weapon::WeaponPose>,
    weapon_length: Option<f32>,
    animation: PhysicalAnimation<CombatPose>,
    part: PartHandle,
    signal: Arc<Mutex<Signal>>,
    hand_node: usize,
    globals: Vec<[f32; 16]>,
    previous_hand: Option<HandSample>,
    hand_radius: f32,
    contacted: Option<u64>,
}
impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for ReactionPose {
    type Output = PoseFrame<'b>;
    type Error = PoseError;
    fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
        let mut signal = self
            .signal
            .lock()
            .map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?;
        let health = input
            .world
            .item(input.item)
            .and_then(|i| i.durability.as_ref())
            .ok_or(PoseError::UnknownItem)?;
        let weakness =
            (1. - health.current() as f32 / health.maximum() as f32).max(signal.weakness);
        self.animation
            .parts
            .set_drive(
                self.part,
                AngularDrive {
                    stiffness: 8. - 6. * weakness,
                    damping: 1.5,
                    max_angle: 0.65 + 0.65 * weakness,
                    ..Default::default()
                },
            )
            .map_err(|e| PoseError::Sampling(e.to_string()))?;
        if self
            .animation
            .parts
            .frame(self.part)
            .map_err(|e| PoseError::Sampling(e.to_string()))?
            .is_some()
        {
            for (impulse, point) in signal.impulses.drain(..) {
                self.animation
                    .parts
                    .apply_impulse(self.part, impulse, point)
                    .map_err(|e| PoseError::Sampling(e.to_string()))?;
            }
        }
        signal.weakness = (signal.weakness - input.seconds * 0.5).max(0.);
        drop(signal);
        let world = input.world;
        let actor = input.item;
        let item = world.item(actor).ok_or(PoseError::UnknownItem)?;
        self.animation.run(AnimationInput {
            world: input.world,
            item: input.item,
            time: input.time,
            seconds: input.seconds,
            output: &mut *input.output,
        })?;
        if let Some(weapon) = &mut self.weapon {
            let mut signal = self
                .signal
                .lock()
                .map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?;
            let attack = signal.attack_request.take();
            let thrust = signal.thrust.map(|(start, end)| {
                let p = ((input.time - start) / (end - start)).clamp(0., 1.) as f32;
                if p < 0.35 { p / 0.35 } else if p < 0.6 { 1. } else { (1. - p) / 0.4 }
            }).unwrap_or(0.);
            let old_contacts = weapon.contact_count();
            let target = weapon.pose(
                input.output,
                input.time,
                input.seconds,
                signal.aim,
                signal.attack_held,
                attack,
                thrust,
                input.world,
                input.item,
            )?;
            if weapon.contact_count() != old_contacts {
                if let (Some((hit, travel)), Some((start, duration, moving))) =
                    (weapon.take_contact(), signal.swing_force.take()) {
                    let length = travel.dot(travel).sqrt();
                    let power = swing_impulse(((input.time - start) / duration) as f32, moving);
                    if length > 1e-6 && power > 0. {
                        signal.weapon_impulse = Some((hit.item, travel.scaled(power / length), hit.point));
                    }
                }
                signal.weapon_visual = None;
                signal.combo_until = None;
                signal.last_weapon_attack = None;
                if signal.thrust.take().is_some() { signal.attack_held = false; }
            }
            let item = input.world.item(input.item).ok_or(PoseError::UnknownItem)?;
            let local = Vec3::new(
                target.x * item.transform.size.x,
                target.y * item.transform.size.y,
                target.z * item.transform.size.z,
            );
            let previous = match signal.aim_anchor {
                Some(a) if input.time == a.time => a.previous,
                Some(a) => a.current,
                None => local,
            };
            signal.aim_anchor = Some(AimAnchor {
                time: input.time,
                previous,
                current: local,
            });
            signal.aim_point = Some(item.transform.anchor + item.transform.rotation.rotate(local));
        }
        let frame = input.output.finish(input.time)?;
        let skeleton = self.animation.parts.rig().skeleton();
        skeleton.resolve(frame, &mut self.globals)?;
        let m = self.globals[self.hand_node];
        let point = item.transform.anchor
            + item.transform.rotation.rotate(Vec3::new(
                m[12] * item.transform.size.x,
                m[13] * item.transform.size.y,
                m[14] * item.transform.size.z,
            ));
        let mut signal = self
            .signal
            .lock()
            .map_err(|_| PoseError::Sampling("combat signal poisoned".into()))?;
        let current = HandSample {
            time: frame.time(),
            point,
        };
        if let Some(length) = self.weapon_length {
            if self.previous_hand.is_none_or(|h| frame.time() > h.time) {
                let axis = if self.weapon.as_ref().is_some_and(|w| w.is_animated()) {
                    Vec3::new(m[0], m[1], m[2])
                } else {
                    Vec3::new(m[4], m[5], m[6])
                };
                let axis = axis.scaled(length / axis.dot(axis).sqrt().max(1e-6));
                let tip = item.transform.anchor
                    + item.transform.rotation.rotate(Vec3::new(
                        (m[12] + axis.x) * item.transform.size.x,
                        (m[13] + axis.y) * item.transform.size.y,
                        (m[14] + axis.z) * item.transform.size.z,
                    ));
                if signal.attack_held {
                    if signal.blade_trace.len() == 24 {
                        signal.blade_trace.pop_front();
                    }
                    signal.blade_trace.push_back((point, tip));
                } else {
                    signal.blade_trace.clear();
                }
            }
        }
        // Query the same world snapshot used to produce this pose, then publish the
        // contact for next tick's gameplay policy. No delayed cast against a newer world.
        if let (Some(previous), Some(strike)) = (self.previous_hand, signal.strike) {
            if self.contacted != Some(strike.sequence)
                && current.time > previous.time
                && current.time >= strike.at
                && previous.time <= strike.end
            {
                let delta = current.point - previous.point;
                let sample = |time: f64| {
                    previous.point
                        + delta.scaled(
                            ((time - previous.time) / (current.time - previous.time)).clamp(0., 1.)
                                as f32,
                        )
                };
                if let Some(contact) = io_world::cast_padded_segment(
                    world,
                    actor,
                    sample(strike.at.max(previous.time)),
                    sample(strike.end.min(current.time)),
                    self.hand_radius,
                )
                .map_err(PoseError::Sampling)?
                {
                    self.contacted = Some(strike.sequence);
                    let shoulder = item.transform.anchor + Vec3::new(0., 0., 1.35);
                    if io_world::sight_segment_clear(world, shoulder, contact.point)
                        .unwrap_or(false)
                    {
                        signal.contact = Some((strike.sequence, contact, delta));
                    }
                }
            }
        }
        signal.hand = Some(current);
        self.previous_hand = Some(current);
        Ok(frame)
    }
}
