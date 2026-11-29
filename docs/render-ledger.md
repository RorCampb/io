# Render ledger

This is an experimental path, enabled by setting `IO_RENDER_LEDGER=1` before
starting the application. The normal renderer remains the default because the
first large-district measurements show lower upload traffic but lower FPS.
The setting is read once per process, before the first render frame is built.

Rust owns the world and the authoritative render data. Each camera builds its
visible frame with the existing `WorldView` query, selects model detail and
sorts by model. It retains each item's previous render record, assigning a new
version only when that record changes. A compact proposal contains the item
ID, version and model ID in draw order. It and the corresponding complete
records are borrowed by C for the duration of the frame; they are not copied
just to cross the language boundary.

The C renderer owns a ledger keyed by world identity and item ID. It compares
proposed versions with its accepted versions and reads complete records only
for misses or changes. Records occupy stable GPU slots; a separate per-frame
array of slot numbers preserves model-grouped instanced draws. C records the
frame revision once its instance, grid and joint uploads succeed. A failed
ledger update invalidates its state so the next proposal can rebuild it. World
identity changes also reset the ledger. Versions are per-camera render records,
and the app's frame serial distinguishes changes across cameras. A proposal
must describe its corresponding record accurately; item IDs and versions are
nonzero. Existing callers without a ledger identity use full-frame streaming.

The initial ledger is populated from a complete proposal. Records that leave
view remain available when they return; storage can grow with distinct items
seen by the renderer. If the GPU's texture-buffer limit is reached, the ledger
rebuilds from the current visible set. The renderer destroys all ledger storage
with its graphics context. Draw-slot indices and animation joint matrices are
still uploaded on changed frames; texture residency remains separate.

This first implementation does **not** eliminate Rust's full visibility query,
pose sampling, render-record construction, sorting, or CPU-side frame array.
Nor does it use a separate request/response round trip: C checks the proposal
and reads the matching borrowed records on demand. C's accepted revision is
renderer-local; Rust does not yet use a returned acknowledgment to avoid its
own frame-building work. Per-vertex GPU slot lookup and ledger bookkeeping
have costs, so reduced upload traffic is not by itself proof of higher FPS.

## Initial large-district comparison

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
list; it does not make a per-item Rust/C round trip. These comparisons do not
isolate the costs of version tracking, hashing, partial uploads, or shader
lookups. GPU and CPU times overlap and must not be added together.
