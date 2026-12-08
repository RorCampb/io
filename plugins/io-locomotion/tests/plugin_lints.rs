//! Clippy must resolve the forbidden APIs, even through imports and re-exports.
//! A removed rule or renamed path leaves an unfulfilled expectation.
#![cfg(clippy)]
#![deny(unfulfilled_lint_expectations)]
#![allow(dead_code)]

use io_game::{GamePlugin, PluginWorld, Session, Tick};
use io_world::WorldView;

#[expect(clippy::disallowed_types)]
type LiveWorld = io_world::World;

fn host_only<P: GamePlugin>(world: &mut LiveWorld, session: &mut Session<P>) {
    #[expect(clippy::disallowed_methods)]
    world.simulate(&[], 0.1);
    #[expect(clippy::disallowed_methods)]
    world.simulate_with(&[], 0.1, |_| {});
    #[expect(clippy::disallowed_methods)]
    let _ = session.step(world, &[], 0.1);
}

fn outside_inputs(path: &std::path::Path) {
    use io_assets::load_model as import;
    #[expect(clippy::disallowed_methods)]
    let _ = import(path);
    #[expect(clippy::disallowed_methods)]
    let _ = io_assets::load_gltf_mesh(path, &[]);
    #[expect(clippy::disallowed_methods)]
    let _ = io_assets::contract::AssetPackage::read(path);
    #[expect(clippy::disallowed_methods)]
    let _ = std::fs::read_to_string(path);
    #[expect(clippy::disallowed_methods)]
    let _ = std::fs::read(path);
    #[expect(clippy::disallowed_methods)]
    let _ = std::fs::File::open(path);
    #[expect(clippy::disallowed_methods)]
    std::thread::sleep(std::time::Duration::ZERO);
    #[expect(clippy::disallowed_methods)]
    let _ = std::time::Instant::now();
    #[expect(clippy::disallowed_methods)]
    let _ = std::time::SystemTime::now();
    #[expect(clippy::disallowed_macros)]
    let _ = include_str!("../Cargo.toml");
    #[expect(clippy::disallowed_macros)]
    let _ = include_bytes!("../Cargo.toml");
}

fn rig_lookups(model: &io_assets::Model, skeleton: &io_types::pose::Skeleton, name: &str) {
    #[expect(clippy::disallowed_methods)]
    let _ = skeleton.node(name);
    #[expect(clippy::disallowed_methods)]
    let _ = model.clip_index(name);
}

fn checked_access(world: &mut PluginWorld<f32>, actor: u64, tick: Tick) {
    if world.item(actor).is_some() {
        world.emit(tick.seconds());
    }
}
