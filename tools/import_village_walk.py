"""Blender -b --python tools/import_village_walk.py -- /path/to/Walking.fbx [walk|talk|sit|sit_2]

Use -- sleep to author a breathing loop from the bind pose.
Append a matching X Bot action without re-exporting the mesh or existing clips.
"""
import json
import math
from pathlib import Path
import struct
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_mixamo import read_fbx, scene_for

PACK = Path(__file__).resolve().parents[1] / "assets/action-adventure"



def chunk(kind, payload):
    return struct.pack("<I4s", len(payload), kind) + payload


def main(path, mode):
    assert mode in ("walk", "talk", "sit", "sit_2", "sleep")
    clip = "village_" + mode
    mesh = PACK / "x_bot.glb"
    data = mesh.read_bytes()
    size, kind = struct.unpack_from("<I4s", data, 12)
    assert kind == b"JSON"
    doc = json.loads(data[20:20+size])
    blob = bytearray(data[28+size:])
    assert len(blob) == doc["buffers"][0]["byteLength"]
    nodes = {node["name"]: i for i, node in enumerate(doc["nodes"])}
    if mode == "sleep":
        # X Bot's bind pose faces -Y in io, its armature has a 180 degree
        # rotation around X after the glTF conversion. Lower both arms to
        # the sides, recline on the mattress, and gently breathe.
        start, end, fps, travel = 0, 48, 12, 0.
        duration = (end-start)/fps
        root_name = "mixamorig:Hips"
        rotations = {}
        hips = []
        for frame in range(end+1):
            breath = (1-math.cos(math.tau*frame/end))*.5
            hips.append((0., -5., -81.-breath*.28))
            def pose(i, parent):
                node = doc["nodes"][i]
                name = node["name"]
                x,y,z,w = node.get("rotation",[0,0,0,1])
                local = Quaternion((w,x,y,z))
                if name.endswith("Arm") and not name.endswith("ForeArm"):
                    side = 1 if "Left" in name else -1
                    axis = parent @ local @ Vector((0,1,0))
                    target = Vector((side*.24,.08,1)).normalized()
                    local = parent.inverted() @ axis.rotation_difference(target) @ parent @ local
                if name.endswith("Spine"):
                    local = Quaternion((1,0,0),.012*breath) @ local
                if name == root_name:
                    output = Quaternion((1,0,0),-math.pi/2) @ local
                else:
                    output = local
                rotations.setdefault(name,[]).append(output)
                for child in node.get("children",[]):
                    pose(child,parent @ local)
            pose(nodes[root_name],Quaternion())
    else:
        rig = read_fbx(path)
        scene = bpy.context.scene
        fps = scene.render.fps / scene.render.fps_base
        start, end = map(int, rig.animation_data.action.frame_range)
        basis = Matrix.Rotation(-math.pi / 2, 4, 'X')
        bones = list(rig.pose.bones)
        assert {b.name for b in bones} == {doc["nodes"][i]["name"] for i in doc["skins"][0]["joints"]}
        # Check the actual bind poses before treating bone-local transforms as compatible.
        for b in bones:
            rest = b.bone.matrix_local
            if b.parent:
                rest = b.parent.bone.matrix_local.inverted() @ rest
            pos, rot, scale = (rest if b.parent else basis @ rest).decompose()
            node = doc["nodes"][nodes[b.name]]
            assert max(abs(u-v) for u,v in zip(pos,node.get("translation",[0]*3))) < .001, b.name
            assert abs(sum(u*v for u,v in zip((rot.x,rot.y,rot.z,rot.w),node.get("rotation",[0,0,0,1])))) > .99999, b.name
        root = next(b for b in bones if not b.parent)
        positions, rotations = [], {b.name: [] for b in bones}
        for frame in range(start,end+1):
            scene.frame_set(frame)
            positions.append(basis @ root.matrix.translation)
            for b in bones:
                local = b.parent.matrix.inverted() @ b.matrix if b.parent else b.matrix
                q = (local if b.parent else basis @ local).to_quaternion()
                track = rotations[b.name]
                if track and q.dot(track[-1]) < 0:
                    q.negate()
                track.append(q)
        delta = positions[-1] - positions[0]
        # The exported armature parent rotates +90 degrees about X. Local Z is height.
        delta.z = 0
        travel = delta.length * rig.matrix_world.to_scale().x
        duration = (end-start)/fps
        assert duration > 0 and (travel > 0 if mode == "walk" else travel < .01)
        # The motor integrates forward displacement. Retain hip sway and vertical motion.
        # The two seated loops have different origins. Center hips over the
        # seat while keeping the authored height and knee angles.
        origin = positions[0].copy()
        origin.z = 0
        if mode.startswith("sit"):
            positions = [v - origin for v in positions]
        hips = [tuple(v - delta*(i/(end-start))) for i,v in enumerate(positions)]
        assert math.dist(hips[0],hips[-1]) < .01
        assert all(abs(t[0].dot(t[-1])) > .999 for t in rotations.values())
        root_name = root.name
    if any(a["name"] == clip for a in doc["animations"]):
        raise ValueError(f"{clip} already present, use the base X Bot export")

    def accessor(rows, kind):
        raw = struct.pack("<" + "f"*sum(map(len,rows)), *(x for row in rows for x in row))
        view = len(doc["bufferViews"])
        doc["bufferViews"].append(dict(buffer=0,byteOffset=len(blob),byteLength=len(raw)))
        blob.extend(raw)
        a = dict(bufferView=view,componentType=5126,count=len(rows),type=kind)
        if kind=="SCALAR":
            a.update(min=[0],max=[duration])
        doc["accessors"].append(a)
        return len(doc["accessors"])-1

    timeline = accessor([(i/fps,) for i in range(len(hips))],"SCALAR")
    samplers, channels = [], []
    def track(name,prop,values,kind):
        channels.append(dict(sampler=len(samplers),target=dict(node=nodes[name],path=prop)))
        samplers.append(dict(input=timeline,output=accessor(values,kind),interpolation="LINEAR"))

    track(root_name,"translation",hips,"VEC3")
    for name, values in rotations.items():
        track(name,"rotation",[(q.x,q.y,q.z,q.w) for q in values],"VEC4")
    doc["animations"].append(dict(name=clip,channels=channels,samplers=samplers))
    doc["buffers"][0]["byteLength"] = len(blob)
    raw = json.dumps(doc,separators=(',',':')).encode()
    body = chunk(b"JSON",raw+b" "*(-len(raw)%4))+chunk(b"BIN\0",blob)
    package = json.loads((PACK/"package.json").read_text())
    package["assets"][0]["clips"].append(clip)
    catalog = json.loads((PACK/"catalog.json").read_text())
    catalog["clips"].append(dict(clip=clip,source="X Bot bind pose" if mode=="sleep" else path.name,frames=[start,end],fps=fps,
        duration=duration,planar_travel_m=travel,nominal_speed_mps=travel/duration,
        root_motion="stationary" if mode=="sleep" else "linear_planar_drift_removed"))
    mesh.write_bytes(struct.pack("<4sII",b"glTF",2,len(body)+12)+body)
    for dest, config in [("package.json",package),("catalog.json",catalog),
                         ("clips/"+clip+".json",scene_for([clip],package="../package.json",columns=1))]:
        (PACK/dest).write_text(json.dumps(config,indent=2)+"\n")
    print(catalog["clips"][-1])


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--")+1:]
    if args == ["sleep"]:
        main(None, "sleep")
    else:
        main(Path(args[0]).resolve(), args[1] if len(args) > 1 else "walk")
