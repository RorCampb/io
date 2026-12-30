//! Advance a settlement from host time without a World, motors or mesh data.
use super::{distance, point, Definition, Presence, Status, Village};
use io_game::timeline::Timeline;
use io_types::Vec3;
use io_world::presence::Journey;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const INTERVAL: Duration = Duration::from_secs(1);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Wake {
    Arrival(usize),
    Phase,
    Social,
}

#[derive(Clone, Debug)]
pub struct UnloadedVillage {
    village: Village,
    timeline: Timeline<Wake>,
    speed: Vec<f32>,
    trips: Vec<Option<Journey>>,
    sites: BTreeMap<u64, usize>,
    phase_start: Duration,
}

impl UnloadedVillage {
    /// The host resolves actor IDs and starting positions by authored name.
    pub fn new(def: &Definition, actors: &BTreeMap<String, (u64, Vec3)>) -> Result<Self, String> {
        let profiles = def.resolve_locomotion()?;
        let settings = def.village_life.as_ref().ok_or("missing village")?;
        let agents = &def.navigation.as_ref().ok_or("missing navigation")?.agents;
        let mut ids = BTreeSet::new();
        let village = Village::bind_residents(settings, def, |i| {
            let agent = &agents[i];
            let &(id, pos) = actors
                .get(&agent.item)
                .ok_or_else(|| format!("missing resident {}", agent.item))?;
            if !pos.finite() || !ids.insert(id) {
                return Err("invalid actor bindings".into());
            }
            Ok((id, point(agent.goal), pos))
        })?;
        Self::bind(village, &profiles)
    }

    fn bind(mut village: Village, profiles: &crate::ResolvedLocomotion) -> Result<Self, String> {
        let schedule = village
            .settings
            .schedule
            .as_ref()
            .ok_or("missing schedule")?;
        let remaining = schedule.duration(village.phase()) - village.clock.elapsed;
        let start = Duration::from_secs_f64(village.time);
        let mut timeline = Timeline::new(start);
        timeline.schedule(Wake::Social, start + INTERVAL)?;
        let boundary =
            Duration::try_from_secs_f64(remaining).map_err(|_| "invalid phase duration")?;
        timeline.schedule(
            Wake::Phase,
            start.checked_add(boundary).ok_or("phase out of range")?,
        )?;
        let mut speed = Vec::new();
        for p in &mut village.people {
            p.clips = None;
            p.facing = None;
            speed.push(profiles.agents[p.binding].walk_speed);
        }
        let phase_start = start.saturating_sub(Duration::from_secs_f64(village.clock.elapsed));
        let mut region = Self {
            trips: vec![None; speed.len()],
            speed,
            village,
            timeline,
            sites: BTreeMap::new(),
            phase_start,
        };
        region.update_trips()?;
        Ok(region)
    }

    pub fn village(&self) -> &Village {
        &self.village
    }
    pub fn next_wake(&self) -> Duration {
        self.timeline.next_time().expect("recurring social wake")
    }
    pub fn time(&self) -> Duration {
        Duration::from_secs_f64(self.village.time)
    }

    /// Advance on the same deadlines whether called every frame or after
    /// several days. Observe each completed social pass before journals rotate.
    pub fn advance_to(
        &mut self,
        until: Duration,
        mut observe: impl FnMut(&Village),
    ) -> Result<(), String> {
        if until < self.time() {
            return Err("cannot rewind a settlement".into());
        }
        while self.next_wake() <= until {
            let at = self.next_wake();
            let mut social = false;
            let mut boundary = false;
            while let Some(event) = self.timeline.pop_due(at) {
                match event {
                    Wake::Arrival(i) => {
                        if let Some(trip) = self.trips[i].take() {
                            self.village.people[i].pos = trip.destination();
                        }
                    }
                    Wake::Social => social = true,
                    Wake::Phase => boundary = true,
                }
            }
            if social || boundary {
                self.social(at, boundary)?;
                observe(&self.village);
            }
        }
        // Time is observable between events, but only a scheduled social pass
        // consumes elapsed work, listening time or dialogue turns.
        self.village.time = until.as_secs_f64();
        self.village.clock.elapsed = (until - self.phase_start).as_secs_f64();
        Ok(())
    }

    fn social(&mut self, at: Duration, boundary: bool) -> Result<(), String> {
        let v = &mut self.village;
        v.time = at.as_secs_f64();
        let now = v.time as f32;
        for (p, trip) in v.people.iter_mut().zip(&self.trips) {
            if let Some(j) = trip {
                p.pos = j.at(at);
            }
        }
        if boundary {
            self.phase_start = at;
            v.clock.elapsed = 0.;
            v.clock.enter_next(v.settings.schedule.as_ref().unwrap());
            v.begin_phase(now);
            let length = v.settings.schedule.as_ref().unwrap().duration(v.phase());
            let period =
                Duration::try_from_secs_f64(length).map_err(|_| "invalid phase duration")?;
            self.timeline.schedule(
                Wake::Phase,
                at.checked_add(period).ok_or("phase out of range")?,
            )?;
        }
        v.clock.elapsed = (at - self.phase_start).as_secs_f64();
        self.timeline.schedule(Wake::Social, at + INTERVAL)?;

        // The market and roads are open. Each active congregation is a
        // separate acoustic space. Existing range and hangout checks still apply.
        for (i, p) in v.people.iter().enumerate() {
            let site = if matches!(p.plan, super::Plan::Supper | super::Plan::Sleep)
                && distance(p.pos, v.destination(i)) < 0.42
            {
                let home = v.settings.residents[i].home.as_ref().unwrap();
                v.settings.residents.iter().position(|r|
                    r.home.as_ref().is_some_and(|h| h.house == home.house))
            } else if v.phase().service() {
                p.plan
                    .temple()
                    .filter(|_| distance(p.pos, v.destination(i)) < 0.42)
                    .or_else(|| {
                        v.speakers
                            .iter()
                            .position(|&n| n == i && distance(p.pos, p.work) < 0.42)
                    })
            } else {
                None
            };
            self.sites.insert(p.actor, site.map_or(0, |k| k + 1));
        }
        let delta = (v.time - v.last) as f32;
        v.last = v.time;
        v.social_update(delta, Presence::Logical(&self.sites));
        for i in 0..v.people.len() {
            if v.chat(i).is_none() {
                let status = if v.people[i].arrived {
                    Status::Arrived
                } else {
                    Status::Following
                };
                v.choose(i, now, status);
            }
        }
        self.update_trips()
    }
    fn update_trips(&mut self) -> Result<(), String> {
        let v = &self.village;
        let now = self.timeline.now();
        for (i, p) in v.people.iter().enumerate() {
            let dest = v.destination(i);
            let travel = v.chat(i).is_none()
                && !p.arrived
                && (v.time as f32) >= p.retry_at
                && distance(p.pos, dest) > 0.;
            if travel && self.trips[i].is_some_and(|j| j.destination() == dest) {
                continue;
            }
            if self.trips[i].take().is_some() {
                self.timeline.cancel(Wake::Arrival(i));
            }
            if travel {
                let trip = Journey::new(p.pos, dest, now, self.speed[i])?;
                self.timeline.schedule(Wake::Arrival(i), trip.arrival())?;
                self.trips[i] = Some(trip);
            }
        }
        Ok(())
    }
}

impl UnloadedVillage {
    /// Capture the authoritative state at a host handoff. A live encounter
    /// needs its own resolution before the host can retire the physical scene.
    pub fn capture(
        v: &Village,
        world: &dyn io_world::WorldView,
        def: &Definition,
    ) -> Result<Self, String> {
        let profiles = def.resolve_locomotion()?;
        if def.village_life.as_ref() != Some(v.settings.as_ref()) {
            return Err("changed settlement".into());
        }
        let mut state = v.clone();
        let agents = &def.navigation.as_ref().ok_or("missing navigation")?.agents;
        for (p, spec) in state.people.iter_mut().zip(&v.settings.residents) {
            if p.in_combat {
                return Err("resident still in combat".into());
            }
            if !agents
                .get(p.binding)
                .is_some_and(|a| a.item == spec.item && point(a.goal) == p.work)
            {
                return Err("changed actor binding".into());
            }
            p.pos = world
                .item(p.actor)
                .ok_or("missing physical resident")?
                .transform
                .anchor;
        }
        Self::bind(state, &profiles)
    }
    /// Include partial travel since the last social update for placement.
    pub fn positions(&self) -> impl Iterator<Item = (u64, Vec3)> + '_ {
        self.village
            .people
            .iter()
            .zip(&self.trips)
            .map(|(p, trip)| (p.actor, trip.map_or(p.pos, |j| j.at(self.time()))))
    }
}
impl crate::Traversal {
    /// Bind the same state to a fresh scene after the host has placed the actors.
    pub fn with_resumed_village(
        mut self,
        region: &UnloadedVillage,
        world: &dyn io_world::WorldView,
    ) -> Result<Self, String> {
        let fresh = self.village.as_ref().ok_or("missing village")?;
        let mut state = region.village.clone();
        if state.settings != fresh.settings {
            return Err("changed settlement".into());
        }
        for (p, bound) in state.people.iter_mut().zip(&fresh.people) {
            if p.actor != bound.actor || p.work != bound.work {
                return Err("changed resident identity or workplace".into());
            }
            p.pos = world
                .item(p.actor)
                .ok_or("missing physical resident")?
                .transform
                .anchor;
            p.clips = bound.clips;
            p.binding = bound.binding;
            p.facing = None;
        }
        self.village = Some(state);
        Ok(self)
    }
}
