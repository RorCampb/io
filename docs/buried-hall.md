# Buried Hall

From the io repository root, run

```sh
make -j1 PROFILE=release build/release/io
./build/release/io --scene assets/dungeon/buried-hall.json
```

Hold **W** from spawn to walk through the small arch and follow the ramp down. Press **Tab** to conjure a light in the open left palm, leaving the right hand free for the sword. Press it again to lower the arm and fade the spell out. The spell starts off.

## Sword controls

Buried Hall starts in sword mode with the [sword lab](weapon-lab.md) controls at normal swing speed. The hall has no enemies.

| Input | Action |
| --- | --- |
| Hold left mouse | Swing once. Release early to return to guard. |
| Double-click left within 0.3 s | Thrust toward the reticle. |
| Hold right mouse | Turn your body while aiming or attacking. |
| Tap right just after starting a swing | Follow up with a slash from the other side. |
| **C** | Toggle between sword controls and free orbit. In free orbit, right-drag to rotate the camera. |
| **T** | Toggle the blade trail for inspecting swings. |

Aim left or right to choose the swing direction. Moving the reticle farther from center speeds up the swing. Starting a swing while moving gives it a wider arc, and **A** or **D** overrides the reticle direction. The wheel zooms. Press **V** to toggle display synchronization. Simulation runs at 60 Hz either way.

![Sword guard with palm light in the main aisle](../assets/dungeon/buried-hall-sword.png)

## Route

The entrance is 15 m from spawn. The ramp descends 20 m over a 50 m horizontal run. At normal walking speed you reach the vestibule in about 20 seconds. Continue through the 13 m arch into a 52 × 72 m hall with a 17 m ceiling. The straight route ends at an altar about 49 seconds from spawn.

Each side of the 20 m central aisle drops into a 16 m wide trench. Between the rows of columns, six stone bridges lead to individual burial chambers. With the original camera heading, hold **W** for about 29, 35 or 41 seconds from spawn, then take **A** or **D** to cross. The bridges are 3.4 m wide including the rims. The rims have 1.2 m high collision bounds to prevent falls in this scene without respawning. **S** retraces the central aisle to the surface.

## Lighting checks

| Location | What to inspect |
| --- | --- |
| Approach | The tunnel looks dark even from the sunlit avenue. The surface continues over the rooms. |
| Ramp | Four lanterns leave long stretches of darkness. Toggle the spell between them to check the illumination on the walls and floor. |
| Main hall | Warm lanterns alternate along the center. With the spell off, the upper columns and distant piers disappear into darkness. |
| Bridge | Orbit above the character. The 64 m shafts go black beyond the reach of the lights. The hand light reaches 7.8 m at full strength. |
| Side chambers | Three chambers have a lantern at the back. In the others the spell reveals the stone biers and brickwork. |

The scene has 18 fixed point lights, one warm spotlight over the altar and one shadow-casting sun. Three overlapping boxes reduce ambient light to zero in the doorway, on the ramp and throughout the buried rooms and shafts. Ambient light is evaluated at each surface, independent of camera height. The engine does not shadow local lights, so nearby objects can receive light through thin walls.

At the chamber thresholds, the stone sills and decks own the floor surface. The trench walls stop below it and the masonry extends into them to close the seam. The geometry test checks for overlapping slab tops that could cause z-fighting.

Adjust `underground` in `tools/build_buried_hall.py` to change the linear RGB of unlit stone. The stone modules come from `assets/sandstone-kit/stone/package.json`. Regenerating replaces the scene, deck and ramp meshes.

```sh
python3 tools/build_buried_hall.py
cargo run --offline --release --bin io-validate -- scene assets/dungeon/buried-hall.json
python3 -m unittest discover -s tests -p test_buried_hall.py
make -j1 PROFILE=release build/release/buried-hall-test
./build/release/buried-hall-test
```

## Engine captures

The main aisle and threshold show the current lighting with the spell off and on respectively. The interactive window can differ in antialiasing and camera distance.

![Main aisle](../assets/dungeon/buried-hall-interior.png)

![Crouched view through the chamber threshold](../assets/dungeon/buried-hall-threshold.png)
