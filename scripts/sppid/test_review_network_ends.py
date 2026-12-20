from copy import deepcopy

import pytest

from review_network_ends import assess, evaluate_flow, side_result


def example():
    end = dict(side="right", line="P", port_number="2", opposite="PIDNozzle",
               port_dn="1 in", pipe_dn="25 mm", check="equivalent")
    target = dict(ports=[end], axis="horizontal", diameter="1 in", model="Ball valve", issues=[])
    record = dict(status="single_edit", direct=target, edited=deepcopy(target))
    choice = dict(model="Ball valve", diameter="25 mm",
                  sides={"right": dict(end, kind="connected", basis="drawing", reason="explicit link"),
                         "left": dict(kind="open", basis="drawing", reason="marked vent")})
    return record, choice


def test_unbound_side_needs_authoritative_open_end_and_cannot_hide_drift():
    data, choice = example()
    assert evaluate_flow(data, None)["status"] == "pending"
    assert evaluate_flow(data, choice)["status"] == "accepted"
    assert evaluate_flow(dict(data, status="blocked_duplicate"), choice)["status"] == "blocked_duplicate"
    data["edited"]["ports"][0]["opposite"] = None
    assert evaluate_flow(data, choice)["status"] == "route_drift"
    del choice["sides"]["left"]
    data["edited"] = data["direct"]
    with pytest.raises(ValueError):
        evaluate_flow(data, choice)


def test_nominal_conflict_requires_a_located_transition():
    data, choice = example()
    port = data["direct"]["ports"][0]
    rule = choice["sides"]["right"]
    port.update(pipe_dn="50 mm", check="port_conflict")
    assert side_result(port, rule) == "wrong_pipe_dn"
    rule.update(kind="reducer", pipe_dn="2 in")
    assert side_result(port, rule) == "unverified_reducer"
    rule.update(transition="detail")
    assert side_result(port, rule) == "accepted"
    rule.update(line="other")
    assert side_result(port, rule) == "wrong_line"
    assert side_result(None, rule) == "missing_connection"
    assert side_result(port, choice["sides"]["left"]) == "unexpected_connection"


def test_review_cannot_override_identity_missing_evidence_or_pending_rows():
    record, choice = example()
    run = dict(seal="S", loops={}, cases={"A00": dict(identity="X", flows={"ordinary": record})})
    item = dict(identity="X", revision="A", reviewer="engineer", decision="confirmed",
                finding="verified", basis="drawing", flows={"ordinary": choice})
    review = dict(cases={"A00": item}, run_seal="S")
    assert not assess(run)["all_sides_reviewed"]
    assert not assess(run, review, {"drawing"})["all_sides_reviewed"]
    with pytest.raises(ValueError):
        assess(run, review, {"unrelated"})
    item["identity"] = "Y"
    with pytest.raises(ValueError):
        assess(run, review, {"drawing"})
    item["identity"] = "X"
    review["run_seal"] = "changed"
    with pytest.raises(ValueError):
        assess(run, review, {"drawing"})


def test_excluding_a_reference_does_not_waive_workflow_or_side_checks():
    record, choice = example()
    current = dict(seal="run", loops={}, cases={"V": dict(identity="id", flows={"ordinary": record})})
    item = dict(identity="id", revision="A", reviewer="checker", decision="wrong_revision",
                finding="wrong drawing", basis="source", flows={"ordinary": choice})
    signed = dict(cases={"V": item}, run_seal="run")
    with pytest.raises(ValueError):
        assess(current, signed, {"source", "drawing"})
    item["exclusion_basis"] = "revision"
    record["status"] = "blocked_duplicate"
    result = assess(current, signed, {"source", "drawing", "revision"})
    assert result["statuses"] == {"blocked_duplicate": 1}
    assert not result["all_sides_reviewed"]


def test_open_requires_two_explicit_sides_and_no_unexpected_contact():
    data, choice = example()
    data["direct"]["ports"] = []
    data["edited"] = deepcopy(data["direct"])
    assert evaluate_flow(data, choice)["status"] == "unresolved"
    choice["sides"]["right"] = dict(kind="open", basis="drawing", reason="second indicated open end")
    assert evaluate_flow(data, choice)["status"] == "accepted"
    choice["sides"]["right"]["reason"] = ""
    with pytest.raises(ValueError):
        evaluate_flow(data, choice)
