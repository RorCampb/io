#![forbid(unsafe_code)]
#![deny(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    clippy::disallowed_macros
)]
#![cfg_attr(test, allow(clippy::disallowed_types, clippy::disallowed_methods))]
//! Optional upright-body locomotion plugin. Core traversal never depends on this crate.
mod animation;
pub mod athletics;
mod executor;
pub mod joints;
mod motor;
mod paths;
pub mod pipeline;
#[cfg(test)]
mod pipeline_tests;
pub mod reactions;
mod steering;
pub mod surface;
#[cfg(test)]
mod surface_tests;
pub mod trajectory;
pub use executor::*;
pub use io_traversal::{
    Error, NavigationError, NavigationGoal, NavigationRequest, NavigationStatus, NavigationTicket,
};
