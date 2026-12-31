"""Small, independent #264 drawings. All dimensions in millimetres."""
from pathlib import Path

import first_sheet_pair as pair
from audit_reopen_ports import COMPONENT, INLINE, require


def make(folder: Path, kind: str, reverse: bool):
    """Create R2018 files with declared CAD tips, no author data and no library."""
    import ezdxf

    folder.mkdir()
    source = folder / "case.dxf"
    if kind in ("short", "normal"):
        handle, tips = pair.make(folder / "geometry.dxf", 1.5 if kind == "short" else 4, reverse)
        doc = ezdxf.readfile(folder / "geometry.dxf")
        doc.dxfversion = "AC1032"
        owners = [i.dxf.handle for i in doc.modelspace().query("INSERT")]
        left, right = owners
        spec = dict(cls=COMPONENT, owners=owners, members=[], tags=list(pair.TAGS),
                    spans=[[handle, *tips]], ports=[[left, 2, handle, tips[0]],
                                                   [right, 1, handle, tips[1]]])
    else:
        doc = ezdxf.new("R2018")
        for layer in ("PIPE", "12", "BODY"):
            doc.layers.add(layer)
        ms = doc.modelspace()

        def line(a, b, layer="BODY"):
            points = (b, a) if reverse else (a, b)
            return ms.add_line(*points, dxfattribs={"layer": layer}).dxf.handle

        def text(s, p, height=1.0):
            return ms.add_text(s, dxfattribs={"layer": "12", "height": height, "insert": p})

        if kind == "poly":
            doc.layers.add("DEVICE")
            ms.add_circle((80, 80), 3, dxfattribs={"layer": "12"})
            text("PT", (79.3, 80.4))
            text("1234", (78.6, 78.4))
            body = ms.add_lwpolyline([(17, 18), (17, 22), (23, 18), (23, 22), (17, 18)],
                                     dxfattribs={"layer": "DEVICE"})
            members = [body.dxf.handle, line((20, 19), (20, 21), "DEVICE")]
            paths = [((17, 20), (3, 20)), ((23, 20), (37, 20))]
            cls, tag = COMPONENT, None
        elif kind == "root":
            ms.add_circle((10, 20), 3, dxfattribs={"layer": "12"})
            text("PG", (9.3, 20.4))
            text("1234", (8.6, 18.4))
            line((10, 17), (10, 16))
            members = [line((9, 16), (11, 16)), line((9, 12), (11, 12)),
                       line((9, 16), (11, 12)), line((9, 12), (11, 16))]
            paths = [((10, 12), (10, 8))]
            cls, tag = INLINE, None
        else:
            require(kind == "tee", "unknown synthetic case")
            # An isolated field instrument activates the legacy path on a loose sheet.
            ms.add_circle((80, 80), 3, dxfattribs={"layer": "12"})
            text("PT", (79.3, 80.4))
            text("1234", (78.6, 78.4))
            # One stepped outline, three axial strokes and a separate schedule entry.
            members = [line((19, 24), (21, 24))]
            for sign in (-1, 1):
                x, y = 20 + sign, 20 + 3 * sign
                members.extend([line((x, 24), (x, 22)), line((x, 22), (y, 22)),
                                line((y, 22), (y, 20)), line((y, 20), (x, 20))])
            members.append(line((19, 20), (21, 20)))
            text("QT-123", (18, 17))
            text("QT-123", (60, 50))
            text("清管三通", (60, 48))
            paths = [((17, 21), (3, 21)), ((23, 21), (37, 21)), ((20, 24), (20, 40))]
            cls, tag = COMPONENT, "QT-123"
        spans = [[line(a, b, "PIPE"), a, b] for a, b in paths]
        spec = dict(cls=cls, owners=members[:1], members=members, tags=[tag], spans=spans,
                    ports=[[members[0], n, h, a] for n, (h, a, _) in enumerate(spans, 1)])
    doc.saveas(source)
    return dict(spec, kind=kind, reverse=reverse)
