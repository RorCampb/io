"""Village chapel, with the entrance facing the market."""
import math
from build_district import Mesh


def build(path):
    mesh = Mesh()
    box = mesh.box
    stone, pale = (.43,.33,.23), (.81,.69,.5)
    slate, rim = (.052,.095,.15), (.12,.21,.28)
    dark, oak, gold = (.055,.029,.019), (.25,.105,.041), (.93,.52,.13)
    box((0,0,1.75),(7.5,6,5.1),stone)
    box((0,0,2.35),(7.6,6.05,3.8),pale)
    for z,w in [(.48,.22),(4.25,.22)]:
        box((0,0,z),(7.8,6.24,w),stone)
    for sign in (-1,1):
        for y in (-2.8,0,2.8):
            box((sign*3.72,y,2),(.49,.58,4.8),stone)
            box((sign*3.72,y,.3),(.75,.8,1.1),pale)
        # Gable and overhanging roof with raised bands.
        y = sign*3.06
        mesh.triangle((-sign*3.8,y,4.3),(0,y,7.25),(sign*3.8,y,4.3),pale)
        for i in range(12):
            x = (i+.5)*.355
            box((sign*x,0,7.34-x*.76),(.39,6.92,.4),rim if i%3==2 else slate)
        for x in (sign*2.56,):
            box((x,-3.07,2.42),(.94,.14,2.6),stone)
            box((x,-3.16,2.42),(.68,.1,2.32),slate)
            box((x,-3.22,2.42),(.08,.08,2.34),gold)
            box((x,-3.22,2.55),(.7,.08,.08),gold)
            box((x,-3.16,1.1),(1.14,.4,.2),stone)
    box((0,-3.12,1.55),(3,.3,3.9),stone)
    box((0,-3.29,1.5),(2.45,.14,3.35),dark)
    for i in range(-4,5):
        box((i*.259,-3.4,1.4),(.24,.1,3.25),oak)
    for z in (.8,2.48):
        box((0,-3.49,z),(2.4,.1,.125),dark)
    box((0,-3.48,1.5),(.065,.1,3.3),gold)
    # Sunburst window above the double doors.
    for i in range(16):
        def ray(j,r):
            a = j*math.pi/8
            return (r*math.cos(a),-3.28,5.25+r*math.sin(a))
        mesh.triangle(ray(i,0),ray(i,1.08),ray(i+1,1.08),gold if i%2 else rim)
    box((0,0,7.36),(2.4,2.4,2.65),pale)
    for z in (7.55,8.62):
        box((0,0,z),(2.88,2.88,.32),stone)
    for i in (-1,1):
        box((i*1.21,0,8.09),(.08,1.25,.82),dark)
        box((0,i*1.21,8.09),(1.25,.08,.82),dark)
    mesh.cone(2.12,8.78,12.8,slate,8)
    box((0,0,12.92),(.12,.12,1.28),gold)
    mesh.cone(.27,13.3,13.93,gold,8)
    mesh.save(path)
