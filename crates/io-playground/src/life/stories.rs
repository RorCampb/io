//! Village policy for the two composable plugins. The journal is output only.
//! All topic selection reads the speaker's own observations.
use super::{distance, Discussion, Presence, Village};
use io_conversation::{Move, Turns};
use io_memory::{Costs, Entry, Fact, Memory, Recall};
use serde::Serialize;
use std::{sync::Arc, time::Duration};

const DAY: u64 = 1440;
const MAX_HOPS: usize = 3;
#[derive(Clone, Debug)]
pub(super) struct Detail {
    temple: usize,
    quote: String,
}
type Evidence = Entry<usize, &'static str, Detail>;
pub(super) type Album = Memory<usize, &'static str, Detail>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Attend,
    Faith,
    Answer,
    SmallTalk,
    Report,
    CheckIn,
    Remember,
    Confirm,
    Sympathize,
    Question,
    Approve,
    Reflect,
}

#[derive(Clone, Debug, Serialize)]
pub struct News {
    pub minute: u32,
    pub id: u64,
    pub speaker: usize,
    pub partner: Option<usize>,
    pub act: Act,
    pub tag: &'static str,
    pub temple: usize,
    pub line: String,
    pub audience: Vec<usize>,
    pub learned: Vec<usize>,
    pub path: Vec<usize>,
    /// Index in today's journal of the actual utterance being answered.
    pub reply_to: Option<usize>,
}
#[derive(Clone, Debug)]
pub(super) enum Thread {
    Small(String),
    Faith(Discussion, usize),
    Story { opening: usize, known: bool },
}
#[derive(Clone, Debug)]
pub(super) struct Stories {
    next: u64,
    recall: Recall,
    turns: Turns<Act>,
    journal: Arc<Vec<News>>,
}
impl Stories {
    pub fn new() -> Result<Self, &'static str> {
        use Act::*;
        let open = |key| Move { key, after: vec![] };
        let response = |key| Move {
            key,
            after: vec![Report],
        };
        let turns = Turns::new(
            vec![
                open(Faith),
                open(SmallTalk),
                open(Report),
                open(CheckIn),
                Move {
                    key: Answer,
                    after: vec![Faith, SmallTalk],
                },
                Move {
                    key: Confirm,
                    after: vec![CheckIn],
                },
                response(Remember),
                response(Sympathize),
                response(Question),
                response(Approve),
                response(Reflect),
            ],
            22,
        )?;
        Ok(Self {
            next: 1,
            recall: Recall::new()?,
            turns,
            journal: Default::default(),
        })
    }
    pub fn clear_day(&mut self) {
        self.journal = Default::default();
    }
}
fn time(day: u64, minute: u32) -> Duration {
    // One graph time unit per in-world minute, including phase skips.
    Duration::from_secs((day - 1) * DAY + u64::from(minute))
}
impl Village {
    pub fn news(&self) -> &[News] {
        &self.stories.journal
    }
    pub(super) fn new_memory_day(&mut self) {
        self.stories.clear_day();
        let cutoff = time(self.day().saturating_sub(3).max(1), 0);
        for p in &mut self.people {
            p.memory.forget_before(cutoff);
        }
    }
    fn audience(&self, actor: usize, partner: Option<usize>, presence: Presence<'_>) -> Vec<usize> {
        let p = &self.people[actor];
        let range = if partner.is_some() { 3.5 } else { 5.0 };
        self.people
            .iter()
            .enumerate()
            .filter_map(|(i, q)| {
                (i == actor
                    || Some(i) == partner
                    || (!q.in_combat
                        && distance(p.pos, q.pos) <= range
                        && presence.visible(q.actor, p.actor)))
                .then_some(i)
            })
            .collect()
    }
    pub(super) fn observe(
        &mut self,
        actor: usize,
        partner: Option<usize>,
        temple: usize,
        speech: Option<(&'static str, &str, Option<usize>)>,
        presence: Presence<'_>,
    ) -> usize {
        let (tag, line, reply_to) = speech.unwrap_or(("attendance", "", None));
        let act = if reply_to.is_some() {
            Act::Answer
        } else if speech.is_some() {
            Act::Faith
        } else {
            Act::Attend
        };
        let id = self.stories.next;
        self.stories.next += 1;
        let minute = self.minutes();
        let fact = Arc::new(Fact {
            id,
            actor,
            tag,
            when: time(self.day(), minute),
            payload: Detail {
                temple,
                quote: line.into(),
            },
        });
        let audience = self.audience(actor, partner, presence);
        for &i in &audience {
            self.people[i].memory.witness(fact.clone());
        }
        let journal = Arc::make_mut(&mut self.stories.journal);
        journal.push(News {
            minute,
            id,
            speaker: actor,
            partner,
            act,
            tag,
            temple,
            line: line.into(),
            learned: audience.clone(),
            audience,
            path: vec![],
            reply_to,
        });
        journal.len() - 1
    }
    pub(super) fn open_topic(
        &mut self,
        i: usize,
        j: usize,
        small: (String, String),
        presence: Presence<'_>,
    ) -> (String, Thread) {
        use Act::*;
        let discussion = self.discussion(i, j);
        let minute = self.minutes();
        let now = time(self.day(), minute);
        let people = &self.people;
        let memory = &people[i].memory;
        let recall = self.stories.recall.best(
            now,
            memory.entries(),
            Costs {
                unit: Duration::from_secs(DAY),
                age: 5,
                hop: 4,
                repeat: 18,
            },
            |e| {
                let who = e.fact.actor;
                if who == i
                    || e.hops() >= MAX_HOPS
                    || e.told().len() >= 2
                    || e.path().contains(&j)
                    || e.told().contains(&j)
                    || (who == j && e.hops() != 0)
                {
                    return None;
                }
                let bond = people[i].actor;
                let friend = self
                    .bonds
                    .get(&(bond.min(people[who].actor), bond.max(people[who].actor)))
                    .copied()
                    .unwrap_or(0);
                // Interesting news varies by pair; no access to the listener's memories.
                let interest = (e.fact.id * 17 + 13 * j as u64 + u64::from(minute)) % 19;
                Some(
                    56 + interest as i32
                        + 2 * i32::from(friend.min(4))
                        + 6 * i32::from(who == j)
                        + 5 * i32::from(e.fact.tag != "attendance")
                        + 6 * i32::from(e.hops() > 0),
                )
            },
        );
        let act = self
            .stories
            .turns
            .choose(now, None, |m| match m {
                Faith => discussion.as_ref().map(|_| 100),
                SmallTalk => Some(63),
                CheckIn | Report => recall
                    .as_ref()
                    .filter(|r| (r.action.fact.actor == j) == (m == CheckIn))
                    .map(|r| r.utility),
                _ => None,
            })
            .unwrap();
        match act {
            Faith => {
                let d = discussion.unwrap();
                let index = self.observe(
                    i,
                    Some(j),
                    d.temple,
                    Some((d.topic, &d.line, None)),
                    presence,
                );
                (d.line.clone(), Thread::Faith(d, index))
            }
            SmallTalk => (small.0, Thread::Small(small.1)),
            CheckIn | Report => {
                let e = recall.unwrap().action.clone();
                let fact = &e.fact;
                let temple = fact.payload.temple;
                let line = retell(
                    &e,
                    act,
                    &self.settings.residents[fact.actor].name,
                    &self.temples()[temple].name,
                );
                let known = people[j].memory.get(fact.id).is_some();
                let audience = self.audience(i, Some(j), presence);
                let learned = audience
                    .iter()
                    .copied()
                    .filter(|&n| self.people[n].memory.hear(&e, now, MAX_HOPS))
                    .collect();
                self.people[i].memory.shared(fact.id, j);
                let journal = Arc::make_mut(&mut self.stories.journal);
                journal.push(News {
                    minute,
                    id: fact.id,
                    speaker: i,
                    partner: Some(j),
                    act,
                    tag: fact.tag,
                    temple,
                    line: line.clone(),
                    learned,
                    audience,
                    path: e.path().to_vec(),
                    reply_to: None,
                });
                (
                    line,
                    Thread::Story {
                        opening: journal.len() - 1,
                        known,
                    },
                )
            }
            _ => unreachable!(),
        }
    }
    pub(super) fn answer_topic(
        &mut self,
        i: usize,
        j: usize,
        thread: Thread,
        presence: Presence<'_>,
    ) -> String {
        use Act::*;
        let minute = self.minutes();
        let now = time(self.day(), minute);
        let (previous, known) = match &thread {
            Thread::Small(_) => (SmallTalk, false),
            Thread::Faith(..) => (Faith, false),
            Thread::Story { opening, known } => (self.news()[*opening].act, *known),
        };
        let scores = &self.people[j].beliefs;
        let story = match thread {
            Thread::Story { opening, .. } => Some(&self.stories.journal[opening]),
            _ => None,
        };
        let act = self
            .stories
            .turns
            .choose(now, Some(previous), |m| {
                if matches!(m, Answer | Confirm) {
                    return Some(100);
                }
                let s = story?;
                match m {
                    Remember if known => Some(100),
                    Sympathize if matches!(s.tag, "doubt" | "uncertain" | "torn" | "curious") => {
                        Some(85)
                    }
                    Question if s.path.len() > 1 => Some(75),
                    Approve
                        if scores.preference() == Some(s.temple) && !matches!(s.tag, "resist") =>
                    {
                        Some(60)
                    }
                    Reflect => Some(40),
                    _ => None,
                }
            })
            .unwrap();
        match thread {
            Thread::Small(answer) => answer,
            Thread::Faith(d, index) => {
                self.observe(
                    j,
                    Some(i),
                    d.temple,
                    Some((d.reply, &d.answer, Some(index))),
                    presence,
                );
                self.apply_discussion(i, j, &d);
                d.answer
            }
            Thread::Story { opening, .. } => {
                let s = &self.stories.journal[opening];
                let answer = match act {
                    Confirm if s.tag == "attendance" => "Yes. I wanted to hear it for myself.",
                    Confirm => "I've been thinking about that ever since.",
                    Remember if s.tag == "attendance" => "I remember that service, too.",
                    Remember => "Word of that reached me too.",
                    Sympathize => "I've had questions like that myself.",
                    Question => "I'd sooner hear it from them.",
                    Approve if s.tag == "attendance" => "Maybe we'll meet at the next service.",
                    Approve => "It's good to hear people talking about it.",
                    Reflect => "I wonder what they'll do next.",
                    _ => unreachable!(),
                };
                let reply = News {
                    minute,
                    id: s.id,
                    speaker: j,
                    partner: Some(i),
                    act,
                    tag: s.tag,
                    temple: s.temple,
                    line: answer.into(),
                    learned: vec![],
                    audience: self.audience(j, Some(i), presence),
                    path: vec![],
                    reply_to: Some(opening),
                };
                Arc::make_mut(&mut self.stories.journal).push(reply);
                answer.into()
            }
        }
    }
}

fn retell(e: &Evidence, act: Act, name: &str, temple: &str) -> String {
    let tag = e.fact.tag;
    if act == Act::CheckIn {
        if tag == "attendance" {
            return format!("I saw you at {temple}. How was it?");
        }
        let quote = format!("You said '{}'", e.fact.payload.quote);
        return if quote.len() <= 47 {
            quote
        } else {
            "I remember what you said about faith.".into()
        };
    }
    let verb = match tag {
        "attendance" => format!("went to {temple}."),
        "invite" => format!("invited someone to {temple}."),
        "testify" => format!("spoke for {temple}."),
        "doubt" | "uncertain" => "voiced doubts.".into(),
        "torn" => "spoke of divided loyalties.".into(),
        "curious" => "asked about faith.".into(),
        "welcome" => "offered encouragement.".into(),
        "resist" => "stood firm.".into(),
        "consider" => "seemed open to a change.".into(),
        "agree" => "agreed with a believer.".into(),
        _ => "spoke about faith.".into(),
    };
    let prefix = if e.hops() > 0 { "I heard " } else { "" };
    let line = format!("{prefix}{name} {verb}");
    if line.len() <= 47 {
        line
    } else {
        format!("{prefix}{name} spoke about faith.")
    }
}
