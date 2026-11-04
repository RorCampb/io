//! Renderer-independent, Z-up skeleton-local poses. No clip/controller semantics.
use crate::{Rotation, Vec3};
use glam::{Mat4, Quat};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PoseError {
    InvalidSkeleton,
    InvalidTransform,
    WrongSkeleton,
    WrongNodeCount,
    InvalidTime,
    UnknownItem,
    UnknownAnimator,
    AlreadyBound,
    StaleBinding,
    AnimatorInUse,
    Exhausted,
    Sampling(String),
}
impl std::fmt::Display for PoseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for PoseError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SkeletonId(u64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalPose {
    pub translation: Vec3,
    pub rotation: Rotation,
    pub scale: Vec3,
}
impl Default for LocalPose {
    fn default() -> Self {
        Self {
            translation: Vec3::default(),
            rotation: Rotation::default(),
            scale: Vec3::new(1., 1., 1.),
        }
    }
}
impl LocalPose {
    pub fn validate(&self) -> Result<(), PoseError> {
        if !self.translation.finite()
            || !self.scale.finite()
            || [self.scale.x, self.scale.y, self.scale.z].contains(&0.)
        {
            return Err(PoseError::InvalidTransform);
        }
        Ok(())
    }
    pub fn matrix(self) -> [f32; 16] {
        Mat4::from_scale_rotation_translation(
            glam::Vec3::new(self.scale.x, self.scale.y, self.scale.z),
            Quat::from_array(self.rotation.xyzw()),
            glam::Vec3::new(self.translation.x, self.translation.y, self.translation.z),
        )
        .to_cols_array()
    }
    pub fn interpolate(self, next: Self, alpha: f32) -> Self {
        Self {
            translation: self.translation.scaled(1. - alpha) + next.translation.scaled(alpha),
            rotation: self.rotation.interpolate(next.rotation, alpha),
            scale: self.scale.scaled(1. - alpha) + next.scale.scaled(alpha),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonNode {
    pub name: Option<String>,
    pub parent: Option<usize>,
    pub rest: LocalPose,
}
#[derive(Debug, PartialEq)]
pub struct Skeleton {
    id: SkeletonId,
    nodes: Vec<SkeletonNode>,
    order: Vec<usize>,
}
impl Skeleton {
    pub fn new(nodes: Vec<SkeletonNode>) -> Result<Arc<Self>, PoseError> {
        if nodes.is_empty() || nodes.len() > 65536 {
            return Err(PoseError::InvalidSkeleton);
        }
        let mut children = vec![Vec::new(); nodes.len()];
        let mut pending = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            node.rest.validate()?;
            match node.parent {
                Some(parent) if parent < nodes.len() && parent != i => children[parent].push(i),
                None => pending.push(i),
                _ => return Err(PoseError::InvalidSkeleton),
            }
        }
        let mut order = Vec::with_capacity(nodes.len());
        while let Some(i) = pending.pop() {
            order.push(i);
            pending.extend(&children[i]);
        }
        if order.len() != nodes.len() {
            return Err(PoseError::InvalidSkeleton);
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map_err(|_| PoseError::Exhausted)?;
        Ok(Arc::new(Self {
            id: SkeletonId(id),
            nodes,
            order,
        }))
    }
    pub fn id(&self) -> SkeletonId {
        self.id
    }
    pub fn nodes(&self) -> &[SkeletonNode] {
        &self.nodes
    }
    pub fn node(&self, name: &str) -> Option<usize> {
        let mut matches = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.name.as_deref() == Some(name));
        let index = matches.next()?.0;
        matches.next().is_none().then_some(index)
    }
    pub fn resolve(
        &self,
        pose: PoseFrame<'_>,
        globals: &mut Vec<[f32; 16]>,
    ) -> Result<(), PoseError> {
        if pose.skeleton != self.id {
            return Err(PoseError::WrongSkeleton);
        }
        globals.resize(self.nodes.len(), Mat4::IDENTITY.to_cols_array());
        for &i in &self.order {
            let local = Mat4::from_cols_array(&pose.locals[i].matrix());
            let global = self.nodes[i]
                .parent
                .map_or(local, |p| Mat4::from_cols_array(&globals[p]) * local);
            if !global.is_finite() {
                return Err(PoseError::InvalidTransform);
            }
            globals[i] = global.to_cols_array();
        }
        Ok(())
    }
}

/// Caller-owned sampling/procedural scratch, reused across evaluations.
#[derive(Clone, Debug)]
pub struct PoseBuffer {
    skeleton: Arc<Skeleton>,
    locals: Vec<LocalPose>,
}
impl PoseBuffer {
    pub fn new(skeleton: Arc<Skeleton>) -> Self {
        let locals = skeleton.nodes.iter().map(|n| n.rest).collect();
        Self { skeleton, locals }
    }
    pub fn skeleton(&self) -> &Arc<Skeleton> {
        &self.skeleton
    }
    pub fn locals(&self) -> &[LocalPose] {
        &self.locals
    }
    pub fn locals_mut(&mut self) -> &mut [LocalPose] {
        &mut self.locals
    }
    pub fn reset_rest(&mut self) {
        for (pose, node) in self.locals.iter_mut().zip(&self.skeleton.nodes) {
            *pose = node.rest;
        }
    }
    pub fn finish(&self, time: f64) -> Result<PoseFrame<'_>, PoseError> {
        PoseFrame::checked(self.skeleton.id, &self.skeleton, self.locals(), time)
    }
}

#[derive(Clone, Copy)]
pub struct PoseFrame<'a> {
    skeleton: SkeletonId,
    locals: &'a [LocalPose],
    time: f64,
}
impl<'a> PoseFrame<'a> {
    pub fn checked(
        skeleton: SkeletonId,
        definition: &Skeleton,
        locals: &'a [LocalPose],
        time: f64,
    ) -> Result<Self, PoseError> {
        if skeleton != definition.id {
            return Err(PoseError::WrongSkeleton);
        }
        if locals.len() != definition.nodes.len() {
            return Err(PoseError::WrongNodeCount);
        }
        if !time.is_finite() || time < 0. {
            return Err(PoseError::InvalidTime);
        }
        for local in locals {
            local.validate()?;
        }
        Ok(Self {
            skeleton,
            locals,
            time,
        })
    }
    pub fn skeleton(&self) -> SkeletonId {
        self.skeleton
    }
    pub fn locals(&self) -> &'a [LocalPose] {
        self.locals
    }
    pub fn time(&self) -> f64 {
        self.time
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hierarchy_rejects_cycles_and_evaluates_parent_after_index_reordering() {
        let node = |parent| SkeletonNode {
            name: None,
            parent,
            rest: LocalPose::default(),
        };
        assert_eq!(
            Skeleton::new(vec![node(Some(1)), node(Some(0))]).unwrap_err(),
            PoseError::InvalidSkeleton
        );
        assert_eq!(
            Skeleton::new(vec![node(Some(99))]).unwrap_err(),
            PoseError::InvalidSkeleton
        );
        let skeleton = Skeleton::new(vec![
            node(Some(1)),
            SkeletonNode {
                name: Some("root".into()),
                rest: LocalPose {
                    translation: Vec3::new(3., 4., 5.),
                    ..Default::default()
                },
                parent: None,
            },
        ])
        .unwrap();
        let buffer = PoseBuffer::new(skeleton.clone());
        let mut globals = Vec::new();
        skeleton
            .resolve(buffer.finish(0.).unwrap(), &mut globals)
            .unwrap();
        assert_eq!(&globals[0][12..15], &[3., 4., 5.]);
    }
    #[test]
    fn pose_frames_validate_time_shape_and_local_values_without_owning_another_buffer() {
        let skeleton = Skeleton::new(vec![SkeletonNode {
            name: None,
            parent: None,
            rest: LocalPose::default(),
        }])
        .unwrap();
        let mut buffer = PoseBuffer::new(skeleton.clone());
        let pointer = buffer.locals().as_ptr();
        assert!(matches!(
            buffer.finish(f64::NAN),
            Err(PoseError::InvalidTime)
        ));
        assert!(matches!(
            PoseFrame::checked(skeleton.id(), &skeleton, &[], 0.),
            Err(PoseError::WrongNodeCount)
        ));
        buffer.locals_mut()[0].scale.z = 0.;
        assert!(matches!(
            buffer.finish(0.),
            Err(PoseError::InvalidTransform)
        ));
        buffer.reset_rest();
        assert_eq!(buffer.finish(0.).unwrap().locals().as_ptr(), pointer);
        buffer.locals_mut()[0].translation.x = f32::INFINITY;
        assert!(matches!(
            buffer.finish(0.),
            Err(PoseError::InvalidTransform)
        ));
    }
}
