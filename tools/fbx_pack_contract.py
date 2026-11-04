"""Pure validation/math helpers for the offline FBX pack importer."""
import math
import re
from pathlib import Path


def select_fbx(source, character, extra=()):
    """Explicit extra files avoid copying user downloads into the original pack."""
    source = Path(source).resolve()
    base = (source / character).resolve()
    files = {p.resolve() for p in source.glob("*.fbx")}
    for path in extra:
        path = Path(path).resolve()
        if not path.is_file() or path.suffix.lower() != ".fbx":
            raise ValueError(f"additional FBX is missing or invalid: {path}")
        files.add(path)
    if base not in files:
        raise ValueError("character FBX is missing from the source folder")
    identifiers = set()
    for path in sorted(files - {base}):
        name = clip_id(path.stem)
        if name in identifiers:
            raise ValueError(f"duplicate normalized clip name: {name}")
        identifiers.add(name)
    return sorted(files)


def bone_mapping(base, other, match_namespaces=False):
    """Destination->source names. Namespace matching never bypasses rest/hierarchy checks."""
    if base.keys() == other.keys():
        return {name: name for name in base}
    if not match_namespaces:
        raise ValueError("bone names differ; use --match-namespaces for unique namespace-only differences")
    def names(skeleton):
        result = {}
        for name in skeleton:
            suffix = name.rsplit(":", 1)[-1]
            if not suffix or suffix in result:
                raise ValueError("ambiguous bone names after namespace removal")
            result[suffix] = name
        return result
    destination, source = names(base), names(other)
    if destination.keys() != source.keys():
        raise ValueError("bone names differ beyond namespaces; retargeting is required")
    return {name: source[suffix] for suffix, name in destination.items()}


def mapped_signature(signature, mapping):
    if set(mapping.values()) != signature.keys() or len(set(mapping.values())) != len(mapping):
        raise ValueError("bone mapping must be a complete bijection")
    inverse = {source: destination for destination, source in mapping.items()}
    result = {}
    for destination, source in mapping.items():
        parent = signature[source]["parent"]
        if parent is not None and parent not in inverse:
            raise ValueError("bone parent is outside the mapped hierarchy")
        result[destination] = {"parent": inverse[parent] if parent else None,
                               "matrix": signature[source]["matrix"]}
    return result


def clip_id(filename):
    name = re.sub(r"[^a-z0-9]+", "_", filename.lower()).strip("_")
    if not name or len(name) > 60:
        raise ValueError(f"invalid clip identifier: {filename}")
    return name


def check_skeleton(base, other, meters_per_unit=1., tolerance=0.001):
    if not math.isfinite(meters_per_unit) or meters_per_unit <= 0:
        raise ValueError("invalid armature scale")
    if base.keys() != other.keys():
        raise ValueError("bone names differ; retargeting is required")
    for skeleton in (base,other):
        if any(len(b["matrix"]) != 16 or any(not math.isfinite(v) for v in b["matrix"]) for b in skeleton.values()):
            raise ValueError("invalid rest matrix")
    roots = [name for name,bone in base.items() if bone["parent"] is None]
    if len(roots) != 1:
        raise ValueError("expected a single skeleton root")
    # Common origin shifts and bone-axis changes are handled by pose baking.
    # Different proportions are not: corresponding joint positions must agree
    # to a millimeter after origin alignment, in actual scene units.
    offset = [base[roots[0]]["matrix"][i]-other[roots[0]]["matrix"][i] for i in (3,7,11)]
    for name, bone in base.items():
        candidate = other[name]
        if bone["parent"] != candidate["parent"]:
            raise ValueError(f"{name}: parent differs; retargeting is required")
        adjusted = list(candidate["matrix"])
        for i,delta in zip((3,7,11),offset):
            adjusted[i] += delta
        if len(adjusted) != 16 or any(not math.isfinite(v) for v in adjusted + bone["matrix"]):
            raise ValueError(f"{name}: invalid rest matrix")
        if any(abs(bone["matrix"][i]-adjusted[i])*meters_per_unit > tolerance for i in (3,7,11)):
            raise ValueError(f"{name}: rest pose differs; retargeting is required")
    return offset


def planar_drift(first, last, fraction):
    """Remove net XY travel, preserving vertical movement and intra-cycle sway."""
    if not 0 <= fraction <= 1:
        raise ValueError("sample fraction outside clip")
    return ((last[0]-first[0])*fraction, (last[1]-first[1])*fraction, 0.)
