from collections import Counter

import pytest
from verify_engineering import inspect


def check(rows):
    return inspect(rows, {"A.sym": "a", " B.sym": "b"}, {" C.sym": "Label"},
                   Counter({"A.sym": 3, "B.sym": 2}), Counter({" B.sym": 1}),
                   {"A.sym": "Instrument", " B.sym": "Label"})


def data():
    return [dict(path="A.sym", sha256="a", kind="Instrument", usage=3, stock=0, role="element", index=None),
            dict(path=" B.sym", sha256="b", kind="Label", usage=0, stock=1, role="label_template", index=None)]


def test_exact_path_and_stock_are_independent():
    result = check(data())
    assert result["on_drawing"] == result["needs_sample"] == 1
    assert result["missing_paths"] == 1 and result["missing_uses"] == 2
    assert result["files_only"] == 2 and result["index_only"] == 1


@pytest.mark.parametrize("key,value", [
    ("path", "B.sym"), ("path", "A.sym"), ("sha256", "a"),
    ("usage", 1), ("stock", 0), ("index", {"class": 1}), ("kind", "Instrument"),
])
def test_bad_identity_fails_before_acceptance(key, value):
    records = data()
    records[1][key] = value
    with pytest.raises(ValueError):
        check(records)
