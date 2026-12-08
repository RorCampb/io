# How a village frame reaches the display

The C renderer receives a camera frame from Rust. It keeps meshes, textures and
instance records on the GPU across frames. Three kinds of work still recur
during a walk. A changing view makes Rust reconsider visibility. C reconciles
the visible order and streams animation data. The GPU runs a shadow pass and
shades the visible surfaces, even when many instance records stay unchanged.

## Three different clocks

| Clock | What advances it | What the next stage sees |
|---|---|---|
| Simulation tick | The Rust worker steps the world at the configured rate, 144 Hz in this scene | A single latest completed publication |
| Camera frame serial | Rust builds a dirty view or sees a changed world revision | Borrowed arrays, a world identity and patch ranges relative to a base serial |
| GPU execution | The OpenGL driver schedules submitted work | The CPU can start later frames before earlier work completes |

### From input to a borrowed frame

1. [The C game loop](../csrc/main.c#L340) samples movement, calls
   `io_app_update`, checks the drawable size, requests `io_app_frame`, then
   draws and swaps. The normal interactive path uses a worker. Tests and
   captures can step the simulation inline.
2. [The worker](../src/worker.rs#L249) uses bounded queues for commands and
   replies. At the [end of a tick](../src/worker.rs#L407) it publishes a
   complete read-only world version, cloned game state, active indices and
   timing information under a short lock. World versions share item pages
   and spatial data. See [world publications](world-publications.md).
3. [The Rust app](../src/app.rs#L1549) polls that slot with
   [a nonblocking lock](../src/worker.rs#L287). It keeps the previous
   publication if the lock is busy or the tick is unchanged. The renderer can
   skip ticks. The worker never has to queue a rendered frame per tick.
4. [Camera follow, interpolation and world revision](../src/app.rs#L1658)
   determine whether the camera needs another build. Each camera has its own
   [change cursor](../src/projection/visibility.rs#L21). A missing history,
   new world or terrain change resets the cache. A changed query region or
   spatial revision can repeat the spatial query. A changed view can repeat
   culling and detail selection using cached geometry. A stable view can
   revisit live items and changed scenery only.
5. [Rust exports pointers and lengths](../src/lib.rs#L808) into the prepared
   frame. [The C contract](../include/io.h#L203) allows those arrays to be
   read until the next mutable app call or free. C must consume them within
   that lifetime. Model vertices, indices and texture pixels returned by the
   separate asset APIs have process lifetime.

The market replay advanced by a median of three simulation ticks per submitted
frame. All 659 measured frames had a new camera serial and a matching
previous base serial. No simulation publication backlog is required to explain
multiple frames in flight on the GPU.

## GPU buffers

[The renderer](../csrc/renderer.c#L594) checks whether an uploaded frame exists
and compares world, source and serial. A matching serial for the same source
can reuse dynamic uploads and a valid shadow map. The main scene still draws.
For a changed frame, patches require a matching base serial. A stale base or a
source switch triggers reconciliation against the complete arrays.

| Resource | How it is updated |
|---|---|
| [Mesh vertices and indices](../csrc/renderer.c#L359) | Cached by model ID. The first use creates a VAO and two static buffers. Instances share them, including UVs. |
| [Material textures](../csrc/renderer.c#L385) | Cached by texture ID. Demand can preload a missing texture and a visible material can load on demand. The 256 MiB budget is soft. Only unused textures older than two seconds are eligible for trimming. The walk retained 19 textures, about 408 MiB including estimated mip storage, with no evictions. |
| [Main instance ledger](../csrc/render_ledger.c#L64) | A hash table maps item IDs to stable 96-byte records. A version mismatch copies a transform, color and joint offset. Nearby dirty slots share an upload. An array of four-byte slot indices specifies draw order. |
| [Direct and shadow instances](../csrc/renderer.c#L540) | Empty valid patches skip work. Small edits use an in-place range upload. Missing bases, length changes, invalid ranges and edits over half the list replace the stream. Shadows use this path even when the main pass uses the ledger. |
| [Joints and supporting data](../csrc/renderer.c#L606) | Each changed frame streams main and shadow joint matrices separately, plus lights, tile indices, grass interactions and any grid data. Rust samples [main poses](../src/projection.rs#L451) and [shadow poses](../src/projection.rs#L688) separately. |
| [HUD](../csrc/hud.c#L187) | A persistent vertex buffer receives new glyph data when dirty or resized. Drawing it is separate from rebuilding it. |

[Dynamic uploads](../csrc/dynamic_buffer.c#L22) keep a buffer ID and grow its
capacity geometrically. Each nonempty full upload requests replacement storage
with `glBufferData(..., NULL, GL_STREAM_DRAW)`, then writes the payload with
`glBufferSubData`. This permits the driver to retain old storage while earlier
draws finish. It does not guarantee a wait-free upload. Storage requests,
payload bytes and physical memory allocations are different measurements.

### What changed during the walk

The village selects the [ledger by default](../src/projection.rs#L320) because
it contains seeded foliage. Rust retains sorted [model and item order](../src/projection/visibility.rs#L237).
Each pass reports one contiguous changed range. A small membership change can
therefore produce a wide range. When the visible length changes, C checks the
entire proposal list. The version checks still prevent most record writes.

- Visible length changed on 560 of 659 frames. C checked an average of 2,821
  proposals out of 3,083 visible instances and rewrote an average of 68 slots.
  Across the walk, C checked 91.5% of all visible proposals.
- The [dirty scan](../csrc/render_ledger.c#L120) traversed an average of
  4,317 resident slots per frame, including previously visible items. The
  order buffer uploaded on 615 frames, including 55 with unchanged length.
- Joint matrices were 83.2% of the measured dynamic payload. The median main
  pass carried 72 character palettes. The shadow pass carried 91 every frame.
  Each palette contained 65 matrices of 64 bytes each.

| Payload | Mean bytes per frame | Share |
|---|---:|---:|
| Shadow joints | 378,560 | 46.9% |
| Main joints | 293,605 | 36.4% |
| HUD | 66,945 | 8.3% |
| Lights, light tiles and grass interactions | 33,010 | 4.1% |
| Shadow instances | 16,179 | 2.0% |
| Main draw order | 11,412 | 1.4% |
| Main ledger records | 7,820 | 1.0% |
| **Total** | **807,531** | **100%** |

The total was 34.7 MiB/s of dynamic buffer writes. Shares are rounded.
The ledger saves upload bytes while still doing CPU work to reconcile the
list. The byte split alone cannot identify the most expensive CPU or GPU stage.

## Draw calls

The [shadow pass](../csrc/renderer.c#L473) groups casters by model and draws
each group into a 2048 × 2048 depth texture. Its volume and visibility differ
from the main camera. Rust selects the [first variant of each casting state](../src/projection.rs#L685).
The [main pass](../csrc/renderer.c#L697) draws each model group once per
material part using instancing. A material part can reference three texture
maps. The original [fragment shader](../csrc/renderer.c#L114) samples the
shadow map nine times for fragments inside the shadow volume.

| Pass | Median GL calls per frame | Median submitted triangles |
|---|---:|---:|
| Main scene, 28 model groups and 3,414 visible instances | 68 | 5,932,496 |
| Shadow depth, 617 caster instances | 16 | 4,965,144 |
| Selected player stencil and outline | 9 | 442,008 |
| HUD | 1 | 878 |
| Empty grid | 1 | 0 |

The median was 95 calls including one zero-vertex grid call. The stock
model and shadow counters capture the first two rows. Each main material
part issued three texture binding requests, a median of 204 requests per
frame. The texture cache needed no new uploads during measurement. The [outline](../csrc/renderer.c#L718)
submits the full 49,112-triangle player once to stamp the stencil and eight
more times with screen offsets. The first draw disables color writes.
The median combined 3D submission was 11,339,648 triangles before clipping
and depth rejection. The 91 character meshes account for about 90% of
shadow triangles. That percentage does not measure their share of GPU time.

## What can block

The interactive loop [requests swap interval one](../csrc/main.c#L202) and
[swaps through SDL](../csrc/main.c#L460). It has no explicit fence-based
limit on frames in flight. The driver can wait inside an upload, a depth clear,
a draw or the swap. The HUD measures loop timing after swaps. It cannot
measure physical display scanout.

In two earlier full-detail walks with nine shadow lookups, 384 of 1,317
intervals exceeded 25 ms. Of those slow intervals, 308 included a shadow
depth clear over 5 ms and 145 included a ledger upload over 5 ms. The sets
overlap. Those clears took a median 17.98 ms elapsed with 0.015 ms of thread
CPU. The uploads took 15.42 ms elapsed with 0.088 ms of thread CPU.
This is evidence of waiting at submission sites. It does not establish that
clearing depth or copying item records consumed that much GPU time.

Reducing the filter to one lookup lowered the slow-frame share from 29.2%
to 15.1% on the textured walk. The median backlog remained eight earlier
frames in both variants. A useful next experiment is to limit outstanding
GPU work while holding scene and resolution fixed, then compare completion
latency and pacing separately. A cap may move the wait or reduce throughput.

## Measurement scope

This audit used the working tree based on `808b250`, including local changes.
The draw and upload counts came from a separate full-detail walk with 90 NPCs,
4× MSAA, a 5120 × 2774 drawable, VSync and the original shadow shader.
The replay steered toward the recorded path with estimated camera inputs.
After a 2.5-second warmup, the capture covered 659 frames over about 14.6
seconds. The simulation advanced at 144 ticks/s.

The diagnostic counted OpenGL calls at submission and checked the main and
shadow counts against the renderer's own counters. Per-frame buffer byte
deltas plus HUD writes matched every measured `glBufferSubData` total and
the renderer's upload counter. The timing comparisons came from separate
Metal-instrumented runs, without OpenGL timer queries. None of these tests
requires changing the production shader or game settings.
