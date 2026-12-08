use crate::{camera::Camera, demo, model::ModelLibrary, projection::Frame};
use io_game::stage::Stage;
use io_types::{
    pose::{PoseBuffer, PoseError, PoseFrame},
    Vec3,
};
use io_world::{AnimationInput, WorldView};
use std::path::Path;

struct Wave {
    node: usize,
}
impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for Wave {
    type Output = PoseFrame<'b>;
    type Error = PoseError;
    fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
        let pose = &mut input.output.locals_mut()[self.node];
        pose.rotation = pose
            .rotation
            .integrate(Vec3::new((input.time as f32 * 3.).sin() * 0.8, 0., 0.), 1.)
            .map_err(|_| PoseError::InvalidTransform)?;
        input.output.finish(input.time)
    }
}
fn library() -> ModelLibrary {
    ModelLibrary::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/street-kit/variants-demo.json"),
    )
    .unwrap()
}

#[test]
fn a_procedural_plugin_pose_drives_the_same_renderer_lods_and_joint_target_consumer() {
    use io_locomotion::joints::{JointPoseInput, JointPoseStage, JointRig, JointTargets};
    let library = library();
    let mut world = demo::world(&library).unwrap();
    let index = world
        .items()
        .iter()
        .position(|i| i.animation.is_some())
        .unwrap();
    let actor = world.items()[index].id;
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
    let skeleton = model.skeleton().unwrap();
    let node = model.joint_node(4).unwrap();
    let old = world.pose(actor).unwrap().binding();
    world.unbind_animator(old).unwrap();
    let source = world
        .register_animator(skeleton.clone(), Wave { node })
        .unwrap();
    let binding = world.bind_animator(source, actor).unwrap();
    library.bind_clip_animations(&mut world).unwrap();
    assert_eq!(
        world.pose(actor).unwrap().binding(),
        binding,
        "default composition must not replace a plugin"
    );
    world.simulate(&[index], 0.25);
    world.simulate(&[index], 0.25);
    world.set_lighting(io_world::Lighting::new([0.3; 3], vec![io_world::Light {
        id: 1, kind: io_world::LightKind::Directional { direction: Vec3::new(0.4, -0.6, 1.) },
        color: [1.; 3], intensity: 0.7, casts_shadows: true,
    }]).unwrap());
    let saved = world.item(actor).unwrap().clone();
    let snapshot = world.snapshot();
    let mut camera = Camera::new(saved.transform.anchor);
    camera.set_zoom(0.025);
    let mut frame = Frame::default();
    frame
        .build(&snapshot, &camera, 1, &library, 1., &[index], false)
        .unwrap();
    let instance = frame.instances.iter().find(|i| i.item_id == actor).unwrap();
    let variant = &appearance.states[0].variants[1];
    assert_eq!(instance.model_id, variant.mesh_id);
    let mut buffer = PoseBuffer::new(skeleton);
    let mut globals = Vec::new();
    let mut palette = Vec::new();
    let pose = snapshot
        .pose(actor)
        .unwrap()
        .sample_into(1., &mut buffer)
        .unwrap();
    model.skin_pose(pose, &mut globals, &mut palette).unwrap();
    let expected: Vec<_> = variant.joint_mapping.iter().map(|&i| palette[i]).collect();
    let begin = instance.joint_offset as usize;
    assert_eq!(
        &frame.joint_matrices[begin..begin + expected.len()],
        expected
    );
    let mut joint_stage = JointPoseStage::new(model);
    let mut targets = JointTargets::new(actor, JointRig::bind(model, &[]).unwrap());
    joint_stage
        .run(JointPoseInput {
            item: &saved,
            pose,
            targets: &mut targets,
        })
        .unwrap();
    assert_eq!(targets.targets().len(), model.joint_count());
    assert!(targets.targets().iter().all(|t| t.position.finite()));
    assert_eq!(
        world.item(actor).unwrap(),
        &saved,
        "pose generation cannot own physical root movement"
    );
    camera.set_zoom(16.);
    frame
        .build(&snapshot, &camera, 2, &library, 1., &[index], false)
        .unwrap();
    assert_eq!(
        frame
            .instances
            .iter()
            .find(|i| i.item_id == actor)
            .unwrap()
            .model_id,
        appearance.base_mesh
    );
    assert_eq!(world.pose(actor).unwrap().binding(), binding);
    let mut previous = None;
    for (serial, alpha) in [0., 0.5, 1.].into_iter().enumerate() {
        frame.build(&snapshot, &camera, serial as u64 + 3, &library, alpha, &[index], false).unwrap();
        let visible = frame.instances.iter().find(|i| i.item_id == actor).unwrap();
        let shadow = frame.shadow_instances.iter().find(|i| i.item_id == actor).unwrap();
        assert_eq!(visible.model_id, shadow.model_id);
        assert_eq!(visible.transform, shadow.transform);
        let count = model.joint_count();
        let rendered = &frame.joint_matrices[visible.joint_offset as usize..][..count];
        let shadowed = &frame.shadow_joints[shadow.joint_offset as usize..][..count];
        assert_eq!(rendered, shadowed, "render and shadow must use the same interpolated pose");
        if let Some(prior) = previous { assert_ne!(prior, shadowed); }
        previous = Some(shadowed.to_vec());
    }
}

#[test]
fn mismatched_asset_skeletons_are_rejected_before_binding_and_renderer_keeps_defense_in_depth() {
    use io_types::pose::{LocalPose, Skeleton, SkeletonNode};
    let mut library = library();
    let mut world = demo::world(&library).unwrap();
    let actor = world
        .items()
        .iter()
        .find(|i| i.animation.is_some())
        .unwrap()
        .id;
    let old = world.pose(actor).unwrap().binding();
    world.unbind_animator(old).unwrap();
    let wrong = Skeleton::new(vec![SkeletonNode {
        name: None,
        parent: None,
        rest: LocalPose::default(),
    }])
    .unwrap();
    let source = world.register_animator(wrong, Wave { node: 0 }).unwrap();
    assert_eq!(
        world.bind_animator(source, actor),
        Err(PoseError::WrongSkeleton)
    );
    world.bind_animator(old.animator(), actor).unwrap();
    let index = world.items().iter().position(|i| i.id == actor).unwrap();
    world.evaluate_animations(&[index]).unwrap();
    let appearance = world
        .item(actor)
        .unwrap()
        .renderable
        .as_ref()
        .unwrap()
        .appearance_id;
    let base = library.appearance(appearance).unwrap().base_mesh;
    library.models[base as usize - 1] = std::sync::Arc::new(
        io_assets::load_model(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/street-kit/runner.glb"),
        )
        .unwrap(),
    );
    let camera = Camera::new(world.item(actor).unwrap().transform.anchor);
    assert_eq!(
        Frame::default().build(&world, &camera, 1, &library, 1., &[index], false),
        Err("WrongSkeleton".into())
    );
}
