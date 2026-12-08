#![forbid(unsafe_code)]
//! Incremental A* over caller-defined states. A search owns its frontier and
//! predecessors. Borrow the domain for each slice, keeping its rules, inputs
//! and objective stable until completion. Start a new search if they change.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::Hash;

/// Keys identify equivalent states. Equal keys must agree on goal satisfaction,
/// successor choices and costs. Include every decision-relevant distinction
/// in the key. Payloads need no ordering, equality or hashing implementation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State<K, P> {
    pub key: K,
    pub payload: P,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transition<K, P, A> {
    pub destination: State<K, P>,
    pub action: A,
    pub cost: u64,
}

/// The domain owns the objective and produces legal, positive-cost transitions.
/// Expansion order should be deterministic. A single expansion must be bounded
/// by the caller if the search is used under a real-time budget.
pub trait Domain<K, P, A> {
    type Error;
    fn is_goal(&self, state: &State<K, P>) -> bool;

    /// Lower bound on remaining cost. The default gives uniform-cost search.
    fn heuristic(&self, _state: &State<K, P>) -> u64 {
        0
    }

    /// The output buffer is empty on entry and reused between expansions.
    fn expand(
        &mut self,
        state: &State<K, P>,
        out: &mut Vec<Transition<K, P, A>>,
    ) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Pending,
    Found,
    Exhausted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error<E> {
    Domain(E),
    ZeroCost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan<K, P, A> {
    pub cost: u64,
    /// In execution order. Empty when the initial state satisfies the goal.
    pub steps: Vec<Transition<K, P, A>>,
}

#[derive(Clone, Debug)]
struct Record<K, P, A> {
    payload: P,
    cost: u64,
    parent: Option<(K, A)>,
}

#[derive(Clone, Debug)]
pub struct Search<K, P, A> {
    // Order ties by accumulated cost, then key, independent of map iteration.
    open: BinaryHeap<Reverse<(u64, u64, K)>>,
    records: HashMap<K, Record<K, P, A>>,
    buffer: Vec<Transition<K, P, A>>,
    found: Option<K>,
    expanded: u64,
}

impl<K: Clone + Ord + Hash, P: Clone, A> Search<K, P, A> {
    pub fn new(start: State<K, P>) -> Self {
        let record = Record {
            payload: start.payload,
            cost: 0,
            parent: None,
        };
        Self {
            open: BinaryHeap::from([Reverse((0, 0, start.key.clone()))]),
            records: HashMap::from([(start.key, record)]),
            buffer: Vec::new(),
            found: None,
            expanded: 0,
        }
    }

    /// Includes the successful goal check, excludes obsolete queue entries.
    pub fn expanded(&self) -> u64 {
        self.expanded
    }

    pub fn progress(&self) -> Progress {
        if self.found.is_some() {
            Progress::Found
        } else if self.open.is_empty() {
            Progress::Exhausted
        } else {
            Progress::Pending
        }
    }

    /// Process at most `budget` frontier entries, including stale ones. Costs
    /// beyond u64::MAX are unrepresentable and skipped. Errors leave the
    /// offending entry available for inspection or retry.
    pub fn advance<D: Domain<K, P, A>>(
        &mut self,
        domain: &mut D,
        budget: usize,
    ) -> Result<Progress, Error<D::Error>> {
        if self.found.is_some() {
            return Ok(Progress::Found);
        }
        for _ in 0..budget {
            let Some(Reverse((_, cost, key))) = self.open.peek() else {
                break;
            };
            let record = &self.records[key];
            if record.cost != *cost {
                self.open.pop();
                continue;
            }
            let cost = *cost;
            let state = State {
                key: key.clone(),
                payload: record.payload.clone(),
            };
            if domain.is_goal(&state) {
                self.expanded += 1;
                self.found = Some(state.key);
                return Ok(Progress::Found);
            }
            self.buffer.clear();
            domain
                .expand(&state, &mut self.buffer)
                .map_err(Error::Domain)?;
            if self.buffer.iter().any(|edge| edge.cost == 0) {
                return Err(Error::ZeroCost);
            }
            self.open.pop();
            self.expanded += 1;
            for edge in self.buffer.drain(..) {
                let Some(candidate) = cost.checked_add(edge.cost) else {
                    continue;
                };
                let next = edge.destination;
                if self
                    .records
                    .get(&next.key)
                    .is_some_and(|old| old.cost <= candidate)
                {
                    continue;
                }
                let estimate = candidate.saturating_add(domain.heuristic(&next));
                self.open
                    .push(Reverse((estimate, candidate, next.key.clone())));
                self.records.insert(
                    next.key,
                    Record {
                        payload: next.payload,
                        cost: candidate,
                        parent: Some((state.key.clone(), edge.action)),
                    },
                );
            }
        }
        Ok(self.progress())
    }

    /// Reconstruct only when requested. A caller may only need to know if
    /// any goal is reachable.
    pub fn plan(&self) -> Option<Plan<K, P, A>>
    where
        A: Clone,
    {
        let mut key = self.found.as_ref()?;
        let cost = self.records[key].cost;
        let mut steps = Vec::new();
        while let Some((parent, action)) = &self.records[key].parent {
            let record = &self.records[key];
            steps.push(Transition {
                destination: State {
                    key: key.clone(),
                    payload: record.payload.clone(),
                },
                action: action.clone(),
                cost: record.cost - self.records[parent].cost,
            });
            key = parent;
        }
        steps.reverse();
        Some(Plan { cost, steps })
    }
}
