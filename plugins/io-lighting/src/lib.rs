#![forbid(unsafe_code)]
#![deny(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    clippy::disallowed_macros
)]
//! Composable lighting presets and trigger listener. Renderer features remain in the host.
mod blend;
mod definition;
mod listener;
pub use definition::{Definition, Preset, Region, Sun};
pub use listener::{Command, Error, LightingSystem};
