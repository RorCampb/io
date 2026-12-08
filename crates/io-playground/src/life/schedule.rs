//! Local village time advances with simulation seconds. Travel remains physical.
use super::{distance, point, Job, Settings, Village};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub morning_seconds: f64,
    pub afternoon_seconds: f64,
    pub gathering_seconds: f64,
    pub sermon_seconds: f64,
    pub areas: BTreeMap<String, Vec<usize>>,
    pub talk_clip: String,
    pub sermon: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Morning,
    Afternoon,
    Gathering,
    Sermon,
}

impl Phase {
    pub fn service(self) -> bool {
        matches!(self, Self::Gathering | Self::Sermon)
    }
    fn next(self) -> Self {
        match self {
            Self::Morning => Self::Afternoon,
            Self::Afternoon => Self::Gathering,
            Self::Gathering => Self::Sermon,
            Self::Sermon => Self::Morning,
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
    pub fn advance(&mut self, schedule: &Schedule, dt: f64) -> bool {
        self.elapsed += dt;
        let mut changed = false;
        while self.elapsed >= schedule.duration(self.phase) {
            self.elapsed -= schedule.duration(self.phase);
            self.phase = self.phase.next();
            if self.phase == Phase::Morning {
                self.days += 1;
            }
            changed = true;
        }
        changed
    }
}
impl Schedule {
    fn duration(&self, phase: Phase) -> f64 {
        match phase {
            Phase::Morning => self.morning_seconds,
            Phase::Afternoon => self.afternoon_seconds,
            Phase::Gathering => self.gathering_seconds,
            Phase::Sermon => self.sermon_seconds,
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
            || self.sermon.is_empty()
            || self
                .sermon
                .iter()
                .any(|s| s.trim().is_empty() || !s.is_ascii() || s.len() > 47)
        {
            return Err("invalid village clock or speech".into());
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
        let mut speakers = 0;
        for p in &settings.residents {
            if p.hangouts.is_empty() || p.hangouts.iter().any(|a| !self.areas.contains_key(a)) {
                return Err(format!("invalid meeting areas for {}", p.name));
            }
            match (p.job, p.service_spot) {
                (Job::Priestess, None) if !p.vendor => speakers += 1,
                (_, Some(s))
                    if p.job != Job::Priestess
                        && valid(s)
                        && congregation.iter().all(|&v| distance(point(s), v) > 1.) =>
                {
                    congregation.push(point(s))
                }
                _ => return Err(format!("invalid church place for {}", p.name)),
            }
        }
        if speakers != 1 {
            return Err("service needs one priestess".into());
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
        };
        let progress = self
            .settings
            .schedule
            .as_ref()
            .map_or(0., |s| self.clock.elapsed / s.duration(self.phase()));
        from * 60 + (f64::from((to - from) * 60) * progress) as u32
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
    pub fn sermon_line(&self) -> Option<&str> {
        let s = self.settings.schedule.as_ref()?;
        if self.phase() != Phase::Sermon {
            return None;
        }
        let p = &self.people[self.speaker?];
        if p.in_combat || !p.arrived {
            return None;
        }
        let index = (self.clock.elapsed / s.sermon_seconds * s.sermon.len() as f64) as usize;
        s.sermon.get(index).map(String::as_str)
    }
}
