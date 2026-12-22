#!/usr/bin/env python3
"""Three-gate pre-submission precheck orchestrator (LX-8) and subtraction receipt evaluator (LX-9).

Subcommands:
1. `precheck`:
   - Gate 1 (Static XML spec + optional reference diff): runs `xml_spec_check` (`StrictVendor`)
     on every `<stem>_Data.xml` and `<stem>_Meta.xml` in `--bundle-dir`.
   - Gate 2 (SPPID native `c1` open): invokes `<runner> open --in <bundle> --out <work/open> --timeout <sec>`
     and verifies `open-result.json` reports `opened == true` for every `.pid`.
   - Gate 3 (SPPID `d` re-publish reconciliation): invokes `<runner> publish --in <bundle> --out <work/publish> --timeout <sec>`
     and requires a native log and spf-evidence.json bound to the PID and output hashes, then reconciles re-published `<stem>_Data.xml` against our exported `<stem>_Data.xml` via `xml_diff`.
   - When no runner is configured (`--runner` omitted and `OCS_PID_SPPID_RUNNER` unset), records
     `sppid_c1_d_precheck_status = "unverified_no_sppid_runner"`, sets `ready_for_external_submission = False`,
     and exits with code `2` unless `--allow-unverified-sppid` is explicitly passed.

   - A configured runner requires an explicit Plant and matching PID/Data/Meta triples.
     Simulation exits 2 and never grants readiness; only a separately approved,
     trusted runner can provide real evidence. A passing precheck is not a receipt.

2. `evaluate-receipt`:
   - Verifies `receipt.json` against `submission-manifest.json` (`manifest_sha256`, slot completeness,
     and `00-control` positive control acceptance).
   - Deterministically infers external platform requirements `R1..R5` and generates the Round-2
     narrowing action list (`04-external-platform-protocol.md` §4).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from typing import Any, Sequence

HOST_PATH_LEAK_RE = re.compile(r"(?:[A-Za-z]:\\|\\\\[A-Za-z0-9_.-]+\\|/Users/|/home/)")
IFILE_FILEPATH_ATTR_RE = re.compile(r'(<IFile\b[^>]*?\bFilePath=)"[^"]*"')

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build_submission_converted import SLOT_DEFS  # noqa: E402
import xml_diff  # noqa: E402
import xml_spec_check  # noqa: E402
import owner_baseline as _owner  # noqa: E402


def _inputs(folder: Path) -> dict[str, str]:
    """Bind the exact input set and contents across open and publish."""
    found: dict[str, str] = {}
    folded: set[str] = set()
    for path in sorted(folder.iterdir()):
        name = path.name
        if not name.casefold().endswith((".pid", "_data.xml", "_meta.xml")):
            continue
        if name.casefold() in folded or not path.is_file() or path.is_symlink():
            raise ValueError(f"invalid or ambiguous input: {name}")
        folded.add(name.casefold())
        if not name.endswith((".pid", "_Data.xml", "_Meta.xml")):
            raise ValueError(f"noncanonical input name: {name}")
        if path.stat().st_size == 0:
            raise ValueError(f"empty input: {name}")
        with path.open("rb") as stream:
            digest = hashlib.sha256()
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
        found[name] = digest.hexdigest()
    return found


def _xml_signature(root: ET.Element) -> str:
    """Cover fields ignored by the object-level diff, including relation UIDs.

    Compare top-level records as a multiset, not by their serialization order.
    Do not silently allow a changed revision, file identifier, date or path.
    Legitimate format-specific differences must be reviewed separately.
    """
    digest = hashlib.sha256(json.dumps(sorted(root.attrib.items())).encode("utf-8"))
    records = [
        hashlib.sha256(ET.canonicalize(ET.tostring(node, encoding="unicode")).encode("utf-8")).digest()
        for node in root
    ]
    for record in sorted(records):
        digest.update(record)
    return digest.hexdigest()


def check_unique_records(root):
    ids = set()
    edges = set()
    for node in root:
        obj = node.find("IObject")
        uid = _owner.attr(obj, "UID")
        if not uid or uid in ids or len(node.findall("IObject")) != 1:
            raise ValueError("missing or duplicate UID")
        ids.add(uid)
        if len({child.tag for child in node}) != len(node):
            raise ValueError("duplicate interface")
        if node.tag == "Rel":
            rel = node.find("IRel")
            key = tuple(_owner.attr(rel, k) for k in ("DefUID", "UID1", "UID2"))
            if not all(key) or key in edges:
                raise ValueError("missing or duplicate relation")
            edges.add(key)


def _pair_identity(data: Path, meta: Path) -> tuple[str, ...]:
    # A redacted bundle can legitimately have a different stem on disk.
    # Compare XML identities, not a guessed correspondence to the file name.
    try:
        d, m = _owner.xml_bytes(data.read_bytes()), _owner.xml_bytes(meta.read_bytes())
        _owner.identity(d, m)
        for root in (d, m):
            check_unique_records(root)
    except _owner.expat.ExpatError as err:
        raise ValueError("invalid publish document") from err
    keys = ("Plant", "Project", "DocUID", "DocName", "Version")
    fields = tuple(d.get(k, "") for k in keys)
    if fields != tuple(m.get(k, "") for k in keys):
        raise ValueError(f"{data.name}: Data / Meta document identity mismatch")
    if not all(d.get(k, "").strip() for k in ("Plant", "DocUID", "DocName")):
        raise ValueError(f"{data.name}: missing document identity")
    files = m.findall("File/IObject")
    if len(files) != 1 or files[0].get("Name") != d.get("DocName") + ".pid":
        raise ValueError(f"{meta.name}: file identity does not match document")
    return fields + (_xml_signature(d), _xml_signature(m))


def _unique_fields(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("duplicate JSON field in receipt or manifest")
    return fields


def _run_step(
    runner: str, stage: str, folder: Path, out: Path, timeout: int, pids: set[str]
) -> tuple[str, list[str]]:
    """One complete response per input PID; never infer success from copied XML."""
    cmd = [runner, stage, "--in", str(folder), "--out", str(out), "--timeout", str(timeout)]
    mode = "unknown"
    errors: list[str] = []
    try:
        proc = subprocess.run(
            cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout
        )
        if proc.returncode:
            return mode, [f"runner {stage} exited with {proc.returncode}"]
        payload = json.loads(
            (out / f"{stage}-result.json").read_text(encoding="utf-8-sig"),
            object_pairs_hook=_unique_fields,
        )
        if not isinstance(payload, dict) or payload.get("mode") not in ("controlled_vm", "dry_run"):
            return mode, [f"runner {stage}: unrecognised or absent mode"]
        mode = payload["mode"]
        rows = payload.get("files")
        if not isinstance(rows, list) or len(rows) != len(pids):
            return mode, [f"runner {stage}: incomplete or extra results"]
        seen: set[str] = set()
        flag = "opened" if stage == "open" else "published"
        for row in rows:
            name = row.get("file") if isinstance(row, dict) else None
            if not isinstance(name, str) or name not in pids or name in seen:
                errors.append(f"runner {stage}: unexpected or duplicate result")
                continue
            seen.add(name)
            if row.get(flag) is not True:
                errors.append(f"{name}: {flag} not confirmed")
        if seen != pids:
            errors.append(f"runner {stage}: not all inputs accounted for")
    except (OSError, ValueError, subprocess.SubprocessError) as err:
        errors.append(f"runner {stage} error: {type(err).__name__}")
    return mode, errors


def _publish_evidence(out: Path, source: dict[str, str], published: dict[str, str], pids: set[str]):
    """Bind a controlled result to its independent native log and both file sets.

    A runner that can only copy the candidate and claim controlled_vm has
    not supplied a publication receipt. A real host is still trusted for
    provenance. This is not proof of external acceptance.
    """
    evidence = out / "spf-evidence.json"
    if not evidence.exists():
        return None
    if evidence.is_symlink() or not evidence.is_file():
        raise ValueError("invalid evidence file")
    raw = evidence.read_bytes()
    data = json.loads(raw.decode("utf-8-sig"), object_pairs_hook=_unique_fields)
    if not isinstance(data, dict) or data.get("source") != "SPPID_SPF" or not isinstance(data.get("run_id"), str) or not data["run_id"].strip():
        raise ValueError("invalid publication source")
    log = out / "spf-publish.log"
    if not log.is_file() or log.is_symlink() or not log.stat().st_size:
        raise ValueError("missing native publication log")
    log_hash = hashlib.sha256(log.read_bytes()).hexdigest()
    if log_hash != data.get("log_sha256") or log_hash in set(source.values()) | set(published.values()):
        raise ValueError("unbound publication log")
    inputs = {name: source[name] for name in pids}
    if data.get("pids") != inputs or data.get("outputs") != published:
        raise ValueError("publication evidence mismatch")
    return {"run_id":data["run_id"], "log_sha256":log_hash,
            "receipt_sha256":hashlib.sha256(raw).hexdigest()}


def run_precheck(
    bundle_dir: Path,
    *,
    plant: str | None = None,
    runner_path: str | None = None,
    timeout_sec: int = 180,
    allow_unverified_sppid: bool = False,
) -> tuple[int, dict[str, Any]]:
    spec = xml_spec_check.load_spec()
    runner = (runner_path or os.environ.get("OCS_PID_SPPID_RUNNER") or "").strip()
    issues: list[str] = []
    identity: dict[str, tuple[str, ...]] = {}
    source: dict[str, str] = {}
    stems: set[str] = set()
    pids: set[str] = set()

    def validate_pair(root: Path, stem: str, errors: list[str]) -> tuple[str, ...]:
        data, meta = root / f"{stem}_Data.xml", root / f"{stem}_Meta.xml"
        for path, kind in ((data, "data"), (meta, "meta")):
            vs = xml_spec_check.check_xml_bytes(
                path.name, kind, path.read_bytes(), spec, strict=True, expected_plant=plant
            )
            errors.extend(v.format_line() for v in vs)
        return _pair_identity(data, meta)

    try:
        source = _inputs(bundle_dir)
        stems = {s[:-9] for s in source if s.endswith("_Data.xml")}
        pids = {s for s in source if s.endswith(".pid")}
        expected = {s + ext for s in stems for ext in ("_Data.xml", "_Meta.xml")}
        if not stems or "" in stems or set(source) - pids != expected:
            issues.append("incomplete or unmatched Data / Meta pairs")
        # Keep explicitly static XML-only diagnostics, but never forward them.
        if (runner or pids) and (not pids or {s + ".pid" for s in stems} != pids):
            issues.append("at least one matching PID per XML pair is required")
        if runner and (not plant or not plant.strip() or timeout_sec <= 0):
            issues.append("controlled verification requires explicit Plant and positive timeout")
        if not issues:
            for stem in sorted(stems):
                identity[stem] = validate_pair(bundle_dir, stem, issues)
            if len({i[2].casefold() for i in identity.values()}) != len(stems):
                issues.append("duplicate document identity in bundle")
            if len({i[:2] for i in identity.values()}) != 1:
                issues.append("multiple Plant / Project scopes in bundle")
            if source != _inputs(bundle_dir):
                issues.append("input changed during XML validation")
    except (OSError, ValueError, ET.ParseError) as err:
        issues.append(f"bundle validation failed: {type(err).__name__}: {err}")

    state = "unverified_no_sppid_runner" if not runner else "not_run"
    report: dict[str, Any] = {
        "gate1_xml_spec": {
            "sheets_checked": len(identity), "violations": len(issues),
            "passed": not issues, "errors": issues[:50],
        },
        "gate2_sppid_open": {"status": state, "passed": None, "pid_count": len(pids)},
        "gate3_sppid_publish_diff": {"status": state, "passed": None, "total_diffs": None},
        "sppid_c1_d_precheck_status": state,
        "ready_for_external_submission": False,
        # Readiness for a subsequent submission is not evidence of acceptance.
        "external_acceptance": "not_evaluated",
    }
    if issues:
        return 1, report
    if not runner:
        return (0 if allow_unverified_sppid else 2), report

    report["sppid_c1_d_precheck_status"] = "verified_failed"
    with tempfile.TemporaryDirectory(prefix="ocs_sppid_precheck_") as tmp_str:
        for stage in ("open", "publish"):
            key = "gate2_sppid_open" if stage == "open" else "gate3_sppid_publish_diff"
            step = report[key]
            out = Path(tmp_str) / stage
            out.mkdir()
            mode, errors = _run_step(runner, stage, bundle_dir, out, timeout_sec, pids)
            step.update(status="executed", mode=mode, passed=False, errors=errors)
            try:
                if source != _inputs(bundle_dir):
                    errors.append(f"input changed during {stage}")
                if not errors and mode == "dry_run" and stage == "open":
                    # Do not proceed to publish after a simulated open.
                    step.update(status="unverified_dry_run", passed=None)
                    report["sppid_c1_d_precheck_status"] = "unverified_dry_run"
                    return 2, report
                if mode != "controlled_vm":
                    errors.append(f"runner {stage}: not a controlled VM result")
                if errors:
                    return 1, report
                if stage == "open":
                    step["opened_count"] = len(pids)
                else:
                    published = _inputs(out)
                    if set(published) != expected:
                        errors.append("publish: missing or extra XML companions")
                        return 1, report
                    # Re-published bytes can be identical. The publication must
                    # still be independent of every input (including hard links).
                    inputs = ((bundle_dir / name).stat() for name in source)
                    input_ids = {(st.st_dev, st.st_ino) for st in inputs}
                    outputs = ((out / name).stat() for name in published)
                    if any((st.st_dev, st.st_ino) in input_ids for st in outputs):
                        errors.append("publish: output aliases the input")
                        return 1, report
                    count = 0
                    for stem in sorted(stems):
                        actual = validate_pair(out, stem, errors)
                        expected_id = identity[stem]
                        if actual[-1] != expected_id[-1]:
                            count += 1
                            errors.append(f"{stem}: Meta identity, revision or metadata changed")
                        name = f"{stem}_Data.xml"
                        diffs = xml_diff.diff_data_docs(
                            xml_diff.parse_data_xml(out / name),
                            xml_diff.parse_data_xml(bundle_dir / name),
                            strict_pipeline_uid=True,
                        )
                        if actual[:-1] != expected_id[:-1] and not diffs:
                            count += 1
                            errors.append(f"{stem}: Data container, identity or records changed")
                        count += len(diffs)
                        errors.extend(d.to_tsv() for d in diffs[:25])
                    step["total_diffs"] = count
                    step["bytes_equal"] = all(source[name] == sha for name,sha in published.items())
                    if not errors:
                        step["publication_evidence"] = _publish_evidence(out, source, published, pids)
                    if source != _inputs(bundle_dir) or published != _inputs(out):
                        errors.append("input or output changed during reconciliation")
            except (OSError, ValueError, ET.ParseError) as err:
                errors.append(f"runner {stage}: {type(err).__name__}: {err}")
            if errors:
                step["errors"] = errors[:50]
                return 1, report
            if stage == "publish" and not step.get("publication_evidence"):
                step.update(status="unverified_source", passed=None)
                report["sppid_c1_d_precheck_status"] = "unverified_source"
                return 2, report
            step["passed"] = True

    report["sppid_c1_d_precheck_status"] = "verified_passed"
    report["ready_for_external_submission"] = True
    return 0, report


def _slot_status_lower(row: dict[str, Any] | None) -> str:
    if not row:
        return "pending"
    if "status" in row and row["status"] is not None and str(row["status"]).strip():
        return str(row["status"]).strip().lower()
    if isinstance(row.get("accepted"), bool):
        return "accepted" if row["accepted"] else "rejected"
    return "pending"


def _json_object(raw: str) -> dict[str, Any]:
    obj = json.loads(raw, object_pairs_hook=_unique_fields)
    if not isinstance(obj, dict):
        raise ValueError("manifest and receipt must be objects")
    return obj


def _slot_index(rows: Any, kind: str) -> dict[str, dict[str, Any]]:
    if not isinstance(rows, list):
        raise ValueError(f"{kind} must be an array")
    index = {}
    for row in rows:
        slot = row.get("slot") if isinstance(row, dict) else None
        if not isinstance(slot, str) or not slot.strip() or slot != slot.strip():
            raise ValueError(f"invalid {kind} slot")
        if slot in index:
            raise ValueError(f"duplicate {kind} slot: {slot}")
        index[slot] = row
    return index


def _manifest_slots(manifest: dict[str, Any]) -> dict[str, dict[str, Any]]:
    slots = _slot_index(manifest.get("slots"), "manifest")
    if not slots:
        raise ValueError("empty manifest")
    canonical = json.dumps(manifest["slots"], sort_keys=True, separators=(",", ":")).encode()
    if hashlib.sha256(canonical).hexdigest() != manifest.get("manifest_sha256"):
        raise ValueError("canonical manifest_sha256 mismatch")
    if manifest.get("precheck_passed") is not True:
        raise ValueError("manifest precheck_passed is not True")
    if manifest.get("package_kind") == "converted_pilot":
        if manifest.get("round") != "1B" or not 5 <= len(slots) <= len(SLOT_DEFS):
            raise ValueError("invalid converted pilot round or slot count")
        # Older builds support only the first 5, 6, or 7 definitions.
        for name, _, key, _ in SLOT_DEFS[:len(slots)]:
            if name not in slots or slots[name].get("archetype_key") != key:
                raise ValueError(f"missing or mismatched pilot archetype: {name}")
    return slots


def _receipt_rows(
    manifest: dict[str, Any], slots: dict[str, dict[str, Any]], receipt: dict[str, Any]
) -> dict[str, dict[str, Any]]:
    for field in ("manifest_sha256", "package_kind", "round"):
        if receipt.get(field) != manifest.get(field):
            raise ValueError(f"{field} mismatch")
    results = _slot_index(receipt.get("results", []), "receipt")
    if results.keys() - slots.keys():
        raise ValueError("unknown receipt slot")
    for slot, row in results.items():
        status = _slot_status_lower(row)
        if status not in ("accepted", "rejected", "pending"):
            raise ValueError(f"unknown status for {slot}")
        flag = row.get("accepted")
        if flag is not None and (
            not isinstance(flag, bool) or status != ("accepted" if flag else "rejected")
        ):
            raise ValueError(f"conflicting acceptance for {slot}")
    return results


def evaluate_receipt(manifest_path: Path, receipt_path: Path) -> tuple[int, dict[str, Any]]:
    try:
        manifest = _json_object(manifest_path.read_text(encoding="utf-8"))
        slots = _manifest_slots(manifest)
        receipt = _json_object(receipt_path.read_text(encoding="utf-8"))
        results = _receipt_rows(manifest, slots, receipt)
    except (ValueError, OSError) as exc:
        return 1, {"channel_valid": False, "reason": str(exc)}

    expected_sha = manifest["manifest_sha256"]
    expected_slots = list(slots)
    pending_slots = [sl for sl in expected_slots if _slot_status_lower(results.get(sl)) == "pending"]
    if pending_slots:
        return 2, {
            "channel_valid": None,
            "pending_slots": pending_slots,
            "reason": "receipt still has pending slots",
        }

    if manifest.get("package_kind") == "converted_pilot":
        arch_acc: dict[str, bool] = {}
        slot_ok_map: dict[str, bool] = {}
        next_actions: list[str] = []
        for s in manifest.get("slots") or []:
            sl = str(s["slot"])
            akey = str(s.get("archetype_key", sl))
            ok_slot = _slot_status_lower(results.get(sl)) == "accepted"
            arch_acc[akey] = ok_slot
            slot_ok_map[sl] = ok_slot
            if not ok_slot:
                next_actions.append(f"investigate-{sl}")
        diag_hints: list[str] = []
        if (
            "01-sppid-dxf-direct" in slot_ok_map
            and "07-sppid-dxf-external-props" in slot_ok_map
            and (not slot_ok_map["01-sppid-dxf-direct"])
            and slot_ok_map["07-sppid-dxf-external-props"]
        ):
            diag_hints.append("external_schedule_props_required_for_dxf")
        if (
            "06-pid-inapp-edit-save" in slot_ok_map
            and "08-bare-pid-inapp-rebuild" in slot_ok_map
            and slot_ok_map["06-pid-inapp-edit-save"]
            and (not slot_ok_map["08-bare-pid-inapp-rebuild"])
        ):
            diag_hints.append("companion_xml_or_schedule_needed_for_bare_pid")
        if (
            "02-legacy-block-circle-direct" in slot_ok_map
            and "05-binary-dwg-direct" in slot_ok_map
            and slot_ok_map["02-legacy-block-circle-direct"]
            and (not slot_ok_map["05-binary-dwg-direct"])
        ):
            diag_hints.append("binary_dwg_entity_decode_divergence")
        all_ok = len(arch_acc) == len(SLOT_DEFS) and all(arch_acc.values())
        if all_ok:
            next_actions.append("phase1-external-acceptance-complete")
        return 0, {
            "channel_valid": True,
            "package_kind": "converted_pilot",
            "manifest_sha256": expected_sha,
            "all_archetypes_accepted": all_ok,
            "archetype_acceptance": arch_acc,
            "diagnostic_hints": diag_hints,
            "next_round_actions": next_actions,
            "slot_statuses": {sl: _slot_status_lower(results.get(sl)) for sl in expected_slots if sl in results},
        }

    if manifest.get("package_kind") == "round2_bisect":
        ctrl_st = _slot_status_lower(results.get("00-control"))
        if ctrl_st != "accepted":
            return 1, {
                "channel_valid": False,
                "package_kind": "round2_bisect",
                "control_status": ctrl_st,
                "reason": "00-control positive baseline was not accepted in Round-2",
            }
        b_conc = {
            "B1_cfb_repack_accepted": _slot_status_lower(results.get("01-v2-cfb-repack")) == "accepted",
            "B2_seed_plus_one_vessel_accepted": _slot_status_lower(results.get("02-v2-single-vessel-seed")) == "accepted",
            "B3_signal_topology_required": _slot_status_lower(results.get("03-v2-piping-no-signal")) != "accepted",
            "B4_upper_leaf_levels_required": _slot_status_lower(results.get("04-v2-leaf-codelist-only")) != "accepted",
        }
        r2_next: list[str] = []
        if not b_conc["B1_cfb_repack_accepted"]:
            r2_next.append("investigate-cfb-directory-order")
        if not b_conc["B2_seed_plus_one_vessel_accepted"]:
            r2_next.append("investigate-seed-increment-streams")
        if not r2_next:
            r2_next.append("proceed-to-converted-pilot-submission")
        return 0, {
            "channel_valid": True,
            "package_kind": "round2_bisect",
            "manifest_sha256": expected_sha,
            "bisect_conclusions": b_conc,
            "next_round_actions": r2_next,
            "slot_statuses": {sl: _slot_status_lower(results.get(sl)) for sl in expected_slots if sl in results},
        }

    if manifest.get("package_kind") == "lx4_acceptance":
        e1_ok = _slot_status_lower(results.get("E1-byte-identical")) == "accepted"
        e2_ok = _slot_status_lower(results.get("E2-metadata-stamp")) == "accepted"
        e3_ok = _slot_status_lower(results.get("E3-foreign-single-vessel")) == "accepted"
        if not e1_ok:
            return 1, {
                "channel_valid": False,
                "package_kind": "lx4_acceptance",
                "reason": "E1 byte-identical copy failed to open; SPPID runner or project environment invalid",
            }
        lx4_conc = {
            "e1_byte_identical_opened": e1_ok,
            "e2_modified_metadata_opened": e2_ok,
            "c1_foreign_pid_accepted": e3_ok,
            "checksum_or_stamp_enforced": e1_ok and (not e2_ok),
            "plant_db_registration_required": e2_ok and (not e3_ok),
        }
        return 0, {
            "channel_valid": True,
            "package_kind": "lx4_acceptance",
            "manifest_sha256": expected_sha,
            "lx4_conclusions": lx4_conc,
            "slot_statuses": {sl: _slot_status_lower(results.get(sl)) for sl in expected_slots if sl in results},
        }

    ctrl_status = _slot_status_lower(results.get("00-control"))
    if ctrl_status != "accepted":
        return 1, {
            "channel_valid": False,
            "control_status": ctrl_status,
            "reason": "00-control positive baseline was not accepted; submission channel/environment invalid",
        }

    def is_accepted(slot_name: str) -> bool:
        return _slot_status_lower(results.get(slot_name)) == "accepted"

    inferred = {
        "pid_binary_required": not is_accepted("01-var-xml-only"),
        "piping_topology_required": not is_accepted("02-var-no-topology"),
        "extended_attributes_required": not is_accepted("03-var-minimal-attrs"),
        "strict_vendor_whitespace_required": not is_accepted("04-var-plain-xml-format"),
        "synthetic_uids_accepted": is_accepted("05-var-synthetic-uids"),
    }

    next_actions: list[str] = []
    if inferred["piping_topology_required"]:
        next_actions.append("V2-topology-split")
    if inferred["extended_attributes_required"]:
        next_actions.append("V2-attrs-bisect")
    if not inferred["synthetic_uids_accepted"]:
        next_actions.append("V2-uid-format-probe")
    if not next_actions:
        next_actions.append("proceed-to-converted-dxf-pilot-submission")

    summary = {
        "channel_valid": True,
        "manifest_sha256": expected_sha,
        "inferred_requirements": inferred,
        "next_round_actions": next_actions,
        "slot_statuses": {sl: _slot_status_lower(results.get(sl)) for sl in expected_slots if sl in results},
    }
    return 0, summary


def audit_submission_packages(submissions_root: Path) -> tuple[int, dict[str, Any]]:
    spec = xml_spec_check.load_spec()
    pkg_dirs: list[Path] = []
    if (submissions_root / "submission-manifest.json").is_file():
        pkg_dirs.append(submissions_root)
    elif submissions_root.is_dir():
        for child in sorted(submissions_root.iterdir()):
            if child.is_dir() and (child / "submission-manifest.json").is_file():
                pkg_dirs.append(child)

    errors: list[str] = []
    if not pkg_dirs:
        errors.append("no submission packages containing submission-manifest.json found")

    pkg_reports: list[dict[str, Any]] = []
    tot_slots = 0
    tot_files = 0
    tot_bytes = 0

    for pdir in pkg_dirs:
        pname = pdir.name
        pkg_errors: list[str] = []
        mp = pdir / "submission-manifest.json"
        rp = pdir / "receipt.json"

        receipt_state = "missing" if not rp.is_file() else "invalid"
        manifest: dict[str, Any] = {}
        slot_index: dict[str, dict[str, Any]] = {}
        try:
            raw_m = mp.read_text(encoding="utf-8")
            if HOST_PATH_LEAK_RE.search(raw_m):
                pkg_errors.append(f"{pname}: host path leak detected in submission-manifest.json")
            manifest = _json_object(raw_m)
            slot_index = _manifest_slots(manifest)
            if not rp.is_file():
                raise ValueError("missing receipt.json")
            raw_r = rp.read_text(encoding="utf-8")
            if HOST_PATH_LEAK_RE.search(raw_r):
                pkg_errors.append(f"{pname}: host path leak detected in receipt.json")
            rows = _receipt_rows(manifest, slot_index, _json_object(raw_r))
            if rows.keys() != slot_index.keys():
                pkg_errors.append(f"{pname}: receipt.json slot list does not match manifest slots")
            pending = any(_slot_status_lower(rows.get(name)) == "pending" for name in slot_index)
            receipt_state = "pending" if pending else "completed"
        except (ValueError, OSError) as exc:
            pkg_errors.append(f"{pname}: {exc}")

        pkind = str(manifest.get("package_kind") or f"round{manifest.get('round', 1)}_subtraction")
        plant = manifest.get("plant")
        decl_m_sha = str(manifest.get("manifest_sha256") or "")
        slots = slot_index.values()
        p_files = 0
        p_bytes = 0
        for s in slots:
            sname = str(s.get("slot") or "")
            expect_strict = bool(s.get("expect_strict_vendor_pass", True))
            for fmeta in s.get("files") or []:
                rel_p = str(fmeta.get("path") or "")
                if (
                    not rel_p
                    or rel_p.startswith(("/", "\\"))
                    or ".." in Path(rel_p).parts
                    or HOST_PATH_LEAK_RE.search(rel_p)
                ):
                    pkg_errors.append(f"{pname}/{sname}: unsafe or leaked path entry")
                    continue
                fp = pdir / rel_p
                if not fp.is_file():
                    pkg_errors.append(f"{pname}/{sname}: missing deliverable file in slot")
                    continue
                raw_b = fp.read_bytes()
                decl_len = int(fmeta.get("bytes", -1))
                decl_sha = str(fmeta.get("sha256") or "")
                actual_sha = hashlib.sha256(raw_b).hexdigest()
                if len(raw_b) != decl_len:
                    pkg_errors.append(
                        f"{pname}/{sname}: byte length mismatch ({len(raw_b)} != {decl_len})"
                    )
                if actual_sha != decl_sha:
                    pkg_errors.append(
                        f"{pname}/{sname}: sha256 mismatch ({actual_sha[:12]} != {decl_sha[:12]})"
                    )
                p_files += 1
                p_bytes += len(raw_b)

                fname_lower = fp.name.lower()
                if fname_lower.endswith("_data.xml") or fname_lower.endswith("_meta.xml"):
                    kind = "data" if fname_lower.endswith("_data.xml") else "meta"
                    txt_xml = raw_b.decode("utf-8", errors="replace")
                    scrubbed_xml = (
                        IFILE_FILEPATH_ATTR_RE.sub(r'\1""', txt_xml)
                        if kind == "meta"
                        else txt_xml
                    )
                    if HOST_PATH_LEAK_RE.search(scrubbed_xml):
                        pkg_errors.append(f"{pname}/{sname}: host path leak inside {kind} XML")
                    v_schema = xml_spec_check.check_xml_bytes(
                        f"{sname}_{kind}.xml", kind, raw_b, spec, strict=False, expected_plant=plant
                    )
                    if v_schema:
                        pkg_errors.append(
                            f"{pname}/{sname}: {len(v_schema)} SchemaOnly XML violations"
                        )
                    if expect_strict:
                        v_strict = xml_spec_check.check_xml_bytes(
                            f"{sname}_{kind}.xml",
                            kind,
                            raw_b,
                            spec,
                            strict=True,
                            expected_plant=plant,
                        )
                        if v_strict:
                            pkg_errors.append(
                                f"{pname}/{sname}: {len(v_strict)} StrictVendor XML violations"
                            )

        tot_slots += len(slots)
        tot_files += p_files
        tot_bytes += p_bytes
        errors.extend(pkg_errors)

        pkg_reports.append(
            {
                "package_dir": pname,
                "package_kind": pkind,
                "plant": plant,
                "manifest_sha256": decl_m_sha,
                "slot_count": len(slots),
                "file_count": p_files,
                "total_bytes": p_bytes,
                "receipt_state": receipt_state,
                "sppid_c1_d_precheck_status": manifest.get(
                    "sppid_c1_d_precheck_status", "unverified_no_sppid_runner"
                ),
                "audit_passed": len(pkg_errors) == 0,
            }
        )

    passed = (len(pkg_dirs) > 0) and (len(errors) == 0)
    report = {
        "schema_version": 1,
        "audit_passed": passed,
        "total_packages": len(pkg_dirs),
        "total_slots": tot_slots,
        "total_files": tot_files,
        "total_bytes": tot_bytes,
        "packages": pkg_reports,
        "errors": errors[:100],
    }
    return (0 if passed else 1), report


def _build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="precheck_and_receipt.py",
        description="Run three-gate SPPID prechecks (LX-8) or evaluate external platform receipts (LX-9).",
    )
    sub = p.add_subparsers(dest="subcmd", required=True)

    p_pre = sub.add_parser("precheck", help="Run Gate 1 (XML) + Gate 2 (SPPID open) + Gate 3 (SPPID publish diff)")
    p_pre.add_argument("--bundle-dir", required=True, help="Directory holding .pid + _Data.xml + _Meta.xml")
    p_pre.add_argument("--plant", default=None, help="Expected Plant attribute (required with a runner)")
    p_pre.add_argument("--runner", default=None, help="Override OCS_PID_SPPID_RUNNER executable")
    p_pre.add_argument("--timeout", type=int, default=180, help="Per-step runner timeout in seconds")
    p_pre.add_argument(
        "--allow-unverified-sppid",
        action="store_true",
        help="Exit 0 on Gate 1 pass when no SPPID runner is configured (marks unverified_no_sppid_runner)",
    )
    p_pre.add_argument("--out-json", default=None, help="Optional JSON output path")

    p_ev = sub.add_parser("evaluate-receipt", help="Validate receipt.json and derive R1..R5 + Round-2 plan")
    p_ev.add_argument("--manifest", required=True, help="Path to submission-manifest.json")
    p_ev.add_argument("--receipt", required=True, help="Path to receipt.json")
    p_ev.add_argument("--out-json", default=None, help="Optional JSON output path")

    p_aud = sub.add_parser(
        "audit-packages",
        help="Audit cryptographic SHA-256 integrity, host-path sanitization, and Gate-1 XML spec across submission packages",
    )
    p_aud.add_argument(
        "--submissions-root",
        required=True,
        help="Directory holding one or more built submission package subdirectories",
    )
    p_aud.add_argument("--out-json", default=None, help="Optional sanitized readiness JSON path")
    return p


def main(argv: Sequence[str] | None = None) -> int:
    parser = _build_parser()
    try:
        args = parser.parse_args(list(argv) if argv is not None else None)
    except SystemExit as exc:
        code = exc.code if isinstance(exc.code, int) else 2
        return 0 if code == 0 else 2

    if args.subcmd == "precheck":
        bdir = Path(args.bundle_dir)
        if not bdir.is_dir():
            print(f"error: bundle-dir does not exist: {bdir}", file=sys.stderr)
            return 2
        rc, rep = run_precheck(
            bdir,
            plant=args.plant,
            runner_path=args.runner,
            timeout_sec=args.timeout,
            allow_unverified_sppid=args.allow_unverified_sppid,
        )
        if args.out_json:
            Path(args.out_json).write_text(json.dumps(rep, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(
            f"PRECHECK\tgate1={rep['gate1_xml_spec']['passed']}\tsppid={rep['sppid_c1_d_precheck_status']}\tready={rep['ready_for_external_submission']}"
        )
        return rc

    if args.subcmd == "evaluate-receipt":
        mp = Path(args.manifest)
        rp = Path(args.receipt)
        if not mp.is_file() or not rp.is_file():
            print("error: --manifest and --receipt must point to existing JSON files", file=sys.stderr)
            return 2
        rc, ev = evaluate_receipt(mp, rp)
        if args.out_json:
            Path(args.out_json).write_text(json.dumps(ev, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(f"RECEIPT_EVAL\trc={rc}\tchannel_valid={ev.get('channel_valid')}")
        return rc

    if args.subcmd == "audit-packages":
        sroot = Path(args.submissions_root)
        if not sroot.is_dir():
            print(f"error: submissions-root does not exist: {sroot}", file=sys.stderr)
            return 2
        rc, rep = audit_submission_packages(sroot)
        if args.out_json:
            out_p = Path(args.out_json)
            out_p.parent.mkdir(parents=True, exist_ok=True)
            out_p.write_text(json.dumps(rep, indent=2) + "\n", encoding="utf-8")
        print(
            f"AUDIT_PACKAGES\tpassed={rep['audit_passed']}\tpackages={rep['total_packages']}\tslots={rep['total_slots']}\tfiles={rep['total_files']}"
        )
        return rc

    return 2


if __name__ == "__main__":
    raise SystemExit(main())
