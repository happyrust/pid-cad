"""An evidence packet is a local audit aid. Never pass off a raw extraction as approval."""
import pytest

from package_engineering import private_path, check_scope, check_delivery


def test_review_does_not_infer_approval_from_totals(tmp_path):
    report = {"release_authorized": True, "rows": 728, "sample_count": 431}
    with pytest.raises(ValueError):
        check_delivery(report, {"rules": 111, "checks": 1001, "enabled": 0})
    report["release_authorized"] = False
    with pytest.raises(ValueError):
        check_delivery(report, {"rules": 111, "checks": 1001, "enabled": 1})
    check_delivery(report, {"rules": 111, "checks": 1001, "enabled": 0})


def test_one_byte_identity_cannot_authorise_two_paths():
    catalog = {"entries": [{"sha256": "a", "role": "element", "path": "one.sym"}],
               "reviewed": {"inline_mm": [{"source": {"symbol_sha256": "a"}}]}}
    check_scope(catalog)
    catalog["entries"].append(dict(catalog["entries"][0], path="two.sym"))
    with pytest.raises(ValueError):
        check_scope(catalog)
    catalog["entries"] = []
    with pytest.raises(ValueError):
        check_scope(catalog)


def test_cannot_overwrite_export_or_build_in_a_checkout(tmp_path):
    checkout = tmp_path / "checkout"
    checkout.mkdir()
    before = tmp_path / "previous"
    before.mkdir()
    with pytest.raises(ValueError):
        private_path(before, [checkout])
    with pytest.raises(ValueError):
        private_path(checkout / "private", [checkout])
    with pytest.raises(ValueError):
        private_path(tmp_path / "missing" / "private", [checkout])
    assert private_path(tmp_path / "new", [checkout]) == tmp_path.resolve() / "new"
