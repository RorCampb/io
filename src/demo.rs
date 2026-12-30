#![forbid(unsafe_code)]
use crate::config::EffectConfig;
use crate::model::ModelLibrary;
use io_types::{AppearanceId, Vec3};
use io_world::{
    AnimationEvent, AnimationEvents, AnimationState, ColorMode, Damage, DepletionAnimation,
    DepletionResponse, Durability, EffectKind, Item, Occupancy, PathMotion, Renderable, Space,
    Transform, World,
};
use std::collections::HashMap;

fn vec(v: [f32; 3]) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}
pub fn game(library: &ModelLibrary, world: &World) -> Result<crate::game::Game, String> {
    game_with_village(library, world, None)
}

pub(crate) fn game_with_village(
    library: &ModelLibrary,
    world: &World,
    region: Option<&io_playground::life::UnloadedVillage>,
) -> Result<crate::game::Game, String> {
    if let Some(def) = &library.config.traversal {
        let bind = |name: &str, settings: &io_locomotion::Locomotion| -> Result<_, String> {
            let index = library
                .config
                .items
                .iter()
                .position(|i| i.name == name)
                .ok_or_else(|| format!("unknown traversal actor: {name}"))?;
            let player = world.items()[index].id;
            let renderable = world.items()[index]
                .renderable
                .as_ref()
                .ok_or("traversal requires character model")?;
            let appearance = library
                .appearance(renderable.appearance_id)
                .ok_or("unknown traversal appearance")?;
            let model = library
                .mesh(appearance.base_mesh)
                .ok_or("unknown traversal mesh")?;
            if model.joint_count() == 0 {
                return Err("traversal requires a rigged model".into());
            }
            let clips: std::collections::BTreeMap<_, _> = settings
                .clips
                .iter()
                .map(|(state, c)| {
                    let (index, clip) = model
                        .clips()
                        .iter()
                        .enumerate()
                        .find(|(_, v)| v.name() == c.clip)
                        .ok_or_else(|| format!("unknown traversal clip {}", c.clip))?;
                    Ok((*state, (index, f64::from(clip.duration()))))
                })
                .collect::<Result<_, String>>()?;
            Ok((player, clips, model))
        };
        let definitions = def.resolve_locomotion()?;
        let (player, clips, _) = bind(&def.player, &definitions.default)?;
        let player = io_locomotion::Motor::from_shared(definitions.default, player, clips, world)?;
        let mut agents = Vec::new();
        let mut resident_clips = std::collections::BTreeMap::new();
        if let Some(navigation) = &def.navigation {
            for (npc, settings) in navigation.agents.iter().zip(definitions.agents) {
                let (actor, clips, model) = bind(&npc.item, &settings)?;
                if let Some(schedule) = def.village_life.as_ref().filter(|life|
                    life.residents.iter().any(|r| r.item == npc.item)
                ).and_then(|life| life.schedule.as_ref()) {
                    let talk = model.clips().iter().position(|clip| clip.name() == schedule.talk_clip)
                        .ok_or_else(|| format!("missing speech clip for {}", npc.item))?;
                    let seats = &schedule.seated_clips;
                    let seated = if seats.is_empty() {
                        None
                    } else {
                        let name = &seats[agents.len() % seats.len()];
                        Some(model.clips().iter().position(|clip| clip.name() == name)
                            .ok_or_else(|| format!("missing seated clip {name} for {}", npc.item))?)
                    };
                    let sleep = schedule.overnight.as_ref().map(|night| {
                        model.clips().iter().position(|clip| clip.name() == night.sleep_clip)
                            .ok_or_else(|| format!("missing sleep clip for {}", npc.item))
                    }).transpose()?;
                    resident_clips.insert(actor, io_playground::life::ResidentClips {
                        idle: clips[&io_locomotion::Motion::Idle].0, talk, seated, sleep,
                    });
                }
                agents.push(io_playground::NpcBinding {
                    steering: npc.steering,
                    motor: io_locomotion::Motor::from_shared(settings, actor, clips, world)?,
                    goal: vec(npc.goal),
                    can_crouch: npc.can_crouch,
                    familiar_points: npc.familiar_points.iter().copied().map(vec).collect(),
                    on_arrival: npc.on_arrival.clone(),
                    pursuit: npc
                        .pursuit
                        .as_ref()
                        .map(|p| {
                            let target = library
                                .config
                                .items
                                .iter()
                                .position(|i| i.name == p.target)
                                .map(|i| world.items()[i].id)
                                .ok_or_else(|| format!("unknown pursuit target: {}", p.target))?;
                            Ok::<_, String>(io_playground::PursuitBinding {
                                target,
                                settings: p.settings,
                            })
                        })
                        .transpose()?,
                });
            }
        }
        let observations = def
            .observations
            .iter()
            .map(|spec| {
                let resolve = |name: &str| {
                    library
                        .config
                        .items
                        .iter()
                        .position(|i| i.name == name)
                        .map(|i| world.items()[i].id)
                        .ok_or_else(|| format!("unknown observation actor: {name}"))
                };
                Ok(io_playground::ObservationBinding {
                    observer: resolve(&spec.observer)?,
                    target: resolve(&spec.target)?,
                    label: spec.observer.clone(),
                    vision: spec.vision,
                    notice_attention: spec.notice_attention,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut plugin =
            io_playground::Traversal::with_player_motor(def.clone(), player, agents, world)?
                .with_observations(observations, world)?;
        if !resident_clips.is_empty() { plugin = plugin.with_village_clips(&resident_clips)?; }
        if let Some(region) = region {
            plugin = plugin.with_resumed_village(region, world)?;
        }
        let barriers = def
            .barriers()
            .map(|barrier| {
                let index = library
                    .config
                    .items
                    .iter()
                    .position(|i| i.name == barrier.item)
                    .ok_or("unknown playground barrier")?;
                Ok(world.items()[index].id)
            })
            .collect::<Result<Vec<_>, String>>()?;
        plugin = plugin.with_barriers(&barriers, world)?;
        if let Some(settings) = def.combat.clone().or_else(|| def.battle.as_ref().and_then(|b| b.combat.clone())) {
            let actor_mesh = |name: &str| {
                let index = library.config.items.iter().position(|i| i.name == name)
                    .ok_or_else(|| format!("unknown combat item {name}"))?;
                let item = &world.items()[index];
                let appearance = item.renderable.as_ref()
                    .and_then(|r| library.appearance(r.appearance_id))
                    .ok_or_else(|| format!("missing combat appearance for {name}"))?;
                Ok::<_, String>((item.id, appearance.base_mesh))
            };
            let weapon = settings.weapon.as_ref().map(|w| actor_mesh(&w.item)).transpose()?;
            let names = std::iter::once(def.player.as_str())
                .chain(def.battle.iter().flat_map(|b| b.members.iter().map(|m| m.item.as_str())));
            let bindings = names.map(|name| {
                let (actor, mesh) = actor_mesh(name)?;
                let weapon_mesh = weapon.filter(|_| name == def.player).map(|(_, mesh)| mesh);
                library.combat_binding(actor, mesh, weapon_mesh, &settings)
                    .map_err(|error| format!("combat actor {name}: {error}"))
            }).collect::<Result<Vec<_>, String>>()?;
            plugin = plugin.with_combat(settings, bindings, world)?;
            if let Some((item, _)) = weapon {
                plugin = plugin.with_weapon(item, world)?;
            }
        }
        let session =
            io_game::Session::register(plugin, world).map_err(|e| format!("traversal: {e:?}"))?;
        return Ok(crate::game::Game::Traversal {
            session: Box::new(session),
            inactive: Default::default(),
        });
    }
    if let Some(definition) = &library.config.exploration {
        let names = library
            .config
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.name.clone(), i as u64 + 1))
            .collect();
        let plugin = io_village::Village::new(definition.clone(), world, names)?;
        return io_game::Session::register(plugin, world)
            .map(crate::game::Game::Village)
            .map_err(|e| format!("village registration: {e:?}"));
    }
    match &library.config.game {
        Some(definition) => {
            let names = library
                .config
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| (item.name.clone(), i as u64 + 1))
                .collect();
            io_encounter::register(definition.clone(), world, &names)
                .map(crate::game::Game::Encounter)
        }
        None => Ok(crate::game::Game::default()),
    }
}
pub fn world(library: &ModelLibrary) -> Result<World, String> {
    world_with_reactions(library).map(|(world, _)| world)
}
pub fn world_with_reactions(
    library: &ModelLibrary,
) -> Result<(World, Option<crate::reaction_demo::Presentation>), String> {
    let mut world = base_world(library)?;
    let reactions = library
        .config
        .physical_reactions
        .as_ref()
        .map(|definition| crate::reaction_demo::install_definition(library, &mut world, definition))
        .transpose()?;
    Ok((world, reactions))
}
pub(crate) fn scene_item_id(index:usize)->u64 { index as u64 + 1 }

fn base_world(library: &ModelLibrary) -> Result<World, String> {
    let config = &library.config;
    let origin = vec(config.origin);
    let mut names = HashMap::new();
    for (index, spec) in config.items.iter().enumerate() {
        if names.insert(spec.name.as_str(), scene_item_id(index)).is_some() {
            return Err(format!("duplicate item: {}", spec.name));
        }
    }
    let mut items = Vec::new();
    for spec in &config.items {
        let appearance_id = match (&spec.asset, &spec.appearance) {
            (Some(asset), None) => AppearanceId(
                *library
                    .names
                    .get(asset)
                    .ok_or_else(|| format!("unknown asset: {asset}"))?,
            ),
            (None, Some(name)) => *library
                .appearance_names
                .get(name)
                .ok_or_else(|| format!("unknown appearance: {name}"))?,
            _ => {
                return Err(format!(
                    "item {} needs exactly one asset or appearance",
                    spec.name
                ))
            }
        };
        let appearance = library.appearance(appearance_id).unwrap();
        let model = library.mesh(appearance.base_mesh).unwrap();
        let state_id = |name: &str| {
            appearance
                .state_names
                .get(name)
                .copied()
                .ok_or_else(|| format!("item {}: unknown visual state: {name}", spec.name))
        };
        if !spec.yaw_degrees.is_finite()
            || spec.position.iter().any(|v| !v.is_finite())
            || spec.scale.iter().any(|v| !v.is_finite() || *v <= 0.)
            || spec.tint.iter().any(|v| !v.is_finite() || *v < 0.)
        {
            return Err(format!("invalid transform/color: {}", spec.name));
        }
        let mut item = Item {
            character_body: spec
                .character_body
                .as_ref()
                .map(|g| g.resolve())
                .transpose()?,
            physics_body: spec
                .physics_body
                .as_ref()
                .map(|b| b.resolve())
                .transpose()?,
            collider: spec.collider.as_ref().map(|c| c.resolve()).transpose()?,
            id: scene_item_id(items.len()),
            transform: Transform::new(
                origin + vec(spec.position),
                vec(spec.scale),
                spec.yaw_degrees.to_radians(),
            )?,
            occupancy: Occupancy {
                local_bounds: appearance.occupancy_bounds,
            },
            renderable: Some(Renderable {
                skeleton: if model.joint_count() == 0 {
                    None
                } else {
                    Some(model.skeleton().map_err(|e| e.to_string())?.id())
                },
                appearance_id,
                visual_state: state_id(spec.visual_state.as_deref().unwrap_or("default"))?,
                visual_state_count: appearance.states.len() as u32,
                local_bounds: appearance.render_bounds,
                tint: spec.tint,
                color_mode: ColorMode::Tint,
            }),
            // Flat version-1 scenes keep their existing health/death defaults.
            // These are adapter policy, not intrinsic Item capabilities.
            durability: Some(Durability::new(spec.health, spec.health.max(100))?),
            depletion_response: Some(DepletionResponse {
                stop_motion: true,
                visual_state: spec
                    .on_death_visual_state
                    .as_deref()
                    .map(state_id)
                    .transpose()?,
                animation: DepletionAnimation::Freeze,
            }),
            ..Item::default()
        };
        if let Some(batch)=library.foliage.get(&item.id) {
            item.occupancy.local_bounds=batch.bounds;
            item.renderable.as_mut().unwrap().local_bounds=batch.bounds;
        }
        if let Some(motion) = &spec.motion {
            let route = motion.route.iter().map(|p| origin + vec(*p)).collect();
            let path = PathMotion::new(route, motion.speed, motion.start_distance)
                .ok_or_else(|| format!("invalid route: {}", spec.name))?;
            let (anchor, yaw) = path.pose();
            item.transform.anchor = anchor;
            item.transform.rotation = io_types::Rotation::yaw(yaw)?;
            item.motion = Some(path);
        }
        if let Some(rotation) = spec.rotation_xyzw {
            if spec.yaw_degrees != 0. || spec.motion.is_some() {
                return Err(
                    "rotation_xyzw cannot be combined with nonzero yaw or route movement".into(),
                );
            }
            item.transform.rotation = io_types::Rotation::from_xyzw(rotation)?;
        }
        if let Some(animation) = &spec.animation {
            let clip = model
                .clips()
                .iter()
                .position(|c| c.name() == animation.clip)
                .ok_or_else(|| format!("unknown clip: {}", animation.clip))?;
            if !animation.speed.is_finite() || animation.speed < 0. {
                return Err("invalid animation speed".into());
            }
            let mut state = AnimationState::looping(clip);
            state.set_speed(animation.speed)?;
            if !animation.events.is_empty() {
                let events = animation
                    .events
                    .iter()
                    .map(|event| {
                        let target = *names
                            .get(event.target.as_str())
                            .ok_or_else(|| format!("unknown effect target: {}", event.target))?;
                        let effect = match event.effect {
                            EffectConfig::Damage { amount } => {
                                EffectKind::Damage(Damage { amount })
                            }
                        };
                        Ok(AnimationEvent {
                            name: event.name.clone(),
                            at: event.at,
                            target,
                            effect,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                state.set_events(
                    AnimationEvents::new(f64::from(model.clips()[clip].duration()), events)
                        .map_err(|e| format!("item {}: {e}", spec.name))?,
                )?;
            }
            item.animation = Some(state);
        }
        if let Some(death) = &spec.on_death {
            let clip = model
                .clips()
                .iter()
                .position(|c| c.name() == death.clip)
                .ok_or_else(|| format!("unknown death clip: {}", death.clip))?;
            if !death.speed.is_finite() || death.speed <= 0. {
                return Err("death animation speed must be positive".into());
            }
            let mut state = AnimationState::once(clip, f64::from(model.clips()[clip].duration()))?;
            state.set_speed(death.speed)?;
            item.depletion_response.as_mut().unwrap().animation =
                DepletionAnimation::PlayOnce(state);
        }
        if item.animation.is_none() && item.motion.is_some() {
            item.renderable.as_mut().unwrap().color_mode = ColorMode::Pulse;
        }
        items.push(item);
    }
    if let Some(follow) = &config.camera.follow {
        if !names.contains_key(follow.as_str()) {
            return Err(format!("unknown camera follow target: {follow}"));
        }
    }
    let mut world = World::try_new(Space::try_new(vec(config.dimensions))?, items)?;
    if let Some(lighting) = &config.lighting {
        world.set_lighting(lighting.resolve(config.origin)?);
    }
    let (regions, portals) =
        io_scene::resolve_layout(&config.interiors, &config.portals, config.origin)?;
    world.set_space_layout(regions, portals)?;
    world.set_physics_settings(config.physics.resolve()?)?;
    if let Some(terrain) = &config.terrain {
        world.set_terrain(terrain.resolve()?);
    }
    library.bind_clip_animations(&mut world)?;
    Ok(world)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn library() -> ModelLibrary {
        ModelLibrary::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/street-kit/effects-demo.json"),
        )
        .unwrap()
    }

    #[test]
    fn scene_drives_damage_and_collapse_without_rendering() {
        let library = library();
        let mut world = world(&library).unwrap();
        assert_eq!(
            world
                .item(1)
                .unwrap()
                .durability
                .as_ref()
                .unwrap()
                .current(),
            40
        );
        world.simulate(&[0], 0.5);
        assert_eq!(
            world
                .item(1)
                .unwrap()
                .durability
                .as_ref()
                .unwrap()
                .current(),
            30
        );
        world.simulate(&[0], 0.25);
        assert_eq!(
            world
                .item(1)
                .unwrap()
                .durability
                .as_ref()
                .unwrap()
                .current(),
            30
        );
        world.simulate(&[0], 0.75);
        assert_eq!(
            world
                .item(1)
                .unwrap()
                .durability
                .as_ref()
                .unwrap()
                .current(),
            20
        );
        world.simulate(&[0], 2.);
        let dead = world.item(1).unwrap();
        assert_eq!(dead.durability.as_ref().unwrap().current(), 0);
        let animation = dead.animation.as_ref().unwrap();
        assert_eq!(
            library
                .mesh(
                    library
                        .appearance(dead.renderable.as_ref().unwrap().appearance_id)
                        .unwrap()
                        .base_mesh
                )
                .unwrap()
                .clips()[animation.clip()]
            .name(),
            "Collapse"
        );
        assert_eq!(animation.time(), 0.);
        assert!(animation.events().is_none());
        world.simulate(&[0], 2.);
        assert_eq!(
            world.item(1).unwrap().animation.as_ref().unwrap().time(),
            1.5
        );
        world.simulate(&[0], 10.);
        assert_eq!(
            world.item(1).unwrap().animation.as_ref().unwrap().time(),
            1.5
        );
    }

    #[test]
    fn scene_resolves_forward_effect_targets() {
        let mut library = library();
        library.config.items[0].animation.as_mut().unwrap().events[0].target =
            "practice-target".into();
        let mut world = world(&library).unwrap();
        world.simulate(&[0], 0.5);
        assert_eq!(
            world
                .item(2)
                .unwrap()
                .durability
                .as_ref()
                .unwrap()
                .current(),
            30
        );
        assert_eq!(
            world
                .item(1)
                .unwrap()
                .durability
                .as_ref()
                .unwrap()
                .current(),
            40
        );
    }

    #[test]
    fn invalid_event_references_and_times_are_rejected() {
        let mut library = library();
        library.config.items[0].animation.as_mut().unwrap().events[0].target = "missing".into();
        assert!(world(&library)
            .err()
            .unwrap()
            .contains("unknown effect target"));
        let event = &mut library.config.items[0].animation.as_mut().unwrap().events[0];
        event.target = "practice-target".into();
        event.at = 500.;
        assert!(world(&library).err().unwrap().contains("clip duration"));
        library.config.items[0].animation.as_mut().unwrap().clip = "missing".into();
        assert!(world(&library).err().unwrap().contains("unknown clip"));
    }

    #[test]
    fn unsupported_effects_are_not_silently_ignored() {
        let text = include_str!("../assets/street-kit/effects-demo.json");
        assert!(serde_json::from_str::<crate::config::SceneConfig>(
            &text.replace("\"damage\"", "\"explode\"")
        )
        .is_err());
        assert!(serde_json::from_str::<crate::config::SceneConfig>(
            &text.replace("\"amount\": 10", "\"ammount\": 10")
        )
        .is_err());
    }
}
