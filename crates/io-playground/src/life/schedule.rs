//! Local village time advances with simulation seconds. Travel remains physical.
use super::{distance, point, Job, Settings, Village};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub morning_seconds: f64,
    pub afternoon_seconds: f64,
    pub gathering_seconds: f64,
    pub sermon_seconds: f64,
    pub overnight: Option<Overnight>,
    pub areas: BTreeMap<String, Vec<usize>>,
    pub talk_clip: String,
    #[serde(default)]
    pub seated_clips: Vec<String>,
    pub small_talk: BTreeMap<String, Vec<[String; 2]>>,
    pub dialogue: BTreeMap<String, Vec<String>>,
    pub temples: Vec<Temple>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Overnight {
    pub supper_seconds: f64,
    pub night_seconds: f64,
    pub sleep_clip: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Home {
    pub house: String,
    pub seat: [f32; 3],
    pub porch: [f32; 3],
    pub aisle: [f32; 3],
    pub behind: [f32; 3],
    pub table: [f32; 3],
    pub bed: [f32; 3],
    pub foot: [f32; 3],
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Temple {
    pub name: String,
    pub speaker: String,
    pub sermon: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Morning,
    Afternoon,
    Gathering,
    Sermon,
    Supper,
    Night,
}

impl Phase {
    pub fn service(self) -> bool {
        matches!(self, Self::Gathering | Self::Sermon)
    }
    fn next(self, overnight: bool) -> Self {
        match self {
            Self::Morning => Self::Afternoon,
            Self::Afternoon => Self::Gathering,
            Self::Gathering => Self::Sermon,
            Self::Sermon if overnight => Self::Supper,
            Self::Supper => Self::Night,
            Self::Sermon | Self::Night => Self::Morning,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Clock {
    pub phase: Phase,
    pub elapsed: f64,
    pub days: u64,
}
impl Clock {
    pub(super) fn enter_next(&mut self, schedule: &Schedule) {
        self.phase = self.phase.next(schedule.overnight.is_some());
        if self.phase == Phase::Morning {
            self.days += 1;
        }
    }
    pub fn advance(&mut self, schedule: &Schedule, dt: f64) -> bool {
        self.elapsed += dt;
        let mut changed = false;
        while self.elapsed >= schedule.duration(self.phase) {
            self.elapsed -= schedule.duration(self.phase);
            self.enter_next(schedule);
            changed = true;
        }
        changed
    }
}
impl Schedule {
    pub(super) fn duration(&self, phase: Phase) -> f64 {
        match phase {
            Phase::Morning => self.morning_seconds,
            Phase::Afternoon => self.afternoon_seconds,
            Phase::Gathering => self.gathering_seconds,
            Phase::Sermon => self.sermon_seconds,
            Phase::Supper => self.overnight.as_ref().unwrap().supper_seconds,
            Phase::Night => self.overnight.as_ref().unwrap().night_seconds,
        }
    }
    pub(super) fn validate(
        &self,
        settings: &Settings,
        valid: impl Fn([f32; 3]) -> bool,
    ) -> Result<(), String> {
        if [
            self.morning_seconds,
            self.afternoon_seconds,
            self.gathering_seconds,
            self.sermon_seconds,
        ]
        .iter()
        .any(|s| !s.is_finite() || *s < 1.)
            || self.talk_clip.is_empty()
            || self.seated_clips.iter().any(String::is_empty)
            || self.temples.is_empty()
        {
            return Err("invalid village clock or speech".into());
        }
        if let Some(night) = &self.overnight {
            if [night.supper_seconds, night.night_seconds]
                .iter().any(|d| !d.is_finite() || *d < 1.)
                || night.sleep_clip.trim().is_empty() || self.seated_clips.is_empty()
            {
                return Err("invalid overnight schedule".into());
            }
            let mut seats = Vec::new();
            let mut beds = Vec::new();
            for resident in &settings.residents {
                let home = resident.home.as_ref().ok_or("resident missing home")?;
                let sites = [home.seat, home.porch, home.aisle, home.behind, home.table, home.bed, home.foot];
                if home.house.trim().is_empty() || !sites.into_iter().all(&valid) {
                    return Err(format!("invalid home for {}", resident.name));
                }
                for (site, target, taken) in [
                    (home.seat, home.table, &mut seats),
                    (home.bed, home.foot, &mut beds),
                ] {
                    let anchor = point(site);
                    let delta = point(target) - anchor;
                    if delta.x.hypot(delta.y) < 0.1
                        || taken.iter().any(|&q| distance(anchor, q) < 0.9)
                    {
                        return Err(format!("invalid or duplicate home spot for {}", resident.name));
                    }
                    taken.push(anchor);
                }
            }
        }
        let mut names = BTreeSet::new();
        let mut clergy = BTreeSet::new();
        for t in &self.temples {
            if t.name.is_empty()
                || t.name.len() > 10
                || !t.name.bytes().all(|x| x.is_ascii_alphabetic())
                || !names.insert(&t.name)
                || !clergy.insert(&t.speaker)
                || !settings
                    .residents
                    .iter()
                    .any(|p| p.name == t.speaker && p.job == Job::Priestess)
                || t.sermon.is_empty()
                || t.sermon
                    .iter()
                    .any(|s| s.trim().is_empty() || !s.is_ascii() || s.len() > 47)
            {
                return Err(format!("invalid temple or speaker for {}", t.name));
            }
        }
        super::faith::validate_dialogue(self)?;
        let supper = self.overnight.is_some().then_some("supper");
        for key in ["morning", "familiar", "evening"].into_iter().chain(supper) {
            if self.small_talk.get(key).is_none_or(|pairs| {
                pairs.is_empty()
                    || pairs
                        .iter()
                        .flatten()
                        .any(|s| s.trim().is_empty() || s.len() > 47 || !s.is_ascii())
            }) {
                return Err(format!("invalid small talk pool {key}"));
            }
        }
        let mut spots = BTreeSet::new();
        for (name, group) in &self.areas {
            if name.is_empty()
                || group.len() < 2
                || group
                    .iter()
                    .any(|&k| k >= settings.commons.len() || !spots.insert(k))
            {
                return Err("invalid or duplicate village meeting spot".into());
            }
        }
        let mut congregation = Vec::new();
        for p in &settings.residents {
            if p.hangouts.is_empty() || p.hangouts.iter().any(|a| !self.areas.contains_key(a)) {
                return Err(format!("invalid meeting areas for {}", p.name));
            }
            if p.job == Job::Priestess {
                if p.vendor || !p.faiths.is_empty() || !clergy.contains(&p.name) {
                    return Err(format!("invalid speaker {}", p.name));
                }
                continue;
            }
            if p.faiths.len() != names.len() {
                return Err(format!("missing faith for {}", p.name));
            }
            for (name, faith) in &p.faiths {
                let seat = point(faith.service_spot);
                if !names.contains(name)
                    || faith.devotion > 100
                    || faith.priestess_affinity > 100
                    || !valid(faith.service_spot)
                    || congregation.iter().any(|&v| distance(seat, v) <= 1.)
                {
                    return Err(format!("invalid {} practice for {}", name, p.name));
                }
                congregation.push(seat);
            }
        }
        Ok(())
    }
}

impl Village {
    pub fn phase(&self) -> Phase {
        self.clock.phase
    }
    pub fn day(&self) -> u64 {
        self.clock.days + 1
    }
    pub fn minutes(&self) -> u32 {
        let (from, to) = match self.phase() {
            Phase::Morning => (6, 12),
            Phase::Afternoon => (12, 17),
            Phase::Gathering => (17, 19),
            Phase::Sermon => (19, 20),
            Phase::Supper => (20, 22),
            Phase::Night => (22, 30),
        };
        let progress = self
            .settings
            .schedule
            .as_ref()
            .map_or(0., |s| self.clock.elapsed / s.duration(self.phase()));
        (from * 60 + (f64::from((to - from) * 60) * progress) as u32) % 1440
    }
    pub(crate) fn skip_phase(&mut self) -> Result<(), super::Error> {
        let s = self
            .settings
            .schedule
            .as_ref()
            .ok_or(super::Error::InvalidInput)?;
        self.clock.elapsed = s.duration(self.phase());
        Ok(())
    }
    pub fn sermon_line(&self, temple: usize) -> Option<&str> {
        let s = self.settings.schedule.as_ref()?;
        if self.phase() != Phase::Sermon {
            return None;
        }
        let p = &self.people[*self.speakers.get(temple)?];
        let lines = &s.temples[temple].sermon;
        if p.in_combat || !p.arrived || p.plan != super::Plan::Work {
            return None;
        }
        let index = (self.clock.elapsed / s.sermon_seconds * lines.len() as f64) as usize;
        lines.get(index).map(String::as_str)
    }
}
