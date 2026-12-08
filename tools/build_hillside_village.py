#!/usr/bin/env python3
"""Build a compact, walkable MegaKit village with independent navigators."""
import argparse
import base64
import copy
import hashlib
import json
import math
from pathlib import Path
import random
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
WORLD_WIDTH = 576
WORLD_DEPTH = 512
OFFSET_X = 192
OFFSET_Y = 192
TERRAIN_SPACING = 2
GRASS_SOURCE = ROOT / 'assets/villages/breeze_grass.glb'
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


def grass_patch(source, destination, seed, single=False, side=4, spacing=1., height_for_full_flex=1.):
    """Combine the supplied bind-pose grass into one reusable wind-ready mesh."""
    raw = source.read_bytes()
    size = struct.unpack_from('<I', raw, 12)[0]
    doc = json.loads(raw[20:20+size])
    offset = 20 + size
    binary_size, kind = struct.unpack_from('<I4s', raw, offset)
    if kind != b'BIN\0':
        raise ValueError('grass GLB must contain an embedded binary chunk')
    binary = raw[offset+8:offset+8+binary_size]
    def accessor(index):
        a = doc['accessors'][index]
        view = doc['bufferViews'][a['bufferView']]
        count = {'SCALAR':1, 'VEC3':3}[a['type']]
        form = {5123:'H', 5125:'I', 5126:'f'}[a['componentType']]
        fmt = '<' + count*form
        stride = view.get('byteStride', struct.calcsize(fmt))
        start = view.get('byteOffset',0) + a.get('byteOffset',0)
        return [struct.unpack_from(fmt, binary, start+i*stride) for i in range(a['count'])]
    pieces = []
    for primitive in doc['meshes'][0]['primitives']:
        positions = accessor(primitive['attributes']['POSITION'])
        normals = accessor(primitive['attributes']['NORMAL'])
        indices = [i[0] for i in accessor(primitive['indices'])]
        color = doc['materials'][primitive['material']]['pbrMetallicRoughness'].get('baseColorFactor', [1,1,1,1])
        pieces.append((positions,normals,indices,color))
    mesh, normals, roots = Mesh(), [], []
    rng = random.Random(seed)
    cells = [(0.,0.)] if single else [((x+.5-side/2)*spacing, (y+.5-side/2)*spacing) for y in range(side) for x in range(side)]
    for x,y in cells:
        if not single:
            x += rng.uniform(-.3,.3)*spacing;y += rng.uniform(-.3,.3)*spacing
        angle = rng.uniform(0,math.tau);cs,sn = math.cos(angle),math.sin(angle)
        scale = rng.uniform(.8,1.2)
        width = scale * (1.0 if single else 1.45)
        for positions, source_normals, indices, color in pieces:
            for index in indices:
                px,py,pz = positions[index]
                nx,ny,nz = source_normals[index]
                # glTF Y-up -> local engine Z-up; preserve the original normals.
                ex = x+(cs*px+sn*pz)*width
                ey = y+(sn*px-cs*pz)*width
                ez = py*scale + .085*y
                mesh.positions.append((ex,ez,-ey))
                mesh.colors.append((color[0],color[1],color[2],min(1.,max(0.,py/height_for_full_flex))))
                normals.append(((cs*nx+sn*nz)/width,ny/scale,(-sn*nx+cs*nz)/width))
                roots.append((x,y))
    mesh.save(destination, normals=normals)
    output = json.loads(destination.read_text())
    payload = base64.b64decode(output['buffers'][0]['uri'].split(',',1)[1])
    uv = b''.join(struct.pack('<2f', *root) for root in roots)
    output['bufferViews'].append(dict(buffer=0, byteOffset=len(payload), byteLength=len(uv)))
    output['accessors'].append(dict(bufferView=3, componentType=5126, count=len(roots), type='VEC2'))
    output['meshes'][0]['primitives'][0]['attributes']['TEXCOORD_0'] = 3
    output['buffers'][0]['byteLength'] += len(uv)
    output['buffers'][0]['uri'] = 'data:application/octet-stream;base64,' + base64.b64encode(payload+uv).decode()
    destination.write_text(json.dumps(output,separators=(',',':'))+'\n')


def terrain_height(x, y):
    # Preserve the village slope and blend it into broad, gently rolling outskirts.
    distance = math.hypot(max(0, -x, x-(WIDTH-1)), max(0, -y, y-(DEPTH-1)))
    outer = min(1, distance / 48)
    return (2.5 + 0.085 * max(0, min(y, DEPTH-1))
            + 0.9 * math.sin(x / 15) * math.sin(y / 19)
            + 0.7 * math.sin(x / 32) * math.cos(y / 23)
            + outer * (1.1 + 0.8 * math.sin(x / 34) * math.sin(y / 40)))


def sampled_height(x, y):
    # Exactly match HeightField's diagonal and interpolation, including at edges.
    gx, gy = (x + OFFSET_X) / TERRAIN_SPACING, (y + OFFSET_Y) / TERRAIN_SPACING
    i = min(max(math.floor(gx), 0), WORLD_WIDTH // TERRAIN_SPACING - 1)
    j = min(max(math.floor(gy), 0), WORLD_DEPTH // TERRAIN_SPACING - 1)
    u, v = gx - i, gy - j
    sx, sy = i * TERRAIN_SPACING - OFFSET_X, j * TERRAIN_SPACING - OFFSET_Y
    a, b = round(terrain_height(sx, sy), 6), round(terrain_height(sx + TERRAIN_SPACING, sy), 6)
    c, d = round(terrain_height(sx + TERRAIN_SPACING, sy + TERRAIN_SPACING), 6), round(terrain_height(sx, sy + TERRAIN_SPACING), 6)
    return a + u * (b - a) + v * (c - b) if u >= v else a + v * (d - a) + u * (c - d)


def paved(x, y, margin=0):
    def rect(x0, x1, y0, y1):
        return x0-margin <= x < x1+margin and y0-margin <= y < y1+margin
    return (any(rect(25+ox,38+ox,5+oy,58+oy) or rect(10+ox,54+ox,27+oy,37+oy)
                for ox,oy in DISTRICTS)
            or rect(54,74,30,34) or rect(118,138,30,34) or rect(54,74,94,98)
            or rect(29,33,58,69) or rect(93,97,58,69))


def write_scene(path, scene):
    """Keep the large generated heightfield and instance list reviewable."""
    with path.open('w') as output:
        output.write('{\n')
        for field_index, (name, value) in enumerate(scene.items()):
            if field_index:
                output.write(',\n')
            output.write('  '+json.dumps(name)+': ')
            if name == 'items':
                output.write('[\n')
                for i, item in enumerate(value):
                    output.write('    '+json.dumps(item,separators=(',',':'))+(',' if i+1<len(value) else '')+'\n')
                output.write('  ]')
            elif name == 'terrain':
                output.write('{\n')
                for key in ('origin','spacing','width','depth'):
                    output.write('    '+json.dumps(key)+': '+json.dumps(value[key])+',\n')
                output.write('    "heights": [\n')
                width = value['width']
                for y in range(value['depth']):
                    row = value['heights'][y*width:(y+1)*width]
                    output.write('      '+','.join(map(str,row))+(',' if y+1<value['depth'] else '')+'\n')
                output.write('    ]\n  }')
            else:
                output.write(json.dumps(value,indent=2).replace('\n','\n  '))
        output.write('\n}\n')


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


def main(pack, grass_source):
    convert_extras(pack)
    grass_asset = GRASS_SOURCE
    if not grass_source.exists() and grass_asset.exists():
        grass_source = grass_asset
    if grass_source.resolve() != grass_asset.resolve():
        shutil.copyfile(grass_source, grass_asset)
    for variant in range(3):
        grass_patch(grass_asset, ROOT / f'assets/villages/breeze-grass-patch-{variant}.gltf', 9200+variant)
    grass_patch(grass_asset, ROOT / 'assets/villages/breeze-grass-single.gltf', 9204, single=True)
    grass_patch(grass_asset, ROOT / 'assets/villages/breeze-grass-cluster.gltf', 9206, side=3, spacing=2/3)
    grass_patch(grass_asset, ROOT / 'assets/villages/breeze-grass-horizon.gltf', 9205, side=8)
    short_source=ROOT / 'assets/villages/short_field_grass.glb'
    grass_patch(short_source, ROOT / 'assets/villages/short-field-grass-patch.gltf', 731, height_for_full_flex=.4)
    grass_patch(short_source, ROOT / 'assets/villages/short-field-grass-horizon.gltf', 732, side=8, height_for_full_flex=.4)
    vegetation_sources = ['breeze-grass-patch-0', 'breeze-grass-patch-1', 'breeze-grass-patch-2',
                          'breeze-grass-single', 'breeze-grass-cluster', 'breeze-grass-horizon',
                          'short-field-grass-patch', 'short-field-grass-horizon']
    low_meshes = {
        'breeze-grass-low-patch': (grass_asset, 2, 2., 1.),
        'breeze-grass-low-cluster': (grass_asset, 2, 1., 1.),
        'breeze-grass-low-horizon': (grass_asset, 4, 2., 1.),
        'short-field-grass-low-patch': (short_source, 2, 2., .4),
        'short-field-grass-low-horizon': (short_source, 4, 2., .4),
    }
    for number,(name,(source,side,spacing,flex)) in enumerate(low_meshes.items()):
        grass_patch(source, ROOT / f'assets/villages/{name}.gltf', 9350+number,
                    side=side, spacing=spacing, height_for_full_flex=flex)
    low_for = {**{f'breeze-grass-patch-{i}':'breeze-grass-low-patch' for i in range(3)},
        'breeze-grass-cluster':'breeze-grass-low-cluster', 'breeze-grass-horizon':'breeze-grass-low-horizon',
        'short-field-grass-patch':'short-field-grass-low-patch', 'short-field-grass-horizon':'short-field-grass-low-horizon'}
    base = json.loads((ROOT / 'assets/dungeon/medieval-village.json').read_text())
    hero = copy.deepcopy(next(i for i in base['items'] if i['name'] == 'hero'))
    scene = {k: copy.deepcopy(base[k]) for k in ('version', 'origin', 'simulation', 'packages', 'traversal')}
    scene['simulation']['tick_hz'] = 144
    scene.update(dimensions=[WORLD_WIDTH, WORLD_DEPTH, 32], interiors=[], portals=[])
    scene['camera'] = copy.deepcopy(base['camera'])
    scene['camera'].update(target=[95, 29, sampled_height(95, 29) + 1.33], zoom=1.7, render_distance=320)
    scene['terrain'] = dict(origin=[0, 0], spacing=TERRAIN_SPACING,
                            width=WORLD_WIDTH//TERRAIN_SPACING+1, depth=WORLD_DEPTH//TERRAIN_SPACING+1,
                            heights=[round(terrain_height(x-OFFSET_X, y-OFFSET_Y), 6)
                                     for y in range(0, WORLD_DEPTH+1, TERRAIN_SPACING)
                                     for x in range(0, WORLD_WIDTH+1, TERRAIN_SPACING)])
    scene['assets'] = [dict(name='terrain', file='hillside-village-ground.gltf'),
                       dict(name='road', file='hillside-village-road.gltf'),
                       *[dict(name=name, file=f'../medieval-kit/{name}.gltf')
                         for name in ('house-plaster', 'house-stone', 'house-cottage')],
                       dict(name='tree', file='../villages/tree.gltf'),
                       dict(name='stall-red', file='../district/props/stall_red.gltf'),
                       dict(name='stall-gold', file='../district/props/stall_gold.gltf'),
                       dict(name='bench', file='../district/props/bench.gltf'),
                       dict(name='barrel', file='../district/props/barrel.gltf')]
    for variant in range(3):
        scene['assets'].append(dict(name=f'breeze-grass-patch-{variant}', file=f'../villages/breeze-grass-patch-{variant}.gltf', vegetation=True, casts_shadows=False))
    scene['assets'].append(dict(name='breeze-grass-single', file='../villages/breeze-grass-single.gltf', vegetation=True, casts_shadows=False))
    scene['assets'].append(dict(name='breeze-grass-cluster', file='../villages/breeze-grass-cluster.gltf', vegetation=True, casts_shadows=False))
    scene['assets'].append(dict(name='breeze-grass-horizon', file='../villages/breeze-grass-horizon.gltf', vegetation=True, casts_shadows=False))
    for name in ('short-field-grass-patch','short-field-grass-horizon'):
        scene['assets'].append(dict(name=name, file=f'../villages/{name}.gltf', vegetation=True, casts_shadows=False))
    scene['assets'].append(dict(name='horizon-ground', file='hillside-village-horizon.gltf'))
    for name in low_meshes:
        scene['assets'].append(dict(name=name,file=f'../villages/{name}.gltf',vegetation=True,casts_shadows=False))
    scene['appearances'] = [dict(name=f'{name}-lod', base_asset=name, hysteresis=.1,
        lods=([dict(asset=name,min_screen_pixels=600 if name.endswith('grass-horizon') else 300),
               dict(asset=low_for[name],min_screen_pixels=0)] if name in low_for else
              [dict(asset=name,min_screen_pixels=0)])) for name in vegetation_sources]
    for name in ('Prop_Wagon', 'Prop_Crate', 'Prop_Chimney', 'Prop_WoodenFence_Single', *EXTRA):
        scene['assets'].append(dict(name=name, file=f'../medieval-kit/{name}.gltf'))
    scene['items'] = []

    ground, road = Mesh(), Mesh()
    for y in range(0, WORLD_DEPTH, TERRAIN_SPACING):
        for x in range(0, WORLD_WIDTH, TERRAIN_SPACING):
            points = [(px, py, sampled_height(px-OFFSET_X, py-OFFSET_Y))
                      for px,py in ((x,y),(x+2,y),(x+2,y+2),(x,y+2))]
            shade = .018 * math.sin(x / 4) * math.cos(y / 5)
            color = (.25 + shade, .40 + shade, .20 + shade)
            ground.triangle(points[0], points[1], points[2], color)
            ground.triangle(points[0], points[2], points[3], color)
    for y in range(DEPTH - 1):
        for x in range(WIDTH - 1):
            if not paved(x, y):
                continue
            points = [(px, py, sampled_height(px, py) + .018)
                      for px, py in ((x,y), (x+1,y), (x+1,y+1), (x,y+1))]
            road.triangle(points[0], points[1], points[2], (1.,1.,1.))
            road.triangle(points[0], points[2], points[3], (1.,1.,1.))
    ground.save(ROOT / 'assets/dungeon/hillside-village-ground.gltf')
    save_road(road, ROOT / 'assets/dungeon/hillside-village-road.gltf')
    # A visual skirt extends beyond the walkable heightfield so its finite edge
    # cannot reveal a void from within the playable area. The outer edge is not
    # collision terrain; its inner edge exactly meets the heightfield.
    horizon = Mesh()
    color = (.25, .40, .20)
    limit = 2048
    for x in range(0, WORLD_WIDTH, 2):
        a,b = sampled_height(x-OFFSET_X, -OFFSET_Y), sampled_height(x+2-OFFSET_X, -OFFSET_Y)
        c,d = sampled_height(x-OFFSET_X, WORLD_DEPTH-OFFSET_Y), sampled_height(x+2-OFFSET_X, WORLD_DEPTH-OFFSET_Y)
        for p,q,r,s in (((x,-limit,a),(x+2,-limit,b),(x+2,0,b),(x,0,a)),
                        ((x,WORLD_DEPTH,c),(x+2,WORLD_DEPTH,d),(x+2,WORLD_DEPTH+limit,d),(x,WORLD_DEPTH+limit,c))):
            horizon.triangle(p,q,r,color);horizon.triangle(p,r,s,color)
    for y in range(0, WORLD_DEPTH, 2):
        a,b = sampled_height(-OFFSET_X, y-OFFSET_Y), sampled_height(-OFFSET_X, y+2-OFFSET_Y)
        c,d = sampled_height(WORLD_WIDTH-OFFSET_X, y-OFFSET_Y), sampled_height(WORLD_WIDTH-OFFSET_X, y+2-OFFSET_Y)
        for p,q,r,s in (((-limit,y,a),(0,y,a),(0,y+2,b),(-limit,y+2,b)),
                        ((WORLD_WIDTH,y,c),(WORLD_WIDTH+limit,y,c),(WORLD_WIDTH+limit,y+2,d),(WORLD_WIDTH,y+2,d))):
            horizon.triangle(p,q,r,color);horizon.triangle(p,r,s,color)
    for x,ox in ((0,-limit),(WORLD_WIDTH,WORLD_WIDTH+limit)):
        for y,oy in ((0,-limit),(WORLD_DEPTH,WORLD_DEPTH+limit)):
            z = sampled_height(x-OFFSET_X,y-OFFSET_Y)
            p,q,r,s=(x,y,z),(ox,y,z),(ox,oy,z),(x,oy,z)
            horizon.triangle(p,q,r,color);horizon.triangle(p,r,s,color)
    horizon.save(ROOT / 'assets/dungeon/hillside-village-horizon.gltf')
    scene['items'] += [dict(name='terrain', asset='terrain', position=[0,0,0]),
                       dict(name='horizon-ground', asset='horizon-ground', position=[0,0,0]),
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
        house = ('house-plaster', 'house-stone', 'house-cottage')[i % 3]
        prop(f'house-{i+1}', house, x,y,yaw,z=z,solid=[3.5,3,2])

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
            if original['name'] in ('terrain', 'horizon-ground', 'paving', 'hero'):
                continue
            item = copy.deepcopy(original)
            item['name'] = f'district-{district}-' + item['name']
            if item.get('asset') in ('house-plaster', 'house-stone', 'house-cottage'):
                index = int(original['name'].split('-')[-1]) - 1
                item['asset'] = ('house-plaster', 'house-stone', 'house-cottage')[(index + district - 1) % 3]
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
    # Share dense patches made from the supplied model throughout the walkable
    # world. At roads and props, use individual clumps to preserve clear edges.
    rng = random.Random(20261129)
    obstacles = []
    for item in scene['items']:
        if item.get('physics_body') and item.get('collider'):
            size = item['collider']['shape']['half_extents']
            obstacles.append((item['position'][0], item['position'][1], size[0]+1.1, size[1]+1.1))
        elif item.get('asset') in ('bench', 'tree', 'Prop_Crate', 'barrel', 'Prop_Wagon'):
            obstacles.append((item['position'][0], item['position'][1], 1.2, 1.2))
    def clear(x,y,margin):
        return not (paved(x,y,margin+.3) or
                    any(abs(x-ox)<sx+margin and abs(y-oy)<sy+margin for ox,oy,sx,sy in obstacles))
    grass_count = 0
    for big_y in range(-OFFSET_Y, WORLD_DEPTH-OFFSET_Y, 8):
        for big_x in range(-OFFSET_X, WORLD_WIDTH-OFFSET_X, 8):
            if clear(big_x+4, big_y+4, 4.3):
                name=f'meadow-grass-{grass_count}'
                short=int.from_bytes(hashlib.sha256(name.encode()).digest()[:4],'big')/2**32 < .65
                prop(name, 'short-field-grass-horizon' if short else 'breeze-grass-horizon', big_x+4, big_y+4)
                grass_count += 1
                continue
            for y0 in (big_y, big_y+4):
                for x0 in (big_x, big_x+4):
                    x,y = x0+2, y0+2
                    if clear(x,y,2.25):
                        name=f'meadow-grass-{grass_count}'
                        short=int.from_bytes(hashlib.sha256(name.encode()).digest()[:4],'big')/2**32 < .65
                        prop(name, 'short-field-grass-patch' if short else f'breeze-grass-patch-{rng.randrange(3)}',x,y)
                        grass_count += 1
                    else:
                        for cy in range(2):
                            for cx in range(2):
                                ox,oy=x0+cx*2,y0+cy*2
                                if clear(ox+1,oy+1,1.15):
                                    prop(f'meadow-grass-{grass_count}', 'breeze-grass-cluster',ox+1,oy+1)
                                    grass_count += 1
                                    continue
                                for iy in range(3):
                                    for ix in range(3):
                                        px=ox+(ix+.5)*2/3+rng.uniform(-.12,.12)
                                        py=oy+(iy+.5)*2/3+rng.uniform(-.12,.12)
                                        if not clear(px,py,.3):
                                            continue
                                        prop(f'meadow-grass-{grass_count}', 'breeze-grass-single', round(px,3),round(py,3),
                                             yaw=round(rng.uniform(0,360),2),scale=round(rng.uniform(.8,1.2),3))
                                        grass_count += 1
    # Continue visual grass beyond the physical boundary. Dense near-edge
    # patches transition to larger, shared patches in the far backdrop.
    for wy in range(-128, WORLD_DEPTH+128, 8):
        for wx in range(-128, WORLD_WIDTH+128, 8):
            if 0 <= wx < WORLD_WIDTH and 0 <= wy < WORLD_DEPTH:
                continue
            x,y = wx+4-OFFSET_X, wy+4-OFFSET_Y
            bx=max(0,min(WORLD_WIDTH,wx+4))-OFFSET_X
            by=max(0,min(WORLD_DEPTH,wy+4))-OFFSET_Y
            prop(f'horizon-grass-{grass_count}', 'breeze-grass-horizon', x,y,z=sampled_height(bx,by))
            grass_count += 1
    for wy in range(-352, WORLD_DEPTH+352, 16):
        for wx in range(-352, WORLD_WIDTH+352, 16):
            if -128 <= wx < WORLD_WIDTH+128 and -128 <= wy < WORLD_DEPTH+128:
                continue
            x,y = wx+8-OFFSET_X, wy+8-OFFSET_Y
            bx=max(0,min(WORLD_WIDTH,wx+8))-OFFSET_X
            by=max(0,min(WORLD_DEPTH,wy+8))-OFFSET_Y
            prop(f'horizon-grass-{grass_count}', 'breeze-grass-horizon', x,y,z=sampled_height(bx,by))
            scene['items'][-1]['scale'] = [2,2,1]
            grass_count += 1
    # A loose tree line gives the newly reachable outskirts visual landmarks.
    for y in range(-160, WORLD_DEPTH-OFFSET_Y-16, 24):
        for x in range(-160, WORLD_WIDTH-OFFSET_X-16, 24):
            px,py = x+rng.uniform(-6,6), y+rng.uniform(-6,6)
            if -10 < px < WIDTH+10 and -10 < py < DEPTH+10:
                continue
            prop(f'outskirts-tree-{x}-{y}', 'tree', round(px,2),round(py,2),
                 yaw=round(rng.uniform(0,360),2), scale=round(rng.uniform(.8,1.45),2))
    scene['lighting'] = {
        'ambient': [.24, .26, .29],
        'lights': [dict(id=1, type='directional', direction=[.4,-.6,1],
                        color=[1.,.95,.88], intensity=.78, casts_shadows=True)],
    }
    for district, (ox,oy) in enumerate(DISTRICTS):
        for j,(x,y) in enumerate(((21,29),(42,35))):
            x,y=x+ox,y+oy
            scene['lighting']['lights'].append(dict(id=2+district*2+j, type='point',
                position=[x,y,sampled_height(x,y)+3.2], range=8.,
                color=[1.,.55,.25], intensity=1.4))
    # The original authored village keeps its local coordinates above. Place it
    # well inside the enlarged world and translate its navigation and lights too.
    for item in scene['items']:
        if item.get('asset') in vegetation_sources:
            item['appearance'] = item.pop('asset') + '-lod'
        if item['name'] not in ('terrain', 'horizon-ground'):
            item['position'][0] += OFFSET_X
            item['position'][1] += OFFSET_Y
    scene['camera']['target'][0] += OFFSET_X
    scene['camera']['target'][1] += OFFSET_Y
    nav['domain']['origin'][0] += OFFSET_X
    nav['domain']['origin'][1] += OFFSET_Y
    for agent in nav['agents']:
        for point in [agent['goal'], *agent['on_arrival']['points']]:
            point[0] += OFFSET_X
            point[1] += OFFSET_Y
    for light in scene['lighting']['lights']:
        if 'position' in light:
            light['position'][0] += OFFSET_X
            light['position'][1] += OFFSET_Y
    # Coverage is authored as a compact cell mask. A stable seed chooses the
    # individual clump offsets, orientation and scale when the scene loads.
    batches={};other=[]
    for item in scene['items']:
        name=item['name']
        if not (name.startswith('meadow-grass-') or name.startswith('horizon-grass-')):
            other.append(item);continue
        appearance=item['appearance'];x,y=item['position'][:2]
        scale=item.get('scale',[1,1,1])
        if 'grass-single' in appearance:
            scale=[1,1,1]  # Per-clump variation comes from the batch seed.
        spacing=(2/3 if 'grass-single' in appearance else 2 if 'grass-cluster' in appearance else
                 16 if scale[0]==2 else 8 if 'grass-horizon' in appearance else 4)
        cx,cy=math.floor(x/32),math.floor(y/32)
        key=(appearance,cx,cy,spacing,tuple(scale));n=round(32/spacing)
        mask=batches.setdefault(key,[0]*math.ceil(n*n/32))
        ix=min(n-1,max(0,math.floor((x-cx*32)/spacing)))
        iy=min(n-1,max(0,math.floor((y-cy*32)/spacing)))
        cell=iy*n+ix;mask[cell//32]|=1<<(cell%32)
    for (appearance,cx,cy,spacing,scale),mask in sorted(batches.items()):
        name=f'foliage-{appearance}-{cx}-{cy}-{spacing:.3f}'
        seed=int.from_bytes(hashlib.sha256(name.encode()).digest()[:8],'little')
        small=spacing<1
        other.append(dict(name=name,appearance=appearance,position=[cx*32,cy*32,0],
            foliage=dict(seed=seed,spacing=spacing,grid_size=round(32/spacing),mask=mask,
                         jitter=.1 if small else .1 if spacing<=4 else 0.,random_yaw=small,
                         yaw_steps=0 if small else 4,instance_scale=scale,scale_variation=.2 if small else 0.)))
    scene['items']=other
    from bake_hillside_grass import bake
    bake(scene)
    write_scene(SCENE, scene)
    print(f'Wrote {SCENE.relative_to(ROOT)}: {len(scene["items"])} items, {len(nav["agents"])} navigators')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--pack', type=Path, default=PACK)
    parser.add_argument('--grass-source', type=Path, default=GRASS_SOURCE)
    args = parser.parse_args()
    main(args.pack, args.grass_source)
