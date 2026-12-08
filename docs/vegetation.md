# Vegetation rendering

The hillside demo generates shared vegetation meshes from the supplied grass
GLB. It retains the original GLB with its skeleton and clips, but the generated
patches use one procedural vertex deformation instead of binding a skeleton to
every clump. The wind phase is shared by nearby clumps. Characters, route-driven
items and non-static physics bodies affect grass near their current interpolated
positions; grass springs back immediately as they move away. This is visual only:
there is no grass collider, persistent bending, or independent blade simulation.

An asset marked `"vegetation": true` opts into this rendering contract. Its
vertex `TEXCOORD_0` stores the clump root's local X/Y position, and vertex-color
alpha stores flexibility from zero at the root to one at the tip. Vertex RGB
still supplies the original material color. These generated assets do not use
texture maps, because their UV channel is used for the root coordinates.

Rust prepares a camera-centered 32 by 32 world-space grid of nearby moving-item
influences in the frame. Entries are assigned to every intersected cell; the C
renderer uploads the grid and a grass vertex only looks at entries in its own
cell. The grid covers at least an 80-unit radius, or the camera's query radius
if larger. If its data exceeds the texture-buffer limit, wind remains enabled but
local object bending is disabled for that frame. Shared wind uses the renderer's
wall clock; the nearby-object positions use the frame's simulation interpolation.

The demo disables individual grass shadow casting to keep the shadow pass
bounded; the grass still receives shadows. Rendering dense grass has a measurable
cost and does not guarantee the simulation or renderer will reach 144 Hz.

## Hillside ground bake prototype

The hillside generator also projects the actual generated grass meshes from
above into a single ground texture, using the seeded foliage placements. The
ordinary textured ground mesh receives that texture through the existing glTF
material path and still receives lighting and shadows. Regenerate it with
`python3 tools/bake_hillside_grass.py`, or regenerate the full hillside scene
with `tools/build_hillside_village.py` (which also runs the bake).

Foliage batches over the textured, walkable terrain set `bake_distance` to 80
world units. Outside that planar distance from the camera target their 3D
instances are omitted; the already-textured ground remains. Omit this optional
field to retain the normal foliage behavior. Grass beyond the physical terrain
is not covered by this bake and retains its 3D representation. The cutoff is a
hard switch, so some popping is expected; this prototype does not cross-fade.
The bake is static and top-down: it does not preserve blade silhouettes or wind,
and it remains visible below the nearby 3D grass. The full ground texture is
loaded with the scene; it is not a chunked or streamed asset.
