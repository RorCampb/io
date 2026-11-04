//! A custom pose producer, not an engine animation mode or a humanoid controller.
use io_game::stage::Stage;
use io_types::{
    pose::{LocalPose, PoseError, PoseFrame, Skeleton, SkeletonNode},
    Vec3,
};
use io_world::{AnimationInput, Item, Space, World};

struct Pendulum {
    node: usize,
}
impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for Pendulum {
    type Output = PoseFrame<'b>;
    type Error = PoseError;
    fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
        let angle = (input.time as f32 * 3.).sin() * 0.8;
        let joint = &mut input.output.locals_mut()[self.node];
        joint.rotation = joint
            .rotation
            .integrate(Vec3::new(0., angle, 0.), 1.)
            .map_err(|_| PoseError::InvalidTransform)?;
        input.output.finish(input.time)
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let skeleton = Skeleton::new(vec![SkeletonNode {
        name: Some("pivot".into()),
        parent: None,
        rest: LocalPose::default(),
    }])?;
    let node = skeleton.node("pivot").ok_or("missing pivot")?;
    let mut world = World::new(
        Space::new(Vec3::new(100., 100., 100.)),
        vec![Item {
            id: 1,
            ..Default::default()
        }],
    );
    let animator = world.register_animator(skeleton, Pendulum { node })?;
    world.bind_animator(animator, 1)?;
    for tick in 1..=60 {
        world.simulate(&[0], 1. / 60.);
        if let Some((item, error)) = world.animation_error() {
            return Err(format!("item {item}: {error}").into());
        }
        if tick % 15 == 0 {
            let pose = world.pose(1).unwrap();
            println!(
                "time={:.2}s, pivot quaternion={:?}",
                pose.time(),
                pose.current()[node].rotation.xyzw()
            );
        }
    }
    Ok(())
}
