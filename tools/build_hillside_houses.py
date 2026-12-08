#!/usr/bin/env python3
"""Assemble the CC0 MegaKit into three complete hillside houses with Blender.

Run: blender -b --python tools/build_hillside_houses.py -- --pack /path/to/kit
The exported glTFs share their texture images in assets/medieval-kit/houses.
"""
import argparse
import hashlib
import json
import math
import sys
from pathlib import Path

import bpy
from mathutils import Vector

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'assets/medieval-kit/houses'
parser = argparse.ArgumentParser()
parser.add_argument('--pack', type=Path, default=Path.home() / 'Downloads/Medieval Village MegaKit[Standard]')
args = parser.parse_args(sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else [])
source = args.pack / 'glTF'
OUT.mkdir(parents=True, exist_ok=True)
bpy.context.preferences.filepaths.save_version = 0
bpy.ops.object.select_all(action='SELECT')
bpy.ops.object.delete(use_global=False)

parts = {}
def load(name):
    if name not in parts:
        before = set(bpy.data.objects)
        bpy.ops.import_scene.gltf(filepath=str(source / (name + '.gltf')))
        objects = list(set(bpy.data.objects) - before)
        assert len(objects) == 1 and objects[0].type == 'MESH', name
        obj = objects[0]
        for mat in obj.data.materials:
            if mat:
                # The engine does not support blended glazing.
                mat.surface_render_method = 'DITHERED'
        parts[name] = obj.data
        bpy.data.objects.remove(obj, do_unlink=True)
    return parts[name]

def add(collection, name, x, y, z=0, angle=0, scale=(1, 1, 1)):
    obj = bpy.data.objects.new(name, load(name))
    collection.objects.link(obj)
    obj.location = (x, y, z)
    obj.rotation_euler.z = math.radians(angle)
    obj.scale = scale
    return obj

def wall(collection, name, x, y, angle=0):
    add(collection, 'Wall_' + name, x, y, angle=angle)

def window(collection, x, y, angle=0, shutters=True):
    add(collection, 'Window_Wide_Flat1', x, y, angle=angle)
    if shutters:
        add(collection, 'WindowShutters_Wide_Flat_Open', x, y, angle=angle)

def build(index, name):
    coll = bpy.data.collections.new(name)
    bpy.context.scene.collection.children.link(coll)
    # All variants use the same 8 x 6 m wall footprint and south-facing entrance.
    facades = [
        ['Plaster_Window_Wide_Flat', 'Plaster_Door_Flat', 'Plaster_Window_Wide_Flat', 'Plaster_Straight'],
        ['UnevenBrick_Window_Wide_Flat', 'UnevenBrick_Door_Flat', 'UnevenBrick_Window_Wide_Flat', 'UnevenBrick_Straight'],
        ['Plaster_Straight', 'Plaster_Door_Flat', 'Plaster_Window_Wide_Flat', 'Plaster_Window_Wide_Flat'],
    ]
    for x, part in zip((-3, -1, 1, 3), facades[index]):
        wall(coll, part, x, -3)
        if 'Window' in part:
            window(coll, x, -3, shutters=index == 0)
        if 'Door' in part:
            add(coll, 'Door_1_Flat' if index != 1 else 'Door_2_Flat', x - .5, -3)
        back = 'Plaster_Window_Wide_Flat' if x in (-1, 3) else ('UnevenBrick_Straight' if index == 1 else 'Plaster_Straight')
        wall(coll, back, x, 3, 180)
        if 'Window' in back:
            window(coll, x, 3, 180, shutters=index == 0)
    for y in (-2, 0, 2):
        for x, angle in ((-4, 90), (4, -90)):
            part = 'Plaster_Window_Wide_Flat' if y == 0 else ('UnevenBrick_Straight' if index == 1 else 'Plaster_Straight')
            wall(coll, part, x, y, angle)
            if 'Window' in part:
                window(coll, x, y, angle, shutters=index == 0)
    # A shallower roof sits over the walls rather than burying them under eaves.
    roof = 'Roof_RoundTiles_6x8' if index == 2 else 'Roof_RoundTiles_8x8'
    roof_scale = (1.08, .77, .76) if index == 2 else (.90, .70, .70 if index == 0 else .62)
    add(coll, roof, 0, 0, 3.1, scale=roof_scale)
    # Gable panels close the dark openings beneath the roof.
    for y, angle in ((-3, 0), (3, 180)):
        add(coll, 'Roof_Front_Brick8', 0, y, 3.02, angle, (.95, 1, .70 if index != 1 else .62))
    add(coll, 'Prop_Chimney' if index != 2 else 'Prop_Chimney2', 2.0, .8, 4.4 if index != 2 else 4.1, angle=90)
    return coll

collections = [build(i, name) for i, name in enumerate(('house-plaster', 'house-stone', 'house-cottage'))]
# Space the collections apart in the editable Blender source.
for i, coll in enumerate(collections):
    for obj in coll.objects:
        obj.location.x += (i - 1) * 12
for i, coll in enumerate(collections):
    bpy.ops.object.select_all(action='DESELECT')
    for obj in coll.objects:
        obj.location.x -= (i - 1) * 12
        obj.select_set(True)
    bpy.context.view_layer.objects.active = next(iter(coll.objects))
    bpy.ops.export_scene.gltf(filepath=str(OUT / (coll.name + '.gltf')), export_format='GLTF_SEPARATE',
                              use_selection=True, export_materials='EXPORT', export_image_format='AUTO')
    for obj in coll.objects:
        obj.location.x += (i - 1) * 12

# Put glTFs alongside the original kit textures. Use the originals when they
# are byte-identical; Blender's repacked roughness maps stay in the subfolder.
for coll in collections:
    path = OUT / (coll.name + '.gltf')
    doc = json.loads(path.read_text())
    for material in doc.get('materials', []):
        if material.get('alphaMode') == 'BLEND':
            material['alphaMode'] = 'OPAQUE'
    for image in doc.get('images', []):
        filename = image['uri']
        exported, original = OUT / filename, OUT.parent / filename
        same = original.exists() and hashlib.sha256(exported.read_bytes()).digest() == hashlib.sha256(original.read_bytes()).digest()
        image['uri'] = filename if same else 'houses/' + filename
    (OUT.parent / path.name).write_text(json.dumps(doc, separators=(',', ':')) + '\n')
    path.unlink()
    (OUT / (coll.name + '.bin')).replace(OUT.parent / (coll.name + '.bin'))
for image in bpy.data.images:
    if image.source == 'FILE' and image.filepath:
        filename = Path(bpy.path.abspath(image.filepath)).name
        if (OUT / filename).exists():
            if image.packed_file:
                image.unpack(method='REMOVE')
            image.filepath = '//' + filename
bpy.ops.wm.save_as_mainfile(filepath=str(OUT / 'hillside-houses.blend'))
# Delete copies of images that the exported glTFs can share with the kit.
for image in OUT.glob('*.png'):
    original = OUT.parent / image.name
    if original.exists() and hashlib.sha256(image.read_bytes()).digest() == hashlib.sha256(original.read_bytes()).digest():
        # Keep the Blender source self-contained through relative paths too.
        for datablock in bpy.data.images:
            if Path(datablock.filepath).name == image.name:
                datablock.filepath = '//../' + image.name
        image.unlink()
bpy.ops.wm.save_as_mainfile(filepath=str(OUT / 'hillside-houses.blend'))

# Render a compact authoring preview for inspection, outside the shipped assets.
bpy.ops.object.select_all(action='DESELECT')
bpy.ops.object.light_add(type='AREA', location=(0, -14, 21))
bpy.context.object.data.energy = 5000
bpy.context.object.data.size = 18
bpy.ops.object.camera_add(location=(24, -32, 20))
cam = bpy.context.object
cam.rotation_euler = (Vector((0, 0, 3)) - cam.location).to_track_quat('-Z', 'Y').to_euler()
cam.data.type = 'ORTHO'
cam.data.ortho_scale = 38
bpy.context.scene.camera = cam
scene = bpy.context.scene
scene.render.engine = 'CYCLES'
scene.cycles.samples = 24
scene.world.color = (.3, .3, .3)
scene.render.resolution_x = 1500
scene.render.resolution_y = 700
scene.render.resolution_percentage = 100
scene.render.filepath = '/tmp/io-hillside-houses.png'
bpy.ops.render.render(write_still=True)
