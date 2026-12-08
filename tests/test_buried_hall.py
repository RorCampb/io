"""Geometry checks for the generated Buried Hall scene."""
import itertools
import json
import math
from pathlib import Path
import unittest

SCENE = Path(__file__).resolve().parents[1] / "assets/dungeon/buried-hall.json"


class BuriedHallGeometryTests(unittest.TestCase):
    def test_underground_slab_tops_do_not_compete_for_depth(self):
        # Undo the map yaw. Both the builtin cube and the deck start at a
        # corner, so adjacent modules may share an edge but not a top face.
        tops = {}
        for item in json.loads(SCENE.read_text())["items"]:
            if item.get("asset") not in ("solid", "deck") or item.get("yaw_degrees") != -45:
                continue
            x, y, z = item["position"]
            w, d, h = item["scale"]
            if z + h >= 0:
                continue
            u, v = (x-y)/math.sqrt(2), (x+y)/math.sqrt(2)
            tops[item["name"]] = (u, u+w, v, v+d, z+h)

        self.assertEqual(sum("-sill-" in name for name in tops), 12)
        tolerance = 1e-5  # Allow rounding in the exported transforms.
        overlaps = []
        for (a, left), (b, right) in itertools.combinations(tops.items(), 2):
            if abs(left[4] - right[4]) > tolerance:
                continue
            width = min(left[1], right[1]) - max(left[0], right[0])
            depth = min(left[3], right[3]) - max(left[2], right[2])
            if min(width, depth) > tolerance:
                overlaps.append(f"{a} and {b} share {width:g} x {depth:g} m")
        self.assertFalse(overlaps, "Coplanar slab tops:\n" + "\n".join(overlaps))
