# Hillside village

From the project root:

```sh
make release
./build/release/io --scene assets/dungeon/hillside-village.json
```

The player, outlined in yellow, starts in the market square. Use **WASD** to walk,
**Shift** to crouch, **Space** to jump, left-drag to orbit, scroll to zoom, and
**Esc** to exit.
The simulation targets 144 ticks per second; rendering remains paced by the
display's VSync setting. Five connected neighborhoods contain 45 timber-and-plaster
homes, cobblestone squares, market stalls, wagons, trees, fences and props.
The slopes are a real physical heightfield; the grass and paving meshes follow
the same terrain triangles.

Ninety animated characters have individual, staggered sequences of
destinations. Each leg is planned by the existing background navigator using
the heightfield, solid houses and market stalls, and is executed by the existing
character motor. These are authored patrol destinations, not unscripted daily
schedules or crowd simulation. The houses are solid exterior scenery rather
than enterable buildings. Characters use the existing Mixamo prototype model,
not a medieval-clothing model, and some smaller props use the existing low-poly
street assets.

The houses, doors, shutters, wagon, crates, fences and cobblestone material use
Quaternius's Medieval Village MegaKit; converted meshes and texture images are
included in `assets/medieval-kit`, alongside the pack license. The renderer
supports base-color, normal and metallic/roughness maps. Blended window glass
is rendered opaque, and the current lighting does not reproduce the pack's
promotional render. The scene is a navigation and rendering exercise; it does not
include combat or the other village demo's dialogue system.

To regenerate, the original downloaded kit must be available:

```sh
python3 tools/build_hillside_village.py --pack '/path/to/Medieval Village MegaKit[Standard]'
cargo run --release --offline --bin io-validate -- scene assets/dungeon/hillside-village.json
cargo test --release --offline -p io --lib hillside_village_terrain_and_navigation_support_real_actors
```

For a paced, CPU-only observation of NPC movement and planning (30 seconds):

```sh
cargo build --release --offline --bin io-worker-probe
./target/release/io-worker-probe assets/dungeon/hillside-village.json 1800 > build/hillside-probe.json
```

The probe is useful for checking movement and route status. It does not measure
rendered FPS. Background routes can take time to plan, especially on startup.
