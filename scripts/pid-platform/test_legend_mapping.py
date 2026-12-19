"""User-visible contract for the independent conversion mapping screen."""
from pathlib import Path
import json

ROOT = Path(__file__).resolve().parents[2]
DESIGN = ROOT / "docs" / "pid-platform" / "design"


def labels(node):
    if node.get("type") == "text":
        yield node.get("content", "")
    for child in node.get("descendants", {}).values():
        yield from labels(child)
    for child in node.get("children", []):
        yield from labels(child)


def test_mapping_boards_are_part_of_convert():
    pen = json.loads((DESIGN / "pid-studio-v2.pen").read_text(encoding="utf-8"))
    boards = {b["id"]: b for b in pen["children"]}
    nav = list(labels(boards["v2ShC"]))
    assert nav.index("批量转换") < nav.index("图例映射") < nav.index("图纸核对")
    assert boards["v2S11"]["ref"] == "v2ShC"
    assert boards["v2S11d"]["ref"] == "v2S11"
    assert len(pen["variables"]) == 37
    contents = set(labels(boards["v2S11"]))
    assert {"源符号", "原图与元件对照", "平台元件", "预览影响", "待补库"} <= contents


def test_mapping_workflow_documents_actions():
    actions = next(DESIGN.glob("03-*.md")).read_text(encoding="utf-8")
    for action in ["locate", "preview", "commit", "missing", "preset", "undo", "reload"]:
        assert f"s11.{action}" in actions
