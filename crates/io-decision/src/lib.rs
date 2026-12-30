#![forbid(unsafe_code)]
//! Deterministic arbitration of competing proposals from any source.
mod arbitration;
mod proposal;
pub use arbitration::{arbitrate, Control};
pub use proposal::Proposal;
