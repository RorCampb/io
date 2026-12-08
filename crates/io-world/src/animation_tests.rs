use crate::{AnimationInput, Item, Space, World, WorldView};
use io_types::{
    pose::{LocalPose, PoseBuffer, PoseError, PoseFrame, Skeleton, SkeletonNode},
    stage::Stage,
    Vec3,
};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

fn skeleton() -> Arc<Skeleton> {
    Skeleton::new(vec![SkeletonNode {
        name: Some("root".into()),
        parent: None,
        rest: LocalPose::default(),
    }])
    .unwrap()
}
fn world() -> World {
    World::new(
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
    )
}
struct Procedural {
    broken: Arc<AtomicBool>,
    calls: Arc<AtomicUsize>,
}
impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for Procedural {
    type Output = PoseFrame<'b>;
    type Error = PoseError;
    fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        input.output.locals_mut()[0].translation.x = if self.broken.load(Ordering::Relaxed) {
            f32::NAN
        } else {
            input.time as f32 + input.item as f32
        };
        input.output.finish(input.time)
    }
}
fn stage() -> (Procedural, Arc<AtomicBool>, Arc<AtomicUsize>) {
    let broken = Arc::new(AtomicBool::new(false));
    let calls = Arc::new(AtomicUsize::new(0));
    (
        Procedural {
            broken: broken.clone(),
            calls: calls.clone(),
        },
        broken,
        calls,
    )
}

#[test]
fn only_bound_active_items_run_and_root_placement_is_not_animation_owned() {
    let mut world = world();
    let (stage, _, calls) = stage();
    let source = world.register_animator(skeleton(), stage).unwrap();
    world.bind_animator(source, 1).unwrap();
    world.simulate(&[0, 1, 0], 0.25);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(world.pose(1).unwrap().current()[0].translation.x, 1.25);
    assert!(world.pose(2).is_none());
    assert_eq!(world.item(1).unwrap().transform.anchor, Vec3::default());
    world.simulate(&[], 0.25);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(world.pose(1).unwrap().time(), 0.25);
}

#[test]
fn snapshots_share_pose_arrays_but_remain_immutable_during_future_ticks() {
    let mut world = world();
    let (stage, _, _) = stage();
    let source = world.register_animator(skeleton(), stage).unwrap();
    world.bind_animator(source, 1).unwrap();
    world.simulate(&[0], 0.25);
    let snapshot = world.snapshot();
    assert_eq!(
        world.pose(1).unwrap().current().as_ptr(),
        snapshot.pose(1).unwrap().current().as_ptr()
    );
    for _ in 0..10 {
        world.simulate(&[0], 0.25);
    }
    assert_eq!(snapshot.pose(1).unwrap().current()[0].translation.x, 1.25);
    assert_eq!(world.pose(1).unwrap().current()[0].translation.x, 3.75);
    let mut output = PoseBuffer::new(snapshot.pose(1).unwrap().skeleton().clone());
    let frame = world
        .pose(1)
        .unwrap()
        .sample_into(0.5, &mut output)
        .unwrap();
    assert_eq!(frame.locals()[0].translation.x, 3.625);
}

#[test]
fn publication_updates_add_change_and_remove_poses() {
    let mut world = world();
    let mut view = world.snapshot();
    let (stage, _, _) = stage();
    let source = world.register_animator(skeleton(), stage).unwrap();
    let binding = world.bind_animator(source, 1).unwrap();
    view.apply_update(world.take_publication_update());
    assert!(view.pose(1).is_some());
    world.simulate(&[0], 0.25);
    view.apply_update(world.take_publication_update());
    let frozen = view.clone();
    assert_eq!(view.pose(1).unwrap().current()[0].translation.x, 1.25);
    world.simulate(&[0], 0.25);
    view.apply_update(world.take_publication_update());
    assert_eq!(view.pose(1).unwrap().current()[0].translation.x, 1.5);
    assert_eq!(frozen.pose(1).unwrap().current()[0].translation.x, 1.25);
    world.unbind_animator(binding).unwrap();
    view.apply_update(world.take_publication_update());
    assert!(view.pose(1).is_none());
}

#[test]
fn failure_keeps_the_last_complete_pose_and_a_repaired_producer_can_retry() {
    let mut world = world();
    let (stage, broken, _) = stage();
    let source = world.register_animator(skeleton(), stage).unwrap();
    world.bind_animator(source, 1).unwrap();
    world.simulate(&[0], 0.25);
    let before = world.pose(1).unwrap().current().to_vec();
    broken.store(true, Ordering::Relaxed);
    world.simulate(&[0], 0.25);
    assert_eq!(
        world.animation_error(),
        Some(&(1, PoseError::InvalidTransform))
    );
    assert_eq!(world.pose(1).unwrap().current(), before);
    broken.store(false, Ordering::Relaxed);
    world.simulate(&[0], 0.25);
    assert!(world.animation_error().is_none());
    assert_eq!(world.pose(1).unwrap().time(), 0.75);
}

#[test]
fn bindings_reject_foreign_worlds_duplicates_wrong_rigs_and_stale_generations() {
    let mut a = world();
    let mut b = world();
    let (producer, _, _) = stage();
    let rig = skeleton();
    let source = a.register_animator(rig.clone(), producer).unwrap();
    assert_eq!(b.bind_animator(source, 1), Err(PoseError::UnknownAnimator));
    assert_eq!(a.bind_animator(source, 99), Err(PoseError::UnknownItem));
    let binding = a.bind_animator(source, 1).unwrap();
    assert_eq!(a.bind_animator(source, 1), Err(PoseError::AlreadyBound));
    assert_eq!(a.unregister_animator(source), Err(PoseError::AnimatorInUse));
    let wrong = PoseBuffer::new(skeleton());
    assert_eq!(
        a.publish_pose(binding, wrong.finish(0.).unwrap()),
        Err(PoseError::WrongSkeleton)
    );
    let output = PoseBuffer::new(rig);
    assert_eq!(
        a.publish_pose(binding, output.finish(1.).unwrap()),
        Err(PoseError::InvalidTime)
    );
    a.unbind_animator(binding).unwrap();
    let replacement = a.bind_animator(source, 1).unwrap();
    assert_ne!(binding, replacement);
    assert_eq!(
        a.publish_pose(binding, output.finish(0.).unwrap()),
        Err(PoseError::StaleBinding)
    );
    assert_eq!(a.unbind_animator(binding), Err(PoseError::StaleBinding));
    a.unbind_animator(replacement).unwrap();
    a.unregister_animator(source).unwrap();
    assert_eq!(a.bind_animator(source, 1), Err(PoseError::UnknownAnimator));
}

#[test]
fn stages_run_once_after_the_post_simulation_hook_and_share_prior_pose_feedback() {
    struct ReadFeedback;
    impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for ReadFeedback {
        type Output = PoseFrame<'b>;
        type Error = PoseError;
        fn run(&mut self, input: AnimationInput<'w, 'b>) -> Result<Self::Output, Self::Error> {
            let old = input.world.pose(input.item).unwrap().current()[0]
                .translation
                .x;
            input.output.locals_mut()[0].translation.x =
                old + input.world.item(input.item).unwrap().transform.anchor.x;
            input.output.finish(input.time)
        }
    }
    let mut world = world();
    let source = world.register_animator(skeleton(), ReadFeedback).unwrap();
    world.bind_animator(source, 1).unwrap();
    for expected in [2., 4., 6.] {
        world.simulate_with(&[0], 0.25, |world| {
            world.set_pose(1, Vec3::new(2., 0., 0.), 0.);
        });
        assert_eq!(world.pose(1).unwrap().current()[0].translation.x, expected);
    }
}

#[test]
fn published_pose_buffers_are_recycled_with_a_latest_only_snapshot_consumer() {
    let mut world = world();
    let (producer, _, _) = stage();
    let source = world.register_animator(skeleton(), producer).unwrap();
    world.bind_animator(source, 1).unwrap();
    let mut latest = world.snapshot();
    let mut pointers = std::collections::BTreeSet::new();
    for _ in 0..100 {
        world.simulate(&[0], 0.01);
        assert!(latest.pose(1).unwrap().time() < world.pose(1).unwrap().time());
        pointers.insert(world.pose(1).unwrap().current().as_ptr() as usize);
        latest = world.snapshot();
    }
    assert!(
        pointers.len() <= 5,
        "steady-state publications allocated {} distinct buffers",
        pointers.len()
    );
    assert!(world.pose_recycle[&1].len() <= 4);
}

#[test]
fn one_failed_producer_does_not_prevent_other_bound_items_from_publishing() {
    let mut world = world();
    let (first, broken, _) = stage();
    let (second, _, _) = stage();
    let a = world.register_animator(skeleton(), first).unwrap();
    world.bind_animator(a, 1).unwrap();
    let b = world.register_animator(skeleton(), second).unwrap();
    world.bind_animator(b, 2).unwrap();
    broken.store(true, Ordering::Relaxed);
    world.simulate(&[0, 1], 0.25);
    assert_eq!(
        world.animation_error(),
        Some(&(1, PoseError::InvalidTransform))
    );
    assert_eq!(world.pose(1).unwrap().time(), 0.);
    assert_eq!(world.pose(2).unwrap().time(), 0.25);
    assert_eq!(world.pose(2).unwrap().current()[0].translation.x, 2.25);
}

#[test]
fn manual_pose_writers_publish_from_the_existing_update_hook_without_an_implicit_evaluator() {
    let mut world = world();
    let skeleton = skeleton();
    let writer = world.register_pose_writer(skeleton.clone()).unwrap();
    let binding = world.bind_animator(writer, 1).unwrap();
    let mut buffer = PoseBuffer::new(skeleton);
    world.simulate_with(&[0], 0.25, |world| {
        buffer.locals_mut()[0].translation.x = 42.;
        world
            .publish_pose(binding, buffer.finish(world.animation_time()).unwrap())
            .unwrap();
    });
    assert_eq!(world.pose(1).unwrap().current()[0].translation.x, 42.);
    assert_eq!(world.pose(1).unwrap().time(), 0.25);
    world.simulate(&[0], 0.25);
    assert_eq!(world.pose(1).unwrap().current()[0].translation.x, 42.);
    assert_eq!(
        world.pose(1).unwrap().time(),
        0.25,
        "a manual writer is not an automatically scheduled producer"
    );
}
