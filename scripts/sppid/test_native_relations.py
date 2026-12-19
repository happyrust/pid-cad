
import xml.etree.ElementTree as ET
import pytest

from pathlib import Path
import zipfile
from importlib.util import module_from_spec, spec_from_file_location

path = Path(__file__).resolve().parents[2] / "docs/handoff/issue-193/native_relations.py"
spec = spec_from_file_location("native_relations", path)
native = module_from_spec(spec)
spec.loader.exec_module(native)


def schema():
    return ET.fromstring("""
        <Container>
          <RelDef><IObject UID="Pipe"/><IRel UID1="IPipe" UID2="IRun"/>
          <IRelDef Max1="1" Max2="*"/></RelDef>
          <RelDef><IObject UID="Tap"/><IRel UID1="IPipe" UID2="IRun"/>
          <IRelDef Max1="*" Max2="1"/></RelDef>
          <Rel><IRel DefUID="Realizes" UID1="Sensor" UID2="ISignal"/></Rel>
          <Rel><IRel DefUID="Implies" UID1="ISignal" UID2="IPipe"/></Rel>
          <Rel><IRel DefUID="Implies" UID1="IPipe" UID2="ISignal"/></Rel>
          <Rel><IRel DefUID="Realizes" UID1="Line" UID2="IRun"/></Rel>
        </Container>""")


def drawing(*edges):
    root = ET.fromstring("""
        <Container><Sensor><IObject UID="s"/></Sensor><Sensor><IObject UID="t"/></Sensor>
        <Line><IObject UID="a"/></Line><Line><IObject UID="b"/></Line></Container>""")
    for name, a, b in edges:
        ET.SubElement(ET.SubElement(root, "Rel"), "IRel", DefUID=name, UID1=a, UID2=b)
    return root


def test_native_interfaces_allow_inherited_process_ends_and_independent_taps():
    result = native.audit(schema(), drawing(("Pipe", "s", "a"), ("Pipe", "s", "b"),
                                            ("Tap", "s", "a"), ("Tap", "t", "a")))
    assert result["violations"] == {}
    assert result["relations"] == {"Pipe": 2, "Tap": 2}
    assert not result["engineering_acceptance"]


@pytest.mark.parametrize("edges,why", [
    ([("Pipe", "s", "a"), ("Pipe", "t", "a")], "end 1 exceeds"),
    ([("Tap", "s", "a"), ("Tap", "s", "b")], "end 2 exceeds"),
    ([("Pipe", "a", "s")], "lacks"),
    ([("Pipe", "s", "x")], "missing object"),
    ([("Pipe", "s", "a")] * 2, "duplicate"),
    ([("unknown", "s", "a")], "missing definition"),
    ([], "no relationships"),
])
def test_native_violations(edges, why):
    assert any(why in v for v in native.audit(schema(), drawing(*edges))["violations"])


def test_archive_is_version_scoped_and_rejects_duplicate_definitions(tmp_path):
    path = tmp_path / "native.zip"
    with zipfile.ZipFile(path, "w") as bundle:
        bundle.writestr("alt/03.08/PIDComponent.xml", "<Other/>")
        bundle.writestr("ref/04.02/PIDComponent.xml", ET.tostring(schema()))
    model = native.schema_tree(path)
    model.set("SchemaVersion", "04.02.10.02")
    graph = drawing(("Pipe", "s", "a"))
    graph.set("SchemaVersion", "04.02.17.01")
    result = native.audit(model, graph)
    assert not result["exact_schema_version"] and not result["violations"]
    graph.set("SchemaVersion", "03.08.01.01")
    assert native.audit(model, graph)["violations"] == {"different schema families": 1}
    with zipfile.ZipFile(path, "a") as bundle:
        bundle.writestr("alt/04.02/PIDComponent.xml", ET.tostring(schema()))
    with pytest.raises(ValueError):
        native.schema_tree(path)


def test_object_identity_and_complete_relationship_are_required():
    graph = drawing(("Pipe", "s", "a"))
    ET.SubElement(ET.SubElement(graph, "Sensor"), "IObject", UID="s")
    with pytest.raises(ValueError, match="duplicate"):
        native.audit(schema(), graph)
    result = native.audit(schema(), drawing(("Pipe", "s", "")))
    assert "incomplete relationship" in result["violations"]
