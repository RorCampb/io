#![forbid(unsafe_code)]
//! Shared decision graphs with independently bound state and deterministic
//! arbitration. Callers supply data, operations, time and execution policy.
mod arbitration;
pub use arbitration::{arbitrate, Control, Proposal};

use std::{sync::Arc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cadence {
    EveryTick,
    Interval(Duration),
    OnChange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId(usize);

#[derive(Clone, Debug)]
struct Node<N> {
    op: N,
    cadence: Cadence,
    inputs: Box<[NodeId]>,
}

pub struct Builder<N> {
    nodes: Vec<Node<N>>,
}

impl<N> Builder<N> {
    pub fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    /// Use only handles returned earlier by this builder. Registration order
    /// is the evaluation order, so a cycle cannot enter a finished graph.
    pub fn add(&mut self, op: N, cadence: Cadence, inputs: impl Into<Box<[NodeId]>>) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            op,
            cadence,
            inputs: inputs.into(),
        });
        id
    }

    /// Bound the worst-case number of callbacks up front. Never publish a
    /// partially evaluated graph because a late node ran out of budget.
    pub fn finish(self, node_budget: usize) -> Result<Graph<N>, &'static str> {
        if self.nodes.len() > node_budget {
            return Err("decision graph exceeds node budget");
        }
        for (index, node) in self.nodes.iter().enumerate() {
            if node.inputs.iter().any(|id| id.0 >= index) {
                return Err("decision input must precede its consumer");
            }
            if node.cadence == Cadence::Interval(Duration::ZERO) {
                return Err("decision interval must be positive");
            }
        }
        Ok(Graph(self.nodes.into()))
    }
}
impl<N> Default for Builder<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct Graph<N>(Arc<[Node<N>]>);

impl<N> Graph<N> {
    pub fn bind<V>(&self) -> Instance<N, V> {
        Instance {
            graph: Graph(self.0.clone()),
            slots: self.0.iter().map(|_| Slot::empty()).collect(),
        }
    }
}

#[derive(Clone, Debug)]
struct Slot<V> {
    value: Option<V>,
    last: Option<Duration>,
    changed: bool,
    ran: bool,
}
impl<V> Slot<V> {
    fn empty() -> Self {
        Self {
            value: None,
            last: None,
            changed: false,
            ran: false,
        }
    }
}

/// Only declared dependencies are readable, in the order supplied to add.
pub struct Inputs<'a, V> {
    ids: &'a [NodeId],
    slots: &'a [Slot<V>],
}
impl<'a, V> Inputs<'a, V> {
    pub fn iter(&self) -> impl Iterator<Item = &'a V> + '_ {
        self.ids.iter().map(|id| {
            self.slots[id.0]
                .value
                .as_ref()
                .expect("earlier node evaluated")
        })
    }
}

#[derive(Clone, Debug)]
pub struct Instance<N, V> {
    graph: Graph<N>,
    slots: Vec<Slot<V>>,
}
impl<N, V> Instance<N, V> {
    pub fn value(&self, id: NodeId) -> Option<&V> {
        self.slots.get(id.0)?.value.as_ref()
    }

    pub fn ran(&self, id: NodeId) -> bool {
        self.slots.get(id.0).is_some_and(|s| s.ran)
    }

    /// Schedule a read on the next evaluation, for example after an external
    /// event. Keep the previous value so equal updates stop at this node.
    pub fn invalidate(&mut self, id: NodeId) -> bool {
        let Some(slot) = self.slots.get_mut(id.0) else {
            return false;
        };
        slot.last = None;
        true
    }

    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            *slot = Slot::empty();
        }
    }

    /// Evaluate once per caller tick, using monotonic simulation time. Every
    /// node runs on first use. OnChange reads only its declared dependencies.
    /// Intervals sample the latest values once when due, with no catch-up loop.
    pub fn evaluate(&mut self, now: Duration, mut eval: impl FnMut(&N, Inputs<'_, V>) -> V)
    where
        V: PartialEq,
    {
        for (i, node) in self.graph.0.iter().enumerate() {
            let (prior, rest) = self.slots.split_at_mut(i);
            let slot = &mut rest[0];
            slot.ran = match (slot.last, node.cadence) {
                (None, _) | (_, Cadence::EveryTick) => true,
                (Some(last), Cadence::Interval(period)) => now.saturating_sub(last) >= period,
                (_, Cadence::OnChange) => node.inputs.iter().any(|id| prior[id.0].changed),
            };
            slot.changed = false;
            if slot.ran {
                let value = eval(
                    &node.op,
                    Inputs {
                        ids: &node.inputs,
                        slots: prior,
                    },
                );
                slot.changed = slot.value.as_ref() != Some(&value);
                slot.value = Some(value);
                slot.last = Some(now);
            }
        }
    }
}
