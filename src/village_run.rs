//! Headless playback of the live village. Only the offline runner retains
//! the full multi-day belief and observation journals.
use crate::{config::SceneConfig, demo, model::ModelLibrary};
use io_playground::life::{Job, UnloadedVillage, Village};
use io_types::Vec3;
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::Path, time::Instant};

fn snapshot(v: &Village) -> Value {
    json!(v
        .residents()
        .map(|r| json!({"name":r.name,"job":format!("{:?}",r.job),
        "clergy": r.job==Job::Priestess, "devotion":r.devotion, "preference":r.preference}))
        .collect::<Vec<_>>())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Loaded,
    Unloaded,
}

/// Physical counterpart of UnloadedVillage for headless region hosts.
/// Both transitions build the replacement first so a failed bind is recoverable.
pub struct LoadedVillage {
    timing: crate::timing::SimulationTiming,
    game: crate::game::Game,
    world: io_world::World,
    definition: io_playground::Definition,
}

impl LoadedVillage {
    pub fn resume(scene: &Path, region: &UnloadedVillage) -> Result<Self, String> {
        Self::bind(scene, SceneConfig::read(scene)?, Some(region))
    }
    fn bind(
        scene: &Path,
        mut config: SceneConfig,
        region: Option<&UnloadedVillage>,
    ) -> Result<Self, String> {
        let def = config.traversal.as_mut().ok_or("missing traversal")?;
        def.navigation
            .as_mut()
            .ok_or("missing navigation")?
            .planning = io_traversal::PlanningMode::Inline;
        let mut library =
            ModelLibrary::from_config(config, scene.parent().unwrap_or(Path::new(".")))?;
        let mut world = demo::world(&library)?;
        if let Some(region) = region {
            for (actor, pos) in region.positions() {
                place(&mut world, actor, pos)?;
            }
        }
        let game = demo::game_with_village(&library, &world, region)?;
        let definition = library.config.traversal.take().ok_or("missing traversal")?;
        Ok(Self {
            timing: library.config.simulation,
            game,
            world,
            definition,
        })
    }
    pub fn village(&self) -> &Village {
        self.game.traversal().unwrap().village_life().unwrap()
    }
    pub fn step(&mut self) -> Result<(), String> {
        self.game
            .step(&mut self.world, &[], self.timing.seconds() as f32)
            .map_err(|e| format!("{e:?}"))
    }
    pub fn unload(&self) -> Result<UnloadedVillage, String> {
        UnloadedVillage::capture(self.village(), &self.world, &self.definition)
    }
}

// A straight-line journey can pass through buildings. Find nearby walkable
// ground with body clearance before binding a fresh motor at this location.
fn place(world: &mut io_world::World, actor: u64, estimate: Vec3) -> Result<(), String> {
    let item = world.item(actor).ok_or("unknown resident")?;
    let body = item.character_body.ok_or("resident needs a body")?;
    let rotation = item.transform.rotation;
    let probe = io_world::SupportProbe::new(1., 4.)?;
    for ring in 0..=12 {
        let count = (ring * 8).max(1);
        for k in 0..count {
            let (dy, dx) = (std::f32::consts::TAU * k as f32 / count as f32).sin_cos();
            let mut at = estimate + Vec3::new(dx, dy, 0.).scaled(ring as f32 * 0.65);
            // The unloaded trip interpolates between endpoints. Its altitude can
            // pass under a hill or above a roof. Probe from local ground instead.
            let ground = world.terrain().and_then(|t| t.height(at.x, at.y));
            if let Some(z) = ground {
                at.z = z;
            }
            if let Some(floor) = io_world::character_support(world, Some(actor), at, body, probe)? {
                if ground.is_some() && floor.surface.source != io_world::SurfaceSource::Terrain {
                    continue;
                }
                if io_world::character_path_clear_of_actors(
                    world,
                    Some(actor),
                    &[floor.anchor],
                    body,
                ) && world.teleport_pose(actor, floor.anchor, rotation)
                {
                    return Ok(());
                }
            }
        }
    }
    Err(format!("no safe ground near resident {actor}"))
}

enum Run {
    Loaded(Box<LoadedVillage>),
    Unloaded(Box<UnloadedVillage>),
}

fn detached(config: &SceneConfig) -> Result<UnloadedVillage, String> {
    let def = config.traversal.as_ref().ok_or("missing traversal")?;
    let [x, y, z] = config.origin;
    let mut actors = BTreeMap::new();
    for (index, item) in config.items.iter().enumerate() {
        let [a, b, c] = item.position;
        if actors
            .insert(
                item.name.clone(),
                (demo::scene_item_id(index), Vec3::new(x + a, y + b, z + c)),
            )
            .is_some()
        {
            return Err(format!("duplicate item {}", item.name));
        }
    }
    UnloadedVillage::new(def, &actors)
}

/// Open just the social state of a scene. Scene configuration can be dropped
/// immediately. No ModelLibrary, physics world or player session is created.
pub fn load_unloaded(scene: &Path) -> Result<UnloadedVillage, String> {
    detached(&SceneConfig::read(scene)?)
}

impl Run {
    fn village(&self) -> &Village {
        match self {
            Self::Loaded(loaded) => loaded.village(),
            Self::Unloaded(region) => region.village(),
        }
    }
    fn step(&mut self) -> Result<(), String> {
        match self {
            Self::Loaded(loaded) => loaded.step(),
            Self::Unloaded(region) => region.advance_to(region.next_wake(), |_| {}),
        }
    }
}

pub fn simulate(scene: &Path, days: u32) -> Result<Value, String> {
    simulate_mode(scene, days, Mode::Loaded)
}

pub fn simulate_mode(scene: &Path, days: u32, mode: Mode) -> Result<Value, String> {
    if !(1..=365).contains(&days) {
        return Err("expected 1 to 365 days".into());
    }
    let start = Instant::now();
    let mut config = SceneConfig::read(scene)?;
    let def = config.traversal.as_mut().ok_or("missing traversal")?;
    let life = def.village_life.as_ref().ok_or("missing village")?;
    life.schedule.as_ref().ok_or("missing schedule")?;
    let areas: Vec<_> = life
        .residents
        .iter()
        .map(|r| r.hangouts.first().cloned())
        .collect();
    let hz = config.simulation.tick_hz();
    let mut run = match mode {
        Mode::Loaded => Run::Loaded(Box::new(LoadedVillage::bind(scene, config, None)?)),
        Mode::Unloaded => Run::Unloaded(Box::new(detached(&config)?)),
    };
    let setup = start.elapsed();
    let village = run.village();
    let mut report = json!({"temples":village.temples().iter().map(|t|&t.name).collect::<Vec<_>>(),
        "areas":areas,"initial":snapshot(village),"days":[], "mode":if mode==Mode::Loaded {"loaded"}else{"unloaded"},
        "tick_hz":(mode==Mode::Loaded).then_some(hz)});
    let count = village.residents().count();
    let mut ticks = 0u64;
    let mut last = 0.;
    let mut passes = 0;
    let timer = Instant::now();
    for day in 1..=days {
        let mut events = Vec::new();
        let mut news = Vec::new();
        let mut chosen = vec![None; count];
        let mut heard = chosen.clone();
        loop {
            run.step().map_err(|e| format!("tick {ticks}: {e:?}"))?;
            ticks += 1;
            let v = run.village();
            if v.last_social_update() == last {
                continue;
            }
            last = v.last_social_update();
            passes += 1;
            if v.day() != u64::from(day) {
                eprintln!(
                    "Day {day}: {} chose, {} heard, {} earned sermon credit, {} discussions",
                    chosen.iter().flatten().count(),
                    heard.iter().flatten().count(),
                    events
                        .iter()
                        .filter(|e: &&io_playground::life::FaithEvent| e.topic == "sermon")
                        .count(),
                    events.iter().filter(|e| e.topic != "sermon").count()
                );
                let c = v.counts();
                let totals = json!({"bonds":v.bond_count(),"exchanges":c.exchanges,"visits":c.visits,
                "produced":c.produced,"tips":c.tips,"conversations":c.conversations});
                report["days"].as_array_mut().unwrap().push(json!({"day":day,"people":snapshot(v),"totals":totals,"chosen":chosen,"heard":heard,"events":events,"news":news}));
                break;
            }
            news.extend_from_slice(&v.news()[news.len()..]);
            events.extend_from_slice(&v.faith_events()[events.len()..]);
            if v.phase().service() {
                for (i, r) in v.residents().enumerate() {
                    if r.attending {
                        chosen[i] = r.temple;
                    }
                    if r.listening {
                        heard[i] = r.temple;
                    }
                }
            }
        }
    }
    report["simulation_seconds"] = json!(timer.elapsed().as_secs_f64());
    report["setup_seconds"] = json!(setup.as_secs_f64());
    report["social_updates"] = json!(passes);
    report["ticks"] = json!(ticks);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    fn scene() -> &'static Path {
        Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/dungeon/village-life.json"
        ))
    }
    fn state(v: &Village) -> Value {
        json!([
            snapshot(v),
            v.day(),
            v.minutes(),
            v.bond_count(),
            v.news(),
            v.faith_events(),
            v.residents()
                .map(|r| (r.actor, r.stock, r.partner, r.speech, r.temple))
                .collect::<Vec<_>>()
        ])
    }
    #[test]
    fn unloaded_chunking_does_not_change_social_outcomes() {
        let mut a = load_unloaded(scene()).unwrap();
        let mut b = a.clone();
        let mut log = Vec::new();
        let mut split = Vec::new();
        let end = Duration::from_secs(725);
        a.advance_to(end, |v| {
            log.push((v.day(), v.news().len(), v.counts().conversations))
        })
        .unwrap();
        for k in 1..=end.as_secs() * 4 {
            b.advance_to(Duration::from_millis(k * 250), |v| {
                split.push((v.day(), v.news().len(), v.counts().conversations))
            })
            .unwrap();
        }
        assert!(a.advance_to(Duration::ZERO, |_| {}).is_err());
        assert_eq!(log, split);
        assert_eq!(state(a.village()), state(b.village()));
        assert_eq!(a.village().day(), 2);
        assert!(a.village().bond_count() > 0);
        assert!(a.village().counts().exchanges > 0);
    }
    #[test]
    fn resume_finds_ground_even_when_the_unloaded_trip_crosses_a_hill() {
        let mut live = LoadedVillage::bind(scene(), SceneConfig::read(scene()).unwrap(), None).unwrap();
        let actor = live.village().residents().next().unwrap().actor;
        let start = live.world.item(actor).unwrap().transform.anchor;
        for error in [-12., 12.] {
            place(&mut live.world, actor, start + Vec3::new(0., 0., error)).unwrap();
            let feet = live.world.item(actor).unwrap().transform.anchor;
            assert!((feet.z - start.z).abs() < 0.001);
            assert_eq!((feet.x, feet.y), (start.x, start.y));
        }
    }

    #[test]
    fn supper_and_sleep_continue_away_from_the_player() {
        use io_playground::life::Phase;
        let mut region = load_unloaded(scene()).unwrap();
        let mut seated = std::collections::BTreeSet::new();
        let mut talked = false;
        region.advance_to(Duration::from_secs(654), |v| {
            if v.phase() == Phase::Supper {
                for r in v.residents() {
                    if r.activity == "At supper" || r.social {
                        seated.insert(r.actor);
                        talked |= r.social;
                    }
                }
            }
        }).unwrap();
        assert_eq!(seated.len(), 50);
        assert!(talked);
        region.advance_to(Duration::from_secs(695), |_| {}).unwrap();
        assert_eq!(region.village().phase(), Phase::Night);
        assert!(region.village().residents().all(|r| r.activity == "Sleeping" && r.partner.is_none()));
        let mut live = LoadedVillage::resume(scene(), &region).unwrap();
        for _ in 0..48 {
            live.step().unwrap();
        }
        assert!(live.village().residents().all(|r| r.activity == "Sleeping"));
        region.advance_to(Duration::from_secs(722), |_| {}).unwrap();
        assert_eq!(region.village().day(), 2);
        assert_eq!(region.village().phase(), Phase::Morning);
    }

    #[test]
    fn mid_morning_handoff_keeps_state_and_can_continue() {
        let mut a = load_unloaded(scene()).unwrap();
        a.advance_to(Duration::from_millis(89125), |_| {}).unwrap();
        assert!(!a.village().news().is_empty());
        assert!(!a.village().faith_events().is_empty());
        let before = state(a.village());
        let mut live = LoadedVillage::resume(scene(), &a).unwrap();
        assert_eq!(before, state(live.village()));
        for _ in 0..18 {
            live.step().unwrap();
        }
        let mut b = live.unload().unwrap();
        assert_eq!(state(live.village()), state(b.village()));
        assert!(b.time() > a.time());
        drop(live);
        b.advance_to(Duration::from_secs(445), |_| {}).unwrap();
        assert!(b
            .village()
            .faith_events()
            .iter()
            .any(|e| e.topic == "sermon"));
    }
}
