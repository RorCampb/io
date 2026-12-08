#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "the test harness hosts the plugin"
)]
use io_assets::load_model;
use io_game::{
    animation::ClipPoseStage, stage::Stage, FrameworkError, GamePlugin, PluginInfo, PluginWorld,
    Session, Tick,
};
use io_locomotion::reactions::PhysicalAnimation;
use io_types::{
    pose::{PoseBuffer, PoseError},
    Vec3,
};
use io_world::{
    parts::{AngularDrive, PartDefinition, PartError, PartRig, PartStep, PhysicalParts},
    AnimationBinding, AnimationInput, AnimationState, Collider, ColliderShape, Item, Space, World,
    WorldView,
};
use std::{path::Path, sync::Arc};

fn setup() -> (Arc<io_assets::Model>, World, Arc<PartRig>) {
    let model = Arc::new(
        load_model(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/joint-motion.gltf"))
            .unwrap(),
    );
    let rig = PartRig::new(
        model.skeleton().unwrap(),
        vec![PartDefinition {
            node: model.joint_node(0).unwrap(),
            mass: 2.,
            collider: Collider::new(ColliderShape::Box {
                half_extents: Vec3::new(0.15, 0.15, 0.3),
            }),
            drive: AngularDrive::default(),
        }],
    )
    .unwrap();
    let world = World::new(
        Space::new(Vec3::new(100., 100., 100.)),
        vec![Item {
            id: 1,
            animation: Some(AnimationState::looping(0)),
            renderable: Some(Default::default()),
            ..Default::default()
        }],
    );
    (model, world, rig)
}

#[test]
fn composition_publishes_one_physical_pose_and_uses_the_existing_skinning_contract() {
    let (model, mut world, rig) = setup();
    let node = rig.definitions()[0].node;
    let mut parts = PhysicalParts::bind(1, rig.clone()).unwrap();
    parts
        .apply_impulse(
            parts.part(node).unwrap(),
            Vec3::new(1., 0., 0.),
            Vec3::new(0., 0., 1.),
        )
        .unwrap();
    let source = world
        .register_animator(
            rig.skeleton().clone(),
            PhysicalAnimation::new(ClipPoseStage::new(model.clone()), parts),
        )
        .unwrap();
    world.bind_animator(source, 1).unwrap();
    world.simulate(&[0], 1. / 60.);
    assert_eq!(world.animation_error(), None);
    let snapshot = world.snapshot();
    let publication = snapshot.pose(1).unwrap();
    let mut plain = PoseBuffer::new(rig.skeleton().clone());
    let mut clip = ClipPoseStage::new(model.clone());
    clip.run(AnimationInput {
        world: &world,
        item: 1,
        time: world.animation_time(),
        seconds: 0.,
        output: &mut plain,
    })
    .unwrap();
    assert_ne!(
        publication.current()[node].rotation,
        plain.locals()[node].rotation
    );
    let mut output = PoseBuffer::new(rig.skeleton().clone());
    let mut globals = Vec::new();
    let mut palette = Vec::new();
    model
        .skin_pose(
            publication.sample_into(1., &mut output).unwrap(),
            &mut globals,
            &mut palette,
        )
        .unwrap();
    assert_eq!(palette.len(), model.joint_count());
    assert!(palette.iter().flatten().all(|v| v.is_finite()));
    let old = publication.current().to_vec();
    for _ in 0..60 {
        world.simulate(&[0], 1. / 60.);
    }
    assert_eq!(snapshot.pose(1).unwrap().current(), old);
    assert_eq!(world.items().len(), 1);
    assert_eq!(world.item(1).unwrap().transform.anchor, Vec3::default());
}

// A developer-owned event and mapping, not an engine combat enum or unreliable HUD event.
#[derive(Clone, Copy, Debug)]
enum CombatEvent {
    Parried {
        item: u64,
        impulse: Vec3,
        point: Vec3,
    },
}
#[derive(Clone, Debug)]
enum Error {
    Framework,
    Physics,
    Pose,
}
impl From<FrameworkError> for Error {
    fn from(_: FrameworkError) -> Self {
        Self::Framework
    }
}
impl From<PartError> for Error {
    fn from(_: PartError) -> Self {
        Self::Physics
    }
}
impl From<PoseError> for Error {
    fn from(_: PoseError) -> Self {
        Self::Pose
    }
}
#[derive(Clone, Debug)]
struct ReactionPlugin {
    parts: PhysicalParts,
    binding: Option<AnimationBinding>,
    target: PoseBuffer,
    output: PoseBuffer,
}
impl GamePlugin for ReactionPlugin {
    type Command = Option<CombatEvent>;
    type Event = ();
    type Error = Error;
    fn info(&self) -> PluginInfo {
        PluginInfo::new("physical-reaction-example")
    }
    fn validate(&self, world: &dyn WorldView) -> Result<(), Error> {
        world
            .item(self.parts.item())
            .map(|_| ())
            .ok_or(Error::Physics)
    }
    fn active_items(&self) -> Vec<u64> {
        vec![self.parts.item()]
    }
    fn command(
        &mut self,
        world: &mut PluginWorld<'_, ()>,
        event: Self::Command,
    ) -> Result<(), Error> {
        match event {
            None => {
                let source = world.register_pose_writer(self.parts.rig().skeleton().clone())?;
                self.binding = Some(world.bind_animator(source, self.parts.item())?);
            }
            Some(CombatEvent::Parried {
                item,
                impulse,
                point,
            }) if item == self.parts.item() => {
                let part = self
                    .parts
                    .part(self.parts.rig().definitions()[0].node)
                    .ok_or(Error::Physics)?;
                self.parts.apply_impulse(part, impulse, point)?;
            }
            Some(_) => return Err(Error::Physics),
        }
        Ok(())
    }
    fn update(&mut self, world: &mut PluginWorld<'_, ()>, tick: Tick) -> Result<(), Error> {
        let pose = self.parts.run(PartStep {
            item: world.item(self.parts.item()).ok_or(Error::Physics)?,
            target: self.target.finish(world.animation_time())?,
            seconds: tick.seconds(),
            output: &mut self.output,
        })?;
        world.publish_pose(self.binding.ok_or(Error::Pose)?, pose)?;
        Ok(())
    }
}

#[test]
fn an_external_plugin_maps_its_own_typed_action_to_a_part_without_extending_engine_events() {
    let (_, mut world, rig) = setup();
    let node = rig.definitions()[0].node;
    let parts = PhysicalParts::bind(1, rig.clone()).unwrap();
    let mut session = Session::register(
        ReactionPlugin {
            parts,
            binding: None,
            target: PoseBuffer::new(rig.skeleton().clone()),
            output: PoseBuffer::new(rig.skeleton().clone()),
        },
        &world,
    )
    .unwrap();
    session.command(&mut world, None).unwrap();
    session
        .command(
            &mut world,
            Some(CombatEvent::Parried {
                item: 1,
                impulse: Vec3::new(1., 0., 0.),
                point: Vec3::new(0., 0., 1.),
            }),
        )
        .unwrap();
    session.step(&mut world, &[], 1. / 60.).unwrap();
    assert_ne!(
        world.pose(1).unwrap().current()[node].rotation,
        rig.skeleton().nodes()[node].rest.rotation
    );
    assert_eq!(world.items().len(), 1);
    assert!(world.item(1).unwrap().physics_body.is_none());
    assert_eq!(
        session.events().len(),
        0,
        "physical operation does not depend on presentation events"
    );
}
