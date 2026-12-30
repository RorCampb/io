//! Local beliefs change only on an observed exchange or a heard service.
use super::{Job, Phase, Profile, Schedule, Temple, Village};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Practice {
    pub devotion: u8,
    pub priestess_affinity: u8,
    pub service_spot: [f32; 3],
}

#[derive(Clone, Debug, Default)]
pub(super) struct Beliefs {
    pub scores: Vec<u8>,
    heard: f32,
    hearing: Option<usize>,
    credited: bool,
    last_line: Option<(&'static str, usize)>,
}

impl Beliefs {
    pub fn new(p: &Profile, s: Option<&Schedule>) -> Self {
        let scores = s
            .iter()
            .flat_map(|s| &s.temples)
            .map(|t| {
                if p.job == Job::Priestess {
                    100 * u8::from(t.speaker == p.name)
                } else {
                    p.faiths[&t.name].devotion
                }
            })
            .collect();
        Self {
            scores,
            ..Self::default()
        }
    }
    pub fn new_day(&mut self) {
        self.credited = false;
        self.heard = 0.;
    }
    fn strongest(&self) -> Option<usize> {
        (0..self.scores.len()).max_by_key(|&k| (self.scores[k], std::cmp::Reverse(k)))
    }
    fn rival(&self, k: usize) -> u8 {
        self.scores
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != k)
            .map(|(_, v)| *v)
            .max()
            .unwrap_or(0)
    }
    pub fn preference(&self) -> Option<usize> {
        let k = self.strongest()?;
        (self.scores[k] >= 35 && self.scores[k].saturating_sub(self.rival(k)) >= 5).then_some(k)
    }
    fn pressure(&self, k: usize, listener: &Self, social: u8, bond: u8) -> u8 {
        let conviction = self.scores[k];
        if conviction < 45 || self.preference() != Some(k) {
            return 0;
        }
        let force =
            conviction / 2 + (conviction - self.rival(k)) / 4 + social / 5 + 4 * bond.min(5);
        let resistance = listener.rival(k).saturating_sub(listener.scores[k]) / 2 + 15;
        let leverage = force.saturating_sub(resistance);
        // Diminishing returns for someone already committed. No guaranteed gain.
        ((u16::from(leverage) * u16::from(100 - listener.scores[k]) + 400) / 800) as u8
    }
    fn change(&mut self, k: usize, gain: u8) {
        if gain == 0 {
            return;
        }
        self.scores[k] = self.scores[k].saturating_add(gain).min(100);
        for (other, v) in self.scores.iter_mut().enumerate() {
            if other != k {
                *v = v.saturating_sub(gain / 2);
            }
        }
    }
    fn listen(&mut self, k: usize, dt: f32, duration: f32) -> Option<u8> {
        if self.credited {
            return None;
        }
        if self.hearing != Some(k) {
            self.hearing = Some(k);
            self.heard = 0.;
        }
        self.heard += dt;
        if self.heard < duration * 0.5 {
            return None;
        }
        self.credited = true;
        Some((100 - self.scores[k]).div_ceil(8))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Discussion {
    pub line: String,
    pub answer: String,
    pub(super) topic: &'static str,
    pub(super) reply: &'static str,
    responding: bool,
    pub(super) temple: usize,
    gain: u8,
}

#[derive(Clone, Debug, Serialize)]
pub struct FaithEvent {
    pub minute: u32,
    pub source: usize,
    pub listener: usize,
    pub temple: usize,
    pub topic: &'static str,
    pub reply: &'static str,
    pub line: String,
    pub answer: String,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

const POOLS: [&str; 10] = [
    "doubt",
    "curious",
    "torn",
    "invite",
    "testify",
    "welcome",
    "agree",
    "consider",
    "resist",
    "uncertain",
];
pub(super) fn validate_dialogue(s: &Schedule) -> Result<(), String> {
    let max = s.temples.iter().map(|t| t.name.len()).max().unwrap_or(0);
    for key in POOLS {
        if s.dialogue.get(key).is_none_or(|lines| {
            lines.is_empty()
                || lines.iter().any(|line| {
                    let text = line
                        .replace("{faith}", &"X".repeat(max))
                        .replace("{other}", &"X".repeat(max));
                    text.trim().is_empty()
                        || !text.is_ascii()
                        || text.len() > 47
                        || text.contains(['{', '}'])
                })
        }) {
            return Err(format!("invalid dialogue pool {key}"));
        }
    }
    Ok(())
}

impl Village {
    pub fn temples(&self) -> &[Temple] {
        self.settings
            .schedule
            .as_ref()
            .map_or(&[], |s| s.temples.as_slice())
    }
    pub fn faith_events(&self) -> &[FaithEvent] {
        &self.faith_events
    }
    fn phrase(&mut self, i: usize, key: &'static str, k: usize, other: usize) -> String {
        let s = self.settings.schedule.as_ref().unwrap();
        let pool = &s.dialogue[key];
        let p = &mut self.people[i];
        let mut n = p.roll(pool.len());
        if p.beliefs.last_line == Some((key, n)) {
            n = (n + 1) % pool.len();
        }
        p.beliefs.last_line = Some((key, n));
        pool[n]
            .replace("{faith}", &s.temples[k].name)
            .replace("{other}", &s.temples[other].name)
    }
    pub(super) fn discussion(&mut self, i: usize, j: usize) -> Option<Discussion> {
        let first = self.people[i].beliefs.strongest()?;
        let bond = self.friendship(self.people[i].actor, self.people[j].actor);
        let strength = self.people[i].beliefs.scores[first];
        let roll = self.people[i].roll(100);
        if roll >= usize::from(25 + strength / 3 + 4 * bond.min(4)) {
            return None;
        }
        let a = &self.people[i].beliefs;
        let b = &self.people[j].beliefs;
        let topic = if strength < 35 {
            "doubt"
        } else if a.preference().is_none() {
            "torn"
        } else if strength < 50 {
            "curious"
        } else if strength < 75 {
            "invite"
        } else {
            "testify"
        };
        // A seeker can be persuaded by a reply. A committed speaker instead
        // makes a case to their listener. Nobody changes until the reply lands.
        let responding = matches!(topic, "doubt" | "torn" | "curious");
        let (source, listener) = if responding { (j, i) } else { (i, j) };
        let from = &self.people[source].beliefs;
        let to = &self.people[listener].beliefs;
        let temple = from.strongest()?;
        let gain = if self.settings.residents[listener].job == Job::Priestess {
            0
        } else {
            from.pressure(
                temple,
                to,
                self.settings.residents[source].sociability,
                bond,
            )
        };
        let reply = if responding {
            if gain > 0 {
                "welcome"
            } else {
                "uncertain"
            }
        } else if b.preference() == Some(temple) {
            "agree"
        } else if gain > 0 {
            "consider"
        } else if b.preference().is_some() {
            "resist"
        } else {
            "uncertain"
        };
        let other = b.strongest()?;
        Some(Discussion {
            line: self.phrase(i, topic, temple, other),
            answer: self.phrase(j, reply, temple, other),
            topic,
            reply,
            responding,
            temple,
            gain,
        })
    }
    pub(super) fn apply_discussion(&mut self, i: usize, j: usize, d: &Discussion) {
        let (source, listener) = if d.responding { (j, i) } else { (i, j) };
        self.record(source, listener, d.temple, d.gain, Some(d));
    }
    fn record(
        &mut self,
        source: usize,
        listener: usize,
        temple: usize,
        gain: u8,
        discussion: Option<&Discussion>,
    ) {
        let minute = self.minutes();
        let beliefs = &mut self.people[listener].beliefs;
        let before = beliefs.scores.clone();
        beliefs.change(temple, gain);
        Arc::make_mut(&mut self.faith_events).push(FaithEvent {
            minute,
            source,
            listener,
            temple,
            before,
            after: beliefs.scores.clone(),
            topic: discussion.map_or("sermon", |d| d.topic),
            reply: discussion.map_or("", |d| d.reply),
            line: discussion.map_or_else(String::new, |d| d.line.clone()),
            answer: discussion.map_or_else(String::new, |d| d.answer.clone()),
        });
    }
    pub(super) fn hear_sermons(&mut self, elapsed: f32, presence: super::Presence<'_>) {
        if self.phase() != Phase::Sermon {
            return;
        }
        let duration = self.settings.schedule.as_ref().unwrap().sermon_seconds as f32;
        let elapsed = elapsed.min(self.clock.elapsed as f32);
        for i in 0..self.people.len() {
            let p = &self.people[i];
            let Some(k) = p.plan.temple() else {
                continue;
            };
            if p.in_combat || !p.arrived || self.sermon_line(k).is_none() {
                continue;
            }
            if let Some(gain) = self.people[i].beliefs.listen(k, elapsed, duration) {
                self.record(self.speakers[k], i, k, gain, None);
                self.observe(i, None, k, None, presence);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beliefs(a: u8, b: u8) -> Beliefs {
        Beliefs {
            scores: vec![a, b],
            ..Default::default()
        }
    }

    #[test]
    fn credit_requires_half_of_one_service_and_is_limited_to_once_a_day() {
        let mut person = beliefs(60, 30);
        assert_eq!(person.listen(0, 19., 40.), None);
        assert_eq!(person.listen(1, 1., 40.), None);
        let gain = person.listen(1, 19., 40.).unwrap();
        person.change(1, gain);
        assert_eq!(person.scores, [56, 39]);
        assert_eq!(person.listen(1, 22., 40.), None);
        assert_eq!(person.listen(0, 22., 40.), None);
        person.new_day();
        assert_eq!(person.listen(0, 20., 40.), Some(6));
    }

    #[test]
    fn stronger_bonds_and_conviction_can_win_an_undecided_listener() {
        let mut listener = beliefs(44, 43);
        let confident = beliefs(90, 20);
        let tentative = beliefs(55, 38);
        assert_eq!(listener.preference(), None);
        let gain = confident.pressure(0, &listener, 90, 4);
        assert!(gain > confident.pressure(0, &listener, 90, 0));
        assert!(gain > tentative.pressure(0, &listener, 90, 4));
        assert_eq!(tentative.pressure(0, &beliefs(1, 98), 20, 0), 0);
        assert_eq!(beliefs(60, 59).pressure(0, &listener, 99, 4), 0);
        listener.change(0, gain);
        assert_eq!(listener.preference(), Some(0));
        assert!(listener.scores[1] < 43);
    }

    #[test]
    fn repeated_influence_saturates_and_can_reverse_direction() {
        let mut listener = beliefs(10, 50);
        for _ in 0..1000 {
            listener.change(0, 8);
        }
        assert_eq!(listener.scores, [100, 0]);
        for _ in 0..1000 {
            listener.change(1, 12);
        }
        assert_eq!(listener.scores, [0, 100]);
        assert_eq!(listener.preference(), Some(1));
    }
}
