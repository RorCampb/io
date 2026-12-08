# Benchmarking

From the project root, watch a small animated crowd:

```sh
python3 tools/benchmark_engine.py --cases animated --counts 25 100 250 --watch
```

Each run previews the scene for three seconds, measures it uncapped, then holds
the final scene until you press Enter. Mouse controls work during preview and
inspection. Press Esc or close the window to stop the entire sweep. Preview uses
a separate world, so inspecting it cannot change the measured simulation. The
measurement starts from the configured scene and runs its warm-up normally.
The time waiting for Enter is not included in results. Native-process timeouts
are disabled in watch mode so inspection is not cut short.

For unattended measurements:

```sh
python3 tools/benchmark_engine.py --cases static animated moving camera
```

The script builds release, generates scene JSON, and starts a fresh native process
for each repeat. Defaults are 120 warm-up frames, 300 measured frames, three repeats,
and a 60 FPS target. Simulation advances by 1/60 second per rendered frame, with
the engine's existing fixed simulation tick. Benchmarks default to uncapped rendering
and use `--benchmark-vsync` for display pacing. Esc cancels measurement. Resizing or minimizing the
window invalidates the run. Native GUI access is required.

Override the load ladder to explore a specific boundary:

```sh
python3 tools/benchmark_engine.py --cases animated moving --counts 100 250 500 1000 2000 --frames 600
```

The static case measures repeated boxes with a cached frame packet. Animated
crowds share runner geometry but evaluate independent animation players. Moving
crowds also follow short routes, exercising spatial updates. The camera case
orbits a cropped view of boxes to exercise changing visibility and frame packets.
Static and crowd views zoom out to fit the requested population; these tests
do not maintain a constant model size on screen. `--spacing` sets the distance
between items (default 3 world units). Camera-fit errors are checked before building
or allocating the scene and suggest a smaller spacing. Reducing spacing can cause
models and routes to overlap, so record it when comparing workloads. A layout
limit is not evidence of an engine capacity limit. A larger count therefore does
not represent the same workload as detailed characters viewed close up.

The script stops increasing a case when every repeat exceeds the target budget,
or when the intended full population is not visible. Passing requires throughput
at or above target and both p95 frame time and p95 GPU time within the corresponding
budget. `--continue-past-budget` disables the budget stop. Exhausting the configured
ladder means only that no larger load was tested, not that the engine has no limit.
Use `--counts` to refine the interval between passing and failing loads.

## Measurements

Each run writes raw samples and summaries under a new `build/benchmarks/<timestamp>`
directory. `summary.json` records repeats, scene and executable hashes, commit,
dirty worktree status, platform, resolution, driver, and stopping reasons. Native
stderr goes to a corresponding `.log`. A completed report is aggregated into the
summary even if you press Esc during the subsequent inspection. Failed runs print
the log tail in the terminal; resizing/minimizing invalidates timing rather than
being classified as a performance limit.

Times are milliseconds; summaries contain mean, p50, p95, p99, and maximum:

| Measurement | Includes |
| --- | --- |
| `update` | Rust world simulation and scripted camera action |
| `prepare` | Rust visibility, pose sampling, and frame-packet construction |
| `submit` | C buffer uploads and OpenGL draw submission, including driver waits |
| `frame` | Update, preparation, submission, and swap on the CPU |
| `gpu` | GPU elapsed query around renderer upload/draw commands |

GPU results are collected after the measured sequence, with no per-frame forced
GPU finish. Warm-up work is drained once before timing. Throughput includes final
GPU completion and result collection. CPU and GPU work overlap, so their times
must not be added together. Reported uncapped throughput is not a promise of
displayed FPS; compositor and driver behavior can still affect it.

Samples also record visible items, spatial candidates, joint matrices, and upload
bytes. Reports include dynamic buffer capacity, capacity growths during measurement,
and peak process RSS (macOS bytes). Buffer capacity is logical storage, not measured
physical GPU memory. RSS includes startup and warm-up; watch mode's preview can
raise its peak. Compare memory results from unattended runs.

Each sample also reports active simulation items, model draw calls, submitted
triangles, and instance, joint, and grid stream upload bytes. Model draw calls
and triangle counts cover the instanced model pass; they exclude the grid, HUD,
selection outlines, and effects. Submitted triangles are counted before GPU
clipping and culling, not the number that reached rasterization. Stream upload
bytes count CPU data passed to OpenGL, not driver-internal copies or texture and
static-model uploads. A cached frame can report zero stream uploads.
Light upload bytes include the selected lights and screen-tile lists. Shadow
upload bytes, shadow draw calls, and shadow triangles cover the separate
directional shadow pass; they are zero when its cached map is reused. Main-pass
draw calls and triangles do not include shadow-pass geometry.
With the render ledger, instance upload bytes include changed GPU records and
the per-frame draw-slot list; buffer capacity includes both ledger buffers.
See [render ledger](render-ledger.md) for its retention and synchronization rules.

Repeat comparisons on the same machine, power conditions, framebuffer resolution,
MSAA, scene, warm-up length, and build profile. Keep other heavy workloads closed.
Use the same watch setting for comparisons. Investigate consistent regressions
across repeats rather than treating a single noisy frame as a capacity limit.

The native measurement mode also accepts existing scenes directly:

```sh
make release
./build/release/io --scene assets/street-kit/demo.json --benchmark-out build/street-benchmark.json --benchmark-frames 600 --warmup 120 --benchmark-watch
```

Benchmark mode sets render/simulation distance to 20,000 units. The scene camera
still controls viewport culling. This stresses more world activity than the normal
default distance. Pass `--benchmark-scene-distance` to retain the scene's own
distance when measuring the normal view. Remove `--benchmark-watch` for automated measurement.

For the real worker and display pacing, add `--benchmark-realtime --benchmark-vsync`.
The report includes sampled worker tick, overrun, snapshot age, simulation and
snapshot timings. In this mode the worker advances on wall time; the deterministic
fixed-step field does not describe worker time. `--view-target X Y Z` and
`--view-orbit YAW PITCH` choose a reproducible camera target and relative orbit
in degrees. For example:

```sh
./build/release/io --scene assets/dungeon/hillside-village.json --view-target 205 165 4.5 --view-orbit 0 -25 --benchmark-realtime --benchmark-vsync --benchmark-orbit --benchmark-scene-distance --warmup 1200 --benchmark-frames 600 --benchmark-out build/hillside-pacing.json
```

## AI-driven hillside walkthrough

Build once, then run the walkthrough without compiling or running other
benchmarks at the same time:

```sh
make PROFILE=release build/release/io
python3 tools/benchmark_walkthrough.py --display 1 --fullscreen
```

`--display` is an SDL display index (typically 0 for the primary display and 1
for the other). Omit `--fullscreen` for a window. The default 3,600 measured
frames take about a minute at 60 Hz, plus 300 warmup frames; at lower frame rates
the run takes longer. Use `--frames`, `--warmup`, `--output`, or `--no-hud` to
change those settings. `--route path.json` accepts a JSON array of at least two
`[x,y,z]` navigation goals in scene coordinates. Goals need to be reachable and
within the scene's navigation domain. The default route visits village districts.

The script saves a separate scene in its new output directory and leaves the
authored scene alone. The normal NPC navigator controls the original hero and
the camera follows that hero. Because the traversal contract requires a separate
player, one existing villager is assigned the idle player controller during this
benchmark; the total character count is unchanged. Four equal frame ranges reset
the camera to the follow view and request different orbit angles and zoom levels.
Camera collision and zoom limits can affect the resulting view. Navigation runs
on the real-time worker; planning and collisions mean that progress and timing
are not guaranteed to be identical between runs. Check the recorded player
positions and travel before interpreting a result.

`summary.json` contains per-view frame, GPU and sampled simulation timings,
player travel, memory and buffer summaries. `raw.json` retains per-frame data,
including elapsed time, camera target, player position, worker snapshot age,
submitted triangles, draw calls, uploads, shadows and texture-cache bytes.
`manifest.json` records the command, route, and input and executable hashes.
Frame timing includes the VSync swap call; throughput is not a direct display
presentation measurement. GPU timers and worker samples are separate metrics;
worker samples are not a complete trace of every tick. Process resident memory and
default malloc-zone live bytes/blocks are sampled every 60 measured frames;
peak RSS covers the full process. Live block counts are **not** allocation-event
counts, and these samples do not measure all GPU/driver allocations. Buffer
growth counts cover the renderer's tracked streaming buffers only.

## Snapshot CPU and allocation comparison

The dedicated profiler compares the village, the same village with its navigation
crowd removed, and a minimal scene. It makes copies of the input scene and runs
each case both with and without instrumentation. Build both binaries and run:

```sh
cargo build --release --offline --bin io-worker-probe
cargo build --release --offline --features snapshot-profiling --bin io-snapshot-profile
python3 tools/profile_snapshots.py --seconds 10 --warmup-seconds 2 --repeats 2
```

Use `--scene` to choose an input, `--cases village no-crowd` to select cases,
and `--output` to name a new results directory.
The manifest records inputs, executable hashes and run settings. Raw JSON contains
events for each measured operation; summary files group them by phase, originating
context and executing thread. CPU percentages are CPU time divided by measurement
wall time, expressed as a percentage of one logical CPU. Timings include percentiles,
and allocation counts and bytes reflect requests to the Rust global allocator.
Requested bytes are allocation traffic, not resident memory or a measure of leaks.

The worker simulation is inclusive of its world, plugin and animation phases;
reader polling includes any snapshot cleanup it performs. Do not add these parent
and child figures together. Cleanup figures cover the snapshot's poses, items and
two spatial indexes, plus the game clone; other fields drop normally. Instrumentation
adds overhead, and the unprofiled runs provide a useful comparison. This CPU-only
probe runs the worker and frame preparation without an OpenGL renderer, GPU or
driver, so it does not account for all CPU use in an interactive fullscreen run.
With [shared world versions](world-publications.md), `collect_update` includes
the nested snapshot capture phases. Sum it with `clone_game` for worker-side
publication costs. The render thread acquires the latest handle during
`poll_snapshot`. Copy-on-write work occurs when the simulation changes a shared
page and is included in the corresponding simulation phase. Planning snapshots
are captured in the tick context when a job is submitted. Compare allocation
traffic across the complete simulation and publication phases to account for
work that moved between them.
