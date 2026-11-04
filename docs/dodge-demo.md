# Controlled Dodge Exercise

From the repository root:

```sh
make release
./build/release/io --scene assets/dungeon/dodge.json
```

One orange NPC waits on a small flat arena. The blue player is the attack source;
WASD can move it behind or away from the NPC. Orbit and zoom work normally.
After two seconds, a ground-impact attack is telegraphed every four seconds.
The gold circle is locked at the NPC's position when the attack starts; it does
not follow the dodge. An orb descends at impact. The HUD shows awareness,
reaction, remaining windup, and the actual hit/escape result. The drill returns
the NPC to its starting position between attacks without teleporting it.

This is a reaction/locomotion exercise, not full combat: hits are counted but do
not damage health. The evasive step uses the existing running animation, not a
new roll animation or invulnerability frames. The impact is a two-meter-high
vertical cylinder, not a swept projectile or weapon collider.

## Configuration

`traversal.battle.dodge` configures probability, reaction delay, cooldown, travel
distance, action timeout, and seed. These are battle-plugin settings, not engine
constants. The demo defaults to a 70% attempt chance, 0.22s delay, and 1.5s cooldown.

```sh
python3 tools/build_dodge_demo.py --chance 0.7 --reaction 0.22 --seed 10
```

Restart the scene after regenerating it. `--chance 0` never attempts a dodge;
`--chance 1` always passes the probability check, but a late reaction or blocked
escape can still be hit. No rebuild is required for these settings changes.
The independent `dodge_drill` section defines the attack cadence, windup and size.
It is optional and is only the controlled demo's attack producer.

## Ownership and Contracts

- **Battle behavior (`io-playground::battle`):** attack IDs, threat interpretation,
  probability, reaction delay, cooldown, choosing a lateral destination, and hit
  accounting. Threats require actual visual evidence and the observer's existing
  attention threshold. A direct source-qualified threat enters the same
  `ObservationMemory` used for sightings and radio reports.
- **Traversal (`io-traversal`):** `Movement::interrupt(ticket, waypoint, seconds,
  world)` admits a bounded plugin-defined local action. It keeps the original
  objective/ticket, pauses route search for that actor, and uses the same executor.
  Completion, blockage, failure or timeout ends the local action and replans the
  retained objective from the resulting position. Replace/Cancel terminates it.
  There is no second route queue, motor, thread, or dodge enum in the engine.
- **Locomotion (`io-locomotion`):** opts into local actions through
  `TraversalExecutor::validate_local_action` and `execute_local`. It currently
  supports short supported walking segments (up to four meters), using the same
  steering, motor, and live collision/support pipeline. Other executors reject
  local actions by default. Athletics is not supported by this battle adapter yet.

The interruption is ticket-checked, lasts 0.05..2 seconds, and rejects overlapping
interruptions rather than stacking them. Query `local_action_active(actor)` for
ownership. It leases existing `Urgent` priority; this is distinct from ordinary
Urgent obstacle braking. The local action bypasses that brake policy, never the
physical collision checks. No A* expansions occur while the action executes.

Other combat code can submit `Input::BattleThreat(BattleThreat { ... })` instead
of enabling the drill. IDs must increase per attacker. Duplicate/older IDs are
ignored even after their presentation has expired. There is one pending attack
per defender, at most 16 retained attacks and 16 attacker ID streams per battle;
overflow is rejected, not silently dropped. Attack declarations alone do not
give the NPC awareness. This first implementation recognizes attacks by seeing
their source; separate projectile tracking, sound and radio threat cues are not
implemented.

One probability decision is made per noticed attack, never per frame. The seed,
actor, attacker and attack ID determine it independently of simulation rate.
Passing that check does not make a hit miss: the final position/body bounds are
tested at the impact tick. Timing resolution is still limited by the simulation
timestep. The controlled drill is not enabled in the existing dungeon battle.

## Verification

```sh
cargo test -p io --lib dodge_drill
cargo test -p io-locomotion --test plugin_contract local_action
cargo test -p io-playground probability_is_seeded
```

Tests cover chance endpoints, delay, cooldown, repeated IDs, unseen attackers,
blocked escapes, successful versus late dodges, repeatability at 30/60/144Hz,
ticket/objective preservation, cancellation, timeout, snapshot independence,
live obstacles after admission, and no route search during the local action.
