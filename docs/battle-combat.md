# Pathfinder Combat Exercise

```sh
make release
./build/release/io --scene assets/dungeon/battle-combat.json
```

WASD moves, Shift crouches, Space jumps. Existing orbit and zoom controls work.
Press C to toggle combat camera; punching or blocking also enters it. The camera
smoothly tightens and follows the body's forward heading, rather than freely
orbiting. Two-finger gestures, right-drag, and arrow keys now move combat aim;
pinch/zoom remains available. Small horizontal offsets twist only the torso.
Beyond roughly 14 degrees, body turn speed increases quadratically with offset.
The camera follows the actual body turn, and torso twist unwinds as it catches up.
Vertical drag adjusts bounded upper-body elevation. C restores the previous
exploration camera and its free-orbit controls.

The crosshair marks the intended reachable strike point, not screen center or a
selected enemy. The plugin samples the configured clip's strike midpoint and
composes it with the current locomotion hips to calibrate reach and arm
aim. For presentation, its character-local anchor is interpolated between ticks
and transformed by the same interpolated position/rotation as the rendered actor.
The HUD is projected after frame preparation resolves the final camera pose.
This does not change the simulated aim point or physical hit detection.
The real fist still follows the animation and physical reactions; there is no
guaranteed contact, target lock, or full arm IK solver. Movement and recoil can
shift the landing away from this intended point.
Press 1 or left-click to punch along that facing. Press 2 for a timed block.
Movement and turning continue during either action, changing the fist's path.
Actions blend rotations into the configured torso subtree while the hips, legs,
root motion and foot placement remain owned by locomotion. Physical recoil runs
after this composed pose. A punch can cancel a block without waiting for its clip.

This variant uses the dungeon squad's existing observation memory, radio claims,
background route planning and locomotion. All six guards are melee in this scene
because the imported action is a punch. The original battle scene is preserved.

The guards use [decision graphs](decisions.md) for squad tactics and melee.
Position checks use the configured decision interval. A guard considers an
incoming punch every simulation tick, including between position checks.
`Combat::melee_choice(actor)` reports the most recent choice. Use
`Combat::action_phase(actor, time)` to inspect the action still playing.

Punches have a windup and recovery. During the strike window, the final animated
hand sweeps a small padded segment against existing body/scenery collision bounds.
Only its first contact can receive damage, once per swing; there is no nearest-enemy
selection. Contact is queried against the pose's world snapshot and consumed by
gameplay on the following tick. Scenery and a shoulder-to-contact sight check block
through-wall hits. This is tick-sampled fist motion, not continuous skeletal mesh
collision; box corner padding is conservative. Getting hit also
feeds the victim's observation memory. Blocking currently reduces incoming damage
from any direction for a 0.65-second guard window, followed by a brief cooldown.
This is a simple placeholder block, not directional parry logic.
Guards with fresh direct observations have a configurable 30% chance to attempt
a block after a short reaction delay, provided they are not already attacking or
recovering. The roll is per attack, independent of tick frequency.

Health uses the existing Item durability component. As health falls, the torso's
angular drive softens and its permitted deflection increases. Hit impulses use the
existing physical-parts solver after clip sampling. Root position is still owned
by locomotion; this is torso recoil, not a full ragdoll. Actors share model and
rig definitions and keep independent small reaction/pose state.

The player's lethal hit is intercepted before irreversible depletion: its health
restores to maximum in the same tick while the hit impulse and temporary weakness
remain. Enemies at zero stop navigating/attacking; this prototype has no corpse
ragdoll or respawn for them. The HUD shows HP, last damage, and player reset count.

Rules, clip arbitration, health response and stage registration live in the supplied
`io-playground::combat` module. `io-playground::combat_camera` is a supplied Stage
policy returning relative camera intents. The native host binds models, keys and
HUD. The world supplies generic padded-segment collision queries and checked
restoration of durability; it does not choose targets or encode combat rules.

The [character asset](../assets/action-adventure/package.json) maps `torso`,
`aim` and `hand` to nodes and `punch` and `block` to clips. Each actor uses its
own model's bindings. The aim node must lie between the torso and hand. The
host still accepts explicit `torso_bone`, `aim_bone`, `hand_bone`, `punch_clip`
and `block_clip` scene overrides.

Tune speed, impact time, reach, damage, impulse, cooldown and player health
reset in `traversal.battle.combat`. `reach` only controls NPC swing intent.
`hand_radius` defaults to 0.09m and `punch_start_seconds` trims 0.15 authored
seconds of windup. Defaults use 1.8x playback,
a 0.2-second punch impact, 60ms strike phase, 40ms cooldown after the strike, and 35ms/80ms
blend-in/blend-out. `block_seconds` caps the block rather than locking gameplay to
the full authored animation. Blend times are also configurable.
`guard_chance` controls enemy block attempts (0 disables them, 1 always attempts).
Regenerate with `python3 tools/build_battle_demo.py --combat --tick-hz 60`.

Punch recovery is interruptible: another punch can start after 300ms by default,
even while the previous clip's hands are still returning. A single punch input
is buffered for up to 180ms when entered early. Repeated clicks refresh that slot;
they do not build an unlimited queue. No target is chosen when a punch starts.
Windup and strike remain protected against restart spam, and damage is resolved
at most once per swing when the hand actually contacts a body in its strike window.

New actions blend from the previous composed upper-body pose rather than passing
through idle. This pose is cached before physical recoil, avoiding feedback of
the same impulse into the next animation. Movement and lower-body poses continue
uninterrupted. `strike_seconds`, `cooldown_seconds`, and `input_buffer_seconds`
configure these timings independently of the source clip's recovery length.
