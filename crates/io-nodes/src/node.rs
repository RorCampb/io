use crate::Cadence;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId(pub(crate) usize);

#[derive(Clone, Debug)]
pub(crate) struct Node<N> {
    pub(crate) op: N,
    pub(crate) cadence: Cadence,
    pub(crate) inputs: Box<[NodeId]>,
}
