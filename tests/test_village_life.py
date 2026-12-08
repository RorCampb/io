"""Structural checks for the generated five-block market scene."""
import json
import math
from collections import Counter
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]


class MarketTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        scene = json.loads((ROOT / "assets/dungeon/village-life.json").read_text())
        cls.items = {item["name"]: item for item in scene["items"]}
        cls.life = scene["traversal"]["village_life"]
        cls.people = cls.life["residents"]
        cls.agents = scene["traversal"]["navigation"]["agents"]

    def test_population_and_overlapping_social_circles(self):
        self.assertEqual(len({p["name"] for p in self.people}), 50)
        self.assertEqual({p["item"] for p in self.people}, {a["item"] for a in self.agents})
        population = Counter()
        circles = Counter()
        areas = self.life["schedule"]["areas"]
        for person in self.people:
            x, y, _ = self.items[person["item"]]["position"]
            population[x//64, y//64] += 1
            hangouts = set(person["hangouts"])
            self.assertTrue(hangouts < areas.keys())
            self.assertGreaterEqual(len(hangouts), 2)
            circles.update(hangouts)
        self.assertEqual(list(population.values()), [10]*5)
        self.assertEqual(circles.keys(), areas.keys())
        self.assertGreaterEqual(min(circles.values()), 2)
        self.assertLess(max(circles.values()), len(self.people)//2)
        self.assertEqual(sum(p["vendor"] for p in self.people), 6)

    def test_assembly_has_clear_distinct_places(self):
        places = [p["service_spot"] for p in self.people if p["job"] != "priestess"]
        self.assertEqual(len(places), 49)
        self.assertGreaterEqual(min(math.dist(a[:2], b[:2])
                                    for i,a in enumerate(places) for b in places[:i]), 1.5)
        for x,y,_ in places + self.life["commons"]:
            for item in self.items.values():
                collider = item.get("collider")
                if not collider or collider["shape"]["type"] != "box":
                    continue
                a = math.radians(item.get("yaw_degrees", 0))
                c, s = math.cos(a), math.sin(a)
                dx, dy = x-item["position"][0], y-item["position"][1]
                ox, oy, _ = collider.get("offset", [0,0,0])
                w, h, _ = collider["shape"]["half_extents"]
                u, v = abs(c*dx+s*dy-ox)-w, abs(c*dy-s*dx-oy)-h
                self.assertGreater(max(u, v), .35, (item["name"], x, y))


if __name__ == "__main__":
    unittest.main()
