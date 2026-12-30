#![forbid(unsafe_code)]
//! Shared, immutable dependency graphs with independent evaluation state.
//! Hosts provide operation types, values, and a monotonic simulation clock.
mod cadence;
mod graph;
mod instance;
mod node;
pub mod operations;

pub use cadence::Cadence;
pub use graph::{Builder, Graph};
pub use instance::{Inputs, Instance};
pub use node::NodeId;
