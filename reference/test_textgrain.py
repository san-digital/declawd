#!/usr/bin/env python3
"""Tests for the standard-library textGrain teaching reference."""
from __future__ import annotations

import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(Path(__file__).resolve().parent))

import textgrain_reference as reference
import verify_textgrain_upstream as verifier


class TextGrainReferenceTest(unittest.TestCase):
    def load(self, name: str) -> tuple[dict, bytes]:
        data = (ROOT / "fixtures/textgrain" / name).read_bytes()
        return json.loads(data), data

    def test_official_blake3_rows(self) -> None:
        vectors, _ = self.load("blake3-vectors-v1.json")
        key = vectors["key"].encode()
        self.assertEqual(len(vectors["cases"]), 11)
        for case in vectors["cases"]:
            message = bytes(range(case["input_len"]))
            for name, stream in (
                ("keyed_hash", lambda *part: reference.blake3_keyed(key, message, *part)),
                (
                    "derive_key",
                    lambda *part: reference.blake3_derive_key(
                        vectors["context_string"], message, *part
                    ),
                ),
            ):
                with self.subTest(name, input_len=case["input_len"]):
                    expected = bytes.fromhex(case[name])
                    self.assertEqual(len(expected), 131)
                    self.assertEqual(stream(), expected[:32])
                    self.assertEqual(stream(0, 131), expected)
                    self.assertEqual(stream(62, 4), expected[62:66])
                    self.assertEqual(stream(128, 3), expected[128:])

    def test_blake3_refuses_more_than_one_block(self) -> None:
        with self.assertRaisesRegex(ValueError, "at most 64 bytes"):
            reference.blake3_keyed(reference.KEY, bytes(65))

    def test_published_rows(self) -> None:
        published, _ = self.load("published-values-v1.json")
        self.assertEqual(published["key_hex"], reference.KEY.hex())
        positions = published["column_zero_positions"]
        self.assertEqual(len(positions), 11)
        for row in positions:
            with self.subTest(row=row):
                self.assertEqual(len(row["context"]), row["window"])
                self.assertEqual(
                    reference.replay(
                        [*row["context"], row["token"]],
                        reference.KEY, row["window"], row["blocks"], 0,
                    ),
                    (0, [row["block"]], [row["score_word"]]),
                )
        self.assertEqual(len(published["score_words"]), 6)
        for row in published["score_words"]:
            with self.subTest(row=row):
                word = reference.score_word(
                    reference.KEY, tuple(row["context"]),
                    row["block"], row["blocks"], row["column"],
                )
                self.assertEqual(word, row["score_word"])
        self.assertEqual(len(published["tail_probabilities"]), 3)
        for row in published["tail_probabilities"]:
            with self.subTest(row=row):
                tail = math.exp(
                    reference.ln_gamma_tail(row["scored_position_count"], row["score_sum"])
                )
                self.assertAlmostEqual(tail, row["tail_probability"], places=10)

    def test_the_smallest_and_largest_words_have_finite_scores(self) -> None:
        self.assertAlmostEqual(reference.position_score(0), 2**-33, delta=1e-19)
        self.assertAlmostEqual(
            reference.position_score(2**32 - 1), 33 * math.log(2), delta=1e-14
        )

    def test_profile_is_bound_to_the_runtime_and_the_verifier(self) -> None:
        profile, source = self.load("profile-v1.json")
        self.assertEqual(hashlib.sha256(source).hexdigest(), reference.PROFILE_SHA256)
        self.assertEqual(
            profile["parameters"],
            {
                "key_hex": reference.KEY.hex(),
                "window": reference.WINDOW,
                "blocks": reference.BLOCKS,
                "column": reference.COLUMN,
            },
        )
        self.assertEqual(
            profile["hash"]["partition_domain"].encode(), reference.PARTITION_DOMAIN
        )
        self.assertEqual(profile["hash"]["score_domain"].encode(), reference.SCORE_DOMAIN)
        self.assertEqual(profile["reference"]["file_sha256"], verifier.UPSTREAM_SHA256)
        published, _ = self.load("published-values-v1.json")
        self.assertEqual(
            published["source"],
            {name: profile["reference"][name] for name in published["source"]},
        )

    def test_traces_match_their_expected_results(self) -> None:
        for name, scored, repeated in (
            ("marked", 231, 6), ("unmarked", 235, 2), ("repeated", 7, 2), ("short", 0, 0),
        ):
            with self.subTest(name):
                trace, source = self.load(f"trace-{name}-v1.json")
                self.assertIn("expected", trace)
                report = reference.score_trace(trace, source)
                self.assertEqual(report["scored_position_count"], scored)
                self.assertEqual(report["repeated_context_count"], repeated)
                self.assertEqual(report["trace_sha256"], hashlib.sha256(source).hexdigest())

    def test_short_trace_has_no_decimals(self) -> None:
        report = reference.score_trace(*self.load("trace-short-v1.json"))
        self.assertEqual(report["status"], "insufficient_data")
        for name in ("score_sum", "mean_score", "tail_probability"):
            self.assertIsNone(report[name])
        self.assertEqual(report["blocks"]["sha256"], hashlib.sha256(b"").hexdigest())

    # The strings come from the same formula in 60-digit decimal arithmetic.
    def test_tails_keep_six_digits_at_the_input_limits(self) -> None:
        for scored, total, expected in (
            (1, 1e-9, "1.00000e0"),
            (1, 22.87, "1.16865e-10"),
            (1_000, 999.9999, "4.95796e-1"),
            (1_000, 1_000.0, "4.95795e-1"),
            (99_997, 98_000.0, "1.00000e0"),
            (99_997, 99_996.9, "4.99706e-1"),
            (99_997, 99_997.0, "4.99579e-1"),
            (99_997, 120_000.0, "6.26731e-771"),
            (99_997, 2_287_308.9, "9.53880e-814013"),
        ):
            with self.subTest(scored=scored, total=total):
                tail = reference.ln_gamma_tail(scored, total)
                self.assertEqual(reference.six_digits(tail), expected)

    def test_rounding_up_to_ten_moves_the_exponent(self) -> None:
        self.assertEqual(reference.six_digits(-0.0), "1.00000e0")
        self.assertEqual(reference.six_digits(-1e-20), "1.00000e0")
        self.assertEqual(reference.six_digits(math.log(0.099999999)), "1.00000e-1")
        self.assertEqual(reference.six_digits(math.log(0.099999)), "9.99990e-2")

    def test_compensated_sum_keeps_what_plain_addition_loses(self) -> None:
        self.assertEqual(reference.compensated_sum([1.0, 1e100, 1.0, -1e100]), 2.0)
        self.assertEqual(reference.compensated_sum([]), 0.0)

    def test_trace_refuses_prose_and_a_wrong_expected_result(self) -> None:
        trace, source = self.load("trace-short-v1.json")
        trace["text"] = "not accepted"
        with self.assertRaisesRegex(ValueError, "unknown trace fields"):
            reference.score_trace(trace, source)
        trace, source = self.load("trace-marked-v1.json")
        trace["expected"]["score_sum"] = "583.445680"
        with self.assertRaisesRegex(reference.ExpectedMismatch, "expected result"):
            reference.score_trace(trace, source)
        for malformed in (None, {**trace["expected"], "score_sum": "583.44568"}):
            trace["expected"] = malformed
            with self.assertRaisesRegex(ValueError, "expected"):
                reference.score_trace(trace, source)

    def test_tokenizer_metadata_uses_the_schema_character_limit(self) -> None:
        trace, source = self.load("trace-short-v1.json")
        trace["tokenizer"]["model_id"] = "\u00e9" * 256
        reference.score_trace(trace, source)
        for refused in ("\u00e9" * 257, "", "bad\ud800metadata"):
            trace["tokenizer"]["model_id"] = refused
            with self.assertRaisesRegex(ValueError, "1 to 256 characters"):
                reference.score_trace(trace, source)

    def test_verifier_refuses_other_files_before_running_them(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            other = Path(temporary) / "textgrain.py"
            other.write_text("print('this file was run')\n", encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(Path(verifier.__file__)), str(other)],
                capture_output=True,
                text=True,
            )
        self.assertEqual(result.returncode, 1)
        self.assertIn("SHA-256", result.stderr)
        self.assertNotIn("this file was run", result.stdout)

    def test_verifier_needs_every_trace(self) -> None:
        traces = (ROOT / "fixtures/textgrain").glob("trace-*.json")
        self.assertEqual(sorted(verifier.TRACES), sorted(path.name for path in traces))
        with (
            tempfile.TemporaryDirectory() as empty,
            patch.object(verifier, "ROOT", Path(empty)),
            patch.object(sys, "argv", ["verify_textgrain_upstream.py", "textgrain.py"]),
            self.assertRaisesRegex(FileNotFoundError, "trace-marked-v1.json"),
        ):
            verifier.main()


if __name__ == "__main__":
    unittest.main()
