"""Build blank modules with Blender 5. Append -- --stone for the textured set."""
import json
import math
import random
import sys
from pathlib import Path

import bpy
from mathutils import Vector

KIT = Path(__file__).resolve().parents[1] / 'assets' / 'sandstone-kit'
stone = '--stone' in sys.argv
if stone:
    KIT = KIT / 'stone'
KIT.mkdir(parents=True, exist_ok=True)
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.context.preferences.filepaths.save_version = 0
scene = bpy.context.scene
scene.name = 'Stone modules' if stone else 'Blank modules'
meshes = {}
vertices, faces = [], []
stone_uvs = []
rng = random.Random(91)
if stone:
    material = bpy.data.materials.new('Stone')
    material.use_nodes = True
    nodes = material.node_tree.nodes
    shader = nodes.get('Principled BSDF')
    shader.inputs['Roughness'].default_value = .86
    sampler = nodes.new('ShaderNodeTexImage')
    sampler.location = (-420, 280)
    sampler.image = bpy.data.images.load(str(KIT / 'stone.png'))
    material.node_tree.links.new(sampler.outputs['Color'], shader.inputs['Base Color'])


def solid(lower, upper, mapping=None):
    """Connect two equally wound rings. Winding points from lower to upper."""
    first = len(vertices)
    n = len(lower)
    vertices.extend(lower)
    vertices.extend(upper)
    if stone:
        # Keep each solid's local ring index for continuous curved UVs.
        for ring in (lower, upper):
            stone_uvs.extend((i, mapping) for i in range(n))
    faces.append(tuple(reversed(range(first, first+n))))
    faces.append(tuple(range(first+n, first+2*n)))
    for i in range(n):
        a, b = first+i, first+(i+1) % n
        faces.append((a, b, b+n, a+n))


def box(w, d, low, high, x=0, y=0, taper=1, masonry=False):
    ring = [(x+i*w/2, y+j*d/2, low) for i, j in [(-1,-1), (1,-1), (1,1), (-1,1)]]
    mapping = None
    if masonry and stone:
        # Each brick samples one continuous patch, with room for its end faces.
        pad = max(w, d) * .115 + .025
        mapping = (x, (low+high)/2, rng.uniform(pad, 1-pad), rng.uniform(.2, .8))
    solid(ring, [(x+(a-x)*taper, y+(b-y)*taper, high) for a, b, _ in ring], mapping)


def drum(sides, radius, low, high):
    step = math.tau/sides
    xy = [(radius*math.cos((i+.5)*step), radius*math.sin((i+.5)*step)) for i in range(sides)]
    # Mirror the two half-circumferences at opposite vertices, avoiding a wrap seam.
    chord = 2*radius*math.sin(step/2)
    # Use slightly different scales on either side of a mirrored edge so the
    # bevel has a nonzero UV width where the two half wraps meet.
    arc = [(min(i, sides-i)-sides/4)*chord*(.96 if i > sides/2 else 1)
           for i in range(sides)]
    solid([(x,y,low) for x,y in xy], [(x,y,high) for x,y in xy], arc)


def stone_uv(name, axis, vertex, foot):
    x, y, z = vertex.co
    i, mapping = stone_uvs[vertex.index]
    if name.startswith('arch-'):
        if axis == 1:
            return .5+.23*x, .04+.23*z
        if not foot and mapping[i] is not None:
            # Unroll the reveal by distance from the crown along the opening.
            return .5+.20*y, .97-.18*mapping[i]
    if name.startswith('column-') and mapping is not None and axis != 2:
        return .5+.23*mapping[i], .04+.23*z
    u, v = .5, .5
    if name.startswith('wall-'):
        cx, cz, u, v = mapping
        x, z = x-cx, z-cz
    else:
        z -= 2
        # Offset perpendicular UV islands so Blender can interpolate across
        # the bevel even where the adjoining square faces are symmetrical.
        if axis == 0:
            u += .014
        elif axis == 2:
            v += .014
    a, b = [(y,z), (x,z), (x,y)][axis]
    return u+.23*a, v+.23*b


def export(name, dimensions, bevel=.018):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(vertices, [], faces)
    mesh.update()
    vertices.clear()
    faces.clear()
    assert not mesh.validate(), name
    uv = mesh.uv_layers.new()
    for face in mesh.polygons:
        axis = max(range(3), key=lambda i: abs(face.normal[i]))
        sign = 1 if face.normal[axis] > 0 else -1
        foot = axis == 2 and face.center.z == 0
        for idx in face.loop_indices:
            vertex = mesh.vertices[mesh.loops[idx].vertex_index]
            x,y,z = vertex.co
            if stone:
                uv.data[idx].uv = stone_uv(name, axis, vertex, foot)
            else:
                uv.data[idx].uv = [(sign*y, z), (-sign*x, z), (x, sign*y)][axis]
    stone_uvs.clear()
    if stone:
        mesh.materials.append(material)
    obj = bpy.data.objects.new(name, mesh)
    scene.collection.objects.link(obj)
    edge = obj.modifiers.new('Edge bevel', 'BEVEL')
    edge.width = bevel
    edge.segments = 1
    edge.angle_limit = math.radians(35)
    bpy.context.view_layer.update()
    assert (obj.dimensions - Vector(dimensions)).length < .0001, name
    assert abs(min(v.co.z for v in mesh.vertices)) < .00001
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    if stone:
        bpy.ops.export_scene.gltf(filepath=str(KIT / (name+'.gltf')), export_format='GLTF_SEPARATE',
                                  use_selection=True, export_apply=True, export_keep_originals=True)
    else:
        bpy.ops.export_scene.gltf(filepath=str(KIT / (name+'.glb')), export_format='GLB',
                                  use_selection=True, export_apply=True, export_materials='NONE')
    obj.select_set(False)
    meshes[name] = obj


# Each column fits in the same 1.5 m square and terminates at the same height.
box(1.5, 1.5, 0, 4)
export('column-square', (1.5, 1.5, 4))
box(1.5, 1.5, 0, .25)
box(1.45, 1.45, .25, 4, taper=.62)
export('column-tapered', (1.5, 1.5, 4))
drum(8, .75/math.cos(math.pi/8), 0, 4)
export('column-octagonal', (1.5, 1.5, 4))
box(1.5, 1.5, 0, .25)
drum(24, .61, .25, 3.75)
box(1.5, 1.5, 3.75, 4)
export('column-round', (1.5, 1.5, 4))
box(1.5, 1.5, 0, .3)
box(1.25, 1.25, .3, .5)
box(1, 1, .5, 3.5)
box(1.25, 1.25, 3.5, 3.7)
box(1.5, 1.5, 3.7, 4)
export('column-stepped', (1.5, 1.5, 4))


def arch(name, half):
    # Trace the inner opening from left spring to crown to right spring.
    path = [(-2, 0), (-1.25, 0)] + half + [(-x,z) for x,z in reversed(half[:-1])]
    path += [(1.25, 0), (2, 0), (2, 4), (-2, 4)]
    distances = [0.]
    for a,b in zip(path[1:len(half)+1], path[2:len(half)+2]):
        distances.append(distances[-1]+math.dist(a,b))
    lengths = [distances[-1]-d for d in distances]
    reveal = [None] + lengths + [.96*d for d in lengths[-2::-1]] + [None]*3
    solid([(x,.5,z) for x,z in path], [(x,-.5,z) for x,z in path], reveal)
    export('arch-'+name, (4, 1, 4))


arch('round', [(-1.25*math.cos(i*math.pi/20), 2.25+1.25*math.sin(i*math.pi/20))
               for i in range(11)])
# Two circular arcs, each centered on the opposite spring.
arch('pointed', [(1.25-2.5*math.cos(i*math.pi/30),
                  3.5-1.25*math.sqrt(3)+2.5*math.sin(i*math.pi/30)) for i in range(11)])
arch('segmental', [(x, 1.6875+math.sqrt(1.8125**2-x**2)) for x in
                   [-1.25+i*.125 for i in range(11)]])
arch('angled', [(-1.25, 2.55), (-.5, 3.5), (0, 3.5)])
arch('corbel', [(-1.25, 2.3), (-1, 2.3), (-1, 2.6), (-.75, 2.6), (-.75, 2.9),
                (-.5, 2.9), (-.5, 3.2), (-.25, 3.2), (-.25, 3.5), (0, 3.5)])


def wall(name, count, courses, bevel):
    # Half units close the ends of alternating courses. Repeat every four meters.
    w, h = 4/count, 4/courses
    for row in range(courses):
        x = -2
        widths = [w]*count if row%2 == 0 else [w/2]+[w]*(count-1)+[w/2]
        for width in widths:
            box(width, .5, row*h, (row+1)*h, x=x+width/2, masonry=True)
            x += width
    export('wall-'+name, (4, .5, 4), bevel)


wall('large-block', 2, 4, .023)
wall('brick', 16, 40, .005)

ext = '.gltf' if stone else '.glb'
package = dict(format='io.asset-package', version=1, name='stone' if stone else 'sandstone',
               coordinates=dict(units='meters', up_axis='+Y', handedness='right', origin='authored'),
               requires=['opaque_materials'],
               appearances=[dict(name=k, base_asset=k, lods=[dict(asset=k, min_screen_pixels=0)])
                            for k in meshes],
               assets=[dict(name=k, file=k+ext, kind='static', clips=[]) for k in meshes])
(KIT / 'package.json').write_text(json.dumps(package, indent=2)+'\n')

# Keep the editable meshes loose. The studio setup is only used for the preview.
for i, obj in enumerate(meshes.values()):
    if i < 5:
        obj.location = (-10+i*2.55, -6.75, 0)
    elif i < 10:
        obj.location = (-10.0+(i-5)*5-3.375, 6.75, 0)
    else:
        obj.location = (3.75+(i-10)*5, -6.75, 0)
target = Vector((-1.9, 0, 2))
eye = Vector((.25, -1, .45))
rotation = (-eye).to_track_quat('-Z', 'Y')
for screen in bpy.data.screens:
    for area in screen.areas:
        if area.type == 'VIEW_3D':
            space = area.spaces.active
            if stone:
                space.shading.color_type = 'TEXTURE'
            space.shading.show_cavity = True
            space.overlay.show_floor = False
            space.overlay.show_axis_x = space.overlay.show_axis_y = False
            space.region_3d.view_distance = 25
            space.region_3d.view_location = target
            space.region_3d.view_rotation = rotation
            space.region_3d.view_perspective = 'ORTHO'
bpy.context.view_layer.objects.active = None
if stone:
    sampler.image.pack()
    sampler.image.filepath = '//stone.png'
bpy.ops.wm.save_as_mainfile(filepath=str(KIT / ('stone.blend' if stone else 'sandstone.blend')), compress=True)

bpy.ops.mesh.primitive_plane_add(size=300, location=(0, 0, -.001))
ground = bpy.data.materials.new('Backdrop')
ground.use_nodes = True
slate = ground.node_tree.nodes.get('Principled BSDF')
slate.inputs['Base Color'].default_value = (.065, .08, .102, 1)
slate.inputs['Roughness'].default_value = .97
bpy.context.object.data.materials.append(ground)
scene.world = bpy.data.worlds.new('Studio sky')
scene.world.color = (.48, .52, .60)
bpy.ops.object.light_add(type='SUN')
sun = bpy.context.object
sun.data.energy = 3.6
sun.data.angle = .19
sun.rotation_euler = Vector((.75, .48, -.95)).to_track_quat('-Z', 'Y').to_euler()
bpy.ops.object.camera_add(location=target+eye*35)
camera = bpy.context.object
camera.rotation_euler = rotation.to_euler()
camera.data.type = 'ORTHO'
camera.data.ortho_scale = 26
scene.camera = camera
scene.render.engine = 'CYCLES'
scene.cycles.samples = 8
scene.cycles.use_denoising = True
scene.render.resolution_x = 1920
scene.render.resolution_y = 920
scene.render.resolution_percentage = 100
scene.view_settings.look = 'AgX - Medium High Contrast'
scene.render.filepath = str(KIT / 'modules.png')
bpy.ops.render.render(write_still=True)
