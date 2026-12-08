# Lighting preset plugin

`io-lighting` provides a composable, deterministic listener for the world's
existing ambient and direct lights. Presets identify a directional sun by its
stable light ID, specify ambient, sun direction, color and intensity, and scale
the existing point and spot lights. They blend over a configured duration;
interrupting a blend starts from its current published value. A zero duration
applies immediately. Lights omitted by the preset keep their original geometry
and shadow configuration. The sun direction follows a valid spherical path,
including when the two directions point in opposite directions.

The gameplay plugin owns the module and its state. No plugin advances the world a
second time: `io-playground` calls the module during its ordinary update. The
module can also be registered as an `io_game::GamePlugin` in a session without
another authoritative plugin. Plugins composing it can call `trigger` for a
numeric preset ID or `update` once per tick with their own `PluginWorld`.
Callbacks do no file or GPU work. World snapshots retain their original lighting.

`traversal.lighting` accepts the following optional definition:

```json
{
  "presets": [
    {"id": 1, "duration_seconds": 5, "ambient": [0.16, 0.17, 0.19],
     "sun": {"id": 1, "direction": [-0.614, -0.086, 0.785],
             "color": [1, 0.95, 0.88], "intensity": 0.95},
     "local_light_scale": 1},
    {"id": 2, "duration_seconds": 5, "ambient": [0.065, 0.075, 0.12],
     "sun": {"id": 1, "direction": [-0.8, -0.15, 0.3],
             "color": [1, 0.57, 0.35], "intensity": 0.4},
     "local_light_scale": 2}
  ],
  "regions": [
    {"min": [300, 218, -100], "max": [330, 289, 100], "enter": 2, "exit": 1}
  ]
}
```

Regions use world-space coordinates and listen to the traversal player's anchor.
Crossing in and out fires once per boundary; entry wins over exit when crossing
between adjacent regions. Overlapping regions are rejected to avoid ambiguous
priority. A game can also send `io_playground::Input::Lighting` with
`io_playground::io_lighting::Command::Trigger(id)` through the existing typed
command path, including the simulation worker.

Try the opt-in village scene, then walk east across x=300 to enter the dusk
region. Walk west out of it to return to daylight:

```sh
make release
./build/release/io --scene assets/dungeon/grid-village-lighting-demo.json
```

This plugin does **not** calculate ambient occlusion, indirect light, lightmaps,
light probes, or disk streaming. It controls the renderer's current ambient,
directional and local lights; adding baked or real-time indirect illumination
requires renderer and asset pipeline work. Setting ambient color is not a
substitute for bounced-light simulation. Each transition publishes updated world
lighting on simulation ticks, rebuilding the existing light index, so large
light collections need profiling before heavy use.
