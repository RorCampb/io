# Grid village

The grid village uses the same 576 × 512 terrain as the hillside village, with
nine houses in three rows, connected stone lanes, six timber lanterns and six
residents. Each house has a solid exterior; the interiors are not enterable.
The lanterns use the MegaKit wood texture and have warm point lights.

From the project root:

```sh
make release
./build/release/io --scene assets/dungeon/grid-village.json
```

Controls match the [hillside village](hillside-village.md). The grid is a
separate scene; the larger hillside village is still available. See the
[engine capture](../assets/dungeon/grid-village-engine.png) for the actual
lighting.

To rebuild the scene from the checked-in hillside scene, including its terrain
and foliage assets:

```sh
python3 tools/build_grid_village.py
cargo run --release --offline --bin io-validate -- scene assets/dungeon/grid-village.json
```

The lantern uses `T_WoodTrim_BaseColor.png` from the existing kit. To generate
the editable Blender file and rebuild its glTF, run

```sh
blender -b --python tools/build_wooden_lantern.py
```
