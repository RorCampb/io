use crate::blend::{interpolate, State};
use crate::Definition;
use io_game::{FrameworkError, GamePlugin, PluginInfo, PluginWorld, Tick};
use io_world::{LightKind, WorldView};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidDefinition,
    InvalidWorld,
    UnknownPreset,
    InvalidTimestep,
    Framework(FrameworkError),
}
impl From<FrameworkError> for Error {
    fn from(value: FrameworkError) -> Self {
        Self::Framework(value)
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Command {
    Trigger(u32),
}
#[derive(Clone, Debug)]
struct Transition {
    from: State,
    to: State,
    duration: f32,
    elapsed: f32,
}

/// Can run as a GamePlugin or be composed into another authoritative plugin.
/// Trigger handling never advances physics and never performs I/O.
#[derive(Clone, Debug)]
pub struct LightingSystem {
    presets: BTreeMap<u32, (State, f32)>,
    current: State,
    transition: Option<Transition>,
    regions: Vec<crate::Region>,
    inside: Vec<bool>,
    actor: Option<u64>,
}
impl LightingSystem {
    pub fn new(
        definition: Definition,
        world: &dyn WorldView,
        actor: Option<u64>,
    ) -> Result<Self, String> {
        definition.validate()?;
        if !definition.regions.is_empty() && actor.and_then(|id| world.item(id)).is_none() {
            return Err("lighting regions need a valid bound actor".into());
        }
        let base = State::from_lighting(world.lighting().ok_or("world lighting unavailable")?);
        let mut presets = BTreeMap::new();
        for preset in &definition.presets {
            let mut state = base.clone();
            state.ambient = preset.ambient;
            let sun = state
                .lights
                .iter_mut()
                .find(|l| l.id == preset.sun.id)
                .ok_or("unknown sun id")?;
            if !matches!(sun.kind, LightKind::Directional { .. }) {
                return Err("preset sun must be directional".into());
            }
            *sun = preset.sun.light(sun.casts_shadows);
            for light in &mut state.lights {
                if !matches!(light.kind, LightKind::Directional { .. }) {
                    light.intensity *= preset.local_light_scale;
                }
            }
            state.publish()?; // validate light IDs, ranges, shadow constraints and scaled intensity
            presets.insert(preset.id, (state, preset.duration_seconds));
        }
        Ok(Self {
            presets,
            current: base,
            transition: None,
            inside: vec![false; definition.regions.len()],
            regions: definition.regions,
            actor,
        })
    }
    pub fn is_transitioning(&self) -> bool {
        self.transition.is_some()
    }
    pub fn trigger<E>(&mut self, world: &mut PluginWorld<E>, id: u32) -> Result<(), Error> {
        let (target, duration) = self.presets.get(&id).ok_or(Error::UnknownPreset)?.clone();
        if duration == 0. {
            let lighting = target.publish().map_err(|_| Error::InvalidDefinition)?;
            self.current = target;
            self.transition = None;
            world.set_lighting(lighting);
        } else {
            self.transition = Some(Transition {
                from: self.current.clone(),
                to: target,
                duration,
                elapsed: 0.,
            });
        }
        Ok(())
    }
    pub fn update<E>(&mut self, world: &mut PluginWorld<E>, dt: f32) -> Result<(), Error> {
        if !Tick::is_valid_duration(dt) {
            return Err(Error::InvalidTimestep);
        }
        let mut exits = Vec::new();
        let mut entries = Vec::new();
        if let Some(actor) = self.actor {
            let p = world
                .item(actor)
                .ok_or(Error::InvalidWorld)?
                .transform
                .anchor;
            let p = [p.x, p.y, p.z];
            for (i, region) in self.regions.iter().enumerate() {
                let now =
                    (0..3).all(|axis| p[axis] >= region.min[axis] && p[axis] < region.max[axis]);
                if now && !self.inside[i] {
                    entries.push(region.enter);
                } else if !now && self.inside[i] {
                    if let Some(id) = region.exit {
                        exits.push(id);
                    }
                }
                self.inside[i] = now;
            }
        }
        // Exit before entry so the newly entered area wins when crossing borders.
        for trigger in exits.into_iter().chain(entries) {
            self.trigger(world, trigger)?;
        }
        if let Some(transition) = &mut self.transition {
            transition.elapsed = (transition.elapsed + dt).min(transition.duration);
            let t = transition.elapsed / transition.duration;
            let next = if t >= 1. {
                transition.to.clone()
            } else {
                interpolate(&transition.from, &transition.to, t)
            };
            let lighting = next.publish().map_err(|_| Error::InvalidDefinition)?;
            self.current = next;
            if t >= 1. {
                self.transition = None;
            }
            world.set_lighting(lighting);
        }
        Ok(())
    }
}
impl GamePlugin for LightingSystem {
    type Command = Command;
    type Event = ();
    type Error = Error;
    fn info(&self) -> PluginInfo {
        PluginInfo::new("lighting")
    }
    fn validate(&self, world: &dyn WorldView) -> Result<(), Error> {
        if self.actor.is_some_and(|actor| world.item(actor).is_none()) {
            return Err(Error::InvalidWorld);
        }
        Ok(())
    }
    fn active_items(&self) -> Vec<u64> {
        self.actor.into_iter().collect()
    }
    fn command(
        &mut self,
        world: &mut PluginWorld<Self::Event>,
        command: Command,
    ) -> Result<(), Error> {
        match command {
            Command::Trigger(id) => self.trigger(world, id),
        }
    }
    fn update(&mut self, world: &mut PluginWorld<Self::Event>, tick: Tick) -> Result<(), Error> {
        self.update(world, tick.seconds())
    }
}
