# Village Battle Exercise

Run from the repository root:

```sh
make release
./build/release/io --scene assets/dungeon/village-battle.json
```

For the version built with Quaternius's Medieval Village MegaKit, run:

```sh
./build/release/io --scene assets/dungeon/medieval-village.json
```

The converted kit meshes and images are included in `assets/medieval-kit`, so
the demo does not need the downloaded pack at runtime. The pack's CC0 license
is copied there. Houses are assembled from shared kit modules; their simple
colliders remain separate from the visual geometry. Window glass is converted to
opaque because the renderer does not yet support blended transparency.

Walk around the village and approach either open-roof tavern. Each has three
red raiders. Twelve other animated residents patrol the streets. Houses have
solid walls; taverns have open doors, solid walls and furniture. The open roofs
keep the interior visible. Trees and roads are decorative.

- **WASD:** move relative to the camera. **Shift:** crouch. **Space:** jump.
- **1 or left-click:** punch. **2:** block. **C:** toggle combat camera.
- Drag/orbit and scroll to adjust the camera; **Esc** exits.

The raiders use the existing visual observation, shared battle coordination,
background navigation, locomotion, and real-time melee combat. They pursue and
attack after noticing the player. Their shared squad can communicate sightings
across the two taverns. The player's health resets on a lethal hit; defeated
raiders stop fighting. Restart the scene to reset it.

This is an integration and performance exercise, not a finished game. Residents
follow fixed patrol loops and do not talk, fight, or have daily schedules. The
separate village exploration plugin's dialogue and turn-based encounters are not
active here. Combat uses the existing punch/block prototype, with no inventory,
quests, persistent save, or tavern interaction. The character and building art
are existing prototype assets.

The generated scene uses the existing dungeon action package and village house
and tree models. To regenerate after editing the script:

```sh
python3 tools/build_village_battle.py
python3 tools/build_medieval_village.py --pack '/path/to/Medieval Village MegaKit[Standard]'
cargo run --release --offline --bin io-validate -- scene assets/dungeon/village-battle.json
cargo run --release --offline --bin io-validate -- scene assets/dungeon/medieval-village.json
cargo test --release --offline -p io --lib village_battle_has_moving_residents_and_live_encounters_in_both_taverns
```

To measure the worker without rendering or player input:

```sh
cargo run --release --offline --bin io-worker-probe -- assets/dungeon/village-battle.json 900
```

The probe runs a stationary player and prepares frames on the CPU. It does not
measure GPU time, interactive combat, or rendered FPS. See [Benchmarking](benchmarking.md)
for the native renderer benchmark and [Pathfinder Combat](battle-combat.md) for
combat mechanics and limitations.
