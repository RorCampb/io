# Layered foliage shape study

An alternative to `assets/trees` with leaf clusters arranged in overlapping
layers. The oak leaves use tapered, rounded outlines inspired by the supplied
reference photo; the mesquite uses paired rows of narrow leaflets. Each GLB
foliage batch contains many leaf shapes in one reusable mesh. The close-up
`foliage-detail.png` shows an oak batch on the left and a mesquite batch on the
right; it is a Blender render and the batches are not shown at relative scale.

This version is an **appearance prototype**, not a low-poly optimization. The
assembled GLBs expand the leaf geometry: mesquite has 76,908 triangles and oak
has 194,300. The current io importer only supports opaque materials, so the usual
alpha-cutout foliage cards cannot currently be used for those exports. Reducing
geometry or adding suitable cutout support and LODs remains necessary before
using many trees at once. No wind or collision is authored.

There are three foliage batches, two branch bases, two matching crowns and two
complete trees for each species. Pair a numbered crown with the same numbered
base and identical transform. The oak is about twice the height of the mesquite.
`trees.blend` contains the editable models; `package.json` registers all 18 GLBs.
The earlier tree prototypes remain in `assets/trees` for comparison.

Validate from the repository root:

```sh
cargo run --offline --bin io-validate -- package assets/trees-layered/package.json
```

Rebuild the GLBs, source and tree preview (overwrites generated files):

```sh
/Applications/Blender.app/Contents/MacOS/Blender --background --python tools/build_trees_layered.py
```
