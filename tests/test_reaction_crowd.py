import importlib.util
import math
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("reaction_crowd", ROOT / "tools/build_reaction_crowd.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)


class ReactionCrowdTest(unittest.TestCase):
    def test_default_is_200_independent_members_at_144_ticks(self):
        scene = module.scene()
        members = scene["physical_reactions"]["members"]
        actors = [item for item in scene["items"] if item.get("appearance")]
        self.assertEqual(len(actors), 200)
        self.assertEqual(len(members), 200)
        self.assertEqual(scene["simulation"]["tick_hz"], 144)
        self.assertEqual({m["item"] for m in members}, {a["name"] for a in actors})
        self.assertEqual(len({tuple(a["position"]) for a in actors}), 200)
        self.assertNotIn("navigation", scene["traversal"])
        self.assertNotIn("battle", scene["traversal"])
        self.assertIsNone(scene["camera"].get("follow"))

    def test_strength_direction_and_timing_vary_in_readable_rows(self):
        members = module.scene()["physical_reactions"]["members"]
        strengths = [math.dist(m["impulse"], [0, 0, 0]) for m in members[:20]]
        self.assertAlmostEqual(strengths[0], .3)
        self.assertAlmostEqual(strengths[-1], 6.)
        self.assertEqual(strengths, sorted(strengths))
        self.assertEqual(len({tuple(m["impulse"]) for m in members}), 200)
        self.assertGreater(len({m["phase_seconds"] for m in members}), 50)
        self.assertTrue(all(0 <= m["phase_seconds"] < 3 for m in members))
        synchronized = module.scene(synchronized=True)
        self.assertEqual({m["phase_seconds"] for m in synchronized["physical_reactions"]["members"]}, {0})

    def test_input_limits(self):
        for count, hz in [(0, 144), (1025, 144), (200, 0), (200, 1001)]:
            with self.assertRaises(ValueError):
                module.scene(count, hz)


if __name__ == "__main__":
    unittest.main()
