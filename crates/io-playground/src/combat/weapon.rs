//! Supplied one-handed weapon policy. Outputs ordinary skeleton-local poses.
use crate::combat_camera::CombatAim;
use glam::{Mat4, Quat, Vec2, Vec3 as V};
use io_types::{
    pose::{PoseBuffer, PoseError, Skeleton},
    Rotation, Vec3,
};
use io_world::{Transform, WorldView};
use serde::Deserialize;

// X Bot's hand bone starts at the wrist; its fingers begin about 9 cm
// along hand-local +Z. Put the handle in the middle of the palm.
pub(super) const PALM_OFFSET: V = V::new(0., 0., 0.05);

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WeaponSettings {
    pub item: String,
    pub length: f32,
    pub idle_clip: Option<String>,
    pub left_clip: Option<String>,
    pub right_clip: Option<String>,
    pub swing_speed: f32,
    pub max_speed: f32,
    pub max_acceleration: f32,
    pub stiffness: f32,
    pub damping: f32,
}
impl Default for WeaponSettings {
    fn default() -> Self {
        Self {
            item: String::new(),
            length: 0.9,
            idle_clip: None,
            left_clip: None,
            right_clip: None,
            swing_speed: 1.,
            max_speed: 3.5,
            max_acceleration: 18.,
            stiffness: 45.,
            damping: 12.,
        }
    }
}
impl WeaponSettings {
    pub fn validate(&self) -> Result<(), String> {
        let clips = [&self.idle_clip, &self.left_clip, &self.right_clip];
        let clip_count = clips.iter().filter(|c| c.is_some()).count();
        if self.item.is_empty()
            || self.item.len() > 64
            || !(clip_count == 0 || clip_count == 3)
            || clips
                .iter()
                .filter_map(|c| c.as_ref())
                .any(|c| c.is_empty() || c.len() > 128)
            || [
                (self.swing_speed, 0.1, 4.),
                (self.length, 0.1, 2.),
                (self.max_speed, 0.1, 24.),
                (self.max_acceleration, 0.1, 400.),
                (self.stiffness, 0.1, 1200.),
                (self.damping, 0.1, 80.),
            ]
            .iter()
            .any(|&(v, lo, hi)| !v.is_finite() || v < lo || v > hi)
        {
            return Err("invalid weapon handling profile".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
struct Tracking {
    angles: glam::Vec2,
    velocity: glam::Vec2,
}
impl Tracking {
    fn advance(&mut self, goal: glam::Vec2, seconds: f32, settings: &WeaponSettings) {
        let steps = (seconds / (1. / 240.)).ceil().max(1.) as usize;
        let dt = seconds / steps as f32;
        for _ in 0..steps {
            let acceleration = ((goal - self.angles) * settings.stiffness
                - self.velocity * settings.damping)
                .clamp_length_max(settings.max_acceleration);
            self.velocity =
                (self.velocity + acceleration * dt).clamp_length_max(settings.max_speed);
            self.angles += self.velocity * dt;
        }
    }
}

// A compact procedural reference; each attack starts at the current pose,
// moves into the selected side's windup, then follows through across the body.
const GUARD_HAND: Vec2 = Vec2::new(-0.25, 0.35);
const GUARD_BLADE: Vec2 = Vec2::new(-0.15, 1.0);

#[derive(Clone, Copy, Debug)]
pub(super) struct AttackIntent {
    pub horizontal: f32,
    pub distance: f32,
    pub moving: bool,
}
impl AttackIntent {
    pub(super) fn duration(self) -> f32 {
        // The displayed reticle's distance controls speed in both variants.
        let strength = self.distance.clamp(0., 1.);
        if self.moving {
            0.63 - 0.245 * strength
        } else {
            0.336 - 0.14 * strength
        }
    }
    fn side(self) -> f32 {
        if self.horizontal < 0. {
            -1.
        } else {
            1.
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Swing {
    side: f32,
    duration: f32,
    elapsed: f32,
    arc_scale: f32,
    from_hand: Vec2,
    from_blade: Vec2,
}
struct Motion {
    hand: Tracking,
    blade: Tracking,
    hand_goal: Vec2,
    blade_goal: Vec2,
    held: bool,
    swing: Option<Swing>,
    contacts: u64,
    blocked: bool,
    contact: Option<(io_world::CastContact, Vec3)>,
}
impl Default for Motion {
    fn default() -> Self {
        Self {
            hand: Tracking {
                angles: GUARD_HAND,
                ..Default::default()
            },
            blade: Tracking {
                angles: GUARD_BLADE,
                ..Default::default()
            },
            hand_goal: GUARD_HAND,
            blade_goal: GUARD_BLADE,
            held: false,
            swing: None,
            contacts: 0,
            blocked: false,
            contact: None,
        }
    }
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
impl Motion {
    fn input(&mut self, held: bool, attack: Option<AttackIntent>, aim: Vec2) {
        if held && (!self.held || attack.is_some()) {
            self.blocked = false;
            let attack = attack.unwrap_or(AttackIntent {
                horizontal: aim.x,
                distance: (aim.length() / 1.2).min(1.),
                moving: false,
            });
            self.swing = Some(Swing {
                side: attack.side(),
                duration: attack.duration(),
                elapsed: 0.,
                arc_scale: if attack.moving { 1.2 } else { 1. },
                from_hand: self.hand.angles,
                from_blade: self.blade.angles,
            });
        } else if !held {
            self.blocked = false;
            self.swing = None;
        }
        self.held = held;
    }
    fn advance(
        &mut self,
        aim: Vec2,
        dt: f32,
        settings: &WeaponSettings,
        reference: Option<(Vec2, Vec2)>,
    ) {
        if let Some((hand, blade)) = reference {
            if !self.blocked || !self.held {
                let nearest = |current: f32, goal: f32| {
                    current
                        + (goal - current + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                        - std::f32::consts::PI
                };
                self.hand_goal = Vec2::new(nearest(self.hand.angles.x, hand.x), hand.y);
                self.blade_goal = Vec2::new(nearest(self.blade.angles.x, blade.x), blade.y);
            }
        } else if let Some(swing) = &mut self.swing {
            swing.elapsed = (swing.elapsed + dt).min(swing.duration);
            let phase = swing.elapsed / swing.duration;
            let side = swing.side;
            let wind_hand = Vec2::new(-0.72 * side * swing.arc_scale, 0.35);
            let wind_blade = Vec2::new(-1.05 * side * swing.arc_scale, 0.55);
            let end_hand = Vec2::new(0.72 * side * swing.arc_scale, 0.05);
            let end_blade = Vec2::new(1.05 * side * swing.arc_scale, -0.15);
            if phase < 0.18 {
                let u = smooth(phase / 0.18);
                self.hand_goal = swing.from_hand.lerp(wind_hand, u);
                self.blade_goal = swing.from_blade.lerp(wind_blade, u);
            } else {
                let u = smooth((phase - 0.18) / 0.82);
                self.hand_goal = wind_hand.lerp(end_hand, u);
                self.blade_goal = wind_blade.lerp(end_blade, u);
            }
        } else if !self.held {
            let steering = aim.clamp(Vec2::new(-1.2, -0.6), Vec2::new(1.2, 0.6)) * 0.12;
            self.hand_goal = GUARD_HAND + steering;
            self.blade_goal = GUARD_BLADE + steering;
        }
        self.hand.advance(self.hand_goal, dt, settings);
        self.blade.advance(self.blade_goal, dt, settings);
    }
    fn advance_constrained(
        &mut self,
        aim: Vec2,
        dt: f32,
        settings: &WeaponSettings,
        world: &dyn WorldView,
        actor: u64,
        reference: Option<(Vec2, Vec2)>,
        segment: &impl Fn(Vec2, Vec2) -> [Vec3; 2],
    ) -> Result<(), PoseError> {
        let hand = self.hand.angles;
        let blade = self.blade.angles;
        let from = segment(hand, blade);
        self.advance(aim, dt, settings, reference);
        let next_hand = self.hand.angles;
        let next_blade = self.blade.angles;
        if let Some(contact) = obstruction(world, actor, from, segment(next_hand, next_blade))? {
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..10 {
                let mid = (lo + hi) * 0.5;
                if obstructed(
                    world,
                    actor,
                    from,
                    segment(hand.lerp(next_hand, mid), blade.lerp(next_blade, mid)),
                )? {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            self.hand.angles = hand.lerp(next_hand, lo);
            self.blade.angles = blade.lerp(next_blade, lo);
            self.impact();
            self.contact = Some(contact);
        }
        Ok(())
    }
    fn impact(&mut self) {
        self.hand.velocity *= -0.15;
        self.blade.velocity *= -0.15;
        self.hand_goal = self.hand.angles;
        self.blade_goal = self.blade.angles;
        self.swing = None;
        self.blocked = true;
        self.contacts += 1;
    }
}

fn world_point(transform: &Transform, p: V) -> Vec3 {
    transform.anchor
        + transform.rotation.rotate(Vec3::new(
            p.x * transform.size.x,
            p.y * transform.size.y,
            p.z * transform.size.z,
        ))
}

// Sweep stations along the entire blade, not just its tip. Padding overlaps
// between stations; 240 Hz motion steps bound the curved-path approximation.
fn obstructed(
    world: &dyn WorldView,
    actor: u64,
    from: [Vec3; 2],
    to: [Vec3; 2],
) -> Result<bool, PoseError> {
    Ok(obstruction(world, actor, from, to)?.is_some())
}
fn obstruction(
    world: &dyn WorldView,
    actor: u64,
    from: [Vec3; 2],
    to: [Vec3; 2],
) -> Result<Option<(io_world::CastContact, Vec3)>, PoseError> {
    let length = (to[1] - to[0]).dot(to[1] - to[0]).sqrt();
    let stations = (length / 0.04).ceil().max(1.) as usize;
    for i in 0..=stations {
        let u = i as f32 / stations as f32;
        let a = from[0] + (from[1] - from[0]).scaled(u);
        let b = to[0] + (to[1] - to[0]).scaled(u);
        if let Some(hit) = io_world::cast_padded_segment(world, actor, a, b, 0.035)
            .map_err(PoseError::Sampling)? {
            return Ok(Some((hit, b - a)));
        }
    }
    Ok(io_world::cast_padded_segment(world, actor, to[0], to[1], 0.035)
        .map_err(PoseError::Sampling)?
        .map(|hit| (hit, to[1] - from[1])))
}

pub(super) struct WeaponPose {
    settings: WeaponSettings,
    upper: usize,
    lower: usize,
    hand: usize,
    motion: Motion,
    previous_segment: Option<[Vec3; 2]>,
    time: Option<f64>,
    authored_clear: bool,
    globals: Vec<[f32; 16]>,
}
impl WeaponPose {
    pub fn new(
        settings: WeaponSettings,
        skeleton: &Skeleton,
        upper: &str,
        hand: &str,
    ) -> Result<Self, String> {
        settings.validate()?;
        let upper = skeleton.node(upper).ok_or("weapon upper arm missing")?;
        let hand = skeleton.node(hand).ok_or("weapon hand missing")?;
        let lower = skeleton.nodes()[hand]
            .parent
            .ok_or("weapon elbow missing")?;
        if skeleton.nodes()[lower].parent != Some(upper) {
            return Err("weapon needs an upper-arm/elbow/hand chain".into());
        }
        Ok(Self {
            settings,
            upper,
            lower,
            hand,
            motion: Motion::default(),
            previous_segment: None,
            time: None,
            authored_clear: false,
            globals: Vec::new(),
        })
    }
    pub fn is_animated(&self) -> bool {
        self.settings.idle_clip.is_some()
    }
    pub fn contact_count(&self) -> u64 {
        self.motion.contacts
    }
    pub fn take_contact(&mut self) -> Option<(io_world::CastContact, Vec3)> {
        self.motion.contact.take()
    }
    pub fn pose(
        &mut self,
        output: &mut PoseBuffer,
        time: f64,
        seconds: f32,
        aim: Option<CombatAim>,
        held: bool,
        attack: Option<AttackIntent>,
        thrust: f32,
        world: &dyn WorldView,
        actor: u64,
    ) -> Result<Vec3, PoseError> {
        let intent = aim.map_or(glam::Vec2::ZERO, |a| glam::Vec2::new(a.twist, a.pitch));
        let skeleton = output.skeleton().clone();
        skeleton.resolve(output.finish(time)?, &mut self.globals)?;
        let shoulder = position(&self.globals[self.upper]);
        let elbow = position(&self.globals[self.lower]);
        let hand = position(&self.globals[self.hand]);
        let a = shoulder.distance(elbow);
        let b = elbow.distance(hand);
        if a < 1e-5 || b < 1e-5 {
            return Err(PoseError::InvalidSkeleton);
        }
        let animated = self.settings.idle_clip.is_some();
        let reference_rotation = global_rotation(&self.globals[self.hand]);
        let reference = if animated {
            let hand_angles = angles_for((hand - shoulder).normalize_or_zero());
            let blade_angles = angles_for(reference_rotation * V::X);
            let blend_angle = |from: f32, to: f32| from + ((to - from + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI) * thrust;
            Some((
                Vec2::new(blend_angle(hand_angles.x, intent.x), hand_angles.y + (intent.y - hand_angles.y) * thrust),
                Vec2::new(blend_angle(blade_angles.x, intent.x), blade_angles.y + (intent.y - blade_angles.y) * thrust),
            ))
        } else {
            None
        };
        let mut distance = if animated {
            shoulder.distance(hand)
        } else {
            (a + b) * 0.85
        }
        .max((a - b).abs() + 1e-4)
        .min(a + b - 1e-4);
        distance += (a + b - 1e-4 - distance) * thrust;
        let transform = &world.item(actor).ok_or(PoseError::UnknownItem)?.transform;
        let to_local = |point: Vec3| {
            let p = transform.rotation.inverse_rotate(point - transform.anchor);
            V::new(
                p.x / transform.size.x,
                p.y / transform.size.y,
                p.z / transform.size.z,
            )
        };
        let grip_offset = |blade: Vec2| {
            if animated {
                let correction = Quat::from_rotation_arc(
                    (reference_rotation * V::X).normalize(), direction(blade));
                correction * reference_rotation * PALM_OFFSET
            } else { V::ZERO }
        };
        let make_segment = |hand: Vec2, blade: Vec2, reach: f32| {
            let grip = shoulder + direction(hand) * reach + grip_offset(blade);
            [
                world_point(transform, grip),
                world_point(transform, grip + direction(blade) * self.settings.length),
            ]
        };
        // Follow the authored pose exactly until the blade meets scenery.
        if let Some((hand_angles, blade_angles)) = reference.filter(|_| thrust <= 0.) {
            if self.time == Some(time) && self.authored_clear {
                let intended = shoulder + direction(intent) * distance;
                return Ok(Vec3::new(intended.x, intended.y, intended.z));
            }
            if self.time.is_none_or(|last| time > last) && (!self.motion.blocked || !held) {
                let authored = make_segment(hand_angles, blade_angles, distance);
                let from = self.previous_segment.unwrap_or(authored);
                if !obstructed(world, actor, from, authored)? {
                    self.motion.input(held, attack, intent);
                    self.motion.hand = Tracking {
                        angles: hand_angles,
                        velocity: Vec2::ZERO,
                    };
                    self.motion.blade = Tracking {
                        angles: blade_angles,
                        velocity: Vec2::ZERO,
                    };
                    self.previous_segment = Some(authored);
                    self.time = Some(time);
                    self.authored_clear = true;
                    let intended = shoulder + direction(intent) * distance;
                    return Ok(Vec3::new(intended.x, intended.y, intended.z));
                }
            }
        }
        self.authored_clear = false;
        // A moving shoulder can carry an otherwise constrained blade into scenery.
        // Preserve the last clear world pose when that body motion hits something,
        // as far as the arm's reachable length permits.
        if self.time.is_some_and(|last| time > last) {
            if let Some(previous) = self.previous_segment {
                let proposed =
                    make_segment(self.motion.hand.angles, self.motion.blade.angles, distance);
                if let Some(contact) = obstruction(world, actor, previous, proposed)? {
                    let grip = to_local(previous[0]);
                    let tip = to_local(previous[1]);
                    let offset = grip - shoulder - grip_offset(self.motion.blade.angles);
                    if offset.length_squared() > 1e-8 && (tip - grip).length_squared() > 1e-8 {
                        distance = offset.length().clamp((a - b).abs() + 1e-4, a + b - 1e-4);
                        self.motion.hand.angles = angles_for(offset.normalize());
                        self.motion.blade.angles = angles_for((tip - grip).normalize());
                        self.motion.impact();
                        self.motion.contact = Some(contact);
                    }
                }
            }
        }
        let segment = |hand, blade| make_segment(hand, blade, distance);
        if self.time.is_none_or(|last| time > last) {
            self.motion.input(held, attack, intent);
            let seconds = seconds.clamp(0., 0.1);
            let steps = (seconds / (1. / 240.)).ceil().max(1.) as usize;
            let dt = seconds / steps as f32;
            for _ in 0..steps {
                self.motion.advance_constrained(
                    intent,
                    dt,
                    &self.settings,
                    world,
                    actor,
                    reference,
                    &segment,
                )?;
            }
            self.previous_segment =
                Some(segment(self.motion.hand.angles, self.motion.blade.angles));
            self.time = Some(time);
        }
        let dir = direction(self.motion.hand.angles);
        let target = shoulder + dir * distance;
        let along = (a * a - b * b + distance * distance) / (2. * distance);
        let height = (a * a - along * along).max(0.).sqrt();
        // A stable downward elbow pole prevents flips as aim crosses the centerline.
        let pole = (-V::Z - dir * (-V::Z).dot(dir)).normalize_or_zero();
        let desired_elbow = shoulder + dir * along + pole * height;
        rotate_towards(
            output,
            &self.globals,
            self.upper,
            elbow - shoulder,
            desired_elbow - shoulder,
        )?;
        skeleton.resolve(output.finish(time)?, &mut self.globals)?;
        let elbow = position(&self.globals[self.lower]);
        let hand = position(&self.globals[self.hand]);
        rotate_towards(
            output,
            &self.globals,
            self.lower,
            hand - elbow,
            target - elbow,
        )?;
        skeleton.resolve(output.finish(time)?, &mut self.globals)?;
        let parent = global_rotation(&self.globals[self.lower]);
        // Placeholder mesh extends along hand-local +Y; the wrist keeps its grip rigid.
        let rotation = if animated {
            let correction = Quat::from_rotation_arc(
                (reference_rotation * V::X).normalize(),
                direction(self.motion.blade.angles),
            );
            parent.inverse() * correction * reference_rotation
        } else {
            parent.inverse() * Quat::from_rotation_arc(V::Y, direction(self.motion.blade.angles))
        };
        output.locals_mut()[self.hand].rotation =
            Rotation::from_xyzw(rotation.to_array()).map_err(|_| PoseError::InvalidTransform)?;
        let intended = shoulder + direction(intent) * distance;
        Ok(Vec3::new(intended.x, intended.y, intended.z))
    }
}
fn direction(angles: glam::Vec2) -> V {
    V::new(
        angles.x.sin() * angles.y.cos(),
        -angles.x.cos() * angles.y.cos(),
        angles.y.sin(),
    )
}
fn angles_for(dir: V) -> Vec2 {
    Vec2::new(dir.x.atan2(-dir.y), dir.z.clamp(-1., 1.).asin())
}
fn position(matrix: &[f32; 16]) -> V {
    V::new(matrix[12], matrix[13], matrix[14])
}
fn global_rotation(matrix: &[f32; 16]) -> Quat {
    Mat4::from_cols_array(matrix)
        .to_scale_rotation_translation()
        .1
}
fn rotate_towards(
    output: &mut PoseBuffer,
    globals: &[[f32; 16]],
    node: usize,
    from: V,
    to: V,
) -> Result<(), PoseError> {
    let delta = Quat::from_rotation_arc(from.normalize(), to.normalize());
    let parent = output.skeleton().nodes()[node]
        .parent
        .map_or(Quat::IDENTITY, |p| global_rotation(&globals[p]));
    let local = Quat::from_array(output.locals()[node].rotation.xyzw());
    output.locals_mut()[node].rotation = Rotation::from_xyzw(
        (parent.inverse() * delta * parent * local)
            .normalize()
            .to_array(),
    )
    .map_err(|_| PoseError::InvalidTransform)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile() -> WeaponSettings {
        WeaponSettings {
            item: "sword".into(),
            max_speed: 14.,
            max_acceleration: 140.,
            stiffness: 500.,
            damping: 32.,
            ..Default::default()
        }
    }
    fn intent(horizontal: f32, distance: f32, moving: bool) -> AttackIntent {
        AttackIntent {
            horizontal,
            distance,
            moving,
        }
    }
    #[test]
    fn selected_direction_has_matching_windup_and_followthrough() {
        for side in [-1., 1.] {
            let mut m = Motion::default();
            m.input(true, Some(intent(side, 0.5, false)), Vec2::ZERO);
            let duration = m.swing.unwrap().duration;
            for _ in 0..100 {
                m.advance(Vec2::ZERO, duration * 0.18 / 100., &profile(), None);
            }
            assert!(
                m.blade_goal.x * side < -0.9,
                "windup must start on the selected side"
            );
            for _ in 0..100 {
                m.advance(Vec2::ZERO, duration * 0.82 / 100., &profile(), None);
            }
            assert!(m.blade_goal.x * side > 0.9, "cut travels across the body");
        }
    }
    #[test]
    fn distance_sets_speed_and_moving_selects_longer_attack() {
        let center = intent(-0.1, 0., false).duration();
        let far = intent(-0.8, 1., false).duration();
        let moving_center = intent(-0.1, 0., true).duration();
        let moving_far = intent(-0.8, 1., true).duration();
        assert!(far < center && moving_far < moving_center);
        assert!(moving_far > far && moving_center > center);
        let mut still = Motion::default();
        let mut walking = Motion::default();
        still.input(true, Some(intent(1., 1., false)), Vec2::ZERO);
        walking.input(true, Some(intent(1., 1., true)), Vec2::ZERO);
        let still_duration = still.swing.unwrap().duration;
        let walking_duration = walking.swing.unwrap().duration;
        still.advance(Vec2::ZERO, still_duration, &profile(), None);
        walking.advance(Vec2::ZERO, walking_duration, &profile(), None);
        assert!(walking.blade_goal.x > still.blade_goal.x + 0.15);
    }
    #[test]
    fn release_and_next_press_begin_from_current_motion() {
        let mut m = Motion::default();
        m.input(true, Some(intent(1., 1., false)), Vec2::ZERO);
        for _ in 0..70 {
            m.advance(Vec2::ZERO, 1. / 240., &profile(), None);
        }
        let before = m.blade;
        m.input(false, None, Vec2::ZERO);
        m.input(true, Some(intent(-1., 1., false)), Vec2::ZERO);
        let swing = m.swing.unwrap();
        assert_eq!(swing.from_blade, before.angles);
        assert_eq!(m.blade.velocity, before.velocity);
        assert!(swing.side < 0.);
    }
    #[test]
    fn holding_does_not_retrigger_and_release_returns_to_guard() {
        let mut m = Motion::default();
        m.input(true, Some(intent(1., 1., false)), Vec2::ZERO);
        for _ in 0..240 {
            m.advance(Vec2::ZERO, 1. / 240., &profile(), None);
        }
        let done = m.swing.unwrap();
        assert_eq!(done.elapsed, done.duration);
        m.input(true, None, Vec2::ZERO);
        assert_eq!(m.swing.unwrap().side, 1.);
        m.input(false, None, Vec2::ZERO);
        for _ in 0..240 {
            m.advance(Vec2::ZERO, 1. / 240., &profile(), None);
        }
        assert!(m.blade.angles.distance(GUARD_BLADE) < 0.01);
    }
    #[test]
    fn blade_sweep_catches_thin_obstacle_between_clear_endpoints() {
        use io_world::{Collider, ColliderShape, Item, Space, World};
        let world = World::new(
            Space::new(Vec3::new(10., 10., 10.)),
            vec![Item {
                id: 2,
                physics_body: Some(io_world::PhysicsBody::new(io_world::BodyKind::Static)),
                transform: Transform::new(Vec3::new(0., 0.5, 1.), Vec3::new(1., 1., 1.), 0.)
                    .unwrap(),
                collider: Some(Collider::new(ColliderShape::Box {
                    half_extents: Vec3::new(0.01, 0.02, 0.1),
                })),
                ..Default::default()
            }],
        );
        let from = [Vec3::new(-0.3, 0., 1.), Vec3::new(-0.3, 1., 1.)];
        let to = [Vec3::new(0.3, 0., 1.), Vec3::new(0.3, 1., 1.)];
        assert!(!obstructed(&world, 1, from, from).unwrap());
        assert!(!obstructed(&world, 1, to, to).unwrap());
        assert!(obstructed(&world, 1, from, to).unwrap());
    }
    #[test]
    fn contact_interrupts_swing_without_pushing_through() {
        use io_world::{Collider, ColliderShape, Item, Space, World};
        let world = World::new(
            Space::new(Vec3::new(10., 10., 10.)),
            vec![Item {
                id: 2,
                physics_body: Some(io_world::PhysicsBody::new(io_world::BodyKind::Static)),
                transform: Transform::new(Vec3::new(0.45, -0.65, 1.2), Vec3::new(1., 1., 1.), 0.)
                    .unwrap(),
                collider: Some(Collider::new(ColliderShape::Box {
                    half_extents: Vec3::new(0.1, 0.1, 0.8),
                })),
                ..Default::default()
            }],
        );
        let segment = |hand, blade| {
            let grip = V::new(0., 0., 1.3) + direction(hand) * 0.55;
            [Vec3::new(grip.x, grip.y, grip.z), {
                let tip = grip + direction(blade) * 0.9;
                Vec3::new(tip.x, tip.y, tip.z)
            }]
        };
        for hz in [30, 60, 144] {
            let mut m = Motion::default();
            m.input(true, Some(intent(1., 0.7, false)), Vec2::ZERO);
            let steps = (240_f32 / hz as f32).ceil() as usize;
            let dt = 1. / (hz * steps) as f32;
            for _ in 0..hz * steps {
                m.advance_constrained(Vec2::ZERO, dt, &profile(), &world, 1, None, &segment)
                    .unwrap();
                let blade = segment(m.hand.angles, m.blade.angles);
                assert!(
                    !obstructed(&world, 1, blade, blade).unwrap(),
                    "penetration at {hz} Hz"
                );
            }
            assert!(m.contacts > 0 && m.swing.is_none());
        }
    }
    #[test]
    fn responsive_sword_completes_full_diagonal_without_long_settling_tail() {
        let settings = WeaponSettings {
            item: "sword".into(),
            max_speed: 18.,
            max_acceleration: 300.,
            stiffness: 900.,
            damping: 50.,
            ..Default::default()
        };
        settings.validate().unwrap();
        for hz in [30, 60, 144] {
            let start = glam::Vec2::new(-1.2, 0.6);
            let goal = -start;
            let mut tracking = Tracking {
                angles: start,
                ..Default::default()
            };
            let mut reached = None;
            for tick in 1..=hz {
                tracking.advance(goal, 1. / hz as f32, &settings);
                if tracking.angles.distance(goal) <= start.distance(goal) * 0.05 {
                    reached.get_or_insert(tick as f32 / hz as f32);
                }
                if tick as f32 / hz as f32 >= 0.35 {
                    assert!(
                        tracking.angles.distance(goal) < 0.04,
                        "must settle without oscillation"
                    );
                }
            }
            let time = reached.unwrap();
            eprintln!("sword diagonal 95% at {hz} Hz: {time:.3}s");
            assert!(time <= 0.30);
        }
    }
    #[test]
    fn handling_limits_speed_and_acceleration_independently_of_input() {
        let settings = WeaponSettings::default();
        let mut tracking = Tracking::default();
        let mut velocity = tracking.velocity;
        for _ in 0..240 {
            tracking.advance(glam::Vec2::new(1., 0.5), 1. / 240., &settings);
            assert!(tracking.velocity.length() <= settings.max_speed + 1e-5);
            assert!(
                (tracking.velocity - velocity).length() <= settings.max_acceleration / 240. + 1e-5
            );
            velocity = tracking.velocity;
        }
        assert!(tracking.angles.distance(glam::Vec2::new(1., 0.5)) < 0.1);
    }
}
