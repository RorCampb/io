"""Populate the hillside market. All coordinates are sites, never patrol paths."""
import json
from pathlib import Path

import village_map

ROOT = Path(__file__).resolve().parents[1] / 'assets/dungeon'
scene = json.loads((ROOT / 'hillside-village.json').read_text())
terrain = scene['terrain']


def point(x, y):
    # Sites are on whole meters with a 2 m terrain grid. A ridge can run
    # through the middle of the footprint, above all four corner samples.
    # Include the grid crossings at the edges and center as well.
    x, y = x + 256, y + 192
    def sample(x, y):
        u, v = x / terrain['spacing'], y / terrain['spacing']
        w = terrain['width']
        i = int(v)*w + int(u)
        a, b, c, d = [terrain['heights'][i+k] for k in (0, 1, w+1, w)]
        u, v = u % 1, v % 1
        return a + u*(b-a) + v*(c-b) if u >= v else a + v*(d-a) + u*(c-d)
    return [x, y, round(max(sample(x+dx, y+dy) for dx in (-.35,0,.35) for dy in (-.35,0,.35)), 6)]


# Name, occupation, work spot, customer spot, spawn, sociability.
# Coordinates relative to the central block. Neighboring blocks are 64 m apart.
vendors = [
    ('Ada', 'baker', (21,27), (21,25), (21,27), 63),
    ('Bram', 'grower', (-22,37), (-22,39), (-22,37), 37),
    ('Lin', 'weaver', (84,41), (84,39), (84,41), 86),
    ('Nell', 'chandler', (43,21), (41,21), (43,21), 45),
    ('Otis', 'cooper', (-21,85), (-23,85), (-21,85), 67),
    ('Wren', 'herbalist', (21,91), (21,89), (21,91), 48),
]

# Names, workplaces, and favored gathering places are independent of daily routes.
blocks = [
    ('market', 0, 0, 'Kira Hale Ren Lotte Flint Tess Kit'),
    ('west', -64, 0, 'Moss Aster Della Rowan Maris Hugh Fern Emil'),
    ('east', 64, 0, 'Cora Esme Ansel Nia Felix Sol Opal Tomas Mae'),
    ('hill', -64, 64, 'Iris Vera Jory Linnet Basil Rhea Otto June Amos'),
    ('grove', 0, 64, 'Orrin Ivy Mara Leon Hazel Alia Wynn Ezra Lark'),
]
# Small clusters with a conversational distance between adjacent places.
areas = {
    'crossing': [(34,31),(36,31),(34,33),(36,33),(35,29)],
    'well': [(30,25),(28,25),(30,23),(28,23),(29,27)],
    'green': [(25,34),(27,34),(25,32),(27,32),(26,36)],
}
starts = [(34,31),(36,31),(25,34),(30,25),(28,25),(31,17),(29,32),(38,41),(24,21)]
jobs = [(16,27),(16,14),(16,40),(26,39),(17,48),(19,13),(18,36),(46,40),(46,14)]
cottages = village_map.landscape(scene, blocks)
homes = village_map.build(scene, point, cottages, blocks, vendors)
items = {i['name']: i for i in scene['items']}
traversal = scene['traversal']
nav = traversal['navigation']
nav['agents'] = []
for profile, speed in [(traversal, 2.0), (traversal['locomotion_profiles']['villager'], 1.6)]:
    profile['walk_speed'] = speed
    profile['clips']['walk'].update(clip='village_walk', speed=round(speed * .95 / 1.620324, 6))

life = traversal['village_life'] = dict(commons=[], residents=[], schedule=dict(
    morning_seconds=145, afternoon_seconds=120, gathering_seconds=150, sermon_seconds=40,
    overnight=dict(supper_seconds=200, night_seconds=65, sleep_clip='village_sleep'),
    talk_clip='village_talk', seated_clips=['village_sit','village_sit_2'],
    areas={}, temples=[dict(name='Ember', speaker='Seren', sermon=[
        "Friends, lift your eyes to the last light.",
        "The first flame was carried here by hand.",
        "One hand sheltered it against the wind.",
        "Another brought dry branches from the hill.",
        "No hearth is kept by one soul alone.",
        "Share your bread with the stranger.",
        "Carry a neighbor's burden on the road.",
        "May the flame keep you until dawn.",
    ]), dict(name='Tide', speaker='Mira', sermon=[
        "Listen for water beneath the stones.",
        "A spring does not choose who can drink.",
        "Our river once ran dry for a season.",
        "A traveler taught us to dig a well.",
        "We never learned the stranger's name.",
        "Give freely, even beyond these hills.",
        "What leaves one shore finds another.",
        "May the Tide carry you home.",
    ])]))
life['schedule']['dialogue'] = json.loads(Path(__file__).with_name('village_dialogue.json').read_text())
life['schedule']['small_talk'] = json.loads(Path(__file__).with_name('village_small_talk.json').read_text())
for name, x, y, _ in blocks:
    for area, spots in areas.items():
        ids = []
        for u, v in spots:
            ids.append(len(life['commons']))
            life['commons'].append(point(x+u, y+v))
        life['schedule']['areas'][name+'-'+area] = ids

# A central aisle with reserved places on either side. Assign by side of approach.
places = [(u,v) for v in range(55,44,-2) for u in (24,26,28,30,34,36,38,40)]
roster = []
for block, (name,x,y,names) in enumerate(blocks):
    local = [v for v in vendors if x <= v[2][0] < x+64 and y <= v[2][1] < y+64]
    group = local.copy()
    for k, person in enumerate(names.split()):
        u,v = jobs[k]
        a,b = starts[k]
        role = vendors[(k+block) % len(vendors)][1]
        group.append((person, role, (x+u,y+v), (x+u+(-2 if u>32 else 2),y+v),
                      (x+a,y+b), 42+(k*17+block*9)%54))
    if name == 'market':
        group.append(('Seren','priestess',(32,59),(32,57),(32,59),82))
    if name == 'west':
        group.append(('Mira','priestess',(-32,59),(-32,57),(-32,59),82))
    assert len(group)==10
    district = (2,1,3,4,5)[block]
    for k, (person,job,work,counter,start,social) in enumerate(group):
        vendor = k < len(local)
        item = (f'district-{district}-' if district!=1 else '') + f'villager-{k+1:02d}'
        items[item]['position'] = point(*start)
        if job=='priestess':
            items[item]['tint'] = [1.,.74,.34] if name == 'market' else [.34,.83,1.]
        elif vendor:
            items[item]['tint'] = [.86,.57,.38]
        nav['agents'].append(dict(item=item, goal=point(*work), locomotion_profile='villager'))
        circle = list(areas)
        favorites = [name+'-'+circle[j%3] for j in (k,k+1)]
        # A few regulars also connect neighboring blocks.
        if k==6:
            favorites.append(blocks[[1,3,0,4,0][block]][0]+'-crossing')
        profile = dict(item=item,name=person,job=job,counter=point(*counter),vendor=vendor,
                       sociability=social,diligence=80 if vendor else 24+k%4*7,hangouts=favorites)
        house = name + ('-west' if k < 5 else '-east')
        profile['home'] = homes[house][k % 5]
        life['residents'].append(profile)
        if job!='priestess':
            # Both traditions have established followers and a persuadable middle.
            ember = (17 + 37*k + 23*block) % 101
            tide = (33 + 59*k + 29*block) % 101
            profile['faiths'] = {
                'Ember': dict(devotion=ember, priestess_affinity=(71 + 13*k + 31*block) % 101),
                'Tide': dict(devotion=tide, priestess_affinity=(33 + 23*k + 19*block) % 101),
            }
            roster.append((work,profile))
for (_,profile), (u,v) in zip(sorted(roster,key=lambda r:r[0]),sorted(places),strict=True):
    for faith, offset in [('Ember',0), ('Tide',-64)]:
        profile['faiths'][faith]['service_spot'] = point(u+offset,v)

items['paving']['position'] = [0,0,0]
items['hero']['position'] = point(32,22)
scene['camera']['target'] = point(32,22)
scene['camera']['target'][2] += 1.33
scene['simulation']['tick_hz'] = 144
scene['camera']['zoom'] = 2.2
(ROOT / 'village-life.json').write_text(json.dumps(scene,indent=2)+'\n')
