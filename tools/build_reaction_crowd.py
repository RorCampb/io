#!/usr/bin/env python3
"""Build a data-driven physical-animation comparison grid, without changing engine rules."""
import argparse
import copy
import json
import math
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def scene(count=200, tick_hz=144, synchronized=False):
    if not 1 <= count <= 1024 or not 4 <= tick_hz <= 1000:
        raise ValueError("count must be 1..1024 and tick_hz 4..1000")
    base = json.loads((ROOT / "assets/dungeon/entry.json").read_text())
    template = next(item for item in base["items"] if item["name"] == "hero")
    columns = min(20, count)
    rows = math.ceil(count / columns)
    width, depth = (columns - 1) * 3 + 10, (rows - 1) * 3 + 10
    center = [width / 2 + 5, depth / 2 + 5, 1.3]
    result = {
        "version": 1, "origin": [0, 0, 0],
        "dimensions": [width + 10, depth + 10, 30],
        "simulation": {"tick_hz": tick_hz},
        "camera": {"target": center, "zoom": min(.42, 22 / max(width, depth)),
                   "render_distance": math.hypot(width, depth) + 20},
        "assets": [{"name": "stone", "builtin": "box"}],
        "packages": copy.deepcopy(base["packages"]),
        "items": [{"name": "arena", "asset": "stone", "position": [5, 5, -.35],
                   "scale": [width, depth, .35], "tint": [.19, .23, .25],
                   "physics_body": {"type": "static"},
                   "collider": {"shape": {"type": "box", "half_extents": [width/2, depth/2, .175]},
                                "offset": [width/2, depth/2, .175]}}],
        "physical_reactions": {"members": []},
    }
    for index in range(count):
        row, column = divmod(index, columns)
        severity = column / max(columns - 1, 1)
        strength = .3 + 5.7 * severity
        angle = math.tau * row / rows
        name = f"subject-{index:03}"
        item = copy.deepcopy(template)
        item.update(name=name, position=[10 + column * 3, 10 + row * 3, 0],
                    tint=[.25 + .7 * severity, .65 - .3 * severity, .95 - .7 * severity])
        result["items"].append(item)
        result["physical_reactions"]["members"].append({
            "item": name, "impulse": [round(math.cos(angle) * strength, 6),
                                       round(math.sin(angle) * strength, 6), 0],
            "phase_seconds": 0 if synchronized else round((row * .18 + column * .02) % 2.2, 6),
        })
    # Existing player locomotion provides camera-relative WASD; no NPC planning or battle loop.
    result["traversal"] = {key: copy.deepcopy(base["traversal"][key])
                           for key in ("walk_speed", "crouch_speed", "jump_speed", "gravity",
                                       "standing_height", "crouch_height", "turn_speed", "blend_seconds", "clips")}
    result["traversal"]["player"] = "subject-000"
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--count", type=int, default=200)
    parser.add_argument("--tick-hz", type=int, default=144)
    parser.add_argument("--synchronized", action="store_true", help="All actors receive impacts on the same tick")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    try:
        data = scene(args.count, args.tick_hz, args.synchronized)
    except ValueError as error:
        parser.error(str(error))
    output = args.output or ROOT / "assets/dungeon" / f"reactions-{args.count}.json"
    output.write_text(json.dumps(data, indent=2) + "\n")
    print(output)


if __name__ == "__main__":
    main()
