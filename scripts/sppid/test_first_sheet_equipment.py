"""Receiver, branch and actual drawing geometry negative controls."""

import pytest
from first_sheet_equipment import (
    assignment,
    check_neck_sources,
    nozzle_review,
    unique_arms,
)


def test_no_largest_radius_fallback_or_source_order_on_tie():
    assert assignment([(1, 2), (2, 3)], [(2, 3), (1, 2)], 0.01) == [1, 0]
    for positions in ([(1, 2), (1, 2)], [(20, 5), (2, 3)], [(1, 2)]):
        with pytest.raises(ValueError):
            assignment([(1, 2), (2, 3)], positions, 0.1)


def test_branch_candidate_requires_distinct_nonzero_arms():
    edges = [("a", (0, 0), (1, 0)), ("b", (0, 0), (-1, 0)), ("c", (0, 0), (0, 1))]
    assert unique_arms(edges)
    assert not unique_arms(edges[:2] + [edges[0]])
    assert not unique_arms(edges[:2] + [("c", (0, 0), (3, 0))])
    assert not unique_arms(edges[:2] + [("c", (0, 0), (0, 0))])
    assert not unique_arms(edges + [("d", (0, 0), (0, -1))])


def test_wrong_owner_or_shared_external_pipe_must_be_visible():
    a = {"host": "vessel", "ports": [{"role": "End2", "segment": "A", "port": "P"}]}
    b = {"host": "vessel", "ports": [{"role": "End1", "segment": "B", "port": "Q"}]}
    assert nozzle_review([a, b], "vessel", 2) == []
    assert "host" in nozzle_review([a, {**b, "host": "other"}], "vessel", 2)
    assert "shared_segment" in nozzle_review([a, a], "vessel", 2)
    assert "port" in nozzle_review([a, {**b, "ports": []}], "vessel", 2)
    assert "count" in nozzle_review([a], "vessel", 2)


def test_duplicated_neck_must_not_stand_for_two_locations():
    source = dict(
        wall="1",
        neck="A",
        flanges=["B", "C"],
        outgoing=[{"handle": "E"}],
        root=(0, 0),
        station=(0, 3),
        unique=True,
    )
    observed = dict(
        wall_handle=1,
        neck_handle=10,
        flange_handles=[11, 12],
        outward_handle=14,
        root=[0, 0],
        pipe_side=[0, 3],
        outward_candidates=1,
    )
    assert check_neck_sources([source], [observed]) == [True]
    assert check_neck_sources([source], [{**observed, "outward_candidates": 2}]) == [False]
    assert check_neck_sources([source], [{**observed, "root": [0, 1]}]) == [False]
    with pytest.raises(ValueError):
        check_neck_sources([source, source], [observed, observed])
