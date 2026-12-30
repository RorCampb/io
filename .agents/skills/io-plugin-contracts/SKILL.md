---
name: io-plugin-contracts
description: Enforce IO's Rust plugin boundaries when reviewing or changing plugin code, asset bindings, combat rigs, or their Clippy and regression checks. Use focused, serial checks for hardcoded core contracts, bone and clip names, and weapon geometry.
---

# IO plugin contracts

Work from the repository root. Inspect the affected diff and trace each value to its owner. For a review, report violations with file and line references. For an implementation, fix the ownership issue and add a focused regression check.

## Keep the CPU load low

Run **one command at a time** and wait for completion. Use one Cargo build job and one test thread. If a build or test is already running for this task, wait for it. Avoid `make test`, workspace tests, unfiltered crate tests, parallel runners, and simulation sweeps. If a broader check is requested, split it into serial, filtered runs.

For a plugin boundary audit, run `make -j1 plugin-contracts`. This includes plugin Clippy, source and dependency checks, and the small game and lighting contract tests. It skips linking the app. Do not repeat its component checks in the same pass.

For a narrower change, choose the smallest relevant row. Add behavior checks only for paths affected by the change.

| Scope | Command |
| --- | --- |
| Source literals and dependency edges | `cargo test --jobs 1 -p io-game --test plugin_boundaries -- --test-threads=1` |
| Shared Clippy rules and their fixtures | `make -j1 plugin-clippy` |
| Rig loading and validation | `cargo test --jobs 1 -p io-assets --lib contract::rig::tests:: -- --test-threads=1` |
| Weapon solver and blade geometry | `cargo test --jobs 1 -p io-playground --lib combat::weapon::tests:: -- --test-threads=1` |
| End-to-end grip, animation and trace, two ticks | `cargo test --jobs 1 -p io --lib model::combat::tests::weapon_asset_roles_drive_attachment_animation_and_trace -- --exact --test-threads=1` |
| Unarmed combat binding | `cargo test --jobs 1 -p io --lib combat_tests::combat_punch_resolves_after_windup_and_publishes_physical_pose -- --exact --test-threads=1` |

If a filter selects zero tests, find the current test name in source and retry with the corrected filter. On failure, inspect the first diagnostic and rerun the failing check after the fix. Report commands, counts and any unverified paths.

## Check ownership

- **Core and host** — Keep dependency direction from host to plugins to core. Use `PluginWorld`, `WorldView`, the supplied `Tick` and `PluginInfo::new`. Leave simulation stepping, clocks, file access, asset loading and scene Item ID resolution to the host. Check for copied API versions, timing limits, literal Item IDs and storage-order assumptions.
- **Assets** — Follow `crates/io-assets/src/contract/rig.rs` and `src/model/combat.rs`. Resolve model-specific names, scene overrides and roles once at load or binding time. Pass validated node and clip indices to the plugin. Check for manual name scans and formatted strings that bypass direct lookup lints.
- **Weapons** — The character asset supplies the grip socket and elbow pole. The weapon mesh's `blade_tip` socket supplies direction and length. Keep attachment, sweeps and trace consistent with that geometry. Preserve explicit scene overrides. Update generators alongside checked-in data.
- **Gameplay** — Keep tuning and game policy in the plugin. See `docs/game-plugins.md`, `docs/asset-packages.md` and `docs/weapon-lab.md` for the contracts.

## Prevent recurrence

- For a forbidden API, update `plugins/clippy.toml` and add a matching `#[expect]` fixture in `plugins/io-locomotion/tests/plugin_lints.rs`. Confirm the affected crate uses the shared config and denies the lint.
- For a literal or dependency violation, extend `crates/io-game/tests/plugin_boundaries.rs` with both a violating example and a valid bound equivalent. Scope checks to the relevant source. Keep unrelated tuning and test fixtures legal.
- For behavior, vary the binding in a tiny fixture or the existing two-tick host test. Check the observed result. Avoid adding full scenes or long playback loops. Keep production lints enabled.
