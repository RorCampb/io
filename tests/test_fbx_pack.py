import copy
from bisect import bisect_right
import json
import math
from pathlib import Path
import struct
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT / "tools"))
from fbx_pack_contract import (bone_mapping, check_skeleton, clip_id, mapped_signature,
                               planar_drift, select_fbx)


class FbxContractTests(unittest.TestCase):
    def test_namespace_matching_is_opt_in_unique_and_still_validates_proportions(self):
        identity=[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.]
        base={"rig:Hips":{"parent":None,"matrix":identity},
              "rig:Arm":{"parent":"rig:Hips","matrix":identity.copy()}}
        other={"rig1:Hips":{"parent":None,"matrix":identity.copy()},
               "rig1:Arm":{"parent":"rig1:Hips","matrix":identity.copy()}}
        with self.assertRaises(ValueError):
            bone_mapping(base,other)
        mapping=bone_mapping(base,other,True)
        self.assertEqual(mapping,{"rig:Hips":"rig1:Hips","rig:Arm":"rig1:Arm"})
        self.assertEqual(check_skeleton(base,mapped_signature(other,mapping)),[0.,0.,0.])
        other["rig1:Arm"]["matrix"][7]=.1
        with self.assertRaises(ValueError):
            check_skeleton(base,mapped_signature(other,mapping))
        with self.assertRaises(ValueError):
            bone_mapping(base,{"rig1:Hips":{},"rig2:Hips":{}},True)
        with self.assertRaises(ValueError):
            bone_mapping(base,{"rig1:Hips":{},"rig1:Leg":{}},True)
        with self.assertRaises(ValueError):
            mapped_signature(other,{"rig:Hips":"rig1:Hips","rig:Arm":"rig1:Hips"})

    def test_extra_files_are_explicit_deduplicated_and_checked_before_import(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            pack=root/"pack"
            pack.mkdir()
            # Empty test fixtures are discovery inputs, never passed to Blender.
            for path in [pack/"X Bot.fbx",pack/"idle.fbx",root/"Punching.fbx"]:
                path.touch()
            files=select_fbx(pack,"X Bot.fbx",[root/"Punching.fbx",root/"Punching.fbx"])
            self.assertEqual(len(files),3)
            self.assertIn((root/"Punching.fbx").resolve(),files)
            with self.assertRaises(ValueError):
                select_fbx(pack,"X Bot.fbx",[root/"missing.fbx"])
            (root/"IDLE.fbx").touch()
            with self.assertRaises(ValueError):
                select_fbx(pack,"X Bot.fbx",[root/"IDLE.fbx"])

    def test_names_and_planar_motion_policy(self):
        self.assertEqual(clip_id("cover to stand (2)"),"cover_to_stand_2")
        with self.assertRaises(ValueError):
            clip_id("!!!")
        self.assertEqual(planar_drift((0,0,1),(2,4,8),.5),(1,2,0))
        with self.assertRaises(ValueError):
            planar_drift((0,0,0),(1,1,1),2)

    def test_skeleton_contract_rejects_proportion_and_parent_changes(self):
        matrix=[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.]
        base={"root":{"parent":None,"matrix":matrix},"child":{"parent":"root","matrix":matrix.copy()}}
        base["child"]["matrix"][7]=1.
        shifted=copy.deepcopy(base)
        for bone in shifted.values():
            bone["matrix"][11]+=2.
        self.assertEqual(check_skeleton(base,shifted),[0.,0.,-2.])
        shifted["child"]["matrix"][7]+=.1
        with self.assertRaises(ValueError):
            check_skeleton(base,shifted)
        invalid=copy.deepcopy(base)
        invalid["child"]["parent"]=None
        with self.assertRaises(ValueError):
            check_skeleton(base,invalid)
        invalid=copy.deepcopy(base)
        invalid["child"]["matrix"][0]=float("nan")
        with self.assertRaises(ValueError):
            check_skeleton(base,invalid)


class ExportedMixamoTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory=ROOT / "assets/action-adventure"
        data=(cls.directory / "x_bot.glb").read_bytes()
        magic,version,total=struct.unpack_from("<III",data)
        assert magic==0x46546C67 and version==2 and total==len(data)
        length,kind=struct.unpack_from("<II",data,12)
        assert kind==0x4E4F534A
        cls.gltf=json.loads(data[20:20+length])
        cls.binary=data[28+length:]

    def values(self,accessor):
        a=self.gltf["accessors"][accessor]
        self.assertEqual(a["componentType"],5126)
        size={"SCALAR":1,"VEC3":3,"VEC4":4}[a["type"]]
        view=self.gltf["bufferViews"][a["bufferView"]]
        offset=view.get("byteOffset",0)+a.get("byteOffset",0)
        stride=view.get("byteStride",size*4)
        return [struct.unpack_from("<"+"f"*size,self.binary,offset+i*stride) for i in range(a["count"])]

    def test_all_clips_export_and_have_real_motion(self):
        package=json.loads((self.directory / "package.json").read_text())
        catalog=json.loads((self.directory / "catalog.json").read_text())
        names={a["name"] for a in self.gltf["animations"]}
        self.assertEqual(len(names),31)
        self.assertTrue({"body_block", "punching"}.issubset(names))
        self.assertEqual(names,set(package["assets"][0]["clips"]))
        self.assertEqual(names,{c["clip"] for c in catalog["clips"]})
        self.assertEqual(len(self.gltf["skins"][0]["joints"]),65)
        for animation in self.gltf["animations"]:
            for sampler in animation["samplers"]:
                self.assertIn(sampler.get("interpolation","LINEAR"),("LINEAR","STEP"))
            self.assertTrue(any(len(set(self.values(s["output"])))>1 for s in animation["samplers"]))

    def test_seated_loops_share_the_seat_origin(self):
        for name in ("village_sit", "village_sit_2"):
            clip = next(a for a in self.gltf["animations"] if a["name"] == name)
            self.assertEqual(len(clip["channels"]), 66)
            track = next(c for c in clip["channels"] if c["target"]["path"] == "translation")
            hips = self.values(clip["samplers"][track["sampler"]]["output"])
            self.assertLess(math.dist(hips[0], hips[-1]), .01)
            self.assertLess(math.hypot(*hips[0][:2]), .01)
            self.assertTrue(-65 < hips[0][2] < -55)

    def test_common_area_talk_is_a_stationary_full_rig_loop(self):
        talk = next(a for a in self.gltf["animations"] if a["name"] == "village_talk")
        tracks = {(c["target"]["node"], c["target"]["path"]): talk["samplers"][c["sampler"]]
                  for c in talk["channels"]}
        hip = next(i for i, n in enumerate(self.gltf["nodes"]) if n["name"] == "mixamorig:Hips")
        hips = tracks.pop((hip, "translation"))
        self.assertAlmostEqual(self.values(hips["input"])[-1][0], 355/60, places=5)
        positions = self.values(hips["output"])
        self.assertLess(math.dist(positions[0], positions[-1]), .01)
        self.assertEqual(set(tracks), {(i, "rotation") for i in self.gltf["skins"][0]["joints"]})
        for sampler in tracks.values():
            rotations = self.values(sampler["output"])
            self.assertGreater(abs(sum(a*b for a, b in zip(rotations[0], rotations[-1]))), .999)

    def test_village_walk_loops_in_place_across_the_full_rig(self):
        walk = next(a for a in self.gltf["animations"] if a["name"] == "village_walk")
        tracks = {(c["target"]["node"], c["target"]["path"]): walk["samplers"][c["sampler"]]
                  for c in walk["channels"]}
        hip = next(i for i, n in enumerate(self.gltf["nodes"]) if n["name"] == "mixamorig:Hips")
        hips = tracks.pop((hip, "translation"))
        keys = self.values(hips["input"])
        self.assertEqual(len(keys), 58)
        self.assertAlmostEqual(keys[-1][0], .95, places=5)
        positions = self.values(hips["output"])
        self.assertLess(math.dist(positions[0], positions[-1]), .01)
        self.assertGreater(max(p[2] for p in positions) - min(p[2] for p in positions), 1.)
        self.assertEqual(set(tracks), {(i, "rotation") for i in self.gltf["skins"][0]["joints"]})
        for sampler in tracks.values():
            rotations = self.values(sampler["output"])
            dot = sum(a*b for a, b in zip(rotations[0], rotations[-1]))
            self.assertGreater(abs(dot), .999)

    def test_retargeted_attacks_preserve_joint_offsets_and_preview_speed(self):
        joints=set(self.gltf["skins"][0]["joints"])
        hip=next(i for i,n in enumerate(self.gltf["nodes"]) if n.get("name")=="mixamorig:Hips")
        for animation in self.gltf["animations"]:
            if animation["name"] not in {"body_block", "punching"}:
                continue
            for channel in animation["channels"]:
                target=channel["target"]
                if target["node"] not in joints or target["node"]==hip:
                    continue
                if target["path"] in {"translation", "scale"}:
                    values=self.values(animation["samplers"][channel["sampler"]]["output"])
                    rest=self.gltf["nodes"][target["node"]].get(target["path"], [1.,1.,1.] if target["path"]=="scale" else [0.,0.,0.])
                    for value in values:
                        self.assertLess(math.dist(value,rest),.001)
        scene=json.loads((self.directory / "combat-preview.json").read_text())
        animations=[i["animation"] for i in scene["items"] if "animation" in i]
        self.assertEqual({a["clip"] for a in animations},{"body_block","punching"})
        self.assertTrue(all(a["speed"]==1.2 for a in animations))

    def test_in_place_loops_remove_travel_without_replacing_other_bones(self):
        clips={a["name"]:a for a in self.gltf["animations"]}
        hip=next(i for i,n in enumerate(self.gltf["nodes"]) if n.get("name")=="mixamorig:Hips")
        def channels(name):
            animation=clips[name]
            duration=max(self.values(s["input"])[-1][0] for s in animation["samplers"])
            result={}
            for channel in animation["channels"]:
                sampler=animation["samplers"][channel["sampler"]]
                times=[v[0] for v in self.values(sampler["input"])]
                values=self.values(sampler["output"])
                samples=[]
                # Compare sampled curves, not key counts: the exporter may
                # reduce nearly constant channels differently after adaptation.
                for frame in range(round(duration*30)+1):
                    time=frame/30
                    i=max(0,min(len(times)-2,bisect_right(times,time)-1))
                    if len(times)==1:
                        value=values[0]
                    else:
                        t=max(0,min(1,(time-times[i])/(times[i+1]-times[i])))
                        value=tuple(a*(1-t)+b*t for a,b in zip(values[i],values[i+1]))
                    if channel["target"]["path"]=="rotation":
                        length=math.sqrt(sum(v*v for v in value))
                        value=tuple(v/length for v in value)
                    samples.append(value)
                result[(channel["target"]["node"],channel["target"]["path"])]=samples
            return result
        for name in ["walking","running"]:
            raw,adapted=channels(name),channels(name+"_in_place")
            def travel(values):
                return math.dist(values[0],values[-1])
            self.assertGreater(travel(raw[(hip,"translation")]),1.)
            self.assertLess(travel(adapted[(hip,"translation")]),.01)
            self.assertEqual(raw.keys(),adapted.keys())
            for target in raw:
                if target!=(hip,"translation"):
                    self.assertEqual(len(raw[target]),len(adapted[target]))
                    # Exporting through evaluated matrices introduces float32
                    # decomposition noise, especially under translated parents.
                    for a,b in zip(raw[target],adapted[target]):
                        for x,y in zip(a,b):
                            self.assertAlmostEqual(x,y,delta=0.0005)


if __name__ == "__main__":
    unittest.main()
