"""Regression checks for the live conversion boards, independent of native PNG review."""
import json

from conftest import DOCS


def _labels(node):
    if isinstance(node, dict):
        if "content" in node and node.get("enabled", True):
            yield node["content"]
        if node.get("enabled", True):
            for key, value in node.items():
                if key != "metadata":
                    yield from _labels(value)
    elif isinstance(node, list):
        for item in node:
            yield from _labels(item)


def _boards():
    source = (DOCS / "design/pid-studio-v2.pen").read_text(encoding="utf-8")
    return {board["id"]: board for board in json.loads(source)["children"]}


def test_conversion_navigation_and_review_groups():
    boards = _boards()
    nav = set(_labels(boards["v2ShC"]))
    assert {"智能转换", "批量转换", "图纸核对", "SPPID 文件"} <= nav
    assert {"选择图纸文件", "选择文件夹"} <= set(_labels(boards["v2S01"]))
    assert {"选择 .pid 文件", "选择 .zip 备份包"} <= set(_labels(boards["v2S06"]))
    assert {"核对", "导出 .pid + XML"} <= set(_labels(boards["v2S02"]))
    labels = set(_labels(boards["v2S03"]))
    assert {"采纳确认 (A)", "驳回 (R)", "定位", "导出", "P&ID 属性", "识别来源与依据（只读）"} <= labels
    assert boards["v2S10b"]["ref"] == "v2S03"
    assert boards["v2S10b"]["theme"] == {"mode": "dark"}


def test_export_boards_distinguish_local_checks_from_vendor_verification():
    boards = _boards()
    for key in ("v2S05", "v2S05b"):
        labels = list(_labels(boards[key]))
        assert any(".pid + XML" in label for label in labels)
        assert {"输出目录", "种子模板", "同步导出对照 PDF"} <= set(labels)
        assert {"写出智能图纸文件（.pid）", "写出配套属性与结构 XML"} <= set(labels)
        assert any("已写" in label and "未写" in label for label in labels)
        assert any("未写原因" in label for label in labels)
        assert "① XML 样本对照" in labels
        assert "② 打开智能图纸" in labels
        assert "③ 发布结果比对" in labels
        assert labels.count("SPPID 未验证") == 2
    assert {"定位修复", "未执行 · 位号冲突"} <= set(_labels(boards["v2S05"]))
    assert {"仅导出已通过的 82 张图纸", "未执行 · 等待导出 XML"} <= set(_labels(boards["v2S05b"]))
