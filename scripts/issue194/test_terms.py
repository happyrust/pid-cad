import pytest

from engineering import render_atlas, identity


def test_atlas_includes_search_code_and_alias(tmp_path):
    item = dict(path="Piping/Valves/ Gate Valve Type 2.sym", title="闸阀 2 型",
                kind="PipingComp", code="AB42", role="element", index={}, usage=5,
                type_code="VALVE_GATE", error=None, ports=[], marks=[], sha256="a", view_sha256="b")
    render_atlas([item], tmp_path)
    page = (tmp_path / "index.html").read_text(encoding="utf8")
    assert "AB42" in page
    assert "闸板阀" in page
    assert "Piping/Valves/ Gate Valve Type 2.sym" in page


def test_rank_by_real_references_not_stock_or_missing():
    from terms import reconcile
    paths = ["Piping/ X.sym", "Piping/X.sym", "Piping/Y.sym"]
    rows = [dict(path=p, id=identity("L", p), usage=n, stock=s, role="element",
                 sha256="a") for p, n, s in zip(paths, [3, 3, 0], [0, 1, 90])]
    counts = {paths[0]: 3, paths[1]: 3, "missing.sym": 40}
    ranked, summary = reconcile("L", rows[::-1], counts, {paths[1]: 1, paths[2]: 90})
    assert [r["path"] for r in ranked] == paths[:2]
    assert summary["top_100"] == 6 and summary["references"] == 46
    assert summary["stock"] == 91 and summary["missing"] == {"missing.sym": 40}
    for change in [dict(id=identity("other", paths[0])), dict(usage=4), dict(stock=1),
                   dict(role="placeholder")]:
        with pytest.raises(ValueError):
            reconcile("L", [rows[0] | change, *rows[1:]], counts, {paths[1]: 1, paths[2]: 90})


def test_scope_never_transfers_by_content_and_placeholders_stay_excluded():
    from terms import worksheet, GLOBE
    path = next(iter(GLOBE))
    entry = dict(path=path, title="截止阀", code="V", role="element", usage=10, stock=0,
                 index={}, id="x", type_code="VALVE_GLOBE", error=None, sha256="s", port_sheet=6)
    spec = dict(family=GLOBE[path], source=dict(symbol_sha256="s", view=6), nominal="DN50", angle_deg=0)
    record, = worksheet([entry], "v", [spec])
    assert "DN50" in record["接管"] and record["术语状态"] == "待核"
    copy = entry | dict(path="Piping/Other.sym", id="y")
    assert all(r["接管"] == "待核" for r in worksheet([entry, copy], "v", [spec]))
    placeholder = entry | dict(role="placeholder", usage=0, error="unknown")
    blank, = worksheet([placeholder], "v", [spec])
    assert all(blank[k] == "排除" for k in ["可查", "放置", "接管", "映射", "导出"])
    for changes in [dict(port_sheet=2), dict(usage=0), dict(error="unconfirmed origin")]:
        row, = worksheet([entry | changes], "v", [spec])
        assert row["接管"] == "待核"
