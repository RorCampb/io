"""Build the pencil study as a mirrored low-poly figure in Blender.

Run with Blender --background --factory-startup --python-exit-code 1
--python tools/build_humanoid_base.py. Add -- draft for a quick proof.
"""
import json
import math
import sys
from pathlib import Path
from math import sin, cos, pi, exp

import bpy
import bmesh
from mathutils import Vector

OUT = Path(__file__).resolve().parents[1] / 'assets' / 'humanoid-base'
DRAFT = 'draft' in sys.argv
verts, faces, assignments = [], [], []
materials = {}


def material(name, rgb, roughness=.6):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    mat.diffuse_color = (*rgb, 1)
    shader = mat.node_tree.nodes.get("Principled BSDF")
    shader.inputs['Base Color'].default_value = mat.diffuse_color
    shader.inputs['Roughness'].default_value = roughness
    materials[name] = mat
    return mat


def v(x, y, z):
    # Measurements in mm, with the front looking toward -Y.
    verts.append((x, y, z))
    return len(verts)-1


def f(*idx, color='Skin'):
    faces.append(idx)
    assignments.append(color)


def bridge(a, b, closed=False, skip=(), color='Skin'):
    assert len(a) == len(b)
    for i in range(len(a) if closed else len(a)-1):
        j = (i+1) % len(a)
        if i not in skip:
            f(a[i], a[j], b[j], b[i], color=color)


def bell(x, center, width):
    return exp(-((x-center)/width)**2)


def laces():
    # Short curved bands follow the pitch of the instep.
    for y,z,tilt in [(-88,100,.62),(-70,116,1.12),(-59,136,2)]:
        prev = []
        for u in [-41,-36,-23,0,23,36,41]:
            drop = 9*(abs(u)/41)**3
            row = []
            for i in range(8):
                a = i*pi/4
                t = 6*cos(a)/(1+tilt*tilt)**.5
                local = y+t
                row.append(v(112+u-.22*local,local+.22*u,z+tilt*t+5*sin(a)-drop))
            if prev:
                bridge(prev,row,True,color='Chalk')
            else:
                f(*row,color='Chalk')
            prev = row
        f(*prev,color='Chalk')


def leg():
    # Chunky high tops, canted outward from the ankle.
    shoe = [(0,-226),(46,-223),(63,-194),(66,-135),(57,-67),(55,-9),
            (54,38),(39,71),(0,78),(-39,71),(-54,38),(-55,-9),
            (-57,-67),(-66,-135),(-63,-194),(-46,-223)]
    prev = []
    for width,length,base,instep,color in [
            (.93,.95,0,0,'Chalk'),(1,1,5,0,'Chalk'),(1,1,31,0,'Chalk'),
            (1,1,36,0,'Chalk'),(.97,.98,37,0,'Chalk'),(.96,.98,46,0,'Canvas'),
            (.94,.95,70,4,'Canvas'),(.86,.82,78,12,'Canvas'),(.83,.50,78,45,'Canvas'),
            (.84,.32,126,15,'Canvas'),(.87,.30,147,0,'Canvas'),
            (.87,.30,152,0,'Canvas'),(.58,.21,152,0,'Canvas'),(.58,.21,148,0,'Trouser')]:
        row = []
        for x,y in shoe:
            local = (y-20)*length+20
            row.append(v(112+x*width-.22*local,local+.22*x*width,
                         base+instep*bell(y,10,113)))
        if prev:
            bridge(prev,row,True,color=color)
        else:
            f(*row,color=color)
        prev = row
    # Long, narrow legs. Let the knee break the otherwise straight taper.
    for z,cx,cy,rx,ry in [
            (173,110,11,29,31),(188,109,11,28,30),(301,100,11,29,34),
            (448,86,4,34,39),(529,79,-9,27,33),(560,78,-13,26,32),
            (582,77,-14,31,36),(605,76,-12,31,35),(655,73,-9,31,35),
            (901,66,3,44,50),(992,63,4,52,56),(1040,61,5,54,61)]:
        row = []
        for i in range(16):
            a = i*pi/8
            x,y = sin(a),-cos(a)
            h = z + bell(z,1040,51)*(18*x-7*min(x,0)**2)
            h += 13*y*bell(z,554,45) + 9*x*bell(z,580,34)
            row.append(v(cx+rx*x,cy+y*ry,h))
        bridge(prev,row,True,color='Trouser')
        prev = row
    seam = [v(0,y,z) for y,z in [(56,1040),(29,1023),(0,1014),(-29,1023),(-50,1040)]]
    bridge(prev[10:15],seam,color='Trouser')
    return [seam[-1],*prev[14:],*prev[:11],seam[0]]


def trunk(prev):
    shoulder = []
    for z,w,d,mat in [
            (1086,117,75,'Trouser'),(1141,110,69,'Trouser'),
            (1142,122,78,'Jersey'),(1148,122,78,'Jersey'),
            (1163,121,76,'Jersey'),(1221,103,65,'Jersey'),
            (1360,134,85,'Jersey'),(1411,143,82,'Jersey'),(1439,141,81,'Jersey'),
            (1460,142,78,'Jersey'),(1485,143,71,'Jersey'),(1510,143,57,'Jersey'),
            (1516,78,49,'Jersey'),(1521,50,43,'Jersey'),
            (1525,49,43,'Rib'),(1534,46,42,'Rib'),(1535,35,34,'Rib'),
            (1550,34,34,'Skin'),(1619,31,33,'Skin'),(1677,36,36,'Skin')]:
        row = []
        for i in range(15):
            a = i*pi/14
            x,y = sin(a),-cos(a)
            h = z
            if 1411<z<1510 and 5<i<9:
                row.append(None)
                continue
            if 1510<=z<=1535:
                h -= 19*max(0,-y)**2
            if 1141<=z<=1163:
                h += 6*x
            row.append(v(w*x,5+d*y,h))
        bridge(prev,row,skip=range(5,9) if 1411<z<=1510 else (),color=mat)
        if 1411<=z<=1510:
            shoulder.append(row)
        prev = row
    f(*prev,color='Skin')
    return [*shoulder[0][7:4:-1],*[r[5] for r in shoulder[1:]],
            *shoulder[-1][6:10],*[r[9] for r in shoulder[-2::-1]],shoulder[0][8]]


def digit(base, start, delta, width, depth, angle, bend):
    # Flat knuckles and short bevels at the fingertips.
    for t,s in [(.12,1.03),(.49,1),(.77,.90),(.94,.84),(1,.54)]:
        center = Vector(start) + Vector(delta)*t
        center.z -= bend*t*t
        row = []
        for i in range(len(base)):
            a = angle + i*2*pi/len(base)
            u,h = width*s*cos(a),depth*s*sin(a)
            row.append(v(center.x-u*delta[1]/delta[0], center.y+u, center.z+h))
        bridge(base,row,True)
        base = row
    f(*base)


def hand(prev):
    # Bottom to front to top, wrapping behind the wrist. Split the palm
    # into four hexagonal/octagonal finger sockets and a lateral thumb.
    palm = []
    for x,w,d,h in [(750,32,19,1453),(766,39,19,1452),(781,43,17,1451),
                    (795,44,15,1450),(809,43,13,1449),(820,41,12,1448)]:
        row = []
        for i in range(16):
            a = i*pi/8
            rect = min(1,(x-748)/58)
            # Index side faces forward (-Y). Linearise spacing between fingers.
            y = -sin(a)*(1-rect) + rect*(abs((i+4)%16-8)-4)/4
            z = -cos(a)*(1-rect) + rect*(0 if i in (4,12) else math.copysign(1-.23*y*y,-cos(a)))
            t = max(0,(x-790)/30)
            if x==781 and i==4:
                row.append(None)
            else:
                row.append(v(x-13*max(0,y)**2*t, y*w, h+d*z-3*y*y))
        bridge(prev,row,True,skip=(3,4) if x in (781,795) else ())
        palm.append(row)
        prev = row
    thumb = [palm[3][4],palm[3][5],palm[2][5],palm[1][5],
             palm[1][4],palm[1][3],palm[2][3],palm[3][3]]
    digit(thumb,(781,-40,1446),(49,-30,-6),9.4,10,0,5)
    web = [prev[4],v(820,-20.5,1447),v(820,0,1448),v(817,20.5,1447),prev[12]]
    for i,(length,spread,r) in enumerate([(84,-8,9.5),(91,-2,9.8),(84,5,9.2),(69,12,8.2)]):
        low = [prev[j%16] for j in (4-2*i,3-2*i,2-2*i)]
        high = [prev[j] for j in (6+2*i,5+2*i,4+2*i)]
        ring = [web[i], *low[int(i==0):3-int(i==3)], web[i+1],
                *high[int(i==3):3-int(i==0)]]
        start = (820-(0,0,3,9)[i], (i-1.5)*20.5,1448-(2,0,1,3)[i])
        digit(ring,start,(length,spread,-4),r,9-i*.42,pi,6+i*2)


def arm(prev):
    for x,y,z,ry,rz,mat in [
            (168,5,1460,50,51,'Jersey'),(188,4,1460,50,51,'Jersey'),
            (263,4,1459,55,56,'Jersey'),(270,4,1459,55,56,'Jersey'),
            (274,4,1459,55,56,'Rib'),(288,4,1459,55,56,'Rib'),
            (289,4,1459,30,29,'Rib'),(305,4,1459,30,29,'Skin'),
            (445,9,1453,23,22,'Skin'),(509,10,1452,20,19,'Skin'),
            (528,12,1452,23,22,'Skin'),(548,9,1452,21,20,'Skin'),
            (615,2,1455,31,30,'Skin'),(658,1,1454,31,28,'Skin'),
            (819,-1,1441,24,17,'Skin'),(855,0,1439,28,18,'Skin')]:
        row = []
        for i in range(16):
            a = i*pi/8
            row.append(v(x-9*cos(a)*bell(x,275,40),y-ry*sin(a),z-rz*cos(a)))
        bridge(prev,row,True,color=mat)
        prev = row
    start = len(verts)
    hand(prev)
    for i in range(start,len(verts)):
        x,y,z = verts[i]
        verts[i] = (855+(x-737)*1.36,1.46*y,.44*y+1439+(z-1454)*1.43)


def head():
    # A tapered, boxy head with a wide upper silhouette and a small chin.
    # The mouth follows the same arc as the face, with a slightly lifted corner.
    face = [(0,-1),(.10,-1),(.25,-1),(.44,-.993),(.57,-.98),(.73,-.94),
            (.90,-.78),(.99,-.50),(1,-.13),(1,.31),(.94,.65),(.76,.87),
            (.5,.97),(.26,1),(0,1)]
    prev = []
    for z,w,front,back in [
            (1611,38,71,5),(1612,51,87,22),(1621,61,100,53),
            (1647,72,102,76),(1653,75,102,80),(1658,77,102,84),
            (1664,80,102,88),(1700,99,104,107),(1722,104,106,113),
            (1805,108,105,116),(1856,105,101,110),(1887,86,84,92),
            (1900,56,55,63),(1900,19,24,26)]:
        row = []
        for j,(x,y) in enumerate(face):
            h = z
            if 1647<=z<=1664:
                h += (0,0,1,6,15,14,10,4,0,0,0,0,0,0,0)[j]
                if z==1658 and j==4:
                    h -= 3
            if z<1664:
                h += (1664-z)*.75*(y+1)/2
            row.append(v(w*x,y*(front if y<0 else back),h))
        if prev:
            for i in range(14):
                mat = 'Ink' if z==1658 and i<4 else 'Skin'
                f(prev[i],prev[i+1],row[i+1],row[i],color=mat)
        else:
            f(*row)
        prev = row
    f(*prev)
    # Bevelled nose, cropped at the symmetry plane.
    prev = []
    for z,w,y,d in [(1683,9,-105,7),(1689,16,-113,15),(1699,17,-116,18),
                    (1706,15,-115,17),(1725,8,-101,10)]:
        row = [v(w*sin(i*pi/6),y-d*cos(i*pi/6),z) for i in range(7)]
        if prev:
            bridge(prev,row)
        else:
            f(*row)
        prev = row
    f(*prev)
    # Ears, inset and tilted outward.
    prev = []
    for y,scale,mat in [(27,.53,'Skin'),(12,1,'Skin'),(-14,1,'Skin'),(-22,.84,'Skin'),
                        (-21,.62,'Skin'),(-14,.51,'Blush'),(-9,.28,'Blush')]:
        row = []
        for i in range(12):
            a = 2*pi*i/12
            row.append(v(108+scale*(25*cos(a)+9*sin(a)),y,1711+scale*38*sin(a)))
        if prev:
            bridge(prev,row,True,color=mat)
        else:
            f(*row)
        prev = row
    f(*prev,color='Blush')
    # Cartoon eyes. Separate catchlights stay readable with unlit game shaders.
    oval(41,-99,1744,31,14,39,'Ivory')
    oval(37,-110,1743,14,7,24,'Ink')
    oval(33,-116,1753,5,2.3,5.5,'Ivory')
    for x,y,z,r in [(61,-99,1700,3.2),(74,-93.5,1706,3.1),(76,-88,1696,2.8)]:
        oval(x,y,z,r,2.6,r,'Blush')
    prev = []
    for x,y,z,w in [(12,-105,1796,4),(16,-106,1799,8),(44,-105,1810,9),
                    (55,-104,1810,9),(81,-95,1797,4),(84,-93,1794,1)]:
        row = [v(x,y+u,z+t*w) for u,t in [(9,1),(-4,1),(-4,-1),(9,-1)]]
        if prev:
            bridge(prev,row,True,color='Ink')
        else:
            f(*row,color='Ink')
        prev = row
    f(*prev,color='Ink')


def oval(x,y,z,w,d,h,color):
    prev = []
    rings, sides = (6,8) if w<8 else (8,12)
    for j in range(1,rings):
        a = pi*j/rings
        row = [v(x+w*sin(a)*cos(2*pi*i/sides),y+d*sin(a)*sin(2*pi*i/sides),z+h*cos(a))
               for i in range(sides)]
        if prev:
            bridge(prev,row,True,color=color)
        else:
            f(*row,color=color)
        prev = row
    f(*prev,color=color)


def create_model(scene):
    material('Skin',(.74,.425,.25))
    material('Blush',(.35,.129,.058))
    material('Jersey',(.92,.32,.054))
    material('Rib',(.68,.154,.032))
    material('Trouser',(.033,.064,.105))
    material('Canvas',(.085,.217,.223))
    material('Chalk',(.84,.77,.62))
    material('Ivory',(.97,.97,.91),.45)
    material('Ink',(.017,.011,.019),.42)
    arm(trunk(leg()))
    laces()
    head_start = len(verts)
    head()
    mesh = bpy.data.meshes.new('Figure | control cage')
    mesh.from_pydata([(x/1000,y/1000,z/1000) for x,y,z in verts],[],faces)
    for mat in materials.values():
        mesh.materials.append(mat)
    for poly, color in zip(mesh.polygons,assignments):
        poly.material_index = list(materials).index(color)
        poly.use_smooth = True
    mesh.update()
    assert not mesh.validate(verbose=True)
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm,faces=list(bm.faces))
    bm.to_mesh(mesh)
    bm.free()
    model = bpy.data.objects.new('Figure | T-pose',mesh)
    scene.collection.objects.link(model)
    model.vertex_groups.new(name='Head').add(list(range(head_start,len(verts))),1,'REPLACE')
    mirror = model.modifiers.new('Symmetry','MIRROR')
    mirror.use_clip = True
    mirror.merge_threshold = .00001
    sub = model.modifiers.new('Surface','SUBSURF')
    sub.levels = 1
    sub.render_levels = 2
    model.select_set(True)
    bpy.context.view_layer.objects.active = model
    return model


def aim(obj, target):
    obj.rotation_euler = (Vector(target)-obj.location).to_track_quat('-Z','Y').to_euler()


def studio(scene):
    studio = bpy.data.collections.new('Studio | render only')
    scene.collection.children.link(studio)
    def add(name, data, position):
        obj = bpy.data.objects.new(name,data)
        studio.objects.link(obj)
        obj.location = position
        return obj

    mesh = bpy.data.meshes.new('Ground')
    mesh.from_pydata([(-100,-100,0),(100,-100,0),(100,100,0),(-100,100,0)],[],[(0,1,2,3)])
    mesh.materials.append(material('Slate',(.082,.118,.15)))
    add('Ground',mesh,(0,0,-.001))
    world = bpy.data.worlds.new('Sky')
    world.use_nodes = True
    world.node_tree.nodes['Background'].inputs[0].default_value = (.22,.30,.4,1)
    world.node_tree.nodes['Background'].inputs[1].default_value = .48
    scene.world = world
    for name, position, power, size, rgb in [
            ('Key',(-3,-2.5,4.8),465,1.45,(1,.89,.76)),
            ('Fill',(3,-2,2.6),105,2.8,(.72,.84,1)),
            ('Edge',(1.3,2,3.1),480,1.8,(.76,.88,1))]:
        light = bpy.data.lights.new(name,'AREA')
        light.shape,light.size,light.energy,light.color = 'DISK',size,power,rgb
        aim(add(name,light,position),(0,0,1.2))
    data = bpy.data.cameras.new('Front')
    cam = add('Front',data,(0,-6,1.34))
    data.type = 'ORTHO'
    data.ortho_scale = 2.52
    aim(cam,(0,0,.95))
    scene.camera = cam
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = 5 if DRAFT else 32
    scene.cycles.use_denoising = True
    scene.render.resolution_percentage = 100
    scene.render.resolution_x, scene.render.resolution_y = (840,760) if DRAFT else (1560,1400)
    scene.render.image_settings.file_format = 'PNG'
    scene.view_settings.look = 'AgX - Medium High Contrast'
    studio.hide_viewport = True
    return cam


def save_asset(scene,model):
    # Only the figure is exported. Evaluate the mirror and the first subdivision
    # level while leaving the original half cage editable in the blend file.
    bpy.context.view_layer.update()
    evaluated = model.evaluated_get(bpy.context.evaluated_depsgraph_get())
    bm = bmesh.new()
    bm.from_mesh(evaluated.data)
    assert all(edge.is_manifold and edge.is_contiguous for edge in bm.edges)
    print('Evaluated triangles:',sum(len(face.verts)-2 for face in bm.faces))
    bm.free()
    bpy.ops.export_scene.gltf(filepath=str(OUT/'figure.glb'), export_format='GLB',
                              use_selection=True, export_apply=True, export_yup=True,
                              export_animations=False, export_skins=False,
                              export_cameras=False, export_lights=False)
    package = {
        'format':'io.asset-package','version':1,'name':'humanoid-base',
        'coordinates':{'units':'meters','up_axis':'+Y','handedness':'right','origin':'authored'},
        'requires':['opaque_materials'],
        'assets':[{'name':'figure','file':'figure.glb','kind':'static','clips':[]}],
        'appearances':[{'name':'figure','base_asset':'figure'}],
    }
    (OUT/'package.json').write_text(json.dumps(package,indent=2)+'\n')
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type != 'VIEW_3D':
                continue
            space = area.spaces.active
            space.shading.type = 'SOLID'
            space.shading.color_type = 'MATERIAL'
            space.overlay.show_floor = False
            space.overlay.show_axis_x = False
            space.overlay.show_axis_y = False
            space.overlay.show_cursor = False
            view = space.region_3d
            view.view_perspective = 'ORTHO'
            view.view_location = (0,0,.95)
            view.view_rotation = (math.sqrt(.5),math.sqrt(.5),0,0)
            view.view_distance = 2.1
    model.select_set(False)
    scene.render.filepath = '//preview.png'
    bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'figure.blend'))


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.preferences.filepaths.save_version = 0
    scene = bpy.context.scene
    scene.unit_settings.system = 'METRIC'
    model = create_model(scene)
    cam = studio(scene)
    folder = Path('/private/tmp/io-figure') if DRAFT else OUT
    folder.mkdir(exist_ok=True,parents=True)
    if not DRAFT:
        save_asset(scene,model)
    scene.render.filepath = str(folder/'preview.png')
    bpy.ops.render.render(write_still=True)
    cam.location = (.78,-2,1.9)
    aim(cam,(0,-.025,1.735))
    cam.data.ortho_scale = .46
    scene.render.resolution_x = scene.render.resolution_y = 700 if DRAFT else 1000
    scene.render.filepath = str(folder/'portrait.png')
    bpy.ops.render.render(write_still=True)


if __name__=='__main__':
    main()
