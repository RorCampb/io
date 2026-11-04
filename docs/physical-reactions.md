# Physical Animation Reactions

This milestone adds optional **animation-anchored rotational bodies**, not free
ragdolls. Bone pivots/translations follow animation; selected bone orientations
respond to impulses using mass/shape inertia, bounded spring/damping drives and
spherical angular limits. Ordinary root movement remains unchanged.

## Native Exercise

```sh
make release
./build/release/io --scene assets/dungeon/entry.json --physical-reactions hero --joint-guides hero
```

The existing movement/camera controls still work. The exercise starts zoomed in
and follows the selected reaction actor. A gold wireframe test bolt approaches
the upper torso, with an expanding burst marking impact. The HUD explicitly says
`PHYSICAL REACTION LAB - ENABLED`, then cycles through incoming/hit/recovery and
counts hits. If that heading is absent, the exercise flag is not enabled.

After one simulation second the hero receives an off-center torso impulse;
subsequent hits alternate direction every three seconds. The torso recoils and
settles back into the normal animation using softer demo drive settings so recovery
is visible. The bolt/burst visualize the same deterministic impact schedule and
bone-to-world hit mapping; this is a scheduled hit exercise, not an independently
colliding projectile body. The yellow skeleton is the **final** pose, offset 2.5m
in world X for visibility, not a second physical actor. The option also works with
`dodge.json`; its existing dodge drill is unchanged.

The driven torso joint is the lower `Spine` node; contact is separately anchored
to the current `Spine2` chest location, with an 18cm offset toward the incoming
side as a demo torso-surface approximation. The small bolt/contact marker no
longer uses a world-up height offset. Previously that offset placed the apparent
hit at the head even though a spine joint was driven. This is not automatic
mesh-level collision or anatomical hit classification.
`--single-thread` is supported; default simulation-worker snapshots carry only
the final pose to rendering. `--physical-reactions` is an explicitly enabled native
exercise, with Mixamo bone selection/timing in `src/reaction_demo.rs`, not a core
world rule. It does not automatically connect all combat hits to reactions.

## Ownership and Location

- `io_world::parts::PartRig`: shared `Arc` with skeleton-node bindings, mass,
  inertia shape/COM, drive defaults and precomputed inverse pivot inertias.
- `PhysicalParts`: exclusive per-Item offsets/angular velocities, pending impacts,
  optional drive overrides and reusable composition scratch. No spawned child
  Items, cloned models or per-step copies of `PhysicsBody` definitions.
- `PhysicalParts` implements the **existing** `Stage<PartStep>` contract. Its input
  borrows the Item and desired pose; its output borrows the caller's pose buffer.
- `io_locomotion::reactions::PhysicalAnimation<S>` is optional plugin composition:
  run any pose source, then this physical stage, then publish one final pose through
  the existing animation API. It has no navigation or movement-controller role.

An Item may still have its existing root `PhysicsBody` for whole-object physics.
Its optional `PhysicalParts` binding holds N rotational bodies alongside that root,
owned by the animation/game plugin, not by an added required field on every Item.
The root body's one-per-Item representation is not rewritten into a general
multi-free-body world solver by this milestone.

## Bind Once

```rust
use io_world::{Collider, ColliderShape};
use io_world::parts::{AngularDrive, PartDefinition, PartRig, PhysicalParts};
use io_types::Vec3;

let skeleton = model.skeleton()?;
let node = skeleton.node("your-bone-name").ok_or("missing bone")?;
let mut shape = Collider::new(ColliderShape::Sphere { radius: 0.15 });
shape.offset = Vec3::new(0., 0.2, 0.);
let rig = PartRig::new(skeleton, vec![PartDefinition {
    node, mass: 2., collider: shape, drive: AngularDrive::default(),
}])?;
let mut parts = PhysicalParts::bind(item_id, rig.clone())?;
let arm = parts.part(node).ok_or("missing physical part")?;
```

Create another `PhysicalParts::bind(other_id, rig.clone())` to share definitions
without sharing mutable state. Node IDs are skeleton nodes, not skin palette slots;
the asset adapter's `joint_node(slot)` provides that translation if needed.
Root nodes, duplicate/missing nodes, invalid mass/shape/drives, and more than 256
parts are rejected. Parts may be any non-root nodes, not only humanoid bones.

The collider is currently an **inertia description only**: its contact friction,
filters and restitution are not used, and it is not added to the world's contact
solver. Shape dimensions and COM offset are physical metres in bone axes,
independent of imported mesh scale. Item/selected global transforms must have
positive uniform scale without shear/reflection; rendering retains broader support.

## Map Developer Events to Operations

Keep meanings such as parry/critical-hit in your plugin. Resolve handles at binding
time, then call checked operations from the simulation thread:

```rust
match event {
    CombatEvent::Parried(hit) => {
        parts.apply_impulse(arm, hit.impulse, hit.world_point)?;
    }
    CombatEvent::Recovered => {
        parts.restore_drive(arm)?;
    }
    _ => {}
}
```

`set_drive(handle, settings)` can temporarily change stiffness/damping/effort/angle
limits. Recovery timing and action policy belong to the caller; defaults are read
from the shared rig until explicitly overridden. A hit through a pivot produces no
angular recoil because the prescribed anchor absorbs the linear impulse. Off-center
hits produce angular impulse `r cross J`, transformed into body axes and multiplied
by inverse inertia. The existing solver and this stage share sphere/box inertia math;
the stage also applies the parallel-axis theorem for a displaced center of mass.

Impulses are applied once on the next successful positive-duration step. The bounded
per-actor pending list holds 32 impacts; overflow, foreign handles and nonfinite or
out-of-range values return `PartError`, never silently drop commands. This is local
stage input, not a new worker/message-bus framework or `Session::emit()` transport.
A rebind creates new handles. Cloning a plugin preserves logical handles and copies
its independent state; immutable rig definitions remain shared.

## Run and Publish

For a registered source, compose without changing the renderer:

```rust
use io_game::animation::ClipPoseStage;
use io_locomotion::reactions::PhysicalAnimation;
let stage = PhysicalAnimation::new(ClipPoseStage::new(model.clone()), parts);
let source = world.register_animator(rig.skeleton().clone(), stage)?;
let binding = world.bind_animator(source, item_id)?;
```

An existing binding must first be explicitly unbound; composition does not replace
another authority silently. For dynamically delivered game events, your plugin can
own `PhysicalAnimation` directly, queue impulses on `.parts`, run it during `update`
and publish through a manual pose writer. Alternatively use `PhysicalParts` directly:

```rust
use io_game::stage::Stage;
use io_world::parts::PartStep;
let final_pose = parts.run(PartStep {
    item: world.item(item_id).ok_or("missing Item")?,
    target: desired_pose, seconds: tick.seconds(), output: &mut output,
})?;
world.publish_pose(binding, final_pose)?;
```

Keep desired and final buffers separate and reusable. Do not feed the prior final
pose back as the next animation target: that would accumulate the physical offset.
Only the final composition owns publication; there is no competing animator and
physics writer. The renderer and joint guides consume the same final publication.

## Time, Storage and Boundaries

The stage runs only when explicitly selected/called. It does not create a thread,
tick loop or automatic offscreen policy. Keep participating actors active through
your existing plugin policy. Steps accept 0..0.25s and require consecutive simulation
timestamps after the first sample; call `reset()` after seeks, teleports or deliberate
pauses. Zero-duration initialization/refresh does not integrate or consume impacts.
`reset()` clears offsets, velocities and impacts, retaining explicit drive overrides.

Internal substeps are at most 1/480s, not an additional world simulation frequency.
They use an implicit spring/damper update with bounded torque/speed and a hard angular
limit. This is a reduced-coordinate reaction model: no gravity-driven sag, balance,
gyroscopic effects, reaction forces transmitted back to the root/other parts, or
free-body translation. Parent rotation affects child positions through the existing
skeleton hierarchy, not a new articulated multi-body contact solver.

Rig definitions are shared; the hot path borrows the target and reuses state/history,
hierarchy scratch and output buffers. Failed steps preserve published state, frames,
output and pending impacts. Snapshots use the existing final-pose array ownership;
there is no second copy of physical working state in render snapshots. The stage
currently resolves the full skeleton twice per sample, even if few parts are bound;
this is not a claim of zero overhead or crowd-scale benchmarking.

Still out of scope: independent limb-to-world/self collisions, general rigid-body
joint constraints, fully passive ragdolls and automatic collision-to-bone hit mapping.
Existing hit detection can supply world-space hit points/impulses, but a plugin must
explicitly choose the bound part. These are real rotational physical responses, not
pre-authored hit clips and not a replacement for the world's rigid-body solver.

## Tests

```sh
cargo test -p io-world physics::parts
cargo test -p io-locomotion --test physical_reactions
cargo test -p io --lib reaction_demo
```

Tests cover multi-part ownership/shared rigs, mass and hit-arm effects, recovery,
coordinate transforms, limits, 30/60/144-Hz agreement, buffer reuse, failure safety,
foreign handles, queue bounds, typed developer events/manual publication, clip
composition/skinning/snapshots, and the real imported Mixamo character.
