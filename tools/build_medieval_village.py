#!/usr/bin/env python3
"""Adapt selected CC0 MegaKit glTFs and build a playable village scene."""
import argparse
import copy
import json
import math
from pathlib import Path
import shutil

from build_village_battle import build

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / 'assets/medieval-kit'
SCENE = ROOT / 'assets/dungeon/medieval-village.json'
DEFAULT_PACK = Path.home() / 'Downloads/Medieval Village MegaKit[Standard]'
PARTS = ['Wall_Plaster_Straight', 'Wall_Plaster_Window_Wide_Flat',
         'Wall_Plaster_Door_Flat', 'Wall_UnevenBrick_Straight',
         'Roof_RoundTiles_8x8', 'Prop_Wagon', 'Prop_Crate',
         'Prop_Chimney', 'Window_Wide_Flat1', 'Prop_WoodenFence_Single']
def convert(pack):
    source = pack / 'glTF'
    OUTPUT.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(pack / 'License_Standard.txt', OUTPUT / 'LICENSE.txt')
    docs = {}
    for name in PARTS:
        doc = json.loads((source / f'{name}.gltf').read_text())
        # The prototype renderer does not yet blend transparent surfaces. Keep
        # the window glass opaque while preserving all supported material maps.
        for material in doc.get('materials', []):
            if material.get('alphaMode') == 'BLEND':
                material['alphaMode'] = 'OPAQUE'
        for image in doc.get('images', []):
            filename = image.get('uri')
            if not filename or Path(filename).name != filename:
                raise ValueError(f'Unexpected image path: {filename}')
            shutil.copyfile(source / filename, OUTPUT / filename)
        for buffer in doc['buffers']:
            filename = buffer['uri']
            if Path(filename).name != filename:
                raise ValueError(f'Unexpected buffer path: {filename}')
            shutil.copyfile(source / filename, OUTPUT / filename)
        (OUTPUT / f'{name}.gltf').write_text(json.dumps(doc, separators=(',', ':')) + '\n')
        docs[name] = doc
    return docs


def house(docs):
    """Assemble shared modular meshes once in glTF coordinates (Y is up)."""
    out = {'asset': {'version': '2.0', 'generator': 'io medieval village converter'},
           'scene': 0, 'scenes': [{'nodes': []}], 'nodes': [], 'meshes': [],
           'buffers': [], 'bufferViews': [], 'accessors': [], 'materials': [],
           'images': [], 'textures': [], 'samplers': []}
    mesh_ids = {}
    used = ['Wall_Plaster_Straight', 'Wall_Plaster_Window_Wide_Flat',
            'Wall_Plaster_Door_Flat', 'Wall_UnevenBrick_Straight', 'Roof_RoundTiles_8x8',
            'Window_Wide_Flat1']
    for name in used:
        doc = docs[name]
        b, v, a, m = (len(out[key]) for key in ('buffers', 'bufferViews', 'accessors', 'materials'))
        im, tex, sam = (len(out[key]) for key in ('images', 'textures', 'samplers'))
        out['buffers'].extend(copy.deepcopy(doc['buffers']))
        for view in doc['bufferViews']:
            view = copy.deepcopy(view)
            view['buffer'] += b
            out['bufferViews'].append(view)
        for accessor in doc['accessors']:
            accessor = copy.deepcopy(accessor)
            if 'bufferView' in accessor:
                accessor['bufferView'] += v
            out['accessors'].append(accessor)
        out['images'].extend(copy.deepcopy(doc.get('images', [])))
        out['samplers'].extend(copy.deepcopy(doc.get('samplers', [])))
        for texture in doc.get('textures', []):
            texture = copy.deepcopy(texture)
            texture['source'] += im
            if 'sampler' in texture: texture['sampler'] += sam
            out['textures'].append(texture)
        for material in doc['materials']:
            material = copy.deepcopy(material)
            for key in ('normalTexture', 'occlusionTexture', 'emissiveTexture'):
                if key in material: material[key]['index'] += tex
            for key in ('baseColorTexture', 'metallicRoughnessTexture'):
                if key in material.get('pbrMetallicRoughness', {}):
                    material['pbrMetallicRoughness'][key]['index'] += tex
            out['materials'].append(material)
        mesh = copy.deepcopy(doc['meshes'][0])
        for primitive in mesh['primitives']:
            primitive['attributes'] = {k: index + a for k, index in primitive['attributes'].items()}
            if 'indices' in primitive:
                primitive['indices'] += a
            if 'material' in primitive:
                primitive['material'] += m
        mesh_ids[name] = len(out['meshes'])
        out['meshes'].append(mesh)

    def add(name, x, z, angle=0, height=0):
        out['scenes'][0]['nodes'].append(len(out['nodes']))
        out['nodes'].append({'mesh': mesh_ids[name], 'translation': [x, height, z],
                             'rotation': [0, math.sin(angle/2), 0, math.cos(angle/2)]})
    for index, x in enumerate((-3, -1, 1, 3)):
        front = ['Wall_Plaster_Window_Wide_Flat', 'Wall_Plaster_Door_Flat',
                 'Wall_Plaster_Window_Wide_Flat', 'Wall_Plaster_Straight'][index]
        add(front, x, 3)
        add('Wall_UnevenBrick_Straight' if index % 2 else 'Wall_Plaster_Straight', x, -3, math.pi)
    for z in (-2, 0, 2):
        add('Wall_Plaster_Straight', -4, z, math.pi/2)
        add('Wall_Plaster_Straight', 4, z, -math.pi/2)
    for x in (-3, 1):
        add('Window_Wide_Flat1', x, 3)
    add('Roof_RoundTiles_8x8', 0, 0, height=3)
    (OUTPUT / 'village-house.gltf').write_text(json.dumps(out, separators=(',', ':')) + '\n')


def scene():
    result = build()
    for asset in result['assets']:
        if asset['name'] == 'house':
            asset['file'] = '../medieval-kit/village-house.gltf'
    extras = ['Prop_Wagon', 'Prop_Crate', 'Prop_Chimney', 'Window_Wide_Flat1',
              'Prop_WoodenFence_Single', 'Wall_Plaster_Window_Wide_Flat', 'Wall_Plaster_Straight']
    result['assets'].extend({'name': 'kit-' + name, 'file': f'../medieval-kit/{name}.gltf'} for name in extras)
    def add(name, part, p, yaw=0):
        result['items'].append({'name': name, 'asset': 'kit-' + part, 'position': p, 'yaw_degrees': yaw})
    for i, x in enumerate((13, 29, 45, 61, 77, 91)):
        for row, y in enumerate((70, 84)):
            add(f'kit-chimney-{row}-{i}', 'Prop_Chimney', [x+2, y+1, 6])
    for side, x in [('west', 13), ('east', 69)]:
        # Visual facade against the existing solid walls, leaving the doorway open.
        for i, dx in enumerate((1, 3, 5, 13, 15, 17)):
            add(f'{side}-facade-{i}', 'Wall_Plaster_Window_Wide_Flat' if i in (1, 4) else 'Wall_Plaster_Straight', [x+dx, 41.65, 0])
        for i, dx in enumerate(range(1, 18, 2)):
            add(f'{side}-rear-facade-{i}', 'Wall_Plaster_Straight', [x+dx, 58.35, 0], 180)
        for i, dy in enumerate(range(1, 16, 2)):
            add(f'{side}-left-facade-{i}', 'Wall_Plaster_Straight', [x-.35, 42+dy, 0], 90)
            add(f'{side}-right-facade-{i}', 'Wall_Plaster_Straight', [x+18.35, 42+dy, 0], -90)
        for i, (dx, dy) in enumerate(((2, 13), (14, 13))):
            add(f'{side}-crate-{i}', 'Prop_Crate', [x+dx, 42+dy, 0])
    add('market-wagon', 'Prop_Wagon', [61, 25, 0], 90)
    for i, x in enumerate((8, 10, 12, 14, 16, 18)):
        add(f'fence-{i}', 'Prop_WoodenFence_Single', [x, 92, 0])
    SCENE.write_text(json.dumps(result, indent=2) + '\n')
    print(f'Wrote {SCENE.relative_to(ROOT)} with {len(result["items"])} items')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--pack', type=Path, default=DEFAULT_PACK)
    args = parser.parse_args()
    house(convert(args.pack))
    scene()


if __name__ == '__main__':
    main()
