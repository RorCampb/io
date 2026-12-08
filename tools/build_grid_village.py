#!/usr/bin/env python3
"""Create a nine-home village on a copy of the hillside's 576 x 512 map."""
import copy
import hashlib
import json
import math
import shutil
from pathlib import Path

from build_district import Mesh
from build_hillside_village import OFFSET_X, OFFSET_Y, sampled_height, save_road, write_scene
from bake_hillside_grass import bake

ROOT = Path(__file__).resolve().parents[1]
DIR = ROOT / 'assets/dungeon'
SOURCE = DIR / 'hillside-village.json'
SCENE = DIR / 'grid-village.json'
GROUND = DIR / 'grid-village-ground.gltf'
TEXTURE = DIR / 'grid-village-grass-bake.png'
ROAD = DIR / 'grid-village-road.gltf'
HOMES_X = (264, 288, 312)
HOMES_Y = (232, 256, 280)
LANES_Y = tuple(y - 8 for y in HOMES_Y)
REGION = (248, 328, 215, 289)


def height(x, y):
    return sampled_height(x - OFFSET_X, y - OFFSET_Y)


def feet(x, y):
    # Highest point under the character's footprint on the triangulated terrain.
    lo_x, hi_x, lo_y, hi_y = x-.35, x+.35, y-.35, y+.35
    samples = []
    for ix in range(math.floor(lo_x/2), math.floor(hi_x/2)+1):
        for iy in range(math.floor(lo_y/2), math.floor(hi_y/2)+1):
            a,b=max(lo_x,2*ix),min(hi_x,2*ix+2)
            c,d=max(lo_y,2*iy),min(hi_y,2*iy+2)
            points=((a,c),(a,d),(b,c),(b,d),(a,a+2*(iy-ix)),(b,b+2*(iy-ix)),
                    (c-2*(iy-ix),c),(d-2*(iy-ix),d))
            samples.extend(height(px,py) for px,py in points if a<=px<=b and c<=py<=d)
    return max(samples)


def road(x, y, margin=0):
    def rect(x0,x1,y0,y1):
        return x0-margin <= x <= x1+margin and y0-margin <= y <= y1+margin
    # Three lanes, a western connector, and short walks to each front door.
    return (any(rect(254, 322, ly-2.5, ly+2.5) for ly in LANES_Y)
            or rect(253, 258, LANES_Y[0]-2.5, LANES_Y[-1]+2.5)
            or any(rect(hx-1.8,hx+.2,hy-8,hy-2.8) for hx in HOMES_X for hy in HOMES_Y))


def occupied(x, y, margin=0):
    return road(x,y,margin) or any(abs(x-hx)<5+margin and abs(y-hy)<4+margin
                                     for hx in HOMES_X for hy in HOMES_Y)


def main():
    scene = json.loads(SOURCE.read_text())
    source_items = scene['items']
    hero = copy.deepcopy(next(i for i in source_items if i['name'] == 'hero'))
    villager = copy.deepcopy(next(i for i in source_items if i['name'] == 'villager-01'))
    scene['items'] = [i for i in source_items if i['name'] in ('terrain','horizon-ground')
                      or i['name'].startswith('outskirts-tree-') or 'foliage' in i]
    # Replace all pre-existing grass cells in and touching the new village area.
    x0,x1,y0,y1=REGION
    for item in scene['items']:
        grid=item.get('foliage')
        if not grid:
            continue
        ox,oy=item['position'][:2]
        n,spacing=grid['grid_size'],grid['spacing']
        if ox>x1+spacing or ox+32<x0-spacing or oy>y1+spacing or oy+32<y0-spacing:
            continue
        for cell in range(n*n):
            x=ox+(cell%n+.5)*spacing; y=oy+(cell//n+.5)*spacing
            if x0-spacing <= x <= x1+spacing and y0-spacing <= y <= y1+spacing:
                grid['mask'][cell//32] &= ~(1 << (cell%32))
    scene['items'] = [i for i in scene['items'] if 'foliage' not in i or any(i['foliage']['mask'])]
    # Refill the surrounding lawn, excluding buildings and paths.
    for by in range((y0//32)*32, y1, 32):
        for bx in range((x0//32)*32, x1, 32):
            mask=[0]*8
            for cy in range(16):
                for cx in range(16):
                    x,y=bx+2*cx+1,by+2*cy+1
                    if x0<=x<=x1 and y0<=y<=y1 and not occupied(x,y,1.3):
                        cell=cy*16+cx; mask[cell//32] |= 1 << (cell%32)
            if any(mask):
                name=f'grid-lawn-{bx}-{by}'
                seed=int.from_bytes(hashlib.sha256(name.encode()).digest()[:8],'little')
                scene['items'].append(dict(name=name,appearance='breeze-grass-cluster-lod',position=[bx,by,0],
                    foliage=dict(seed=seed,spacing=2,grid_size=16,mask=mask,jitter=.1,random_yaw=False,
                                 yaw_steps=4,instance_scale=[1,1,1],scale_variation=0)))
    for asset in scene['assets']:
        if asset['name']=='terrain': asset['file']=GROUND.name
        if asset['name']=='road': asset['file']=ROAD.name
    scene['assets'].append(dict(name='wooden-lantern',file='../medieval-kit/wooden-lantern.gltf'))
    # Build paths over exactly the same terrain triangles as the heightfield.
    mesh=Mesh()
    for y in range(218, 278):
        for x in range(251, 324):
            if not road(x+.5,y+.5): continue
            points=[(px,py,height(px,py)+.025) for px,py in ((x,y),(x+1,y),(x+1,y+1),(x,y+1))]
            mesh.triangle(points[0],points[1],points[2],(1,1,1))
            mesh.triangle(points[0],points[2],points[3],(1,1,1))
    save_road(mesh,ROAD)
    scene['items'].append(dict(name='paving',asset='road',position=[0,0,0]))
    house_types=('house-plaster','house-stone','house-cottage')
    for row,y in enumerate(HOMES_Y):
        for col,x in enumerate(HOMES_X):
            scene['items'].append(dict(name=f'home-{row+1}-{col+1}',asset=house_types[(row+col)%3],
                position=[x,y,height(x,y)],physics_body={'type':'static'},
                collider={'shape':{'type':'box','half_extents':[3.5,3,2]},'offset':[0,0,2]}))
    # Match the sun direction used for the house study, then tune exposure
    # against the engine's renderer rather than the Blender preview.
    scene['lighting']['ambient'] = [.16, .17, .19]
    sun = scene['lighting']['lights'][0]
    sun.update(direction=[-.614, -.086, .785], intensity=.95)
    scene['lighting']['lights'] = [sun]
    for row,y in enumerate(LANES_Y):
        for col,x in enumerate((276,300)):
            py=y-3.5; z=height(x,py)
            scene['items'].append(dict(name=f'lantern-{row+1}-{col+1}',asset='wooden-lantern',
                position=[x,py,z],physics_body={'type':'static'},
                collider={'shape':{'type':'box','half_extents':[.16,.16,1.7]},'offset':[0,0,1.7]}))
            scene['lighting']['lights'].append(dict(id=2+row*2+col,type='point',
                position=[x+.72,py,z+2.85],range=8,color=[1,.55,.25],intensity=1.4))
    hero['position']=[288,248,feet(288,248)]
    scene['items'].append(hero)
    scene['camera']['target']=[288,248,feet(288,248)+1.33]
    nav=scene['traversal']['navigation']
    nav['domain']=dict(origin=[248,215,0],size=[80,74],cell_size=1.0)
    nav['agents']=[]
    for row,y in enumerate(LANES_Y):
        for side in range(2):
            x=262 if side==0 else 314
            gx=314 if side==0 else 262
            route_y=y + (-.85 if side==0 else .85)
            name=f'grid-villager-{row+1}-{side+1}'
            actor=copy.deepcopy(villager)
            actor.update(name=name,position=[x,route_y,feet(x,route_y)])
            scene['items'].append(actor)
            nav['agents'].append(dict(item=name,goal=[gx,route_y,feet(gx,route_y)],locomotion_profile='villager',
                can_crouch=True,on_arrival=dict(type='patrol',points=[[x,route_y,feet(x,route_y)],
                                                                    [gx,route_y,feet(gx,route_y)]])))
    # A separate bake reflects the new lawn, without changing the original scene.
    shutil.copyfile(DIR / 'hillside-village-ground.gltf',GROUND)
    bake(scene,ground=GROUND,texture=TEXTURE)
    write_scene(SCENE,scene)
    # An opt-in scene demonstrates the composed plugin. Crossing eastward into
    # the marked region fades to dusk; leaving it returns to the daylight preset.
    scene['traversal']['lighting'] = dict(presets=[
        dict(id=1, duration_seconds=5, ambient=[.16,.17,.19],
             sun=dict(id=1,direction=[-.614,-.086,.785],color=[1,.95,.88],intensity=.95),local_light_scale=1),
        dict(id=2, duration_seconds=5, ambient=[.065,.075,.12],
             sun=dict(id=1,direction=[-.8,-.15,.3],color=[1,.57,.35],intensity=.4),local_light_scale=2),
        ], regions=[dict(min=[300,218,-100],max=[330,289,100],enter=2,exit=1)])
    demo = DIR / 'grid-village-lighting-demo.json'
    write_scene(demo,scene)
    print(f'Wrote {SCENE.relative_to(ROOT)} and {demo.relative_to(ROOT)}: 9 houses, 6 lanterns, {len(nav["agents"])} residents')

if __name__=='__main__':
    main()
