# Render ledger

Each Rust camera remembers the world identity and change sequence from its
last successfully prepared frame. It reads `ChangeLog::since` from that cursor,
so rendering can skip simulation ticks without losing changes. A new world,
missing history or a terrain change triggers a full rebuild. An interrupted
build leaves the camera without a cursor and forces the next build to resample.

The main and shadow passes retain separate sets of candidates. A change in
query region or spatial revision triggers another spatial query. If the view
and candidate list are stable, each pass revisits live items and changed
scenery, including candidates that were previously culled. Animation, joint
attachments and interpolation still run without a logged movement. Camera
motion triggers fresh visibility and detail selection using cached world-space
bounds and transforms. Each camera periodically drops geometry outside both
candidate sets as it explores the world.

Rust lends C the complete sorted instance arrays and a changed range per pass.
A range is valid only when the renderer has uploaded the same world, mode and
base frame serial. Missed frames and view switches use the complete arrays.
The direct path skips empty ranges, patches small edits and replaces the
buffer for larger edits or changes of length. Joint palettes, lighting, grass
interactions and texture demand are handled separately.

Scenes with seeded foliage use the render ledger by default. Other scenes use
the direct stream. Set `IO_RENDER_LEDGER=0` to force direct streaming or
`IO_RENDER_LEDGER=1` to request the ledger for every scene. The setting is read
once per process. Rebuild native clients after updating the `IoFrame` layout.

The ledger stores transforms, colors and joint offsets in stable GPU slots
keyed by world and item ID. Rust supplies a version and model ID for each
visible record. C reads complete records only on misses or version changes.
A separate array of slot numbers maintains model order as foliage enters or
leaves view. It uploads only when the order or count changes, or when the
renderer has to reconcile the full proposal. The renderer accepts a serial
after the uploads succeed. A failed ledger update invalidates the ledger.

Records can remain resident after leaving view. At the texture-buffer limit
the ledger rebuilds from the visible set. If that set alone exceeds the limit,
the renderer uses the direct stream. All GPU storage belongs to the renderer
and is released with its graphics context.

## Initial large-district comparison

These historical measurements predate incremental frame preparation.
Two runs per mode on Apple M3 Pro, 2560x1600, 4x MSAA, 60 warm-up and 180
measured frames, orbiting camera, HUD enabled, and the untextured
`assets/district/huge.json` scene. The scene has 80,446 items, approximately
63,000 visible, and 8,192 moving animated actors. Numbers are ranges across
the two runs and cannot determine precisely where time is spent.

| Measurement | Default | Experimental ledger |
| --- | --- | --- |
| Throughput | 30.44–30.50 FPS | 29.32–29.58 FPS |
| Instance stream upload | 6.28 MiB/frame | 0.99 MiB/frame |
| Joint stream upload | 7.00 MiB/frame | 7.00 MiB/frame |
| CPU frame preparation | 23.24–23.31 ms | 23.86–23.92 ms |
| CPU submission | 0.78–0.92 ms | 1.29 ms |
| GPU elapsed query | 21.53–21.75 ms | 22.49–22.50 ms |

The ledger reads compact proposals in shared CPU memory and uploads a slot
list without a per-item Rust/C round trip. These comparisons do not
isolate the costs of version tracking, hashing, partial uploads, or shader
lookups. GPU and CPU times overlap and must not be added together.
