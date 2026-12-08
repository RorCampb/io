//! Animation-anchored rotational bodies. Not free rigid bodies or a contact solver.
//! Pivots follow the supplied pose; inertia, impulses, drives and angle limits govern rotation.
use super::{bounded, inverse_shape_inertia, Collider};
use crate::Item;
use glam::{Mat3, Mat4, Quat, Vec3 as GVec3};
use io_types::{
    pose::{LocalPose, PoseBuffer, PoseError, PoseFrame, Skeleton},
    stage::Stage,
    Rotation, Vec3,
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

const MAX_PARTS: usize = 256;
const MAX_IMPACTS: usize = 32;
const STEP_SECONDS: f32 = 1. / 480.;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartError {
    Pose(PoseError),
    InvalidDefinition,
    WrongItem,
    ForeignPart,
    InvalidImpulse,
    Full,
    InvalidTime,
    NonRigidTransform,
    NumericRange,
    Exhausted,
}
impl From<PoseError> for PartError {
    fn from(error: PoseError) -> Self {
        Self::Pose(error)
    }
}
impl std::fmt::Display for PartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for PartError {}

/// Torque/radian and torque/(radian/second), in physical metres/kg/seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AngularDrive {
    pub stiffness: f32,
    pub damping: f32,
    pub max_torque: f32,
    /// Spherical angular limit relative to the animated orientation, in radians.
    pub max_angle: f32,
    pub max_speed: f32,
}
impl Default for AngularDrive {
    fn default() -> Self {
        Self {
            stiffness: 18.,
            damping: 2.5,
            max_torque: 40.,
            max_angle: 0.6,
            max_speed: 12.,
        }
    }
}
impl AngularDrive {
    fn validate(self) -> bool {
        [
            (self.stiffness, 0., 1e4),
            (self.damping, 0., 1e3),
            (self.max_torque, 0., 1e5),
            (self.max_angle, 0.001, std::f32::consts::PI),
            (self.max_speed, 0.01, 100.),
        ]
        .iter()
        .all(|&(v, min, max)| v.is_finite() && (min..=max).contains(&v))
    }
}

#[derive(Clone, Debug)]
pub struct PartDefinition {
    pub node: usize,
    pub mass: f32,
    /// Shape/COM are physical metres in bone axes, not scaled mesh coordinates.
    /// Used for inertia only: this milestone does not register contact colliders.
    pub collider: Collider,
    pub drive: AngularDrive,
}

#[derive(Debug)]
pub struct PartRig {
    skeleton: Arc<Skeleton>,
    definitions: Vec<PartDefinition>,
    inverse_inertias: Vec<Mat3>,
}
impl PartRig {
    pub fn new(
        skeleton: Arc<Skeleton>,
        definitions: Vec<PartDefinition>,
    ) -> Result<Arc<Self>, PartError> {
        if definitions.is_empty() || definitions.len() > MAX_PARTS {
            return Err(PartError::InvalidDefinition);
        }
        let mut nodes = std::collections::BTreeSet::new();
        let mut inverse_inertias = Vec::with_capacity(definitions.len());
        for part in &definitions {
            if skeleton
                .nodes()
                .get(part.node)
                .is_none_or(|n| n.parent.is_none())
                || !nodes.insert(part.node)
                || !part.mass.is_finite()
                || !(0.01..=1e4).contains(&part.mass)
                || !part.drive.validate()
                || part.collider.validate().is_err()
            {
                return Err(PartError::InvalidDefinition);
            }
            let inverse = gv(inverse_shape_inertia(part.collider.shape, 1. / part.mass));
            let center_inertia = Mat3::from_diagonal(inverse.recip());
            let r = gv(part.collider.offset);
            // Parallel-axis theorem moves the shape's inertia from its COM to the bone pivot.
            let rr = Mat3::from_cols(r * r.x, r * r.y, r * r.z);
            let inertia = center_inertia + (Mat3::IDENTITY * r.length_squared() - rr) * part.mass;
            let inverse = inertia.inverse();
            if !inverse.is_finite() || inertia.determinant() <= 0. {
                return Err(PartError::InvalidDefinition);
            }
            inverse_inertias.push(inverse);
        }
        Ok(Arc::new(Self {
            skeleton,
            definitions,
            inverse_inertias,
        }))
    }
    pub fn skeleton(&self) -> &Arc<Skeleton> {
        &self.skeleton
    }
    pub fn definitions(&self) -> &[PartDefinition] {
        &self.definitions
    }
}

/// A logical Item/rig-instance binding; reconstructing a binding invalidates old handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartHandle {
    binding: u64,
    index: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PartState {
    /// Offset and angular velocity expressed in animated bone axes.
    pub offset: Rotation,
    pub angular_velocity: Vec3,
}
#[derive(Clone, Copy, Debug)]
pub struct PartFrame {
    pub pivot: Vec3,
    pub rotation: Rotation,
    pub center: Vec3,
}
#[derive(Clone, Copy, Debug)]
struct Impact {
    index: usize,
    impulse: Vec3,
    point: Vec3,
}

/// Plugin-owned state for N physical parts belonging to ONE existing Item.
/// Clone copies working state, never the shared rig. No parts become world Items.
#[derive(Clone, Debug)]
pub struct PhysicalParts {
    item: u64,
    binding: u64,
    rig: Arc<PartRig>,
    current: Vec<PartState>,
    pending: Vec<PartState>,
    drives: Vec<(usize, AngularDrive)>,
    impacts: Vec<Impact>,
    locals: Vec<LocalPose>,
    globals: Vec<[f32; 16]>,
    frames: Vec<PartFrame>,
    pending_frames: Vec<PartFrame>,
    time: Option<f64>,
}
pub struct PartStep<'target, 'output> {
    pub item: &'target Item,
    pub target: PoseFrame<'target>,
    pub seconds: f32,
    pub output: &'output mut PoseBuffer,
}
impl PhysicalParts {
    pub fn bind(item: u64, rig: Arc<PartRig>) -> Result<Self, PartError> {
        if item == 0 {
            return Err(PartError::WrongItem);
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let binding = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map_err(|_| PartError::Exhausted)?;
        let count = rig.definitions.len();
        Ok(Self {
            item,
            binding,
            current: vec![PartState::default(); count],
            pending: vec![PartState::default(); count],
            drives: Vec::new(),
            impacts: Vec::with_capacity(MAX_IMPACTS),
            locals: rig.skeleton.nodes().iter().map(|n| n.rest).collect(),
            globals: vec![[0.; 16]; rig.skeleton.nodes().len()],
            frames: vec![
                PartFrame {
                    pivot: Vec3::default(),
                    center: Vec3::default(),
                    rotation: Rotation::default()
                };
                count
            ],
            pending_frames: vec![
                PartFrame {
                    pivot: Vec3::default(),
                    center: Vec3::default(),
                    rotation: Rotation::default()
                };
                count
            ],
            rig,
            time: None,
        })
    }
    pub fn item(&self) -> u64 {
        self.item
    }
    pub fn rig(&self) -> &Arc<PartRig> {
        &self.rig
    }
    pub fn time(&self) -> Option<f64> {
        self.time
    }
    pub fn states(&self) -> &[PartState] {
        &self.current
    }
    pub fn pending_impacts(&self) -> usize {
        self.impacts.len()
    }
    pub fn part(&self, node: usize) -> Option<PartHandle> {
        self.rig
            .definitions
            .iter()
            .position(|p| p.node == node)
            .map(|index| PartHandle {
                binding: self.binding,
                index,
            })
    }
    fn index(&self, handle: PartHandle) -> Result<usize, PartError> {
        if handle.binding != self.binding || handle.index >= self.current.len() {
            return Err(PartError::ForeignPart);
        }
        Ok(handle.index)
    }
    pub fn frame(&self, handle: PartHandle) -> Result<Option<PartFrame>, PartError> {
        let index = self.index(handle)?;
        Ok(self.time.map(|_| self.frames[index]))
    }
    pub fn apply_impulse(
        &mut self,
        part: PartHandle,
        impulse: Vec3,
        world_point: Vec3,
    ) -> Result<(), PartError> {
        let index = self.index(part)?;
        if !bounded(impulse, 1e4) || !bounded(world_point, 1e6) {
            return Err(PartError::InvalidImpulse);
        }
        if self.impacts.len() == MAX_IMPACTS {
            return Err(PartError::Full);
        }
        self.impacts.push(Impact {
            index,
            impulse,
            point: world_point,
        });
        Ok(())
    }
    /// Explicit bounded drive override; game semantics such as parry/recovery remain outside physics.
    pub fn set_drive(&mut self, part: PartHandle, drive: AngularDrive) -> Result<(), PartError> {
        let index = self.index(part)?;
        if !drive.validate() {
            return Err(PartError::InvalidDefinition);
        }
        match self.drives.iter_mut().find(|(i, _)| *i == index) {
            Some((_, value)) => *value = drive,
            None => self.drives.push((index, drive)),
        }
        Ok(())
    }
    pub fn restore_drive(&mut self, part: PartHandle) -> Result<(), PartError> {
        let index = self.index(part)?;
        self.drives.retain(|(i, _)| *i != index);
        Ok(())
    }
    fn drive(&self, index: usize) -> AngularDrive {
        self.drives
            .iter()
            .find(|(i, _)| *i == index)
            .map_or(self.rig.definitions[index].drive, |(_, drive)| *drive)
    }
    /// Use after teleport/seek; does not create new bindings or retain pending impacts.
    pub fn reset(&mut self) {
        self.current.fill(PartState::default());
        self.pending.fill(PartState::default());
        self.impacts.clear();
        self.time = None;
    }
    fn compose(&mut self, target: PoseFrame<'_>, states: &[PartState]) -> Result<(), PartError> {
        self.locals.copy_from_slice(target.locals());
        for (part, state) in self.rig.definitions.iter().zip(states) {
            self.locals[part.node].rotation =
                rotation(quat(target.locals()[part.node].rotation) * quat(state.offset))?;
        }
        let frame = PoseFrame::checked(
            self.rig.skeleton.id(),
            &self.rig.skeleton,
            &self.locals,
            target.time(),
        )?;
        self.rig.skeleton.resolve(frame, &mut self.globals)?;
        Ok(())
    }
}
impl<'t, 'o> Stage<PartStep<'t, 'o>> for PhysicalParts {
    type Output = PoseFrame<'o>;
    type Error = PartError;
    fn run(&mut self, input: PartStep<'t, 'o>) -> Result<Self::Output, Self::Error> {
        if input.item.id != self.item {
            return Err(PartError::WrongItem);
        }
        if input.target.skeleton() != self.rig.skeleton.id()
            || input.output.skeleton().id() != self.rig.skeleton.id()
        {
            return Err(PoseError::WrongSkeleton.into());
        }
        let dt = input.seconds;
        if !dt.is_finite()
            || !(0. ..=super::MAX_PHYSICS_STEP_SECONDS).contains(&dt)
            || input.target.time() + 1e-5 < f64::from(dt)
            || self
                .time
                .is_some_and(|last| (input.target.time() - last - f64::from(dt)).abs() > 1e-5)
        {
            return Err(PartError::InvalidTime);
        }
        input
            .item
            .transform
            .validate()
            .map_err(|_| PartError::NonRigidTransform)?;
        let root = Mat4::from_cols_array(
            &input
                .item
                .transform
                .matrix(input.item.transform.anchor, input.item.transform.rotation),
        );
        self.pending.copy_from_slice(&self.current);
        // Move scratch out, not the bodies/definitions, to split exclusive field borrows.
        let mut pending = std::mem::take(&mut self.pending);
        let result = (|| {
            self.compose(input.target, &pending)?;
            for part in &self.rig.definitions {
                rigid_frame(root * Mat4::from_cols_array(&self.globals[part.node]))?;
            }
            if dt > 0. {
                for impact in &self.impacts {
                    let index = impact.index;
                    let part = &self.rig.definitions[index];
                    let actual =
                        rigid_frame(root * Mat4::from_cols_array(&self.globals[part.node]))?;
                    let impulse = actual
                        .rotation
                        .inverse_rotate((impact.point - actual.pivot).cross(impact.impulse));
                    let q = quat(pending[index].offset);
                    // Inertia is in body axes; state velocity is in animated bone axes.
                    let delta = q * (self.rig.inverse_inertias[index] * gv(impulse));
                    pending[index].angular_velocity = limit(
                        pending[index].angular_velocity + vv(delta),
                        self.drive(index).max_speed,
                    );
                }
                let steps = (dt / STEP_SECONDS).ceil().max(1.) as u32;
                let h = dt / steps as f32;
                for _ in 0..steps {
                    for (index, state) in pending.iter_mut().enumerate() {
                        if *state == PartState::default() {
                            continue;
                        }
                        let drive = self.drive(index);
                        let error = state.offset.angular_velocity_to(Rotation::default(), 1.);
                        let q = quat(state.offset);
                        let inertia = Mat3::from_quat(q)
                            * self.rig.inverse_inertias[index]
                            * Mat3::from_quat(q).transpose();
                        // Implicit spring/damper update avoids an explicit damping instability
                        // for small/light parts. Torque and speed remain independently bounded.
                        let velocity = gv(state.angular_velocity);
                        let system = Mat3::IDENTITY
                            + inertia * (h * drive.damping + h * h * drive.stiffness);
                        let next = system.inverse()
                            * (velocity + inertia * gv(error) * (h * drive.stiffness));
                        let torque = limit(
                            vv(inertia.inverse() * ((next - velocity) / h)),
                            drive.max_torque,
                        );
                        state.angular_velocity = limit(
                            state.angular_velocity + vv(inertia * gv(torque)).scaled(h),
                            drive.max_speed,
                        );
                        state.offset = state
                            .offset
                            .integrate(state.angular_velocity, h)
                            .map_err(|_| PartError::NumericRange)?;
                        let axis = Rotation::default().angular_velocity_to(state.offset, 1.);
                        let angle = axis.dot(axis).sqrt();
                        if angle > drive.max_angle {
                            state.offset = rotation(Quat::from_scaled_axis(
                                gv(axis).normalize() * drive.max_angle,
                            ))?;
                            let normal = axis.scaled(1. / angle);
                            state.angular_velocity = state.angular_velocity
                                - normal.scaled(state.angular_velocity.dot(normal).max(0.));
                        }
                        if !state.angular_velocity.finite() {
                            return Err(PartError::NumericRange);
                        }
                    }
                }
            }
            self.compose(input.target, &pending)?;
            for (frame, part) in self.pending_frames.iter_mut().zip(&self.rig.definitions) {
                *frame = rigid_frame(root * Mat4::from_cols_array(&self.globals[part.node]))?;
                frame.center = frame.pivot + frame.rotation.rotate(part.collider.offset);
            }
            input.output.locals_mut().copy_from_slice(&self.locals);
            input.output.finish(input.target.time())?;
            Ok(())
        })();
        if result.is_ok() {
            std::mem::swap(&mut self.current, &mut pending);
            std::mem::swap(&mut self.frames, &mut self.pending_frames);
            self.time = Some(input.target.time());
            if dt > 0. {
                self.impacts.clear();
            }
        }
        self.pending = pending;
        result?;
        input.output.finish(input.target.time()).map_err(Into::into)
    }
}
fn rigid_frame(matrix: Mat4) -> Result<PartFrame, PartError> {
    let (scale, q, p) = matrix.to_scale_rotation_translation();
    if !matrix.is_finite()
        || !p.is_finite()
        || !bounded(vv(p), 1e6)
        || !q.is_finite()
        || scale.min_element() <= 0.
        || scale.max_element() - scale.min_element() > scale.max_element() * 1e-4
        || !Mat4::from_scale_rotation_translation(scale, q, p).abs_diff_eq(matrix, 1e-4)
    {
        return Err(PartError::NonRigidTransform);
    }
    Ok(PartFrame {
        pivot: vv(p),
        center: vv(p),
        rotation: rotation(q)?,
    })
}
fn gv(v: Vec3) -> GVec3 {
    GVec3::new(v.x, v.y, v.z)
}
fn vv(v: GVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}
fn quat(q: Rotation) -> Quat {
    Quat::from_array(q.xyzw())
}
fn rotation(q: Quat) -> Result<Rotation, PartError> {
    Rotation::from_xyzw(q.to_array()).map_err(|_| PartError::NumericRange)
}
fn limit(v: Vec3, maximum: f32) -> Vec3 {
    vv(gv(v).clamp_length_max(maximum))
}

#[cfg(test)]
mod tests;
