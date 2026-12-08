# Sword Handling Lab

```sh
make release
./build/release/io --scene assets/dungeon/weapon-lab.json
```

One actor, a placeholder sword, an orange stack of five rigid blocks, and a flat floor. Combat
camera starts enabled. **Hold left mouse to perform one swing; release early to
interrupt into guard.** On press, the position of the displayed reticle relative
to the center of the screen selects the swing: left requests a leftward swing,
right a rightward swing. Sideways movement takes precedence: A selects left and D
selects right, regardless of reticle side. W or S without A/D keeps the reticle's
direction. Exactly centered without sideways movement defaults to right. Distance from the
center controls speed; farther means faster. Reticle position is captured on the
press, so it does not snap the blade to a new direction mid-swing.

Double-tap left mouse within 0.3 seconds to thrust toward the reticle. The
thrust extends and recovers automatically; aiming can continue during the move.

Starting the attack while pressing any WASD movement key selects a longer,
wider swing;
otherwise it selects the quick swing. For this prototype, durations range from
1.12 to 0.653 seconds for a stationary swing and 2.1 to 1.283 seconds when moving,
according to the reticle's distance from screen center. The faster extreme is
reached at a distance equal to one quarter of the viewport width or height.

**Hold right mouse to enable full-body turning.** Without right held, aim remains
a bounded pivot and does not change overall facing. Both buttons can be held to
turn while attacking. Click right shortly after a left attack to follow it with
an opposite-side slash; the follow-up plays through after the buttons are released.
WASD remains available throughout. Pinch zooms; C toggles
combat camera; T toggles recent blade poses.

The weapon lab uses the supplied `2hand Idle`, `Stable Sword Inward Slash`, and
`Stable Sword Outward Slash` FBXs, retargeted to the existing X Bot skeleton and
stored in the separate `assets/weapon-animations` package. Inward is selected for
a leftward request and outward for a rightward request. Their authored timing is
preserved in the package; gameplay scales each slash to the requested duration
and accelerates its initial windup.
The lab uses `swing_speed: 0.3` to slow attacks for inspection; set it to `1`
in the scene to restore the original gameplay timing.
The idle loops. An interrupted action blends from the current upper-body pose into
the next clip. Locomotion still owns the hips and legs, while the clip supplies
both arms and the torso.

The sword is attached to the right hand and its local grip aligns with that hand's
orientation in the clips. The imported hand and blade trajectories drive the
existing bounded motion controller; the arm solver and collision response then
adjust the right arm and blade. The off hand follows the imported animation and is
not constrained to the grip after a collision. The two slash files move the hands
independently, whereas the supplied idle has a two-handed guard.

Swing impacts push dynamic bodies along the blade's contact motion. The impulse
is zero at the beginning and end of a swing and peaks halfway through; moving
swings have a higher peak than stationary swings. The stack can topple and its
blocks collide with one another and the floor.

Body recoil is composed before the weapon solver. At motion substeps of at most
1/240s, the controller checks the proposed blade and sweeps overlapping padded
stations along its length. Contact clamps to the last clear pose, removes most
momentum, and interrupts the swing. Release to return to guard or start a new
attack. The arm follows the constrained hand target and the sword attaches to
that final hand pose.

This remains a handling prototype, not a full jointed-body simulation. Contact is
a conservative sampled sweep, not exact continuous collision of the sword mesh.
It constrains weapon motion within the current body frame; locomotion, body turns,
and moving scenery do not yet participate in a coupled weapon/body contact solver.
Walking the character into an already constrained blade can therefore cause
penetration. There is no enemy damage, blade-to-blade binding, directional damage
model, or automatic defensive protection in this lab. Guard is a physical pose,
not an invulnerability flag. Existing punch combat remains in its original scene.

Tune handling in `traversal.combat.weapon` with `max_speed` (radians/second), `max_acceleration`
(radians/second squared), `stiffness`, and `damping`. The lab uses 22, 320, 1000, and
45 respectively. The sword's mesh-local `rig.sockets.blade_tip` position gives
the blade its direction and length (0.9m). A scene can override `length` in
metres. Attachment, collision sweeps and the trace use the same grip transform.

With `animated` enabled, the character asset supplies the `weapon_aim` and
`weapon_hand` nodes, the `weapon` socket and the `weapon_idle`, `weapon_left`
and `weapon_right` clips. A complete scene override of `idle_clip`, `left_clip`
and `right_clip` also selects animated handling. Procedural handling uses
`aim`, `hand` and the `procedural_weapon` socket. Both modes require a direct
upper arm, elbow and hand chain and a model-space `elbow_pole` direction.

Regenerate the scene with `python3 tools/build_weapon_demo.py`. The original FBXs
remain untouched; the importer and the source paths are documented in `docs/mixamo.md`.

## Contracts

- `io-playground::combat::weapon` owns procedural attack intent, constrained motion, and the two-bone arm solver.
- Existing `AnimationStage`/`PoseBuffer` contracts publish the composed skeleton pose.
- `JointAttachment` in `io-world` binds a separate pose-owned Item to a skeleton node
  with a local offset. Binding validates ownership and skeleton identity.
  Bone source-unit scales are stripped; parent Item scale still applies. Nested
  attachments and sheared transforms are not supported. Unbind before dropping an
  item into physics or replacing its parent's animator.
- Attachment transforms update after animation for spatial queries. Rendering
  resolves the same socket using the parent's interpolated pose, instead of
  interpolating an independently sampled weapon transform.
- The native host forwards held input and displays plugin diagnostics; no weapon
  handling or arm logic lives in C or the renderer.

```sh
cargo test --offline -p io-playground combat::weapon --lib
cargo test --offline -p io --lib combat_tests
cargo test --offline -p io-world attachment
make PROFILE=release all build/release/renderer-buffer-test
./build/release/renderer-buffer-test --weapon
```

The native check captures guard, attack, movement and release under `build/camera-weapon-*.ppm`.

## Swing inspector

Run `./build/release/io --swing-inspector` to view the inward and outward
clips side by side. Drag the bottom-left slider from 0x (pause) to 2x;
the initial speed is 0.25x. Orbit and zoom with the normal preview camera
controls. This view shows the raw character animation without sword meshes,
combat blending, or collision response.
