//! A settlement policy for surface walkers. Jobs, needs and speech are game data.
mod decisions;
mod unloaded;
pub use unloaded::UnloadedVillage;
mod stories;
pub use stories::{Act, News};
use stories::{Album, Stories, Thread};
mod faith;
use faith::{Beliefs, Discussion};
pub use faith::{FaithEvent, Practice};
mod schedule;
use super::{Behavior, Definition, Error, NavigationGoal, OnArrival, Status, TraversalService};
use decisions::{Choice, EveningFacts, Facts, Mind};
use io_types::Vec3;
use io_world::{presence::Presence, WorldView};
use schedule::Clock;
pub use schedule::{Home, Overnight, Phase, Schedule, Temple};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::{collections::BTreeSet, sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Job {
    Baker,
    Grower,
    Weaver,
    Chandler,
    Cooper,
    Herbalist,
    Priestess,
}
impl Job {
    const ALL: [Self; 6] = [
        Self::Baker,
        Self::Grower,
        Self::Weaver,
        Self::Chandler,
        Self::Cooper,
        Self::Herbalist,
    ];
    pub fn goods(self) -> &'static str {
        match self {
            Self::Baker => "bread",
            Self::Grower => "apples",
            Self::Weaver => "cloth",
            Self::Chandler => "candles",
            Self::Cooper => "barrels",
            Self::Herbalist => "herbs",
            Self::Priestess => "blessings",
        }
    }
    fn task(self) -> &'static str {
        match self {
            Self::Baker => "Baking bread",
            Self::Grower => "Sorting apples",
            Self::Weaver => "Weaving cloth",
            Self::Chandler => "Dipping candles",
            Self::Cooper => "Fitting hoops",
            Self::Herbalist => "Drying herbs",
            Self::Priestess => "Preparing the sermon",
        }
    }
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub item: String,
    #[serde(default)]
    pub vendor: bool,
    #[serde(default)]
    pub hangouts: Vec<String>,
    pub home: Option<Home>,
    #[serde(default)]
    pub faiths: BTreeMap<String, Practice>,
    pub name: String,
    pub job: Job,
    pub counter: [f32; 3],
    pub sociability: u8,
    pub diligence: u8,
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub schedule: Option<Schedule>,
    pub commons: Vec<[f32; 3]>,
    pub residents: Vec<Profile>,
}
fn point([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(x, y, z)
}
fn distance(a: Vec3, b: Vec3) -> f32 {
    let d = a - b;
    d.dot(d).sqrt()
}
impl Settings {
    pub(super) fn validate(&self, def: &Definition) -> Result<(), String> {
        let nav = def.navigation.as_ref().ok_or("village needs navigation")?;
        if !(2..=128).contains(&self.residents.len())
            || !(2..=128).contains(&self.commons.len())
            || nav.athletics.is_some()
        {
            return Err(
                "village requires 2-128 residents and commons on surface navigation".into(),
            );
        }
        let valid = |p| point(p).finite() && nav.domain.cell(point(p)).is_some();
        if !self.commons.iter().copied().all(valid) {
            return Err("invalid village commons".into());
        }
        if let Some(schedule) = &self.schedule {
            schedule.validate(self, valid)?;
        }
        let mut items = BTreeSet::new();
        let mut names = BTreeSet::new();
        for p in &self.residents {
            let agent = nav
                .agents
                .iter()
                .find(|a| a.item == p.item)
                .ok_or("missing village actor")?;
            if !items.insert(&p.item)
                || !names.insert(&p.name)
                || p.name.is_empty()
                || p.name.len() > 14
                || !p.name.bytes().all(|b| b.is_ascii_alphabetic())
                || p.sociability > 100
                || p.diligence > 100
                || !valid(p.counter)
                || !valid(agent.goal)
                || !(1.0..=2.6).contains(&distance(point(p.counter), point(agent.goal)))
                || !matches!(agent.on_arrival, OnArrival::Stop)
                || agent.pursuit.is_some()
                || (!p.vendor
                    && def
                        .battle
                        .as_ref()
                        .is_some_and(|b| b.members.iter().any(|m| m.item == p.item)))
            {
                return Err(format!(
                    "invalid or multiply controlled resident {}",
                    p.item
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    Idle,
    Work,
    Walk(usize),
    Visit(usize),
    Service(usize),
    Supper,
    Sleep,
}
impl Plan {
    fn temple(self) -> Option<usize> {
        if let Self::Service(k) = self {
            Some(k)
        } else {
            None
        }
    }

    fn choice(self) -> Choice {
        match self {
            Self::Idle | Self::Supper | Self::Sleep => Choice::Idle,
            Self::Service(_) => Choice::Attend,
            Self::Work => Choice::Work,
            Self::Walk(_) => Choice::Walk,
            Self::Visit(_) => Choice::Visit,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ResidentClips {
    pub idle: usize,
    pub talk: usize,
    pub seated: Option<usize>,
    pub sleep: Option<usize>,
}

#[derive(Clone, Debug)]
struct Person {
    actor: u64,
    binding: usize,
    mind: Mind,
    beliefs: Beliefs,
    memory: Album,
    work: Vec3,
    pos: Vec3,
    plan: Plan,
    since: f32,
    idle_until: f32,
    in_combat: bool,
    arrived: bool,
    approach: usize,
    working: f32,
    stock: u8,
    routine: f32,
    company: f32,
    need: Job,
    lead: Option<usize>,
    satisfied_until: f32,
    free_at: f32,
    last_peer: Option<usize>,
    facing: Option<Vec3>,
    seed: u64,
    retry_at: f32,
    reconsider_at: f32,
    shopped: bool,
    clips: Option<ResidentClips>,
}
impl Person {
    // Stop a long-range search outside the house. Inside, enter the aisle
    // before approaching a chair so a seated neighbor cannot block the turn.
    // A resumed resident already inside should never walk back to the porch.
    fn approach_target(&mut self, home: &Home, destination: Vec3) -> Vec3 {
        let path: &[([f32; 3], f32)] = match self.plan {
            Plan::Supper => &[(home.porch, 1.3), (home.aisle, 0.42), (home.behind, 0.42)],
            Plan::Sleep => &[(home.foot, 0.5)],
            _ => return destination,
        };
        if self.plan == Plan::Supper && self.approach == 0 {
            let center = (point(home.seat) + point(home.bed)).scaled(0.5);
            if distance(self.pos, center) < 4.0 {
                self.approach = 1;
            }
        }
        while let Some(&(at, radius)) = path.get(self.approach) {
            if distance(self.pos, point(at)) > radius {
                return point(at);
            }
            self.approach += 1;
        }
        destination
    }

    fn roll(&mut self, n: usize) -> usize {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.seed >> 32) as usize % n
    }
    fn new_need(&mut self, job: Job) -> Job {
        let Some(own) = Job::ALL.iter().position(|&j| j == job) else {
            return Job::ALL[self.roll(Job::ALL.len())];
        };
        Job::ALL[(own + 1 + self.roll(Job::ALL.len() - 1)) % Job::ALL.len()]
    }
    fn set_plan(&mut self, plan: Plan, now: f32) {
        self.plan = plan;
        self.approach = 0;
        self.retry_at = 0.;
        self.since = now;
        self.arrived = plan == Plan::Idle;
        if self.arrived {
            self.idle_until = now + 6. + self.roll(15) as f32;
        }
    }
}
#[derive(Clone, Debug)]
struct Chat {
    asker: usize,
    other: usize,
    start: f32,
    thread: Option<Thread>,
    asking_for: Option<Job>,
    reply: bool,
    line: Arc<str>,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub produced: u64,
    pub exchanges: u64,
    pub tips: u64,
    pub conversations: u64,
    pub visits: u64,
}
#[derive(Clone, Debug)]
pub struct Village {
    settings: Arc<Settings>,
    people: Vec<Person>,
    chats: Vec<Chat>,
    time: f64,
    last: f64,
    counts: Counts,
    clock: Clock,
    stories: Stories,
    speakers: Vec<usize>,
    faith_events: Arc<Vec<FaithEvent>>,
    // The pair key is unordered. Only completed social exchanges build familiarity.
    bonds: BTreeMap<(u64, u64), u8>,
}
pub struct Resident<'a> {
    pub actor: u64,
    pub name: &'a str,
    pub job: Job,
    pub activity: &'static str,
    pub partner: Option<u64>,
    pub speech: Option<&'a str>,
    pub stock: u8,
    pub vendor: bool,
    pub in_combat: bool,
    pub idle: bool,
    pub working: bool,
    pub walking: bool,
    pub attending: bool,
    pub temple: Option<usize>,
    pub devotion: &'a [u8],
    pub preference: Option<usize>,
    pub listening: bool,
    pub social: bool,
    pub friendship: u8,
}
impl Village {
    pub(super) fn bind(
        settings: &Settings,
        def: &Definition,
        bindings: &[Behavior],
    ) -> Result<Self, String> {
        Self::bind_residents(settings, def, |index| {
            let b = &bindings[index];
            Ok((b.actor, b.patrol_goal, b.patrol_goal))
        })
    }

    fn bind_residents(
        settings: &Settings,
        def: &Definition,
        mut resolve: impl FnMut(usize) -> Result<(u64, Vec3, Vec3), String>,
    ) -> Result<Self, String> {
        let nav = def.navigation.as_ref().ok_or("missing navigation")?;
        let mind = Mind::new()?;
        let mut people = Vec::new();
        for p in &settings.residents {
            let binding = nav
                .agents
                .iter()
                .position(|a| a.item == p.item)
                .ok_or("unknown resident")?;
            let (actor, work, pos) = resolve(binding)?;
            let mut person = Person {
                actor,
                binding,
                mind: mind.clone(),
                memory: Album::new(people.len(), 48),
                beliefs: Beliefs::new(p, settings.schedule.as_ref()),
                work,
                pos,
                plan: Plan::Work,
                since: 0.,
                idle_until: 0.,
                in_combat: false,
                arrived: false,
                approach: 0,
                working: 0.,
                stock: 0,
                routine: 0.,
                company: 0.,
                need: p.job,
                lead: None,
                satisfied_until: 0.,
                free_at: 0.,
                last_peer: None,
                facing: None,
                seed: actor,
                retry_at: 0.,
                reconsider_at: 0.,
                shopped: false,
                clips: None,
            };
            person.stock = person.roll(3) as u8;
            person.routine = person.roll(42) as f32;
            person.company = person.roll(36) as f32 + f32::from(p.sociability) * 0.55;
            person.working = person.roll(4) as f32;
            person.need = person.new_need(p.job);
            if p.vendor {
                person.satisfied_until = f32::INFINITY;
                person.arrived = true;
            } else {
                // Stagger departures. A resident with no errand needs no route.
                person.plan = Plan::Idle;
                person.arrived = true;
                person.idle_until = person.roll(48) as f32 * 0.25;
            }
            people.push(person);
        }
        Ok(Self {
            settings: Arc::new(settings.clone()),
            people,
            chats: vec![],
            time: 0.,
            last: 0.,
            counts: Counts::default(),
            clock: Clock::default(),
            stories: Stories::new()?,
            speakers: settings
                .schedule
                .iter()
                .flat_map(|s| &s.temples)
                .map(|t| {
                    settings
                        .residents
                        .iter()
                        .position(|p| p.name == t.speaker)
                        .unwrap()
                })
                .collect(),
            faith_events: Default::default(),
            bonds: BTreeMap::new(),
        })
    }
    pub(super) fn bind_clips(
        &mut self,
        clips: &BTreeMap<u64, ResidentClips>,
    ) -> Result<(), String> {
        for p in &mut self.people {
            p.clips = Some(
                *clips
                    .get(&p.actor)
                    .ok_or("unresolved village clips")?,
            );
        }
        Ok(())
    }

    // Only override a settled idle pose. Moving and combat animations retain control.
    pub(super) fn animate(
        &self,
        world: &mut io_game::PluginWorld<super::Event>,
    ) -> Result<(), Error> {
        for (i, p) in self.people.iter().enumerate() {
            let Some(ResidentClips { idle, talk, seated, sleep }) = p.clips else {
                continue;
            };
            let old = world
                .item(p.actor)
                .and_then(|x| x.animation.as_ref())
                .ok_or(Error::InvalidWorld)?;
            if old.transitioning()
                || (old.clip() != idle && old.clip() != talk && Some(old.clip()) != seated
                    && Some(old.clip()) != sleep)
            {
                continue;
            }
            let speaking = !p.in_combat
                && self
                    .chat(i)
                    .is_some_and(|c| c.thread.is_some() && (c.asker == i) != c.reply);
            let clip = if !p.in_combat && p.arrived && p.plan == Plan::Sleep {
                sleep.unwrap_or(idle)
            } else if !p.in_combat && p.arrived && matches!(p.plan, Plan::Service(_) | Plan::Supper) {
                seated.unwrap_or(idle)
            } else if speaking {
                talk
            } else {
                idle
            };
            if old.clip() != clip {
                let mut state = io_world::AnimationState::looping(clip);
                state.set_root_motion(io_types::RootMotion::InPlace);
                let next = old
                    .transition_to(state, if Some(clip) == sleep { 0.8 } else if Some(clip) == seated { 0.45 } else { 0.18 })
                    .map_err(|_| Error::InvalidWorld)?;
                if !world.set_animation(p.actor, next) {
                    return Err(Error::InvalidWorld);
                }
            }
        }
        Ok(())
    }
    pub(super) fn controls(&self, actor: u64) -> bool {
        self.people.iter().any(|p| p.actor == actor)
    }
    pub fn last_social_update(&self) -> f64 {
        self.last
    }
    pub fn bond_count(&self) -> usize {
        self.bonds.len()
    }
    pub fn counts(&self) -> Counts {
        self.counts
    }
    pub fn friendship(&self, a: u64, b: u64) -> u8 {
        self.bonds.get(&(a.min(b), a.max(b))).copied().unwrap_or(0)
    }
    fn chat(&self, i: usize) -> Option<&Chat> {
        self.chats.iter().find(|c| c.asker == i || c.other == i)
    }
    pub fn residents(&self) -> impl Iterator<Item = Resident<'_>> {
        self.people.iter().enumerate().map(|(i, p)| {
            let profile = &self.settings.residents[i];
            let chat = self.chat(i);
            let partner =
                chat.map(|c| self.people[if c.asker == i { c.other } else { c.asker }].actor);
            let speech = chat
                .filter(|c| (c.asker == i) != c.reply)
                .map(|c| c.line.as_ref())
                .or_else(|| {
                    self.speakers
                        .iter()
                        .position(|&n| n == i)
                        .and_then(|k| self.sermon_line(k))
                });
            let temple = p.plan.temple();
            let listening =
                p.arrived && !p.in_combat && temple.and_then(|k| self.sermon_line(k)).is_some();
            let activity = match (partner, p.plan, p.arrived) {
                _ if p.in_combat => "In combat",
                (Some(_), _, _) => "Talking",
                (_, Plan::Supper, false) => "Going home",
                (_, Plan::Supper, true) => "At supper",
                (_, Plan::Sleep, false) => "Going to bed",
                (_, Plan::Sleep, true) => "Sleeping",
                (_, Plan::Service(_), false) => "To church",
                (_, Plan::Service(_), true) if listening => "Listening",
                (_, Plan::Service(_), true) => "Waiting for the sermon",
                (_, Plan::Work, true) if profile.job == Job::Priestess => profile.job.task(),
                (_, Plan::Idle, _) => "Idle",
                (_, Plan::Work, true) if p.stock >= 3 => "Tending stock",
                (_, Plan::Work, true) => profile.job.task(),
                (_, Plan::Work, false) => "To work",
                (_, Plan::Visit(_), true) => "Waiting",
                (_, Plan::Visit(_), false) => "On an errand",
                (_, Plan::Walk(_), true) => "Resting",
                (_, Plan::Walk(_), false) => "Strolling",
            };
            Resident {
                actor: p.actor,
                name: &profile.name,
                job: profile.job,
                activity,
                partner,
                speech,
                stock: p.stock,
                vendor: profile.vendor,
                attending: temple.is_some() && !p.in_combat,
                temple,
                preference: p.beliefs.preference(),
                devotion: &p.beliefs.scores,
                listening,
                social: chat.is_some_and(|c| c.thread.is_some()),
                friendship: partner.map_or(0, |j| self.friendship(p.actor, j)),
                in_combat: p.in_combat,
                idle: !p.in_combat && partner.is_none() && p.plan == Plan::Idle,
                working: !p.in_combat && partner.is_none() && p.arrived && p.plan == Plan::Work,
                walking: !p.in_combat && partner.is_none() && !p.arrived,
            }
        })
    }

    fn destination(&self, i: usize) -> Vec3 {
        match self.people[i].plan {
            Plan::Service(k) => {
                point(self.settings.residents[i].faiths[&self.temples()[k].name].service_spot)
            }
            Plan::Supper => point(self.settings.residents[i].home.as_ref().unwrap().seat),
            Plan::Sleep => point(self.settings.residents[i].home.as_ref().unwrap().bed),
            Plan::Idle => self.people[i].pos,
            Plan::Work => self.people[i].work,
            Plan::Walk(k) => point(self.settings.commons[k]),
            Plan::Visit(k) => point(self.settings.residents[k].counter),
        }
    }
    // Only a nearby, visible pair can exchange information or stock. Check again at reply time.
    fn close(&self, i: usize, j: usize, presence: Presence<'_>) -> bool {
        let (a, b) = (&self.people[i], &self.people[j]);
        !a.in_combat
            && !b.in_combat
            && (0.6..=2.85).contains(&distance(a.pos, b.pos))
            && presence.visible(a.actor, b.actor)
    }
    fn reply(&mut self, i: usize, j: usize, request: Option<Job>, now: f32) -> String {
        let profiles = &self.settings.residents;
        let Some(need) = request else {
            let goods = profiles[j].job.goods();
            return match self.people[j].stock {
                0 => format!("Out of {goods} already."),
                3 => format!("Slow. No one wants {goods} today."),
                _ => format!("A little {goods} to spare."),
            };
        };
        if profiles[j].vendor && profiles[j].job == need {
            if self.people[j].stock == 0 {
                return "Sold out. Try me later.".into();
            }
            self.people[j].stock -= 1;
            self.counts.exchanges += 1;
            let p = &mut self.people[i];
            p.satisfied_until = now + 25.;
            p.shopped = true;
            p.lead = None;
            p.need = p.new_need(profiles[i].job);
            return format!("Here, take my {}.", need.goods());
        }
        // A resident knows their neighborhood's trades, not the suppliers' live inventory.
        let tip = self
            .people
            .iter()
            .enumerate()
            .filter(|(k, _)| profiles[*k].vendor && profiles[*k].job == need)
            .min_by(|(_, a), (_, b)| {
                distance(a.work, self.people[j].work)
                    .total_cmp(&distance(b.work, self.people[j].work))
            });
        if let Some((k, _)) = tip {
            self.people[i].lead = Some(k);
            self.counts.tips += 1;
            format!("Ask {} for {}.", profiles[k].name, need.goods())
        } else {
            "I haven't seen any today.".into()
        }
    }
    fn conversations(&mut self, now: f32, presence: Presence<'_>) {
        for k in (0..self.chats.len()).rev() {
            let c = &self.chats[k];
            let (i, j) = (c.asker, c.other);
            let age = now - c.start;
            let turn = if c.thread.is_some() { 6. } else { 3. };
            if age >= turn * 2. || !self.close(i, j, presence) {
                self.chats.swap_remove(k);
                for (a, b) in [(i, j), (j, i)] {
                    let p = &mut self.people[a];
                    p.company = 0.;
                    p.free_at = now + 6.;
                    p.last_peer = Some(b);
                    p.since += age;
                    if let Plan::Visit(destination) = p.plan {
                        if destination == b || p.lead != Some(destination) {
                            if destination == b {
                                p.lead = None;
                            }
                            p.set_plan(Plan::Work, now);
                        }
                    }
                }
            } else if age >= turn && !c.reply {
                let answer = if let Some(thread) = c.thread.clone() {
                    let (a, b) = (self.people[i].actor, self.people[j].actor);
                    let bond = self.bonds.entry((a.min(b), a.max(b))).or_default();
                    *bond = bond.saturating_add(1);
                    self.answer_topic(i, j, thread, presence)
                } else {
                    self.reply(i, j, c.asking_for, now)
                };
                self.chats[k].line = answer.into();
                self.chats[k].reply = true;
            }
        }
    }
    fn pair(&mut self, now: f32, presence: Presence<'_>) {
        if self.phase() == Phase::Night {
            return;
        }
        let supper = self.phase() == Phase::Supper;
        let evening = self.phase().service();
        // Only match pairs who both prefer the interaction. Give deliveries priority,
        // then choose the closest pair before considering the remaining neighbors.
        let mut candidates = Vec::new();
        for (i, a) in self.people.iter().enumerate() {
            if (supper && !(a.plan == Plan::Supper && a.arrived))
                || (evening && !matches!(a.plan, Plan::Idle | Plan::Walk(_)))
                || a.in_combat
                || now < a.free_at
                || self.chat(i).is_some()
            {
                continue;
            }
            for (j, b) in self.people.iter().enumerate().skip(i + 1) {
                let d = distance(a.pos, b.pos);
                if b.in_combat || d > 2.85 || now < b.free_at || self.chat(j).is_some() {
                    continue;
                }
                if supper && (!b.arrived || b.plan != Plan::Supper
                    || self.settings.residents[i].home.as_ref().unwrap().house
                        != self.settings.residents[j].home.as_ref().unwrap().house)
                {
                    continue;
                }
                if evening
                    && (!matches!(b.plan, Plan::Idle | Plan::Walk(_)) || !self.shared_area(i, j))
                {
                    continue;
                }
                let supply = |p: &Person, k: usize| {
                    now >= p.satisfied_until
                        && self.settings.residents[k].vendor
                        && self.settings.residents[k].job == p.need
                        && self.people[k].stock > 0
                };
                let sale = !supper && !evening && (supply(a, j) || supply(b, i));
                if self.phase() == Phase::Afternoon && !sale {
                    continue;
                }
                let familiarity = i32::from(self.friendship(a.actor, b.actor).min(5));
                let repeats = a.last_peer == Some(j) || b.last_peer == Some(i);
                let bonus = if sale {
                    175
                } else if repeats {
                    -65 + familiarity * 6
                } else {
                    familiarity * 6
                };
                let willing = |p: &Person| {
                    p.mind.choose(p.plan.choice(), false, false, Some(bonus)) == Choice::Talk
                };
                if !willing(a) || !willing(b) || !self.close(i, j, presence) {
                    continue;
                }
                let first = supply(a, j)
                    || (!supply(b, i)
                        && (a.satisfied_until, -a.company) <= (b.satisfied_until, -b.company));
                candidates.push((
                    !sale,
                    d - familiarity as f32 * 0.18,
                    if first { (i, j) } else { (j, i) },
                ));
            }
        }
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for (casual, _, (i, j)) in candidates {
            if self.chat(i).is_some() || self.chat(j).is_some() {
                continue;
            }
            let at_meeting = casual && self.shared_area(i, j);
            let familiar = self.friendship(self.people[i].actor, self.people[j].actor) > 0;
            let a = &mut self.people[i];
            let name = &self.settings.residents[j].name;
            let goods = a.need.goods();
            let supplier =
                self.settings.residents[j].vendor && self.settings.residents[j].job == a.need;
            let asking_for =
                (now >= a.satisfied_until && (supplier || a.lead.is_none())).then_some(a.need);
            let line = match (asking_for.is_none(), supplier, a.roll(3)) {
                (true, _, _) => format!("How is business, {name}?"),
                (_, true, 0) => format!("{name}, can you spare some {goods}?"),
                (_, true, _) => format!("Any {goods} left, {name}?"),
                (_, _, 0) => format!("Who has {goods} today?"),
                (_, _, 1) => format!("Seen anyone selling {goods}?"),
                (_, _, _) => format!("I'm looking for {goods}, {name}."),
            };
            let social = supper || at_meeting && (evening || a.lead.is_some() || a.roll(3) != 0);
            let (line, thread) = if social {
                let pool = if supper {
                    "supper"
                } else if evening {
                    "evening"
                } else if familiar {
                    "familiar"
                } else {
                    "morning"
                };
                let pairs = &self.settings.schedule.as_ref().unwrap().small_talk[pool];
                let [question, answer] = &pairs[a.roll(pairs.len())];
                let (line, thread) =
                    self.open_topic(i, j, (question.clone(), answer.clone()), presence);
                (line, Some(thread))
            } else {
                (line, None)
            };
            self.chats.push(Chat {
                thread,
                asker: i,
                other: j,
                start: now,
                asking_for,
                reply: false,
                line: line.into(),
            });
            self.counts.conversations += 1;
        }
    }
    fn shared_area(&self, i: usize, j: usize) -> bool {
        let Some(s) = &self.settings.schedule else {
            return false;
        };
        self.settings.residents[i].hangouts.iter().any(|area| {
            self.settings.residents[j].hangouts.contains(area)
                && [i, j].into_iter().all(|n| {
                    s.areas[area].iter().any(|&k| {
                        distance(point(self.settings.commons[k]), self.people[n].pos) < 1.55
                    })
                })
        })
    }
    fn stroll(&mut self, i: usize, now: f32) {
        if let Some(schedule) = &self.settings.schedule {
            let areas = &self.settings.residents[i].hangouts;
            let first = self.people[i].roll(areas.len());
            for offset in 0..areas.len() {
                let spots = &schedule.areas[&areas[(first + offset) % areas.len()]];
                let start = self.people[i].roll(spots.len());
                for n in 0..spots.len() {
                    let k = spots[(n + start) % spots.len()];
                    let dest = point(self.settings.commons[k]);
                    if self
                        .people
                        .iter()
                        .all(|p| p.plan != Plan::Walk(k) && distance(p.pos, dest) > 1.)
                    {
                        self.people[i].set_plan(Plan::Walk(k), now);
                        return;
                    }
                }
            }
            self.people[i].set_plan(Plan::Idle, now);
            return;
        }
        let places = &self.settings.commons;
        let first = self.people[i].roll(places.len());
        for offset in 0..places.len() {
            let k = (first + offset) % places.len();
            if (3.0..=38.).contains(&distance(point(places[k]), self.people[i].pos))
                && !self.people.iter().any(|p| p.plan == Plan::Walk(k))
            {
                self.people[i].set_plan(Plan::Walk(k), now);
                return;
            }
        }
        self.people[i].set_plan(Plan::Work, now);
    }

    fn begin_phase(&mut self, now: f32) {
        let phase = self.phase();
        if phase == Phase::Sermon {
            return;
        }
        self.chats.clear();
        if phase == Phase::Morning {
            self.faith_events = Default::default();
            self.new_memory_day();
            for p in &mut self.people {
                p.beliefs.new_day();
            }
        }
        for (p, profile) in self.people.iter_mut().zip(&self.settings.residents) {
            if phase == Phase::Morning {
                p.shopped = false;
            }
            if phase.service() && profile.job != Job::Priestess {
                // The market closes, but a place in the church is only an option.
                if matches!(p.plan, Plan::Visit(_)) {
                    p.set_plan(Plan::Idle, now);
                }
                p.reconsider_at = now;
                continue;
            }
            let plan = match phase {
                Phase::Morning if !profile.vendor => Plan::Idle,
                Phase::Supper => Plan::Supper,
                Phase::Night => Plan::Sleep,
                _ => Plan::Work,
            };
            p.set_plan(plan, now);
            // Spread searches across ticks instead of launching a town-wide burst.
            p.retry_at = now + p.roll(32) as f32 * 0.25;
        }
    }

    // Read the previous tick's intentions for every resident before applying new
    // choices. A friend's decision cannot cascade through the roster in one tick.
    fn evening_facts(&self, i: usize, presence: Presence<'_>) -> Option<EveningFacts> {
        if !self.phase().service() || self.speakers.contains(&i) {
            return None;
        }
        let schedule = self.settings.schedule.as_ref()?;
        let p = &self.people[i];
        let profile = &self.settings.residents[i];
        let gathering = self.phase() == Phase::Gathering;
        let mut seconds_left = schedule.sermon_seconds - self.clock.elapsed;
        if gathering {
            seconds_left += schedule.gathering_seconds;
        }
        let danger = self.people.iter().any(|q| {
            q.in_combat && distance(q.pos, p.pos) <= 12. && presence.visible(p.actor, q.actor)
        });
        schedule
            .temples
            .iter()
            .enumerate()
            .map(|(k, t)| {
                let practice = &profile.faiths[&t.name];
                let friends = self
                    .people
                    .iter()
                    .filter(|q| {
                        q.plan == Plan::Service(k)
                            && !q.in_combat
                            && self.friendship(p.actor, q.actor) >= 2
                    })
                    .take(3)
                    .count() as u8;
                EveningFacts {
                    temple: k,
                    gathering,
                    seconds_left: seconds_left as f32,
                    devotion: p.beliefs.scores[k],
                    affinity: practice.priestess_affinity,
                    priestess_bond: self.friendship(p.actor, self.people[self.speakers[k]].actor),
                    friends,
                    danger,
                    meters: distance(p.pos, point(practice.service_spot)),
                    pending_errand: p.lead.is_some() && !p.shopped,
                    sociability: profile.sociability,
                    vendor: profile.vendor,
                }
            })
            .max_by_key(|e| e.rank())
    }

    fn choose_evening(&mut self, i: usize, now: f32) {
        let p = &mut self.people[i];
        // Once accepted, finish the trip and stay for the service. Combat preempts it.
        if p.plan.temple().is_some() || now < p.reconsider_at || self.speakers.contains(&i) {
            return;
        }
        p.reconsider_at = now + 5.;
        let current = p.plan.choice();
        let chosen = p.mind.choose(current, true, false, None);
        if current == chosen {
            if matches!(p.plan, Plan::Walk(_)) && p.arrived {
                p.set_plan(Plan::Idle, now);
                p.reconsider_at = p.idle_until;
            }
            return;
        }
        match chosen {
            Choice::Attend => {
                p.set_plan(Plan::Service(p.mind.selected_temple()), now);
                p.retry_at = now + p.roll(24) as f32 * 0.25;
            }
            Choice::Work => p.set_plan(Plan::Work, now),
            Choice::Idle => p.set_plan(Plan::Idle, now),
            Choice::Walk => self.stroll(i, now),
            Choice::Visit | Choice::Talk => unreachable!("no sale or partner offered"),
        }
    }

    fn choose_scheduled(&mut self, i: usize, now: f32, status: Status) {
        let phase = self.phase();
        let p = &self.people[i];
        let age = now - p.since;
        if !p.arrived
            && now >= p.retry_at
            && age > 1.5
            && matches!(
                status,
                Status::Blocked | Status::Failed | Status::Unreachable
            )
        {
            let p = &mut self.people[i];
            match p.plan {
                Plan::Visit(_) => {
                    p.lead = None;
                    p.set_plan(Plan::Work, now);
                }
                Plan::Walk(_) => p.set_plan(Plan::Idle, now),
                _ => {
                    p.since = now;
                    p.retry_at = now + 1. + p.roll(10) as f32 * 0.25;
                }
            }
            return;
        }
        if matches!(phase, Phase::Supper | Phase::Night) {
            return;
        }
        if phase.service() {
            return self.choose_evening(i, now);
        }
        if self.settings.residents[i].vendor {
            return;
        }
        if phase == Phase::Morning {
            match p.plan {
                Plan::Walk(_) if p.arrived => self.people[i].set_plan(Plan::Idle, now),
                Plan::Idle if now >= p.idle_until => self.stroll(i, now),
                _ => {}
            }
            return;
        }
        if let Plan::Visit(_) = p.plan {
            if (p.arrived && age > 5.) || age > 135. {
                self.people[i].lead = None;
                self.people[i].set_plan(Plan::Work, now);
            }
            return;
        }
        if self.speakers.contains(&i) || p.shopped || now < p.retry_at || now < p.satisfied_until {
            return;
        }
        // Only a resident with a lead may claim a free counter. All others work.
        if let Some(k) = p.lead {
            if self.people[k].arrived
                && !self.people[k].in_combat
                && !self.people.iter().any(|q| q.plan == Plan::Visit(k))
                && p.mind.choose(Choice::Work, true, true, None) == Choice::Visit
            {
                self.people[i].set_plan(Plan::Visit(k), now);
                self.counts.visits += 1;
            }
        }
    }

    fn choose(&mut self, i: usize, now: f32, status: Status) {
        if self.settings.schedule.is_some() {
            return self.choose_scheduled(i, now, status);
        }
        let p = &self.people[i];
        if self.settings.residents[i].vendor || (p.plan == Plan::Idle && now < p.idle_until) {
            return;
        }
        let age = now - p.since;
        if !p.arrived
            && (age > 135.
                || (age > 1.5
                    && matches!(
                        status,
                        Status::Unreachable | Status::Blocked | Status::Failed
                    )))
        {
            self.people[i].lead = None;
            self.stroll(i, now);
            return;
        }
        if p.arrived && matches!(p.plan, Plan::Visit(_)) && age > 4. {
            self.people[i].lead = None;
            self.people[i].set_plan(Plan::Work, now);
            return;
        }
        let visit = p.lead.filter(|&k| {
            !self
                .people
                .iter()
                .enumerate()
                .any(|(j, q)| j != i && q.plan == Plan::Visit(k))
        });
        // A stroll ends with a break at the commons unless there's an errand.
        if matches!(p.plan, Plan::Walk(_)) && p.arrived && visit.is_none() {
            self.people[i].set_plan(Plan::Idle, now);
            return;
        }
        let free = match p.plan {
            Plan::Idle => true,
            Plan::Visit(_) | Plan::Service(_) | Plan::Supper | Plan::Sleep => false,
            Plan::Walk(_) => p.arrived && age >= 2.,
            Plan::Work => p.arrived && age >= 4. || (visit.is_some() && age >= 1.),
        };
        match p.mind.choose(p.plan.choice(), free, visit.is_some(), None) {
            Choice::Idle => self.people[i].set_plan(Plan::Idle, now),
            Choice::Visit if !matches!(p.plan, Plan::Visit(_)) => {
                self.people[i].set_plan(Plan::Visit(visit.unwrap()), now);
                self.counts.visits += 1;
            }
            Choice::Walk if matches!(p.plan, Plan::Walk(_)) && free => {
                self.people[i].set_plan(Plan::Idle, now)
            }
            Choice::Walk if !matches!(p.plan, Plan::Walk(_)) => self.stroll(i, now),
            Choice::Work if p.plan != Plan::Work => self.people[i].set_plan(Plan::Work, now),
            _ => {}
        }
    }
    // Both execution modes publish positions before this pass. All social
    // choices read the same prior intentions before travel plans change.
    fn social_update(&mut self, elapsed: f32, presence: Presence<'_>) {
        let now = self.time as f32;
        self.conversations(now, presence);
        for i in 0..self.people.len() {
            if self.people[i].in_combat || self.chat(i).is_some() {
                continue;
            }
            let evening = self.evening_facts(i, presence);
            let dest = self.destination(i);
            let p = &mut self.people[i];
            let arrived = distance(dest, p.pos) < 0.42;
            if arrived != p.arrived {
                p.since = now;
                p.arrived = arrived;
            }
            let social = f32::from(self.settings.residents[i].sociability);
            p.company = (p.company + elapsed * (1.4 + social * 0.043)).min(90.);
            if arrived && p.plan == Plan::Work && self.settings.residents[i].job != Job::Priestess {
                if p.stock < 3 {
                    p.working += elapsed;
                }
                if p.working >= 5. {
                    p.stock += 1;
                    self.counts.produced += 1;
                    p.working -= 5.;
                }
                let diligence = f32::from(self.settings.residents[i].diligence);
                p.routine = (p.routine + elapsed * (3.6 - diligence * 0.033)).min(100.);
            } else if p.plan != Plan::Work {
                p.routine = (p.routine - elapsed * 4.5).max(0.);
            }
            p.mind.evaluate(
                Duration::from_secs_f64(self.time),
                Facts {
                    evening,
                    stock: p.stock,
                    diligence: self.settings.residents[i].diligence,
                    routine: p.routine,
                    company: p.company,
                    lead: p.lead.is_some(),
                },
            );
        }
        self.hear_sermons(elapsed, presence);
        self.pair(now, presence);
    }

    pub(super) fn update(
        &mut self,
        dt: f32,
        world: &dyn WorldView,
        movement: &mut TraversalService,
        bindings: &mut [Behavior],
        battle: Option<&super::battle::Battle>,
    ) -> Result<(), Error> {
        self.time += f64::from(dt);
        // Battle takes ownership immediately, independent of the social tick.
        let mut handoff = false;
        if let Some(schedule) = &self.settings.schedule {
            if self.clock.advance(schedule, f64::from(dt)) {
                self.begin_phase(self.time as f32);
                handoff = true;
            }
        }
        if let Some(battle) = battle {
            for p in &mut self.people {
                let active = battle.engaged(p.actor) || movement.local_action_active(p.actor);
                if active != p.in_combat {
                    p.in_combat = active;
                    if active && p.plan.temple().is_some() {
                        p.set_plan(Plan::Idle, self.time as f32);
                        p.reconsider_at = 0.;
                    }
                    bindings[p.binding].deferred_goal = None;
                    handoff = true;
                }
            }
        }
        if !handoff && self.time - self.last < 0.24 {
            return Ok(());
        }
        let elapsed = (self.time - self.last) as f32;
        self.last = self.time;
        let now = self.time as f32;
        let TraversalService::Surface(m) = movement else {
            return Err(Error::InvalidInput);
        };
        for p in &mut self.people {
            p.pos = world
                .item(p.actor)
                .ok_or(Error::InvalidWorld)?
                .transform
                .anchor;
        }
        self.social_update(elapsed, Presence::Physical(world));
        for i in 0..self.people.len() {
            let index = self.people[i].binding;
            let b = &mut bindings[index];
            let feedback = m.actor(b.actor).ok_or(Error::InvalidWorld)?;
            if !feedback.execution.grounded || m.local_action_active(b.actor) {
                continue;
            }
            let peer = self
                .chat(i)
                .map(|c| if i == c.asker { c.other } else { c.asker });
            if peer.is_none() && !self.people[i].in_combat {
                self.choose(i, now, feedback.status);
            }
            let p = &self.people[i];
            let facing = if p.in_combat {
                None
            } else if p.arrived && matches!(p.plan, Plan::Supper | Plan::Sleep) {
                let home = self.settings.residents[i].home.as_ref().unwrap();
                // Keep bodies aligned with their bench or pillow during dialogue.
                Some(if p.plan == Plan::Supper {
                    point(home.table) - point(home.seat)
                } else {
                    point(home.foot) - point(home.bed)
                })
            } else if let Some(j) = peer {
                Some(self.people[j].pos - p.pos)
            } else if p.arrived && p.plan.temple().is_some() {
                Some(self.people[self.speakers[p.plan.temple().unwrap()]].work - p.pos)
            } else if p.arrived && p.plan == Plan::Work {
                Some(point(self.settings.residents[i].counter) - p.work)
            } else {
                None
            };
            let goal = if peer.is_none() && !p.arrived && now >= p.retry_at {
                let dest = self.destination(i);
                let target = if let Some(h) = &self.settings.residents[i].home {
                    self.people[i].approach_target(h, dest)
                } else {
                    dest
                };
                Some(NavigationGoal::Position(target))
            } else {
                None
            };
            let p = &self.people[i];
            // Change facing only at transitions. The same motor still integrates rotation.
            if facing != p.facing {
                let mut executor = m.executor(b.actor).ok_or(Error::InvalidWorld)?.clone();
                executor.face(facing)?;
                b.ticket = m
                    .replace_executor(b.ticket, executor, world)
                    .map_err(|_| Error::InvalidWorld)?;
                self.people[i].facing = facing;
            }
            if !self.people[i].in_combat && (goal != b.requested || b.deferred_goal.is_some()) {
                b.deferred_goal = Some(goal);
            }
        }
        Ok(())
    }
}
