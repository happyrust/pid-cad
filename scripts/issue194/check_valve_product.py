"""Read-only #271 full-product regression checklist and Cargo receipt checker.

With no file argument, print the exact command for the coordinator. Supplying
a text transcript never builds, executes a binary or reads a private corpus.
"""
import argparse
from pathlib import Path
import re
import sys


ENGINEERING = "pid::engineering::valve_tests::"
PROPERTIES = "io::pid_convert::valve_properties::tests::"
CASES = (
    "io::pid_publish::tests::uid_allocator_and_derived_uids_follow_sppid_grammar",
    PROPERTIES + "installed_valve_review_preserves_native_pipeline_identity",
    ENGINEERING + "all_six_views_reach_the_normal_project_loader",
    ENGINEERING + "invalid_same_name_candidates_cannot_replace_an_installed_project",
    ENGINEERING + "only_the_saved_legacy_revision_can_be_restored",
    ENGINEERING + "previous_path_is_bound_to_the_saved_revision_even_for_valid_typed_bytes",
    PROPERTIES + "installed_project_checks_reopened_fields_and_manual_overrides",
    PROPERTIES + "missing_or_cleared_model_stays_unverified_for_every_reviewed_family",
    "io::pid_convert::export::valve_roundtrip::gate_profile_is_identical_for_direct_and_reopened_author_xml",
    "app::commands::pidprops::tests::inserted_gate_keeps_reuse_after_disk_reopen",
    "app::commands::pidprops::tests::valve_grade_edits_survive_undo_redo_and_reexport",
    PROPERTIES + "reused_valve_grade_edit_preserves_boolean_and_override_semantics",
    ENGINEERING + "reloaded_project_preserves_author_suffix_and_explicit_clears",
)
PRIVATE = (
    "pid::engineering::tests::library_private_project_roundtrip",
    "io::pid_publish::names::tests::real_94_xml_name_and_diameter_rule_audit",
    "io::pid_publish_check::tests::real_sppid_xml_samples_have_zero_violations",
)


def command():
    """Print only. #195 owns the product checkout, cache, build lock and invocation."""
    return ["cargo", "test", "--offline", "--locked", "--lib", "--", "--exact",
            "--test-threads=1", *CASES]


def verify(text, exit_code):
    """Accept one verbose Windows product libtest run, including a shared gate."""
    if exit_code != 0:
        raise ValueError("nonzero product exit")
    lines = [line.strip() for line in text.splitlines()]
    headers = [s for s in lines if s.startswith("Running unittests ")]
    if len(headers) != 1 or not re.fullmatch(
            r"Running unittests src[/\\]lib\.rs \((?:.*[/\\])?OpenCADStudio-[0-9a-f]+\.exe\)",
            headers[0], re.IGNORECASE):
        raise ValueError("need the Windows product library test header")
    starts = [i for i, s in enumerate(lines) if re.fullmatch(r"running \d+ tests?", s)]
    ends = [i for i, s in enumerate(lines) if s.startswith("test result:")]
    if len(starts) != 1 or len(ends) != 1 or not lines.index(headers[0]) < starts[0] < ends[0]:
        raise ValueError("need a single complete test run")
    start, end = starts[0], ends[0]
    for i, line in enumerate(lines):
        if line.startswith("error: test failed") or (
                (i <= start or i > end) and line.startswith("test ") and " ... " in line):
            raise ValueError("unexpected result outside test run")
    summary = re.fullmatch(
        r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; "
        r"\d+ filtered out; finished in \d+(?:\.\d+)?s", lines[end])
    if not summary:
        raise ValueError("unsuccessful or missing summary")
    passed, ignored = map(int, summary.groups())
    results = {}
    for line in lines[start + 1:end]:
        match = re.fullmatch(r"test (\S+)( - should panic)? \.\.\. (ok|ignored(?:, .*)?)", line)
        if not match:
            if line.startswith("test ") and " ... " in line:
                raise ValueError("unexpected test status")
            continue
        case, panic, status = match.groups()
        if panic and case in CASES:
            raise ValueError("unexpected panic marker")
        if case in results:
            raise ValueError("duplicate result")
        results[case] = status == "ok"
    if (len(results) != int(lines[start].split()[1]) or sum(results.values()) != passed
            or len(results) - passed != ignored):
        raise ValueError("test totals disagree")
    if any(results.get(name) for name in PRIVATE):
        raise ValueError("private evidence must be reviewed separately")
    if not all(results.get(name) for name in CASES):
        raise ValueError("missing required product test")
    return len(CASES)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--log", type=Path, help="One UTF-8, uncolored, verbose product libtest log")
    parser.add_argument("--exit-code", type=int, help="Exit code of that Cargo command")
    args = parser.parse_args()
    if args.log is None:
        if args.exit_code is not None:
            parser.error("--exit-code requires --log")
        print(" ".join(command()))
        return 0
    if args.exit_code is None:
        parser.error("--log requires --exit-code")
    try:
        count = verify(args.log.read_text(encoding="utf-8-sig"), args.exit_code)
    except (OSError, UnicodeError):
        print("Cannot read the UTF-8 product receipt.", file=sys.stderr)
        return 2
    except ValueError as error:
        print(f"Product receipt rejected: {error}", file=sys.stderr)
        return 2
    print(f"Confirmed {count} public product tests. Private checks and release remain separate.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
