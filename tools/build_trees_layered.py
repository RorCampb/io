#!/usr/bin/env python3
"""Build modular live oak and honey mesquite models with Blender."""
import json, math, random
from pathlib import Path
import bpy
from mathutils import Vector, Matrix

ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'assets/trees-layered'; OUT.mkdir(parents=True,exist_ok=True)
bpy.ops.object.select_all(action='SELECT'); bpy.ops.object.delete(use_global=False)
bpy.context.preferences.filepaths.save_version=0

def material(name, color):
    m=bpy.data.materials.new(name); m.diffuse_color=(*color,1); m.use_nodes=True
    p=m.node_tree.nodes.get('Principled BSDF'); p.inputs['Base Color'].default_value=(*color,1); p.inputs['Roughness'].default_value=.88
    m.use_backface_culling=False
    return m
M={
 'oak_bark':material('Oak bark',(.19,.145,.102)),
 'mesquite_bark':material('Mesquite dark bark',(.13,.105,.074)),
 'oak_vein':material('Live oak central vein',(.30,.38,.16)),
 'oak_leaf_a':material('Live oak leaf dark',(.087,.20,.080)),
 'oak_leaf_b':material('Live oak leaf green',(.14,.29,.11)),
 'oak_leaf_c':material('Live oak leaf light',(.22,.35,.15)),
 'mesquite_leaf_a':material('Mesquite leaflet dark',(.18,.29,.085)),
 'mesquite_leaf_b':material('Mesquite leaflet green',(.26,.39,.12)),
 'mesquite_leaf_c':material('Mesquite leaflet light',(.36,.47,.17)),
}

class MeshBuild:
    def __init__(self): self.data={}
    def add(self,key,verts,faces):
        v,f=self.data.setdefault(key,([],[])); n=len(v); v.extend(tuple(p) for p in verts); f.extend(tuple(n+i for i in face) for face in faces)
    def merge(self,other,matrix):
        for key,(v,f) in other.data.items(): self.add(key,[matrix@Vector(p) for p in v],f)
    def tube(self,key,points,radii,sides=6):
        vertices=[]
        for i,p in enumerate(points):
            d=(Vector(points[min(i+1,len(points)-1)])-Vector(points[max(i-1,0)])).normalized()
            u=d.cross(Vector((0,0,1)))
            if u.length<.001: u=d.cross(Vector((0,1,0)))
            u.normalize(); v=d.cross(u).normalized()
            for j in range(sides):
                a=math.tau*j/sides; vertices.append(Vector(p)+radii[i]*(u*math.cos(a)+v*math.sin(a)))
        faces=[]
        for i in range(len(points)-1):
            for j in range(sides):
                k=(j+1)%sides; faces.append((i*sides+j,i*sides+k,(i+1)*sides+k,(i+1)*sides+j))
        faces += [tuple(reversed(range(sides))),tuple((len(points)-1)*sides+j for j in range(sides))]
        self.add(key,vertices,faces)
    def blade(self,key,base,tip,width,twist=0,rounded=False):
        base=Vector(base); tip=Vector(tip); d=(tip-base).normalized()
        side=d.cross(Vector((0,0,1)))
        if side.length<.01: side=d.cross(Vector((0,1,0)))
        side.normalize(); side=Matrix.Rotation(twist,4,d)@side
        side*=width*.5
        if rounded:
            # Live oak: tapered base, broad smooth middle and a rounded tip.
            v=[base,base.lerp(tip,.16)+side*.48,base.lerp(tip,.42)+side,
               base.lerp(tip,.74)+side*.80,base.lerp(tip,.94)+side*.35,
               base.lerp(tip,.99)+side*.12,base.lerp(tip,.99)-side*.12,
               base.lerp(tip,.94)-side*.35,base.lerp(tip,.74)-side*.80,
               base.lerp(tip,.42)-side,base.lerp(tip,.16)-side*.48]
            self.add(key,v,[(0,i,i+1) for i in range(1,len(v)-1)])
            lift=d.cross(side).normalized()*.0007
            c0=base.lerp(tip,.12)+lift; c1=base.lerp(tip,.90)+lift
            w=side*.035
            self.add('oak_vein',[c0-w,c0+w,c1+w*.35,c1-w*.35],[(0,1,2),(0,2,3)])
        else:
            v=[base,base.lerp(tip,.20)+side*.60,base.lerp(tip,.48)+side,
               base.lerp(tip,.80)+side*.68,tip,base.lerp(tip,.80)-side*.68,
               base.lerp(tip,.48)-side,base.lerp(tip,.20)-side*.60]
            self.add(key,v,[(0,1,2),(0,2,3),(0,3,4),(0,4,5),(0,5,6),(0,6,7)])

    def objects(self,name,collection):
        out=[]
        for key,(v,f) in self.data.items():
            mesh=bpy.data.meshes.new(name+' '+key); mesh.from_pydata(v,[],f); mesh.update()
            if key.endswith('bark'):
                for p in mesh.polygons: p.use_smooth=True
            obj=bpy.data.objects.new(name+' '+key,mesh); collection.objects.link(obj); obj.data.materials.append(M[key]); out.append(obj)
        return out

def leaf_batch(species,variant):
    rng=random.Random(9000+variant+(0 if species=='oak' else 100)); result=MeshBuild()
    keys=[species+'_leaf_a',species+'_leaf_b',species+'_leaf_c']; bark=species+'_bark'
    # Build complete twig patterns in thin layers, then cross the layers to
    # create depth. Each pattern is one reusable mesh with many leaves.
    if species=='oak':
        for layer in range(3):
            sheet=MeshBuild()
            for twig in range(2):
                x=(twig-.5)*.20; base=Vector((x,-.24,.05)); tip=Vector((x+.07,.25,.09))
                sheet.tube(bark,[base,tip],[.006,.002],3)
                for i in range(7):
                    t=.18+i*.105; center=base.lerp(tip,t); sign=-1 if i%2 else 1
                    direction=Vector((sign*rng.uniform(.68,.95),rng.uniform(.25,.7),rng.uniform(-.08,.12))).normalized()
                    length=rng.uniform(.13,.17); width=length*rng.uniform(.34,.43)
                    sheet.blade(keys[(i+layer+twig+variant)%3],center,center+direction*length,width,0,rounded=True)
            transform=Matrix.Rotation(layer*math.pi/3+variant*.10,4,'Z')@Matrix.Rotation((layer-1)*.30,4,'Y')@Matrix.Translation((0,0,layer*.03))
            result.merge(sheet,transform)
    else:
        for layer in range(2):
            sheet=MeshBuild()
            for side in (-1,1):
                base=Vector((0,0,.02)); tip=Vector((side*.19,.25,.02))
                sheet.tube(bark,[base,tip],[.004,.0015],3)
                axis=(tip-base).normalized(); perpendicular=Vector((-axis.y,axis.x,0))
                for i in range(8):
                    center=base.lerp(tip,.12+i*.105)
                    for sign in (-1,1):
                        d=(perpendicular*sign*.93+axis*.30).normalized()
                        length=rng.uniform(.055,.075); width=rng.uniform(.010,.014)
                        sheet.blade(keys[(i+layer+variant)%3],center,center+d*length,width,0)
            transform=Matrix.Rotation(layer*math.pi/2+variant*.13,4,'Z')@Matrix.Rotation((layer-.5)*.35,4,'Y')
            result.merge(sheet,transform)
    return result

BATCH={(s,v):leaf_batch(s,v) for s in ('oak','mesquite') for v in range(3)}

def branch_path(start,end,bend,rng):
    s=Vector(start); e=Vector(end); d=e-s
    p=[s]
    for t in (.25,.5,.75):
        jitter=Vector((rng.uniform(-1,1),rng.uniform(-1,1),rng.uniform(-.35,.6)))*bend*math.sin(math.pi*t)
        p.append(s+d*t+jitter)
    p.append(e)
    return p

def tree(species,variant):
    rng=random.Random(8301+variant*219+(0 if species=='oak' else 1000)); oak=species=='oak'
    bark=species+'_bark'; wood=MeshBuild(); foliage=MeshBuild(); placements=[]
    # Oak is approximately 9 m tall / 15 m wide; mesquite roughly 4.5 m / 7 m.
    trunk=[(0,0,0),(.10,.02,.50),(.04,.03,1.05),(-.10,.04,1.65),(-.06,.07,2.35)] if oak else [(0,0,0),(.08,0,.35),(-.13,.06,.65),(-.29,.05,.9)]
    radii=[.64,.56,.47,.37,.24] if oak else [.32,.28,.22,.15]
    wood.tube(bark,trunk,radii,9)
    main_count=7 if oak else 6
    for i in range(main_count):
        a=i*math.tau/main_count+rng.uniform(-.23,.23); d=Vector((math.cos(a),math.sin(a),0)); side=Vector((-d.y,d.x,0))
        start=Vector(trunk[rng.choice([2,3,4] if oak else [1,2,3])])
        length=rng.uniform(4.2,6.0) if oak else rng.uniform(2.0,3.0)
        lift=rng.uniform(1.8,3.0) if oak else rng.uniform(.9,1.6)
        end=start+d*length+side*rng.uniform(-.5,.5)+Vector((0,0,lift))
        path=branch_path(start,end,.25 if oak else .16,rng)
        r=.23 if oak else .12
        wood.tube(bark,path,[r,r*.74,r*.49,r*.27,r*.08],7)
        # Secondary limbs emerge along the primary limb rather than from one hub.
        for j in range(4 if oak else 3):
            s=path[2 if j<2 else 3].copy(); sign=-1 if j%2 else 1
            e=s+d*rng.uniform(1.1,2.2 if oak else 1.2)+side*sign*rng.uniform(.7,1.8 if oak else .8)+Vector((0,0,rng.uniform(.7,1.8 if oak else .8)))
            p=branch_path(s,e,.20 if oak else .10,rng)
            rr=r*(.43 if j<2 else .31); wood.tube(bark,p,[rr,rr*.76,rr*.49,rr*.25,.009 if oak else .005],6)
            for k in range(3):
                q=p[2 if k==0 else 3]; spread=side*(-1 if k==0 else 1 if k==1 else rng.uniform(-1,1))
                tip=q+d*rng.uniform(.35,.9 if oak else .45)+spread*rng.uniform(.35,.9 if oak else .42)+Vector((0,0,rng.uniform(.35,.85 if oak else .45)))
                sub=branch_path(q,tip,.07,rng); wood.tube(bark,sub,[rr*.36,rr*.28,rr*.18,rr*.09,.0025],5)
                # Branch-oriented foliage patches: each is a reusable geometry batch.
                for n in range(10 if oak else 5):
                    loc=tip+Vector((rng.gauss(0,.42 if oak else .23),rng.gauss(0,.42 if oak else .23),rng.gauss(.05,.31 if oak else .19)))
                    direction=Vector((rng.uniform(-.8,.8),rng.uniform(-.8,.8),rng.uniform(.15,1) if oak else rng.uniform(-.45,.4)))
                    qrot=direction.to_track_quat('Z','Y'); scale=rng.uniform(2.2,3.1) if oak else rng.uniform(1.6,2.4)
                    wood.tube(bark,[tip,tip.lerp(loc,.5),loc],[.010 if oak else .006,.006 if oak else .003,.0015],4)
                    transform=Matrix.Translation(loc)@qrot.to_matrix().to_4x4()@Matrix.Rotation(rng.uniform(0,math.tau),4,'Z')@Matrix.Diagonal((scale,scale,scale,1))
                    batch=rng.randrange(3)
                    if (oak and n%3==0) or (not oak and n%2==0):
                        foliage.merge(BATCH[(species,batch)],transform); placements.append((batch,tuple(loc)))
    # Broad root flare; short tapered roots keep the silhouette grounded.
    for i in range(5):
        a=i*math.tau/5+rng.uniform(-.15,.15); d=Vector((math.cos(a),math.sin(a),0)); L=rng.uniform(.65,1.0) if oak else rng.uniform(.35,.55)
        wood.tube(bark,[(d.x*.12,d.y*.12,radii[0]*.8),(d.x*L*.5,d.y*L*.5,.10),(d.x*L,d.y*L,.015)],[radii[0]*.45,radii[0]*.30,.012],6)
    return wood,foliage

def collection(name):
    c=bpy.data.collections.new(name); bpy.context.scene.collection.children.link(c); return c

def export(name,objs):
    bpy.ops.object.select_all(action='DESELECT')
    for o in objs:o.select_set(True)
    bpy.context.view_layer.objects.active=objs[0]
    bpy.ops.export_scene.gltf(filepath=str(OUT/(name+'.glb')),export_format='GLB',use_selection=True,export_materials='EXPORT')

allparts=[]; showcase=[]
for species in ('mesquite','oak'):
    for i in range(3):
        name=f'{species}_foliage_batch_{i+1:02}'; c=collection(name); objs=BATCH[(species,i)].objects(name,c)
        export(name,objs)
        # Batch assets are available in source, hidden in the assembly view.
        for o in objs:o.hide_render=True; o.hide_viewport=True
    for i in range(2):
        wood,foliage=tree(species,i); name=f'{species}_tree_{i+1:02}'
        wc=collection(f'{species}_base_{i+1:02}'); wo=wood.objects(wc.name,wc)
        fc=collection(f'{species}_crown_{i+1:02}'); fo=foliage.objects(fc.name,fc)
        export(f'{species}_base_{i+1:02}',wo); export(f'{species}_crown_{i+1:02}',fo); export(name,wo+fo)
        # Variant 02 sits aside in the Blender editing scene.
        x=(-5 if species=='mesquite' else 5)+(0 if i==0 else 22)
        for o in wo+fo:o.location.x=x
        allparts.extend(wo+fo)
        if i==0:showcase.extend(wo+fo)
# Save editable parts before adding render-only elements.
bpy.ops.wm.save_as_mainfile(filepath=str(OUT/'trees.blend'))
for o in allparts:
    if o not in showcase:o.hide_render=True
floor=material('Preview floor',(.41,.40,.34))
bpy.ops.mesh.primitive_plane_add(size=150,location=(0,0,-.03)); bpy.context.object.data.materials.append(floor)
bpy.ops.object.light_add(type='AREA',location=(-10,-14,24)); bpy.context.object.data.energy=4000; bpy.context.object.data.size=14
bpy.ops.object.light_add(type='AREA',location=(15,7,19)); bpy.context.object.data.energy=2600; bpy.context.object.data.size=14
bpy.ops.object.camera_add(location=(21,-36,15)); cam=bpy.context.object
cam.rotation_euler=(Vector((1,0,3.6))-cam.location).to_track_quat('-Z','Y').to_euler(); cam.data.type='ORTHO'; cam.data.ortho_scale=29
scene=bpy.context.scene; scene.camera=cam; scene.render.engine='CYCLES'; scene.cycles.samples=24
scene.world.color=(.42,.42,.42); scene.render.resolution_x=1600; scene.render.resolution_y=900; scene.render.resolution_percentage=100
scene.render.image_settings.file_format='PNG'; scene.render.filepath=str(OUT/'preview.png'); bpy.ops.render.render(write_still=True)
