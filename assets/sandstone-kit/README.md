# Blank architectural modules

Open `sandstone.blend` for all 12 editable meshes, or take any standalone GLB. Each module has a bottom-center pivot, planar tiling UVs, and no assigned material or texture. The Blender edge bevels are editable. The GLBs have the bevels applied.

| Modules | Width × depth × height |
| --- | --- |
| Square, tapered, octagonal, round and stepped columns | 1.5 × 1.5 × 4 m |
| Round, pointed, segmental, angled and corbel arches | 4 × 1 × 4 m |
| Large-block and brick walls | 4 × 0.5 × 4 m |

Use 4 m center spacing along X for walls and arches. The arch openings are 2.5 m wide at floor level and 3.5 m high at the crown. Each wall is a single mesh with individually selectable masonry pieces. The large blocks have 2 × 1 m faces. The bricks have 25 × 10 cm faces. The brick panel has 29,040 triangles because all 660 full and half bricks have modeled edges.

For io, import `package.json` under the `sandstone` namespace. Mesh names match the GLB stems, for example `sandstone/arch-round`. To regenerate the files from the repository root with Blender 5.3, run

```sh
blender -b --factory-startup --python-exit-code 1 --python tools/build_sandstone_kit.py
cargo run --offline --bin io-validate -- package assets/sandstone-kit/package.json
```

## Stone variant

Open `stone/stone.blend` for the same 12 modules with the 2048 × 2048 stone image packed into one shared material. The blank GLBs remain independent. For io, import `stone/package.json` with namespace `stone`, then reference meshes such as `stone/arch-round`. Each .gltf needs its matching .bin and the shared `stone.png` in the same directory.

The stone UVs stay inside the image. The curved column shafts use mirrored half wraps, the inside of each arch follows its profile, and each masonry unit samples a different patch. The material uses the supplied image for base color and a constant roughness of 0.86.

To regenerate only the stone variant, run

```sh
blender -b --factory-startup --python-exit-code 1 --python tools/build_sandstone_kit.py -- --stone
cargo run --offline --bin io-validate -- package assets/sandstone-kit/stone/package.json
```
