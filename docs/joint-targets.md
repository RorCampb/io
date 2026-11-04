# Animation-to-Joint Targets

The native preview now reads the public pose publications through `JointPoseStage`,
so custom animation plugins drive these guides too. `JointTargetStage` remains the
clip-only convenience adapter. See [Animation Plugins](animation-plugins.md) for
the common pose producer/consumer contract.

This is the first controlled-ragdoll milestone: **targets, not a ragdoll solver**.
The stage maps an Item's animation and authoritative placement into desired bone
positions, orientations and linear/angular velocities. It does not add rigid
bodies, constraints, torques, balancing, foot placement or another movement owner.

## Native Preview

```sh
make release
./build/release/io --scene assets/dungeon/entry.json --joint-guides hero
```

Use the existing WASD, jump, crouch and camera controls. The yellow skeleton is
offset **2.5 metres in world X** so it is visible beside the mesh; this offset is
presentation-only and is never applied to targets. Joint crosses mark bone origins.
The flag works with any named skinned Item, including `--scene
assets/dungeon/dodge.json --joint-guides dodger`. Find the Item name in scene
JSON; static meshes/unknown names fail during startup rather than silently drawing
nothing. Guides are optional, reuse existing debug-line buffers and require no
renderer/FFI layout change.

The preview consumes the latest published simulation pose, once per actor tick,
in worker and synchronous modes. It does not invent a second animation clock or
run a physical drive on the rendering thread. The mesh is interpolated for display;
the diagnostic ghost shows the latest simulation pose, so it can lead by one tick.

## Contracts and Ownership

- `io-assets::Model` owns immutable clips, named joints, ancestry and bind data.
- `io-assets::PoseWorkspace` reuses local/global sampling arrays. Sampling shares
  interpolation, root-motion removal and local-TRS crossfade logic with skinning.
  Bone frames are **not** palettes: they omit the inverse-bind matrix.
- `io_locomotion::joints::JointRig` binds all bones or a selected list once. Its
  `Arc` is shared across actors. It borrows the asset; no model or Item is cloned.
- `JointTargets` is caller/plugin-owned working state keyed by Item ID. Each
  actor owns two reusable small buffers, one published and one pending/history.
  Incomplete/invalid samples never replace the last successful frame.
- `JointTargetStage` implements the existing `io_game::stage::Stage`. One scratch
  instance can process multiple actors of the same model sequentially. A borrowed
  `JointTargetFrame` feeds downstream stages without copying target arrays.

The handoff borrows only target storage, not the source World/Item. A subsequent
physics stage can therefore write its own state while reading those targets.

There is no new crate, queue, motor, world representation or required Item field.
This optional plugin accepts any skinned Item; it does not require `CharacterBody`.
The world still owns placement/animation, and physics still owns its existing bodies.

## Using the Stage

Resolve the model through your asset registry, bind a shared rig once, and keep
the stage and actor buffers alive across simulation steps:

```rust
use io_game::stage::Stage;
use io_locomotion::joints::{JointRig, JointTargets, JointTargetStage, JointTargetInput};

let rig = JointRig::bind(model, &[])?; // Or select your own named bones.
let mut targets = JointTargets::new(actor_id, rig.clone());
let mut stage = JointTargetStage::new(model);

// In your existing simulation pipeline, after placement/animation have advanced:
let frame = stage.run(JointTargetInput {
    item: world.item(actor_id).ok_or("missing actor")?,
    time: simulation_seconds,
    targets: &mut targets,
})?;
// Read frame.targets or pass this borrowed frame to your next Stage.
```

`time` is increasing authoritative simulation time in seconds, not render FPS or
wall-clock time. The Item's existing `AnimationState` supplies clip time, speed,
loop/once playback, root-motion policy and transition weights. Do not advance
animation a second time. Velocities are finite differences over simulation time:

```text
linear_velocity = (world_position_now - world_position_before) / elapsed_seconds
angular_velocity = shortest_quaternion_delta / elapsed_seconds
```

The initial sample has zero velocities. Call `targets.reset_history()` after a
teleport, animation seek, or world/time reset, then sample again. Switching clips
through the existing crossfade preserves continuity. Authored looping root travel
must itself be continuous or use the existing in-place policy.

Binding/model/Item mismatches, nonfinite/nonincreasing times, invalid clips and
overflow fail explicitly. Physical orientation targets currently require positive
uniform scale and no shear/reflection; ordinary rendering retains its broader
transform support. Bone parent indices refer to the nearest **selected** ancestor,
so a reduced physical rig need not allocate state for every finger bone.

## Verification and Next Boundary

```sh
cargo test -p io-locomotion --test joint_targets
cargo test -p io joint_guides
```

Tests cover root placement, hierarchy, shared rigs with independent histories,
buffer reuse, 30/60/144-Hz velocities, loop/once, root-motion modes, crossfades,
rejection/reset behavior, nonidentity inverse binds and the imported Mixamo model.

The next consumer should bind these selected bone frames to physical part handles
and joint-local targets, then apply bounded spring/damping drives through the
physics solver. It should reuse this handoff, not create another animation sampler
or duplicate the Item's authoritative root state. No physical-drive consumer is
implemented by this milestone.
