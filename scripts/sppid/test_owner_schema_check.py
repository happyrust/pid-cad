"""Synthetic schema and fingerprint regression cases for #190."""

import pytest
import owner_schema_check as rules


def test_direction_and_skipped_levels():
    types = {"p": "EnumListType", "l": "EnumEnum"}
    graph = {
        "Exposes": {"Type": {"F1", "F2"}},
        "ScopedBy": {"F1": {"R"}, "F2": {"L"}},
        "BaseEnumListForEnumLevel": {"R": {"L"}},
        "Contains": {"R": {"p"}, "p": {"l"}},
    }
    assert rules.check_chain(types, graph, "Type", [("F1", "p"), ("F2", "l")])
    assert not rules.check_chain(types, graph, "Other", [("F1", "p")])
    assert not rules.check_chain(types, graph, "Type", [("F1", "l"), ("F2", "p")])
    assert not rules.check_chain(types, graph, "Type", [("F1", "p"), ("F1", "l")])
    graph["Contains"]["R"].add("R")
    assert not rules.check_chain(types, graph, "Type", [("F1", "unknown")])


def test_missing_chain_or_changed_source_layout_is_not_zero(tmp_path):
    src = tmp_path / "src.rs"
    src.write_text("pub const LEAF_LEVELS: [Test; 58] = [\n];")
    with pytest.raises(ValueError):
        rules.rules_from_source(src)


def test_opc_endpoint_needs_pbs_item():
    edges = {
        "Realizes": {"Branch": {"Base"}, "Note": {"IPBSNote"}},
        "Implies": {"Base": {"IPIDBranchPoint"}},
    }
    assert rules.endpoints(edges, ["IPBSNote", "IPBSItem"], ["Note", "Branch"]) == [
        True,
        False,
    ]
    edges["Implies"]["Base"].add("IPBSItem")
    assert all(rules.endpoints(edges, ["IPBSNote", "IPBSItem"], ["Note", "Branch"]))


def test_candidate_rejects_old_schema():
    with pytest.raises(ValueError):
        rules.schema(b'<Container Scope="Schema" SchemaVersion="03.08.22.00"/>')
