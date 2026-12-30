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
        cls.terrain = scene["terrain"]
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

    def test_every_resident_has_a_separate_seat_and_bed_at_home(self):
        homes = [p["home"] for p in self.people]
        counts = Counter(h["house"] for h in homes)
        self.assertEqual(len(counts), 10)
        self.assertEqual(set(counts.values()), {5})
        for key in ("bed", "seat"):
            slots = {tuple(h[key]) for h in homes}
            furniture = {tuple(item["position"]) for house in counts for k in range(5)
                         for item in [self.items[f"{house}-{key}-{k}"]]}
            self.assertEqual(len(slots), 50)
            self.assertEqual(slots, furniture)
        for home in homes:
            for key in ("bed", "seat"):
                self.assertIn(home[key], [self.items[f"{home['house']}-{key}-{k}"]["position"]
                                         for k in range(5)])

    def test_standing_places_clear_terrain_ridges(self):
        # Evaluate the scene after generation, including center-line ridges.
        t = self.terrain
        def height(x, y):
            u, v = x/t["spacing"], y/t["spacing"]
            base = int(v)*t["width"]+int(u)
            a, b, c, d = [t["heights"][base+i] for i in (0,1,t["width"]+1,t["width"])]
            u, v = u % 1, v % 1
            return a + u*(b-a) + v*(d-a) + min(u, v)*(a+c-b-d)
        sites = [a["goal"] for a in self.agents]
        sites += [f["service_spot"] for p in self.people for f in p.get("faiths",{}).values()]
        for x, y, z in sites:
            maximum = max(height(x+i*.05, y+j*.05) for i in range(-7,8) for j in range(-7,8))
            self.assertAlmostEqual(z, maximum, delta=1e-5, msg=(x,y,z))

    def test_level_interiors_and_walkable_slopes(self):
        t = self.terrain
        w, z = t["width"], t["heights"]
        step = t["spacing"]
        limit = self.items["hero"]["character_body"]["max_slope"]
        for j in range(t["depth"]-1):
            for i in range(w-1):
                k = j*w+i
                a,b,c,d = (z[k+n] for n in (0,1,w+1,w))
                slope = max(math.hypot(b-a,c-b), math.hypot(c-d,d-a))/step
                self.assertLessEqual(slope, limit, (i*step,j*step))
        for key,item in self.items.items():
            if not key.endswith("-fittings"):
                continue
            x,y,h = item["position"]
            dx,dy = (4,6) if item["asset"]=="cottage-fittings" else (12,10)
            for u in range(x-dx,x+dx+1,step):
                for v in range(y-dy,y+dy+1,step):
                    self.assertEqual(z[(v//step)*w+u//step], h, (key,u,v))

    def test_assembly_has_clear_distinct_places(self):
        temples = self.life["schedule"]["temples"]
        self.assertEqual({t["speaker"] for t in temples},
                         {p["name"] for p in self.people if p["job"] == "priestess"})
        self.assertEqual(len(temples), 2)
        places = []
        for person in self.people:
            if person["job"] == "priestess":
                continue
            self.assertEqual(set(person["faiths"]), {t["name"] for t in temples})
            for practice in person["faiths"].values():
                places.append(practice["service_spot"])
                self.assertTrue(0 <= practice["devotion"] <= 100)
        self.assertEqual(len(places), 96)
        self.assertGreaterEqual(min(math.dist(a[:2], b[:2])
                                    for i,a in enumerate(places) for b in places[:i]), 1.5)
        # The last navigation connector needs clearance both at the
        # authored anchor and at its nearest one-metre grid sample.
        for person in self.people:
            for key in ("seat", "behind", "aisle", "bed", "foot"):
                x,y,z = person["home"][key]
                places.extend([(x,y,z), (round(x),round(y),z)])
        for x,y,z in places + self.life["commons"]:
            for item in self.items.values():
                collider = item.get("collider")
                if not collider or collider["shape"]["type"] != "box":
                    continue
                a = math.radians(item.get("yaw_degrees", 0))
                c, s = math.cos(a), math.sin(a)
                dx, dy = x-item["position"][0], y-item["position"][1]
                ox, oy, oz = collider.get("offset", [0,0,0])
                w, h, height = collider["shape"]["half_extents"]
                bottom = item["position"][2] + oz - height
                if bottom >= z + 1.9 or bottom + 2*height <= z:
                    continue
                u, v = abs(c*dx+s*dy-ox)-w, abs(c*dy-s*dx-oy)-h
                self.assertGreater(max(u, v), .35, (item["name"], x, y))


if __name__ == "__main__":
    unittest.main()
