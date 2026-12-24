"""Checked native fields and offline map routes for project valve references."""

from collections import defaultdict
from fractions import Fraction
import json
from pathlib import Path
import re

from catalog import norm
from observations import require

VALVE_PROFILE = json.loads((Path(__file__).resolve().parents[2] / "assets" /
                            "pid-valve-types.json").read_text(encoding="utf-8"))


def check_fields(format_root, validation, attributes, profile):
    def exactly_one(rows, name):
        require(len(rows) == 1, f"ambiguous or missing {name}")
        return rows[0]

    fmt = exactly_one(format_root.findall("Entity[@ITEMTYPE='PipingComp']/Attribute"), "tag generation")
    check = exactly_one(validation.findall("Entity[@ItemType='PipingComp']"), "tag validation")
    require(fmt.get("ItemTagFormat") == check.get("Format") == "(PipingComponentCode)(TagSequenceNo)",
            "tag generation and validation must agree")
    entity = exactly_one(attributes.findall("Entity[@ITEMTYPE='PipingComp']"), "component rules")
    require(entity.get("IsSpecial") == "No" and not entity.get("Filter") and
            not entity.findall("Special/AttributeFormat"), "conditional rule requires review")
    flags = {name: "Yes" for name in profile["required"]}
    flags.update({name: "No" for name in profile["optional"]})
    rows = entity.findall("General/AttributeFormat")
    require(len(rows) == len(flags) == 20 and
            {r.get("Name"): r.get("IsRequired") for r in rows} == flags, "field requirements changed")


def check_size(code, name):
    require(code.isdecimal() and int(code) > 0, "invalid diameter code")
    if int(code) < 5000:
        require(name == f"{int(code)} mm", "metric diameter differs")
        return
    require(re.fullmatch(r'(?:[1-9]\d*-)?[1-9]\d*/[1-9]\d*"|[1-9]\d*"', name),
            "invalid inch diameter")
    ticks = sum(Fraction(x) for x in name[:-1].split("-")) * 32
    require(ticks == int(code) - 5000, "inch diameter differs")


def check_map(root, profile):
    require(root.get("SoftwareVersion") == profile["map_software"] and
            root.get("SchemaVersion") == profile["tool_schema"], "wrong map version")
    objects = {}
    edges = defaultdict(list)
    for x in root:
        if x.tag == "Rel":
            r = x.find("IRel")
            if r is not None:
                edges[r.get("UID1"), r.get("DefUID")].append((r.get("UID2"), x.find("IMapRel")))
        elif x.find("IObject") is not None:
            uid = x.find("IObject").get("UID")
            require(uid and uid not in objects, "duplicate or absent object identity")
            objects[uid] = x

    def refs(uid, rel):
        return [target for target, _ in edges[uid, rel]]

    owners = [k for k, v in objects.items() if v.tag == "SPMapClassDef" and
              v.find("IObject").get("Name") == "PipingComp"]
    require(len(owners) == 1 and refs(owners[0], "MapClassToClass") == ["PIDPipingComponent"],
            "wrong target class")
    props = refs(owners[0], "MapClassMapProperties")
    routes = defaultdict(list)
    for uid in props:
        require(uid in objects, "undefined source field")
        for target, relation in edges[uid, "MapPropertyToProperty"]:
            if relation is not None and relation.get("End2MapValue") == "PIDPipingComponent":
                routes[target].append(uid)
    for target, source, processor in (
            ("PipModelCode", "PipingCompType", "EFAdapter.EnumToStringConv,<Description>"),
            ("NominalDiameter", "NominalDiameter", "EFAdapter.NominalDiameterConv"),
            ("Name", "ItemTag", "")):
        require(len(routes[target]) == 1, f"{target}: missing or ambiguous forward mapping")
        obj = objects[routes[target][0]]
        require(obj.find("IObject").get("Name") == source and
                obj.find("IMapObject").get("OnlyInMapFile") == "False" and
                obj.find("IMapPropertyDef").get("ProcessPropertyCriteria") == processor,
                f"{target}: source or processor changed")
    require(refs(routes["PipModelCode"][0], "MapPropertyMapEnumList") == ["SP_25"],
            "wrong component type list")
    require("SP_26_1" in refs("SP_27_6", "MapEnumMapEnum"), "missing valve subclass")
    catalog = json.loads((Path(__file__).resolve().parents[2] / "assets" /
                          "pid-class-map.json").read_text(encoding="utf-8"))
    for family in profile["valves"]:
        uid = f"SP_25_{family['component_type']}"
        require(uid in refs("SP_26_1", "MapEnumMapEnum") and uid in refs("SP_25", "MapEnumListMapEnum")
                and uid in objects and objects[uid].find("IObject").get("Description") == family["description"]
                and len(refs(uid, "MapEnumToEnum")) == 1, "valve description or enumeration changed")
        target = refs(uid, "MapEnumToEnum")[0]
        variants = [v for v in catalog["variants"] if v["variant_id"] == family["default_variant"]
                    and v["class"] == "PIDPipingComponent"]
        require(len(variants) == 1 and variants[0]["codelist_values"].get(
            "IPipingComponent.PipingComponentType3") == "@" + target, "wrong valve enumeration target")
    require(refs(routes["NominalDiameter"][0], "MapPropertyMapEnumList") == ["SP_8"],
            "wrong diameter list")
    sizes = refs("SP_8", "MapEnumListMapEnum")
    require(len(sizes) == len(set(sizes)) == 82, "diameter list changed")
    units = defaultdict(int)
    for uid in sizes:
        require(uid.startswith("SP_8_") and uid in objects, "unknown diameter code")
        code = uid.removeprefix("SP_8_")
        name = objects[uid].find("IObject").get("Name", "")
        check_size(code, name)
        units["mm" if name.endswith("mm") else "in"] += 1
    require(units == {"mm": 41, "in": 41}, "unexpected diameter units")
    connection = [uid for uid in props if objects[uid].find("IObject").get("Name") == "ConnectionType"]
    require(len(connection) == 1 and refs(connection[0], "MapPropertyMapEnumList") == ["SP_12003"],
            "wrong connection type list")
    for number, name in ((10000, "flanged"), (10001, "welded")):
        key = f"SP_12003_{number}"
        require(key in refs("SP_12003", "MapEnumListMapEnum") and key in objects and
                objects[key].find("IObject").get("Name") == name, "connection type changed")
