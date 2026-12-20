import io
import zipfile

import freeze_sheet_corpus as freeze


def fixture(tmp_path):
    src, ref, bk = [tmp_path / n for n in ("orig", "refs", "backups")]
    for d in (src, ref, bk):
        d.mkdir()
    (src / "in.dwg").write_bytes(b"cad")
    (ref / "manual.pid").write_bytes(b"pid")
    (ref / "manual_Data.xml").write_text("<ok/>", encoding="utf-8")
    (ref / "manual_Meta.xml").write_bytes(b"<broken>\0")
    with zipfile.ZipFile(bk / "pack.zip", "w") as z:
        for role, data in (("PlantData", b"pid"), ("RefData", b"seed")):
            stream = io.BytesIO()
            with zipfile.ZipFile(stream, "w") as nested:
                nested.writestr("sample.pid", data)
            z.writestr(role + ".zip", stream.getvalue())
    return ["--originals", str(src), "--references", str(ref), "--backups", str(bk)]


def test_manifest_preserves_errors_and_detects_changed_source(tmp_path):
    args = fixture(tmp_path)
    path = str(tmp_path / "snapshot.json")
    assert freeze.main(args + ["--out", path]) == 0
    assert freeze.main(args + ["--out", path]) == 2
    assert freeze.main(args + ["--verify", path]) == 0
    info = freeze.inventory(*(tmp_path / n for n in ("orig", "refs", "backups")))
    assert info["reference_status"][0]["in_backup"]
    assert "invalid" in info["reference_status"][0]["Meta"]
    assert len(info["backups"][0]["templates"]) == 1
    (tmp_path / "orig" / "in.dwg").write_bytes(b"new")
    assert freeze.main(args + ["--verify", path]) == 1


def test_separation_and_template_exclusion(tmp_path):
    args = fixture(tmp_path)
    assert freeze.main(args + ["--out", str(tmp_path / "refs" / "capture")]) == 2
    assert freeze.main(args + ["--references", args[1], "--out", str(tmp_path / "capture")]) == 2
    (tmp_path / "refs" / "manual.pid").write_bytes(b"seed")
    info = freeze.inventory(*(tmp_path / n for n in ("orig", "refs", "backups")))
    assert not info["reference_status"][0]["in_backup"]
