# Animation Plugins

Animation is now an opt-in pose producer, not a renderer-owned clip-selection rule.
The native app registers the supplied `ClipPoseStage` using the same registration,
binding, validation and publication API available to custom Rust plugins. Nothing
requires a humanoid, a movement enum, clip playback, or even a rendered model.

## Working Example

```sh
cargo run -p io-game --example procedural_animation
cargo test -p io-game --test animation_contract
cargo test -p io animation_tests
```

The example in `crates/io-game/examples/procedural_animation.rs` calculates a
pendulum pose without animation clips and prints its changing quaternion. The
external-plugin test registers an animator through `PluginWorld`; the native
integration test feeds a procedural pose through unchanged rendering, both LODs
and the joint-target consumer. Existing native scenes retain their usual controls.

This is a statically linked Rust extension interface, not a dynamic-library or
scripting-language loader. Compose/register your plugin in your host application;
new rigs and behaviors do not require branches in the renderer or world internals.

## Public Contract

```rust
use io_game::stage::Stage;
use io_types::{pose::{PoseError, PoseFrame}, Vec3};
use io_world::AnimationInput;

struct MyAnimator { node: usize }

impl<'w, 'b> Stage<AnimationInput<'w, 'b>> for MyAnimator {
    type Output = PoseFrame<'b>;
    type Error = PoseError;

    fn run(&mut self, input: AnimationInput<'w, 'b>)
        -> Result<Self::Output, Self::Error>
    {
        let angle = (input.time as f32 * 3.).sin() * 0.8;
        let local = &mut input.output.locals_mut()[self.node];
        local.rotation = local.rotation
            .integrate(Vec3::new(0., angle, 0.), 1.)
            .map_err(|_| PoseError::InvalidTransform)?;
        input.output.finish(input.time)
    }
}
```

`AnimationInput` borrows a read-only `WorldView` and a reusable output buffer. It
also supplies Item ID, simulation time in seconds, and the tick duration. Read
movement/physics feedback through `input.world.item(input.item)`; inspect the
previous publication through `input.world.pose(input.item)`. The stage cannot
mutate the Item/root through this request. It may keep its own per-Item state and
shared configuration, or compute a stateless function of time as above.

The output starts at the skeleton's rest pose for **every** evaluation. A partial
procedural modifier therefore cannot leak the preceding actor's pose when several
Items share a producer. A clip-plus-procedural system can first invoke the public
`ClipPoseStage` with a reborrowed output buffer, then edit selected nodes and finish
the same buffer again. No engine animation-mode enum needs extending.

## Register and Bind Explicitly

For an imported skinned asset, use `model.skeleton()?`. For a custom hierarchy,
construct `Skeleton::new(...)`. Resolve names once with `skeleton.node(name)`;
unknown or ambiguous names return `None` rather than choosing an arbitrary bone.

```rust
let skeleton = model.skeleton()?;
let node = skeleton.node("your-node-name").ok_or("missing node")?;
let animator = world.register_animator(skeleton, MyAnimator { node })?;
let binding = world.bind_animator(animator, item_id)?;
```

These registration/binding methods are also available on `PluginWorld`. One
producer can be bound to many Items sharing a skeleton, with one scratch buffer
for the producer and independent pose history per Item. Registered stages must be
`Send` because World can move to the simulation worker; they do not need `Sync` or
a mutex. The simulation thread exclusively owns their mutable state.

If your plugin already owns its animation update, it need not register a callback:

```rust
let writer = world.register_pose_writer(skeleton.clone())?;
let binding = world.bind_animator(writer, item_id)?;
let mut output = PoseBuffer::new(skeleton);
// In your GamePlugin::update, or the host's post-integration hook:
// ...write your computed local poses into output...
let frame = output.finish(world.animation_time())?;
world.publish_pose(binding, frame)?;
```

Keep the binding and output buffer in plugin state. A manual writer allocates no
scheduled stage/output scratch, is never implicitly evaluated, and retains its
last pose until its owner publishes again. Both paths use the same checked sink
and renderer; direct publication is not a special animation mode. For a manual
binding, include the Item in the plugin's active policy only if its other systems
need stepping. If using an automatically evaluated source, let its stage publish
the final result instead of competing with it through manual submissions.

One Item has one pose authority. Bind attempts cannot silently replace another
producer. To replace one, explicitly call `unbind_animator(old_binding)` and bind
the new producer. Old generation tokens then fail with `StaleBinding`. The native
default clip-registration helper skips existing custom bindings. An asset-resolved
`Renderable.skeleton` rejects an incompatible producer before attachment; rendering
also checks the canonical asset identity before consuming the pose.

Use `unregister_animator(handle)` after detaching all its Items to reclaim producer
scratch/state. An in-use producer cannot be removed. Handles are World-scoped,
not save-file identifiers; resolve/register them again when reconstructing a World.

## Coordinates, Time and Publication

`Skeleton` describes **all animation nodes**, including non-bone helper parents,
not just skin-palette slots. `LocalPose` is parent-relative translation, unit
quaternion rotation and nonzero scale in engine **Z-up** asset space. Names/order
come from the imported hierarchy; use `model.joint_node(slot)` to translate a
skin-palette slot into its node index. The Item's root placement is applied later.
The asset adapter handles glTF Y-up conversion and inverse binds; plugins should
not reproduce those conversions or write skinning matrices.

`PoseBuffer::finish(time)` returns a borrowed, validated `PoseFrame`. The checked
`publish_pose(binding, frame)` sink accepts only the matching skeleton, binding
generation and current simulation time. Registration also seeds a rest pose;
the first successful sample snaps its history instead of blending from an
unrelated bind pose. Later publications retain previous/current local poses for
TRS interpolation, never element-wise skin-matrix blending.

Registered stages execute once after the ordinary world integration and the
game plugin's post-step update. `World::simulate` and `Session::step` both finish
that pipeline. For custom hosts needing a post-integration hook,
`World::simulate_with(active, dt, hook)` evaluates animation after the hook. Clip
time and animation events still advance only once in the existing world step.
There is no second clock, queue, thread, or render-time clip sampler.

Only bound Items selected for simulation execute. A game can include offscreen
Items through its existing `active_items()` policy; the native camera selector
also recognizes procedural bindings without `AnimationState`. Unselected Items
retain their last publication. `evaluate_animations(indices)` can explicitly
initialize/refresh a pose at the current simulation time without advancing time.
Explicit extra evaluations can advance a stateful producer again; use them
deliberately, not as a per-render-frame update.

Failures leave that Item's last complete publication intact without preventing
other bound Items from evaluating. Inspect
`world.animation_error()` for the first failing Item and typed error; it is cleared on
the next evaluation, which can retry. Already published other Items are not rolled
back. Invalid local values, wrong node counts, foreign/replaced handles and wrong
timestamps never enter that Item's published pose. World/root movement is not
rolled back by an animation failure.

## Rendering and Joint Targets

Frame construction reads the pose publication, interpolates local TRS into reused
scratch, resolves the hierarchy and creates a palette through `Model::skin_pose`.
It does not inspect clip IDs, walk/crouch enums, transitions or producer types.
An unbound skeleton uses its authored rest pose; merely copying an Item's
`AnimationState` into another World no longer creates an implicit animator.

`JointPoseStage` consumes a `JointPoseInput` holding the **same** `PoseFrame`, plus
Item placement and reusable joint-target storage. It generates world-space
positions/orientations/velocities, independent of whether the pose came from a
clip, procedural motion, IK, or another plugin. The older `JointTargetStage` is a
clip-sampling convenience adapter; both use the same target-mapping calculation.
The native `--joint-guides item` diagnostic now consumes publications too.

Declare a conservative visual envelope in the asset/appearance when custom poses
extend beyond authored clip bounds; arbitrary procedural deformation cannot infer
its maximum future bounds automatically. Skeleton edits/reimports need explicit
rebinding. Compatible LODs keep the existing canonical palette mapping.

## Storage and Remaining Scope

Models/skeletons are immutable shared definitions. Each registered producer owns
reusable sampling/output scratch; per-Item publications own independent pose
history. Snapshots share those arrays through `Arc`, not deep copies. A bounded
retired-buffer pool (at most four spares per bound Item) recycles released arrays
without mutating a reader's snapshot. Long-retained snapshots may require new
publication buffers; this is not a universal zero-allocation claim.

The generic `Stage` definition now lives in `io-types` to let `io-world` use it
without a World/Game dependency cycle. `io_game::stage::{Stage, Then}` reexports
the same trait/types, preserving existing plugin imports. No new crate or second
stage abstraction was introduced.

The optional [Physical Reactions](physical-reactions.md) stage now composes selected
animation-anchored rotational bodies with this publication interface. The animation
API itself does **not** add articulated bodies, joint constraints, physical drives,
balancing, a new navigation motor, root-motion application, morph animation or a
plugin loader. A general controlled-ragdoll/contact solver remains separate work.
