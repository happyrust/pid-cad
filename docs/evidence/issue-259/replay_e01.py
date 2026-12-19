"""#259. Replay isolated, non-production Windows editor checks against the joint A/B pair.

Requires Python 3.11+, Pillow, the repo's hidden_desktop helper, and the verified
private optional palette. Use the environment setup in README.md.
"""
import argparse
import ctypes
import ctypes.wintypes as wt
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import time

from PIL import Image, ImageChops, ImageStat
from hidden_desktop import HiddenEditor


def require(condition, description):
    if not condition:
        raise RuntimeError(description)


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def checked(path):
    path = Path(path)
    require(path.is_absolute() and path.resolve().drive.upper() in ("D:", "E:"), "local D/E path required")
    require(all(not p.is_symlink() and not (p.exists() and p.stat(follow_symlinks=False).st_file_attributes & 1024)
                for p in [path, *path.parents]), "linked path")
    return path


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def launch(args, name, *drawings):
    folder = checked(args.out / name)
    temp = folder / "temp"
    return HiddenEditor(args.exe, port(), folder, [*drawings, "--new-instance", "--backend", "vulkan"],
                        temp=temp, env={"TMPDIR": str(temp), "OCS_PID_SYMBOLS": str(args.palette)})


def op(editor, method, **kwargs):
    status, body = editor.op(method, kwargs)
    require(status == 200 and body.get("ok"), (method, status, body.get("code")))
    return body.get("result") or {}


def until(predicate, seconds=40):
    deadline = time.monotonic() + seconds
    while not predicate():
        require(time.monotonic() < deadline, "editor did not reach expected state")
        time.sleep(.15)


def active(e):
    return Path(next(doc["path"] for doc in e.documents() if doc["id"] == e.document()))


def ready(e, *files):
    e.wait_ready(100)
    e.find_window(60)
    until(lambda: all(any(d.get("path") and Path(d["path"]).resolve() == f.resolve()
                          for d in e.documents()) for f in files))
    op(e, "commands", cmd="PIDSCREEN editor")
    time.sleep(.5)


def done(e):
    require(any("closed by WM_CLOSE, exit code 0" in line for line in e.log), "unclean exit")


def saved(e):
    until(lambda: not any(d["dirty"] for d in e.documents() if not d["start"]))


def topology(e):
    return op(e, "commands", cmd="PIDTOPOLOGY")["topology"]


def capture(e, label):
    time.sleep(.55)
    f = e.capture(label)
    require(f, "missing capture")
    im = Image.open(f).convert("RGB")
    im.thumbnail((1050, 670))
    im.save(e.out / (label + "-thumb.png"))
    return im


def pair(args, a, b):
    result = {}
    for turn, order in enumerate(((b, a), (a, b))):
        with launch(args, "pair-" + str(turn), *order) as e:
            ready(e, *order)
            docs = [d for d in e.documents() if not d["start"]]
            require(len(docs) == 2, "duplicate document")
            target = order[-1]
            if active(e) != target:
                dest = next(d for d in docs if Path(d["path"]) == target)
                op(e, "activate", document_id=dest["id"])
                until(lambda: active(e) == target)
            key = target.name
            table = topology(e)
            require(len(table["connectors"]) == 1, "connector count")
            conn = table["connectors"][0]
            require(conn["kind"] == ("pipe_out" if target == a else "pipe_in"), "direction")
            require(conn["peer_drawing"] == ("E01-B" if target == a else "E01-A"), "peer number")
            require(conn["peer"].startswith("e01:") and conn["line_tag"] == "L-1001", "manual link")
            result[key] = table
            op(e, "commands", cmd="ZOOM E")
            op(e, "commands", cmd="COLORTHEME 0")
            dark = capture(e, "dark")
            op(e, "commands", cmd="COLORTHEME 1")
            light = capture(e, "light")
            require(min(ImageStat.Stat(ImageChops.difference(dark, light)).mean) > 45, "theme change")
            require(len(e.bounds("PID_EDITOR:")) >= 10, "editor widgets")
            op(e, "commands", cmd="QSAVE")
            time.sleep(.7)
            saved(e)
            require(topology(e) == table, "topology changed on save")
        done(e)
    for source, dest in ((a, b), (b, a)):
        edge = result[source.name]["connectors"][0]
        peer = result[dest.name]["connectors"][0]
        require(json.loads(edge["peer"][4:])["handle"] == peer["handle"], "reverse handle")
    for i, f in enumerate((a, b)):
        with launch(args, "cold-" + str(i), f) as e:
            ready(e, f)
            require(topology(e) == result[f.name], "cold topology")
            require(not any(d["dirty"] for d in e.documents()), "cold dirty")
            capture(e, "cold")
        done(e)
    return result


def lock_retry(args, a, b):
    before, other = sha(a), sha(b)
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateFileW.argtypes = [wt.LPCWSTR, wt.DWORD, wt.DWORD, wt.LPVOID, wt.DWORD, wt.DWORD, wt.HANDLE]
    kernel.CreateFileW.restype = wt.HANDLE
    kernel.CloseHandle.argtypes = [wt.HANDLE]
    with launch(args, "lock", a) as e:
        ready(e, a)
        old = topology(e)
        op(e, "commands", cmd="ZOOM E")
        op(e, "commands", cmd="PIDPIPE signal")
        for pt in [[130, 280, 0], [360, 280, 0]]:
            op(e, "input", kind="point", point=pt, space="wcs")
        op(e, "input", kind="enter")
        require(any(t["dirty"] for t in e.documents()), "edit missing")
        h = kernel.CreateFileW(str(a), 0x80000000, 1, None, 3, 0, None)
        require(h not in (None, ctypes.c_void_p(-1).value), "could not lock test copy")
        try:
            rc, response = e.op("save", {"path": str(a)})
            require(rc >= 400 and not response.get("ok") and response.get("error"), "write should fail")
            require(sha(a) == before and any(t["dirty"] for t in e.documents()), "lost pending edit")
            capture(e, "denied")
        finally:
            kernel.CloseHandle(h)
        op(e, "save", path=str(a))
        saved(e)
        require(sha(a) != before and sha(b) == other and topology(e) == old, "retry changed other data")
        capture(e, "restored")
    done(e)
    with launch(args, "after-retry", a) as e:
        ready(e, a)
        require(topology(e) == old and sha(b) == other, "retry cold reopen")
    done(e)
    return {"before": before, "after": sha(a), "other": other, "failed_status": rc}


def main():
    parser = argparse.ArgumentParser()
    for name in ("exe", "source", "palette", "out"):
        parser.add_argument("--" + name, type=checked, required=True)
    args = parser.parse_args()
    require(os.name == "nt" and not args.out.exists(), "use a fresh Windows evidence directory")
    require(len({checked(os.environ[v]).resolve() for v in ("TEMP", "TMP", "TMPDIR")}) == 1, "TEMP mismatch")
    require(shutil.disk_usage(args.out.parent).free > 110 * 1024 ** 2, "space")
    require(args.exe.is_file() and args.palette.is_file(), "missing inputs")
    require(not args.out.is_relative_to(args.source), "source must stay read-only")
    originals = [args.source / name for name in ("A.dwg", "B.dwg", "reference.dxf")]
    before = [sha(checked(path)) for path in originals]
    args.out.mkdir()
    a, b = [args.out / f.name for f in originals[:2]]
    for src, dst in zip(originals, (a, b)):
        shutil.copyfile(src, dst)
    receipt = {"processes": 6, "exe": sha(args.exe), "inputs": before, "palette": sha(args.palette),
               "ui_input": "loopback commands", "physical_input": False}
    receipt["drawings"] = pair(args, a, b)
    receipt["protected_save"] = lock_retry(args, a, b)
    require([sha(f) for f in originals] == before, "source changed")
    (args.out / "receipt.json").write_text(json.dumps(receipt, ensure_ascii=False, indent=2), encoding="utf8")
    print("PASS: two sheets, both themes, fresh process readback, protected save, six clean exits")


if __name__ == "__main__":
    main()
