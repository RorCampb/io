# World publications

Simulation owns the mutable world. A planning job retains a read-only
`WorldSnapshot` when it is admitted. The renderer receives the version at the
end of a completed tick. Both share storage with the simulation, so a job can
span several ticks and still query the exact world it was given. Planning
continues to validate returned routes against the live world before execution.

## What a version retains

- `WorldView::items()` returns a borrowed `ItemStore`. Stable integer indices,
  ID lookup, iteration, `get` and `len` are available. Use iterators for
  subranges. `to_vec()` explicitly copies all records.
- The store groups 16 items per page. The first write after a snapshot detaches
  the directory of page references and the touched page if shared. Subsequent
  writes to that private page reuse it. Avoid mutable indexing for read checks.
- The general and physical indexes share their 32-unit grid rows and cell ID
  lists. A move updates the difference between old and new cell coverage.
  Large objects keep exact bounds in a separately shared overflow list.
- Pose maps, space locations, terrain, lighting, lookup tables and the change
  log use shared ownership. Pose values retain their own joint arrays. The
  change log stores 4,096 records in 64-record pages. An expired cursor still
  requires the consumer to resample.

## Publishing and reading

`World::snapshot()` captures the current version without draining any consumer
state. `take_publication_update()` also resets the diagnostic count of unique
marked items since the previous publication. Each update contains a complete
version through shared references. It can be cloned for several readers or
applied after skipped updates from the same world. The producer's mark count
does not determine which values are visible.

The worker publishes one immutable handle containing the game, world, active
indices, tick and timing data. It replaces the latest handle under a short lock
and releases the old handle outside the lock. A renderer can skip intermediate
ticks. Each camera uses its own change-log cursor for incremental preparation.
Commands and replies continue to use their own bounded queues. Game state is
still cloned separately each tick.

A planner keeps its own search state and route cache. Its snapshot is
independent of camera visibility and render cadence. While a reader holds an
old version, the corresponding old pages stay alive. Memory therefore depends
on the number of distinct pages written while those versions are retained.
