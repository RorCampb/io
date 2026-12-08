#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "the test harness hosts the plugin"
)]
use io_assets::{load_model, Model};
use io_game::stage::Stage;
use io_locomotion::joints::{
    JointRig, JointTargetFrame, JointTargetInput, JointTargetStage, JointTargets,
};
use io_types::{RootMotion, Vec3};
use io_world::{AnimationState, Item, Renderable, Space, Transform, World};
use std::path::Path;
use std::sync::Arc;

fn fixture() -> Model {
    load_model(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/joint-motion.gltf"))
        .unwrap()
}
fn actor(id: u64) -> Item {
    Item {
        id,
        animation: Some(AnimationState::once(0, 1.).unwrap()),
        renderable: Some(Renderable {
            appearance_id: io_types::AppearanceId(1),
            ..Default::default()
        }),
        ..Default::default()
    }
}
fn near(a: Vec3, b: Vec3) {
    assert!((a - b).dot(a - b) < 1e-8, "{a:?} != {b:?}");
}

#[test]
fn existing_stage_composition_hands_the_same_buffer_to_a_plugin_consumer() {
    struct Consumer;
    impl<'a> Stage<JointTargetFrame<'a>> for Consumer {
        type Output = (u64, usize, usize);
        type Error = String;
        fn run(&mut self, frame: JointTargetFrame<'a>) -> Result<Self::Output, Self::Error> {
            Ok((
                frame.item,
                frame.targets.len(),
                frame.targets.as_ptr() as usize,
            ))
        }
    }
    let model = fixture();
    let mut targets = JointTargets::new(1, JointRig::bind(&model, &[]).unwrap());
    let mut pipeline = JointTargetStage::new(&model).then(Consumer);
    let result = pipeline
        .run(JointTargetInput {
            item: &actor(1),
            time: 0.,
            targets: &mut targets,
        })
        .unwrap();
    assert_eq!(result, (1, 2, targets.targets().as_ptr() as usize));
}

#[test]
fn handoff_keeps_targets_borrowed_without_retaining_the_world_borrow() {
    let model = fixture();
    let mut world = World::new(Space::new(Vec3::new(100., 100., 100.)), vec![actor(1)]);
    let mut targets = JointTargets::new(1, JointRig::bind(&model, &[]).unwrap());
    let mut stage = JointTargetStage::new(&model);
    let frame = stage
        .run(JointTargetInput {
            item: world.item(1).unwrap(),
            time: 0.,
            targets: &mut targets,
        })
        .unwrap();
    assert!(world.set_pose(1, Vec3::new(10., 0., 0.), 0.));
    // A consumer can write physics without cloning targets or holding the source Item.
    near(frame.targets[0].position, Vec3::new(3., 0., 1.));
}

#[test]
fn maps_animation_and_root_movement_in_time_without_mutating_item() {
    let model = fixture();
    let rig = JointRig::bind(&model, &[]).unwrap();
    assert_eq!(rig.bindings()[1].parent, Some(0));
    let mut targets = JointTargets::new(7, rig);
    let mut stage = JointTargetStage::new(&model);
    let mut item = actor(7);
    let frame = stage
        .run(JointTargetInput {
            item: &item,
            time: 0.,
            targets: &mut targets,
        })
        .unwrap();
    near(frame.targets[0].position, Vec3::new(3., 0., 1.));
    assert_eq!(frame.item, 7);
    near(frame.targets[1].linear_velocity, Vec3::default());
    item.animation.as_mut().unwrap().seek(0.5).unwrap();
    item.transform = Transform::new(
        Vec3::new(10., 20., 0.),
        Vec3::new(2., 2., 2.),
        std::f32::consts::FRAC_PI_2,
    )
    .unwrap();
    let before = item.clone();
    let frame = stage
        .run(JointTargetInput {
            item: &item,
            time: 0.5,
            targets: &mut targets,
        })
        .unwrap();
    near(frame.targets[0].position, Vec3::new(10., 28., 2.));
    near(frame.targets[0].linear_velocity, Vec3::new(14., 56., 2.));
    assert!(
        frame.targets[1]
            .angular_velocity
            .dot(frame.targets[1].angular_velocity)
            > 1.
    );
    assert_eq!(item, before);
}

#[test]
fn stage_runs_after_existing_world_tick_and_velocities_are_per_second() {
    let model = fixture();
    let rig = JointRig::bind(&model, &["knee"]).unwrap();
    for hz in [30, 60, 144] {
        let dt = 1. / hz as f32;
        let mut world = World::new(Space::new(Vec3::new(100., 100., 100.)), vec![actor(1)]);
        let mut targets = JointTargets::new(1, rig.clone());
        let mut stage = JointTargetStage::new(&model);
        stage
            .run(JointTargetInput {
                item: world.item(1).unwrap(),
                time: 0.,
                targets: &mut targets,
            })
            .unwrap();
        for tick in 1..=hz {
            world.simulate(&[0], dt);
            let frame = stage
                .run(JointTargetInput {
                    item: world.item(1).unwrap(),
                    time: f64::from(tick) * f64::from(dt),
                    targets: &mut targets,
                })
                .unwrap();
            assert!((frame.targets[0].linear_velocity.x - 2.).abs() < 0.0001);
            assert!(
                (frame.targets[0].angular_velocity.z - std::f32::consts::FRAC_PI_2).abs() < 0.0001
            );
        }
        near(targets.targets()[0].position, Vec3::new(5., 0., 0.));
    }
}

#[test]
fn rigs_are_shared_but_actor_history_is_not_and_targets_reuse_allocations() {
    let model = fixture();
    let rig = JointRig::bind(&model, &[]).unwrap();
    let mut a = JointTargets::new(1, rig.clone());
    let mut b = JointTargets::new(2, rig.clone());
    assert!(Arc::ptr_eq(a.rig(), b.rig()));
    let mut stage = JointTargetStage::new(&model);
    let mut item = actor(1);
    stage
        .run(JointTargetInput {
            item: &item,
            time: 0.,
            targets: &mut a,
        })
        .unwrap();
    let first = a.targets().as_ptr();
    for i in 1..100 {
        item.animation
            .as_mut()
            .unwrap()
            .seek(i as f64 * 0.001)
            .unwrap();
        stage
            .run(JointTargetInput {
                item: &item,
                time: i as f64 * 0.001,
                targets: &mut a,
            })
            .unwrap();
        if i % 2 == 0 {
            assert_eq!(first, a.targets().as_ptr());
        }
    }
    item.id = 2;
    stage
        .run(JointTargetInput {
            item: &item,
            time: 0.,
            targets: &mut b,
        })
        .unwrap();
    assert!(b
        .targets()
        .iter()
        .all(|t| t.linear_velocity == Vec3::default()));
    assert_eq!(a.time(), Some(0.099));
}

#[test]
fn invalid_binding_time_and_scale_preserve_last_complete_sample() {
    let model = fixture();
    assert!(JointRig::bind(&Model::unit_box(), &[]).is_err());
    assert!(JointRig::bind(&model, &["missing"]).is_err());
    assert!(JointRig::bind(&model, &["hip", "hip"]).is_err());
    let rig = JointRig::bind(&model, &[]).unwrap();
    let mut targets = JointTargets::new(1, rig);
    let mut stage = JointTargetStage::new(&model);
    let mut item = actor(1);
    stage
        .run(JointTargetInput {
            item: &item,
            time: 1.,
            targets: &mut targets,
        })
        .unwrap();
    let before = targets.targets().to_vec();
    for time in [f64::NAN, f64::INFINITY, -1., 0., 1.] {
        assert!(stage
            .run(JointTargetInput {
                item: &item,
                time,
                targets: &mut targets
            })
            .is_err());
        assert_eq!(targets.targets(), before);
    }
    item.id = 2;
    assert!(stage
        .run(JointTargetInput {
            item: &item,
            time: 2.,
            targets: &mut targets
        })
        .is_err());
    item.id = 1;
    item.transform.size.y = 2.;
    assert!(stage
        .run(JointTargetInput {
            item: &item,
            time: 2.,
            targets: &mut targets
        })
        .is_err());
    assert_eq!(targets.targets(), before);
    item.transform.size.y = 1.;
    let other = fixture();
    assert!(JointTargetStage::new(&other)
        .run(JointTargetInput {
            item: &item,
            time: 2.,
            targets: &mut targets
        })
        .is_err());
    targets.reset_history();
    item.transform.anchor.x = 1000.;
    stage
        .run(JointTargetInput {
            item: &item,
            time: 0.,
            targets: &mut targets,
        })
        .unwrap();
    near(targets.targets()[0].linear_velocity, Vec3::default());
}

#[test]
fn loop_once_root_motion_and_crossfade_match_rendered_joint_frames() {
    let model = fixture();
    let rig = JointRig::bind(&model, &[]).unwrap();
    let mut targets = JointTargets::new(1, rig);
    let mut stage = JointTargetStage::new(&model);
    for policy in [
        RootMotion::Authored,
        RootMotion::InPlace,
        RootMotion::InPlaceFixedHeight,
    ] {
        for looping in [false, true] {
            let mut item = actor(1);
            let mut animation = if looping {
                AnimationState::looping(0)
            } else {
                AnimationState::once(0, 1.).unwrap()
            };
            animation.seek(1.25).unwrap();
            animation.set_root_motion(policy);
            item.animation = Some(animation);
            targets.reset_history();
            stage
                .run(JointTargetInput {
                    item: &item,
                    time: 0.,
                    targets: &mut targets,
                })
                .unwrap();
            let t = if looping { 0.25 } else { 1. };
            let palette = model.palette_blend(
                io_assets::PoseSample {
                    clip: 0,
                    time: t,
                    looping,
                    root_motion: policy,
                },
                None,
            );
            // Fixture inverse binds are identity, so the rendered palette equals joint frames.
            for (target, matrix) in targets.targets().iter().zip(palette) {
                near(
                    target.position,
                    Vec3::new(matrix[12], matrix[13], matrix[14]),
                );
            }
        }
    }
    let mut item = actor(1);
    item.animation.as_mut().unwrap().seek(1.).unwrap();
    item.animation = Some(
        item.animation
            .as_ref()
            .unwrap()
            .transition_to(AnimationState::once(0, 1.).unwrap(), 1.)
            .unwrap(),
    );
    let mut world = World::new(Space::new(Vec3::new(100., 100., 100.)), vec![item]);
    world.simulate(&[0], 0.25);
    let item = world.item(1).unwrap();
    targets.reset_history();
    stage
        .run(JointTargetInput {
            item,
            time: 0.25,
            targets: &mut targets,
        })
        .unwrap();
    let animation = item.animation.as_ref().unwrap();
    let (fade, weight) = animation.fade(1.).unwrap();
    let palette = model.palette_blend(
        io_assets::PoseSample {
            clip: 0,
            time: 0.25,
            looping: false,
            root_motion: animation.root_motion(),
        },
        Some((
            io_assets::PoseSample {
                clip: fade.clip,
                time: fade.time as f32,
                looping: fade.looping,
                root_motion: fade.root_motion,
            },
            weight,
        )),
    );
    for (target, matrix) in targets.targets().iter().zip(palette) {
        near(
            target.position,
            Vec3::new(matrix[12], matrix[13], matrix[14]),
        );
    }
}
