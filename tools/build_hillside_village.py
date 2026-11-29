#!/usr/bin/env python3
"""Build a compact, walkable MegaKit village with independent navigators."""
import argparse
import base64
import copy
import json
import math
from pathlib import Path
import shutil
import struct

from build_district import Mesh

ROOT = Path(__file__).resolve().parents[1]
KIT = ROOT / 'assets/medieval-kit'
SCENE = ROOT / 'assets/dungeon/hillside-village.json'
PACK = Path.home() / 'Downloads/Medieval Village MegaKit[Standard]'
EXTRA = ('Door_1_Flat', 'WindowShutters_Wide_Flat_Open', 'Balcony_Cross_Straight')
WIDTH = 193
DEPTH = 129
DISTRICTS = ((0, 0), (64, 0), (128, 0), (0, 64), (64, 64))


def convert_extras(pack):
    source = pack / 'glTF'
    KIT.mkdir(parents=True, exist_ok=True)
    for name in EXTRA:
        doc = json.loads((source / (name + '.gltf')).read_text())
        for material in doc.get('materials', []):
            if material.get('alphaMode') == 'BLEND':
                material['alphaMode'] = 'OPAQUE'
        for resource in doc.get('buffers', []) + doc.get('images', []):
            filename = resource['uri']
            if Path(filename).name != filename:
                raise ValueError(f'Unexpected asset resource path: {filename}')
            target = KIT / filename
            if not target.exists():
                shutil.copyfile(source / filename, target)
        (KIT / (name + '.gltf')).write_text(json.dumps(doc, separators=(',', ':')) + '\n')


def terrain_height(x, y):
    # Broad uphill slope with small, smoothly changing side-to-side contours.
    return 0.8 + 0.085 * y + 0.35 * math.sin(x / 10) * math.sin(y / 12)


def sampled_height(x, y):
    # Exactly match HeightField's diagonal and interpolation, including at edges.
    i = min(max(math.floor(x), 0), WIDTH - 2)
    j = min(max(math.floor(y), 0), DEPTH - 2)
    u, v = x - i, y - j
    a, b = round(terrain_height(i, j), 6), round(terrain_height(i + 1, j), 6)
    c, d = round(terrain_height(i + 1, j + 1), 6), round(terrain_height(i, j + 1), 6)
    return a + u * (b - a) + v * (c - b) if u >= v else a + v * (d - a) + u * (c - d)


def save_road(mesh, path):
    """Use MegaKit's repeatable brick material on a terrain-conforming mesh."""
    mesh.save(path)
    doc = json.loads(path.read_text())
    data = base64.b64decode(doc['buffers'][0]['uri'].split(',', 1)[1])
    uv = b''.join(struct.pack('<2f', p[0] / 2, -p[2] / 2) for p in mesh.positions)
    doc['bufferViews'].append(dict(buffer=0, byteOffset=len(data), byteLength=len(uv)))
    doc['accessors'].append(dict(bufferView=2, componentType=5126, count=len(mesh.positions), type='VEC2'))
    doc['buffers'][0]['byteLength'] += len(uv)
    doc['buffers'][0]['uri'] = 'data:application/octet-stream;base64,' + base64.b64encode(data + uv).decode()
    doc['images'] = [{'uri': '../medieval-kit/T_UnevenBrick_BaseColor.png'},
                     {'uri': '../medieval-kit/T_UnevenBrick_Normal.png'},
                     {'uri': '../medieval-kit/T_UnevenBrick_Roughness.png'}]
    doc['textures'] = [{'source': i} for i in range(3)]
    doc['materials'] = [{'pbrMetallicRoughness': {'baseColorTexture': {'index': 0},
                            'metallicFactor': 0, 'roughnessFactor': 1,
                            'metallicRoughnessTexture': {'index': 2}},
                         'normalTexture': {'index': 1}}]
    doc['meshes'][0]['primitives'][0]['attributes']['TEXCOORD_0'] = 2
    doc['meshes'][0]['primitives'][0]['material'] = 0
    path.write_text(json.dumps(doc, separators=(',', ':')) + '\n')


def main(pack):
    convert_extras(pack)
    base = json.loads((ROOT / 'assets/dungeon/medieval-village.json').read_text())
    hero = copy.deepcopy(next(i for i in base['items'] if i['name'] == 'hero'))
    scene = {k: copy.deepcopy(base[k]) for k in ('version', 'origin', 'simulation', 'packages', 'traversal')}
    scene['simulation']['tick_hz'] = 144
    scene.update(dimensions=[WIDTH-1, DEPTH-1, 24], interiors=[], portals=[])
    scene['camera'] = copy.deepcopy(base['camera'])
    scene['camera'].update(target=[95, 29, sampled_height(95, 29) + 1.33], zoom=1.7, render_distance=80)
    scene['terrain'] = dict(origin=[0, 0], spacing=1, width=WIDTH, depth=DEPTH,
                            heights=[round(terrain_height(x, y), 6) for y in range(DEPTH) for x in range(WIDTH)])
    scene['assets'] = [dict(name='terrain', file='hillside-village-ground.gltf'),
                       dict(name='road', file='hillside-village-road.gltf'),
                       dict(name='house', file='../medieval-kit/village-house.gltf'),
                       dict(name='tree', file='../villages/tree.gltf'),
                       dict(name='stall-red', file='../district/props/stall_red.gltf'),
                       dict(name='stall-gold', file='../district/props/stall_gold.gltf'),
                       dict(name='bench', file='../district/props/bench.gltf'),
                       dict(name='barrel', file='../district/props/barrel.gltf')]
    for name in ('Prop_Wagon', 'Prop_Crate', 'Prop_Chimney', 'Prop_WoodenFence_Single', *EXTRA):
        scene['assets'].append(dict(name=name, file=f'../medieval-kit/{name}.gltf'))
    scene['items'] = []

    grass, road = Mesh(), Mesh()
    for y in range(DEPTH - 1):
        for x in range(WIDTH - 1):
            # Each neighborhood has a square and streets joining its neighbors.
            paved = any((25 <= x-ox < 38 and 5 <= y-oy < 58) or
                        (10 <= x-ox < 54 and 27 <= y-oy < 37)
                        for ox,oy in DISTRICTS)
            paved |= (54 <= x < 74 or 118 <= x < 138) and 30 <= y < 34
            paved |= 54 <= x < 74 and 94 <= y < 98
            paved |= (29 <= x < 33 or 93 <= x < 97) and 58 <= y < 69
            points = [(px, py, terrain_height(px, py) + (.012 if paved else 0))
                      for px, py in ((x,y), (x+1,y), (x+1,y+1), (x,y+1))]
            shade = .018 * math.sin(x / 4) * math.cos(y / 5)
            color = (1., 1., 1.) if paved else (.25 + shade, .40 + shade, .20 + shade)
            target = road if paved else grass
            target.triangle(points[0], points[1], points[2], color)
            target.triangle(points[0], points[2], points[3], color)
    grass.save(ROOT / 'assets/dungeon/hillside-village-ground.gltf')
    save_road(road, ROOT / 'assets/dungeon/hillside-village-road.gltf')
    scene['items'] += [dict(name='terrain', asset='terrain', position=[0,0,0]),
                       dict(name='paving', asset='road', position=[0,0,0])]

    def prop(name, asset, x, y, yaw=0, z=None, scale=None, solid=None):
        item = dict(name=name, asset=asset, position=[x, y, sampled_height(x, y) if z is None else z])
        if yaw: item['yaw_degrees'] = yaw
        if scale: item['scale'] = [scale] * 3
        if solid:
            item['physics_body'] = {'type': 'static'}
            item['collider'] = {'shape': {'type': 'box', 'half_extents': solid}, 'offset': [0,0,solid[2]]}
        scene['items'].append(item)

    homes = [(11,14,90),(11,27,90),(11,40,90),(52,14,270),(52,27,270),(52,40,270),
             (20,53,0),(32,53,0),(44,53,0)]
    for i, (x,y,yaw) in enumerate(homes):
        z = sampled_height(x, y)
        prop(f'house-{i+1}', 'house', x,y,yaw,z=z,solid=[3.5,3,2])
        prop(f'chimney-{i+1}', 'Prop_Chimney', x+2,y+1,z=z+5.4)
        def facade(dx, dy):
            angle = math.radians(yaw)
            return x + dx * math.cos(angle) - dy * math.sin(angle), y + dx * math.sin(angle) + dy * math.cos(angle)
        for j,dx in enumerate((-3,1)):
            sx,sy=facade(dx,-3)
            prop(f'shutters-{i+1}-{j}', 'WindowShutters_Wide_Flat_Open',sx,sy,yaw=yaw,z=z)
        doorx,doory=facade(-1.5,-3)
        prop(f'door-{i+1}', 'Door_1_Flat',doorx,doory,yaw=yaw,z=z)

    for i,(x,y) in enumerate(((21,29),(42,35),(20,43),(43,19))):
        prop(f'market-stall-{i+1}', 'stall-red' if i%2 == 0 else 'stall-gold', x,y,
             yaw=(i%2)*180,solid=[1.5,.8,1.35])
        prop(f'stall-crate-{i+1}', 'Prop_Crate', x+1.9,y+.8,scale=.65)
        prop(f'stall-barrel-{i+1}', 'barrel', x-1.9,y+.6)
    prop('market-wagon', 'Prop_Wagon', 43, 25, yaw=90, solid=[1.9,1,1])
    for i,(x,y) in enumerate(((17,20),(46,20),(17,37),(46,42),(23,46),(40,11))):
        prop(f'bench-{i+1}', 'bench', x,y,yaw=90 if i%2 else 0)
    for i,(x,y) in enumerate(((5,7),(6,49),(58,8),(58,50),(7,57),(56,58),(18,60),(45,60),
                               (17,17),(46,14),(17,45),(47,48))):
        prop(f'tree-{i+1}', 'tree',x,y,scale=.7 + .08*(i%4))
    for i,x in enumerate(range(5, 19, 2)):
        prop(f'north-fence-{i}', 'Prop_WoodenFence_Single',x,59)
    for i,(x,y) in enumerate(((18,13),(46,46),(18,50),(48,9),(23,24),(39,40))):
        prop(f'yard-crate-{i}', 'Prop_Crate',x,y,scale=.65)

    def feet(x,y):
        # Match HeightField's footprint maximum, including clipped diagonals.
        lo_x, hi_x, lo_y, hi_y = x-.35, x+.35, y-.35, y+.35
        samples = []
        for ix in range(math.floor(lo_x), math.floor(hi_x)+1):
            for iy in range(math.floor(lo_y), math.floor(hi_y)+1):
                a,b=max(lo_x,ix),min(hi_x,ix+1)
                c,d=max(lo_y,iy),min(hi_y,iy+1)
                candidates = ((a,c),(a,d),(b,c),(b,d),(a,iy+a-ix),(b,iy+b-ix),
                              (ix+c-iy,c),(ix+d-iy,d))
                samples.extend(sampled_height(px,py) for px,py in candidates
                               if a <= px <= b and c <= py <= d)
        return max(samples)

    hero['position'] = [95, 29, feet(95,29)]
    scene['items'].append(hero)
    traversal = scene['traversal']
    traversal.pop('battle', None)
    traversal['observations'] = []
    traversal['debug_routes'] = False
    nav = traversal['navigation']
    nav.update(domain=dict(origin=[2,2,0], size=[WIDTH-4,DEPTH-4], cell_size=1.0),
               planning='background', expansions_per_tick=64, agents=[])
    # Staggered loops keep pedestrian flows moving without claiming crowd avoidance.
    # Each actor receives its own offset sequence of destinations; the navigator
    # computes each leg over the heightfield and around the physical stalls.
    rings = [
        [(36,29),(35,32),(34,33),(31,34),(28,33),(27,32),
         (26,29),(27,26),(28,25),(31,24),(34,25),(35,26)],
        [(41,29),(39,34),(36,38),(31,39),(26,38),(22,34),
         (20,31),(22,24),(26,20),(31,19),(36,20),(40,24)],
        [(47,29),(45,37),(39,43),(31,45),(23,43),(17,37),
         (15,29),(17,21),(23,15),(31,13),(39,15),(45,21)],
    ]
    palette = [[.65,.72,.78],[.72,.59,.43],[.54,.69,.53],[.74,.57,.58],
               [.62,.60,.75],[.76,.68,.48],[.53,.67,.68],[.70,.64,.58]]
    for i in range(18):
        ring, start = rings[i // 6], (i % 6) * 2
        offset = (-.42,-.25,-.08,.08,.25,.42)[i % 6]
        def individual(point):
            dx,dy = point[0]-31, point[1]-29
            length = math.hypot(dx,dy)
            return (round(point[0]+offset*dx/length,3), round(point[1]+offset*dy/length,3))
        ring = [individual(point) for point in ring]
        x,y = ring[start]
        name = f'villager-{i+1:02d}'
        actor = copy.deepcopy(hero)
        actor.update(name=name, position=[x,y,feet(x,y)], tint=palette[i%len(palette)])
        scene['items'].append(actor)
        points = [[gx,gy,feet(gx,gy)] for gx,gy in
                  (ring[(start+j)%len(ring)] for j in range(2,len(ring)+2))]
        gx,gy=ring[(start+1)%len(ring)]
        goal = [gx,gy,feet(gx,gy)]
        nav['agents'].append(dict(item=name, goal=goal, locomotion_profile='villager',
                                  can_crouch=True, on_arrival=dict(type='patrol', points=points)))
    # Reuse the same shared meshes and populate four additional neighborhoods.
    # Recompute feet heights against the larger physical terrain for every route.
    items = list(scene['items'])
    agents = copy.deepcopy(nav['agents'])
    for district, (ox, oy) in enumerate(DISTRICTS[1:], start=2):
        for original in items:
            if original['name'] in ('terrain', 'paving', 'hero'):
                continue
            item = copy.deepcopy(original)
            item['name'] = f'district-{district}-' + item['name']
            x, y, z = item['position']
            nx, ny = x+ox, y+oy
            item['position'] = [nx, ny, feet(nx,ny) if 'character_body' in item else
                                z-sampled_height(x,y)+sampled_height(nx,ny)]
            scene['items'].append(item)
        for original in agents:
            agent = copy.deepcopy(original)
            agent['item'] = f'district-{district}-' + agent['item']
            for point in [agent['goal'], *agent['on_arrival']['points']]:
                point[0] += ox
                point[1] += oy
                point[2] = feet(point[0],point[1])
            nav['agents'].append(agent)
    SCENE.write_text(json.dumps(scene, indent=2) + '\n')
    print(f'Wrote {SCENE.relative_to(ROOT)}: {len(scene["items"])} items, {len(nav["agents"])} navigators')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--pack', type=Path, default=PACK)
    main(parser.parse_args().pack)
