# Lighting

Lighting belongs to the Rust world. A scene can specify ambient light and a
list of directional, point, and spot lights:

```json
"lighting": {
  "ambient": [0.2, 0.22, 0.25],
  "lights": [
    {"id": 1, "type": "directional", "direction": [0.4, -0.6, 1],
     "color": [1, 0.95, 0.8], "intensity": 0.7, "casts_shadows": true},
    {"id": 2, "type": "point", "position": [10, 20, 4], "range": 8,
     "color": [1, 0.5, 0.2], "intensity": 2},
    {"id": 3, "type": "spot", "position": [20, 20, 6],
     "direction": [0, 0, -1], "range": 12,
     "inner_angle_degrees": 20, "outer_angle_degrees": 35}
  ]
}
```

IDs must be unique and nonzero. Color defaults to white, intensity to 1, and
`casts_shadows` to false. Point and spot positions are relative to the scene
origin; a directional light's direction points *toward* the light, while a
spot's points outward from its source. Spot angles are in degrees and must obey
`0 <= inner < outer < 90`. If `lighting` is omitted, the engine supplies a
default ambient and directional sun. An empty `lights` list produces ambient
lighting alone.

### Local ambient light

Add an `ambient_box` to `lighting.lights` to give an interior its own ambient
color while keeping daylight visible outside. For example, this room is 8 by 12
units with a 4-unit ceiling and a transition along the outer 0.2 units.

```json
{"id": 4, "type": "ambient_box", "position": [0, 0, 2],
 "half_extents": [4, 6, 2], "fade": 0.2, "color": [0.001, 0.0016, 0.0032]}
```

The center is relative to the scene origin. Optional `rotation_xyzw` rotates
the box around that center. The positive fade distance must fit within every
half extent. The shader blends toward the box color in linear RGB as a surface
moves inward from the nearest face. Overlapping boxes apply in list order.
Direct light, shadows and emission remain independent of the ambient color.

### World and renderer

In Rust, construct `io_world::Lighting` from `Light` values with a `LightKind`
enum and publish it through `World::set_lighting`. A world snapshot retains the
lighting revision it was created with. `WorldView::query_lights(center, radius)`
returns indexes into its `lighting().lights()` collection; directional lights
are global and local lights are selected by overlapping influence volumes, so
an offscreen light can still affect the view. Publishing a replacement currently
rebuilds the light index.

A traversal scene with the Mixamo player can opt into the Tab spell with
`"palm_light": true` at the scene root. This adds a presentation effect in
`src/palm_light.rs`. The pose layer samples the interpolated skeleton, blends
the arm and fingers into an offering pose, and derives the emitter from the
wrist. Both passes use the resulting joint palette. The frame appends one
point light before building the light tiles. Its unused cone W component
controls a depth-tested additive glow. This leaves the world lighting index
and simulation snapshots unchanged. The spell has no gameplay visibility
or AI perception effect.

Rust prepares the selected lights, conservative screen tile lists, and a
separate shadow-caster query in the render frame. The C renderer consumes the
borrowed frame, uploads the data, and performs the lighting and shadow passes.
If a tile list exceeds the GPU buffer limit, rendering falls back to testing all
view-selected lights. Shadow casters can be outside the camera view.

Base-color, normal, and metallic/roughness textures are sampled at the vertex
UV interpolated for each pixel. Shader derivatives of world position and UV
form a local surface basis for the normal map; no separate AI-style gradient
contract is required. Normal maps alter the surface direction used by the
lights, and metallic/roughness maps influence the approximate highlights. This
is a simple lighting model, not a complete glTF physically based renderer.

Currently one directional light may cast shadows. It uses a single 2048-square
shadow map covering a finite region around the camera target, with a half-extent
between 30 and 120 world units; the map is not cascaded. Point and spot shadow
requests, or multiple shadow-casting suns, are rejected at scene validation.
The shadow map is redrawn when the prepared frame changes. Its light-space grid
is aligned to world-space texels as the camera moves, and neighboring depth
samples soften its edges. Moving shadows can still show stepping at this map's
finite resolution.
There is no indirect lighting, ambient occlusion, or translucent shadow pass.
The finite shadow region and its resolution can cause distant objects to lose
shadows or produce coarse edges. Shadow geometry may use a different level of
detail from the main view.

An asset can set `"casts_shadows": false` to omit its instances from the shadow
pass while still receiving lighting and shadows. This is used for small grass
blades in the hillside village.

For event-driven presets and region listeners, see [Lighting presets](lighting-presets.md).
