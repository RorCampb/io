#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "the test harness hosts the plugin"
)]
use io_game::Session;
use io_lighting::{Command, Definition, LightingSystem, Preset, Region, Sun};
use io_types::Vec3;
use io_world::{Item, Light, LightKind, Lighting, Space, Transform, World, WorldView};

fn preset(id: u32, ambient: f32, duration: f32, direction: [f32; 3], local_scale: f32) -> Preset {
    Preset {
        id,
        duration_seconds: duration,
        ambient: [ambient; 3],
        sun: Sun {
            id: 1,
            direction,
            color: [1., 0.8, 0.6],
            intensity: 0.5,
        },
        local_light_scale: local_scale,
    }
}
fn setup(regions: Vec<Region>) -> (World, Session<LightingSystem>) {
    let actor = Item {
        id: 1,
        transform: Transform::new(Vec3::new(1., 1., 1.), Vec3::new(1., 1., 1.), 0.).unwrap(),
        ..Item::default()
    };
    let mut world = World::new(Space::new(Vec3::new(100., 100., 100.)), vec![actor]);
    world.set_lighting(
        Lighting::new(
            [0.4; 3],
            vec![
                Light {
                    id: 1,
                    kind: LightKind::Directional {
                        direction: Vec3::new(0., 0., 1.),
                    },
                    color: [1.; 3],
                    intensity: 1.,
                    casts_shadows: true,
                },
                Light {
                    id: 2,
                    kind: LightKind::Point {
                        position: Vec3::new(3., 3., 3.),
                        range: 5.,
                    },
                    color: [1.; 3],
                    intensity: 2.,
                    casts_shadows: false,
                },
            ],
        )
        .unwrap(),
    );
    let def = Definition {
        presets: vec![
            preset(1, 0.2, 1., [0., 0., -1.], 2.),
            preset(2, 0.6, 0., [0., 0., 1.], 0.5),
        ],
        regions,
    };
    let plugin = LightingSystem::new(def, &world, Some(1)).unwrap();
    let session = Session::register(plugin, &world).unwrap();
    (world, session)
}
#[test]
fn presets_blend_publish_snapshots_and_interruption_is_continuous() {
    let (mut world, mut session) = setup(vec![]);
    let before = world.snapshot();
    session.command(&mut world, Command::Trigger(1)).unwrap();
    session.step(&mut world, &[], 0.25).unwrap();
    let mid = world.snapshot();
    assert!((mid.lighting().unwrap().ambient()[0] - 0.35).abs() < 1e-5);
    assert!((mid.lighting().unwrap().lights()[1].intensity - 2.5).abs() < 1e-5);
    assert_eq!(before.lighting().unwrap().ambient(), [0.4; 3]);
    if let LightKind::Directional { direction } = mid.lighting().unwrap().lights()[0].kind {
        assert!(direction.dot(direction) > 0.99); // opposite sun never becomes zero
    } else {
        panic!("missing directional light")
    }
    session.command(&mut world, Command::Trigger(1)).unwrap();
    assert!((world.lighting().ambient()[0] - 0.35).abs() < 1e-5);
    session.step(&mut world, &[], 0.25).unwrap();
    assert!((world.lighting().ambient()[0] - 0.3125).abs() < 1e-5);
    session.command(&mut world, Command::Trigger(2)).unwrap();
    assert_eq!(world.lighting().ambient(), [0.6; 3]);
    assert_eq!(world.lighting().lights()[1].intensity, 1.);
    let revision = world.revision();
    assert!(session.command(&mut world, Command::Trigger(999)).is_err());
    assert_eq!(world.revision(), revision);
}
#[test]
fn region_listener_fires_once_on_entry_and_restores_on_exit() {
    let region = Region {
        min: [0., 0., 0.],
        max: [2., 2., 2.],
        enter: 1,
        exit: Some(2),
    };
    let (mut world, mut session) = setup(vec![region]);
    session.step(&mut world, &[], 0.25).unwrap();
    for _ in 0..3 {
        session.step(&mut world, &[], 0.25).unwrap();
    }
    assert!((world.lighting().ambient()[0] - 0.2).abs() < 1e-5);
    assert!(!session.is_transitioning());
    world.set_pose_3d(1, Vec3::new(3., 1., 1.), Default::default());
    session.step(&mut world, &[], 0.25).unwrap();
    assert_eq!(world.lighting().ambient(), [0.6; 3]);
}
#[test]
fn invalid_regions_and_scaled_light_intensity_are_rejected() {
    let overlapping = vec![
        Region {
            min: [0.; 3],
            max: [2.; 3],
            enter: 1,
            exit: None,
        },
        Region {
            min: [1.; 3],
            max: [3.; 3],
            enter: 1,
            exit: None,
        },
    ];
    let def = Definition {
        presets: vec![preset(1, 0.2, 1., [0., 0., 1.], 1.)],
        regions: overlapping,
    };
    assert!(def.validate().is_err());
    let (world, _) = setup(vec![]);
    let def = Definition {
        presets: vec![preset(1, 0.2, 1., [0., 0., 1.], 100.)],
        regions: vec![],
    };
    assert!(LightingSystem::new(def, &world, None).is_err());
}

#[test]
fn actor_sun_and_preset_bindings_are_independent_of_ids_and_storage_order() {
    let (original, _) = setup(vec![]);
    let mut actor = original.item(1).unwrap().clone();
    actor.id = 97;
    let mut world = World::new(
        original.space().clone(),
        vec![
            Item {
                id: 1,
                ..Item::default()
            },
            actor,
        ],
    );
    let mut lights = original.lighting().lights().to_vec();
    lights[0].id = 83;
    lights.reverse();
    let point = lights[0];
    world.set_lighting(Lighting::new([0.4; 3], lights).unwrap());
    let mut target = preset(41, 0.6, 0., [1., 0., 0.], 1.);
    target.sun.id = 83;
    let def = Definition {
        presets: vec![target],
        regions: vec![Region {
            min: [0.5; 3],
            max: [1.5; 3],
            enter: 41,
            exit: None,
        }],
    };
    let plugin = LightingSystem::new(def, &world, Some(97)).unwrap();
    let mut session = Session::register(plugin, &world).unwrap();
    session.step(&mut world, &[], 1. / 60.).unwrap();
    let lights = world.lighting().lights();
    assert_eq!(lights[0], point);
    assert_eq!(lights[1].id, 83);
    assert!(lights[1].casts_shadows);
    assert_eq!(
        lights[1].kind,
        LightKind::Directional {
            direction: Vec3::new(1., 0., 0.)
        }
    );
}

#[test]
fn preset_validation_agrees_with_the_world_light_contract() {
    for value in [f32::NAN, f32::INFINITY, -1., 0., 1., 100., 101.] {
        let mut p = preset(7, value, 0., [0., 0., 1.], 1.);
        p.sun.color = [value; 3];
        p.sun.intensity = value;
        let sun = Light {
            id: p.sun.id,
            kind: LightKind::Directional {
                direction: Vec3::new(0., 0., 1.),
            },
            color: p.sun.color,
            intensity: p.sun.intensity,
            casts_shadows: true,
        };
        let expected = Lighting::new(p.ambient, vec![sun]).is_ok();
        let def = Definition {
            presets: vec![p],
            regions: vec![],
        };
        assert_eq!(def.validate().is_ok(), expected, "value {value}");
    }
}
