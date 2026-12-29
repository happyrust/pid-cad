"""Synthetic tests only. No binaries, working drawings, or environment inputs."""

import itertools
import sys
import unittest
from functools import partial
from pathlib import Path

# Also support an isolated Python interpreter without the working directory.
sys.path.insert(0, str(Path(__file__).resolve().parent))
try:
    from guarded_libtest import Capture, Rejected, guarded_run
finally:
    sys.path.pop(0)


A = "fiction::amber::measure"
B = "fiction::blue::measure"
EXTRA = "fiction::amber::measure_more"
POLICY = (A, B)
# Independent fixture inventory: six tests, only two approved for this batch.
run_batch = partial(guarded_run, approved_total=6)
FLAGS = ("--ignored", "--exact", "--test-threads=1", "--format=pretty", "--color=never")


def listing(*names):
    if not names:
        return Capture(0, b"0 tests, 0 benchmarks\n")
    lines = "".join(f"{name}: test\n" for name in names)
    unit = "test" if len(names) == 1 else "tests"
    return Capture(0, f"{lines}\n{len(names)} {unit}, 0 benchmarks\n".encode())


def receipt(name, filtered=5):
    return Capture(
        0,
        (
            f"\nrunning 1 test\ntest {name} ... ok\n\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
            f"{filtered} filtered out; finished in 0.01s\n\n"
        ).encode()
    )


class Fake:
    """Record every call, including an unexpected attempted execution."""

    def __init__(self):
        self.calls = []
        self.runs = []
        self.lists = {A: listing(A), B: listing(B)}
        self.results = {A: receipt(A), B: receipt(B)}

    def __call__(self, args):
        self.calls.append(args)
        if args[0] == "--list":
            sample = self.lists[args[-1]]
        else:
            self.runs.append(args[-1])
            sample = self.results[args[-1]]
        if type(sample) is Capture:
            return sample._replace(invoked_args=args)
        return sample


class GuardTests(unittest.TestCase):
    def reject_request(self, request, policy=POLICY):
        fake = Fake()
        with self.assertRaises(Rejected):
            run_batch(approved=policy, requested=request, invoke=fake)
        self.assertEqual(fake.calls, [])

    def test_complete_batch_preflights_every_name_before_execution(self):
        fake = Fake()
        n = run_batch(approved=POLICY, requested=[B, A], invoke=fake)
        self.assertEqual(n, 2)
        self.assertEqual(
            fake.calls,
            [("--list", *FLAGS, A), ("--list", *FLAGS, B), (*FLAGS, A), (*FLAGS, B)],
        )

    def test_crlf_single_name(self):
        fake = Fake()
        for data in (fake.lists, fake.results):
            data[A] = Capture(0, data[A].stdout.replace(b"\n", b"\r\n"))
        self.assertEqual(run_batch(approved=(A,), requested=[A], invoke=fake), 1)
        self.assertEqual(fake.runs, [A])

    def test_missing_or_invalid_inventory_stops_before_listing(self):
        fake = Fake()
        with self.assertRaises(Rejected):
            guarded_run(approved=POLICY, requested=[A, B], invoke=fake)
        self.assertEqual(fake.calls, [])
        for total in (None, False, True, 0, -1, 1, 6.0, "6", b"6", sys.maxsize + 1):
            with self.subTest(total=total):
                with self.assertRaises(Rejected):
                    run_batch(approved=POLICY, requested=[A, B], invoke=fake, approved_total=total)
                self.assertEqual(fake.calls, [])
        with self.assertRaises(Rejected):
            run_batch(approved=(A,), requested=[A], invoke=fake, approved_total=True)
        self.assertEqual(fake.calls, [])

    def test_filtered_count_is_relative_to_the_independent_total(self):
        for total, filtered in ((1, 0), (6, 5), (1000, 999)):
            with self.subTest(total=total):
                fake = Fake()
                fake.results[A] = receipt(A, filtered)
                count = run_batch(approved=(A,), requested=[A], invoke=fake, approved_total=total)
                self.assertEqual((count, fake.runs), (1, [A]))
        # The ignored subset, the requested batch and the entire binary differ.
        for wrong_total in (2, 5, 7):
            with self.subTest(wrong_total=wrong_total):
                fake = Fake()
                with self.assertRaises(Rejected):
                    run_batch(
                        approved=POLICY, requested=[B, A], invoke=fake, approved_total=wrong_total
                    )
                self.assertEqual(fake.runs, [A])

    def test_wrong_filtered_count_on_first_or_last_receipt(self):
        for name, expected_runs in ((A, [A]), (B, [A, B])):
            for filtered in (0, 1, 4, 6, 999, "05", "+5", "-1", "5.0", "", "5 "):
                with self.subTest(name=name, filtered=filtered):
                    fake = Fake()
                    fake.results[name] = receipt(name, filtered)
                    with self.assertRaises(Rejected):
                        run_batch(approved=POLICY, requested=[A, B], invoke=fake)
                    self.assertEqual(fake.runs, expected_runs)

    def test_zero_executed_with_exit_zero_is_rejected(self):
        fake = Fake()
        fake.results[A] = Capture(
            0,
            b"\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; "
            b"0 measured; 6 filtered out; finished in 0.00s\n\n",
        )
        with self.assertRaises(Rejected):
            run_batch(approved=POLICY, requested=[A, B], invoke=fake)
        self.assertEqual(fake.runs, [A])

    def test_no_current_execution_cannot_reuse_an_earlier_success(self):
        old = Fake()
        previous = {}

        def record(args):
            previous[args] = old(args)
            return previous[args]

        self.assertEqual(run_batch(approved=POLICY, requested=[A, B], invoke=record), 2)
        for skip_at in range(4):
            with self.subTest(skip_at=skip_at):
                current = Fake()
                skipped = []

                def skip(args):
                    if len(current.calls) == skip_at:
                        skipped.append(args)
                        return previous[args]
                    return current(args)

                with self.assertRaises(Rejected):
                    run_batch(approved=POLICY, requested=[A, B], invoke=skip)
                self.assertEqual(skipped, [old.calls[skip_at]])
                self.assertIsNot(skipped[0], previous[skipped[0]].invoked_args)
                self.assertEqual(current.calls, old.calls[:skip_at])
                self.assertEqual(current.runs, [A] if skip_at == 3 else [])

    def test_unbound_or_copied_arguments_cannot_attest_a_call(self):
        for at in (0, 2):
            for copy_args in (False, True):
                with self.subTest(at=at, copy_args=copy_args):
                    fake = Fake()

                    def unbound(args):
                        result = fake(args)
                        if len(fake.calls) == at + 1:
                            bound = tuple(list(args)) if copy_args else None
                            return result._replace(invoked_args=bound)
                        return result

                    with self.assertRaises(Rejected):
                        run_batch(approved=POLICY, requested=[A, B], invoke=unbound)
                    self.assertEqual(len(fake.calls), at + 1)
                    self.assertEqual(fake.runs, [A] if at == 2 else [])

    def test_interruptions_never_continue_to_the_next_call(self):
        for at in range(4):
            for error in (TimeoutError, InterruptedError, KeyboardInterrupt):
                with self.subTest(at=at, error=error):
                    fake = Fake()
                    calls = []

                    def stop(args):
                        calls.append(args)
                        if len(calls) == at + 1:
                            raise error()
                        return fake(args)

                    expected = KeyboardInterrupt if error is KeyboardInterrupt else Rejected
                    with self.assertRaises(expected):
                        run_batch(approved=POLICY, requested=[B, A], invoke=stop)
                    self.assertEqual(len(calls), at + 1)
                    self.assertEqual(fake.runs, [A] if at == 3 else [])

    def test_empty_lists_malformed_containers_and_empty_filters(self):
        for request in (None, "", A, [], (), {A, B}, [None], [A, "", B], [A, B, ""]):
            with self.subTest(request=request):
                self.reject_request(request)
        for policy in ((), None, [A, B], (A, ""), (A, A)):
            with self.subTest(policy=policy):
                self.reject_request([A, B], policy)

    def test_trailing_split_regression(self):
        self.reject_request((A + " " + B + " ").split(" "))

    def test_malformed_names_fail_even_if_the_policy_contains_them(self):
        for name in (
            " ", "\t", "measure", "::a", "a::", "a::::b", A + "\n", A + "\r",
            A + " ", " " + A, A + "\0", A + "\u200b", A + "*", A + ";",
            "--ignored", "--list", "--skip", "-h", "a::b --ignored", 0, b"foo::bar",
        ):
            with self.subTest(name=name):
                self.reject_request([name], (name,))

    def test_truncation_duplicate_and_unapproved_names(self):
        for request in (
            [A], [A, B[:-1]], [A, "blue::measure"], [A, A], [A, B, A],
            [A, EXTRA], [A, B, EXTRA], [A, B.upper()],
        ):
            with self.subTest(request=request):
                self.reject_request(request)

    def test_second_listing_blocks_the_entire_batch(self):
        good = listing(B).stdout
        for bad in (
            listing(), listing(B, B), listing(B, EXTRA), listing(A), listing(EXTRA),
            Capture(0, b""), Capture(0, good[:-1]), Capture(0, good.split(b"\n\n")[0]),
            Capture(0, good.replace(b"1 test", b"2 tests")),
            Capture(0, good.replace(b": test", b": benchmark")),
            Capture(0, good.replace(b"0 benchmarks", b"1 benchmark")),
            Capture(0, good + b"unknown\n"), Capture(0, b"\xff"), Capture(1, good),
            Capture(0, good, b"warning"), Capture(True, good), None,
        ):
            with self.subTest(bad=bad):
                fake = Fake()
                fake.lists[B] = bad
                with self.assertRaises(Rejected):
                    run_batch(approved=POLICY, requested=[A, B], invoke=fake)
                self.assertEqual(fake.calls, [("--list", *FLAGS, A), ("--list", *FLAGS, B)])
                self.assertEqual(fake.runs, [])

    def test_only_complete_permutations_pass(self):
        choices = (A, B, EXTRA, "", " ", "--list", None, A[:-1])
        accepted = rejected = 0
        for width in range(5):
            for request in itertools.product(choices, repeat=width):
                if request in ((A, B), (B, A)):
                    fake = Fake()
                    count = run_batch(approved=POLICY, requested=request, invoke=fake)
                    self.assertEqual(count, 2)
                    self.assertEqual(fake.runs, [A, B])
                    accepted += 1
                else:
                    self.reject_request(request)
                    rejected += 1
        self.assertEqual((accepted, rejected), (2, 4679))

    def test_every_truncated_prefix_stops_the_batch(self):
        for field, name, output, expected_runs in (
            ("lists", B, listing(B).stdout, []),
            ("results", A, receipt(A).stdout, [A]),
        ):
            for ending in (b"\n", b"\r\n"):
                raw = output.replace(b"\n", ending)
                for length in range(len(raw)):
                    with self.subTest(field=field, ending=ending, length=length):
                        fake = Fake()
                        getattr(fake, field)[name] = Capture(0, raw[:length])
                        with self.assertRaises(Rejected):
                            run_batch(approved=POLICY, requested=[A, B], invoke=fake)
                        self.assertEqual(fake.runs, expected_runs)

    def test_snapshot_survives_request_mutation(self):
        fake = Fake()
        request = [A, B]

        def mutate(args):
            request[:] = ["", EXTRA]
            return fake(args)

        self.assertEqual(run_batch(approved=POLICY, requested=request, invoke=mutate), 2)
        self.assertEqual(fake.runs, [A, B])

    def test_bad_first_receipt_stops_second_call(self):
        good = receipt(A).stdout
        for bad in (
            receipt(B), Capture(1, good), Capture(0, good, b"warning"),
            Capture(0, b""), Capture(0, good.split(b"test result:")[0]),
            Capture(0, good.replace(b"running 1 test", b"running 0 tests")),
            Capture(0, good.replace(b"1 passed", b"0 passed")),
            Capture(0, good.replace(b"0 ignored", b"1 ignored")),
            Capture(0, good.replace(b"0 failed", b"1 failed")),
            Capture(0, good.split(b" finished in")[0] + b"\n\n"),
            Capture(0, good + receipt(B).stdout),
        ):
            with self.subTest(bad=bad):
                fake = Fake()
                fake.results[A] = bad
                with self.assertRaises(Rejected):
                    run_batch(approved=POLICY, requested=[A, B], invoke=fake)
                self.assertEqual(fake.runs, [A])

    def test_backend_error_is_closed_and_redacted(self):
        calls = []

        def broken(args):
            calls.append(args)
            raise OSError("fictional private output")

        with self.assertRaises(Rejected) as caught:
            run_batch(approved=POLICY, requested=[A, B], invoke=broken)
        self.assertNotIn("fictional", str(caught.exception))
        self.assertEqual(calls, [("--list", *FLAGS, A)])


if __name__ == "__main__":
    unittest.main()
