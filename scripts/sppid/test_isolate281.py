"""Offline controls for #281. Only synthetic identifiers and public sheet codes."""

import importlib.util
import json
from copy import deepcopy
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
TOOL = ROOT / "docs/handoff/issue-281/isolate281.py"
SPEC = importlib.util.spec_from_file_location("isolate281", TOOL)
audit = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(audit)

# Independent expected edges from the published #184 offline comparison, in current order.
PRIOR = (14, 15, 16, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 31)
RISK = [f"F02-S{n:03}" for n in range(9, 24)]
ALSO_BLOCKED = {RISK[i] for i in (0, 1, 2, 6, 14)}


def cohort():
    previous = dict(zip(RISK, (f"F02-S{n:03}" for n in PRIOR), strict=True))
    previous["F01"] = "F01"
    history = {k: "old-" + k for k in previous.keys() | set(previous.values())}
    current = {k: history[v] for k, v in previous.items()}
    return previous, history, current


@pytest.mark.parametrize("sheet", RISK)
def test_wrong_fresh_missing_and_correct(sheet):
    previous, history, current = cohort()
    assert audit.compare_ids(previous, history, current) == {
        "unchanged": 16,
        "reused": [],
        "unverified": [],
    }
    for token in (history[sheet], "unassigned"):
        changed = {**current, sheet: token}
        # One switched entry may collide with the legitimate successor in the same batch.
        if len(set(changed.values())) != len(changed):
            with pytest.raises(ValueError):
                audit.compare_ids(previous, history, changed)
        else:
            assert audit.compare_ids(previous, history, changed) == {
                "unchanged": 15,
                "reused": [sheet] if token == history[sheet] else [],
                "unverified": [sheet],
            }
    current.pop(sheet)
    with pytest.raises(ValueError):
        audit.compare_ids(previous, history, current)


def test_original_wrong_batch_is_locally_unique():
    previous, history, _ = cohort()
    actual = {k: history[k] for k in previous}
    assert len(set(actual.values())) == len(actual)
    assert audit.compare_ids(previous, history, actual) == {
        "unchanged": 1,
        "reused": RISK,
        "unverified": RISK,
    }


def test_derive_groups_and_keep_chain_terminals_out_of_current():
    previous, _, _ = cohort()
    assert audit.chains(previous) == [
        ["F02-S009", "F02-S014", "F02-S020", "F02-S026"],
        ["F02-S010", "F02-S015", "F02-S021", "F02-S027"],
        ["F02-S011", "F02-S016", "F02-S022", "F02-S028"],
        ["F02-S012", "F02-S018", "F02-S024"],
        ["F02-S013", "F02-S019", "F02-S025"],
        ["F02-S017", "F02-S023", "F02-S031"],
    ]


@pytest.mark.parametrize(
    "previous",
    [
        {"a": "b", "b": "a"},
        {"a": "c", "b": "c"},
        {"a": "c", "b": "b", "x": "y", "y": "x"},
        {"a": "b", "b": "b"},
        {"a": ""},
    ],
)
def test_invalid_lineage(previous):
    with pytest.raises(ValueError):
        audit.chains(previous)


@pytest.mark.parametrize("sheet", RISK)
def test_all_previous_decisions_expire_on_source_change(sheet):
    sample = {
        "scope": "project",
        "source_id": "locked-instance",
        "frame": sheet,
        "revision": "0",
        "hash": "source",
        "handle": 7,
        "members": [7, 8],
        "labels": [40],
        "raw": ["BV1234A"],
        "state": "paired",
    }
    assert audit.same_instance(sample, deepcopy(sample))
    for k, value in {
        "scope": "other",
        "frame": "other",
        "revision": "1",
        "hash": "next",
        "handle": 8,
        "members": [7, 8, 9],
        "labels": [41],
        "raw": ["BV1234"],
    }.items():
        assert not audit.same_instance(sample, {**sample, k: value})
    assert not audit.same_instance({}, {})
    assert not audit.same_instance(sample, {**sample, "members": [7, 7]})


def public_scope():
    data = audit.inventory()
    previous = dict.fromkeys(sorted(data))
    moved, _, _ = cohort()
    for k in previous:
        previous[k] = moved.get(k, k)
    current = {
        k: [
            str(int(v != k)),
            str(int(k != "F03-S002" and not data[k]["duplicate_groups"])),
        ]
        for k, v in previous.items()
    }
    return previous, current, {k: {} for k in RISK}, data


def test_recheck_intersection_and_mapping_deltas():
    result = audit.isolate(*public_scope())
    assert result["approved"] is False and result["new_product"] == "NOT_RUN"
    assert result["matrix"] == {
        "identity_only": 10,
        "both": 5,
        "duplicate_only": 27,
        "neither": 49,
    }
    assert (
        result["population"] == 92
        and result["regular"] == 91
        and result["historical_unchanged"] == 77
    )
    assert result["status"] == "HOLD" and result["groups"] == 6
    rows = {x["sheet"]: x for x in result["held"]}
    assert sorted(rows) == RISK
    assert {s for s, x in rows.items() if not x["precheck_pass"]} == ALSO_BLOCKED
    assert sum(x["mapping"]["duplicate_groups"] for x in rows.values()) == 25
    assert sum(x["mapping"]["duplicate_hits"] for x in rows.values()) == 52
    for subset, expected in (
        (RISK, (57, 132, 9)),
        (set(RISK) - ALSO_BLOCKED, (53, 122, 3)),
    ):
        assert (
            tuple(
                sum(rows[s]["mapping"][key] for s in subset)
                for key in ("extended_bodies", "extra_strokes", "new_holds")
            )
            == expected
        )
    assert rows["F02-S016"]["reasons"] == ["document_conflict", "members_changed"]
    assert rows["F02-S013"]["mapping"]["extended_bodies"] == 0
    assert rows["F02-S013"]["status"] == "HOLD"
    assert rows["F02-S015"]["reasons"] == [
        "document_conflict",
        "duplicate_tag",
        "members_changed",
        "mapping_pending",
    ]


@pytest.mark.parametrize("sheet", RISK)
def test_missing_row_and_reversed_prior_flags(sheet):
    previous, current, details, counts = public_scope()
    current[sheet][-1] = str(1 - int(current[sheet][-1]))
    with pytest.raises(ValueError):
        audit.isolate(previous, current, details, counts)
    previous, current, details, counts = public_scope()
    counts.pop(sheet)
    with pytest.raises(ValueError):
        audit.isolate(previous, current, details, counts)


def test_no_partial_group_or_added_approval():
    previous, current, details, counts = public_scope()
    previous["F02-S012"] = "F02-S012"
    with pytest.raises(ValueError):
        audit.isolate(previous, current, details, counts)


def test_same_counts_swapped_predecessor():
    previous, current, details, counts = public_scope()
    a, b = "F02-S020", "F02-S021"
    previous[a], previous[b] = previous[b], previous[a]
    with pytest.raises(ValueError):
        audit.isolate(previous, current, details, counts)


@pytest.mark.parametrize("uid", ["", " ", "A\n", None, True, 4, "UNVERIFIED", "未核实"])
def test_invalid_document_value(uid):
    with pytest.raises(ValueError):
        audit.compare_ids({"a": "a"}, {"a": uid}, {"a": uid})


def test_stale_or_conflicting_instance():
    x = {
        "scope": "P",
        "frame": "f",
        "revision": "0",
        "hash": "v",
        "handle": 1,
        "members": [1, 2],
        "labels": [4],
        "raw": ["BV1234A"],
        "state": "paired",
    }
    for bad in (
        {"valve_hold": "review"},
        {"members": [1, 2, 4]},
        {"members": [1, True]},
        {"labels": []},
        {"labels": [4, 4]},
        {"handle": True},
        {"raw": [""]},
        {"revision": ""},
        {"scope": "UNKNOWN"},
        {"state": "competing"},
    ):
        row = {**x, **bad}
        assert not audit.same_instance(row, row)


@pytest.mark.parametrize(
    "raw", [b'{"one":1,"one":2}', b'{"a":NaN}', b'{"a":Infinity}', b'{"a":1e999}']
)
def test_strict_json(raw):
    with pytest.raises(ValueError):
        audit.decode(raw)


def test_cli_invalid_manifest_does_not_disclose_names(tmp_path, capsys):
    import hashlib

    path = tmp_path / "PRIVATE-NAME.json"
    raw = b'{"batch":"PRIVATE-ID","pins":{},"reference":"wrong"}'
    path.write_bytes(raw)
    for seal in ("", "0" * 64, hashlib.sha256(raw).hexdigest()):
        assert audit.main(["--manifest", str(path), "--seal", seal]) == 2
        out = capsys.readouterr()
        assert json.loads(out.out) == {"approved": False, "status": "INVALID_EVIDENCE"}
        assert not out.err and "PRIVATE" not in out.out


def test_input_seal_rejects_alias(tmp_path):
    import hashlib

    raw = b"{}"
    path = tmp_path / "original.json"
    path.write_bytes(raw)
    digest = hashlib.sha256(raw).hexdigest()
    assert audit.sealed(path, digest) == raw
    (tmp_path / "alias.json").hardlink_to(path)
    with pytest.raises(ValueError):
        audit.sealed(path, digest)


@pytest.mark.parametrize("field", ["reference", "batch", "pins"])
def test_manifest_requires_locked_scope(field, tmp_path):
    import hashlib

    data = {
        "reference": audit.REFERENCE,
        "batch": audit.BATCH,
        "pins": dict.fromkeys(audit.PINS, "f" * 64),
    }
    data[field] = "other"
    path = tmp_path / "manifest.json"
    raw = json.dumps(data).encode()
    path.write_bytes(raw)
    with pytest.raises(ValueError):
        audit.load_evidence(path, hashlib.sha256(raw).hexdigest())


def test_manifest_seal_rejects_substitution(tmp_path):
    path = tmp_path / "manifest.json"
    path.write_bytes(b"{}")
    with pytest.raises(ValueError):
        audit.load_evidence(path, "1" * 64)


def synthetic_release(folder):
    """Small synthetic packages with the public scope, no drawing files or private IDs."""
    import csv
    import hashlib
    import io
    import zipfile

    previous, flags, _, _ = public_scope()
    slots, retired = audit.transition()
    entries = {}

    def dig(raw):
        return hashlib.sha256(raw).hexdigest()

    def save(n, file, obj):
        r = folder / f"C281-R{n}"
        r.mkdir(exist_ok=True)
        data = obj if isinstance(obj, bytes) else json.dumps(obj).encode()
        (r / file).write_bytes(data)
        entries.setdefault(n, {})[file] = dig(data)

    def archive(tables):
        zbuf = io.BytesIO()
        with zipfile.ZipFile(zbuf, "w") as z:
            for name, rows in tables.items():
                data = io.StringIO()
                w = csv.writer(data)
                w.writerow(range(len(rows[0])))
                w.writerows(rows)
                z.writestr(name, data.getvalue())
        return zbuf.getvalue()

    offline = {"native": "NOT_RUN", "approved": False}

    def seal(n):
        release = {
            **offline,
            "candidate": "173d0df052" if n == 20 else audit.C_TOOL,
            "pins": entries[n].copy(),
        }
        if n in (20, 27):
            release["integrated"] = audit.HISTORY
        if n == 26:
            release["state"] = "OPEN"
        save(n, "verified-release.json", release)
        return entries[n]["verified-release.json"]

    roster = []
    for k, v in slots.items():
        stable = not k.startswith("F02-")
        kind = (
            "legend" if k in audit.LEGENDS else "flow" if k == "F03-S002" else "process"
        )
        roster.append([k, v, kind, stable, stable, 1, 1, 0, 0, True, "unused"])
    baseline = {"unchanged": 77, "renumbered": 15, "unverified": RISK, "reused": RISK}
    for i in (1, 2):
        save(
            9,
            f"map-{i}.json",
            {"map": roster, "retired": sorted(retired), "signed_off": False},
        )
        save(24, f"continuity-{i}.log", baseline)
    current = []
    old = {}
    for k, v in previous.items():
        current.append([k, 200, 150, 180, 0, 0, 0, 1, 1, 1, 0, 0, 0, 0, 0, *flags[k]])
        old[k] = {
            "previous": v,
            "counts": {
                "models": 200,
                "relations": 150,
                "bindings": 180,
                "symbols": 0,
                "equipment": 0,
                "empty_equipment": 0,
            },
        }
    docs = [[k, v, int(k == v), 1, *([0] * 10)] for k, v in previous.items()]
    for i in range(4):
        save(
            20,
            f"document-census-{i}.json",
            {**offline, "rows": docs, "continuity": baseline},
        )
        save(
            20,
            f"integration-{i}.json",
            {**offline, "continuity": baseline, "rows": old},
        )
    save(
        26,
        "C281-status-review.zip",
        archive(
            {
                "01-continuity.csv": [[k, previous[k], 1, 1] for k in RISK],
                "07-current.csv": current,
            }
        ),
    )
    save(27, "source-seals.json", {f"C281-R{n}": seal(n) for n in (20, 24, 26)})
    rows = []
    physical = []
    ids = []
    inverse = {v: k for k, v in previous.items()}
    for i, k in enumerate(RISK):
        e = [
            k,
            previous[k],
            "retained" if k in inverse else "retired",
            inverse.get(k, ""),
        ]
        prior = 156 + (i < 14)
        wrong = 131 + (i < 3)
        common = 11 + (i < 12)
        same = 61 + (i < 1)
        blank = 25 + (i < 9)
        rows.append(
            [
                *e,
                200,
                180,
                150,
                common,
                0,
                0,
                0,
                0,
                0,
                prior,
                prior,
                common,
                0,
                0,
                0,
                0,
                0,
                0,
                wrong,
                wrong,
                0,
            ]
        )
        details = [180, 180, 180, prior, wrong, wrong, same, blank, 0, 0, 0, 0]
        physical.append([*e, *details])
        ids.append(
            [
                k,
                previous[k],
                "已改号" if k in inverse else "已移除",
                inverse.get(k, "无"),
                *details,
            ]
        )
    groups = audit.chains(previous)
    links = [
        [i, j, k, g[j + 1]]
        for i, g in enumerate(groups, 1)
        for j, k in enumerate(g[:-1])
    ]
    save(
        27,
        "C281-R27-review.zip",
        archive({"01-identity.csv": ids, "02-chains.csv": links}),
    )
    for i in range(4):
        save(
            27,
            f"cohort-{i}.json",
            {
                **offline,
                "rows": rows,
                "rejected": {"wrong": 15, "fresh": 15, "missing": 15},
                "scope": {"retained": 9, "retired": 6},
                "masks": {
                    "other_owner": 1968,
                    "same_number": 1968,
                    "same_name_type": 0,
                    "same_type": 916,
                    "blank_name_type": 384,
                },
                "prior": [177, 0, 0, 0, 0, 0, 2354, 2354, 177],
                "wrong": [0, 0, 0, 0, 0, 0, 1968, 1968, 0],
            },
        )
        save(
            27,
            f"physical-{i}.json",
            {
                **offline,
                "records": physical,
                "chains": groups,
                "census": {
                    "overlap": 1968,
                    "diff_owner": 1968,
                    "other_rep": 1968,
                    "overlap_predecessor": 2354,
                    "blank_name_type": 384,
                    "same_type": 916,
                },
                "cross_rejected": {"wrong_document_owner": 1968},
            },
        )
    pins = {"C281-R27/verified-release.json": seal(27)}
    for i in (1, 2):
        file = f"map-{i}.json"
        pins["C281-R9/" + file] = entries[9][file]
    doc = {"batch": audit.BATCH, "reference": audit.REFERENCE, "pins": pins}
    path = folder / "run" / "manifest.json"
    path.parent.mkdir()
    path.write_bytes(json.dumps(doc).encode())
    return path, dig(path.read_bytes())


def test_full_replay_holds_and_rejects_missing_or_tampered_files(tmp_path, capsys):
    path, seal = synthetic_release(tmp_path)
    args = ["--manifest", str(path), "--seal", seal]
    assert audit.main(args) == 1
    out = capsys.readouterr().out
    r = json.loads(out)
    assert "F02-S031" not in out and str(tmp_path) not in out and seal not in out
    assert len(r["held"]) == 15 and sum(x["precheck_pass"] for x in r["held"]) == 10
    assert r["synthetic_document_controls"] == {"wrong": 15, "fresh": 15, "missing": 15}
    assert r["approved"] is False
    for f in sorted(tmp_path.glob("C281-R*/*")):
        original = f.read_bytes()
        f.write_bytes(original + b" ")
        assert audit.main(args) == 2
        assert json.loads(capsys.readouterr().out) == {
            "approved": False,
            "status": "INVALID_EVIDENCE",
        }
        f.write_bytes(original)
    (tmp_path / "C281-R20" / "integration-3.json").unlink()
    assert audit.main(args) == 2


@pytest.mark.parametrize(
    "field",
    [
        "chains",
        "ordinal",
        "status",
        "same_name",
        "model",
        "representation",
        "edge",
        "orientation",
        "only_counts",
        "readback",
    ],
)
def test_corrupted_observations_are_rejected_even_after_resealing(
    tmp_path, field, capsys
):
    import hashlib

    path, _ = synthetic_release(tmp_path)
    d = tmp_path / "C281-R27"
    release = json.loads((d / "verified-release.json").read_bytes())

    def replace(p, value):
        p.write_bytes(json.dumps(value).encode())
        return hashlib.sha256(p.read_bytes()).hexdigest()

    for i in range(4):
        f = d / f"cohort-{i}.json"
        q = json.loads(f.read_bytes())
        p = d / f"physical-{i}.json"
        x = json.loads(p.read_bytes())
        if field == "chains":
            x["chains"][0][-1], x["chains"][1][-1] = (
                x["chains"][1][-1],
                x["chains"][0][-1],
            )
        elif field == "ordinal":
            q["rows"][0][1] = q["rows"][1][1]
        elif field == "status":
            x["approved"] = True
        elif field == "same_name":
            x["records"][0][12] = 1
        elif field == "model":
            q["rows"][0][8] = 1
        elif field == "representation":
            q["rows"][0][9] = 1
        elif field == "edge":
            q["rows"][0][11] = 1
        elif field == "orientation":
            q["rows"][0][12] = 1
        elif field == "only_counts":
            q["rows"][0][4] += 1
            q["rows"][1][4] -= 1
        elif field == "readback" and i == 3:
            q["rejected"]["fresh"] = 14
        release["pins"][f.name] = replace(f, q)
        release["pins"][p.name] = replace(p, x)
    m = json.loads(path.read_bytes())
    m["pins"]["C281-R27/verified-release.json"] = replace(
        d / "verified-release.json", release
    )
    seal = replace(path, m)
    assert audit.main(["--manifest", str(path), "--seal", seal]) == 2
    assert json.loads(capsys.readouterr().out)["status"] == "INVALID_EVIDENCE"


def test_read_actual_owner_flags():
    previous, _, _, _counts = public_scope()
    rows = [[k, v, int(k == v), 1, *([0] * 10)] for k, v in previous.items()]
    assert audit.document_conflicts(previous, rows) == RISK
    for i, row in enumerate(rows):
        if row[0] not in RISK:
            continue
        for index, value in [
            (0, "unknown"),
            (1, row[0]),
            (2, 1),
            (3, 0),
            (2, False),
            (3, 1.0),
        ]:
            wrong = deepcopy(rows)
            wrong[i][index] = value
            with pytest.raises(ValueError):
                audit.document_conflicts(previous, wrong)
    with pytest.raises(ValueError):
        audit.document_conflicts(previous, rows[:-1])


def test_resealed_row_with_identical_counts_has_wrong_doc(tmp_path, capsys):
    import hashlib

    def rewrite(file, transform):
        obj = json.loads(file.read_bytes())
        transform(obj)
        file.write_bytes(json.dumps(obj).encode())
        return hashlib.sha256(file.read_bytes()).hexdigest()

    manifest, _ = synthetic_release(tmp_path)
    r20 = tmp_path / "C281-R20"
    r27 = tmp_path / "C281-R27"

    def change_doc(obj):
        next(row for row in obj["rows"] if row[0] == "F02-S016")[2] = 1

    d1 = rewrite(r20 / "document-census-3.json", change_doc)
    d2 = rewrite(
        r20 / "verified-release.json",
        lambda x: x["pins"].update({"document-census-3.json": d1}),
    )
    d3 = rewrite(r27 / "source-seals.json", lambda x: x.update({"C281-R20": d2}))
    d4 = rewrite(
        r27 / "verified-release.json",
        lambda x: x["pins"].update({"source-seals.json": d3}),
    )
    lock = rewrite(
        manifest, lambda x: x["pins"].update({"C281-R27/verified-release.json": d4})
    )
    assert audit.main(["--manifest", str(manifest), "--seal", lock]) == 2
    assert json.loads(capsys.readouterr().out)["status"] == "INVALID_EVIDENCE"


def projection():
    previous, _, _, _counts = public_scope()
    history = {k: "old-" + k for k in previous.keys() | set(previous.values())}
    current = {k: history[v] for k, v in previous.items()}
    member = {
        "scope": "local",
        "source_id": "locked-instance",
        "frame": "F02-S016",
        "revision": "0",
        "hash": "locked",
        "handle": 1,
        "members": [1, 2],
        "labels": [4],
        "raw": ["BV1234A"],
        "state": "paired",
    }
    return {
        "reference": audit.REFERENCE,
        "scope": "local",
        "format": "dwg",
        "round": 1,
        "resource": "resource",
        "entry": "batch",
        "history": history,
        "current": current,
        "choices": [{"before": member, "after": deepcopy(member)}],
    }


def test_projection_never_lifts_quarantine(tmp_path, capsys):
    import hashlib

    manifest, seal = synthetic_release(tmp_path)

    def run(obj):
        p = tmp_path / "run" / "projection.json"
        p.write_bytes(json.dumps(obj).encode())
        pin = hashlib.sha256(p.read_bytes()).hexdigest()
        args = [
            "--manifest",
            str(manifest),
            "--seal",
            seal,
            "--projection",
            str(p),
            "--projection-seal",
            pin,
        ]
        assert audit.main(args) == 1
        out = capsys.readouterr().out
        assert all(s not in out for s in ("old-F02", "BV1234", "local", pin, seal))
        return json.loads(out)

    data = projection()
    result = run(data)
    assert result["projection"]["unchanged"] == 92 and len(result["held"]) == 15
    assert result["projection"]["blocked_choices"] == 1
    assert result["status"] == "HOLD" and result["approved"] is False
    data["current"] = {k: data["history"][k] for k in data["current"]}
    data["choices"][0]["after"]["members"].append(9)
    result = run(data)
    assert result["projection"]["reused"] == RISK
    assert result["projection"]["changed_or_unverified"] == 1
    data["current"]["F01"] = "unreviewed-new-token"
    result = run(data)
    assert result["projection"]["unverified"] == ["F01", *RISK]
    assert result["projection"]["additional_holds"] == ["F01"]
    assert result["status"] == "HOLD" and result["approved"] is False


@pytest.mark.parametrize(
    "field",
    [
        "reference",
        "format",
        "round",
        "scope",
        "resource",
        "entry",
        "history",
        "current",
        "choices",
    ],
)
def test_projection_fail_closed(field):
    data = projection()
    data.pop(field)
    with pytest.raises(ValueError):
        audit.review_projection(public_scope()[0], data)


@pytest.mark.parametrize(
    "kind",
    [
        "label",
        "body",
        "missing",
        "foreign",
        "scope",
        "held",
        "fresh",
        "duplicate",
        "repeat",
    ],
)
def test_projection_member_negatives(kind):
    data = projection()
    after = data["choices"][0]["after"]
    if kind == "label":
        after["labels"] = [41]
    if kind == "body":
        after["members"] = [1, 2, 3]
    if kind == "missing":
        after.pop("raw")
    if kind == "foreign":
        after["frame"] = "F02-S022"
    if kind == "scope":
        after["scope"] = "other"
    if kind == "held":
        after["valve_hold"] = "blocked"
    if kind == "fresh":
        after["hash"] = "different"
    if kind in ("duplicate", "repeat"):
        nxt = deepcopy(data["choices"][0])
        if kind == "duplicate":
            nxt["after"].update(handle=5, members=[2, 5])
        data["choices"].append(nxt)
        with pytest.raises(ValueError):
            audit.review_projection(public_scope()[0], data)
    else:
        result = audit.review_projection(public_scope()[0], data)
        assert result["changed_or_unverified"] == 1
        assert result["blocked_choices"] == 1


@pytest.mark.parametrize(
    "m", ["wrong_lock", "unsealed", "unknown", "no_projection", "duplicate", "missing"]
)
def test_projection_invalid_outer_join(m, tmp_path, capsys):
    import hashlib

    manifest, seal = synthetic_release(tmp_path)
    args = ["--manifest", str(manifest), "--seal", seal]
    p = tmp_path / "run" / "projection.json"
    data = projection()
    if m == "unknown":
        data["current"]["UNKNOWN"] = data["current"].pop("F01")
    if m == "duplicate":
        data["current"]["F01"] = data["current"]["F02-S016"]
    if m == "missing":
        del data["history"]["F02-S009"]
    p.write_bytes(json.dumps(data).encode())
    if m != "no_projection":
        args.extend(["--projection", str(p)])
    if m != "unsealed":
        pin = (
            "f" * 64
            if m == "wrong_lock"
            else hashlib.sha256(p.read_bytes()).hexdigest()
        )
        args.extend(["--projection-seal", pin])
    assert audit.main(args) == 2
    assert json.loads(capsys.readouterr().out)["status"] == "INVALID_EVIDENCE"


def test_locked_evidence_summary_matches_independent_public_reference():
    import re

    source = ROOT / "docs/handoff/issue-184/offline-audit-1224.md"
    references = re.findall(
        r"^\| S(\d{3}) \| S(\d{3}) \| (\d+) \| (\d+) \| (\d+) \|$",
        source.read_text(encoding="utf-8-sig"),
        re.MULTILINE,
    )
    assert len(references) == 15
    expected = {f"F02-S{now}": f"F02-S{old}" for now, old, *_ in references}
    assert sorted(expected) == RISK
    assert [int(expected[x][-3:]) for x in RISK] == list(PRIOR)
    assert tuple(sum(int(row[i]) for row in references) for i in (2, 3, 4)) == (
        1968,
        2354,
        177,
    )
    previous, current, details, counts = public_scope()
    result = audit.isolate(previous, current, details, counts)
    assert result["eligible_for_delivery"] is False
    assert result["precheck_pass_held"] == sorted(set(RISK) - ALSO_BLOCKED)
    assert result["both_held"] == sorted(ALSO_BLOCKED)
    assert result["scope"] == "R27_REPLAY_WITH_285_COUNTS"


@pytest.mark.parametrize(
    "attribute",
    [
        "members",
        "labels",
        "frame",
        "scope",
        "hash",
        "revision",
        "handle",
        "raw",
        "state",
    ],
)
def test_equal_but_incomplete_instance_must_stay_unknown(attribute):
    row = projection()["choices"][0]["before"]
    row.pop(attribute)
    assert not audit.same_instance(row, deepcopy(row))


@pytest.mark.parametrize(
    "bad",
    [
        "?",
        " ＯＫ ",
        "NULL",
        "ＵＮＶＥＲＩＦＩＥＤ",
        "NO_RECEIPT",
        "未 核 实",
        "未-签_收",
        "not-run",
        "unknown",
        "pending",
        "待核",
        "{null}",
    ],
)
def test_placeholders_are_never_evidence(bad):
    assert not audit.text(bad)
    assert audit.text("0")
    assert audit.text("BV1200A")


def test_no_public_input_drift(tmp_path, monkeypatch):
    for name in audit.PUBLIC_HASH:
        (tmp_path / name).write_bytes((audit.PUBLIC / name).read_bytes())
    monkeypatch.setattr(audit, "PUBLIC", tmp_path)
    assert len(audit.inventory()) == 92
    for name in audit.PUBLIC_HASH:
        p = tmp_path / name
        raw = p.read_bytes()
        p.write_bytes(raw.replace(b"F02-S016", b"F02-S019"))
        with pytest.raises(ValueError):
            audit.inventory()
        p.write_bytes(raw)


def test_foreign_target_is_not_silently_out_of_scope():
    d = projection()
    d["choices"][0]["after"]["frame"] = "F01"
    result = audit.review_projection(public_scope()[0], d)
    assert result["changed_or_unverified"] == 1
    assert result["additional_holds"] == ["F01"]


@pytest.mark.parametrize(
    "edit", ["reused_text", "reused_member_as_text", "wrong_scope", "unknown_doc"]
)
def test_exclusive_instance_ownership(edit):
    d = projection()
    row = deepcopy(d["choices"][0])
    for side in ("before", "after"):
        row[side].update({"handle": 5, "members": [5, 6], "labels": [7]})
    if edit == "reused_text":
        row["after"]["labels"] = [4]
    if edit == "reused_member_as_text":
        row["after"]["labels"] = [2]
    if edit == "wrong_scope":
        row["after"]["frame"] = "UNVERIFIED"
    if edit == "unknown_doc":
        d["history"]["F02-S014"] = "UNVERIFIED"
    d["choices"].append(row)
    with pytest.raises(ValueError):
        audit.review_projection(public_scope()[0], d)


def test_distinct_sheet_local_numbers_can_coexist_in_quarantine():
    d = projection()
    row = deepcopy(d["choices"][0])
    for side in ("before", "after"):
        row[side]["frame"] = "F02-S015"
    d["choices"].append(row)
    result = audit.review_projection(public_scope()[0], d)
    assert result["blocked_choices"] == 2 and result["changed_or_unverified"] == 0


def test_inconsistent_history_detail_rejected(tmp_path, monkeypatch):
    path, seal = synthetic_release(tmp_path)
    original = audit.check_history

    def disguised(previous, current, identity, cohort, physical):
        cohort["prior"][0] += 1
        return original(previous, current, identity, cohort, physical)

    monkeypatch.setattr(audit, "check_history", disguised)
    with pytest.raises(ValueError):
        audit.load_evidence(path, seal)


@pytest.mark.parametrize(
    "key", ["scope", "controls", "masks", "observation", "mode", "same_owner"]
)
def test_reject_forged_controls(tmp_path, monkeypatch, key):
    path, seal = synthetic_release(tmp_path)
    check = audit.check_history

    def broken(previous, current, identity, cohort, physical):
        if key == "scope":
            cohort["scope"]["retained"] = 8
        elif key == "controls":
            cohort["rejected"]["wrong"] = 0
        elif key == "masks":
            cohort["masks"]["same_type"] += 1
        elif key == "observation":
            physical["records"][0][10] = True
        elif key == "mode":
            physical["native"] = "ACCEPTED"
        else:
            physical["records"][0][9] -= 1
        return check(previous, current, identity, cohort, physical)

    monkeypatch.setattr(audit, "check_history", broken)
    with pytest.raises(ValueError):
        audit.load_evidence(path, seal)


def test_prior_frame_may_be_a_terminal_but_cannot_release_a_choice():
    data = projection()
    row = data["choices"][0]
    row["before"]["frame"] = "F02-S031"
    row["after"]["frame"] = "F02-S023"
    result = audit.review_projection(public_scope()[0], data)
    assert result["changed_or_unverified"] == result["blocked_choices"] == 1


@pytest.mark.parametrize("name", ["source_id", "raw", "labels", "state"])
def test_same_handle_does_not_revalidate_a_local_source(name):
    row = projection()["choices"][0]["before"]
    row["source_id"] = "first-source"
    missing = deepcopy(row)
    missing.pop(name)
    assert not audit.same_instance(missing, missing)
    assert not audit.same_instance(row, {**row, "source_id": "next-source"})


def test_replay_cannot_treat_the_same_label_as_a_second_source():
    row = projection()["choices"][0]["after"]
    row["labels"] = [1]
    assert not audit.same_instance(row, row)


def test_bad_path_is_private(tmp_path, capsys):
    p = tmp_path / "PRIVATE-PATH"
    assert audit.main(["--manifest", str(p), "--seal", "a" * 64]) == 2
    out = capsys.readouterr()
    assert out.err == "" and "PRIVATE" not in out.out
    assert json.loads(out.out) == {"approved": False, "status": "INVALID_EVIDENCE"}
