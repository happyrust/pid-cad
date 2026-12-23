from copy import deepcopy

import pytest

import verify_network_matrix as matrix


def run():
    return dict(programs={"test": "a"}, resources="r", inputs={"stem": "b"}, cases={"A00": 1},
                loops={}, new_conflicts=[], baseline_seal="s")


@pytest.mark.parametrize("key", list(run()))
def test_run_drift_is_visible(key):
    previous = run()
    other = deepcopy(previous)
    matrix.repeat(previous, other)
    other[key] = "different"
    with pytest.raises(ValueError):
        matrix.repeat(previous, other)


def test_repeated_failure_is_not_validated():
    previous = dict(run(), loops={"sheet": ["X"]})
    with pytest.raises(ValueError):
        matrix.repeat(previous, deepcopy(previous))


def test_reused_directory_rejected_even_if_seal_matches(tmp_path):
    with pytest.raises(ValueError, match="independent"):
        matrix.verify(tmp_path, tmp_path, tmp_path, ["one"] * 3)


@pytest.mark.parametrize("fault", ["missing", "extra", "receipt", "replaced"])
def test_delivery_rejects_changed_bytes_and_wrong_inventory(tmp_path, fault):
    folder = tmp_path / "full-dwg"
    out = folder / "out"
    out.mkdir(parents=True)
    for suffix in matrix.SUFFIXES:
        (out / ("S" + suffix)).write_bytes(b"sample")
    summary = folder / "summary.json"
    summary.write_bytes(b"report")
    values = dict(bindings={"S": 1}, receipt=matrix.pair.fingerprint(summary),
                  files={p.name: matrix.pair.fingerprint(p) for p in out.iterdir()})
    matrix.pair.dump(tmp_path / "receipt-dwg.json", values)
    assert matrix.delivery(tmp_path, "dwg", {"S"}) == values
    if fault == "extra":
        (out / "extra").write_bytes(b"new")
    elif fault == "receipt":
        summary.write_bytes(b"wrong")
    elif fault == "missing":
        (out / "S.pid").unlink()
    else:
        (out / "S.pid").write_bytes(b"wrong")
    with pytest.raises(ValueError):
        matrix.delivery(tmp_path, "dwg", {"S"})


@pytest.mark.parametrize("token", ["C24", "R007"])
def test_rebuilt_reversal_cohort_uses_pinned_priority_identity(token):
    rows = {"A00": {"identity": {"stem": "A00"}},
            token: {"identity": {"stem": "F02", "priority": True}},
            "C28": {"identity": {"stem": "F03", "priority": False}}}
    matrix.check_cohort(rows, {"A00": 2, token: 2, "branch": 4})
    with pytest.raises(ValueError):
        matrix.check_cohort(rows, {"A00": 2, "C28": 2, "branch": 4})
    rows["C28"]["identity"]["priority"] = True
    with pytest.raises(ValueError):
        matrix.check_cohort(rows, {"A00": 2, token: 2, "branch": 4})


def test_rebuilt_branch_reversals_must_cover_four_separate_sheets():
    rows = [{"source": {"stem": stem, "handle": str(i)}}
            for i, stem in enumerate(("F01", "F02", "F03", "F04"))]
    rows.extend({"source": {"stem": "A00", "token": "A00", "handle": str(i)}} for i in range(2))
    rows.extend({"source": {"stem": "F05", "token": "R007", "handle": str(i)}} for i in range(2))
    matrix.check_reversal_inputs(rows)
    rows[1]["source"]["stem"] = "F01"
    with pytest.raises(ValueError, match="four"):
        matrix.check_reversal_inputs(rows)
    rows[1]["source"]["handle"] = "0"
    with pytest.raises(ValueError, match="duplicated"):
        matrix.check_reversal_inputs(rows)
