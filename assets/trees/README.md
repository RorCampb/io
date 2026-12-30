# Mesquite and live oak prototypes

Texture-free tree prototypes with thinner branching and reusable leaf-pattern
meshes. The mesquite pattern models a compound leaf with paired rows of narrow
leaflets; the live oak pattern uses simple, oval, alternate leaves. References:
[Virginia Tech honey mesquite](https://dendro.cnre.vt.edu/dendrology/carddetail.cfm?ID=539)
and [Texas A&M live oak](https://texastreeid.tfs.tamu.edu/content/treedetails/?id=109).
The included `preview.png` is a Blender render, not an engine screenshot.

Each species has nine GLBs: three `foliage_batch` assets, two `base` assets,
two matching `crown` assets, and two assembled `tree` assets. The leaf batches
are authored once and replicated into the crowns by the builder. The assembled
GLBs contain expanded geometry, so these are not runtime GPU instances. Pair a
base and crown with the same number and the same transform; crowns are fitted
to their matching branch structure. Use the independent foliage batches for
custom authoring. `trees.blend` holds editable objects in named collections;
the batch collections start hidden in the viewport.

The mesquites are approximately 3.8–4.1 m tall, while the live oaks are about
7–8 m tall; no scaling is needed to preserve their relative sizes. The GLBs use
glTF Y-up, meters and the authored ground-level origin; Blender is Z-up.

**Performance:** these are detailed prototypes, not final low-poly trees. Each
assembled mesquite has 65,676 triangles; each assembled oak has 135,500. Foliage
is geometric with double-sided, opaque materials. They have no LOD, wind
animation, textures or authored collision. Create lower-detail models before
placing many in a scene.

`package.json` registers the assets and appearances. Validate from the repo root:

```sh
cargo run --offline --bin io-validate -- package assets/trees/package.json
```

Rebuild the GLBs, Blender source and preview (overwrites generated files):

```sh
/Applications/Blender.app/Contents/MacOS/Blender --background --python tools/build_trees.py
```

The package manifest is maintained separately. Save hand edits to another file
before rebuilding.
