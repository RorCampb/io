import json
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
from benchmark_walkthrough import SCENE, prepare_scene


class WalkthroughInputTests(unittest.TestCase):
    def test_hero_is_driven_by_navigator_and_camera_keeps_following(self):
        original = json.loads(SCENE.read_text())
        scene, actor_id, route = prepare_scene(SCENE)
        hero = original['traversal']['player']
        agents = scene['traversal']['navigation']['agents']
        self.assertEqual(scene['items'][actor_id-1]['name'], hero)
        self.assertEqual(scene['camera']['follow'], hero)
        self.assertNotEqual(scene['traversal']['player'], hero)
        self.assertEqual(len(agents), len(original['traversal']['navigation']['agents']))
        driven = [a for a in agents if a['item'] == hero]
        self.assertEqual(len(driven), 1)
        self.assertEqual(driven[0]['goal'], route[0])
        self.assertEqual(driven[0]['on_arrival']['type'], 'patrol')
        self.assertTrue(all(Path(a['file']).is_absolute() for a in scene['assets'] if a.get('file')))

    def test_rejects_invalid_route(self):
        with self.assertRaises(ValueError):
            prepare_scene(SCENE, [[0, 0, 0]])
        with self.assertRaises(ValueError):
            prepare_scene(SCENE, [[0, 0, 0], [0, float('nan'), 0]])


if __name__ == '__main__':
    unittest.main()
