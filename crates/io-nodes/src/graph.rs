use crate::{node::Node, Cadence, NodeId};
use std::{sync::Arc, time::Duration};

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
            return Err("graph exceeds node budget");
        }
        for (index, node) in self.nodes.iter().enumerate() {
            if node.inputs.iter().any(|id| id.0 >= index) {
                return Err("node input must precede its consumer");
            }
            if node.cadence == Cadence::Interval(Duration::ZERO) {
                return Err("node interval must be positive");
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
pub struct Graph<N>(pub(crate) Arc<[Node<N>]>);
