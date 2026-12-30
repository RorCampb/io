"""Map construction for Village Life. Coordinates are relative to the market block."""
import base64
import json
import math
import random
import struct
from pathlib import Path

from build_district import Mesh
from build_hillside_village import save_road
import village_buildings

ROOT = Path(__file__).resolve().parents[1] / 'assets/dungeon'
ORIGIN = (256,192)
CHURCHES = [('ember',32,52), ('tide',-32,52)]


def smooth(t):
    t = max(0,min(1,t))
    return t*t*(3-2*t)


def hills(x,y):
    return (10 + 3.4*math.sin((y-20)/24) + 2.8*math.sin(x/27)*math.cos(y/31)
            + 2.1*math.cos((x+y)/28) + 1.1*math.sin((x-2*y)/26))


def landscape(scene, blocks):
    cottages = [(name+'-west',x+8,y+22,90) for name,x,y,_ in blocks]
    cottages += [(name+'-east',x+56,y+44,-90) for name,x,y,_ in blocks]
    pads = [(x,y,6,8) for _,x,y,_ in cottages] + [(x,y,14,12) for _,x,y in CHURCHES]
    # Roads follow the same two triangles as the physical surface, even on crests.
    roads = [(-48,112,30,34),(-48,48,94,98)]
    for name,x,y,_ in blocks:
        roads.extend([(x+12,x+18,y+20,y+24),(x+46,x+52,y+42,y+46),
                      (x+16,x+20,y+20,y+32),(x+46,x+50,y+32,y+46),
                      (x+28,x+36,y+24,y+36)])
        if name in ('market','west'):
            roads.extend([(x+30,x+34,10,42),(x+30,x+34,62,96),(x+20,x+44,38,42)])
    def paved(x,y,margin=0):
        return any(a-margin<=x<=b+margin and c-margin<=y<=d+margin for a,b,c,d in roads)
    scene['dimensions'][2] = 48
    t = scene['terrain']
    w, h, heights = t['width'], t['depth'], t['heights']
    assert t['spacing']==2
    shoulders = []
    for j in range(h):
        for i in range(w):
            x,y = i*2-ORIGIN[0],j*2-ORIGIN[1]
            z = hills(x,y)
            # Overlapping falloffs must never deform a neighbor's floor. Blend
            # between pads by distance, with an exact plateau inside each one.
            value, weight = z, 1.
            near_pad = False
            for u,v,a,b in pads:
                distance = math.hypot(max(0,abs(x-u)-a),max(0,abs(y-v)-b))
                if distance == 0:
                    value, weight = hills(u,v), 1.
                    break
                if distance < 16:
                    near_pad = True
                    influence = smooth(1-distance/16) / smooth(distance/16)
                    value += hills(u,v)*influence
                    weight += influence
            else:
                if near_pad:
                    shoulders.append(j*w+i)
            z = value/weight
            # Preserve the seam to the existing distant terrain skirt.
            k = j*w+i
            edge = min(i,j,w-1-i,h-1-j)
            heights[k] = round(heights[k]+(z-heights[k])*smooth(edge/28),6)
    # Round off abrupt shoulders between adjacent buildings while pinning floors.
    for _ in range(24):
        surface = heights.copy()
        for k in shoulders:
            heights[k] = round((surface[k-1]+surface[k+1]+surface[k-w]+surface[k+w]
                                + 4*surface[k])/8, 6)
    ground = ROOT / 'village-hills.gltf'
    road = Mesh()
    xyz, normals, uv, indices = (bytearray() for _ in range(4))
    for j in range(h):
        for i in range(w):
            x,y,k = 2*i,2*j,j*w+i
            xyz.extend(struct.pack('<3f',x,heights[k],-y))
            dx = heights[k-(i>0)]-heights[k+(i<w-1)]
            dy = heights[k-w*(j>0)]-heights[k+w*(j<h-1)]
            length = math.hypot(dx,dy,4)
            normals.extend(struct.pack('<3f',dx/length,4/length,-dy/length))
            uv.extend(struct.pack('<2f',i/(w-1),j/(h-1)))
            if i+1==w or j+1==h:
                continue
            indices.extend(struct.pack('<6I',k,k+1,k+w+1,k,k+w+1,k+w))
            if paved(x+1-ORIGIN[0],y+1-ORIGIN[1]):
                a,b,c,d = [(x+u,y+v,heights[k+offset]+.022)
                           for u,v,offset in [(0,0,0),(2,0,1),(2,2,w+1),(0,2,w)]]
                road.triangle(a,b,c,(1,1,1))
                road.triangle(a,c,d,(1,1,1))
    save_road(road, ROOT / 'village-lanes.gltf')
    # Share the hillside grass texture. Indexed vertices allow smooth normals at grid edges.
    source = json.loads((ROOT/'hillside-village-ground.gltf').read_text())
    source['meshes'][0]['primitives'] = [dict(attributes=dict(POSITION=0,NORMAL=1,TEXCOORD_0=2),
                                             indices=3,material=0)]
    source['bufferViews'],source['accessors'] = [],[]
    data = bytearray()
    for i,(chunk,kind) in enumerate([(xyz,'VEC3'),(normals,'VEC3'),(uv,'VEC2'),(indices,'SCALAR')]):
        source['bufferViews'].append(dict(buffer=0,byteOffset=len(data),byteLength=len(chunk)))
        source['accessors'].append(dict(bufferView=i,componentType=5125 if i==3 else 5126,
                                        count=len(chunk)//4 if i==3 else w*h,type=kind))
        data.extend(chunk)
    source['accessors'][0].update(min=[0,min(heights),-2*(h-1)],max=[2*(w-1),max(heights),0])
    source['buffers'] = [dict(byteLength=len(data),uri='data:application/octet-stream;base64,'+
                              base64.b64encode(data).decode())]
    ground.write_text(json.dumps(source,separators=(',',':'))+'\n')

    def keep(item):
        name = item['name']
        if 'villager-' in name:
            return int(name[-2:]) <= 10
        if 'foliage' not in item:
            return name in ('hero','terrain','horizon-ground','paving')
        g = item['foliage']
        x,y,_ = item['position']
        n,step = g['grid_size'],g['spacing']
        margin = step*.74
        if -96<=x-256<=128 and -32<=y-192<=128:
            for k in range(n*n):
                a,b = x-ORIGIN[0]+(k%n+.5)*step,y-ORIGIN[1]+(k//n+.5)*step
                if paved(a,b,margin) or any(abs(a-u)<c+margin and abs(b-v)<d+margin for u,v,c,d in pads):
                    g['mask'][k//32] &= ~(1<<(k%32))
        return any(g['mask'])

    scene['items'] = [i for i in scene['items'] if keep(i)]
    scene['assets'] = [a for a in scene['assets'] if a.get('vegetation') or
                       a['name'] in ('terrain','road','horizon-ground','tree','stall-gold','stall-red')]
    for a in scene['assets']:
        if a['name'] in ('terrain','road'):
            a['file'] = ground.name if a['name']=='terrain' else 'village-lanes.gltf'
    scene['packages'].append(dict(namespace='stone',file='../sandstone-kit/stone/package.json'))
    for name in village_buildings.build(ROOT):
        scene['assets'].append(dict(name=name,file=name+'.gltf'))
    return cottages


def build(scene, point, cottages, blocks, vendors):
    homes = {}
    lights = scene['lighting']['lights']
    del lights[1:]
    def add(name,asset,position,scale=(1,1,1),yaw=0,size=None,offset=None,tint=None):
        item = dict(name=name,asset=asset,position=position,scale=scale,yaw_degrees=yaw)
        if size:
            item.update(physics_body=dict(type='static'),collider=dict(
                shape=dict(type='box',half_extents=[s/2 for s in size]),
                offset=offset or [0,0,size[2]/2]))
        if tint:
            item['tint'] = tint
        scene['items'].append(item)

    def building(name,x,y,yaw,church):
        ox,oy,z = point(x,y)
        c,s = round(math.cos(math.radians(yaw))),round(math.sin(math.radians(yaw)))
        def pos(u,v,h=0):
            return [ox+c*u-s*v,oy+s*u+c*v,z+h]
        def part(key,asset,u,v,h=0,scale=(1,1,1),angle=0,**kwargs):
            add(name+'-'+key,asset,pos(u,v,h),scale,yaw+angle,**kwargs)
        def light(u,v,h,color,radius):
            lights.append(dict(id=len(lights)+1,type='point',position=pos(u,v,h),
                               color=color,range=radius,intensity=2.25))
        w,d,height = (24,20,7) if church else (12,8,4)
        def wall(key,u,v,width,angle=0):
            part(key,'stone/wall-large-block',u,v,0,(width/4,1,height/4),angle,size=(width,.5,height))
        def arch(key,u,v,width,angle=0):
            kind = ('pointed' if name=='ember' else 'round') if church else 'segmental'
            part(key,'stone/arch-'+kind,u,v,0,(width/4,.8,height/4),angle,
                 size=(width*.625,.8,height*.28),offset=(0,0,height*.86))
            # The two solid legs leave a continuous walkable gap beneath the header.
            for side in (-1,1):
                a = side*width*.40625
                du,dv = (0,a) if angle else (a,0)
                r = width*.1875
                part(key+'-post'+str(side),'stone/column-square',u+du,v+dv,0,
                     ((r-.04)/1.5,.62,(height-.04)/4),angle,size=(r,.8,height))
        for side in (-1,1):
            label = str(side)
            if church:
                for end in (-1,1):
                    wall(f'flank{side}-{end}',side*w/2,end*7,6,90)
                arch('side'+label,side*w/2,0,8,90)
                wall('apse'+label,side*8,d/2,8)
                arch('arcade'+label,side*8,-d/2,8)
                for i in (-1,1):
                    part(f'buttress{side}-{i}','stone/column-octagonal',side*12,i*9.85,
                         0,(.94,.94,height/4),size=(1.32,1.32,height))
                for row in range(6):
                    for i in range(4):
                        # Low backless seats are scenery so agents can reach every slot.
                        part(f'pew{side}-{row}-{i}','oak-bench',side*(2+i*2),-7+row*2)
                light(side*6,3,4,(1,.61,.30) if name=='ember' else (.43,.78,1),10)
            else:
                wall('flank'+label,side*6,0,8,90)
                wall('front'+label,4*side,-4,4)
                wall('rear'+label,3*side,4,6)
        arch('door',0,-d/2,8 if church else 4)
        style = name if church else 'cottage'
        part('fittings',style+'-fittings',0,0)
        part('roof',style+'-roof',0,0,height,
             size=(w+.5,d+.5,.32))
        if church:
            arch('rear',0,d/2,8)
            part('lectern','oak-table',0,5.0,size=(1.92,.93,.85))
        else:
            # Passable seat tops and mattresses let the motor reach the
            # pose anchor. Keep the headboards, table and hearth solid.
            part('table','oak-table',3,0,scale=(1.84,1,1),size=(3.54,.94,.84))
            homes[name] = []
            for k,(u,side) in enumerate([(1.8,1),(3.4,1),(5.0,1),(2.25,-1),(3.95,-1)]):
                b = -u
                part(f'bed-{k}','oak-bed',b,side*2.25,angle=0 if side>0 else 180,
                     size=(1.5,.14,.93),offset=(0,1.13,.465))
                part(f'seat-{k}','oak-bench',u,side*1.06,scale=(.68,1.25,1))
                homes[name].append(dict(house=name,seat=pos(u,side*1.06),table=pos(u,0),
                                        porch=pos(0,-5.25),aisle=pos(.2,side*2.96),
                                        behind=pos(u,side*3),bed=pos(b,side*2.25),foot=pos(b,side*.55)))
            # Leave the full rear navigation row clear even with all seats occupied.
            part('fireplace','hearth',0,3.7,scale=(1,.42,1),size=(2.32,.56,4))
            part('flames','hearth-flame',0,3.7,scale=(1,.42,1))
            light(0,3.14,.9,(1,.41,.105),6)
    for name,x,y,yaw in cottages:
        building(name,x,y,yaw,False)
    for name,x,y in CHURCHES:
        building(name,x,y,0,True)

    for i,(name,_,(x,y),(a,b),_,_) in enumerate(vendors):
        # Canopy and counter stand between the merchant and the customer.
        center = point((x+a)/2,(y+b)/2)
        center[2] -= .09
        add('stall-'+name,'stall-gold' if i%2 else 'stall-red',center,
            (.85,.74,1),90 if x!=a else 0,size=(2.38,1.04,1.24))
    rng = random.Random(53)
    for name,x,y,_ in blocks:
        for j,(u,v) in enumerate([(11,9),(49,12),(12,52),(52,55),(21,19),(40,35)]):
            scale = rng.uniform(.85,1.47)
            p = point(x+u,y+v)
            p[2] -= .24
            add(f'{name}-tree{j}','tree',p,[scale]*3,rng.randrange(360),size=(.5,.5,3))
    for i in range(175):
        x,y = rng.randrange(-172,213),rng.randrange(-120,220)
        if -68<x<134 and -6<y<134:
            continue
        p = point(x,y)
        p[2] -= .22
        scale = rng.uniform(1,2.5)
        add(f'wood-{i}','tree',p,[scale]*3,rng.randrange(360))
    return homes
