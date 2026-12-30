#![forbid(unsafe_code)]
#![deny(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    clippy::disallowed_macros
)]
//! Personal observations and provenance. Hosts decide who perceived the event,
//! which tags to author, and what makes each memory relevant right now.
use io_decision::{arbitrate, Control, Proposal};
use io_nodes::{operations::saturating_subtract, Builder, Cadence::*, Instance, NodeId};
use std::{sync::Arc, time::Duration};

#[derive(Clone, Debug)]
pub struct Fact<A, T, P, K = u64> {
    /// Stable across every host which can exchange this fact.
    pub id: K,
    pub actor: A,
    pub when: Duration,
    pub tag: T,
    pub payload: P,
}

#[derive(Clone, Debug)]
pub struct Entry<A, T, P, K = u64> {
    pub fact: Arc<Fact<A, T, P, K>>,
    pub learned: Duration,
    // From the original observer through the current owner, inclusive.
    path: Vec<A>,
    told: Vec<A>,
}
impl<A, T, P, K> Entry<A, T, P, K> {
    pub fn path(&self) -> &[A] {
        &self.path
    }
    pub fn hops(&self) -> usize {
        self.path.len() - 1
    }
    pub fn told(&self) -> &[A] {
        &self.told
    }
}

#[derive(Clone, Debug)]
pub struct Memory<A, T, P, K = u64> {
    owner: A,
    capacity: usize,
    entries: Arc<Vec<Entry<A, T, P, K>>>,
}
impl<A: Copy + Eq, T: Clone, P: Clone, K: Copy + Eq> Memory<A, T, P, K> {
    pub fn new(owner: A, capacity: usize) -> Self {
        Self {
            owner,
            capacity,
            entries: Default::default(),
        }
    }
    pub fn entries(&self) -> &[Entry<A, T, P, K>] {
        &self.entries
    }
    pub fn get(&self, id: K) -> Option<&Entry<A, T, P, K>> {
        self.entries.iter().find(|e| e.fact.id == id)
    }
    pub fn forget_before(&mut self, cutoff: Duration) {
        if self.entries.iter().any(|e| e.fact.when < cutoff) {
            Arc::make_mut(&mut self.entries).retain(|e| e.fact.when >= cutoff);
        }
    }
    fn insert(&mut self, fact: Arc<Fact<A, T, P, K>>, learned: Duration, mut path: Vec<A>) -> bool {
        if self.capacity == 0 || self.get(fact.id).is_some() || path.contains(&self.owner) {
            return false;
        }
        path.push(self.owner);
        let entries = Arc::make_mut(&mut self.entries);
        if entries.len() == self.capacity {
            entries.remove(0);
        }
        entries.push(Entry {
            fact,
            learned,
            path,
            told: vec![],
        });
        true
    }
    pub fn witness(&mut self, fact: Arc<Fact<A, T, P, K>>) -> bool {
        let when = fact.when;
        self.insert(fact, when, vec![])
    }
    /// A retelling keeps the root, date and chain. Never turn hearsay into
    /// independent evidence or refresh the date through repeated exposures.
    pub fn hear(&mut self, source: &Entry<A, T, P, K>, now: Duration, max_hops: usize) -> bool {
        now >= source.learned
            && source.hops() < max_hops
            && self.insert(source.fact.clone(), now, source.path.clone())
    }
    /// Commit only when the owner actually spoke.
    pub fn shared(&mut self, id: K, with: A) {
        if let Some(e) = Arc::make_mut(&mut self.entries)
            .iter_mut()
            .find(|e| e.fact.id == id)
        {
            if !e.told.contains(&with) {
                e.told.push(with)
            }
        }
    }
}

#[derive(Clone, Debug)]
enum Op {
    Relevance,
    Age,
    Distance,
    Repetition,
    Rank,
}
#[derive(Clone, Debug)]
pub struct Recall {
    graph: Instance<Op, i32>,
    output: NodeId,
}
pub type Recalled<'a, A, T, P, K = u64> = Proposal<K, &'a Entry<A, T, P, K>>;

impl Recall {
    pub fn new() -> Result<Self, &'static str> {
        use Op::*;
        let mut g = Builder::new();
        let inputs = [Relevance, Age, Distance, Repetition].map(|op| g.add(op, EveryTick, []));
        let output = g.add(Rank, OnChange, inputs);
        Ok(Self {
            graph: g.finish(5)?.bind(),
            output,
        })
    }
    /// The caller supplies context and eligibility. Costs are per elapsed
    /// time unit, relay and previous audience, respectively.
    pub fn best<'a, A, T, P, K: Copy + Ord>(
        &mut self,
        now: Duration,
        entries: &'a [Entry<A, T, P, K>],
        cost: Costs,
        mut relevance: impl FnMut(&Entry<A, T, P, K>) -> Option<i32>,
    ) -> Option<Recalled<'a, A, T, P, K>> {
        use Op::*;
        arbitrate(
            Control::Open,
            entries.iter().filter_map(|e| {
                let value = relevance(e)?;
                let age = now
                    .checked_sub(e.fact.when)?
                    .as_nanos()
                    .checked_div(cost.unit.as_nanos())?;
                self.graph.evaluate(now, |op, inputs| match op {
                    Relevance => value,
                    Age => cost.age.saturating_mul(age.min(i32::MAX as u128) as i32),
                    Distance => cost.hop.saturating_mul(e.hops() as i32),
                    Repetition => cost.repeat.saturating_mul(e.told.len() as i32),
                    Rank => saturating_subtract(&inputs).expect("relevance and recall costs"),
                });
                Some(Proposal {
                    source: e.fact.id,
                    priority: 0,
                    utility: *self.graph.value(self.output)?,
                    action: e,
                })
            }),
        )
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Costs {
    pub unit: Duration,
    pub age: i32,
    pub hop: i32,
    pub repeat: i32,
}
