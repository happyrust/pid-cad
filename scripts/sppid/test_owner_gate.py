import json
from pathlib import Path

from test_build_submission_round1 import _make_strict_vendor_sample
import precheck_and_receipt as gate


def test_copy_only_runner_cannot_claim_independent_publish(tmp_path, monkeypatch):
    bundle = tmp_path / "bundle"
    bundle.mkdir()
    _make_strict_vendor_sample(bundle, stem="A")
    (bundle / "A.pid").write_bytes(b"synthetic PID")

    def copy_only(cmd, **kw):
        import subprocess

        out = Path(cmd[cmd.index("--out") + 1])
        stage = cmd[1]
        if stage == "publish":
            for raw in bundle.glob("*.xml"):
                (out / raw.name).write_bytes(raw.read_bytes())
        receipt = {
            "mode": "controlled_vm",
            "files": [
                {"file": "A.pid", ("opened" if stage == "open" else "published"): True}
            ],
        }
        (out / (stage + "-result.json")).write_text(json.dumps(receipt))
        return subprocess.CompletedProcess(cmd, 0)

    monkeypatch.setattr(gate.subprocess, "run", copy_only)
    code, report = gate.run_precheck(bundle, plant="P01", runner_path="test-copy-only")
    assert code != 0 and not report["ready_for_external_submission"]
