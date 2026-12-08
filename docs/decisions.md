# Decision graphs and arbitration

[`io-decision`](../crates/io-decision/src/lib.rs) has no dependencies outside the standard library. The plugin supplies operations, values, time, priorities and actions. A decision can go directly to an executor or become an objective for [planning](planning.md).

## Attach a graph

1. Add operations to a `Builder` in dependency order. Use the returned node handles only within that graph. Each operation reads its declared inputs in the order supplied.
2. Call `finish(node_budget)` to validate the graph. The budget caps callbacks per evaluation by bounding graph size at construction. Each callback must bound its own work.
3. Share the immutable graph. Call `bind` for each owner to give it independent cached values and clocks. Cloning an instance copies its current values and shares the topology.
4. Call `evaluate` with monotonic simulation time and a function that implements the operations. The first evaluation visits every node. Further evaluations follow the cadence below.

| Cadence | When the operation runs |
| --- | --- |
| `EveryTick` | Each evaluation |
| `Interval(period)` | Once when due, sampling the latest inputs without replaying missed intervals |
| `OnChange` | When a direct input changes value, or after explicit invalidation |

`invalidate(id)` schedules an external input read. If the value stays equal, its dependents can stay cached. `value` reads a retained output and `ran` distinguishes a fresh sample. `reset` clears an instance. Evaluation scans nodes in order without allocating a new graph or starting a thread.

## Choose an action

Arbitrate once per exclusive resource. Give each participating source a unique, stable key in that arbitration, including when combining multiple graphs. Submit only currently eligible proposals. A committed source keeps control while it participates. Otherwise higher priority wins, followed by higher utility, the current source and finally the smallest key. With no offers the result is empty.

The owner maintains any suspended goal and supplies current or committed status from actual execution. A winning proposal alone does not guarantee acceptance. The executor still checks physical constraints and cooldowns. [Contract tests](../crates/io-decision/tests/contracts.rs) exercise two independent graphs competing and resuming.

## Combat integration

- [Squad tactics](../crates/io-playground/src/battle/decisions.rs) sample position on the scene's decision interval. Stale sightings trigger search and losing direct sight drops engagement between samples. A due dodge takes priority over routine movement. A committed local action retains movement until traversal releases it. A waiting dodge must still be within its deadline.
- [Melee](../crates/io-playground/src/combat/decisions.rs) evaluates independently after movement. Watching an incoming strike defers punching. Blocking wins once reaction delay, fresh direct sight, the deterministic roll and readiness allow it. The combat executor owns strike windows, damage and animation.

Run the guard scene with `./build/release/io --scene assets/dungeon/battle-combat.json`. The separate `assets/dungeon/dodge.json` exercise supplies timed ground threats.

```sh
cargo test --offline -j1 -p io-decision -p io-playground
cargo test --offline --release -j1 -p io --lib -- combat_tests:: traversal_tests:: --test-threads=1
```
