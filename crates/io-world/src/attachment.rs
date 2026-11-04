//! Single-level rigid sockets. Equipment policy belongs to the registering plugin.
use crate::{World, WorldView};
use glam::Mat4;
use io_types::pose::{LocalPose, PoseBuffer, PoseError, SkeletonId};

#[derive(Clone, Debug, PartialEq)]
pub struct JointAttachment {
    pub parent: u64,
    pub skeleton: SkeletonId,
    pub node: usize,
    /// Rigid bone-frame offset in model metres, before the child's mesh scale.
    pub offset: LocalPose,
    mesh_scale: io_types::Vec3,
}
impl JointAttachment {
    pub fn new(parent: u64, skeleton: SkeletonId, node: usize, offset: LocalPose) -> Self {
        Self {
            parent,
            skeleton,
            node,
            offset,
            mesh_scale: io_types::Vec3::new(1., 1., 1.),
        }
    }
}

pub fn attachment_matrix(
    world: &dyn WorldView,
    binding: &JointAttachment,
    alpha: f32,
    local: &mut PoseBuffer,
    globals: &mut Vec<[f32; 16]>,
) -> Result<[f32; 16], PoseError> {
    let parent = world.item(binding.parent).ok_or(PoseError::UnknownItem)?;
    let publication = world
        .pose(binding.parent)
        .ok_or(PoseError::UnknownAnimator)?;
    if publication.skeleton().id() != binding.skeleton {
        return Err(PoseError::WrongSkeleton);
    }
    let pose = publication.sample_into(alpha, local)?;
    publication.skeleton().resolve(pose, globals)?;
    let bone = globals
        .get(binding.node)
        .ok_or(PoseError::InvalidSkeleton)?;
    // Imported rigs often carry centimetre conversion scales. A socket retains
    // the resulting bone position/orientation, not those source-unit scales.
    let (_, bone_rotation, bone_position) =
        Mat4::from_cols_array(bone).to_scale_rotation_translation();
    let matrix = Mat4::from_cols_array(&parent.render_transform(alpha))
        * Mat4::from_rotation_translation(bone_rotation, bone_position)
        * Mat4::from_cols_array(&binding.offset.matrix())
        * Mat4::from_scale(glam::Vec3::new(
            binding.mesh_scale.x,
            binding.mesh_scale.y,
            binding.mesh_scale.z,
        ));
    let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
    if !matrix.is_finite()
        || scale.min_element() <= 0.
        || !Mat4::from_scale_rotation_translation(scale, rotation, translation)
            .abs_diff_eq(matrix, 1e-4)
    {
        return Err(PoseError::InvalidTransform);
    }
    Ok(matrix.to_cols_array())
}

impl World {
    pub fn unbind_joint_attachment(&mut self, child: u64) -> bool {
        if self
            .item(child)
            .is_none_or(|i| i.joint_attachment.is_none())
        {
            return false;
        }
        self.set_joint_attachment(child, None);
        true
    }
    pub fn bind_joint_attachment(
        &mut self,
        child: u64,
        mut binding: JointAttachment,
    ) -> Result<(), PoseError> {
        binding.offset.validate()?;
        let parent = self.item(binding.parent).ok_or(PoseError::UnknownItem)?;
        let item = self.item(child).ok_or(PoseError::UnknownItem)?;
        if child == binding.parent
            || parent.joint_attachment.is_some()
            || item.joint_attachment.is_some()
            || item.physics_body.is_some()
            || item.collider.is_some()
            || item.motion.is_some()
            || item.character_body.is_some()
            || self.items().iter().any(|i| {
                i.joint_attachment
                    .as_ref()
                    .is_some_and(|a| a.parent == child)
            })
        {
            return Err(PoseError::InvalidTransform);
        }
        let pose = self
            .pose(binding.parent)
            .ok_or(PoseError::UnknownAnimator)?;
        if pose.skeleton().id() != binding.skeleton || binding.node >= pose.skeleton().nodes().len()
        {
            return Err(PoseError::WrongSkeleton);
        }
        binding.mesh_scale = item.transform.size;
        let mut scratch = PoseBuffer::new(pose.skeleton().clone());
        attachment_matrix(self, &binding, 1., &mut scratch, &mut Vec::new())?;
        self.set_joint_attachment(child, Some(std::sync::Arc::new(binding)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, Space, Transform};
    use io_types::{
        pose::{Skeleton, SkeletonNode},
        Vec3,
    };
    #[test]
    fn attachment_checks_ownership_scale_and_snapshot_publication() {
        let skeleton = Skeleton::new(vec![SkeletonNode {
            name: Some("socket".into()),
            parent: None,
            rest: LocalPose {
                translation: Vec3::new(0., 0., 1.),
                scale: Vec3::new(0.01, 0.01, 0.01),
                ..Default::default()
            },
        }])
        .unwrap();
        let mut world = World::new(
            Space::new(Vec3::new(20., 20., 20.)),
            vec![
                Item {
                    id: 1,
                    transform: Transform::new(Vec3::new(5., 5., 0.), Vec3::new(2., 2., 2.), 0.)
                        .unwrap(),
                    ..Default::default()
                },
                Item {
                    id: 2,
                    transform: Transform::new(Vec3::default(), Vec3::new(0.5, 0.5, 0.5), 0.)
                        .unwrap(),
                    ..Default::default()
                },
            ],
        );
        let writer = world.register_pose_writer(skeleton.clone()).unwrap();
        let pose_binding = world.bind_animator(writer, 1).unwrap();
        let attachment = JointAttachment::new(1, skeleton.id(), 0, LocalPose::default());
        assert!(world.bind_joint_attachment(1, attachment.clone()).is_err());
        assert!(world.bind_joint_attachment(99, attachment.clone()).is_err());
        let mut bad = attachment.clone();
        bad.node = 10;
        assert!(world.bind_joint_attachment(2, bad).is_err());
        world.bind_joint_attachment(2, attachment.clone()).unwrap();
        assert!(world.bind_joint_attachment(2, attachment).is_err());
        assert!(!world.set_pose_3d(2, Vec3::default(), Default::default()));
        assert!(world.unbind_animator(pose_binding).is_err());
        world.simulate(&[0], 1. / 60.);
        let child = world.item(2).unwrap();
        assert_eq!(child.transform.anchor, Vec3::new(5., 5., 2.));
        assert_eq!(child.transform.size, Vec3::new(1., 1., 1.));
        let snapshot = world.snapshot();
        let mut buffer = PoseBuffer::new(skeleton);
        let matrix = attachment_matrix(
            &snapshot,
            child.joint_attachment.as_ref().unwrap(),
            0.5,
            &mut buffer,
            &mut Vec::new(),
        )
        .unwrap();
        assert_eq!(matrix, child.transform());
        assert!(world.unbind_joint_attachment(2));
        assert!(world.unbind_animator(pose_binding).is_ok());
        assert!(snapshot.item(2).unwrap().joint_attachment.is_some());
    }
}
