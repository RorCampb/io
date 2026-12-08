#!/usr/bin/env python3
"""Build the hillside village's low-poly timber lantern with Blender."""
import json
import math
import tempfile
from pathlib import Path
import bpy
from mathutils import Vector

ROOT = Path(__file__).resolve().parents[1]
KIT = ROOT / 'assets/medieval-kit'
bpy.ops.object.select_all(action='SELECT')
bpy.ops.object.delete(use_global=False)
bpy.context.preferences.filepaths.save_version = 0

wood = bpy.data.materials.new('Village kit wood')
wood.use_nodes = True
nodes = wood.node_tree.nodes
tex = nodes.new('ShaderNodeTexImage')
tex.image = bpy.data.images.load(str(KIT / 'T_WoodTrim_BaseColor.png'), check_existing=True)
wood.node_tree.links.new(tex.outputs['Color'], nodes.get('Principled BSDF').inputs['Base Color'])
wood.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = .86

def material(name, color, emission=0):
    mat = bpy.data.materials.new(name)
    mat.diffuse_color = (*color, 1)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get('Principled BSDF')
    bsdf.inputs['Base Color'].default_value = (*color, 1)
    bsdf.inputs['Roughness'].default_value = .8
    if emission:
        bsdf.inputs['Emission Color'].default_value = (*color, 1)
        bsdf.inputs['Emission Strength'].default_value = emission
    return mat

iron = material('Dark iron', (.075,.068,.055))
glass = material('Warm light', (1.0,.57,.18), .6)

def box(name, location, size, mat, angle=0):
    bpy.ops.mesh.primitive_cube_add(size=1, location=location)
    obj = bpy.context.object
    obj.name = name
    obj.dimensions = size
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    obj.rotation_euler[1] = angle
    obj.data.materials.append(mat)
    return obj

box('Timber post', (0,0,1.75), (.22,.22,3.5), wood)
box('Foot', (0,0,.13), (.34,.34,.26), wood)
box('Cross arm', (.34,0,3.45), (.9,.18,.18), wood)
box('Diagonal brace', (.25,0,3.12), (.13,.13,.67), wood, math.radians(42))
box('Hanger', (.72,0,3.23), (.055,.055,.3), iron)
box('Lantern glass', (.72,0,2.85), (.30,.30,.55), glass)
box('Lantern base', (.72,0,2.55), (.40,.40,.08), iron)
box('Lantern cap', (.72,0,3.15), (.42,.42,.09), iron)
for x in (-.17,.17):
    for y in (-.17,.17):
        box('Lantern frame', (.72+x,y,2.85), (.045,.045,.58), iron)
# A simple pyramidal cap makes the light readable at a distance.
bpy.ops.mesh.primitive_cone_add(vertices=4, radius1=.33, radius2=0, depth=.18, location=(.72,0,3.28), rotation=(0,0,math.pi/4))
bpy.context.object.name = 'Lantern roof'
bpy.context.object.data.materials.append(iron)
# Reuse the project's existing texture rather than packing another copy.
tex.image.filepath = '//T_WoodTrim_BaseColor.png'
bpy.ops.wm.save_as_mainfile(filepath=str(KIT / 'wooden-lantern.blend'))
with tempfile.TemporaryDirectory() as temp:
    output = Path(temp) / 'wooden-lantern.gltf'
    bpy.ops.export_scene.gltf(filepath=str(output), export_format='GLTF_SEPARATE', export_image_format='AUTO')
    doc = json.loads(output.read_text())
    for image in doc.get('images', []):
        image['uri'] = 'T_WoodTrim_BaseColor.png'
    (KIT / output.name).write_text(json.dumps(doc,separators=(',',':'))+'\n')
    (Path(temp) / 'wooden-lantern.bin').replace(KIT / 'wooden-lantern.bin')

bpy.ops.object.light_add(type='AREA', location=(3,-5,8))
bpy.context.object.data.energy = 700
bpy.context.object.data.size = 7
bpy.ops.object.camera_add(location=(5,-7,4.7))
cam=bpy.context.object
cam.rotation_euler=(Vector((.3,0,1.8))-cam.location).to_track_quat('-Z','Y').to_euler()
cam.data.type='ORTHO'; cam.data.ortho_scale=5
scene=bpy.context.scene; scene.camera=cam; scene.render.engine='CYCLES'; scene.cycles.samples=24
scene.world.color=(.25,.25,.25)
scene.render.resolution_x=700; scene.render.resolution_y=700; scene.render.resolution_percentage=100
scene.render.filepath='/tmp/io-wooden-lantern.png'; bpy.ops.render.render(write_still=True)
