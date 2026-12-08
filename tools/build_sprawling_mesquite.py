#!/usr/bin/env python3
"""Build a reference-inspired low, sprawling mesquite with editable leaf layers."""
import bpy, math, random
from pathlib import Path
from mathutils import Vector, Matrix
ROOT=Path(__file__).resolve().parents[1]
# Reuse the established foliage layer, bark materials, GLB exporter and mesh code.
source=ROOT/'tools/build_tree_layers.py'
exec(compile(source.read_text().split('allparts=[]; showcase=[]')[0],str(source),'exec'),globals())
OUT=ROOT/'assets/tree-layers'; OUT.mkdir(parents=True,exist_ok=True)

# This particular full-sized specimen uses compact leaflet outlines. Each sheet
# remains an independently editable layer, with two triangles per leaflet.
_original_blade=MeshBuild.blade
def compact_blade(self,key,base,tip,width,twist=0,rounded=False):
    base=Vector(base); tip=Vector(tip); direction=(tip-base).normalized()
    side=direction.cross(Vector((0,0,1)))
    if side.length<.001: side=direction.cross(Vector((0,1,0)))
    side.normalize(); side*=width*.5
    center=base.lerp(tip,.48)
    self.add(key,[base,center+side,tip,center-side],[(0,1,2),(0,2,3)])
MeshBuild.blade=compact_blade
for _variant in range(3): BATCH[('mesquite',_variant)]=leaf_batch('mesquite',_variant)
MeshBuild.blade=_original_blade
rng=random.Random(20261213)
M['mesquite_bark'].node_tree.nodes.get('Principled BSDF').inputs['Base Color'].default_value=(.085,.065,.047,1)
M['mesquite_bark'].diffuse_color=(.085,.065,.047,1)
wood=MeshBuild(); leaves=MeshBuild(); placed=[]; bark='mesquite_bark'

# Carry a stable frame down each limb so near-vertical curves cannot flip their
# cross-sections and pinch closed at bends.
import types
def stable_tube(self,key,points,radii,sides=8):
    points=[Vector(p) for p in points]; vertices=[]; previous=None
    for i,p in enumerate(points):
        d=(points[min(i+1,len(points)-1)]-points[max(i-1,0)]).normalized()
        u=previous-d*previous.dot(d) if previous is not None else d.cross(Vector((0,1,0)))
        if u.length < .001: u=d.cross(Vector((1,0,0)))
        u.normalize(); previous=u.copy(); v=d.cross(u).normalized()
        for j in range(sides):
            a=math.tau*j/sides; rough=1+.08*math.sin(j*2.8+i*.17)+.045*math.sin(j*5.3+i*.37); vertices.append(p+radii[i]*rough*(math.cos(a)*u+math.sin(a)*v))
    faces=[]
    for i in range(len(points)-1):
        for j in range(sides):
            k=(j+1)%sides; faces.append((i*sides+j,i*sides+k,(i+1)*sides+k,(i+1)*sides+j))
    faces.extend([tuple(reversed(range(sides))),tuple((len(points)-1)*sides+j for j in range(sides))])
    self.add(key,vertices,faces)
wood.tube=types.MethodType(stable_tube,wood)

def curved(points,radii,sides=8):
    points=[Vector(p) for p in points]; coords=[]; rs=[]
    for i in range(len(points)-1):
        p0=points[max(i-1,0)]; p1=points[i]; p2=points[i+1]; p3=points[min(i+2,len(points)-1)]
        for j in range(4):
            t=j/4; t2=t*t; t3=t2*t
            q=.5*((2*p1)+(-p0+p2)*t+(2*p0-5*p1+4*p2-p3)*t2+(-p0+3*p1-3*p2+p3)*t3)
            coords.append(q); rs.append(radii[i]*(1-t)+radii[i+1]*t)
    coords.append(points[-1]); rs.append(radii[-1]); wood.tube(bark,coords,rs,sides)

# Two long, uneven trunks lie low across the ground and turn upward at the ends.
curved([(0,0,.15),(-.5,.03,.42),(-1.25,.08,.54),(-2.2,.12,.48),(-3.2,.09,.55),(-3.65,.12,.62),(-4.15,.22,1.05),(-4.25,.35,1.8),(-4.73,.4,2.75),(-4.92,.45,4.15)], [.48,.45,.41,.37,.32,.27,.20,.13,.07,.02],10)
curved([(0,0,.15),(.7,-.02,.32),(1.35,-.08,.50),(2.35,-.12,.56),(3.3,-.1,.66),(4.10,-.10,.84),(4.34,-.22,1.55),(4.07,-.28,2.32),(4.38,-.32,3.10),(4.54,-.35,4.02)], [.47,.42,.38,.33,.29,.24,.17,.12,.065,.018],10)

# Crooked upward forks rise at different positions instead of radiating from a hub.
stems=[
 ([(-3.65,.12,.62),(-4.15,.22,1.05),(-4.25,.35,1.8),(-4.73,.4,2.75),(-4.92,.45,4.15)],[.22,.18,.13,.07,.020]),
 ([(-1.85,.10,.52),(-2.05,.02,1.10),(-1.75,.08,1.8),(-2.25,.15,2.55),(-2.53,.20,4.35)],[.25,.20,.14,.075,.020]),
 ([(-.55,.04,.40),(-.90,-.2,1.05),(-.72,-.35,1.8),(-.12,-.35,2.58),(.30,-.40,3.75)],[.23,.19,.13,.065,.018]),
 ([(1.85,-.10,.54),(2.10,.10,1.05),(2.75,.25,1.65),(3.18,.35,2.65),(3.55,.40,3.95)],[.21,.17,.12,.065,.018]),
 ([(4.10,-.10,.84),(4.34,-.22,1.55),(4.07,-.28,2.32),(4.38,-.32,3.10),(4.54,-.35,4.02)],[.20,.17,.12,.065,.018]),
]

# Keep just three uneven principal forks, with the outer trunk ends completing the silhouette.
stems=[stems[i] for i in (0,1,2,3,4)]
# The outer two stems are already continuous with the horizontal trunks.
for points,radii in stems[1:-1]:curved(points,radii,8)
# Small visible anchoring roots support the long horizontal silhouette.
for a in (.25,1.8,3.4,5.0):
    dx,dy=math.cos(a),math.sin(a)
    curved([(0,0,.25),(dx*.35,dy*.35,.14),(dx*.75,dy*.75,.035)],[.19,.13,.015],7)

# Each branch bears several independently placed sheets of compound leaves.
# The long axes of sheets point downward to form loose, hanging curtains.
for si,(points,radii) in enumerate(stems):
    p=Vector(points[-1]); prev=Vector(points[-2]); parent=(p-prev).normalized()
    for j in range(5):
        a=j*math.tau/5+si*.73+rng.uniform(-.35,.35)
        lateral=Vector((math.cos(a),math.sin(a),0))
        start=Vector(points[-2]).lerp(p,rng.uniform(.35,.85))
        end=p+lateral*rng.uniform(.75,1.35)+Vector((0,0,rng.uniform(.30,1.0)))
        mid=start.lerp(end,.54)+Vector((0,0,.20))
        curved([start,mid,end],[.055,.035,.006],6)
        for k in range(12):
            t=rng.uniform(.3,1.0); q=mid.lerp(end,t)
            q+=Vector((rng.gauss(0,.45),rng.gauss(0,.38),rng.uniform(-.75,.35)))
            scale=rng.uniform(1.0,1.35); length_scale=rng.uniform(2.0,2.8)
            transform=Matrix.Translation(q)@Matrix.Rotation(rng.uniform(0,math.tau),4,'Z')@Matrix.Rotation(-math.pi/2+rng.uniform(-.28,.28),4,'X')@Matrix.Diagonal((scale,length_scale,scale,1))
            pattern=rng.randrange(3); leaves.merge(BATCH[('mesquite',pattern)],transform); placed.append((pattern,transform))

# Lower forks spread through the open space below the high crown. These smaller
# branches and their hanging sheets break up the regular row of high supports.
for si,(points,radii) in enumerate(stems):
    for j in range(3):
        start=Vector(points[2+(j%2)])
        direction=(-1 if j==0 else 1 if j==1 else (-1 if si%2 else 1))
        end=start+Vector((direction*rng.uniform(.85,1.6),rng.uniform(-.75,.75),rng.uniform(.65,1.25)))
        mid=start.lerp(end,.5)+Vector((0,0,.20))
        curved([start,mid,end],[.095,.055,.008],6)
        for k in range(7):
            q=mid.lerp(end,rng.uniform(.12,1)) + Vector((rng.gauss(0,.30),rng.gauss(0,.25),rng.uniform(-.25,.25)))
            scale=rng.uniform(.95,1.3); length_scale=rng.uniform(1.9,2.7)
            transform=Matrix.Translation(q)@Matrix.Rotation(rng.uniform(0,math.tau),4,'Z')@Matrix.Rotation(-math.pi/2+rng.uniform(-.28,.28),4,'X')@Matrix.Diagonal((scale,length_scale,scale,1))
            pattern=rng.randrange(3); leaves.merge(BATCH[('mesquite',pattern)],transform); placed.append((pattern,transform))

# Deliver one static GLB for io plus separately editable, linked layers in Blender.
c=collection('mesquite_sprawling_wood'); wo=wood.objects('mesquite_sprawling_wood',c)
tmp=collection('export_only'); fo=leaves.objects('mesquite_sprawling_foliage',tmp)
export('mesquite_sprawling_base',wo); export('mesquite_sprawling_crown',fo); export('mesquite_sprawling',wo+fo)
for o in fo:bpy.data.objects.remove(o,do_unlink=True)
bpy.data.collections.remove(tmp)
templates={}
for i in range(3):
    cc=collection('template_'+str(i)); obj=BATCH[('mesquite',i)].single_object('leaf_layer_template_'+str(i),cc)
    obj.hide_render=True; obj.hide_viewport=True; templates[i]=obj.data
layercoll=collection('individually_placed_foliage_layers')
for index,(pattern,matrix) in enumerate(placed):
    obj=bpy.data.objects.new(f'foliage_layer_{index+1:03}',templates[pattern]); layercoll.objects.link(obj);obj.matrix_world=matrix
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'mesquite-sprawling.blend'))
# Visual inspection render, front-biased so the low, horizontal trunk reads.
floor=material('Preview ground',(.39,.38,.31))
bpy.ops.mesh.primitive_plane_add(size=100,location=(0,0,-.05)); bpy.context.object.data.materials.append(floor)
bpy.ops.object.light_add(type='AREA',location=(-4,-12,15)); bpy.context.object.data.energy=2600;bpy.context.object.data.size=12
bpy.ops.object.light_add(type='AREA',location=(10,4,13)); bpy.context.object.data.energy=1600;bpy.context.object.data.size=10
bpy.ops.object.camera_add(location=(2,-19,7.4));cam=bpy.context.object
cam.rotation_euler=(Vector((0,0,2.3))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=15.5
scene=bpy.context.scene;scene.camera=cam;scene.render.engine='CYCLES';scene.cycles.samples=32;scene.world.color=(.38,.38,.38)
scene.render.resolution_x=1600;scene.render.resolution_y=900;scene.render.resolution_percentage=100
scene.render.image_settings.file_format='PNG';scene.render.filepath=str(OUT/'mesquite-sprawling-preview.png');bpy.ops.render.render(write_still=True)
