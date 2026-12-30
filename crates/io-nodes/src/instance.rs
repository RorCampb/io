use crate::{Cadence, Graph, NodeId};
use std::time::Duration;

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
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &'a V> + '_ {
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
