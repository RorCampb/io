use crate::{demo, game::Game, model::ModelLibrary};
use io_playground::{combat::CombatInput, Input};
use io_world::World;

#[test]
fn sword_lab_uses_published_hand_pose_and_interruptible_slash() {
    use io_types::{pose::PoseBuffer, Vec3};
    let library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/weapon-lab.json"),
    )
    .unwrap();
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    let player = game.traversal().unwrap().player();
    assert_eq!(
        game.traversal().unwrap().combat().unwrap().actors().count(),
        1
    );
    assert!(game.traversal().unwrap().battle_diagnostics().is_empty());
    step(&mut world, &mut game, 120);
    let sword = world
        .items()
        .iter()
        .find(|i| i.joint_attachment.is_some())
        .unwrap()
        .id;
    let binding = world.item(sword).unwrap().joint_attachment.clone().unwrap();
    let mut scratch = PoseBuffer::new(world.pose(player).unwrap().skeleton().clone());
    let mut globals = Vec::new();
    let guard = world.item(sword).unwrap().transform.rotation;
    let aim = io_playground::combat_camera::CombatAim {
        heading: 0.,
        twist: 0.5,
        pitch: -0.2,
    };
    game.playground_command(&mut world, Input::Combat(CombatInput::Aim(Some(aim))))
        .unwrap();
    game.playground_command(
        &mut world,
        Input::Combat(CombatInput::WeaponAttack {
            horizontal: 1.,
            distance: 0.5,
            moving: false,
        }),
    )
    .unwrap();
    for _ in 0..60 {
        step(&mut world, &mut game, 1);
        let matrix =
            io_world::attachment_matrix(&world, &binding, 1., &mut scratch, &mut globals).unwrap();
        let p = Vec3::new(matrix[12], matrix[13], matrix[14]);
        let delta = world.item(sword).unwrap().transform.anchor - p;
        assert!(delta.dot(delta) < 1e-8, "grip must follow final posed hand");
    }
    let strike = world.item(sword).unwrap().transform.rotation;
    assert_ne!(guard, strike);
    // Release interrupts the chain and settles back to guard.
    game.playground_command(&mut world, Input::Combat(CombatInput::AttackHeld(false)))
        .unwrap();
    step(&mut world, &mut game, 120);
    let settled = world.item(sword).unwrap().transform.rotation;
    step(&mut world, &mut game, 60);
    let later = world.item(sword).unwrap().transform.rotation;
    let a = settled.rotate(Vec3::new(0., 1., 0.));
    let b = later.rotate(Vec3::new(0., 1., 0.));
    assert!(
        a.dot(b) > 0.9,
        "the imported idle should stay within the guard area"
    );
    game.playground_command(
        &mut world,
        Input::Motor(io_locomotion::Command::Move { x: 1., y: 0. }),
    )
    .unwrap();
    step(&mut world, &mut game, 1);
    let mut frame = crate::projection::Frame::default();
    let camera = crate::camera::Camera::new(world.item(player).unwrap().transform.anchor);
    for alpha in [0., 0.25, 0.5, 0.75, 1.] {
        frame
            .build(
                &world,
                &camera,
                1,
                &library,
                alpha,
                &[world.items().iter().position(|i| i.id == player).unwrap()],
                false,
            )
            .unwrap();
        let rendered = frame.instances.iter().find(|i| i.item_id == sword).unwrap();
        let expected =
            io_world::attachment_matrix(&world, &binding, alpha, &mut scratch, &mut globals)
                .unwrap();
        assert!(
            rendered
                .transform
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-5),
            "weapon uses parent's render interpolation alpha={alpha}: actual={:?} expected={expected:?}", rendered.transform
        );
    }
    game.playground_command(
        &mut world,
        Input::Motor(io_locomotion::Command::Move { x: 0., y: 0. }),
    )
    .unwrap();
    game.playground_command(&mut world, Input::Combat(CombatInput::AttackHeld(false)))
        .unwrap();
    game.playground_command(&mut world, Input::Combat(CombatInput::Aim(None)))
        .unwrap();
    step(&mut world, &mut game, 120);
    let returned = world.item(sword).unwrap().transform.rotation;
    let a = returned.rotate(Vec3::new(0., 1., 0.));
    let b = guard.rotate(Vec3::new(0., 1., 0.));
    assert!(
        a.dot(b) > 0.9,
        "release returns blade to the animated guard area"
    );
}

fn setup() -> (World, Game, u64, u64) {
    let mut library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/battle-combat.json"),
    )
    .unwrap();
    let npc = library
        .config
        .items
        .iter_mut()
        .find(|i| i.name == "blade-1")
        .unwrap();
    npc.position = [50., 57.15, 0.];
    let traversal = library.config.traversal.as_mut().unwrap();
    traversal
        .navigation
        .as_mut()
        .unwrap()
        .agents
        .iter_mut()
        .find(|a| a.item == "blade-1")
        .unwrap()
        .goal = npc.position;
    let world = demo::world(&library).unwrap();
    let game = demo::game(&library, &world).unwrap();
    let t = game.traversal().unwrap();
    let player = t.player();
    let enemy = t.battle_diagnostics()[0].actor;
    (world, game, player, enemy)
}
fn step(world: &mut World, game: &mut Game, frames: usize) {
    for _ in 0..frames {
        game.step(world, &[], 1. / 60.).unwrap();
        assert!(
            world.animation_error().is_none(),
            "{:?}",
            world.animation_error()
        );
    }
}
fn move_post_away(library: &mut ModelLibrary) {
    for item in library.config.items.iter_mut().filter(|i| i.name.starts_with("strike-post")) {
        item.position[0] = 17.;
        item.position[1] = 17.;
    }
}
fn hp(world: &World, id: u64) -> u32 {
    world
        .item(id)
        .unwrap()
        .durability
        .as_ref()
        .unwrap()
        .current()
}

#[test]
fn combat_punch_resolves_after_windup_and_publishes_physical_pose() {
    let (mut world, mut game, player, enemy) = setup();
    step(&mut world, &mut game, 2);
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    step(&mut world, &mut game, 10);
    assert_eq!(hp(&world, enemy), 100);
    step(&mut world, &mut game, 12);
    assert_eq!(hp(&world, enemy), 82);
    assert_eq!(hp(&world, player), 100);
    assert_eq!(
        game.traversal().unwrap().combat().unwrap().last_hit,
        Some((enemy, 18, false))
    );
    assert!(world.pose(enemy).unwrap().time() > 0.3);
}

#[test]
fn combat_punch_rechecks_range_at_impact() {
    let (mut world, mut game, _, enemy) = setup();
    step(&mut world, &mut game, 2);
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    let item = world.item(enemy).unwrap();
    world.set_pose_3d(
        enemy,
        io_types::Vec3::new(60., 57., 0.),
        item.transform.rotation,
    );
    step(&mut world, &mut game, 22);
    assert_eq!(hp(&world, enemy), 100);
}

#[test]
fn combat_nearby_enemies_outside_the_fist_path_are_not_auto_targeted() {
    for offset in [
        io_types::Vec3::new(0., 0.85, 0.),
        io_types::Vec3::new(-0.85, 0., 0.),
    ] {
        let (mut world, mut game, player, enemy) = setup();
        let origin = world.item(player).unwrap().transform.anchor;
        let rotation = world.item(enemy).unwrap().transform.rotation;
        world.set_pose_3d(enemy, origin + offset, rotation);
        step(&mut world, &mut game, 2);
        game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
            .unwrap();
        step(&mut world, &mut game, 22);
        assert_eq!(hp(&world, enemy), 100);
    }
}

#[test]
fn combat_camera_aim_turns_the_body_without_moving_or_selecting_a_target() {
    let (mut world, mut game, player, enemy) = setup();
    step(&mut world, &mut game, 2);
    let start = world.item(player).unwrap().transform.anchor;
    game.playground_command(
        &mut world,
        Input::Combat(CombatInput::Aim(Some(
            io_playground::combat_camera::CombatAim {
                heading: std::f32::consts::FRAC_PI_2,
                twist: 0.,
                pitch: 0.,
            },
        ))),
    )
    .unwrap();
    step(&mut world, &mut game, 15);
    let item = world.item(player).unwrap();
    assert_eq!(item.transform.anchor, start);
    let forward = item
        .transform
        .rotation
        .rotate(io_types::Vec3::new(0., -1., 0.));
    assert!(forward.x > 0.99);
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    step(&mut world, &mut game, 22);
    assert_eq!(
        hp(&world, enemy),
        100,
        "aiming away must miss the nearby enemy"
    );
}

fn combat_app() -> (crate::app::App, u64) {
    combat_scene_app("assets/dungeon/battle-combat.json")
}
fn combat_scene_app(scene: &str) -> (crate::app::App, u64) {
    use crate::{app::App, camera::Camera};
    let library = Box::leak(Box::new(
        ModelLibrary::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(scene)).unwrap(),
    ));
    let world = demo::world(library).unwrap();
    let game = demo::game(library, &world).unwrap();
    let player = game.traversal().unwrap().player();
    let index = world.items().iter().position(|i| i.id == player).unwrap();
    let mut camera = Camera::new(world.item(player).unwrap().transform.anchor);
    camera.set_zoom(library.config.camera.zoom);
    camera.set_projection(library.config.camera.projection);
    camera.set_orbit_camera(library.config.camera.orbit);
    let mut app = App::with_world(world, camera, Some(index), library);
    app.set_test_game(game);
    (app, player)
}

#[test]
fn sword_pointer_moves_reticle_with_mouse_without_a_drag_or_attack() {
    let sample = |x, y| {
        let (mut app, _) = combat_scene_app("assets/dungeon/weapon-lab.json");
        assert!(app.game_action(6, 0, 0., 0.));
        for _ in 0..120 {
            app.update(1. / 60.);
        }
        assert!(app.game_action(15, 1, x, y));
        for _ in 0..10 {
            app.update(1. / 60.);
        }
        app.frame(1).unwrap();
        let reticle = app.combat_reticle().unwrap();
        assert!(app.game_action(14, 1, 0., 0.));
        app.update(1. / 60.);
        assert!(app.game_action(14, 0, 0., 0.));
        reticle
    };
    let center = sample(0., 0.);
    let right = sample(0.1, 0.);
    let left = sample(-0.1, 0.);
    let up = sample(0., -0.2);
    let down = sample(0., 0.2);
    assert!(
        right.0 > center.0 && left.0 < center.0,
        "horizontal aim follows cursor: {left:?} {center:?} {right:?}"
    );
    assert!(
        up.1 < center.1 && down.1 > center.1,
        "vertical aim follows cursor: {up:?} {center:?} {down:?}"
    );
}

#[test]
fn sword_double_tap_thrust_points_toward_aim_and_recovers() {
    use io_types::Vec3;
    for twist in [-0.45_f32, 0.45] {
        let mut library = ModelLibrary::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/weapon-lab.json")).unwrap();
        move_post_away(&mut library);
        let mut world = demo::world(&library).unwrap();
        let mut game = demo::game(&library, &world).unwrap();
        let player = game.traversal().unwrap().player();
        step(&mut world, &mut game, 60);
        let sword = world.items().iter().find(|i| i.joint_attachment.is_some()).unwrap().id;
        let aim = io_playground::combat_camera::CombatAim { heading: 0., twist, pitch: 0.15 };
        game.playground_command(&mut world, Input::Combat(CombatInput::Aim(Some(aim)))).unwrap();
        let attack = CombatInput::WeaponAttack { horizontal: 1., distance: 0.5, moving: false };
        game.playground_command(&mut world, Input::Combat(attack)).unwrap();
        step(&mut world, &mut game, 4);
        game.playground_command(&mut world, Input::Combat(CombatInput::AttackHeld(false))).unwrap();
        step(&mut world, &mut game, 4);
        game.playground_command(&mut world, Input::Combat(attack)).unwrap();
        game.playground_command(&mut world, Input::Combat(CombatInput::AttackHeld(false))).unwrap();
        step(&mut world, &mut game, 18);
        let blade = world.item(sword).unwrap().transform.rotation.rotate(Vec3::new(0., 1., 0.));
        let direction = Vec3::new(twist.sin() * aim.pitch.cos(), -twist.cos() * aim.pitch.cos(), aim.pitch.sin());
        let expected = world.item(player).unwrap().transform.rotation.rotate(direction);
        assert!(blade.dot(expected) > 0.8, "blade {blade:?} should point toward aim {expected:?}");
        step(&mut world, &mut game, 60);
        game.playground_command(&mut world, Input::Combat(attack)).unwrap();
        assert!(game.traversal().unwrap().combat().unwrap().weapon_animation().is_some(), "later click should be a normal swing");
    }
}

#[test]
fn sword_right_click_after_left_plays_opposite_swing_then_returns_to_guard() {
    let (mut app, _) = combat_scene_app("assets/dungeon/weapon-lab.json");
    assert!(app.game_action(6, 0, 0., 0.));
    assert!(app.game_action(16, 1, 0., 0.));
    assert!(app.game().traversal().unwrap().combat().unwrap().weapon_animation().is_none());
    assert!(app.game_action(16, 0, 0., 0.));
    assert!(app.game_action(14, 1, 0., 0.));
    let first = app.game().traversal().unwrap().combat().unwrap().weapon_animation().unwrap();
    assert!(app.game_action(14, 0, 0., 0.));
    assert!(app.game_action(16, 1, 0., 0.));
    let follow = app.game().traversal().unwrap().combat().unwrap().weapon_animation().unwrap();
    assert_ne!(first.0, follow.0);
    assert!(app.game_action(16, 0, 0., 0.));
    for _ in 0..((follow.1 * 60.).ceil() as usize + 5) { app.update(1. / 60.); }
    assert!(app.game().traversal().unwrap().combat().unwrap().weapon_animation().is_none());
    assert!(app.game_action(16, 1, 0., 0.));
    assert!(app.game().traversal().unwrap().combat().unwrap().weapon_animation().is_none());
    assert!(app.game_action(16, 0, 0., 0.));
    assert!(app.game_action(14, 1, 0., 0.));
    assert!(app.game_action(14, 0, 0., 0.));
    for _ in 0..120 { app.update(1. / 60.); }
    assert!(app.game_action(16, 1, 0., 0.));
    assert!(app.game().traversal().unwrap().combat().unwrap().weapon_animation().is_none());
}

#[test]
fn sword_turning_requires_right_button_independently_of_attack() {
    let (mut app, player) = combat_scene_app("assets/dungeon/weapon-lab.json");
    assert!(app.game_action(6, 0, 0., 0.));
    for _ in 0..60 {
        app.update(1. / 60.);
    }
    let heading = app.world().item(player).unwrap().transform.rotation;
    assert!(app.game_action(14, 1, 0., 0.));
    assert!(app.game_action(15, 1, 1., 0.));
    for _ in 0..120 {
        app.update(1. / 60.);
    }
    assert_eq!(
        app.world().item(player).unwrap().transform.rotation,
        heading
    );
    assert!(app.game_action(14, 0, 0., 0.));
    for _ in 0..30 {
        app.update(1. / 60.);
    }
    assert_eq!(
        app.world().item(player).unwrap().transform.rotation,
        heading,
        "releasing attack must not enable edge turning"
    );
    assert!(app.game_action(16, 1, 0., 0.));
    assert!(app.game_action(14, 1, 0., 0.));
    for _ in 0..30 {
        app.update(1. / 60.);
    }
    assert_ne!(
        app.world().item(player).unwrap().transform.rotation,
        heading,
        "right mouse must allow turning even while attacking"
    );
    assert!(app.game_action(16, 0, 0., 0.));
    let stopped = app.world().item(player).unwrap().transform.rotation;
    for _ in 0..30 {
        app.update(1. / 60.);
    }
    assert_eq!(
        app.world().item(player).unwrap().transform.rotation,
        stopped,
        "releasing right mouse must stop edge turning"
    );
}

#[test]
fn moving_reticle_uses_render_interpolation_between_simulation_ticks() {
    let (mut app, player) = combat_app();
    assert!(app.game_action(6, 0, 0., 0.));
    for _ in 0..60 {
        app.update(1. / 60.);
    }
    assert!(app.game_action(2, 0, 1., 0.));
    app.update(1. / 60.);
    let mut old_projection_error = 0_f32;
    for subframe in 1..4 {
        app.update(1. / 240.);
        assert!(app.frame(1).is_some());
        let alpha = subframe as f32 / 4.;
        let item = app.world().item(player).unwrap();
        let (position, rotation) = item.render_pose(alpha);
        assert!((position - item.transform.anchor).dot(position - item.transform.anchor) > 1e-7);
        let combat = app.game().traversal().unwrap().combat().unwrap();
        let local = combat.render_aim_offset(player, alpha).unwrap();
        let camera = app.camera(1).unwrap();
        let expected = camera.project(position + rotation.rotate(local)).unwrap();
        let actual = app.combat_reticle().unwrap();
        assert!((actual.0 - expected.0).hypot(actual.1 - expected.1) < 0.01);
        let old = camera.project(combat.aim_point(player).unwrap()).unwrap();
        old_projection_error = old_projection_error.max((actual.0 - old.0).hypot(actual.1 - old.1));
    }
    assert!(
        old_projection_error > 0.1,
        "test must distinguish tick pose from render pose"
    );
}

#[test]
fn combat_camera_small_drag_twists_large_drag_turns_and_exit_restores_exploration() {
    use crate::app::Action;
    let (mut app, player) = combat_app();
    let before = app.camera(1).unwrap().capture_rig();
    assert!(!app.combat_aim_active());
    assert!(app.game_action(6, 0, 0., 0.));
    for _ in 0..60 {
        app.update(1. / 60.);
    }
    assert!(app.combat_aim_active());
    let combat = app.camera(1).unwrap().capture_rig();
    assert!(combat.2 > before.2);
    let point_before_input = app
        .game()
        .traversal()
        .unwrap()
        .combat()
        .unwrap()
        .aim_point(player)
        .unwrap();
    app.dispatch(Action::Orbit {
        yaw: 0.15,
        pitch: 0.,
    });
    let point_after_input = app
        .game()
        .traversal()
        .unwrap()
        .combat()
        .unwrap()
        .aim_point(player)
        .unwrap();
    assert_eq!(point_before_input, point_after_input);
    app.update(0.001);
    let point_before_tick = app
        .game()
        .traversal()
        .unwrap()
        .combat()
        .unwrap()
        .aim_point(player)
        .unwrap();
    assert_eq!(point_before_input, point_before_tick);
    app.update(1. / 60.);
    let point_after_tick = app
        .game()
        .traversal()
        .unwrap()
        .combat()
        .unwrap()
        .aim_point(player)
        .unwrap();
    assert_ne!(point_before_input, point_after_tick);
    eprintln!("RETICLE DIAGNOSTIC: aim point unchanged after input and a 1ms sub-tick update; changes only after simulation tick: {point_before_input:?} -> {point_after_tick:?}");
    app.dispatch(Action::Zoom { steps: -1. });
    for _ in 0..30 {
        app.update(1. / 60.);
    }
    let manual = app.camera(1).unwrap().capture_rig();
    assert!((manual.0 - combat.0).abs() < 1.);
    assert!(manual.2 < combat.2);
    assert!(
        app.combat_reticle().is_some(),
        "point {:?}, rig {:?}",
        app.game()
            .traversal()
            .unwrap()
            .combat()
            .unwrap()
            .aim_point(player),
        app.camera(1).unwrap().capture_rig()
    );
    app.dispatch(Action::Orbit { yaw: 1., pitch: 0. });
    for _ in 0..60 {
        app.update(1. / 60.);
    }
    assert!((app.camera(1).unwrap().capture_rig().0 - manual.0).abs() > 10.);
    assert!(app.game_action(6, 0, 0., 0.));
    assert!(!app.combat_aim_active());
    app.update(1. / 60.);
    assert!((app.camera(1).unwrap().capture_rig().0 - before.0).abs() < 0.01);
}

#[test]
fn combat_reticle_tracks_authored_strike_reach_for_offset_aims() {
    for twist in [-0.2, 0., 0.2] {
        let (mut world, mut game, player, _) = setup();
        step(&mut world, &mut game, 2);
        game.playground_command(
            &mut world,
            Input::Combat(CombatInput::Aim(Some(
                io_playground::combat_camera::CombatAim {
                    heading: 0.,
                    twist,
                    pitch: 0.1,
                },
            ))),
        )
        .unwrap();
        game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
            .unwrap();
        let mut closest = f32::INFINITY;
        for tick in 0..17 {
            step(&mut world, &mut game, 1);
            if tick >= 11 {
                let combat = game.traversal().unwrap().combat().unwrap();
                let d = combat.hand_position(player).unwrap() - combat.aim_point(player).unwrap();
                closest = closest.min(d.dot(d).sqrt());
            }
        }
        assert!(
            closest < 0.08,
            "fist must approach the intended point: {closest}, twist {twist}"
        );
    }
}

#[test]
fn combat_centered_aim_still_lands_a_physical_hit() {
    let (mut world, mut game, _, enemy) = setup();
    step(&mut world, &mut game, 2);
    game.playground_command(
        &mut world,
        Input::Combat(CombatInput::Aim(Some(
            io_playground::combat_camera::CombatAim {
                heading: 0.,
                twist: 0.,
                pitch: 0.,
            },
        ))),
    )
    .unwrap();
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    step(&mut world, &mut game, 22);
    assert_eq!(hp(&world, enemy), 82);
}

#[test]
fn combat_buffers_one_punch_and_chains_before_the_clip_finishes() {
    use io_playground::combat::ActionPhase;
    let (mut world, mut game, player, enemy) = setup();
    step(&mut world, &mut game, 2);
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    step(&mut world, &mut game, 9);
    for _ in 0..8 {
        game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
            .unwrap();
    }
    step(&mut world, &mut game, 10);
    assert_eq!(
        game.traversal()
            .unwrap()
            .combat()
            .unwrap()
            .action_phase(player, world.animation_time()),
        Some(ActionPhase::Windup)
    );
    assert_eq!(
        hp(&world, enemy),
        82,
        "second strike cannot hit immediately"
    );
    step(&mut world, &mut game, 17);
    assert_eq!(
        hp(&world, enemy),
        64,
        "buffer must produce exactly one additional hit"
    );
    step(&mut world, &mut game, 20);
    assert_eq!(
        hp(&world, enemy),
        64,
        "extra clicks must not accumulate into a combo queue"
    );
}

#[test]
fn combat_expired_early_input_does_not_fire_later() {
    let (mut world, mut game, _, enemy) = setup();
    step(&mut world, &mut game, 2);
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    step(&mut world, &mut game, 55);
    assert_eq!(hp(&world, enemy), 82);
}

#[test]
fn combat_recovery_interrupt_starts_from_current_arm_pose() {
    let (mut world, mut game, player, _) = setup();
    step(&mut world, &mut game, 2);
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    step(&mut world, &mut game, 20);
    let pose = world.pose(player).unwrap();
    let arm = pose.skeleton().node("mixamorig:RightArm").unwrap();
    let before = pose.current()[arm].rotation.xyzw();
    game.playground_command(&mut world, Input::Combat(CombatInput::Punch))
        .unwrap();
    let index = world.items().iter().position(|i| i.id == player).unwrap();
    world.evaluate_animations(&[index]).unwrap();
    let after = world.pose(player).unwrap().current()[arm].rotation.xyzw();
    let dot: f32 = before.into_iter().zip(after).map(|(a, b)| a * b).sum();
    assert!(
        dot.abs() > 0.99999,
        "interrupt must not snap the arm to idle or clip start"
    );
}

#[test]
fn combat_overlay_preserves_running_position_and_lower_body_pose() {
    for action in [CombatInput::Punch, CombatInput::Block] {
        let (mut world, mut game, player, _) = setup();
        let (mut control, mut control_game, control_player, _) = setup();
        step(&mut world, &mut game, 2);
        step(&mut control, &mut control_game, 2);
        let start = world.item(player).unwrap().transform.anchor;
        for (w, g) in [(&mut world, &mut game), (&mut control, &mut control_game)] {
            g.traversal_command(w, io_locomotion::Command::Move { x: 1., y: 0. })
                .unwrap();
        }
        game.playground_command(&mut world, Input::Combat(action))
            .unwrap();
        step(&mut world, &mut game, 16);
        step(&mut control, &mut control_game, 16);
        let moved = world.item(player).unwrap().transform.anchor;
        assert!(
            (moved - start).dot(moved - start) > 0.25,
            "action must not cancel movement"
        );
        assert_eq!(
            moved,
            control.item(control_player).unwrap().transform.anchor
        );
        let pose = world.pose(player).unwrap();
        let baseline = control.pose(control_player).unwrap();
        for (index, node) in pose.skeleton().nodes().iter().enumerate() {
            if node.name.as_deref().is_some_and(|n| {
                ["Hips", "UpLeg", "Leg", "Foot", "ToeBase"]
                    .iter()
                    .any(|suffix| n.ends_with(suffix))
            }) {
                assert_eq!(
                    pose.current()[index],
                    baseline.current()[index],
                    "lower body changed: {:?}",
                    node.name
                );
            }
        }
        let arm = pose
            .skeleton()
            .nodes()
            .iter()
            .position(|n| n.name.as_deref() == Some("mixamorig:RightArm"))
            .unwrap();
        assert_ne!(
            pose.current()[arm].rotation,
            baseline.current()[arm].rotation,
            "action overlay must remain visible"
        );
    }
}

#[test]
fn combat_npc_proposal_drives_windup_and_never_owns_player_input() {
    use io_playground::combat::{ActionPhase, MeleeChoice};
    let (mut world, mut game, player, enemy) = setup();
    for _ in 0..600 {
        step(&mut world, &mut game, 1);
        let combat = game.traversal().unwrap().combat().unwrap();
        assert_eq!(combat.melee_choice(player), None);
        if combat.melee_choice(enemy) == Some(MeleeChoice::Punch) {
            assert_eq!(
                combat.action_phase(enemy, world.animation_time()),
                Some(ActionPhase::Windup)
            );
            step(&mut world, &mut game, 1);
            let combat = game.traversal().unwrap().combat().unwrap();
            assert_ne!(combat.melee_choice(enemy), Some(MeleeChoice::Punch));
            return;
        }
    }
    panic!("guard never chose an attack");
}

#[test]
fn combat_block_reduces_an_enemy_hit_and_has_a_finite_duration() {
    let (mut world, mut game, player, _) = setup();
    for _ in 0..600 {
        step(&mut world, &mut game, 1);
        if game
            .traversal()
            .unwrap()
            .combat()
            .unwrap()
            .next_impact(player)
            .is_some()
        {
            break;
        }
    }
    assert!(game
        .traversal()
        .unwrap()
        .combat()
        .unwrap()
        .next_impact(player)
        .is_some());
    game.playground_command(&mut world, Input::Combat(CombatInput::Block))
        .unwrap();
    for _ in 0..180 {
        step(&mut world, &mut game, 1);
        if game
            .traversal()
            .unwrap()
            .combat()
            .unwrap()
            .last_hit
            .is_some()
        {
            break;
        }
    }
    assert_eq!(
        game.traversal().unwrap().combat().unwrap().last_hit,
        Some((player, 3, true))
    );
    assert_eq!(hp(&world, player), 97);
    step(&mut world, &mut game, 360);
    assert!(game
        .traversal()
        .unwrap()
        .combat()
        .unwrap()
        .last_hit
        .is_some_and(|(_, damage, blocked)| damage == 18 && !blocked));
}

#[test]
fn combat_enemies_damage_player_and_lethal_hit_resets_health_without_depletion() {
    let (mut world, mut game, player, _) = setup();
    world.damage(player, 95);
    for _ in 0..900 {
        step(&mut world, &mut game, 1);
        if game.traversal().unwrap().combat().unwrap().resets > 0 {
            break;
        }
    }
    assert!(game.traversal().unwrap().battle_reports() > 0);
    assert_eq!(game.traversal().unwrap().combat().unwrap().resets, 1);
    assert_eq!(hp(&world, player), 100);
    assert!(world.item(player).unwrap().depletion_response.is_some());
    step(&mut world, &mut game, 180);
    assert!(
        hp(&world, player) < 100,
        "enemies must resume attacking after recovery"
    );
}

#[test]
fn weapon_lab_post_is_a_stable_stack_of_dynamic_bodies() {
    let library = ModelLibrary::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/weapon-lab.json")).unwrap();
    let indices: Vec<_> = library.config.items.iter().enumerate().filter(|(_, i)| i.name.starts_with("strike-post")).map(|(i, _)| i).collect();
    assert_eq!(indices.len(), 5);
    let mut world = demo::world(&library).unwrap();
    let ids: Vec<_> = indices.iter().map(|&i| world.items()[i].id).collect();
    let mut game = demo::game(&library, &world).unwrap();
    step(&mut world, &mut game, 180);
    for (n, id) in ids.into_iter().enumerate() {
        let item = world.item(id).unwrap();
        assert_eq!(item.physics_body.as_ref().unwrap().kind, io_world::BodyKind::Dynamic);
        let p = item.transform.anchor;
        assert!((p.x - 10.55).abs() < 0.12 && (p.y - 9.8).abs() < 0.12 && (p.z - n as f32 * 0.4).abs() < 0.15, "stack segment {n} moved unexpectedly: {p:?}");
    }
}

#[test]
fn weapon_lab_swing_can_knock_the_stacked_post() {
    let mut library = ModelLibrary::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/weapon-lab.json")).unwrap();
    for item in library.config.items.iter_mut().filter(|i| i.name.starts_with("strike-post")) {
        item.position[0] = 9.35;
        item.position[1] = 9.45;
    }
    let indices: Vec<_> = library.config.items.iter().enumerate().filter(|(_, i)| i.name.starts_with("strike-post")).map(|(i, _)| i).collect();
    let mut world = demo::world(&library).unwrap();
    let ids: Vec<_> = indices.iter().map(|&i| world.items()[i].id).collect();
    let mut game = demo::game(&library, &world).unwrap();
    step(&mut world, &mut game, 30);
    let before: Vec<_> = ids.iter().map(|id| world.item(*id).unwrap().transform.anchor).collect();
    game.playground_command(&mut world, Input::Combat(CombatInput::WeaponAttack {
        horizontal: 1., distance: 0.7, moving: true,
    })).unwrap();
    step(&mut world, &mut game, 90);
    assert!(ids.iter().zip(before).any(|(id, p)| {
        let delta = world.item(*id).unwrap().transform.anchor - p;
        delta.dot(delta) > 0.0004
    }), "a sword swing should move at least one block in the lab stack");
}

#[test]
fn sword_swing_delivers_impulse_to_dynamic_post() {
    let mut library = ModelLibrary::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/weapon-lab.json")).unwrap();
    library.config.items.retain(|i| !i.name.starts_with("strike-post-"));
    let index = library.config.items.iter().position(|i| i.name == "strike-post").unwrap();
    let post = &mut library.config.items[index];
    post.position = [9.35, 9.45, 0.];
    post.scale = [0.3, 0.3, 2.2];
    post.physics_body = Some(crate::physics_config::BodyConfig::Dynamic {
        mass: 2., velocity: [0.; 3], angular_velocity: [0.; 3], gravity_scale: 0.,
        linear_damping: 0., angular_damping: 0.,
    });
    let collider = post.collider.as_mut().unwrap();
    collider.shape = crate::physics_config::ShapeConfig::Box { half_extents: [0.15, 0.15, 1.1] };
    collider.offset = [0.15, 0.15, 1.1];
    let mut world = demo::world(&library).unwrap();
    let post_id = world.items()[index].id;
    let mut game = demo::game(&library, &world).unwrap();
    step(&mut world, &mut game, 30);
    game.playground_command(&mut world, Input::Combat(CombatInput::WeaponAttack {
        horizontal: 1., distance: 0.7, moving: false,
    })).unwrap();
    let mut max_speed = 0_f32;
    for _ in 0..90 {
        step(&mut world, &mut game, 1);
        let velocity = world.item(post_id).unwrap().physics_body.as_ref().unwrap().velocity;
        max_speed = max_speed.max(velocity.dot(velocity).sqrt());
    }
    assert!(max_speed > 0.05, "sword must push the dynamic post, speed {max_speed}");
}

#[test]
fn sword_lab_post_changes_slash_and_final_blade_stays_outside_scenery() {
    use io_types::Vec3;
    let run = |with_post: bool| {
        let mut library = ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/dungeon/weapon-lab.json"),
        )
        .unwrap();
        {
            library.config.items.retain(|i| !i.name.starts_with("strike-post-"));
            let post = library.config.items.iter_mut().find(|i| i.name == "strike-post").unwrap();
            post.position = if with_post {
                [9.35, 9.45, 0.]
            } else {
                [17., 17., 0.]
            };
            post.scale = [0.3, 0.3, 2.2];
            post.physics_body = Some(crate::physics_config::BodyConfig::Static {});
            let collider = post.collider.as_mut().unwrap();
            collider.shape = crate::physics_config::ShapeConfig::Box { half_extents: [0.15, 0.15, 1.1] };
            collider.offset = [0.15, 0.15, 1.1];
        }
        let mut world = demo::world(&library).unwrap();
        let mut game = demo::game(&library, &world).unwrap();
        let player = game.traversal().unwrap().player();
        step(&mut world, &mut game, 30);
        let sword = world
            .items()
            .iter()
            .find(|i| i.joint_attachment.is_some())
            .unwrap()
            .id;
        game.playground_command(
            &mut world,
            Input::Combat(CombatInput::WeaponAttack {
                horizontal: 1.,
                distance: 0.7,
                moving: false,
            }),
        )
        .unwrap();
        let mut tips = Vec::new();
        for tick in 0..90 {
            step(&mut world, &mut game, 1);
            let transform = &world.item(sword).unwrap().transform;
            let grip = transform.anchor;
            let tip = grip + transform.rotation.rotate(Vec3::new(0., 0.9, 0.));
            assert!(
                io_world::cast_padded_segment(&world, player, grip, tip, 0.01)
                    .unwrap()
                    .is_none(),
                "final blade must not penetrate scenery tick={tick} grip={grip:?} tip={tip:?}"
            );
            tips.push(tip);
        }
        tips
    };
    let blocked = run(true);
    let free = run(false);
    assert!(
        blocked
            .iter()
            .zip(free)
            .any(|(a, b)| (*a - b).dot(*a - b) > 0.04),
        "post must visibly interrupt the slash"
    );
}

#[test]
fn sword_click_uses_displayed_reticle_side_even_when_mouse_is_stationary() {
    let sample = |x: f32| {
        let (mut app, _) = combat_scene_app("assets/dungeon/weapon-lab.json");
        assert!(app.game_action(6, 0, 0., 0.));
        for _ in 0..60 {
            app.update(1. / 60.);
        }
        assert!(app.game_action(15, 1, x, 0.));
        for _ in 0..10 {
            app.update(1. / 60.);
        }
        app.frame(1).unwrap();
        let reticle = app.combat_reticle().unwrap();
        assert!(app.game_action(14, 1, 0., 0.));
        let state = app
            .game()
            .traversal()
            .unwrap()
            .combat()
            .unwrap()
            .weapon_animation()
            .unwrap();
        (reticle.0, state.0)
    };
    let left = sample(-0.15);
    let right = sample(0.15);
    assert!(
        left.0 < 640. && right.0 > 640.,
        "fixtures must straddle screen center: {left:?} {right:?}"
    );
    assert_eq!(left.1, "stable_sword_inward_slash");
    assert_eq!(right.1, "stable_sword_outward_slash");
}

#[test]
fn sword_movement_selects_long_swing_and_reticle_distance_changes_speed() {
    use crate::{app::App, camera::Camera};
    let sample = |aim_x: f32, moving: bool| {
        let mut library = ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/dungeon/weapon-lab.json"),
        )
        .unwrap();
        move_post_away(&mut library);
        let library = Box::leak(Box::new(library));
        let world = demo::world(library).unwrap();
        let game = demo::game(library, &world).unwrap();
        let player = game.traversal().unwrap().player();
        let index = world.items().iter().position(|i| i.id == player).unwrap();
        let mut camera = Camera::new(world.item(player).unwrap().transform.anchor);
        camera.set_zoom(library.config.camera.zoom);
        camera.set_projection(library.config.camera.projection);
        camera.set_orbit_camera(library.config.camera.orbit);
        let mut app = App::with_world(world, camera, Some(index), library);
        app.set_test_game(game);
        assert!(app.game_action(6, 0, 0., 0.));
        for _ in 0..60 {
            app.update(1. / 60.);
        }
        assert!(app.game_action(15, 1, aim_x, 0.));
        for _ in 0..10 {
            app.update(1. / 60.);
        }
        app.frame(1).unwrap();
        assert!(
            app.combat_reticle().unwrap().0 > 640.,
            "aim sample must be right of center"
        );
        assert!(app.game_action(2, 0, if moving { 1. } else { 0. }, 0.));
        assert!(app.game_action(14, 1, 0., 0.));
        app.game()
            .traversal()
            .unwrap()
            .combat()
            .unwrap()
            .weapon_animation()
            .unwrap()
            .1
    };
    let near = sample(0.10, false);
    let far = sample(0.22, false);
    let moving = sample(0.22, true);
    assert!(
        far < near - 0.005,
        "farther reticle should advance swing sooner: near {near} far {far}"
    );
    assert!(
        far < moving - 0.05,
        "moving swing should advance more slowly: quick {far} moving {moving}"
    );
}

#[test]
fn sword_sideways_movement_overrides_opposite_reticle() {
    let sample = |strafe: f32| {
        let (mut app, _player) = combat_scene_app("assets/dungeon/weapon-lab.json");
        assert!(app.game_action(6, 0, 0., 0.));
        for _ in 0..60 {
            app.update(1. / 60.);
        }
        assert!(app.game_action(15, 1, 0.15, 0.));
        for _ in 0..10 {
            app.update(1. / 60.);
        }
        app.frame(1).unwrap();
        assert!(app.combat_reticle().unwrap().0 > 640.);
        assert!(app.game_action(2, 0, strafe, 0.));
        assert!(app.game_action(14, 1, 0., 0.));
        app.game()
            .traversal()
            .unwrap()
            .combat()
            .unwrap()
            .weapon_animation()
            .unwrap()
            .0
    };
    let left = sample(-1.);
    let right = sample(1.);
    assert_eq!(left, "stable_sword_inward_slash");
    assert_eq!(right, "stable_sword_outward_slash");
}

#[test]
fn weapon_lab_imports_sword_clips_and_preserves_original_clip_timing() {
    let library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/weapon-lab.json"),
    )
    .unwrap();
    let model = library
        .models
        .iter()
        .find(|m| m.clips().iter().any(|c| c.name() == "2hand_idle"))
        .unwrap();
    for (name, expected) in [
        ("running_in_place", 0.7),
        ("punching", 1.0333333),
        ("2hand_idle", 4.766_667),
        ("stable_sword_inward_slash", 2.2),
        ("stable_sword_outward_slash", 2.0333333),
    ] {
        let duration = model
            .clips()
            .iter()
            .find(|c| c.name() == name)
            .unwrap()
            .duration();
        assert!(
            (duration - expected).abs() < 0.025,
            "{name}: expected {expected}s, got {duration}s"
        );
    }
}

#[test]
fn weapon_swing_clips_drive_distinct_upper_body_poses() {
    use io_types::pose::PoseBuffer;
    let sample = |side: f32| {
        let mut library = ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/dungeon/weapon-lab.json"),
        )
        .unwrap();
        move_post_away(&mut library);
        let mut world = demo::world(&library).unwrap();
        let mut game = demo::game(&library, &world).unwrap();
        let player = game.traversal().unwrap().player();
        step(&mut world, &mut game, 60);
        game.playground_command(
            &mut world,
            Input::Combat(CombatInput::WeaponAttack {
                horizontal: side,
                distance: 0.3,
                moving: false,
            }),
        )
        .unwrap();
        step(&mut world, &mut game, 15);
        let publication = world.pose(player).unwrap();
        let skeleton = publication.skeleton().clone();
        let node = skeleton.node("mixamorig:LeftArm").unwrap();
        let mut pose = PoseBuffer::new(skeleton);
        let frame = publication.sample_into(1., &mut pose).unwrap();
        frame.locals()[node].rotation.xyzw()
    };
    let left = sample(-1.);
    let right = sample(1.);
    let dot = left
        .iter()
        .zip(right)
        .map(|(a, b)| a * b)
        .sum::<f32>()
        .abs();
    assert!(
        dot < 0.99,
        "both authored clips must produce distinct off-hand poses: {dot}"
    );
}

#[test]
fn village_battle_has_moving_residents_and_live_encounters_in_both_taverns() {
    for scene in ["village-battle.json", "medieval-village.json"] {
        for (x, side) in [(20., "west"), (76., "east")] {
            let mut library = ModelLibrary::load(
                &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("assets/dungeon").join(scene),
            )
            .unwrap();
            library.config.items.iter_mut().find(|i| i.name == "hero").unwrap().position =
                [x, 49., 0.];
            let resident_index = library.config.items.iter().position(|i| i.name == "villager-01").unwrap();
            let mut world = demo::world(&library).unwrap();
            let mut game = demo::game(&library, &world).unwrap();
            let player = game.traversal().unwrap().player();
            let body = world.item(player).unwrap().character_body.unwrap();
            assert!(
                io_world::character_supported_segment(
                    &world,
                    Some(player),
                    io_types::Vec3::new(x + 2., 39., 0.),
                    io_types::Vec3::new(x + 2., 44., 0.),
                    body,
                ),
                "{side} tavern entrance must be walkable"
            );
            let resident = world.items()[resident_index].id;
            let initial = world.item(resident).unwrap().transform.anchor;
            for _ in 0..600 {
                step(&mut world, &mut game, 1);
            }
            let moved = world.item(resident).unwrap().transform.anchor - initial;
            assert!(moved.dot(moved) > 0.25, "resident did not patrol in {side} scenario");
            let traversal = game.traversal().unwrap();
            assert!(
                traversal.battle_reports() > 0,
                "{side} enemies did not spot the player: {:?}",
                traversal.battle_diagnostics()
            );
            assert!(
                traversal.combat().unwrap().last_hit.is_some(),
                "{side} encounter did not land a hit"
            );
        }
    }
}
