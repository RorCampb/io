"""Reusable village furnishings and gable roofs, authored in metres, Z up."""
import json
import math

from build_district import Mesh

OAK = (.35, .154, .062)
WALNUT = (.133, .054, .027)
IRON = (.065, .079, .086)
BRASS = (.94, .51, .105)
LINEN = (.90, .79, .56)
SLATE = (.16, .21, .24)


def quad(mesh, a, b, c, d, color):
    mesh.triangle(a, b, c, color)
    mesh.triangle(a, c, d, color)


def roof(w, d, rise, church, accent):
    mesh = Mesh()
    # Beams and shingles follow the roof pitch on both sides of the ridge.
    tile = (.065, .14, .21) if church else (.38, .092, .042)
    half = w / 2 + .58
    end = d / 2 + .65
    slope = rise / half
    for side in (-1, 1):
        y = side * (d / 2 + .16)
        a, b, c = (-side*w/2, y, 0), (0, y, rise), (side*w/2, y, 0)
        mesh.triangle(a, b, c, LINEN)
        inner = y-side*.10
        mesh.triangle((c[0],inner,0), (0,inner,rise), (a[0],inner,0), OAK)
        mesh.box((0, y, .07), (w+.8, .39, .24), WALNUT)
        for i in range(-2, 3):
            h = rise*(1-abs(i)*.17)
            mesh.box((i*w*.085, y, h/2), (.19, .31, h), WALNUT)
        if church:
            # Radial tracery on both gables.
            for j in range(24):
                def ray(k, r):
                    angle = side*k*math.tau/24
                    return r*math.cos(angle), y+side*.22, rise*.43+r*math.sin(angle)
                mesh.triangle(ray(j, 0), ray(j+1, 1.42), ray(j, 1.42), accent if j%2 else BRASS)
                quad(mesh,ray(j,1.42),ray(j+1,1.42),ray(j+1,1.6),ray(j,1.6),WALNUT)
        def strip(x0, x1, y0, y1, z, color):
            def p(x,y):
                return side*x, y, rise-x*slope+z
            a,b,c,d = p(x0,y0),p(x1,y0),p(x1,y1),p(x0,y1)
            quad(mesh, *( (a,b,c,d) if side==1 else (d,c,b,a) ), color)
        strip(half,0,-end,end,0,WALNUT)
        rows = round(half/.46)
        for i in range(rows):
            strip(half*i/rows,half*(i+1)/rows,-end,end,.16,
                  tuple(v*(.94+.05*(i%3)) for v in tile))
        for y0 in (-end, end-.16):
            strip(0,half,y0,y0+.16,.19,OAK)
            y1 = y0 if y0<0 else y0+.16
            a,b,c,d1 = (0,y1,rise-.10),(side*half,y1,-.10),(side*half,y1,.19),(0,y1,rise+.19)
            quad(mesh, *((a,b,c,d1) if y1*side<0 else (d1,c,b,a)), WALNUT)
        mesh.box((side*half,0,.02),(.20,2*end,.33),WALNUT)
    mesh.box((0,0,rise+.17),(.38,2*end+.08,.32),OAK)
    if church:
        # Bell lantern with an open timber stage and a faceted spire.
        mesh.box((0,0,rise),(3.1,3.1,1.9),SLATE)
        for z in (rise+1,rise+3.5):
            mesh.box((0,0,z),(3.55,3.55,.30),OAK)
        for x in (-1.34,1.34):
            for y in (-1.34,1.34):
                mesh.box((x,y,rise+2.25),(.32,.32,2.5),WALNUT)
        mesh.cone(.91,rise+1.55,rise+3.42,BRASS,12,.35)
        mesh.cone(2.7,rise+3.63,rise+9,tile,8)
        mesh.cone(.32,rise+8.8,rise+9.86,BRASS,8)
    else:
        mesh.box((0,3.22,rise+.35),(.98,.88,2.1),SLATE)
        mesh.box((0,3.22,rise+1.44),(1.16,1.08,.24),WALNUT)
    return mesh


def fittings(w, d, height, accent=None):
    """One mesh for the non-colliding joinery repeated in each room."""
    mesh = Mesh()
    def box(x, y, z, width, depth, thickness, color):
        mesh.box((x, y, z+thickness/2), (width, depth, thickness), color)

    # The terrain carries the actors. Keep the floor just above the surface.
    for i in range(d*2):
        box(0, -d/2+.25+i*.5, -.04, w, .497, .058,
            (.23,.124,.064) if i%3 else (.265,.148,.079))
    for side in (-1, 1):
        box(side*w/2, 0, height-.16, .73, d, .23, WALNUT)
        if accent:
            for v in (-6, 6):
                box(side*11.70, v, 1.9, .08, 2, 4, accent)
                box(side*11.64, v, 2.26, .055, 2, .13, BRASS)
                box(side*11.64, v, 5.93, .12, 2.46, .13, WALNUT)
            box(side*1.12, -2, .034, .058, 16, .006, BRASS)
        else:
            for face in (-1, 1):
                v = -4+face*.28
                box(4*side, v, 1.20, 1.60, .09, 1.85, (.95,.53,.15))
                for j in (-1, 0, 1):
                    box(4*side+j*.78, v, 1.15, .095, .16, 1.96, WALNUT)
                    box(4*side, v, 2.12+j*.92, 1.8, .17, .11, WALNUT)
            box(4*side, -4.31, 1.05, 2.05, .43, .15, WALNUT)
            box(0, .35+side*1.27, .033, 3.15, .092, .006, BRASS)
    if accent:
        box(0, -2, .019, 2.5, 16, .014, accent)
    else:
        box(0, .35, .02, 3.15, 2.94, .012, (.075,.25,.26))
    return mesh


def furniture():
    props = {}
    table = props['oak-table'] = Mesh()
    for i in (-1,0,1):
        table.box((0,i*.31,.76),(1.92,.30,.11),OAK)
    for x in (-.76,.76):
        table.box((x,0,.64),(.15,.87,.16),WALNUT)
        for y in (-.31,.31):
            table.box((x,y,.34),(.13,.13,.68),WALNUT)
    table.box((0,0,.22),(1.56,.1,.13),OAK)
    table.box((.46,.02,.86),(.5,.41,.08),WALNUT)
    table.box((.46,.02,.9),(.46,.39,.045),LINEN)
    table.cone(.105,.82,1.03,BRASS,8,.13)
    bench = props['oak-bench'] = Mesh()
    for y in (-.158,.158):
        bench.box((0,y,.395),(1.94,.305,.1),OAK)
    for x in (-.73,.73):
        bench.box((x,0,.18),(.13,.5,.36),WALNUT)
    bench.box((0,0,.18),(1.46,.1,.11),OAK)
    bed = props['oak-bed'] = Mesh()
    bed.box((0,0,.29),(1.54,2.34,.22),WALNUT)
    bed.box((0,1.13,.56),(1.51,.13,.78),OAK)
    bed.box((0,0,.49),(1.43,2.19,.22),LINEN)
    bed.box((0,.76,.67),(1.07,.49,.16),(.93,.89,.74))
    bed.box((0,-.36,.61),(1.51,1.53,.17),(.075,.29,.31))
    for y in (-.94,.23):
        bed.box((0,y,.69),(1.52,.08,.035),BRASS)
    for x in (-.72,.72):
        for y in (-1.1,1.1):
            bed.box((x,y,.38),(.15,.15,.76),OAK)
    hearth = props['hearth'] = Mesh()
    hearth.box((0,0,.09),(2.32,1.32,.18),SLATE)
    hearth.box((0,.41,.85),(1.8,.27,1.55),IRON)
    for x in (-.92,.92):
        for i in range(4):
            hearth.box((x,.02,.34+.34*i),(.43,.95,.32),SLATE)
    hearth.box((0,0,1.64),(2.43,1.15,.22),WALNUT)
    hearth.box((0,.1,2.88),(1.34,.84,2.28),SLATE)
    for y in (-.33,.12):
        hearth.box((0,y,.28),(1.35,.22,.2),WALNUT)
    flame = props['hearth-flame'] = Mesh()
    for x,h in [(-.38,.79),(.32,.93),(0,1.24)]:
        for i in range(7):
            def p(k):
                a = math.tau*k/7
                return x+.30*math.cos(a), -.16+.29*math.sin(a), .32
            flame.triangle(p(i),p(i+1),(x+.08,-.13,h),(1,.18,.015))
            flame.triangle(p(i),p(i+1),(x-.08,-.44,h*.73),(1,.77,.08))
    return props


def build(root):
    props = furniture()
    props['cottage-fittings'] = fittings(12,8,4)
    props['cottage-roof'] = roof(12,8,2.8,False,None)
    for name,color in [('ember',(.85,.15,.04)),('tide',(.06,.5,.85))]:
        props[name+'-fittings'] = fittings(24,20,7,color)
        props[name+'-roof'] = roof(24,20,5.4,True,color)
    for name,mesh in props.items():
        path = root / (name+'.gltf')
        mesh.save(path)
        if name == 'hearth-flame':
            doc = json.loads(path.read_text())
            doc['materials'] = [dict(emissiveFactor=[1,.26,.025])]
            doc['meshes'][0]['primitives'][0]['material'] = 0
            path.write_text(json.dumps(doc,separators=(',',':'))+'\n')
    return props
