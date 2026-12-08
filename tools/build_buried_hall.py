"""Generate the walkable Buried Hall scene. Only the Python standard library is needed."""
import base64
import json
import math
import random
import struct
from pathlib import Path

from build_dungeon import scene as entry
from build_weapon_demo import sword_asset, sword_combat

HERE = Path(__file__).resolve().parents[1] / 'assets/dungeon'
rng = random.Random(413)
# The free camera starts at 45 degrees. Keep the entrance and ramp on its W axis.
def world(x, y, z):
    return [round((x+y)/math.sqrt(2), 7), round((y-x)/math.sqrt(2), 7), z]


def rotation(yaw, tilt):
    a, b = math.radians(yaw-45)/2, tilt/2
    return [math.cos(a)*math.sin(b), math.sin(a)*math.sin(b),
            math.sin(a)*math.cos(b), math.cos(a)*math.cos(b)]


level = entry()
hero = level['items'][-1]
hero.update(position=world(0, 15, 0), yaw_degrees=-45)
level['camera'].pop('rigs')
level['camera'].update(target=world(0, 15, 1.33), zoom=6, render_distance=100)
level['camera']['projection']['vertical_fov_degrees'] = 67
level['camera']['orbit']['max_distance'] = 14
level.update(origin=[160,160,96], dimensions=[320,320,128], palm_light=True, interiors=[], portals=[], items=[hero])
level['packages'] = [dict(namespace='mixamo', file='../weapon-animations/package.json'),
                     dict(namespace='stone', file='../sandstone-kit/stone/package.json')]
level['traversal']['combat'] = sword_combat()
level['assets'] = [dict(name='solid', builtin='box'),
                   dict(name='deck', file='buried-hall-deck.gltf'),
                   dict(name='ramp', file='buried-hall-ramp.gltf'),
                   dict(name='tree', file='../villages/tree.gltf'),
                   dict(name='grass', file='../villages/breeze-grass-patch-0.gltf',
                        vegetation=True, casts_shadows=False),
                   dict(name='lantern', file='../medieval-kit/wooden-lantern.gltf'),
                   sword_asset()]
items = level['items']
day = [.21,.24,.28]
# Inside the hall only direct lighting and emission contribute.
underground = [0,0,0]
sun = dict(id=1, direction=world(-.7,.42,1), color=[1,.91,.76], intensity=1.15)
lights = [dict(type='directional', casts_shadows=True, **sun)]
level['lighting'] = dict(ambient=day, lights=lights)

EARTH = [.14,.205,.095]
ROCK = [.19,.245,.24]
SHALE = [.085,.118,.136]
BRASS = [.56,.30,.088]


def add(name, asset, xyz, scale=(1,1,1), yaw=0, tint=None, bounds=None, tilt=0):
    obj = dict(name=name, asset=asset, position=world(*xyz), scale=scale)
    if tilt:
        obj['rotation_xyzw'] = rotation(yaw, tilt)
    else:
        obj['yaw_degrees'] = yaw-45
    if tint:
        obj['tint'] = tint
    if bounds:
        size, offset = bounds
        obj['physics_body'] = dict(type='static')
        obj['collider'] = dict(shape=dict(type='box', half_extents=[s/2 for s in size]), offset=offset)
    items.append(obj)


def deck_mesh(name, rows):
    """Unit slab with a subdivided top, keeping one collider beneath each continuous floor."""
    # Author XY in the ground plane and convert to glTF's +Y up.
    n = 16
    verts = [(i/n,1.,-j/rows) for j in range(rows+1) for i in range(n+1)]
    indices = []
    for j in range(rows):
        for i in range(n):
            a = j*(n+1)+i
            indices.extend([a,a+1,a+n+2, a,a+n+2,a+n+1])
    # Close the underside and the perimeter with independent vertices for hard edges.
    corners = [(0,0,0),(1,0,0),(1,0,-1),(0,0,-1)]
    for quad in [corners[::-1]] + [[a,b,(b[0],1,b[2]),(a[0],1,a[2])]
                                    for a,b in zip(corners,corners[1:]+corners[:1])]:
        a = len(verts)
        verts.extend(quad)
        indices.extend([a,a+1,a+2,a,a+2,a+3])
    pos = b''.join(struct.pack('<3f', *v) for v in verts)
    triangles = struct.pack('<%dH' % len(indices), *indices)
    data = pos + triangles
    mesh = dict(asset=dict(version='2.0'), scene=0, scenes=[dict(nodes=[0])], nodes=[dict(mesh=0)],
                meshes=[dict(primitives=[dict(attributes=dict(POSITION=0),indices=1)])],
                accessors=[dict(bufferView=0,componentType=5126,type='VEC3',count=len(verts),
                                min=[0,0,-1],max=[1,1,0]),
                           dict(bufferView=1,componentType=5123,type='SCALAR',count=len(indices))],
                bufferViews=[dict(buffer=0,byteLength=len(pos)),
                             dict(buffer=0,byteOffset=len(pos),byteLength=len(triangles))],
                buffers=[dict(byteLength=len(data),uri='data:application/octet-stream;base64,'+
                              base64.b64encode(data).decode())])
    (HERE/f'buried-hall-{name}.gltf').write_text(json.dumps(mesh)+'\n')


def box(name, x, y, z, w, d, h, tint=SHALE, physical=True, tilt=0, asset='solid'):
    # Centered footprint (tilted boxes start at y), bottom elevation. The builtin cube has its origin at a corner.
    size = [w,d,h]
    bounds = (size,[s/2 for s in size]) if physical else None
    add(name,asset,(x-w/2,y if tilt else y-d/2,z),size,
        tint=tint,bounds=bounds,tilt=tilt)


def wall(name, x, y, z, width, height, yaw=0, brick=False, depth=.5, footing=0):
    key = 'stone/wall-brick' if brick else 'stone/wall-large-block'
    # A buried foot extends only the mesh. Keep the top and collider fixed.
    add(name,key,(x,y,z-footing),(width/4,depth/.5,(height+footing)/4),yaw,
        bounds=([width,depth,height],[0,0,height/2+footing]))


def column(name, kind, x, y, z, height, width=1.5):
    add(name,'stone/column-'+kind,(x,y,z),(width/1.5,width/1.5,height/4),
        bounds=([width,width,height],[0,0,height/2]))


def gate(name, y, z, kind='round', height=4, width=4, depth=1, x=0, yaw=0, footing=0):
    # Local jamb colliders fill the arch legs, with their visual boxes
    # recessed to avoid coplanar surfaces on either face of the portal.
    add(name, 'stone/arch-'+kind, (x,y,z-footing), (width/4,depth,(height+footing)/4), yaw,
        bounds=([width*.625,depth,height*.28],[0,0,height*.86+footing]))
    inset = .04
    size = (width*.1875,depth,height)
    c, s = math.cos(math.radians(yaw)), math.sin(math.radians(yaw))
    for side in (-1,1):
        u, v = side*width*.40625-size[0]/2+inset, -depth/2+inset
        corner = (x+c*u-s*v, y+s*u+c*v, z+inset)
        add(f'{name}-jamb-{side}', 'solid', corner, [n-2*inset for n in size], yaw,
            tint=SHALE, bounds=(size,[n/2-inset for n in size]))


def paving(name, x, y, z, w=4, length=4, tint=None):
    # A horizontal masonry skin sits on a continuous load-bearing slab.
    add(name,'stone/wall-large-block',(x,y-length/2,z-.085),
        (w/4,.34,length/4),tint=tint,tilt=-math.pi/2)


def light(x,y,z,color,power,radius,direction=None):
    lamp = dict(id=len(lights)+1, type='point', position=world(x,y,z),
                color=color, intensity=power, range=radius)
    if direction:
        lamp.update(type='spot',direction=world(*direction),inner_angle_degrees=18,outer_angle_degrees=34)
    lights.append(lamp)


def interior_ambient(y, z, half_extents, fade, tilt=0):
    lights.append(dict(id=len(lights)+1, type='ambient_box', position=world(0,y,z),
                       rotation_xyzw=rotation(0,tilt), half_extents=half_extents,
                       color=underground, fade=fade))


def lantern(name, side, x, y, z, radius=5.2, power=3.7):
    # The village lantern has a hook on local +X, with the emitter 2.85 m up.
    add(name,'lantern',(x,y,z),(.8,)*3,180 if side>0 else 0)
    light(x-side*.576,y,z+2.28,[1,.44,.135],power,radius)


# Above grade. Separate solid decks leave room for a second walkable surface below.
box('meadow',0,31,-.6,96,66,.6,EARTH,asset='deck')
box('soil-over-hall',0,-87,-.45,96,146,.45,EARTH,asset='deck')
bank_edge = 2.25
for side in (-1,1):
    # Terminate the soil inside the 0.5 m wall. An exposed edge at x = ±2
    # would share the masonry's plane for the full depth of the soil.
    box(f'bank-{side}',side*(48+bank_edge)/2,-8,-.45,48-bank_edge,12,.45,EARTH,asset='deck')
    box(f'ridge-{side}',47*side,-48,-.25,2,224,3,ROCK)
    box(f'boundary-{side}',0,-48+111*side,-.25,92,2,3,ROCK)
    for n in range(25):
        for flank in (True, False):
            h = rng.uniform(3,8)
            x,y = (side*47, -48+(n-12)*9) if flank else ((n-12)*3.75,-48+side*111)
            box(f'bluff-{side}-{n}-{flank}',x,y,0,3.8 if flank else 4.3,
                9.2 if flank else 4.7,h,[.12+h*.01,.16+h*.01,.16+h*.01])
    for n in range(37):
        x,y = side*rng.uniform(8,43), rng.uniform(-154,58)
        s = rng.uniform(1.1,2.2)
        add(f'grove-{side}-{n}','tree',(x,y,0),(s,)*3,rng.uniform(0,360),
            bounds=([.5*s,.5*s,3],[0,0,1.5]))
    for n in range(95):
        x,y = side*rng.uniform(4.5,43), rng.uniform(-152,56)
        add(f'grass-{side}-{n}','grass',(x,y,.012),(1.6,1.6,1.15),rng.randrange(4)*90)
    for n in range(6):
        column(f'procession-{side}-{n}','tapered',side*3.6,3+n*6,0,4 if n<2 else 1.4+n*.35)
    for n in range(3):
        wall(f'wing-{side}-{n}',side*(4+4*n),-.5,0,4,4-n,depth=1)
    lantern(f'entry-lamp-{side}',side,side*2.38,.32,0)
for n in range(9):
    paving(f'causeway-{n}',0,2+4*n,.022,tint=[.73,.74,.7])
gate('only-entrance',-.5,0,'round')
paving('threshold',0,-1,.022,2.5,2)
for side in (-1,1):
    wall(f'threshold-{side}',side*1.75,-1.5,0,1,4,90)
box('portal-cap',0,-1,3.85,5,2.25,.55,ROCK)
box('portal-band',0,-1,4.4,4.6,2,.14,BRASS)

# A single sloped collider provides uninterrupted walking support in either direction.
# Extend its lower end into the landing to support the character's leading edge.
pitch = math.atan(.4)
sine, cosine = math.sin(pitch), math.cos(pitch)
box('descent',0,-53+.4*sine,-20.4-.4*cosine,4,51/cosine,.4,ROCK,tilt=pitch,asset='ramp')
for n in range(20):
    y, low = -3.25-n*2.5, -1-n
    # The stepped vault leaves 3.4 to 4.4 m of headroom above the sloped floor.
    for side in (-1,1):
        wall(f'descent-wall-{side}-{n}',side*2.25,y,low,2.5,4.55,90)
        box(f'guide-{side}-{n}',side*1.98,y-1.25,low+.25,.05,2.5/cosine,.07,BRASS,False,pitch)
    # Overlap the next riser vertically so no strip of sky can show through.
    box(f'vault-{n}',0,y,low+4.4,5,2.5,1.08,ROCK)
    if n in (1,7,14,19):
        side = 1 if n in (7,19) else -1
        lantern(f'passage-lamp-{n}',side,side*1.83,y,low+.45,3.65,1.55)

# Carry the center aisle continuously from the ramp to the altar. The side
# chambers only connect to this spine at the six narrow stone crossings.
floor = -20
pit_depth = 64
crossings = [(-84,'angled',12,7),(-104,'segmental',16,9),(-124,'corbel',12,6)]
bridge_width = 3.4
# Decks and sills own the floor plane. Terminate the trench liners below
# them and extend the masonry into the liners so no sky slit opens up.
liner_recess = .08
footing_depth = 2*liner_recess
box('foundation',0,-104,floor-1,20,104,1,asset='deck')
# Join both trench liners under the full width of the nave. Extend the
# plinth into the slab, end walls and base to seal oblique camera rays.
box('trench-base',0,-104,floor-pit_depth-1,55,76,1,[0,0,0],False)
box('aisle-plinth',0,-104,floor-pit_depth-.5,19.8,74,pit_depth-.45,physical=False)


def curb(name, x, y, w, d):
    # A low stone lip leaves the view open. Extend its blocker above jump
    # height because this traversal scene has no death or respawn mechanic.
    add(name,'solid',(x-w/2,y-d/2,floor),(w,d,.22),tint=ROCK,
        bounds=([w,d,1.2],[w/2,d/2,.6]))


def trench(side):
    # The wall shafts disappear into black well before the sealed base.
    bottom = floor-pit_depth
    name = f'trench-{side}'
    # Overlap the end walls into both shaft walls and the base. Even a thin
    # slit here exposes the sky when looking down the length of the trench.
    liner_height = pit_depth+.5-liner_recess
    box(name+'-outer',side*26,-104,bottom-.5,1,74,liner_height,physical=False)
    for y in (-68,-140):
        box(f'{name}-end-{y}',side*18,y,bottom-.5,19,1.6,
            liner_height-liner_recess/2,physical=False)
    edges = [(-68,-68)]
    edges.extend((y+bridge_width/2,y-bridge_width/2) for y,_,_,_ in crossings)
    edges.append((-140,-140))
    for (_,near),(far,_) in zip(edges,edges[1:]):
        curb(f'{name}-curb-{near}',side*9.86,(near+far)/2,.28,near-far)
    for y,_,_,_ in crossings:
        bridge = f'bridge-{side}-{y}'
        box(bridge,side*18,y,floor-.85,16,bridge_width,.85,asset='deck')
        for i in range(4):
            paving(f'{bridge}-flags-{i}',side*(12+i*4),y,floor+.008,4,bridge_width)
        for end in (-1,1):
            # Fill the wider arch threshold on both sides of the bridge.
            box(f'{bridge}-sill-{end}',side*25.5,y+end*2.1,floor-.85,1,.8,.85,ROCK)
            curb(f'{bridge}-rim-{end}',side*18,y+end*(bridge_width/2-.12),16,.24)
            # Stepped corbels narrow toward the middle of each span.
            for i in range(2):
                length = 3.6-1.4*i
                box(f'{bridge}-corbel-{end}-{i}',side*(18+end*(8-length/2)),
                    y,floor-1.65-.8*i,length,bridge_width-.35,.8,physical=False)


def chamber(name, x, y, width, length, height, aisle=None):
    box(name+'-roof',x,y,floor+height,width+1,length+.1,.65)
    width = aisle or width
    nx, ny = math.ceil(width/8), math.ceil(length/8)
    w, d = width/nx, length/ny
    for i in range(nx):
        for j in range(ny):
            paving(f'{name}-floor-{i}-{j}',x+(i+.5)*w-width/2,y+(j+.5)*d-length/2,
                   floor+.008,w,d,[.64,.68,.72])


chamber('foyer',0,-60,20,16,13)
chamber('nave',0,-104,52,72,17,aisle=20)
chamber('shrine',0,-148,28,16,13)
wall('landing-header',0,-52.5,floor+3.4,4,9.6,depth=1)
wall('sanctum-back',0,-156,floor,28,13,depth=1)
for y, kind in [(-68,'round'),(-140,'pointed')]:
    gate(f'great-arch-{y}',y,floor,kind,13,16,2.4)
    wall(f'tympanum-{y}',0,y,floor+13,16,4,depth=1.6)
    for side in (-1,1):
        wall(f'crosswall-{y}-{side}',side*17,y,floor,18,17,depth=1.6,footing=footing_depth)

for side in (-1,1):
    trench(side)
    box(f'shrine-deck-{side}',side*12,-148,floor-1,4,16,1,asset='deck')
    wall(f'landing-return-{side}',side*6,-52.5,floor,8,13,depth=1)
    wall(f'foyer-wall-{side}',side*10,-60,floor,16,13,90,depth=1)
    wall(f'shrine-wall-{side}',side*14,-148,floor,16,13,90,depth=1)
    column(f'foyer-pier-{side}','stepped',side*6,-60,floor,13,3)
    column(f'shrine-pier-{side}','octagonal',side*8,-148,floor,13,3.5)
    lantern(f'foyer-lamp-{side}',side,side*4.25,-60,floor,6,2)
    # Leave three unobstructed cross aisles between the four ranks of piers.
    for y in (-75,-94,-114,-133):
        column(f'nave-pier-{side}-{y}','round',side*7,y,floor,17,4.8)
        box(f'shaft-{side}-{y}',side*19,y,floor-12,4.4,4.4,12,physical=False)
        box(f'deep-shaft-{side}-{y}',side*19,y,floor-pit_depth,
            4.4,4.4,pit_depth-12,[0,0,0],False)
        column(f'outer-pier-{side}-{y}','tapered',side*19,y,floor,17,4.4)
    for x in (7,19):
        box(f'architrave-{side}-{x}',side*x,-104,floor+15.35,5.1,70,1.65,ROCK)
    for y in (-74,-94,-114,-134):
        wall(f'nave-wall-{side}-{y}',side*26,y,floor,12,17,90,depth=1,footing=footing_depth)
    for y,kind,depth,height in crossings:
        name = f'crypt-{side}-{y}'
        gate(name+'-gate',y,floor,kind,6,8,1.6,side*26,90,footing=footing_depth)
        wall(name+'-header',side*26,y,floor+6,8,11,90,depth=1)
        center = side*(26+depth/2)
        box(name+'-deck',center,y,floor-1,depth,16,1,asset='deck')
        chamber(name,center,y,depth,16,height)
        for end in (-1,1):
            wall(f'{name}-return-{end}',center,y+end*8,floor,depth,height,depth=1)
        wall(name+'-back',side*(26+depth),y,floor,16,height,90,brick=True,depth=1)
        # Paired stone biers flank the route to each chamber's back wall.
        for end in (-1,1):
            x = center+side*1.5
            box(f'{name}-bier-{end}',x,y+end*4,floor,3.6,1.7,1.1,ROCK)
            box(f'{name}-lid-{end}',x,y+end*4,floor+1.1,3.9,2,.22)
        if (y == -104) == (side == 1):
            lantern(name+'-lamp',side,side*(25+depth),y,floor,5,1.6)

# Only a handful of landmarks break up the dark between the column bases.
for side,y in [(-1,-75),(1,-94),(-1,-114),(1,-133)]:
    lantern(f'aisle-lamp-{y}',side,side*4.35,y,floor,7.5,2.7)
for side,y in [(1,-84),(-1,-104),(1,-124)]:
    lantern(f'crypt-beacon-{y}',side,side*24.6,y+1.58,floor+.22,6,2.2)
box('altar-foot',0,-152,floor,7,3,.32,ROCK)
box('altar',0,-152,floor+.32,6,2.4,1.12)
box('altar-lip',0,-152,floor+1.44,6.3,2.7,.18,BRASS)
light(0,-151,floor+7,[1,.65,.25],4,11,(0,-.2,-1))

# Keep exterior daylight on the roof. The middle volume follows the slope,
# with its top inside the stepped vault. The deep volume ends below the soil.
interior_ambient(-2.15, 1.55, [2.15,2.15,2.35], .30)
interior_ambient(-9.25, -0.9, [2.22,7.5/cosine,2.45*cosine], .035, pitch)
interior_ambient(-81, -43.2, [44,79,42.8], .2)

# The weapon solver takes over the transform when the player pose is published.
add('sword','sword-mesh',(0,15,1.2),tint=[.85,.88,.95])

if __name__ == '__main__':
    deck_mesh('deck', 16)
    # Keep the long ramp's triangles close to square for low uphill views.
    deck_mesh('ramp', 216)
    path = HERE / 'buried-hall.json'
    path.write_text(json.dumps(level,indent=2)+'\n')
    print(path,len(items),'items',len(lights),'lights')
