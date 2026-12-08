"""Asset roles for the imported X Bot character, in engine coordinates."""


def rig_bindings(bones, clips):
    if 'mixamorig:Spine' not in bones:
        return {}
    nodes = {
        'torso': 'mixamorig:Spine',
        'aim': 'mixamorig:LeftArm',
        'hand': 'mixamorig:LeftHand',
        'weapon_aim': 'mixamorig:RightArm',
        'weapon_hand': 'mixamorig:RightHand',
    }
    for side in ('Left', 'Right'):
        parts = ['Shoulder', 'Arm', 'ForeArm', 'Hand']
        parts += [f'Hand{digit}{segment}' for digit in ('Index', 'Middle', 'Ring', 'Pinky', 'Thumb')
                  for segment in (1, 2, 3)]
        for part in parts:
            nodes[f'{side.lower()}_{part.lower()}'] = f'mixamorig:{side}{part}'
    actions = {
        'punch': 'punching',
        'block': 'body_block',
        'weapon_idle': '2hand_idle',
        'weapon_left': 'stable_sword_inward_slash',
        'weapon_right': 'stable_sword_outward_slash',
    }
    # Offsets are in rigid hand space, after stripping source-unit scale.
    # The imported guard turns the mesh's +Y blade onto the hand's +X.
    return {
        'nodes': {role: name for role, name in nodes.items() if name in bones},
        'clips': {role: name for role, name in actions.items() if name in clips},
        'sockets': {
            'weapon': {'translation': [0, 0, 0.05], 'rotation_xyzw': [0, 0, -0.70710678, 0.70710678]},
            'procedural_weapon': {'translation': [0, 0, 0], 'rotation_xyzw': [0, 0, 0, 1]},
        },
        'directions': {'elbow_pole': [0, 0, -1]},
    }
