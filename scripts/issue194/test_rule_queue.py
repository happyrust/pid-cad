import pytest

from rule_queue import inspect_rules


def fixture():
    return {"fields": [["Rule ID", "107"], ["Name", "Demo"], ["Left Item"], ["Filter Name", "A"],
                       ["Right Item"], ["Filter Name", "B"], ["Left Connect Point Type", "3"],
                       ["Right Connect Point Type", "-1"]], "checks": [], "enabled": False}


def test_no_conditions_never_means_enabled():
    links, checks = inspect_rules([fixture()])
    assert checks == []
    assert links[0][2:8] == ["A", "3", "B", "-1", 0, "待核"]


@pytest.mark.parametrize("case", ["enabled", "duplicate", "ambiguous", "incomplete"])
def test_ambiguous_source_is_rejected(case):
    row = fixture()
    rules = [row]
    if case == "enabled":
        row["enabled"] = True
    elif case == "duplicate":
        rules.append(fixture())
    elif case == "ambiguous":
        row["fields"].append(["Name", "second"])
    else:
        row["checks"].append({"Copy": "1"})
    with pytest.raises(ValueError):
        inspect_rules(rules)
