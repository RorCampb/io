#![forbid(unsafe_code)]
#![deny(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    clippy::disallowed_macros
)]
//! Compose turn choices with io-nodes and io-decision. The host owns subjects, language,
//! participants, timing, and effects. Only a delivered move advances a thread.
use io_decision::{arbitrate, Control, Proposal};
use io_nodes::{Builder, Cadence::*, Instance, NodeId};
use std::{collections::BTreeSet, sync::Arc, time::Duration};

#[derive(Clone, Debug)]
pub struct Move<M> {
    pub key: M,
    /// Empty for an opening move. Cycles across separate turns are legal.
    pub after: Vec<M>,
}
#[derive(Clone, Debug)]
enum Op<M> {
    Follows(Vec<M>),
    Utility(M),
}
#[derive(Clone, Debug)]
pub struct Turns<M> {
    graph: Instance<Op<M>, Option<i32>>,
    outputs: Arc<[(M, NodeId)]>,
}
impl<M: Copy + Ord> Turns<M> {
    pub fn new(moves: Vec<Move<M>>, node_budget: usize) -> Result<Self, &'static str> {
        let keys: BTreeSet<_> = moves.iter().map(|m| m.key).collect();
        if keys.len() != moves.len() || !moves.iter().any(|m| m.after.is_empty()) {
            return Err("expected unique moves and at least one opening");
        }
        let mut g = Builder::new();
        let mut outputs = Vec::new();
        for m in moves {
            if m.after.iter().any(|key| !keys.contains(key)) {
                return Err("unknown preceding move");
            }
            let allowed = g.add(Op::Follows(m.after), EveryTick, []);
            outputs.push((m.key, g.add(Op::Utility(m.key), EveryTick, [allowed])));
        }
        Ok(Self {
            graph: g.finish(node_budget)?.bind(),
            outputs: outputs.into(),
        })
    }
    /// Evaluate against the current speaker's own knowledge at each turn.
    /// Returning None withdraws a move even when its predecessor matched.
    pub fn choose(
        &mut self,
        now: Duration,
        previous: Option<M>,
        mut score: impl FnMut(M) -> Option<i32>,
    ) -> Option<M> {
        self.graph.evaluate(now, |op, inputs| match op {
            Op::Follows(keys) => previous
                .map_or(keys.is_empty(), |p| keys.contains(&p))
                .then_some(1),
            Op::Utility(key) => inputs
                .iter()
                .next()
                .copied()
                .flatten()
                .and_then(|_| score(*key)),
        });
        arbitrate(
            Control::Open,
            self.outputs.iter().filter_map(|&(key, id)| {
                Some(Proposal {
                    source: key,
                    priority: 0,
                    utility: (*self.graph.value(id)?)?,
                    action: key,
                })
            }),
        )
        .map(|p| p.action)
    }
}
