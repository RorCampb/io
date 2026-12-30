use crate::{
    app::{Action, App},
    camera::Camera,
    demo,
    model::ModelLibrary,
};
use io_types::Vec3;

fn dodge_library(chance: f32, reaction: f32) -> ModelLibrary {
    let mut library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/dodge.json"),
    )
    .unwrap();
    let definition = library.config.traversal.as_mut().unwrap();
    definition.navigation.as_mut().unwrap().planning = io_traversal::PlanningMode::Inline;
    let settings = definition.battle.as_mut().unwrap().dodge.as_mut().unwrap();
    settings.chance = chance;
    settings.reaction_seconds = reaction;
    library
}

#[test]
fn dodge_drill_attempts_are_not_guaranteed_hits_or_guaranteed_escapes() {
    use io_playground::{DodgeOutcome as Outcome, DodgeReaction as Reaction};
    for (chance, reaction, expected_reaction, expected_outcome) in [
        (0., 0.22, Reaction::Hesitated, Outcome::Hit),
        (1., 0.22, Reaction::Dodging, Outcome::Escaped),
        (1., 0.95, Reaction::Dodging, Outcome::Hit),
        (1., 1.5, Reaction::TooLate, Outcome::Hit),
    ] {
        let library = dodge_library(chance, reaction);
        let mut world = demo::world(&library).unwrap();
        let mut game = demo::game(&library, &world).unwrap();
        for _ in 0..186 {
            game.step(&mut world, &[], 1. / 60.).unwrap();
        }
        let t = game.traversal().unwrap();
        let d = t.dodge_diagnostics()[0];
        assert_eq!(d.stats.attacks, 1);
        assert_eq!(d.stats.noticed, 1);
        assert_eq!(d.reaction, expected_reaction, "{d:?}");
        assert_eq!(d.outcome, expected_outcome, "{d:?}");
        assert!(t
            .battle_diagnostics()
            .iter()
            .all(|d| d.phase == io_playground::BattlePhase::Idle));
        for _ in 0..150 {
            game.step(&mut world, &[], 1. / 60.).unwrap();
        }
        let position = world.item(d.threat.target).unwrap().transform.anchor;
        assert!(
            (position - Vec3::new(50., 50., 0.)).dot(position - Vec3::new(50., 50., 0.)) < 0.02,
            "did not resume home objective: {position:?}"
        );
    }
}

#[test]
fn dodge_drill_respects_blocked_escape_directions() {
    let mut library = dodge_library(1., 0.22);
    for (name, x) in [("left", 48.8), ("right", 50.8)] {
        library.config.items.push(serde_json::from_value(serde_json::json!({
            "name": name, "asset": "stone", "position": [x, 48., 0.], "scale": [0.4, 4., 3.],
            "physics_body": {"type":"static"},
            "collider": {"shape":{"type":"box","half_extents":[0.2,2.,1.5]},"offset":[0.2,2.,1.5]}
        })).unwrap());
    }
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    for _ in 0..186 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    let d = game.traversal().unwrap().dodge_diagnostics()[0];
    assert_eq!(d.reaction, io_playground::DodgeReaction::NoSpace);
    assert_eq!(d.outcome, io_playground::DodgeOutcome::Hit);
    let delta = world.item(d.threat.target).unwrap().transform.anchor - Vec3::new(50., 50., 0.);
    assert!(delta.dot(delta) < 1e-8);
}

#[test]
fn dodge_drill_deduplicates_attack_ids_and_enforces_cooldown() {
    let mut library = dodge_library(1., 0.);
    let battle = library
        .config
        .traversal
        .as_mut()
        .unwrap()
        .battle
        .as_mut()
        .unwrap();
    battle.dodge.as_mut().unwrap().cooldown_seconds = 20.;
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    for _ in 0..186 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    let first = game.traversal().unwrap().dodge_diagnostics()[0];
    for _ in 0..50 {
        game.playground_command(&mut world, io_playground::Input::BattleThreat(first.threat))
            .unwrap();
    }
    assert_eq!(game.traversal().unwrap().dodge_stats().unwrap().attacks, 1);
    for _ in 0..240 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    let second = game.traversal().unwrap().dodge_diagnostics()[0];
    assert_eq!(second.threat.id, 2);
    assert_eq!(
        second.reaction,
        io_playground::DodgeReaction::Cooldown,
        "{second:?}"
    );
    assert_eq!(second.outcome, io_playground::DodgeOutcome::Hit);
    assert_eq!(second.stats.attempts, 1);
}

#[test]
fn dodge_drill_cannot_react_to_an_unseen_attacker() {
    let mut library = dodge_library(1., 0.);
    library.config.items.push(
        serde_json::from_value(serde_json::json!({
            "name":"sight-blocker", "asset":"stone", "position":[48.,52.,0.], "scale":[4.,1.,4.],
            "physics_body":{"type":"static"},
            "collider":{"shape":{"type":"box","half_extents":[2.,0.5,2.]},"offset":[2.,0.5,2.]}
        }))
        .unwrap(),
    );
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    for _ in 0..186 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    let d = game.traversal().unwrap().dodge_diagnostics()[0];
    assert_eq!(d.reaction, io_playground::DodgeReaction::Unnoticed);
    assert_eq!(d.stats.noticed, 0);
    assert_eq!(d.stats.attempts, 0);
    assert_eq!(d.outcome, io_playground::DodgeOutcome::Hit);
}

#[test]
fn dodge_drill_seeded_decisions_do_not_depend_on_tick_rate() {
    let mut outcomes = Vec::new();
    for hz in [30, 60, 144] {
        let library = dodge_library(0.7, 0.22);
        let mut world = demo::world(&library).unwrap();
        let mut game = demo::game(&library, &world).unwrap();
        let mut results = std::collections::BTreeMap::new();
        for _ in 0..hz * 20 {
            game.step(&mut world, &[], 1. / hz as f32).unwrap();
            for d in game.traversal().unwrap().dodge_diagnostics() {
                if d.outcome != io_playground::DodgeOutcome::Pending {
                    results.insert(d.threat.id, (d.reaction, d.outcome));
                }
            }
        }
        assert_eq!(results.len(), 5);
        assert!(results
            .values()
            .any(|(_, result)| *result == io_playground::DodgeOutcome::Hit));
        assert!(results
            .values()
            .any(|(_, result)| *result == io_playground::DodgeOutcome::Escaped));
        outcomes.push(results);
    }
    assert_eq!(outcomes[0], outcomes[1]);
    assert_eq!(outcomes[1], outcomes[2]);
}

fn battle_definition() -> io_playground::Definition {
    let scene: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/battle.json"),
        )
        .unwrap(),
    )
    .unwrap();
    serde_json::from_value(scene["traversal"].clone()).unwrap()
}

#[test]
fn locomotion_profiles_share_named_and_default_allocations_but_not_inline_overrides() {
    use std::sync::Arc;
    let mut definition = battle_definition();
    let guards = definition.locomotion_profiles["dungeon_guard"].clone();
    let agents = &mut definition.navigation.as_mut().unwrap().agents;
    agents[0].locomotion_profile = None;
    agents[1].locomotion_profile = None;
    let mut custom = guards.clone();
    custom.walk_speed = 3.1;
    agents[1].locomotion = Some(custom);
    let resolved = definition.resolve_locomotion().unwrap();
    assert!(Arc::ptr_eq(&resolved.default, &resolved.agents[0]));
    for actor in &resolved.agents[2..] {
        assert!(Arc::ptr_eq(actor, &resolved.agents[2]));
        assert_eq!(actor.walk_speed, guards.walk_speed);
    }
    assert!(!Arc::ptr_eq(&resolved.agents[1], &resolved.agents[2]));
    assert_eq!(resolved.agents[1].walk_speed, 3.1);
    assert_eq!(
        resolved.default.walk_speed,
        definition.locomotion.walk_speed
    );
    let independent_load = definition.resolve_locomotion().unwrap();
    assert!(!Arc::ptr_eq(&resolved.default, &independent_load.default));
}

#[test]
fn locomotion_profile_resolution_rejects_unknown_ambiguous_and_invalid_definitions() {
    let original = battle_definition();
    let mut unknown = original.clone();
    unknown.navigation.as_mut().unwrap().agents[0].locomotion_profile = Some("missing".into());
    assert!(unknown
        .resolve_locomotion()
        .unwrap_err()
        .contains("unknown locomotion profile"));
    let mut ambiguous = original.clone();
    ambiguous.navigation.as_mut().unwrap().agents[0].locomotion = Some(original.locomotion.clone());
    assert!(ambiguous.resolve_locomotion().unwrap_err().contains("OR"));
    let mut invalid = original.clone();
    invalid
        .locomotion_profiles
        .get_mut("dungeon_guard")
        .unwrap()
        .walk_speed = f32::NAN;
    assert!(invalid.resolve_locomotion().is_err());
    let mut bad_name = original.clone();
    bad_name
        .locomotion_profiles
        .insert(String::new(), original.locomotion.clone());
    assert!(bad_name.resolve_locomotion().is_err());
}

#[test]
fn stress_384_default_locomotion_is_one_shared_allocation() {
    let scene: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/stress-384.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let definition: io_playground::Definition =
        serde_json::from_value(scene["traversal"].clone()).unwrap();
    let resolved = definition.resolve_locomotion().unwrap();
    assert_eq!(resolved.agents.len(), 384);
    assert!(resolved
        .agents
        .iter()
        .all(|a| std::sync::Arc::ptr_eq(a, &resolved.default)));
}

#[test]
fn battle_slopes_match_render_geometry_and_support_uphill_and_downhill_movement() {
    let library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/battle.json"),
    )
    .unwrap();
    let world = demo::world(&library).unwrap();
    let terrain = world.terrain().unwrap();
    let origin = library.config.terrain.as_ref().unwrap().origin;
    let model = &library.models[library.names["battle-terrain"] as usize - 1];
    for vertex in model.vertices() {
        let p = vertex.position;
        let height = terrain
            .height(p.x + origin[0], p.y + origin[1])
            .unwrap_or_else(|| panic!("terrain vertex out of bounds: {p:?}, origin {origin:?}"));
        assert!(
            (height - p.z).abs() < 0.0001,
            "visual/physical terrain mismatch"
        );
    }
    for actor in world.items().iter().filter(|i| i.character_body.is_some()) {
        let shape = actor.character_body.unwrap();
        assert!(io_world::character_fits(
            &world,
            actor.id,
            actor.transform.anchor,
            shape
        ));
        assert!(
            io_world::character_support(
                &world,
                Some(actor.id),
                actor.transform.anchor,
                shape,
                io_world::SupportProbe::CONTACT,
            )
            .unwrap()
            .is_some(),
            "unsupported spawn {}",
            actor.id
        );
        for height in [shape.height, 1.15] {
            let shape = io_world::CharacterBody { height, ..shape };
            let mut position = Vec3::new(55., 56., 0.);
            for dy in [0.1, -0.1] {
                for _ in 0..240 {
                    let walk = io_world::walk_character(
                        &world,
                        Some(actor.id),
                        position,
                        Vec3::new(0., dy, 0.),
                        shape,
                    )
                    .unwrap();
                    assert!(
                        walk.reached && walk.support.is_some(),
                        "slope blocks {} at {position:?}",
                        actor.id
                    );
                    position = walk.position;
                }
                if dy > 0. {
                    assert!(position.z > 3.9, "did not climb the slope");
                } else {
                    assert!(position.z.abs() < 0.005, "did not return to level ground");
                }
            }
        }
    }
}

#[test]
fn battle_doorways_allow_uninterrupted_grounded_walks_in_both_directions() {
    let library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/battle.json"),
    )
    .unwrap();
    let world = demo::world(&library).unwrap();
    let game = demo::game(&library, &world).unwrap();
    let hero = game.traversal().unwrap().player();
    let guard = game.traversal().unwrap().battle_diagnostics()[0].actor;
    let doorway = |name: &str| {
        let p = library
            .config
            .portals
            .iter()
            .find(|p| p.name == name)
            .unwrap()
            .center;
        Vec3::new(p[0], p[1], 0.)
    };
    for actor in [hero, guard] {
        for height in [1.9, 1.15] {
            let mut shape = world.item(actor).unwrap().character_body.unwrap();
            shape.height = height;
            for (outside, inside) in [
                (
                    doorway("Outer Gate") + Vec3::new(0., 1.5, 0.),
                    doorway("Hall Gate") - Vec3::new(0., 2., 0.),
                ),
                (
                    doorway("Side Door") + Vec3::new(2.5, 0., 0.),
                    doorway("Side Door") - Vec3::new(2., 0., 0.),
                ),
            ] {
                for (start, end) in [(outside, inside), (inside, outside)] {
                    let delta = end - start;
                    let count = (delta.dot(delta).sqrt() / 0.04).ceil() as u32;
                    let step = delta.scaled(1. / count as f32);
                    let mut position = start;
                    for _ in 0..count {
                        let walk =
                            io_world::walk_character(&world, Some(actor), position, step, shape)
                                .unwrap();
                        assert!(
                            walk.reached,
                            "doorway blocks actor {actor}, height {height}, at {position:?}"
                        );
                        assert!(walk.support.is_some());
                        assert!(
                            walk.position.z.abs() < 0.005,
                            "doorway must be flush with floor"
                        );
                        position = walk.position;
                    }
                    assert!((position - end).dot(position - end).sqrt() < 0.01);
                }
            }
        }
    }
}

#[test]
fn battle_radio_uses_reported_observations_without_granting_sight_and_forgets_hidden_target() {
    let mut library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/battle.json"),
    )
    .unwrap();
    library
        .config
        .traversal
        .as_mut()
        .unwrap()
        .navigation
        .as_mut()
        .unwrap()
        .planning = io_traversal::PlanningMode::Inline;
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    for _ in 0..60 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    assert!(game
        .traversal()
        .unwrap()
        .battle_diagnostics()
        .iter()
        .all(|d| d.phase == io_playground::BattlePhase::Idle));
    let player = game.traversal().unwrap().player();
    let guard = game.traversal().unwrap().battle_diagnostics()[0].actor;
    let reveal = world.item(guard).unwrap().transform.anchor + Vec3::new(0., 2., 0.);
    assert!(world.set_pose_3d(player, reveal, Default::default()));
    let mut reported_without_sight = false;
    for _ in 0..180 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
        let t = game.traversal().unwrap();
        reported_without_sight |= t.battle_diagnostics().iter().any(|d| {
            matches!(
                d.source,
                Some(io_playground::ObservationSource::Reported { .. })
            ) && t
                .observations()
                .iter()
                .any(|o| o.observer() == d.actor && o.evidence() == 0. && o.attention() == 0.)
        });
    }
    assert!(
        reported_without_sight,
        "radio should alert a guard without injecting visual awareness"
    );
    assert!(game.traversal().unwrap().battle_reports() > 0);
    let domain = library
        .config
        .traversal
        .as_ref()
        .unwrap()
        .navigation
        .as_ref()
        .unwrap()
        .domain;
    let mut hiding_place = Vec3::new(
        domain.origin[0] + 3.,
        domain.origin[1] + domain.size[1] - 4.,
        0.,
    );
    hiding_place.z = world
        .terrain()
        .unwrap()
        .height(hiding_place.x, hiding_place.y)
        .unwrap();
    hiding_place = io_world::character_support(
        &world,
        Some(player),
        hiding_place,
        world.item(player).unwrap().character_body.unwrap(),
        io_world::SupportProbe::new(0.5, 0.5).unwrap(),
    )
    .unwrap()
    .unwrap()
    .anchor;
    assert!(world.set_pose_3d(player, hiding_place, Default::default()));
    for _ in 0..900 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    for d in game.traversal().unwrap().battle_diagnostics() {
        assert_eq!(d.phase, io_playground::BattlePhase::Idle, "{d:?}");
        assert!(
            d.last_seen.is_none(),
            "radio must not keep rebroadcasting old sightings as fresh"
        );
    }
}

#[test]
fn stress_market_ramps_are_connected_walkable_geometry() {
    let library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/stress-16.json"),
    )
    .unwrap();
    let world = demo::world(&library).unwrap();
    let game = demo::game(&library, &world).unwrap();
    let id = game.traversal().unwrap().navigation_status()[0].0;
    let actor = world.item(id).unwrap();
    let mut position = actor.transform.anchor;
    for dx in [0.2, -0.2] {
        let mut peak = 0_f32;
        for _ in 0..240 {
            let walk = io_world::walk_character(
                &world,
                Some(id),
                position,
                Vec3::new(dx, 0., 0.),
                actor.character_body.unwrap(),
            )
            .unwrap();
            assert!(walk.reached, "ramp blocked at {position:?}: {walk:?}");
            position = walk.position;
            peak = peak.max(position.z);
        }
        assert!(peak > 1.99, "did not reach the deck");
        assert!(position.z.abs() < 0.01, "did not descend: {position:?}");
    }
}

#[test]
fn stress_district_loads_large_population_with_valid_spawns_and_bounded_grid() {
    for (name, count) in [("stress-256.json", 256), ("stress-384.json", 384)] {
        let library = ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("assets/dungeon")
                .join(name),
        )
        .unwrap();
        let world = demo::world(&library).unwrap();
        let game = demo::game(&library, &world).unwrap();
        assert_eq!(game.traversal().unwrap().navigation_status().len(), count);
        for item in world.items().iter().filter(|i| i.character_body.is_some()) {
            let p = item.transform.anchor;
            assert!(
                io_world::character_segment_clear(
                    &world,
                    Some(item.id),
                    p,
                    p,
                    item.character_body.unwrap()
                ),
                "invalid spawn {} {p:?}",
                item.id
            );
            assert!(
                io_world::character_support(
                    &world,
                    Some(item.id),
                    p,
                    item.character_body.unwrap(),
                    io_world::SupportProbe::CONTACT
                )
                .unwrap()
                .is_some(),
                "unsupported {}",
                item.id
            );
        }
    }
}

fn guard_library() -> ModelLibrary {
    let mut library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/guards.json"),
    )
    .unwrap();
    // Accelerated deterministic behavior tests; background scheduling has paced tests.
    library
        .config
        .traversal
        .as_mut()
        .unwrap()
        .navigation
        .as_mut()
        .unwrap()
        .planning = io_traversal::PlanningMode::Inline;
    library
}

#[test]
#[ignore = "Manual release-mode CPU timing probe; not a timing assertion or GPU FPS test"]
fn guards_stair_cpu_probe() {
    for (name, npcs, moving, start) in [
        ("idle-no-ai", false, false, [2., 2., 0.]),
        ("push-stair-no-ai", false, true, [3.64, 2., 0.]),
        ("push-stair-with-ai", true, true, [3.64, 2., 0.]),
    ] {
        let mut library = guard_library();
        let definition = library.config.traversal.as_mut().unwrap();
        definition.barrier_cycle = None;
        if !npcs {
            definition.observations.clear();
            definition.navigation.as_mut().unwrap().agents.clear();
            library
                .config
                .items
                .retain(|i| i.name != "jumper" && i.name != "walker");
        }
        library
            .config
            .items
            .iter_mut()
            .find(|i| i.name == "hero")
            .unwrap()
            .position = start;
        let mut world = demo::world(&library).unwrap();
        let mut game = demo::game(&library, &world).unwrap();
        if moving {
            game.playground_command(
                &mut world,
                io_playground::Command::Move { x: 1., y: 0. }.into(),
            )
            .unwrap();
        }
        let mut ms = Vec::new();
        for _ in 0..600 {
            let start = std::time::Instant::now();
            game.step(&mut world, &[], 1. / 60.).unwrap();
            ms.push(start.elapsed().as_secs_f64() * 1000.);
        }
        ms.sort_by(f64::total_cmp);
        eprintln!(
            "CPU {name}: mean {:.3}ms p95 {:.3}ms max {:.3}ms",
            ms.iter().sum::<f64>() / ms.len() as f64,
            ms[569],
            ms[599]
        );
    }
}

#[test]
fn guards_use_independent_capabilities_to_cross_the_same_course() {
    guards_cross_course(io_traversal::PlanningMode::Inline);
}

#[test]
fn background_guards_execute_stairs_jump_and_bridge_without_penetration() {
    guards_cross_course(io_traversal::PlanningMode::Background);
}

fn guards_cross_course(mode: io_traversal::PlanningMode) {
    let mut library = guard_library();
    let definition = library.config.traversal.as_mut().unwrap();
    definition.navigation.as_mut().unwrap().planning = mode;
    definition.observations.clear();
    definition.barrier_cycle = None;
    for agent in &mut definition.navigation.as_mut().unwrap().agents {
        agent.pursuit = None;
        agent.on_arrival = io_playground::OnArrival::Stop;
    }
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    let ids: Vec<_> = game
        .traversal()
        .unwrap()
        .navigation_status()
        .iter()
        .map(|v| v.0)
        .collect();
    let mut jumped = false;
    let mut bridge = false;
    let mut stairs = [false; 2];
    let mut crossing = Vec3::default();
    // Debug providers can be substantially slower than simulated time, especially
    // while the whole workspace suite runs concurrently. Allow the worker wall time.
    let limit = if mode == io_traversal::PlanningMode::Background {
        60_000
    } else {
        7200
    };
    for _ in 0..limit {
        game.step(&mut world, &[], 1. / 60.).unwrap();
        if mode == io_traversal::PlanningMode::Background {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for (n, id) in ids.iter().enumerate() {
            let i = world.item(*id).unwrap();
            let p = i.transform.anchor;
            assert!(
                io_world::character_segment_clear(
                    &world,
                    Some(*id),
                    p,
                    p,
                    i.character_body.unwrap()
                ),
                "penetration {id} {p:?}"
            );
            stairs[n] |= p.x > 4. && p.x < 8. && p.z > 0.2;
            if n == 0 {
                jumped |= p.x > 12. && p.x < 13. && p.y < 6. && p.z > 1.5;
            } else {
                if p.x > 12. && p.x < 13. {
                    crossing = p;
                }
                bridge |= p.x > 12. && p.x < 13. && p.y >= 7.999;
                assert!(p.z < 1.05, "non-jumper jumped {p:?}");
            }
        }
        if game
            .traversal()
            .unwrap()
            .navigation_status()
            .iter()
            .all(|v| v.1 == io_traversal::NavigationStatus::Arrived)
        {
            break;
        }
    }
    let diagnostics = game.traversal().unwrap().diagnostics();
    assert!(
        diagnostics
            .iter()
            .all(|d| d.feedback.status == io_traversal::NavigationStatus::Arrived),
        "{diagnostics:?}"
    );
    assert!(
        jumped && bridge && stairs == [true, true],
        "jump {jumped} bridge {bridge} stairs {stairs:?}, crossing {crossing:?}"
    );
}

#[test]
fn guards_remember_elevated_sightings_reacquire_and_eventually_resume_patrol() {
    use io_playground::PursuitPhase;
    let mut library = guard_library();
    let d = library.config.traversal.as_mut().unwrap();
    d.barrier_cycle = None;
    for track in &mut d.observations {
        track.vision.range = 6.;
        track.vision.fov_degrees = 360.;
    }
    for npc in &mut d.navigation.as_mut().unwrap().agents {
        npc.pursuit.as_mut().unwrap().settings.notice_attention = 0.05;
    }
    for i in &mut library.config.items {
        if i.name == "hero" {
            i.position = [10.75, 5., 1.];
        }
        if i.name == "jumper" {
            i.position = [8., 5., 1.];
            i.yaw_degrees = 90.;
        }
    }
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    let hero = game.traversal().unwrap().player();
    for _ in 0..30 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    let t = game.traversal().unwrap();
    assert_eq!(t.pursuit_status()[0].1, PursuitPhase::Chase);
    assert_eq!(
        t.pursuit_status()[1].1,
        PursuitPhase::Patrol,
        "awareness must not be shared"
    );
    let old_ticket = t.diagnostics()[0].feedback.ticket;
    assert!(world.set_pose(hero, Vec3::new(27., 1., 0.), 0.));
    game.step(&mut world, &[], 1. / 60.).unwrap();
    assert!(game.traversal().unwrap().observations()[0].attention() > 0.);
    assert!(game.traversal().unwrap().observations()[0]
        .contact()
        .is_none());
    for _ in 0..60 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    let t = game.traversal().unwrap();
    assert_eq!(t.pursuit_status()[0].1, PursuitPhase::Search);
    let debug = &t.diagnostics()[0];
    let Some(io_traversal::NavigationGoal::Position(p)) = debug.goal else {
        panic!("{debug:?}");
    };
    assert!(
        (p.z - 1.).abs() < 0.01 && p.x < 13.,
        "search lost last-seen layer {p:?}"
    );
    assert!(debug.feedback.ticket.revision > old_ticket.revision);
    let before_reacquire = debug.feedback.ticket;
    assert!(world.set_pose(hero, Vec3::new(10.75, 3.8, 1.), 0.));
    for _ in 0..60 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    let t = game.traversal().unwrap();
    assert!(matches!(
        t.pursuit_status()[0].1,
        PursuitPhase::Chase | PursuitPhase::Tagged
    ));
    assert!(t.diagnostics()[0].feedback.ticket.revision > before_reacquire.revision);
    assert!(world.set_pose(hero, Vec3::new(27., 1., 0.), 0.));
    let mut returned = false;
    for _ in 0..1500 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
        if game.traversal().unwrap().pursuit_status()[0].1 == PursuitPhase::Patrol {
            returned = true;
            break;
        }
    }
    assert!(returned);
}

#[test]
fn guards_replan_when_a_blocked_bridge_reopens() {
    let mut library = guard_library();
    let d = library.config.traversal.as_mut().unwrap();
    d.observations.clear();
    d.barrier_cycle = None;
    // One guard isolates topology invalidation from transient actor avoidance.
    d.navigation
        .as_mut()
        .unwrap()
        .agents
        .retain(|a| a.item == "walker");
    d.navigation.as_mut().unwrap().agents[0].pursuit = None;
    d.navigation.as_mut().unwrap().agents[0].on_arrival = io_playground::OnArrival::Stop;
    library.config.items.retain(|i| i.name != "jumper");
    let shutter = library
        .config
        .items
        .iter()
        .position(|i| i.name == "shutter")
        .unwrap();
    library.config.items[shutter].position[2] = 1.;
    let mut world = demo::world(&library).unwrap();
    let barrier = world.items()[shutter].id;
    let mut game = demo::game(&library, &world).unwrap();
    for _ in 0..900 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    assert_eq!(
        game.traversal().unwrap().navigation_status()[0].1,
        io_traversal::NavigationStatus::Unreachable
    );
    let revision = world.navigation_revision();
    assert!(world.set_kinematic_target(
        barrier,
        Vec3::new(12., 8., 5.),
        io_types::Rotation::default()
    ));
    for _ in 0..6000 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
        if game.traversal().unwrap().navigation_status()[0].1
            == io_traversal::NavigationStatus::Arrived
        {
            break;
        }
    }
    assert!(world.navigation_revision() > revision);
    assert_eq!(
        game.traversal().unwrap().navigation_status()[0].1,
        io_traversal::NavigationStatus::Arrived
    );
}

#[test]
fn guards_barrier_defers_closing_when_player_occupies_it() {
    let mut library = guard_library();
    let d = library.config.traversal.as_mut().unwrap();
    d.barrier_cycle.as_mut().unwrap().interval_seconds = 2.;
    d.observations.clear();
    d.navigation.as_mut().unwrap().agents.clear();
    let shutter = library
        .config
        .items
        .iter()
        .position(|i| i.name == "shutter")
        .unwrap();
    let mut world = demo::world(&library).unwrap();
    let barrier = world.items()[shutter].id;
    let mut game = demo::game(&library, &world).unwrap();
    let hero = game.traversal().unwrap().player();
    assert!(world.set_pose(hero, Vec3::new(12.5, 9., 1.), 0.));
    for _ in 0..180 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    assert!((world.item(barrier).unwrap().transform.anchor.z - 5.).abs() < 0.01);
    assert!(world.set_pose(hero, Vec3::new(25., 2., 0.), 0.));
    for _ in 0..3 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    assert!(
        (world.item(barrier).unwrap().transform.anchor.z - 1.).abs() < 0.01,
        "barrier {:?}",
        world.item(barrier).unwrap()
    );
}

fn athletics_demo() -> (ModelLibrary, io_world::World, crate::game::Game) {
    let mut library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/athletics.json"),
    )
    .unwrap();
    library
        .config
        .traversal
        .as_mut()
        .unwrap()
        .navigation
        .as_mut()
        .unwrap()
        .planning = io_traversal::PlanningMode::Inline;
    let world = demo::world(&library).unwrap();
    let game = demo::game(&library, &world).unwrap();
    (library, world, game)
}

#[test]
fn athletics_npc_discovers_stairs_jump_and_detour_in_both_directions() {
    let (_, mut world, mut game) = athletics_demo();
    let id = game.traversal().unwrap().navigation_status()[0].0;
    let mut east = false;
    let mut airborne = false;
    let mut stair_up = false;
    let mut stair_down = false;
    let mut detour = false;
    let mut returned = false;
    for _ in 0..3600 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
        let item = world.item(id).unwrap();
        let p = item.transform.anchor;
        assert!(
            io_world::character_segment_clear(&world, Some(id), p, p, item.character_body.unwrap()),
            "penetration {p:?}"
        );
        if p.x > 25.9 {
            east = true;
        }
        airborne |= p.x > 12. && p.x < 13. && p.z > 1.5;
        let feedback = game.traversal().unwrap().athletics_feedback().unwrap()[0];
        stair_up |= p.x > 4.
            && p.x < 8.
            && p.z > 0.2
            && p.z < 0.9
            && feedback.motion == io_playground::Motion::Walk;
        stair_down |= p.x > 17.
            && p.x < 20.
            && p.z > 0.2
            && p.z < 0.9
            && feedback.motion == io_playground::Motion::Walk;
        detour |= p.x > 22. && p.x < 23. && p.y > 4.3;
        if east && p.x < 2.1 {
            returned = true;
            break;
        }
    }
    assert!(east && returned && airborne && stair_up && stair_down && detour,
        "east={east} returned={returned} airborne={airborne} stairs={stair_up}/{stair_down} detour={detour}, final={:?}, status={:?}",
        world.item(id).unwrap().transform.anchor,game.traversal().unwrap().navigation_status());
}

fn navigation_demo() -> (ModelLibrary, io_world::World, crate::game::Game) {
    let library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/navigation.json"),
    )
    .unwrap();
    let world = demo::world(&library).unwrap();
    let game = demo::game(&library, &world).unwrap();
    (library, world, game)
}

#[test]
fn hillside_village_terrain_and_navigation_support_real_actors() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/dungeon/hillside-village.json");
    let mut library = ModelLibrary::load(&path).unwrap();
    assert_eq!(library.config.simulation.tick_hz(), 144);
    assert!(
        !library.textures.is_empty(),
        "village must retain its material images"
    );
    let config = library.config.terrain.as_ref().unwrap();
    let (min, max) = config.heights.iter().fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(a, b), &h| (a.min(h), b.max(h)),
    );
    assert!(max - min > 4., "the ground should contain a meaningful slope");
    let terrain_id = library.names["terrain"] as usize - 1;
    let max_x = (config.width - 1) as f32 * config.spacing + config.origin[0];
    let max_y = (config.depth - 1) as f32 * config.spacing + config.origin[1];
    let mut world = demo::world(&library).unwrap();
    let terrain = world.terrain().unwrap();
    assert!(config.width as f32 * config.spacing >= 576. && config.depth as f32 * config.spacing >= 512.);
    assert!(library.config.assets.iter().any(|asset| asset.vegetation));
    for name in ["breeze-grass-horizon-lod", "breeze-grass-patch-0-lod", "short-field-grass-horizon-lod"] {
        let appearance = library.appearance(library.appearance_names[name]).unwrap();
        assert_eq!(appearance.states[0].variants.len(), 2);
        let low = &appearance.states[0].variants[1];
        assert!(library.config.assets[low.mesh_id as usize-1].vegetation);
        assert!(library.mesh(low.mesh_id).unwrap().indices().len()<library.mesh(appearance.base_mesh).unwrap().indices().len());
    }
    assert!(library.foliage.values().map(|batch|batch.instances.len()).sum::<usize>() > 10_000);
    let hero_index = library.config.items.iter().position(|item| item.name == "hero").unwrap();
    let target = library.config.camera.target;
    let mut camera = crate::camera::Camera::new(Vec3::new(target[0],target[1],target[2]));
    camera.set_zoom(library.config.camera.zoom);
    let mut frame = crate::projection::Frame::default();
    frame.build(&world,&camera,1,&library,1.,&[hero_index],false).unwrap();
    assert!(frame.instances.iter().any(|instance| library.config.assets[instance.model_id as usize-1].vegetation));
    assert!(frame.shadow_instances.iter().all(|instance| !library.config.assets[instance.model_id as usize-1].vegetation));
    assert!(frame.grass_grid[1024..].iter().any(|entry| (entry[0]-world.items()[hero_index].transform.anchor.x).abs()<0.01));
    for vertex in library.models[terrain_id].vertices() {
        let p = vertex.position;
        assert!(p.x >= -0.0001 && p.x <= max_x + 0.0001 && p.y >= -0.0001 && p.y <= max_y + 0.0001);
        assert!(
            (terrain.height(p.x.clamp(0., max_x), p.y.clamp(0., max_y)).unwrap() - p.z).abs()
                < 0.0001,
            "render and physical terrain differ at {p:?}"
        );
    }
    for actor in world.items().iter().filter(|i| i.character_body.is_some()) {
        assert!(
            io_world::character_support(
                &world,
                Some(actor.id),
                actor.transform.anchor,
                actor.character_body.unwrap(),
                io_world::SupportProbe::CONTACT,
            )
            .unwrap()
            .is_some(),
            "actor {} must start supported", actor.id
        );
    }
    // Exercise actual world queries, planning and motor movement without relying
    // on a background worker's wall-clock scheduling in this deterministic test.
    let navigation = library
        .config
        .traversal
        .as_mut()
        .unwrap()
        .navigation
        .as_mut()
        .unwrap();
    assert_eq!(navigation.agents.len(), 90);
    navigation.planning = io_traversal::PlanningMode::Inline;
    navigation
        .agents
        .retain(|a| a.item == "villager-01" || a.item == "villager-09");
    let mut game = demo::game(&library, &world).unwrap();
    let starts: Vec<_> = game
        .traversal()
        .unwrap()
        .navigation_status()
        .iter()
        .map(|(id, _, _)| (*id, world.item(*id).unwrap().transform.anchor))
        .collect();
    assert_eq!(starts.len(), 2);
    for _ in 0..720 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    for (id, start) in starts {
        let position = world.item(id).unwrap().transform.anchor;
        assert!(
            (position - start).dot(position - start) > 4.,
            "actor {id} did not move: {position:?}"
        );
        assert!(
            (position.z - start.z).abs() > 0.1,
            "actor {id} did not traverse the slope"
        );
    }
}

#[test]
fn navigation_scout_enters_passage_and_chamber_without_rendering() {
    use io_traversal::NavigationStatus;
    let (_, mut world, mut game) = navigation_demo();
    let id = game.traversal().unwrap().navigation_status()[0].0;
    let mut crouched = false;
    for _ in 0..2400 {
        // No render-visible items: plugin activation owns this simulation.
        game.step(&mut world, &[], 1. / 60.).unwrap();
        crouched |= world.item(id).unwrap().character_body.unwrap().height < 1.5;
        if game.traversal().unwrap().navigation_status()[0].1 == NavigationStatus::Arrived {
            break;
        }
    }
    let status = game.traversal().unwrap().navigation_status();
    let actor = world.item(id).unwrap();
    assert_eq!(
        status[0].1,
        NavigationStatus::Arrived,
        "position {:?}, status {status:?}",
        actor.transform.anchor
    );
    assert!(crouched);
    assert!(actor.transform.anchor.y < 37.02);
    assert!(actor.character_body.unwrap().height > 1.5);
    assert_eq!(
        world.space_location(id),
        Some(io_world::SpaceLocation::Interior(io_world::InteriorId(1)))
    );
    assert!(actor.simulated_ticks > 300);
    assert!(status[0].2 > 2);
}

#[test]
fn navigation_rejects_impossible_capability_without_pushing_into_walls() {
    use io_traversal::NavigationStatus;
    let (mut library, mut world, _) = navigation_demo();
    library
        .config
        .traversal
        .as_mut()
        .unwrap()
        .navigation
        .as_mut()
        .unwrap()
        .agents[0]
        .can_crouch = false;
    let mut game = demo::game(&library, &world).unwrap();
    let id = game.traversal().unwrap().navigation_status()[0].0;
    let start = world.item(id).unwrap().transform.anchor;
    for _ in 0..600 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    assert_eq!(
        game.traversal().unwrap().navigation_status()[0].1,
        NavigationStatus::Unreachable
    );
    let end = world.item(id).unwrap().transform.anchor;
    assert!((start - end).dot(start - end) < 0.0001);
}

#[test]
fn navigation_config_rejects_typos_and_unresolved_actors() {
    let text = include_str!("../assets/dungeon/navigation.json");
    assert!(serde_json::from_str::<crate::config::SceneConfig>(
        &text.replace("can_crouch", "can_crouhc")
    )
    .is_err());
    assert!(serde_json::from_str::<crate::config::SceneConfig>(
        &text.replace("walk_speed", "walk_spead")
    )
    .is_err());
    let (mut library, world, _) = navigation_demo();
    library
        .config
        .traversal
        .as_mut()
        .unwrap()
        .navigation
        .as_mut()
        .unwrap()
        .agents[0]
        .item = "missing".into();
    assert!(demo::game(&library, &world)
        .unwrap_err()
        .contains("unknown traversal actor"));
}

#[test]
fn navigation_approaches_an_occupied_goal_and_recovers_without_geometry_invalidation() {
    use io_traversal::NavigationStatus;
    let (_, mut world, mut game) = navigation_demo();
    let player = game.traversal().unwrap().player();
    assert!(world.set_pose(player, Vec3::new(50., 37., 0.), 0.));
    let revision = world.navigation_revision();
    for _ in 0..300 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
    }
    assert_eq!(
        game.traversal().unwrap().navigation_status()[0].1,
        NavigationStatus::Following
    );
    assert!(world.set_pose(player, Vec3::new(54., 60., 0.), 0.));
    assert_eq!(revision, world.navigation_revision());
    for _ in 0..3000 {
        game.step(&mut world, &[], 1. / 60.).unwrap();
        if game.traversal().unwrap().navigation_status()[0].1 == NavigationStatus::Arrived {
            break;
        }
    }
    assert_eq!(
        game.traversal().unwrap().navigation_status()[0].1,
        NavigationStatus::Arrived
    );
}

#[test]
fn navigation_planning_budget_is_shared_and_fair_between_agents() {
    let (mut library, _, _) = navigation_demo();
    let mut data: serde_json::Value =
        serde_json::from_str(include_str!("../assets/dungeon/navigation.json")).unwrap();
    let mut npc = data["items"].as_array().unwrap().last().unwrap().clone();
    npc["name"] = "second".into();
    npc["position"] = serde_json::json!([52, 60, 0]);
    data["items"].as_array_mut().unwrap().push(npc);
    data["traversal"]["navigation"]["agents"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "item":"second", "goal":[52,38,0]
        }));
    library.config = serde_json::from_value(data).unwrap();
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    for _ in 0..20 {
        let before = game
            .traversal()
            .unwrap()
            .navigation_stats()
            .unwrap()
            .expanded;
        game.step(&mut world, &[], 1. / 60.).unwrap();
        let after = game
            .traversal()
            .unwrap()
            .navigation_stats()
            .unwrap()
            .expanded;
        assert!(after - before <= 12);
    }
    let status = game.traversal().unwrap().navigation_status();
    assert_eq!(status.len(), 2);
    assert!(status
        .iter()
        .all(|(id, _, known)| *known > 0 && world.item(*id).unwrap().simulated_ticks == 20));
}

fn app() -> App {
    let library = Box::leak(Box::new(
        ModelLibrary::load(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/entry.json"),
        )
        .unwrap(),
    ));
    let world = demo::world(library).unwrap();
    let game = demo::game(library, &world).unwrap();
    let player = game.traversal().unwrap().player();
    let index = world.items().iter().position(|i| i.id == player).unwrap();
    let mut camera =
        Camera::new(world.item(player).unwrap().transform.anchor + Vec3::new(0., 0., 1.));
    camera.set_zoom(library.config.camera.zoom);
    camera.set_projection(library.config.camera.projection);
    camera.set_orbit_camera(library.config.camera.orbit);
    camera.set_interior_camera(library.config.camera.interior);
    let mut app = App::with_world(world, camera, Some(index), library);
    app.set_test_game(game);
    app
}
#[test]
#[ignore = "Known overhead clearance regression; user deferred overhead behavior while fixing wall sliding"]
fn stationary_overhead_orbit_never_dives_toward_actor_in_dungeon() {
    let a = app();
    let player = a.game().traversal().unwrap().player();
    for target in [
        Vec3::new(50., 58., 1.33),
        Vec3::new(50., 46., 0.805),
        Vec3::new(50., 37., 1.33),
    ] {
        for yaw in [0., 0.7, 1.8, 3.] {
            let mut camera = a.camera(1).unwrap().clone();
            camera.set_target(target);
            let (current_yaw, current_pitch, _) = camera.capture_rig();
            camera.orbit(yaw - current_yaw.to_radians(), -current_pitch.to_radians());
            camera.resolve_orbit(a.world(), Vec3::default(), Some(player), 0.);
            let initial = 1. / camera.view().convergence;
            for _ in 0..240 {
                camera.orbit_around(a.world(), Some(player), 0., 0.02);
                camera.resolve_orbit(a.world(), Vec3::default(), Some(player), 1. / 60.);
                let distance = 1. / camera.view().convergence;
                assert!(
                    distance >= initial - 0.003,
                    "overhead dive at {target:?}/{yaw}: {initial} -> {distance}"
                );
            }
        }
    }
}
#[test]
fn jogging_and_abdomen_pivot_follow_the_existing_character_components() {
    let mut a = app();
    a.update(0.25);
    let player = a.game().traversal().unwrap().player();
    let start = a.world().item(player).unwrap().transform.anchor;
    assert!((a.camera(1).unwrap().target().z - start.z - 1.33).abs() < 1e-4);
    let (right, _, _) = a.camera(1).unwrap().basis();
    a.game_action(2, 0, right.y, -right.x);
    for _ in 0..60 {
        a.update(1. / 60.);
    }
    let item = a.world().item(player).unwrap();
    assert!((item.transform.anchor.y - start.y - 3.4).abs() < 0.01);
    a.game_action(2, 0, 0., 0.);
    a.game_action(12, 1, 0., 0.);
    a.update(0.25);
    let item = a.world().item(player).unwrap();
    assert!((a.camera(1).unwrap().target().z - item.transform.anchor.z - 0.805).abs() < 1e-4);
}
#[test]
fn dungeon_orbit_retains_angles_lens_and_zoom_intent_across_interiors() {
    let mut a = app();
    let player = a.game().traversal().unwrap().player();
    let move_ticks = |a: &mut App, n, forward: f32| {
        for _ in 0..n {
            let camera = a.camera(1).unwrap();
            let (right, _, _) = camera.basis();
            assert!(a.game_action(2, 0, -right.y * forward, right.x * forward));
            a.update(1. / 60.);
        }
    };
    move_ticks(&mut a, 300, 1.);
    assert!(a.game_action(12, 1, 0., 0.));
    move_ticks(&mut a, 260, 1.);
    assert!(a.game_action(2, 0, 0., 0.));
    for _ in 0..120 {
        a.update(1. / 60.);
    }
    let camera = a.camera(1).unwrap();
    let view = camera.view();
    let distance = 1. / view.convergence;
    let (_, pitch, _) = camera.capture_rig();
    assert!((pitch - 35.26439).abs() < 0.001);
    assert!((2. * (view.half_height * view.convergence).atan().to_degrees() - 45.).abs() < 0.001);
    let before = camera.basis().2;
    assert!(a.dispatch(Action::Orbit {
        yaw: 0.03,
        pitch: 0.
    }));
    a.update(1. / 60.);
    let after = a.camera(1).unwrap().basis().2;
    let (by, _) = crate::camera_steering::angles(before);
    let (ay, _) = crate::camera_steering::angles(after);
    assert!((ay - by - 0.03).abs() < 0.001);
    assert!(a.dispatch(Action::Zoom { steps: -20. }));
    for _ in 0..120 {
        a.update(1. / 60.);
    }
    let view = a.camera(1).unwrap().view();
    assert!(
        (1. / view.convergence - distance).abs() < 0.1,
        "zoom-out is blocked by the ceiling, not converted to FOV or elevation"
    );
    let eye = view.target + view.forward.scaled(1. / view.convergence);
    assert_eq!(
        io_world::cast_sphere(a.world(), view.target, eye, 0.12, Some(player)).unwrap(),
        1.
    );
    move_ticks(&mut a, 800, -1.);
    assert!(a.world().item(player).unwrap().transform.anchor.y > 56.);
    assert!(a.game_action(2, 0, 0., 0.));
    assert!(a.game_action(12, 0, 0., 0.));
    for _ in 0..120 {
        a.update(1. / 60.);
    }
    assert!(
        1. / a.camera(1).unwrap().view().convergence > 20.,
        "exit should recover the preferred distance"
    );
}
#[test]
fn dungeon_controls_crossfade_jump_crouch_and_retain_worker_contracts() {
    let mut a = app();
    let id = a.game().traversal().unwrap().player();
    a.update(0.25);
    let first = a.frame(1).unwrap().joint_matrices.clone();
    assert!(a.game_action(2, 0, 0., 1.));
    for _ in 0..30 {
        a.update(1. / 60.);
    }
    assert_ne!(a.frame(1).unwrap().joint_matrices, first);
    assert!(a.game_action(2, 0, 0., 0.));
    assert!(a.game_action(4, 0, 0., 0.));
    a.update(0.2);
    assert!(a.world().item(id).unwrap().transform.anchor.z > 0.3);
    for _ in 0..80 {
        a.update(1. / 60.);
    }
    assert!(a.game_action(12, 1, 0., 0.));
    a.update(0.25);
    assert!(a.game().traversal().unwrap().crouched());
    assert!(a.dispatch(Action::Orbit {
        yaw: 0.3,
        pitch: 0.1
    }));
    assert!(!a.game_action(12, 2, 0., 0.));
    let mut a = a.into_threaded().unwrap();
    assert!(a.game_action(12, 0, 0., 0.));
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.update(0.005);
        if !a.game().traversal().unwrap().crouched() {
            return;
        }
    }
    panic!("worker did not publish stance release");
}

#[test]
fn grid_village_lighting_demo_loads_and_composes_with_traversal() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/dungeon/grid-village-lighting-demo.json");
    let mut library = ModelLibrary::load(&path).unwrap();
    let definition = library.config.traversal.as_mut().unwrap();
    definition.lighting.as_mut().unwrap().presets[1].duration_seconds = 0.25;
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    let initial = world.lighting().ambient();
    game.playground_command(&mut world, io_playground::Input::Lighting(
        io_playground::io_lighting::Command::Trigger(2))).unwrap();
    for _ in 0..20 { game.step(&mut world, &[], 1. / 60.).unwrap(); }
    assert_ne!(world.lighting().ambient(), initial);
    assert!((world.lighting().ambient()[0] - 0.065).abs() < 1e-5);
}

#[test]
fn village_life_player_can_enter_every_building() {
    let library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/village-life.json"),
    )
    .unwrap();
    let world = demo::world(&library).unwrap();
    let game = demo::game(&library, &world).unwrap();
    let body = world
        .item(game.traversal().unwrap().player())
        .unwrap()
        .character_body
        .unwrap();
    let mut entrances = 0;
    for door in library.config.items.iter().filter(|i| i.name.ends_with("-door")) {
        entrances += 1;
        let [x, y, z] = door.position;
        let (s, c) = door.yaw_degrees.to_radians().sin_cos();
        // Sweep the full standing body across the threshold and into the room.
        for side in [-0.4, 0., 0.4] {
            let at = |d: f32| Vec3::new(x + c * side - s * d, y + s * side + c * d, z + 0.001);
            assert!(
                io_world::character_segment_clear(&world, None, at(-1.5), at(3.5), body),
                "{} blocked at offset {side}",
                door.name
            );
        }
    }
    assert_eq!(entrances, 12);
    let village = library.config.traversal.as_ref().unwrap().village_life.as_ref().unwrap();
    for resident in &village.residents {
        let h = resident.home.as_ref().unwrap();
        let at = |[x, y, z]: [f32; 3]| Vec3::new(x, y, z + 0.001);
        for (start, end) in [(h.aisle, h.behind), (h.behind, h.seat), (h.foot, h.bed)] {
            assert!(
                io_world::character_segment_clear(&world, None, at(start), at(end), body),
                "{} cannot reach {end:?} from {start:?}",
                resident.name
            );
        }
    }
}

#[test]
fn village_life_uses_real_walkers_jobs_and_reciprocal_conversations() {
    use std::collections::BTreeSet;
    let mut library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/village-life.json"),
    )
    .unwrap();
    let def = library.config.traversal.as_mut().unwrap();
    let profiles = def.resolve_locomotion().unwrap();
    for profile in profiles.agents.iter().chain([&profiles.default]) {
        let clip = &profile.clips[&io_playground::Motion::Walk];
        assert_eq!(clip.clip, "village_walk");
        assert!((clip.speed * 1.620324 / 0.95 - profile.walk_speed).abs() < 0.001);
    }
    let nav = def.navigation.as_mut().unwrap();
    nav.planning = io_traversal::PlanningMode::Inline;
    assert!(nav
        .agents
        .iter()
        .all(|a| matches!(a.on_arrival, io_playground::OnArrival::Stop)));
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    let mut workers = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    let mut strolled = BTreeSet::new();
    let mut replied = false;
    let mut faced = false;
    let mut speakers = BTreeSet::new();
    let block = |p: Vec3| ((p.x / 64.) as i32, (p.y / 64.) as i32);
    let start = game
        .traversal()
        .unwrap()
        .village_life()
        .unwrap()
        .residents()
        .map(|r| (r.actor, world.item(r.actor).unwrap().transform.anchor))
        .collect::<std::collections::BTreeMap<_, _>>();
    let body = world
        .item(game.traversal().unwrap().player())
        .unwrap()
        .character_body
        .unwrap();
    let life = library
        .config
        .traversal
        .as_ref()
        .unwrap()
        .village_life
        .as_ref()
        .unwrap();
    for vendor in life.residents.iter().filter(|r| r.vendor) {
        let [x, y, z] = vendor.counter;
        assert!(
            io_world::character_space_fits(&world, Vec3::new(x, y, z + 0.001), body),
            "{} has no room for a customer",
            vendor.name
        );
    }
    let mut crossed = BTreeSet::new();
    let mut idled = BTreeSet::new();
    let mut blocks = std::collections::BTreeMap::new();
    for &v in start.values() {
        *blocks.entry(block(v)).or_insert(0) += 1;
    }
    assert_eq!(blocks.len(), 5);
    assert!(blocks.values().all(|&n| n == 10));
    let player = world.item(game.traversal().unwrap().player()).unwrap();
    let mesh = library
        .appearance(player.renderable.as_ref().unwrap().appearance_id)
        .unwrap()
        .base_mesh;
    let talk = library
        .mesh(mesh)
        .unwrap()
        .clips()
        .iter()
        .position(|clip| clip.name() == "village_talk")
        .unwrap();
    let mut seated = BTreeSet::new();
    let mut gestures = 0;
    let mut bonds = false;
    let mut congregation = 0;
    let mut offered = BTreeSet::new();
    let mut credited = BTreeSet::new();
    let mut changed_by_chat = false;
    let mut witnessed = false;
    let mut relayed = false;
    let mut answered = false;
    let mut checked = 0;
    let mut opted_in = BTreeSet::new();
    let mut listened = BTreeSet::new();
    let mut stayed_at_work = BTreeSet::new();
    let mut lines = BTreeSet::new();
    let mut work_peak = 0;
    let schedule = life.schedule.as_ref().unwrap();
    let night = schedule.overnight.as_ref().unwrap();
    let hz = library.config.simulation.tick_hz() as usize;
    assert_eq!(hz, 144);
    let work_end = (schedule.morning_seconds + schedule.afternoon_seconds) as usize * hz;
    let day_ticks = work_end + (schedule.gathering_seconds + schedule.sermon_seconds
        + night.supper_seconds + night.night_seconds) as usize * hz;
    let mut ate = BTreeSet::new();
    let mut slept = BTreeSet::new();
    let mut households = BTreeSet::new();
    for tick in 0..(day_ticks + hz) {
        game.step(&mut world, &[], 1. / hz as f32).unwrap();
        if (tick + 1) % (hz / 2) != 0 {
            continue;
        }
        let t = game.traversal().unwrap();
        let sim = t.village_life().unwrap();
        let residents = sim.residents().collect::<Vec<_>>();
        if sim.day() == 1 {
            for event in &sim.news()[checked..] {
                assert!(event.audience.contains(&event.speaker));
                assert!(event.learned.iter().all(|n| event.audience.contains(n)));
                assert!(event.line.is_ascii() && event.line.len() <= 47);
                witnessed |= event.tag == "attendance" && event.learned.len() > 1;
                if let Some(index) = event.reply_to {
                    let first = &sim.news()[index];
                    assert_eq!(first.partner, Some(event.speaker));
                    answered |= !first.path.is_empty() && first.id == event.id;
                }
                if !event.path.is_empty() {
                    assert_eq!(event.path.last(), Some(&event.speaker));
                    relayed |= !event.learned.is_empty();
                }
            }
            checked = sim.news().len();
        }
        for event in sim.faith_events() {
            assert!(event.after.iter().all(|&d| d <= 100));
            if event.topic == "sermon" {
                assert!(event.minute >= 19 * 60 + 29);
                credited.insert(event.temple);
            } else {
                changed_by_chat |= event.before != event.after;
            }
        }
        assert_eq!(residents.len(), 50);
        if sim.phase() == io_playground::life::Phase::Afternoon {
            work_peak = work_peak.max(residents.iter().filter(|r| r.working).count());
        }
        for k in 0..sim.temples().len() {
            if let Some(line) = sim.sermon_line(k) {
                lines.insert((k, line.to_owned()));
            }
        }
        if sim.phase() == io_playground::life::Phase::Sermon {
            congregation = congregation.max(residents.iter().filter(|r| r.listening).count());
            for r in &residents {
                if r.listening {
                    assert!(r.attending && !r.walking && r.partner.is_none());
                    listened.insert(r.actor);
                    let anim = world.item(r.actor).unwrap().animation.as_ref().unwrap();
                    if !anim.transitioning() {
                        let clip = library.mesh(mesh).unwrap().clips()[anim.clip()].name();
                        if life.schedule.as_ref().unwrap().seated_clips.iter().any(|c| c == clip) {
                            seated.insert(clip);
                        }
                    }
                } else if r.working && r.job != io_playground::life::Job::Priestess {
                    stayed_at_work.insert(r.actor);
                }
            }
        }
        let diagnostics = t.diagnostics();
        let mut stalls = BTreeSet::new();
        assert_eq!(residents.iter().filter(|r| r.vendor).count(), 6);
        for r in &residents {
            let pos = world.item(r.actor).unwrap().transform.anchor;
            let diag = diagnostics.iter().find(|d| d.actor == r.actor).unwrap();
            if r.friendship > 0 {
                bonds = true;
            }
            let animation = world.item(r.actor).unwrap().animation.as_ref().unwrap();
            if animation.clip() == talk && !animation.transitioning() {
                assert!(r.social && r.speech.is_some());
                gestures += 1;
            }
            let clip = library.mesh(mesh).unwrap().clips()[animation.clip()].name();
            if r.walking && [650, 715].contains(&((tick + 1) / hz)) && (tick+1)%hz == 0 {
                eprintln!("late {} {} {:?} goal {:?} {:?}", r.name, r.activity, pos, diag.goal, diag.feedback.status);
            }
            if sim.phase() == io_playground::life::Phase::Supper {
                if !animation.transitioning() && schedule.seated_clips.iter().any(|c| c == clip) {
                    ate.insert(r.name.to_owned());
                }
                if let Some(other) = r.partner {
                    let house = |actor| {
                        let n = residents.iter().position(|v| v.actor == actor).unwrap();
                        &life.residents[n].home.as_ref().unwrap().house
                    };
                    assert_eq!(house(r.actor), house(other));
                    assert!(r.social);
                    households.insert(house(other).clone());
                }
            }
            if sim.phase() == io_playground::life::Phase::Night {
                assert!(r.partner.is_none());
                if !animation.transitioning() && clip == night.sleep_clip {
                    assert_eq!(r.activity, "Sleeping");
                    slept.insert(r.name.to_owned());
                }
            }
            if r.attending {
                assert!(sim.phase().service() && !r.in_combat && !r.working);
                assert_ne!(r.job, io_playground::life::Job::Priestess);
                offered.insert(r.temple.unwrap());
                opted_in.insert(r.actor);
            }
            if r.vendor && tick < work_end - 1 {
                assert!(
                    !r.walking && !r.in_combat && diag.goal.is_none(),
                    "{}",
                    r.name
                );
                assert_eq!((pos.x, pos.y), (start[&r.actor].x, start[&r.actor].y));
                stalls.insert(block(pos));
            } else if r.idle {
                assert!(diag.goal.is_none() && diag.route.is_empty());
                if tick > hz * 20 {
                    idled.insert(r.actor);
                }
            } else if block(pos) != block(start[&r.actor]) {
                crossed.insert(r.actor);
            }
            if r.working {
                workers.insert(r.actor);
            }
            if r.activity == "Strolling" {
                strolled.insert(r.actor);
            }
            if let Some(other) = r.partner {
                let peer = residents.iter().find(|p| p.actor == other).unwrap();
                assert_eq!(peer.partner, Some(r.actor));
                assert_ne!(r.speech.is_some(), peer.speech.is_some());
                let a = world.item(r.actor).unwrap().transform;
                let b = world.item(other).unwrap().transform;
                let d = b.anchor - a.anchor;
                assert!(d.dot(d) < 9.);
                let toward =
                    |rotation: io_types::Rotation| rotation.rotate(Vec3::new(0., -1., 0.)).dot(d);
                faced |= toward(a.rotation) > 0.8 && toward(b.rotation) < -0.8;
                pairs.insert((r.actor.min(other), r.actor.max(other)));
                if r.speech.is_some() {
                    replied |= speakers.contains(&(other, r.actor));
                    speakers.insert((r.actor, other));
                }
            }
        }
        if tick < work_end - 1 {
            assert_eq!(stalls.len(), 5);
        }
        if (tick + 1) % (10 * hz) == 0 {
            eprintln!(
                "{}s {:?} jobs {} pairs {} strolls {} busy {} gathered {} {:?} {}",
                (tick + 1) / hz,
                sim.counts(),
                workers.len(),
                pairs.len(),
                strolled.len(),
                residents.iter().filter(|r| r.working).count(),
                residents
                    .iter()
                    .filter(|r| r.attending && !r.walking)
                    .count(),
                sim.phase(),
                gestures
            );
        }
    }
    let counts = game.traversal().unwrap().village_life().unwrap().counts();
    let names: BTreeSet<_> = life.residents.iter().map(|p| p.name.clone()).collect();
    eprintln!("{} seated, {} homes talked, {} slept", ate.len(), households.len(), slept.len());
    assert_eq!(ate, names);
    assert_eq!(households.len(), 10);
    assert_eq!(slept, names);
    assert!(workers.len() >= 10 && strolled.len() >= 4 && pairs.len() >= 5);
    assert!(replied && faced);
    assert!(witnessed && relayed && answered);

    assert_eq!(game.traversal().unwrap().village_life().unwrap().day(), 2);
    let temples = &life.schedule.as_ref().unwrap().temples;
    assert_eq!(temples.len(), 2);
    for (k, t) in temples.iter().enumerate() {
        assert!(t.sermon.iter().all(|line| lines.contains(&(k, line.clone()))));
    }
    eprintln!(
        "{} chose the sermon, {} listened, {} peak, {} worked during sermon",
        opted_in.len(),
        listened.len(),
        congregation,
        stayed_at_work.len()
    );
    assert!(
        bonds && gestures > 0 && work_peak >= 35,
        "peak workers {work_peak}, bonds {bonds}, gestures {gestures}"
    );
    assert!((1..48).contains(&opted_in.len()));
    assert!(congregation > 0 && changed_by_chat);
    assert_eq!(offered.len(), 2);
    assert_eq!(credited, offered);
    assert_eq!(seated, BTreeSet::from(["village_sit", "village_sit_2"]));
    assert_eq!(listened, opted_in, "a willing resident missed the service");
    assert!(!stayed_at_work.is_empty());
    eprintln!(
        "{} idle residents, {} crossed blocks",
        idled.len(),
        crossed.len()
    );
    assert!(idled.len() >= 2 && crossed.len() >= 2);
    assert!(counts.produced >= 10 && counts.tips > 0 && counts.visits > 0 && counts.exchanges > 0);
}

#[test]
fn village_life_same_clock_different_devotion_changes_the_decision() {
    use io_playground::{
        life::{Job, Phase},
        Input,
    };
    let mut library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/village-life.json"),
    )
    .unwrap();
    let def = library.config.traversal.as_mut().unwrap();
    def.navigation.as_mut().unwrap().planning = io_traversal::PlanningMode::Inline;
    let residents = &mut def.village_life.as_mut().unwrap().residents;
    for r in residents.iter_mut() {
        for practice in r.faiths.values_mut() {
            practice.devotion = 0;
            practice.priestess_affinity = 0;
        }
    }
    let mut results = vec![];
    for devotion in [0, 100] {
        let def = library.config.traversal.as_mut().unwrap();
        let profiles = &mut def.village_life.as_mut().unwrap().residents;
        for r in profiles.iter_mut() {
            for practice in r.faiths.values_mut() {
                practice.devotion = devotion;
            }
        }
        let mut world = demo::world(&library).unwrap();
        let mut game = demo::game(&library, &world).unwrap();
        for phase in [Phase::Afternoon, Phase::Gathering] {
            game.playground_command(&mut world, Input::AdvanceVillagePhase)
                .unwrap();
            game.step(&mut world, &[], 1. / 60.).unwrap();
            let sim = game.traversal().unwrap().village_life().unwrap();
            assert_eq!(sim.phase(), phase);
            if phase == Phase::Afternoon {
                assert!(!sim.residents().any(|r| r.attending));
            }
        }
        let sim = game.traversal().unwrap().village_life().unwrap();
        assert!(sim
            .residents()
            .all(|r| !r.attending || r.job != Job::Priestess));
        results.push(sim.residents().filter(|r| r.attending).count());
    }
    assert_eq!(results[0], 0);
    assert!(results[1] > 0);
}

#[test]
fn village_life_vendor_yields_to_battle_and_returns_to_the_stall() {
    let mut library = ModelLibrary::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/dungeon/village-life.json"),
    )
    .unwrap();
    let def = library.config.traversal.as_mut().unwrap();
    def.navigation.as_mut().unwrap().planning = io_traversal::PlanningMode::Inline;
    let vendor = &def.village_life.as_ref().unwrap().residents[0];
    let mut fixture = battle_definition();
    let mut battle = fixture.battle.take().unwrap();
    battle.members.truncate(1);
    battle.members[0].item = vendor.item.clone();
    battle.memory_seconds = 3.;
    def.battle = Some(battle);
    let mut sight = fixture.observations.remove(0);
    sight.observer = vendor.item.clone();
    sight.vision.fov_degrees = 360.;
    sight.vision.range = 9.;
    sight.notice_attention = 0.1;
    def.observations.push(sight);
    let mut world = demo::world(&library).unwrap();
    let mut game = demo::game(&library, &world).unwrap();
    let t = game.traversal().unwrap();
    let actor = t.village_life().unwrap().residents().next().unwrap().actor;
    let player = t.player();
    let home = world.item(actor).unwrap().transform.anchor;
    let away = world.item(player).unwrap().transform.anchor;
    let mut fought = false;
    for tick in 0..(24 * 60) {
        if tick == 60 {
            assert!(world.set_pose(player, home + Vec3::new(1., -5., 0.5), 0.));
        }
        if tick == 6 * 60 {
            assert!(world.set_pose(player, away, 0.));
        }
        game.step(&mut world, &[], 1. / 60.).unwrap();
        let t = game.traversal().unwrap();
        let r = t.village_life().unwrap().residents().next().unwrap();
        let d = world.item(actor).unwrap().transform.anchor - home;
        if r.in_combat {
            assert!(!r.working && r.partner.is_none());
            fought |= d.dot(d) > 1.;
        }
        if tick < 60 || tick == 24 * 60 - 1 {
            assert!(!r.in_combat && d.dot(d) < 0.2, "{} {:?}", r.activity, d);
        }
    }
    assert!(fought);
}
