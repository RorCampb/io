#!/usr/bin/env python3
"""An idle battle member reacting to repeatable, locked ground-impact attacks."""
import argparse
import copy
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def scene(chance=0.7, reaction=0.22, seed=10):
    result = json.loads((ROOT / "assets/dungeon/entry.json").read_text())
    hero = copy.deepcopy(next(i for i in result["items"] if i["name"] == "hero"))
    hero.update(position=[50, 56, 0], tint=[.35, .6, 1.])
    npc = copy.deepcopy(hero)
    npc.update(name="dodger", position=[50, 50, 0], rotation_xyzw=[0, 0, 1, 0], tint=[.95, .56, .25])
    result["items"] = [dict(name="arena", asset="stone", position=[41, 42, -.4],
        scale=[18, 20, .4], tint=[.22, .27, .29], physics_body={"type": "static"},
        collider={"shape": {"type": "box", "half_extents": [9, 10, .2]}, "offset": [9, 10, .2]}), hero, npc]
    result["interiors"] = []
    result["portals"] = []
    result["simulation"] = {"tick_hz": 60}
    result["camera"].pop("rigs", None)
    result["camera"].update(target=[50, 50, 1.33], follow="dodger", zoom=4)
    traversal = result["traversal"]
    traversal.update(walk_speed=4.2, turn_speed=15)
    traversal["clips"]["walk"]["speed"] = 1.05
    traversal.update(navigation=dict(domain=dict(origin=[41, 42, 0], size=[18, 20], cell_size=.4),
        planning="background", expansions_per_tick=16,
        agents=[dict(item="dodger", goal=[50, 50, 0], can_crouch=True,
                     steering=dict(acceleration=18, braking=24, arrival_response=.1))]),
        observations=[dict(observer="dodger", target="hero", notice_attention=.15,
            vision=dict(range=20, fov_degrees=360, gain_per_second=5, decay_per_second=.6))],
        battle=dict(members=[dict(item="dodger", role="melee")],
            dodge=dict(chance=chance, reaction_seconds=reaction, cooldown_seconds=1.5,
                distance=1.8, action_seconds=.9, seed=seed),
            dodge_drill=dict(interval_seconds=4, windup_seconds=1, radius=.65)),
        debug_routes=True)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--chance", type=float, default=.7)
    parser.add_argument("--reaction", type=float, default=.22)
    parser.add_argument("--seed", type=int, default=10)
    args = parser.parse_args()
    if not 0 <= args.chance <= 1 or not 0 <= args.reaction <= 2 or not 0 <= args.seed < 2**64:
        parser.error("chance must be 0..1, reaction 0..2 seconds, seed a u64")
    path = ROOT / "assets/dungeon/dodge.json"
    path.write_text(json.dumps(scene(args.chance, args.reaction, args.seed), indent=2) + "\n")
    print(path)
