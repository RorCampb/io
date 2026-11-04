use io_assets::load_model;
use io_game::{
    animation::ClipPoseStage, stage::Stage, FrameworkError, GamePlugin, PluginInfo, PluginWorld,
    Session, Tick,
};
use io_types::{
    pose::{LocalPose, PoseBuffer, PoseError, PoseFrame, Skeleton, SkeletonNode},
    Vec3,
};
use io_world::{AnimationInput, AnimationState, Item, Renderable, Space, World, WorldView};
use std::{path::Path, sync::Arc};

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
            .integrate(Vec3::new(0., 0., (input.time as f32 * 3.).sin() * 0.8), 1.)
            .map_err(|_| PoseError::InvalidTransform)?;
        input.output.finish(input.time)
    }
}
#[derive(Clone, Debug)]
struct MyGame {
    skeleton: Arc<Skeleton>,
    node: usize,
}
impl GamePlugin for MyGame {
    type Command = ();
    type Event = ();
    type Error = FrameworkError;
    fn info(&self) -> PluginInfo {
        PluginInfo {
            id: "external-pose-example",
            version: 1,
        }
    }
    fn validate(&self, _: &dyn WorldView) -> Result<(), Self::Error> {
        Ok(())
    }
    fn active_items(&self) -> Vec<u64> {
        vec![1]
    }
    fn command(&mut self, world: &mut PluginWorld<'_, ()>, _: ()) -> Result<(), Self::Error> {
        let source = world
            .register_animator(self.skeleton.clone(), Wave { node: self.node })
            .unwrap();
        world.bind_animator(source, 1).unwrap();
        Ok(())
    }
    fn update(&mut self, _: &mut PluginWorld<'_, ()>, _: Tick) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[test]
fn an_external_game_plugin_registers_its_own_pose_stage_without_clips_or_character_types() {
    let skeleton = Skeleton::new(vec![SkeletonNode {
        name: Some("hinged-part".into()),
        parent: None,
        rest: LocalPose::default(),
    }])
    .unwrap();
    let plugin = MyGame {
        skeleton: skeleton.clone(),
        node: 0,
    };
    let mut world = World::new(
        Space::new(Vec3::new(100., 100., 100.)),
        vec![
            Item {
                id: 1,
                ..Default::default()
            },
            Item {
                id: 2,
                ..Default::default()
            },
        ],
    );
    let mut session = Session::register(plugin, &world).unwrap();
    session.command(&mut world, ()).unwrap();
    session.step(&mut world, &[], 0.25).unwrap();
    assert!(world.item(1).unwrap().animation.is_none());
    assert!(world.item(1).unwrap().character_body.is_none());
    assert!(world.pose(2).is_none());
    let first = world.pose(1).unwrap().current()[0].rotation;
    assert_ne!(first, Default::default());
    session.step(&mut world, &[], 0.25).unwrap();
    assert_ne!(first, world.pose(1).unwrap().current()[0].rotation);
}

#[test]
fn clip_player_uses_the_same_publication_and_skinning_contract_including_fades() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/io-locomotion/tests/fixtures/joint-motion.gltf");
    let model = Arc::new(load_model(&path).unwrap());
    let skeleton = model.skeleton().unwrap();
    let item = Item {
        id: 1,
        animation: Some(AnimationState::once(0, 1.).unwrap()),
        renderable: Some(Renderable::default()),
        ..Default::default()
    };
    let mut world = World::new(Space::new(Vec3::new(100., 100., 100.)), vec![item]);
    let source = world
        .register_animator(skeleton.clone(), ClipPoseStage::new(model.clone()))
        .unwrap();
    world.bind_animator(source, 1).unwrap();
    let mut buffer = PoseBuffer::new(skeleton);
    let mut globals = Vec::new();
    let mut actual = Vec::new();
    for _ in 0..3 {
        world.simulate(&[0], 0.25);
        let publication = world.pose(1).unwrap();
        let pose = publication.sample_into(1., &mut buffer).unwrap();
        model.skin_pose(pose, &mut globals, &mut actual).unwrap();
        let animation = world.item(1).unwrap().animation.as_ref().unwrap();
        let expected = model.palette_blend(
            io_assets::PoseSample {
                clip: 0,
                time: animation.time() as f32,
                looping: false,
                root_motion: animation.root_motion(),
            },
            None,
        );
        for (a, b) in actual.iter().zip(expected) {
            for (a, b) in a.iter().zip(b) {
                assert!((a - b).abs() < 1e-5, "{a} != {b}");
            }
        }
    }
    let old = world.item(1).unwrap().animation.as_ref().unwrap();
    let next = old
        .transition_to(AnimationState::once(0, 1.).unwrap(), 1.)
        .unwrap();
    world.set_animation(1, next);
    world.simulate(&[0], 0.25);
    let animation = world.item(1).unwrap().animation.as_ref().unwrap();
    let (fade, weight) = animation.fade(1.).unwrap();
    let expected = model.palette_blend(
        io_assets::PoseSample {
            clip: 0,
            time: 0.25,
            looping: false,
            root_motion: animation.root_motion(),
        },
        Some((
            io_assets::PoseSample {
                clip: 0,
                time: fade.time as f32,
                looping: false,
                root_motion: fade.root_motion,
            },
            weight,
        )),
    );
    model
        .skin_pose(
            world.pose(1).unwrap().sample_into(1., &mut buffer).unwrap(),
            &mut globals,
            &mut actual,
        )
        .unwrap();
    for (a, b) in actual.iter().zip(expected) {
        for (a, b) in a.iter().zip(b) {
            assert!((a - b).abs() < 1e-5);
        }
    }
}
