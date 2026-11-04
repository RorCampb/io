use super::{conversion, Mat4, Model, Node, PoseSample};
use io_types::{
    pose::{LocalPose, PoseBuffer, PoseError, PoseFrame, Skeleton, SkeletonNode},
    Rotation,
};
use std::sync::Arc;

/// Reusable sampling scratch. Names/hierarchy remain owned by the model, not copied per tick.
pub struct PoseWorkspace {
    pub(super) globals: Vec<Mat4>,
    pub(super) locals: Vec<Node>,
    outgoing: Vec<Node>,
    initial: Vec<Node>,
    initial_globals: Vec<Mat4>,
    roots: Vec<usize>,
    joints: Vec<usize>,
    transforms: Vec<[f32; 16]>,
}

impl Model {
    /// Complete node hierarchy (including non-bone parents), in engine Z-up local coordinates.
    pub fn skeleton(&self) -> Result<Arc<Skeleton>, PoseError> {
        self.skeleton
            .get_or_init(|| {
                if self.joints.is_empty() {
                    return Err(PoseError::InvalidSkeleton);
                }
                let c = glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
                let nodes = self
                    .nodes
                    .iter()
                    .map(|n| {
                        Ok(SkeletonNode {
                            name: n.name.clone(),
                            parent: n.parent,
                            rest: LocalPose {
                                translation: super::position(
                                    conversion().transform_vector3(n.translation),
                                ),
                                rotation: Rotation::from_xyzw(
                                    (c * n.rotation * c.conjugate()).to_array(),
                                )
                                .map_err(|_| PoseError::InvalidTransform)?,
                                scale: io_types::Vec3::new(n.scale.x, n.scale.z, n.scale.y),
                            },
                        })
                    })
                    .collect::<Result<Vec<_>, PoseError>>()?;
                Skeleton::new(nodes)
            })
            .clone()
    }

    /// Built-in clip sampling writes the same public local-pose contract as custom producers.
    pub fn sample_local_pose<'a>(
        &self,
        current: Option<PoseSample>,
        from: Option<(PoseSample, f32)>,
        scratch: &mut PoseWorkspace,
        output: &'a mut PoseBuffer,
        time: f64,
    ) -> Result<PoseFrame<'a>, PoseError> {
        if output.skeleton().id() != self.skeleton()?.id() {
            return Err(PoseError::WrongSkeleton);
        }
        self.validate_sampling(current, from, scratch)
            .map_err(PoseError::Sampling)?;
        self.sample_local_trs(current, from, scratch);
        let c = glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        for (out, node) in output.locals_mut().iter_mut().zip(&scratch.locals) {
            *out = LocalPose {
                translation: super::position(conversion().transform_vector3(node.translation)),
                rotation: Rotation::from_xyzw((c * node.rotation * c.conjugate()).to_array())
                    .map_err(|_| PoseError::InvalidTransform)?,
                scale: io_types::Vec3::new(node.scale.x, node.scale.z, node.scale.y),
            };
        }
        output.finish(time)
    }

    /// Resolve any producer's pose to skinning matrices; no clip or controller selection here.
    pub fn skin_pose(
        &self,
        pose: PoseFrame<'_>,
        globals: &mut Vec<[f32; 16]>,
        palette: &mut Vec<[f32; 16]>,
    ) -> Result<(), PoseError> {
        self.skeleton()?.resolve(pose, globals)?;
        palette.clear();
        for joint in &self.joints {
            // Vertices of skinned imports retain glTF coordinates; poses are Z-up.
            let matrix =
                Mat4::from_cols_array(&globals[joint.node]) * conversion() * joint.inverse_bind;
            if !matrix.is_finite() {
                return Err(PoseError::InvalidTransform);
            }
            palette.push(matrix.to_cols_array());
        }
        Ok(())
    }

    pub fn joint_node(&self, index: usize) -> Option<usize> {
        self.joints.get(index).map(|j| j.node)
    }

    pub fn joint_transforms_from_pose(
        &self,
        pose: PoseFrame<'_>,
        globals: &mut Vec<[f32; 16]>,
        joints: &mut Vec<[f32; 16]>,
    ) -> Result<(), PoseError> {
        self.skeleton()?.resolve(pose, globals)?;
        joints.clear();
        joints.extend(self.joints.iter().map(|joint| globals[joint.node]));
        Ok(())
    }
    pub fn joint_name(&self, index: usize) -> Option<&str> {
        self.joints
            .get(index)
            .and_then(|j| self.nodes[j.node].name.as_deref())
    }

    /// Nearest ancestor in the skeleton palette, not necessarily the immediate glTF node.
    pub fn joint_parent(&self, index: usize) -> Option<usize> {
        let mut parent = self.nodes[self.joints.get(index)?.node].parent;
        while let Some(node) = parent {
            if let Some(index) = self.joints.iter().position(|j| j.node == node) {
                return Some(index);
            }
            parent = self.nodes[node].parent;
        }
        None
    }

    pub fn pose_workspace(&self) -> PoseWorkspace {
        let locals = || {
            self.nodes
                .iter()
                .map(|n| Node {
                    name: None,
                    parent: n.parent,
                    translation: n.translation,
                    rotation: n.rotation,
                    scale: n.scale,
                })
                .collect()
        };
        PoseWorkspace {
            globals: vec![Mat4::IDENTITY; self.nodes.len()],
            locals: locals(),
            outgoing: locals(),
            initial: locals(),
            initial_globals: vec![Mat4::IDENTITY; self.nodes.len()],
            roots: self
                .joints
                .iter()
                .enumerate()
                .filter(|(i, _)| self.joint_parent(*i).is_none())
                .map(|(_, j)| j.node)
                .collect(),
            joints: self.joints.iter().map(|j| j.node).collect(),
            transforms: vec![[0.; 16]; self.joints.len()],
        }
    }

    fn controlled_into(
        &self,
        sample: PoseSample,
        nodes: &mut [Node],
        globals: &mut [Mat4],
        initial: &mut [Node],
        initial_globals: &mut [Mat4],
        roots: &[usize],
    ) {
        self.sample_locals(nodes, Some(sample.clip), sample.time, sample.looping);
        if sample.root_motion == io_types::RootMotion::Authored {
            return;
        }
        self.write_globals(nodes, globals);
        self.sample_locals(initial, Some(sample.clip), 0., false);
        self.write_globals(initial, initial_globals);
        for &node in roots {
            let mut delta = conversion().transform_vector3(
                globals[node].w_axis.truncate() - initial_globals[node].w_axis.truncate(),
            );
            if sample.root_motion == io_types::RootMotion::InPlace {
                delta.z = 0.;
            }
            let parent = self.nodes[node]
                .parent
                .map_or(Mat4::IDENTITY, |p| globals[p]);
            nodes[node].translation -= (conversion() * parent).inverse().transform_vector3(delta);
        }
    }

    pub(super) fn sample_pose(
        &self,
        current: Option<PoseSample>,
        from: Option<(PoseSample, f32)>,
        w: &mut PoseWorkspace,
    ) {
        self.sample_local_trs(current, from, w);
        self.write_globals(&w.locals, &mut w.globals);
    }
    fn sample_local_trs(
        &self,
        current: Option<PoseSample>,
        from: Option<(PoseSample, f32)>,
        w: &mut PoseWorkspace,
    ) {
        match current {
            Some(s) => self.controlled_into(
                s,
                &mut w.locals,
                &mut w.globals,
                &mut w.initial,
                &mut w.initial_globals,
                &w.roots,
            ),
            None => self.sample_locals(&mut w.locals, None, 0., false),
        }
        if let Some((source, weight)) = from {
            self.controlled_into(
                source,
                &mut w.outgoing,
                &mut w.globals,
                &mut w.initial,
                &mut w.initial_globals,
                &w.roots,
            );
            for (n, o) in w.locals.iter_mut().zip(&w.outgoing) {
                let weight = weight.clamp(0., 1.);
                n.translation = o.translation.lerp(n.translation, weight);
                n.scale = o.scale.lerp(n.scale, weight);
                n.rotation = o.rotation.slerp(n.rotation, weight).normalize();
            }
        }
    }

    fn validate_sampling(
        &self,
        current: Option<PoseSample>,
        from: Option<(PoseSample, f32)>,
        w: &PoseWorkspace,
    ) -> Result<(), String> {
        let valid = |s: PoseSample| self.clips.get(s.clip).is_some() && s.time.is_finite();
        if current.is_some_and(|s| !valid(s))
            || from.is_some_and(|(s, weight)| {
                !valid(s) || !weight.is_finite() || !(0. ..=1.).contains(&weight)
            })
        {
            return Err("invalid joint pose sample".into());
        }
        // A workspace cannot silently use another model's hierarchy/root-removal data.
        if w.locals.len() != self.nodes.len()
            || w.transforms.len() != self.joints.len()
            || w.locals
                .iter()
                .zip(&self.nodes)
                .any(|(a, b)| a.parent != b.parent)
            || w.joints
                .iter()
                .copied()
                .ne(self.joints.iter().map(|j| j.node))
        {
            return Err("pose workspace does not match skeleton".into());
        }
        Ok(())
    }
    /// Actual joint frames in engine Z-up asset space, NOT inverse-bind skinning matrices.
    /// Scratch is model-specific. A consumer must add the Item's placement transform.
    pub fn sample_joint_transforms<'a>(
        &self,
        current: Option<PoseSample>,
        from: Option<(PoseSample, f32)>,
        w: &'a mut PoseWorkspace,
    ) -> Result<&'a [[f32; 16]], String> {
        self.validate_sampling(current, from, w)?;
        self.sample_pose(current, from, w);
        for (target, joint) in w.transforms.iter_mut().zip(&self.joints) {
            let matrix = conversion() * w.globals[joint.node];
            if !matrix.is_finite() {
                return Err("joint pose overflow".into());
            }
            *target = matrix.to_cols_array();
        }
        Ok(&w.transforms)
    }
}
