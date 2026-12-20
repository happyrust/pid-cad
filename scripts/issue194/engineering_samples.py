"""Reproducible isolated CAD fixtures. Drawing a candidate never grants production rights."""
from collections import Counter
import csv
import hashlib
import json
import math
from pathlib import Path

from catalogue import coordinates


def draw_primitive(model, shape, origin, style, lettering=None):
    from ezdxf.colors import rgb2int

    def xy(point):
        return tuple(x * 1000 - offset for x, offset in zip(point, origin, strict=True))

    name, g = next(iter(shape.items()))
    color = (style or {}).get("rgb") or (lettering or {}).get("rgb")
    props = {"layer": "REFERENCE"}
    if color:
        props["true_color"] = rgb2int(tuple(color))
    if style and style.get("width_mm") is not None:
        from ezdxf.lldxf.const import VALID_DXF_LINEWEIGHTS
        width = round(style["width_mm"] * 100)
        if width in VALID_DXF_LINEWEIGHTS:
            props["lineweight"] = width
    if name == "Line":
        model.add_line(xy(g["start"]), xy(g["end"]), dxfattribs=props)
    elif name == "Circle":
        model.add_circle(xy(g["center"]), g["radius"] * 1000, dxfattribs=props)
    elif name == "Arc":
        model.add_arc(xy(g["center"]), g["radius"] * 1000, math.degrees(g["start_angle"]),
                      math.degrees(g["end_angle"]), is_counter_clockwise=not g["clockwise"], dxfattribs=props)
    elif name == "Text":
        value = g["text"].strip()
        label = value if value and value != "NULL" else "{attribute}"
        model.add_text(label, height=(lettering["height_m"] or lettering.get("letter_height_m") or .003)*1000,
                       rotation=math.degrees(lettering["rotation_rad"]), dxfattribs=props).set_placement(xy(g["at"]))
    elif name == "Boundary":
        for item in g["members"]:
            draw_primitive(model, item, origin, style)
    elif name in ("Polyline", "BSpline"):
        model.add_lwpolyline([xy(p) for p in coordinates(shape)], dxfattribs=props)
    else:
        raise ValueError("unknown primitive " + name)


def fixture(entry, target):
    import ezdxf
    from ezdxf import units

    doc = ezdxf.new("R2010", units=units.MM)
    doc.layers.add("REFERENCE")
    doc.layers.add("PORT_REVIEW", color=3)
    model = doc.modelspace()
    for mark in entry["marks"]:
        draw_primitive(model, mark["primitive"], entry["origin_mm"] or [0, 0],
                       mark.get("style"), mark.get("lettering"))
    for port in entry["ports"]:
        model.add_point(port["at"], dxfattribs={"layer": "PORT_REVIEW"})
    expected = Counter(e.dxftype() for e in model)
    if not expected or not any(e.dxf.layer == "REFERENCE" for e in model):
        raise ValueError("empty fixture")
    doc.saveas(target)
    reloaded = ezdxf.readfile(target)
    saved = reloaded.modelspace()
    if reloaded.units != units.MM or Counter(e.dxftype() for e in saved) != expected:
        raise ValueError("fixture shape count or units changed")
    points = [tuple(e.dxf.location)[:2] for e in saved if e.dxf.layer == "PORT_REVIEW"]
    if points != [tuple(p["at"]) for p in entry["ports"]]:
        raise ValueError("fixture points changed")
    if reloaded.audit().has_errors:
        raise ValueError("DXF audit failed")
    return dict(file=target.name, sha256=hashlib.sha256(target.read_bytes()).hexdigest(),
                entities=expected, ports=len(points))


def generate(payload, out):
    out = Path(out)
    out.mkdir(exist_ok=False)
    results = []
    for entry in payload["entries"]:
        if entry["role"] == "placeholder":
            continue
        review = dict(id=entry["id"], role=entry["role"], usage=entry["usage"],
                      source=entry["sha256"], geometry=entry["view_sha256"],
                      sample_required=not entry["usage"], review="pending", observations=[])
        if not entry["usage"]:
            review.update(fixture(entry, out / (entry["id"] + ".dxf")))
        results.append(review)
    (out / "ledger.json").write_text(json.dumps(results, ensure_ascii=False, indent=2), encoding="utf8")
    with (out / "review.csv").open("w", encoding="utf-8-sig", newline="") as stream:
        keys = ("id", "role", "usage", "sample_required", "file", "sha256", "review")
        writer = csv.DictWriter(stream, keys, extrasaction="ignore")
        writer.writeheader()
        writer.writerows(results)
