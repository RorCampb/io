use super::*;
use io_types::pose::SkeletonNode;

fn fixture(mass: f32) -> (Arc<PartRig>, Item) {
    let skeleton = Skeleton::new(vec![
        SkeletonNode {
            name: Some("root".into()),
            parent: None,
            rest: LocalPose::default(),
        },
        SkeletonNode {
            name: Some("hinge".into()),
            parent: Some(0),
            rest: LocalPose {
                translation: Vec3::new(0., 0., 1.),
                ..Default::default()
            },
        },
        SkeletonNode {
            name: Some("tip".into()),
            parent: Some(1),
            rest: LocalPose {
                translation: Vec3::new(0., 0., 0.5),
                ..Default::default()
            },
        },
    ])
    .unwrap();
    let mut collider = Collider::new(super::super::ColliderShape::Sphere { radius: 0.2 });
    collider.offset = Vec3::new(0., 0., 0.25);
    let rig = PartRig::new(
        skeleton,
        vec![PartDefinition {
            node: 1,
            mass,
            collider,
            drive: AngularDrive::default(),
        }],
    )
    .unwrap();
    (
        rig,
        Item {
            id: 1,
            ..Default::default()
        },
    )
}
fn tick(
    parts: &mut PhysicalParts,
    item: &Item,
    target: &PoseBuffer,
    out: &mut PoseBuffer,
    dt: f32,
    time: f64,
) {
    parts
        .run(PartStep {
            item,
            target: target.finish(time).unwrap(),
            seconds: dt,
            output: out,
        })
        .unwrap();
}

#[test]
fn one_item_binds_multiple_parts_without_world_items_or_root_mutation() {
    let (rig, item) = fixture(2.);
    let mut definitions = rig.definitions.clone();
    definitions.push(PartDefinition {
        node: 2,
        ..definitions[0].clone()
    });
    let rig = PartRig::new(rig.skeleton.clone(), definitions).unwrap();
    let mut a = PhysicalParts::bind(1, rig.clone()).unwrap();
    let b = PhysicalParts::bind(2, rig.clone()).unwrap();
    assert!(Arc::ptr_eq(a.rig(), b.rig()));
    let target = PoseBuffer::new(rig.skeleton.clone());
    let mut out = PoseBuffer::new(rig.skeleton.clone());
    a.apply_impulse(
        a.part(1).unwrap(),
        Vec3::new(1., 0., 0.),
        Vec3::new(0., 0., 1.25),
    )
    .unwrap();
    let before = item.clone();
    tick(&mut a, &item, &target, &mut out, 1. / 60., 1. / 60.);
    assert_ne!(out.locals()[1].rotation, target.locals()[1].rotation);
    assert_eq!(
        out.locals()[2],
        target.locals()[2],
        "unstruck child retains its local animation"
    );
    assert_eq!(item, before);
    assert_eq!(b.states(), &[PartState::default(); 2]);
}

#[test]
fn impulse_response_depends_on_mass_point_and_restores_toward_animation() {
    let mut peak = Vec::new();
    for mass in [1., 4.] {
        let (rig, item) = fixture(mass);
        let target = PoseBuffer::new(rig.skeleton.clone());
        let mut out = PoseBuffer::new(rig.skeleton.clone());
        let mut parts = PhysicalParts::bind(1, rig).unwrap();
        let handle = parts.part(1).unwrap();
        parts
            .apply_impulse(handle, Vec3::new(1., 0., 0.), Vec3::new(0., 0., 1.25))
            .unwrap();
        tick(&mut parts, &item, &target, &mut out, 1. / 60., 1. / 60.);
        let angle = |q: Rotation| {
            Rotation::default()
                .angular_velocity_to(q, 1.)
                .dot(Rotation::default().angular_velocity_to(q, 1.))
                .sqrt()
        };
        let initial = angle(parts.states()[0].offset);
        assert!(initial > 0.001);
        peak.push(initial);
        for n in 2..=300 {
            tick(
                &mut parts,
                &item,
                &target,
                &mut out,
                1. / 60.,
                n as f64 / 60.,
            );
        }
        assert!(angle(parts.states()[0].offset) < initial * 0.01);
        assert!(
            parts.states()[0]
                .angular_velocity
                .dot(parts.states()[0].angular_velocity)
                < 1e-6
        );
        parts.reset();
        parts
            .apply_impulse(handle, Vec3::new(1., 0., 0.), Vec3::new(0., 0., 1.))
            .unwrap();
        tick(&mut parts, &item, &target, &mut out, 1. / 60., 1. / 60.);
        assert_eq!(
            parts.states()[0],
            PartState::default(),
            "force through pivot is carried by anchor, not invented torque"
        );
    }
    assert!(
        peak[0] > peak[1] * 2.,
        "heavier part should recoil less: {peak:?}"
    );
}

#[test]
fn unhit_rig_tracks_animation_exactly_and_physical_children_follow_parent_offsets() {
    let (rig, item) = fixture(2.);
    let mut target = PoseBuffer::new(rig.skeleton.clone());
    let mut out = PoseBuffer::new(rig.skeleton.clone());
    let mut parts = PhysicalParts::bind(1, rig.clone()).unwrap();
    target.locals_mut()[1].rotation = Rotation::yaw(0.4).unwrap();
    tick(&mut parts, &item, &target, &mut out, 0., 0.);
    assert_eq!(out.locals(), target.locals());
    let h = parts.part(1).unwrap();
    parts
        .apply_impulse(h, Vec3::new(1., 0., 0.), Vec3::new(0., 0., 1.25))
        .unwrap();
    tick(&mut parts, &item, &target, &mut out, 1. / 60., 1. / 60.);
    let mut globals = Vec::new();
    rig.skeleton
        .resolve(out.finish(1. / 60.).unwrap(), &mut globals)
        .unwrap();
    assert_ne!(globals[2][12], 0.);
    assert_eq!(out.locals()[1].translation, target.locals()[1].translation);
}

#[test]
fn bounded_commands_reject_foreign_parts_bad_input_and_do_not_consume_on_failure() {
    let (rig, item) = fixture(2.);
    let target = PoseBuffer::new(rig.skeleton.clone());
    let mut out = PoseBuffer::new(rig.skeleton.clone());
    let mut parts = PhysicalParts::bind(1, rig.clone()).unwrap();
    let other = PhysicalParts::bind(1, rig).unwrap();
    let h = parts.part(1).unwrap();
    assert_eq!(
        parts.apply_impulse(other.part(1).unwrap(), Vec3::default(), Vec3::default()),
        Err(PartError::ForeignPart)
    );
    assert_eq!(
        parts.apply_impulse(h, Vec3::new(f32::NAN, 0., 0.), Vec3::default()),
        Err(PartError::InvalidImpulse)
    );
    for _ in 0..MAX_IMPACTS {
        parts
            .apply_impulse(h, Vec3::new(0.1, 0., 0.), Vec3::new(0., 0., 1.25))
            .unwrap();
    }
    assert_eq!(
        parts.apply_impulse(h, Vec3::default(), Vec3::default()),
        Err(PartError::Full)
    );
    let mut bad = item.clone();
    bad.transform.size.x = 2.;
    let before = parts.states().to_vec();
    assert_eq!(
        parts
            .run(PartStep {
                item: &bad,
                target: target.finish(0.1).unwrap(),
                seconds: 0.1,
                output: &mut out
            })
            .err(),
        Some(PartError::NonRigidTransform)
    );
    assert_eq!(parts.pending_impacts(), MAX_IMPACTS);
    assert_eq!(parts.states(), before);
    assert_eq!(parts.time(), None);
    tick(&mut parts, &item, &target, &mut out, 0.1, 0.1);
    assert_eq!(parts.pending_impacts(), 0);
    assert_eq!(
        parts
            .run(PartStep {
                item: &item,
                target: target.finish(0.2).unwrap(),
                seconds: 0.2,
                output: &mut out
            })
            .err(),
        Some(PartError::InvalidTime)
    );
}

#[test]
fn rate_independent_limits_reset_and_reused_buffers() {
    let mut final_offsets = Vec::new();
    for hz in [30, 60, 144] {
        let (rig, item) = fixture(2.);
        let target = PoseBuffer::new(rig.skeleton.clone());
        let mut out = PoseBuffer::new(rig.skeleton.clone());
        let mut parts = PhysicalParts::bind(1, rig).unwrap();
        let pointers = (
            parts.current.as_ptr(),
            parts.pending.as_ptr(),
            parts.globals.as_ptr(),
            parts.locals.as_ptr(),
        );
        parts
            .apply_impulse(
                parts.part(1).unwrap(),
                Vec3::new(100., 0., 0.),
                Vec3::new(0., 0., 1.25),
            )
            .unwrap();
        for n in 1..=hz {
            tick(
                &mut parts,
                &item,
                &target,
                &mut out,
                1. / hz as f32,
                n as f64 / hz as f64,
            );
            let q = parts.states()[0].offset;
            let axis = Rotation::default().angular_velocity_to(q, 1.);
            assert!(axis.dot(axis).sqrt() <= AngularDrive::default().max_angle + 1e-5);
        }
        final_offsets.push(parts.states()[0].offset);
        assert!([pointers.0, pointers.1].contains(&parts.current.as_ptr()));
        assert_eq!(parts.globals.as_ptr(), pointers.2);
        assert_eq!(parts.locals.as_ptr(), pointers.3);
        parts.reset();
        assert_eq!(parts.states(), &[PartState::default()]);
        assert_eq!(parts.time(), None);
    }
    for q in &final_offsets[1..] {
        let error = final_offsets[0].angular_velocity_to(*q, 1.);
        assert!(error.dot(error).sqrt() < 0.01, "{final_offsets:?}");
    }
}

#[test]
fn definitions_reject_root_duplicate_invalid_and_foreign_skeletons() {
    let (rig, item) = fixture(2.);
    for node in [0, 999] {
        let mut def = rig.definitions[0].clone();
        def.node = node;
        assert_eq!(
            PartRig::new(rig.skeleton.clone(), vec![def]).unwrap_err(),
            PartError::InvalidDefinition
        );
    }
    assert_eq!(
        PartRig::new(rig.skeleton.clone(), vec![rig.definitions[0].clone(); 2]).unwrap_err(),
        PartError::InvalidDefinition
    );
    let (other, _) = fixture(2.);
    let target = PoseBuffer::new(other.skeleton.clone());
    let mut out = PoseBuffer::new(rig.skeleton.clone());
    let mut parts = PhysicalParts::bind(1, rig).unwrap();
    assert_eq!(
        parts
            .run(PartStep {
                item: &item,
                target: target.finish(0.).unwrap(),
                seconds: 0.,
                output: &mut out
            })
            .err(),
        Some(PartError::Pose(PoseError::WrongSkeleton))
    );
}

#[test]
fn world_hit_is_transformed_into_bone_axes_and_drive_overrides_are_actor_local() {
    let (rig, item) = fixture(2.);
    let target = PoseBuffer::new(rig.skeleton.clone());
    let mut out = PoseBuffer::new(rig.skeleton.clone());
    let mut a = PhysicalParts::bind(1, rig.clone()).unwrap();
    let mut b = PhysicalParts::bind(1, rig.clone()).unwrap();
    let mut moved = item.clone();
    moved.transform.anchor = Vec3::new(10., 20., 30.);
    moved.transform.rotation = Rotation::yaw(1.3).unwrap();
    let impulse = Vec3::new(1., 0., 0.);
    let point = Vec3::new(0., 0., 1.25);
    a.apply_impulse(a.part(1).unwrap(), impulse, point).unwrap();
    b.apply_impulse(
        b.part(1).unwrap(),
        moved.transform.rotation.rotate(impulse),
        moved.transform.anchor + moved.transform.rotation.rotate(point),
    )
    .unwrap();
    tick(&mut a, &item, &target, &mut out, 1. / 60., 1. / 60.);
    tick(&mut b, &moved, &target, &mut out, 1. / 60., 1. / 60.);
    let delta = a.states()[0]
        .offset
        .angular_velocity_to(b.states()[0].offset, 1.);
    assert!(delta.dot(delta).sqrt() < 1e-5);
    let h = b.part(1).unwrap();
    b.set_drive(
        h,
        AngularDrive {
            stiffness: 0.,
            damping: 0.,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(a.drive(0), AngularDrive::default());
    assert_eq!(rig.definitions()[0].drive, AngularDrive::default());
    assert_eq!(b.drive(0).stiffness, 0.);
    b.restore_drive(h).unwrap();
    assert_eq!(b.drive(0), AngularDrive::default());
    assert_eq!(
        b.set_drive(
            h,
            AngularDrive {
                damping: f32::NAN,
                ..Default::default()
            }
        ),
        Err(PartError::InvalidDefinition)
    );
}

#[test]
fn zero_time_refresh_does_not_consume_impacts_and_failures_preserve_output_and_frames() {
    let (rig, item) = fixture(2.);
    let target = PoseBuffer::new(rig.skeleton.clone());
    let mut out = PoseBuffer::new(rig.skeleton.clone());
    let mut parts = PhysicalParts::bind(1, rig.clone()).unwrap();
    let h = parts.part(1).unwrap();
    parts
        .apply_impulse(h, Vec3::new(1., 0., 0.), Vec3::new(0., 0., 1.25))
        .unwrap();
    tick(&mut parts, &item, &target, &mut out, 0., 0.);
    assert_eq!(parts.pending_impacts(), 1);
    assert_eq!(out.locals(), target.locals());
    tick(&mut parts, &item, &target, &mut out, 1. / 60., 1. / 60.);
    let output_before = out.locals().to_vec();
    let frame_before = parts.frame(h).unwrap().unwrap();
    let state_before = parts.states().to_vec();
    let mut bad = PoseBuffer::new(rig.skeleton.clone());
    bad.locals_mut()[1].scale.x = -1.;
    assert_eq!(
        parts
            .run(PartStep {
                item: &item,
                target: bad.finish(2. / 60.).unwrap(),
                seconds: 1. / 60.,
                output: &mut out
            })
            .err(),
        Some(PartError::NonRigidTransform)
    );
    assert_eq!(parts.states(), state_before);
    assert_eq!(out.locals(), output_before);
    assert_eq!(
        parts.frame(h).unwrap().unwrap().rotation,
        frame_before.rotation
    );
    let mut foreign = item.clone();
    foreign.id = 2;
    assert_eq!(
        parts
            .run(PartStep {
                item: &foreign,
                target: target.finish(2. / 60.).unwrap(),
                seconds: 1. / 60.,
                output: &mut out
            })
            .err(),
        Some(PartError::WrongItem)
    );
}
