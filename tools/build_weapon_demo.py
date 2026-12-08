#!/usr/bin/env python3
"""Build a single-actor weapon lab using existing assets and plugin contracts."""
import base64
import copy
import json
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[1]


BLADE_LENGTH = 0.9


def sword_mesh(path):
    positions, normals, indices = [], [], []
    # glTF Y-up maps to engine Z-up. The mesh-local blade runs engine +Y.
    def box(lo, hi):
        faces = [(0, -1, (0, 4, 6, 2)), (0, 1, (1, 3, 7, 5)),
                 (1, -1, (0, 1, 5, 4)), (1, 1, (2, 6, 7, 3)),
                 (2, -1, (0, 2, 3, 1)), (2, 1, (4, 5, 7, 6))]
        corners = [[hi[a] if i & (1 << a) else lo[a] for a in range(3)] for i in range(8)]
        for axis, sign, face in faces:
            start = len(positions)
            for i in face:
                x, y, z = corners[i]
                positions.append((x, z, -y))
                n = [0, 0, 0]
                n[axis] = sign
                normals.append((n[0], n[2], -n[1]))
            indices.extend(start + i for i in (0, 1, 2, 0, 2, 3))
    box((-0.025, -0.13, -0.025), (0.025, 0.12, 0.025))
    box((-0.16, 0.10, -0.035), (0.16, 0.15, 0.035))
    box((-0.045, 0.15, -0.012), (0.045, BLADE_LENGTH, 0.012))
    p = struct.pack(f'<{len(positions)*3}f', *(v for xyz in positions for v in xyz))
    n = struct.pack(f'<{len(normals)*3}f', *(v for xyz in normals for v in xyz))
    i = struct.pack(f'<{len(indices)}H', *indices)
    data = p + n + i
    gltf = {
        'asset': {'version': '2.0'}, 'scene': 0, 'scenes': [{'nodes': [0]}],
        'nodes': [{'mesh': 0}], 'meshes': [{'primitives': [{'attributes': {'POSITION': 0, 'NORMAL': 1}, 'indices': 2}]}],
        'buffers': [{'uri': 'data:application/octet-stream;base64,' + base64.b64encode(data).decode(), 'byteLength': len(data)}],
        'bufferViews': [{'buffer': 0, 'byteOffset': 0, 'byteLength': len(p)},
                        {'buffer': 0, 'byteOffset': len(p), 'byteLength': len(n)},
                        {'buffer': 0, 'byteOffset': len(p)+len(n), 'byteLength': len(i)}],
        'accessors': [{'bufferView': 0, 'componentType': 5126, 'count': len(positions), 'type': 'VEC3',
                       'min': [min(v[a] for v in positions) for a in range(3)],
                       'max': [max(v[a] for v in positions) for a in range(3)]},
                      {'bufferView': 1, 'componentType': 5126, 'count': len(normals), 'type': 'VEC3'},
                      {'bufferView': 2, 'componentType': 5123, 'count': len(indices), 'type': 'SCALAR'}],
    }
    path.write_text(json.dumps(gltf) + '\n')


def sword_asset():
    tip = dict(translation=[0, BLADE_LENGTH, 0], rotation_xyzw=[0, 0, 0, 1])
    return dict(name='sword-mesh', file='sword.gltf', rig=dict(sockets=dict(blade_tip=tip)))


def sword_combat(swing_speed=1.0):
    """Right-hand blade and the imported two-handed guard and slash clips."""
    return dict(weapon=dict(item='sword', animated=True,
                            swing_speed=swing_speed, max_speed=22, max_acceleration=320,
                            stiffness=1000, damping=45))


def main():
    source = json.loads((ROOT / 'assets/dungeon/battle-combat.json').read_text())
    hero = copy.deepcopy(next(i for i in source['items'] if i['name'] == 'hero'))
    hero['position'] = [10, 10, 0]
    traversal = {k: copy.deepcopy(source['traversal'][k]) for k in (
        'player', 'walk_speed', 'crouch_speed', 'jump_speed', 'gravity',
        'standing_height', 'crouch_height', 'turn_speed', 'blend_seconds', 'clips')}
    traversal['walk_speed'] = 2.5
    # Slow down the lab for inspecting the blade path.
    traversal['combat'] = sword_combat(swing_speed=0.3)
    camera = copy.deepcopy(source['camera'])
    camera['target'] = [10, 10, 1.33]
    camera['zoom'] = 6
    scene = {'version': 1, 'origin': [0, 0, 0], 'dimensions': [20, 20, 12], 'simulation': {'tick_hz': 60},
             'camera': camera, 'packages': [{'namespace': 'mixamo', 'file': '../weapon-animations/package.json'}],
             'assets': [{'name': 'stone', 'builtin': 'box'}, sword_asset()],
             'items': [{'name': 'floor', 'asset': 'stone', 'position': [0, 0, -0.2], 'scale': [20, 20, 0.2],
                        'tint': [0.22, 0.28, 0.31], 'physics_body': {'type': 'static'},
                        'collider': {'shape': {'type': 'box', 'half_extents': [10, 10, 0.1]}, 'offset': [10, 10, 0.1]}},
                       *[{'name': 'strike-post' if i == 0 else f'strike-post-{i}', 'asset': 'stone',
                          'position': [10.55, 9.8, i * 0.4], 'scale': [0.3, 0.3, 0.4],
                          'tint': [0.75, 0.38, 0.18], 'physics_body': {'type': 'dynamic', 'mass': 2},
                          'collider': {'shape': {'type': 'box', 'half_extents': [0.15, 0.15, 0.2]},
                                       'offset': [0.15, 0.15, 0.2]}} for i in range(5)],
                       hero, {'name': 'sword', 'asset': 'sword-mesh', 'position': [10, 10, 1.2], 'tint': [0.85, 0.88, 0.95]}],
             'traversal': traversal}
    directory = ROOT / 'assets/dungeon'
    sword_mesh(directory / 'sword.gltf')
    (directory / 'weapon-lab.json').write_text(json.dumps(scene, indent=2) + '\n')
    print('assets/dungeon/weapon-lab.json')


if __name__ == '__main__':
    main()
