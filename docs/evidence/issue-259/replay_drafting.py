"""Exercise E01 crossing marks, history and keyboard input on a private desktop."""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
import shutil
import time

from PIL import Image, ImageChops, ImageStat
from hidden_desktop import u32

import replay_e01 as w
import replay_routes as routes


def press_f8(editor):
    """Only send key messages to the window owned by this isolated editor."""
    def post(message, flags):
        owner = wintypes.DWORD()
        u32.GetWindowThreadProcessId(editor.hwnd, ctypes.byref(owner))
        w.require(editor.running() and editor.window_thread.attached and owner.value == editor.pid,
                  "unexpected input target")
        w.require(u32.PostMessageW(editor.hwnd, message, 0x77, flags), "F8 delivery failed")

    key = 1 | (u32.MapVirtualKeyW(0x77, 0) << 16)
    editor.window_thread.call(lambda: post(0x100, key))
    time.sleep(.1)
    editor.window_thread.call(lambda: post(0x101, key | 0xc0000000))


def capture(editor, name):
    time.sleep(.6)
    path = editor.capture(name)
    w.require(path, "missing screenshot")
    with Image.open(path) as image:
        return image.convert("RGB")


def crossing_pixels(editor, image, expected):
    """Measure the two strokes and the raised arc in the middle of the test sheet."""
    x, y, width, height = editor.bounds("PID_EDITOR:drawing")["PID_EDITOR:drawing"]
    scale = editor.scale
    box = tuple(round(n * scale) for n in
                (x + width * .24, y + height * .25, x + width * .76, y + height * .74))
    area = image.crop(box).convert("L")
    bg = ImageStat.Stat(area).median[0]
    mask = area.point(lambda v: 255 if abs(v - bg) > 24 else 0)
    rows = list(mask.resize((1, area.height), Image.Resampling.BOX).tobytes())
    cols = list(mask.resize((area.width, 1), Image.Resampling.BOX).tobytes())
    cx, cy = cols.index(max(cols)), rows.index(max(rows))
    w.require(max(rows) > 95, "horizontal pipe missing")
    if not expected:
        w.require(max(cols) < 40, "undo left the vertical pipe on the canvas")
        return {"horizontal": max(rows), "vertical": max(cols)}
    w.require(max(cols) > 80, "vertical pipe missing")
    radius = 6 * scale
    w.require(radius < cx < area.width - radius and radius < cy < area.height - radius,
              "intersection outside measured area")
    # A straight plus would still contain horizontal ink here. A dot would
    # fill the gap and would not have two distinct raised shoulders.
    for side in (-1, 1):
        offset = cx + round(side * radius * .53)
        w.require(not mask.getpixel((offset, cy)), "unbroken horizontal at crossing")
        w.require(any(mask.getpixel((offset, cy - dy))
                      for dy in range(round(radius * .35), round(radius * 1.2) + 1)),
                  "missing raised shoulder")
    return {"center": [cx + box[0], cy + box[1]], "horizontal": max(rows), "vertical": max(cols)}


def check_themes(editor, phase):
    result = {}
    for theme in (0, 1):
        routes.cmd(editor, "COLORTHEME " + str(theme))
        normal = capture(editor, f"{phase}-{theme}")
        metrics = crossing_pixels(editor, normal, True)
        width, height = normal.size
        strip = (round(.88 * width), height - round(20 * editor.scale), width, height)
        press_f8(editor)
        toggled = capture(editor, f"ortho-{theme}")
        press_f8(editor)
        restored = capture(editor, f"restored-{theme}")

        def difference(other):
            delta = ImageChops.difference(normal.crop(strip), other.crop(strip))
            return sum(ImageStat.Stat(delta).sum)

        change, back = difference(toggled), difference(restored)
        w.require(change > 400 and back < change * .2, "F8 did not toggle and restore status")
        result[theme] = dict(metrics, changed=change, restored=back)
    return result


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "source", "palette", "out"):
        parser.add_argument("--" + name, type=w.checked, required=True)
    args = parser.parse_args()
    w.require(os.name == "nt" and not args.out.exists() and not args.out.is_relative_to(args.source),
              "fresh Windows output outside source required")
    w.require(len({w.checked(os.environ[v]).resolve() for v in ("TEMP", "TMP", "TMPDIR")}) == 1,
              "TEMP mismatch")
    w.require(shutil.disk_usage(args.out.parent).free > 150 * 1024 ** 2, "insufficient space")
    source = w.checked(args.source / "A.dwg")
    before = w.sha(source)
    binary = w.sha(args.exe)
    args.out.mkdir()
    drawing = args.out / "crossing.dwg"
    shutil.copyfile(source, drawing)
    with w.launch(args, "draw", drawing) as e:
        w.ready(e, drawing)
        routes.cmd(e, "ZOOM E")
        start = w.topology(e)
        routes.draw(e, "PIDPIPE", [[180, 300, 0], [620, 300, 0]])
        routes.draw(e, "PIDPIPE", [[400, 150, 0], [400, 490, 0]])
        table = w.topology(e)
        w.require(len(table["pipe_segments"]) == len(start["pipe_segments"]) + 2
                  and table["fittings"] == start["fittings"], "unexpected fitting or segment")
        w.require(len(table["pipe_lines"]) == len(start["pipe_lines"]) + 2, "false connection")
        live = check_themes(e, "live")
        routes.cmd(e, "UNDO")
        w.require(len(w.topology(e)["pipe_segments"]) == len(start["pipe_segments"]) + 1, "undo")
        undone = crossing_pixels(e, capture(e, "undo"), False)
        routes.cmd(e, "REDO")
        w.require(w.topology(e) == table, "redo")
        w.op(e, "save", path=str(drawing))
        w.saved(e)
    w.done(e)
    with w.launch(args, "cold", drawing) as e:
        w.ready(e, drawing)
        w.require(w.topology(e) == table, "cold topology changed")
        routes.cmd(e, "ZOOM E")
        cold = check_themes(e, "cold")
        w.op(e, "save", path=str(drawing))
        w.saved(e)
    w.done(e)
    w.require(w.sha(source) == before and w.sha(args.exe) == binary, "input changed")
    report = dict(exe=binary, source=before, live=live, undo=undone, cold=cold, clean_exits=2,
                  keyboard="WM_KEYDOWN/WM_KEYUP F8", physical_input=False)
    (args.out / "receipt.json").write_text(json.dumps(report, indent=2), encoding="utf8")
    print("PASS two clean exits, crossing pixels, cold topology and F8 in both themes")


if __name__ == "__main__":
    main()
