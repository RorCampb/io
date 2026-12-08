#!/usr/bin/env python3
"""Bake the hillside's seeded grass meshes into its existing ground texture.

This is an offline, scene-specific prototype. It projects the generated 3D
meshes from above; the engine continues to load an ordinary textured glTF.
"""
import base64
import json
import math
from pathlib import Path
import struct
import zlib

ROOT = Path(__file__).resolve().parents[1]
SCENE = ROOT / 'assets/dungeon/hillside-village.json'
GROUND = ROOT / 'assets/dungeon/hillside-village-ground.gltf'
TEXTURE = ROOT / 'assets/dungeon/hillside-village-grass-bake.png'
WIDTH, DEPTH, DENSITY = 576, 512, 4
BAKE_DISTANCE = 80.0
MASK64 = (1 << 64) - 1


def foliage_random(seed, cell, channel):
    x = (seed + cell * 0x9e3779b97f4a7c15 + channel * 0xd1b54a32d192ed03) & MASK64
    x = ((x ^ (x >> 30)) * 0xbf58476d1ce4e5b9) & MASK64
    x = ((x ^ (x >> 27)) * 0x94d049bb133111eb) & MASK64
    return ((x ^ (x >> 31)) >> 40) / 16777216


def srgb(value):
    value = max(0., min(1., value))
    return round(255 * (12.92 * value if value <= .0031308 else 1.055 * value ** (1 / 2.4) - .055))


def mesh_stamp(path):
    """Rasterize one generated grass mesh, keeping its uppermost triangle."""
    doc = json.loads(path.read_text())
    data = base64.b64decode(doc['buffers'][0]['uri'].split(',', 1)[1])
    def read_attribute(index, count):
        accessor = doc['accessors'][index]
        view = doc['bufferViews'][accessor['bufferView']]
        start = view.get('byteOffset', 0) + accessor.get('byteOffset', 0)
        stride = view.get('byteStride', count * 4)
        return [struct.unpack_from('<' + 'f' * count, data, start + i * stride)
                for i in range(accessor['count'])]
    attrs = doc['meshes'][0]['primitives'][0]['attributes']
    positions = read_attribute(attrs['POSITION'], 3)
    colors = read_attribute(attrs['COLOR_0'], 4)
    # Generated glTF is Y-up, with -Z corresponding to world Y.
    pixels = {}
    for i in range(0, len(positions), 3):
        points = [(p[0] * DENSITY, -p[2] * DENSITY, p[1]) for p in positions[i:i+3]]
        (ax, ay, az), (bx, by, bz), (cx, cy, cz) = points
        det = (by-cy)*(ax-cx)+(cx-bx)*(ay-cy)
        if abs(det) < 1e-8:
            continue
        color = tuple(srgb(c) for c in colors[i][:3])
        for y in range(math.floor(min(ay,by,cy)), math.ceil(max(ay,by,cy)) + 1):
            for x in range(math.floor(min(ax,bx,cx)), math.ceil(max(ax,bx,cx)) + 1):
                px, py = x + .5, y + .5
                a = ((by-cy)*(px-cx)+(cx-bx)*(py-cy))/det
                b = ((cy-ay)*(px-cx)+(ax-cx)*(py-cy))/det
                c = 1-a-b
                if min(a,b,c) < 0:
                    continue
                height = a*az+b*bz+c*cz
                if (x,y) not in pixels or pixels[x,y][0] < height:
                    pixels[x,y] = (height,color)
    return [(x,y,color) for (x,y),(_,color) in pixels.items()]


def write_png(path, width, height, rgb):
    def chunk(kind, data):
        return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    rows = b''.join(b'\0' + rgb[y*width*3:(y+1)*width*3] for y in range(height))
    path.write_bytes(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0)) +
                     chunk(b'IDAT', zlib.compress(rows, 9)) + chunk(b'IEND', b''))


def bake(scene, ground=GROUND, texture=TEXTURE):
    width, height = WIDTH * DENSITY, DEPTH * DENSITY
    image = bytearray(width * height * 3)
    # Match the generator's terrain vertex colors in linear space.
    for y in range(height):
        for x in range(width):
            shade = .018 * math.sin((x/DENSITY) / 4) * math.cos((y/DENSITY) / 5)
            pos = (y*width+x)*3
            image[pos:pos+3] = bytes(srgb(c+shade) for c in (.25,.40,.20))
    assets = {a['name']: a for a in scene['assets']}
    appearances = {a['name']: a for a in scene['appearances']}
    stamps = {}
    baked = 0
    for item in scene['items']:
        grid = item.get('foliage')
        if not grid:
            continue
        ox, oy = item['position'][:2]
        # Only replace grass where the textured, walkable ground exists.
        if not (0 <= ox and ox+32 <= WIDTH and 0 <= oy and oy+32 <= DEPTH):
            grid.pop('bake_distance', None)
            continue
        grid['bake_distance'] = BAKE_DISTANCE
        name = appearances[item['appearance']]['base_asset']
        if name not in stamps:
            stamps[name] = mesh_stamp((SCENE.parent / assets[name]['file']).resolve())
        stamp = stamps[name]
        n, spacing = grid['grid_size'], grid['spacing']
        for cell in range(n*n):
            if not grid['mask'][cell//32] & (1 << (cell%32)):
                continue
            seed = grid['seed']
            x = ox + (cell % n + .5)*spacing + (foliage_random(seed,cell,0)*2-1)*grid['jitter']
            y = oy + (cell // n + .5)*spacing + (foliage_random(seed,cell,1)*2-1)*grid['jitter']
            angle = foliage_random(seed,cell,2)
            steps = grid['yaw_steps']
            angle = math.floor(angle*steps)*math.tau/steps if steps else angle*math.tau if grid['random_yaw'] else 0
            cs, sn = math.cos(angle), math.sin(angle)
            scale = (1 + (foliage_random(seed,cell,3)*2-1)*grid['scale_variation']) * grid['instance_scale'][0]
            for sx,sy,color in stamp:
                px = round(x*DENSITY + scale*(cs*sx-sn*sy))
                py = round(y*DENSITY + scale*(sn*sx+cs*sy))
                if 0 <= px < width and 0 <= py < height:
                    at = (py*width+px)*3
                    image[at:at+3] = bytes(color)
            baked += 1
    write_png(texture, width, height, image)
    doc = json.loads(ground.read_text())
    data = bytearray(base64.b64decode(doc['buffers'][0]['uri'].split(',',1)[1]))
    attrs = doc['meshes'][0]['primitives'][0]['attributes']
    position = doc['accessors'][attrs['POSITION']]
    pview = doc['bufferViews'][position['bufferView']]
    color = doc['accessors'][attrs['COLOR_0']]
    cview = doc['bufferViews'][color['bufferView']]
    uv = bytearray()
    for i in range(position['count']):
        px, _, pz = struct.unpack_from('<3f', data, pview.get('byteOffset',0)+i*12)
        uv.extend(struct.pack('<2f',px/WIDTH,-pz/DEPTH))
        struct.pack_into('<4f',data,cview.get('byteOffset',0)+i*16,1.,1.,1.,1.)
    if 'TEXCOORD_0' in attrs:
        existing = doc['accessors'][attrs['TEXCOORD_0']]
        view = doc['bufferViews'][existing['bufferView']]
        if existing['count'] != position['count'] or view['byteLength'] != len(uv):
            raise ValueError('unexpected existing ground UV layout')
        offset = view.get('byteOffset', 0)
        data[offset:offset+len(uv)] = uv
    else:
        offset = len(data)
        data.extend(uv)
        doc['bufferViews'].append({'buffer':0,'byteOffset':offset,'byteLength':len(uv)})
        doc['accessors'].append({'bufferView':len(doc['bufferViews'])-1,'componentType':5126,'count':position['count'],'type':'VEC2'})
        attrs['TEXCOORD_0'] = len(doc['accessors'])-1
    doc['images'] = [{'uri':texture.name}]
    doc['samplers'] = [{'wrapS':33071,'wrapT':33071,'minFilter':9987,'magFilter':9729}]
    doc['textures'] = [{'source':0,'sampler':0}]
    doc['materials'] = [{'pbrMetallicRoughness':{'baseColorTexture':{'index':0},'metallicFactor':0.,'roughnessFactor':1.}}]
    doc['meshes'][0]['primitives'][0]['material'] = 0
    doc['buffers'][0]['byteLength'] = len(data)
    doc['buffers'][0]['uri'] = 'data:application/octet-stream;base64,' + base64.b64encode(data).decode()
    ground.write_text(json.dumps(doc,separators=(',',':'))+'\n')
    print(f'Baked {baked} grass placements into {texture.relative_to(ROOT)}')


if __name__ == '__main__':
    from build_hillside_village import write_scene
    scene = json.loads(SCENE.read_text())
    bake(scene)
    write_scene(SCENE, scene)
