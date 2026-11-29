#!/usr/bin/env python3
"""Build the playable village/combat exercise from existing engine content."""
import copy
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'assets/dungeon/battle-combat.json'
OUTPUT = ROOT / 'assets/dungeon/village-battle.json'


def build():
    scene = json.loads(SOURCE.read_text())
    template = next(item for item in scene['items'] if item['name'] == 'hero')
    scene['dimensions'] = [120, 120, 30]
    scene.pop('terrain', None)
    scene['interiors'] = []
    scene['portals'] = []
    scene['assets'] = [
        {'name': 'stone', 'builtin': 'box'},
        {'name': 'house', 'file': '../villages/house.gltf'},
        {'name': 'tree', 'file': '../villages/tree.gltf'},
    ]
    scene['items'] = []
    scene['camera']['target'] = [50, 34, 1.33]
    scene['camera']['render_distance'] = 120

    def box(name, position, size, color, solid=False):
        item = dict(name=name, asset='stone', position=position, scale=size, tint=color)
        if solid:
            half = [n / 2 for n in size]
            item.update(physics_body={'type': 'static'}, collider={
                'shape': {'type': 'box', 'half_extents': half}, 'offset': half})
        scene['items'].append(item)

    box('ground', [0, 0, -0.5], [100, 100, .5], [.28, .40, .23], True)
    # The roads are visual only, with the physical ground just below them.
    box('main-street', [7, 29, .01], [86, 10, .025], [.48, .43, .33])
    box('cross-street', [45, 7, .012], [10, 80, .025], [.48, .43, .33])
    box('square', [37, 38, .013], [26, 20, .025], [.53, .48, .37])
    for row, y in enumerate((70, 84)):
        for col, x in enumerate((13, 29, 45, 61, 77, 91)):
            scene['items'].append(dict(name=f'home-{row}-{col}', asset='house',
                position=[x, y, 0], physics_body={'type': 'static'}, collider={
                    'shape': {'type': 'box', 'half_extents': [3.5, 3, 2]},
                    'offset': [0, 0, 2]}))
    for i, (x, y) in enumerate(((7, 10), (21, 12), (79, 12), (93, 12),
                                  (7, 56), (93, 57), (11, 95), (87, 95))):
        scene['items'].append(dict(name=f'tree-{i}', asset='tree', position=[x, y, 0]))
    wood = [.38, .25, .16]
    plaster = [.69, .59, .42]
    # Door faces the main street. Roofs are omitted to keep combat visible.
    for label, x in [('west', 13), ('east', 69)]:
        y = 42
        box(f'{label}-tavern-floor', [x, y, .03], [18, 16, .04], [.40, .30, .20])
        for suffix, p, size in [
            ('back', [x, y+15.4, 0], [18, .6, 4]),
            ('left', [x, y, 0], [.6, 16, 4]),
            ('right', [x+17.4, y, 0], [.6, 16, 4]),
            ('front-left', [x, y, 0], [7, .6, 4]),
            ('front-right', [x+11, y, 0], [7, .6, 4]),
        ]:
            box(f'{label}-tavern-{suffix}', p, size, plaster, True)
        box(f'{label}-sign', [x+7.5, y-.25, 3.2], [3, .25, .55], [.72, .47, .18])
        box(f'{label}-bar', [x+2, y+12, 0], [6, 1, 1.15], wood, True)
        for j, (dx, dy) in enumerate(((3, 4), (12, 4), (8, 10))):
            box(f'{label}-table-{j}', [x+dx, y+dy, 0], [1.4, 1.4, .8], wood, True)
    hero = copy.deepcopy(template)
    hero.update(name='hero', position=[50, 34, 0])
    scene['items'].append(hero)
    traversal = scene['traversal']
    traversal['debug_routes'] = False
    traversal['navigation']['domain'] = {'origin': [1, 1, 0], 'size': [98, 98], 'cell_size': 1.0}
    traversal['navigation']['expansions_per_tick'] = 24
    traversal['navigation']['agents'] = []
    traversal['observations'] = []
    traversal['battle']['members'] = []
    villager_profile = copy.deepcopy(traversal['locomotion_profiles']['dungeon_guard'])
    villager_profile['walk_speed'] = 1.6
    villager_profile['clips']['walk']['speed'] = .65
    traversal['locomotion_profiles']['villager'] = villager_profile
    # Separate patrol loops avoid making every villager compete for one destination.
    for i in range(12):
        x = 12 + (i % 6) * 15
        y = (64, 38)[i // 6]
        actor = copy.deepcopy(template)
        actor.update(name=f'villager-{i+1:02d}', position=[x, y, 0],
                     tint=[[.70,.78,.95],[.83,.70,.48],[.63,.82,.63],[.80,.62,.72]][i % 4])
        scene['items'].append(actor)
        traversal['navigation']['agents'].append(dict(item=actor['name'], goal=[x+5,y,0],
            locomotion_profile='villager', can_crouch=True,
            on_arrival={'type':'patrol','points':[[x+5,y,0],[x+5,y-4,0],[x,y-4,0],[x,y,0]]}))
    for side, x in [('west', 13), ('east', 69)]:
        for j, (dx, dy) in enumerate(((5, 8), (10, 7), (13, 12))):
            name = f'{side}-raider-{j+1}'
            pos = [x+dx, 42+dy, 0]
            actor = copy.deepcopy(template)
            actor.update(name=name, position=pos, rotation_xyzw=[0,0,1,0], tint=[.92,.35,.23])
            scene['items'].append(actor)
            traversal['navigation']['agents'].append(dict(item=name, goal=pos,
                locomotion_profile='dungeon_guard', can_crouch=True))
            traversal['observations'].append(dict(observer=name, target='hero', notice_attention=.08,
                vision={'range': 20, 'fov_degrees': 240, 'gain_per_second': 1.6, 'decay_per_second': .6}))
            traversal['battle']['members'].append(dict(item=name, role='melee'))
    return scene


def main():
    scene = build()
    OUTPUT.write_text(json.dumps(scene, indent=2) + '\n')
    print(f'Wrote {OUTPUT.relative_to(ROOT)}: {len(scene["items"])} items, 12 villagers, 6 raiders')


if __name__ == '__main__':
    main()
