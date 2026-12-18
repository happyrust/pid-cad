"""Synthetic forward and reverse map edges, independent of any customer files."""

import sys
from collections import Counter
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import owner_map_review as review
from owner_baseline import xml_bytes

MAP = b"""<Container>
<SPMapClassDef><IObject UID="C" Name="Line"/></SPMapClassDef>
<SPMapPropertyDef><IObject UID="P" Name="High"/><IMapPropertyDef ProcessPropertyCriteria="Unit, config"/></SPMapPropertyDef>
<Rel><IRel DefUID="MapClassToClass" UID1="C" UID2="Pipe"/></Rel>
<Rel><IRel DefUID="MapClassMapProperties" UID1="C" UID2="P"/></Rel>
<Rel><IRel DefUID="PropertyToMapProperty" UID1="Reverse" UID2="P"/><IMapRel End2MapValue="Pipe"/></Rel>
<Rel><IRel DefUID="MapPropertyToProperty" UID1="P" UID2="Pressure"/><IMapRel End2MapValue="Point"/></Rel>
<Rel><IRel DefUID="MapPropertyToProperty" UID1="P" UID2="Code"/><IMapRel End2MapValue="Pipe"/></Rel>
<Rel><IRel DefUID="MapPropertyToProperty" UID1="P" UID2="NoScope"/></Rel>
</Container>"""


def test_scopes_are_directional_and_never_inferred_from_all_class_edges():
    paths, skipped = review.property_paths(MAP)
    assert skipped == 1
    assert paths == {
        ("Point", "Pressure"): [("other_target", "Line", "High", "Unit")],
        ("Pipe", "Code"): [("class_target", "Line", "High", "Unit")],
    }
    fields = {(c, "I", k): Counter(empty=10) for c, k in [*paths, ("Pipe", "Pressure")]}
    result = list(review.classify(fields, paths))
    assert result == [
        ("Pipe", "I", "Code", 10, 0, "class_target", 1),
        ("Pipe", "I", "Pressure", 10, 0, "no_scoped_target", 0),
        ("Point", "I", "Pressure", 10, 0, "other_target", 1),
    ]


def test_multiple_interfaces_or_routes_are_never_unique():
    paths, _ = review.property_paths(MAP)
    paths["Point", "Pressure"] *= 2
    fields = {
        ("Pipe", "A", "Code"): Counter(),
        ("Pipe", "B", "Code"): Counter(),
        ("Point", "A", "Pressure"): Counter(nonempty=1),
    }
    assert [r[5] for r in review.classify(fields, paths)] == ["ambiguous"] * 3


@pytest.mark.parametrize(
    "bad",
    [
        MAP.replace(b'UID1="C" UID2="P"', b'UID1="C" UID2="Q"'),
        MAP.replace(b'<IMapRel End2MapValue="Point"/>', b"<IMapRel/><IMapRel/>"),
        MAP.replace(b'UID="P"', b'UID="C"'),
        MAP.replace(
            b"</Container>",
            b'<SPMapClassDef><IObject UID="Z"/></SPMapClassDef><Rel><IRel DefUID="MapClassMapProperties" UID1="Z" UID2="P"/></Rel></Container>',
        ),
        b"<Container/>",
    ],
)
def test_cannot_trust_incomplete_targets(bad):
    with pytest.raises(ValueError):
        review.property_paths(bad)


def points(*arcs):
    links = "".join(
        f'<Rel><IRel DefUID="ProcessPointCollection" UID1="{a}" UID2="{b}"/></Rel>'
        for a, b in arcs
    )
    return xml_bytes(
        f"""<Container><PIDProcessPoint><IObject UID="x"/></PIDProcessPoint>
        <PIDProcessPoint><IObject UID="y"/></PIDProcessPoint>
        <PIDPipingConnector><IObject UID="a"/></PIDPipingConnector>
        <PIDPipingConnector><IObject UID="b"/></PIDPipingConnector>{links}</Container>""".encode()
    )


def test_equal_totals_can_hide_incorrect_connectivity():
    result = review.point_checks(points(("x", "a"), ("x", "b")))
    assert result["points"] == result["links"] == result["connectors"] == 2
    assert result["point_degree_errors"] == 2
    assert result["connector_degree_errors"] == 0
    good = review.point_checks(points(("x", "b"), ("y", "a")))
    assert good["point_degree_errors"] == good["connector_degree_errors"] == 0


def test_direction_and_identity():
    result = review.point_checks(points(("b", "x"), ("y", "missing")))
    assert result["invalid_direction_or_endpoint"] == 2
    doc = points()
    doc.find("PIDProcessPoint/IObject").set("UID", "a")
    with pytest.raises(ValueError):
        review.point_checks(doc)


def test_protect_inputs(tmp_path):
    with pytest.raises(ValueError):
        review.review(tmp_path, [], tmp_path / "report")
    assert not (tmp_path / "report").exists()


def test_fake_review_uses_only_accepted_rows_and_keeps_missing_separate(
    tmp_path, monkeypatch
):
    import hashlib
    import json

    inputs = tmp_path / "inputs"
    inputs.mkdir()
    data = inputs / "x.xml"
    data.write_bytes(
        b'<Container><Point><I Pressure=""/></Point><Pipe><I Code="123"/></Pipe></Container>'
    )
    backups = [inputs / "a.zip", inputs / "b.zip"]
    for b in backups:
        b.write_bytes(b.name.encode("ascii"))

    def historical(folder, output, chosen):
        assert folder == inputs and chosen == backups
        output.mkdir()
        index = dict(
            rows=[
                dict(
                    id="H001", data_path="x.xml", data=review.ob.digest(data), flags=[]
                ),
                dict(id="H002", data_path="never-read.xml", flags=["quarantine"]),
            ],
            archive_sha256=[review.ob.digest(z) for z in backups],
        )
        (output / "private.json").write_text(json.dumps(index), encoding="utf8")
        return dict(
            included=1,
            unique_pairs=2,
            field_count=2,
            maps=[dict(digest=hashlib.sha256(MAP).hexdigest())],
            alignment=dict(map_copies_equal=True),
        )

    monkeypatch.setattr(review.ob, "baseline", historical)
    monkeypatch.setattr(review.ob, "archive", lambda _: ({}, [MAP]))
    target = tmp_path / "result"
    result = review.review(inputs, backups, target)
    assert result["included"] == result["excluded"] == 1
    assert result["field_counts"] == dict(other_target=1, class_target=1)
    assert (
        not result["ready_for_external_submission"]
        and not result["effective_map_confirmed"]
    )
    assert "H002" not in (target / "point-links.csv").read_text(encoding="utf-8-sig")
    assert "123" not in (target / "scoped-fields.csv").read_text(encoding="utf-8-sig")
    assert "Point,I,Pressure,1,0,other_target,1" in (
        target / "scoped-fields.csv"
    ).read_text(encoding="utf-8-sig")
    with pytest.raises(FileExistsError):
        review.review(inputs, backups, target)
    monkeypatch.setattr(review.ob, "archive", lambda _: ({}, [MAP + b" "]))
    with pytest.raises(ValueError, match="Map changed"):
        review.review(inputs, backups, tmp_path / "changed")


def test_point_id_and_degree_are_independent_checks():
    doc = points(("x", "a"), ("y", "b"))
    assert review.point_checks(doc)["unexpected_point_uid"] == 2
    for point, link in zip(doc.findall("PIDProcessPoint"), doc.findall("Rel/IRel")):
        uid = link.get("UID2") + ".PPT"
        point.find("IObject").set("UID", uid)
        link.set("UID1", uid)
    assert review.point_checks(doc)["unexpected_point_uid"] == 0


def test_status_pairing_is_class_specific_and_preserves_missing_data():
    from collections import defaultdict

    observed = defaultdict(Counter)
    review.status_pairs(
        xml_bytes(b"""<Container>
      <Valve><IPBSItem ConstructionStatus="A" ConstructionStatus2="X"/></Valve>
      <Valve><IPBSItem ConstructionStatus="A" ConstructionStatus2="Y"/></Valve>
      <Valve><IPBSItem ConstructionStatus="B" ConstructionStatus2="Y"/></Valve>
      <Valve><IPBSItem ConstructionStatus="A" ConstructionStatus2=""/></Valve>
      <Valve><IPBSItem ConstructionStatus2="X"/></Valve>
      <Pipe><IPBSItem ConstructionStatus="A" ConstructionStatus2="X"/></Pipe>
      <Pipe><IPBSItem/></Pipe></Container>"""),
        observed,
    )
    variants = [
        {
            "class": "Valve",
            "codelist_values": {
                "IPBSItem.ConstructionStatus": "A",
                "IPBSItem.ConstructionStatus2": "X",
            },
        }
    ]
    assert list(review.status_rows(observed, variants)) == [
        ("Pipe", 1, 0, 1, 1, 0, 0),
        ("Valve", 5, 2, 3, 2, 1, 1),
    ]


def test_whole_enum_vectors_keep_class_scope_and_missing_levels():
    from collections import defaultdict

    doc = xml_bytes(b"""<Container>
        <V><IEquipment EqType1="A" EqType2="Y" Other="x"/></V>
        <V><IEquipment EqType2="X" EqType1="A"/></V>
        <V><IEquipment EqType1="A" EqType2=""/></V>
        <V><IEquipment EqType1="A"/></V>
        <V><IEquipment EqTypeFoo="A"/></V>
        <New><IEquipment EqType1="A" EqType2="X"/></New></Container>""")
    observed = defaultdict(Counter)
    review.type_counts(doc, observed)
    variants = [
        {
            "class": "V",
            "codelist_values": {"IEquipment.EqType1": a, "IEquipment.EqType2": b},
        }
        for a, b in (("A", "X"), ("B", "Y"))
    ]
    rows = list(review.type_rows(observed, variants))
    assert rows == [
        ("New", "IEquipment", "EqType", 1, 1, 0, 1, 1, 0, 0, 0),
        ("V", "IEquipment", "EqType", 4, 4, 2, 3, 3, 1, 1, 0),
    ]


def test_equipment_levels_do_not_infer_parents_or_fill_gaps():
    from collections import defaultdict

    doc = xml_bytes(b"""<Container>
        <V><IEquipment EqType0="0" EqType1="1" EqType2="2" EqType3="3" EqType4="4" EqType5="5" EqType6="6"/></V>
        <V><IEquipment EqType1="1" EqType2="2" EqType3="3" EqType5="5" EqType6="6"/></V>
        <X><IInstrument InstrumentType="A" InstrumentType3="C"/></X></Container>""")
    observed = defaultdict(Counter)
    review.type_counts(doc, observed)
    rows = list(review.type_rows(observed, []))
    assert rows[0][-1] == 1
    assert rows[1][-1] == 0
    assert review.type_vector(
        "IInstrument", {"InstrumentType": "A", "InstrumentType3": "C"}
    ) == (("InstrumentType", "A"), ("InstrumentType3", "C"))
