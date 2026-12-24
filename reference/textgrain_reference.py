#!/usr/bin/env python3
"""Standard-library reference for the Declawd textGrain teaching contracts."""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import stat
import struct
import sys
from typing import Any, Iterable


PROFILE_ID = "declawd.textgrain-profile/v1"
PROFILE_SHA256 = "edbaf3195cc25ae75aa09589ac0bf95a632e869db11747f7de2db20697a1c441"
TRACE_SCHEMA = "declawd.textgrain-trace/v1"
SCORE_SCHEMA = "declawd.textgrain-score/v1"
TRACE_LIMIT = 8 * 1024 * 1024
TOKEN_LIMIT = 100_000
TOKEN_ID_MAX = 4_294_967_295
KEY = bytes.fromhex("454777585d65c26fa14d560b5123e4aa90edd303b96d4a8d4ad2457af3193383")
WINDOW = 3
BLOCKS = 32
COLUMN = 0
PARTITION_DOMAIN = b"tg/block/blake3/v1\0"
SCORE_DOMAIN = b"tg/table/blake3/v1\0"
MAX_POSITIONS = TOKEN_LIMIT - WINDOW
LN_10 = 2.302585092994046
WARNINGS = [
    "public-reference-key-only",
    "tail-probability-averages-over-random-keys",
    "no-detector-threshold-or-authorship-verdict",
]

BLAKE3_IV = (
    0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A,
    0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
)
BLAKE3_PERMUTATION = (2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8)
BLAKE3_MIXES = (
    (0, 4, 8, 12), (1, 5, 9, 13), (2, 6, 10, 14), (3, 7, 11, 15),
    (0, 5, 10, 15), (1, 6, 11, 12), (2, 7, 8, 13), (3, 4, 9, 14),
)
# A message of at most 64 bytes is one block of one chunk, so every compression here starts, ends and roots the tree.
BLAKE3_SINGLE_BLOCK = 1 | 2 | 8
BLAKE3_KEYED_HASH = 16
BLAKE3_DERIVE_KEY_CONTEXT = 32
BLAKE3_DERIVE_KEY_MATERIAL = 64
MASK_32 = 0xFFFFFFFF


class ExpectedMismatch(RuntimeError):
    """A structurally valid expected result differs from the derived result."""


def blake3_compress(
    chaining: tuple[int, ...], words: tuple[int, ...], counter: int, length: int, flags: int
) -> bytes:
    state = [
        *chaining, *BLAKE3_IV[:4],
        counter & MASK_32, counter >> 32, length, flags,
    ]
    for _ in range(7):
        for index, (a, b, c, d) in enumerate(BLAKE3_MIXES):
            for word, turn_d, turn_b in ((words[2 * index], 16, 12), (words[2 * index + 1], 8, 7)):
                state[a] = (state[a] + state[b] + word) & MASK_32
                mixed = state[d] ^ state[a]
                state[d] = (mixed >> turn_d | mixed << (32 - turn_d)) & MASK_32
                state[c] = (state[c] + state[d]) & MASK_32
                mixed = state[b] ^ state[c]
                state[b] = (mixed >> turn_b | mixed << (32 - turn_b)) & MASK_32
        words = tuple(words[index] for index in BLAKE3_PERMUTATION)
    return struct.pack(
        "<16I",
        *(state[index] ^ state[index + 8] for index in range(8)),
        *(state[index + 8] ^ chaining[index] for index in range(8)),
    )


def blake3_output(
    chaining: tuple[int, ...], message: bytes, mode: int, offset: int, length: int
) -> bytes:
    if len(message) > 64:
        raise ValueError("this BLAKE3 accepts at most 64 bytes of input")
    words = struct.unpack("<16I", message.ljust(64, b"\0"))
    first = offset // 64
    last = (offset + length + 63) // 64
    output = b"".join(
        blake3_compress(chaining, words, counter, len(message), BLAKE3_SINGLE_BLOCK | mode)
        for counter in range(first, last)
    )
    start = offset - 64 * first
    return output[start:start + length]


def blake3_keyed(key: bytes, message: bytes, offset: int = 0, length: int = 32) -> bytes:
    """Read the keyed-hash output stream from a byte offset."""
    return blake3_output(struct.unpack("<8I", key), message, BLAKE3_KEYED_HASH, offset, length)


def blake3_derive_key(context: str, material: bytes, offset: int = 0, length: int = 32) -> bytes:
    """Read the derive-key output stream from a byte offset."""
    context_key = blake3_output(
        BLAKE3_IV, context.encode("utf-8"), BLAKE3_DERIVE_KEY_CONTEXT, 0, 32
    )
    return blake3_output(
        struct.unpack("<8I", context_key), material, BLAKE3_DERIVE_KEY_MATERIAL, offset, length
    )


def stream_word(key: bytes, domain: bytes, context: tuple[int, ...], index: int) -> int:
    message = domain + struct.pack(f"<{len(context)}I", *context)
    return int.from_bytes(blake3_keyed(key, message, 4 * index, 4), "little")


def block_id(key: bytes, context: tuple[int, ...], token: int, blocks: int) -> int:
    return stream_word(key, PARTITION_DOMAIN, context, token) & (blocks - 1)


def score_word(key: bytes, context: tuple[int, ...], block: int, blocks: int, column: int) -> int:
    return stream_word(key, SCORE_DOMAIN, context, blocks * column + block)


def position_score(word: int) -> float:
    return -math.log1p(-((word + 0.5) / 2**32))


def replay(
    tokens: list[int], key: bytes, window: int, blocks: int, column: int
) -> tuple[int, list[int], list[int]]:
    """Return the repeated-context count, then the block and score word of each scored position."""
    seen: set[tuple[int, ...]] = set()
    repeated = 0
    block_ids: list[int] = []
    score_words: list[int] = []
    for position in range(window, len(tokens)):
        context = tuple(tokens[position - window:position])
        if context in seen:
            repeated += 1
            continue
        seen.add(context)
        block = block_id(key, context, tokens[position], blocks)
        block_ids.append(block)
        score_words.append(score_word(key, context, block, blocks, column))
    return repeated, block_ids, score_words


def compensated_sum(values: Iterable[float]) -> float:
    """Neumaier's sum. math.fsum has no Rust counterpart, so both runtimes use this one."""
    total = 0.0
    lost = 0.0
    for value in values:
        following = total + value
        if abs(total) >= abs(value):
            lost += (total - following) + value
        else:
            lost += (value - following) + total
        total = following
    return total + lost


def ln_poisson_term(count: int, total: float) -> float:
    """Return ln(exp(-T) * T^j / j!)."""
    return compensated_sum(
        [-total, *(math.log(total / divisor) for divisor in range(1, count + 1))]
    )


def ln_gamma_tail(scored: int, total: float) -> float:
    """Return ln(exp(-T) * sum(T^j / j!, j = 0..n-1)) for a positive T."""
    series = term = 1.0
    if total >= scored:
        for count in range(scored - 1, 0, -1):
            term *= count / total
            if series + term == series:
                break
            series += term
        return ln_poisson_term(scored - 1, total) + math.log(series)
    count = scored
    while True:
        count += 1
        term *= total / count
        if series + term == series:
            break
        series += term
    return math.log1p(-(math.exp(ln_poisson_term(scored, total)) * series))


def six_digits(ln_value: float) -> str:
    """Write exp(ln_value) with six significant digits, including values far below the binary64 range."""
    exponent = math.floor(ln_value / LN_10)
    mantissa = f"{math.exp(ln_value - exponent * LN_10):.5f}"
    if mantissa == "10.00000":
        mantissa = "1.00000"
        exponent += 1
    return f"{mantissa}e{exponent}"


def word_digest(words: list[int]) -> dict[str, Any]:
    packed = struct.pack(f"<{len(words)}I", *words)
    return {
        "count": len(words),
        "byte_length": len(packed),
        "sha256": hashlib.sha256(packed).hexdigest(),
    }


def reject_duplicate_object_pairs(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON object key: {key!r}")
        result[key] = value
    return result


def reject_non_finite_constant(value: str) -> None:
    raise ValueError(f"non-finite JSON number is forbidden: {value}")


def parse_unsigned_integer(value: str) -> int:
    if value.startswith("-"):
        raise ValueError(f"signed JSON integer is forbidden: {value}")
    return int(value)


def parse_strict_json_bytes(source: bytes) -> Any:
    try:
        text = source.decode("utf-8", errors="strict")
    except UnicodeDecodeError as error:
        raise ValueError("trace must be strict UTF-8 JSON without a BOM") from error
    if text.startswith("\ufeff"):
        raise ValueError("trace must be strict UTF-8 JSON without a BOM")
    return json.loads(
        text,
        object_pairs_hook=reject_duplicate_object_pairs,
        parse_constant=reject_non_finite_constant,
        parse_int=parse_unsigned_integer,
    )


EXPECTED_FIELDS = (
    "status", "token_count", "candidate_position_count",
    "repeated_context_count", "scored_position_count", "blocks", "score_words",
    "score_sum", "mean_score", "tail_probability",
)
DECIMAL_PATTERNS = {
    "score_sum": r"(?:0|[1-9][0-9]{0,6})\.[0-9]{6}",
    "mean_score": r"(?:0|[1-9][0-9]?)\.[0-9]{6}",
    "tail_probability": r"(?:[1-9]\.[0-9]{5}e-[1-9][0-9]{0,5}|1\.00000e0)",
}


def require_integer(value: Any, maximum: int, name: str) -> None:
    if type(value) is not int or not 0 <= value <= maximum:
        raise ValueError(f"expected.{name} is out of range")


def validate_expected(value: Any) -> None:
    if not isinstance(value, dict) or set(value) != set(EXPECTED_FIELDS):
        raise ValueError("expected must be an exact v1 expected-result object")
    if value["status"] not in ("scored", "insufficient_data"):
        raise ValueError("expected.status is invalid")
    require_integer(value["token_count"], TOKEN_LIMIT, "token_count")
    for name in (
        "candidate_position_count", "repeated_context_count", "scored_position_count",
    ):
        require_integer(value[name], MAX_POSITIONS, name)
    for name in ("blocks", "score_words"):
        digest = value[name]
        if not isinstance(digest, dict) or set(digest) != {"count", "byte_length", "sha256"}:
            raise ValueError(f"expected.{name} is not a digest")
        require_integer(digest["count"], MAX_POSITIONS, f"{name}.count")
        require_integer(digest["byte_length"], 4 * MAX_POSITIONS, f"{name}.byte_length")
        if not isinstance(digest["sha256"], str) or not re.fullmatch(
            r"[0-9a-f]{64}", digest["sha256"]
        ):
            raise ValueError(f"expected.{name}.sha256 is invalid")
    if value["status"] == "scored":
        if value["scored_position_count"] == 0:
            raise ValueError("expected scored result requires a scored position")
        for name, pattern in DECIMAL_PATTERNS.items():
            if not isinstance(value[name], str) or not re.fullmatch(pattern, value[name]):
                raise ValueError(f"expected.{name} is not a v1 decimal")
    elif value["scored_position_count"] != 0 or any(
        value[name] is not None for name in DECIMAL_PATTERNS
    ):
        raise ValueError(
            "expected insufficient_data result requires zero scored positions and null decimals"
        )


def score_trace(trace: dict[str, Any], source_bytes: bytes) -> dict[str, Any]:
    if not isinstance(trace, dict):
        raise ValueError("trace must be a JSON object")
    allowed = {
        "schema", "trace_id", "profile", "sequence_role", "tokenizer",
        "token_ids", "expected",
    }
    if set(trace) - allowed:
        raise ValueError(f"unknown trace fields: {sorted(set(trace) - allowed)}")
    if trace.get("schema") != TRACE_SCHEMA:
        raise ValueError(f"trace schema must be {TRACE_SCHEMA}")
    if trace.get("profile") != {"id": PROFILE_ID, "file_sha256": PROFILE_SHA256}:
        raise ValueError("trace profile reference is not the pinned public profile")
    trace_id = trace.get("trace_id")
    if not isinstance(trace_id, str) or not re.fullmatch(r"[a-z0-9-]{1,128}", trace_id):
        raise ValueError("trace_id must contain 1 to 128 lowercase ASCII letters, digits or hyphens")
    if trace.get("sequence_role") != "generated_output_only":
        raise ValueError("sequence_role must be generated_output_only")
    tokenizer = trace.get("tokenizer")
    if not isinstance(tokenizer, dict) or set(tokenizer) != {"model_id", "revision"}:
        raise ValueError("tokenizer metadata is incomplete or has unknown fields")
    if not all(
        isinstance(value, str)
        and 1 <= len(value) <= 256
        and not any(0xD800 <= ord(character) <= 0xDFFF for character in value)
        for value in tokenizer.values()
    ):
        raise ValueError("tokenizer model_id and revision must contain 1 to 256 characters")
    tokens = trace.get("token_ids")
    if not isinstance(tokens, list) or len(tokens) > TOKEN_LIMIT:
        raise ValueError(f"token_ids must be an array of at most {TOKEN_LIMIT} items")
    if any(type(token) is not int or not 0 <= token <= TOKEN_ID_MAX for token in tokens):
        raise ValueError(f"token IDs must be integers from 0 to {TOKEN_ID_MAX}")
    if "expected" in trace:
        validate_expected(trace["expected"])

    repeated, block_ids, score_words = replay(tokens, KEY, WINDOW, BLOCKS, COLUMN)
    scored = len(score_words)
    total = compensated_sum(position_score(word) for word in score_words)
    report: dict[str, Any] = {
        "schema": SCORE_SCHEMA,
        "trace_id": trace_id,
        "profile": {"id": PROFILE_ID, "file_sha256": PROFILE_SHA256},
        "trace_sha256": hashlib.sha256(source_bytes).hexdigest(),
        "status": "scored" if scored else "insufficient_data",
        "token_count": len(tokens),
        "candidate_position_count": max(0, len(tokens) - WINDOW),
        "repeated_context_count": repeated,
        "scored_position_count": scored,
        "blocks": word_digest(block_ids),
        "score_words": word_digest(score_words),
        "score_sum": f"{total:.6f}" if scored else None,
        "mean_score": f"{total / scored:.6f}" if scored else None,
        "tail_probability": six_digits(ln_gamma_tail(scored, total)) if scored else None,
        "warnings": WARNINGS,
    }
    if "expected" in trace and trace["expected"] != {
        name: report[name] for name in EXPECTED_FIELDS
    }:
        raise ExpectedMismatch("trace expected result does not match the computed score")
    return report


def load_and_score(path: Path) -> dict[str, Any]:
    metadata = path.lstat()
    if stat.S_ISLNK(metadata.st_mode):
        raise ValueError(f"symlink inputs are refused: {path}")
    flags = (
        os.O_RDONLY
        | getattr(os, "O_BINARY", 0)
        | getattr(os, "O_NOFOLLOW", 0)
        | getattr(os, "O_NONBLOCK", 0)
    )
    with open(os.open(path, flags), "rb") as handle:
        if not stat.S_ISREG(os.fstat(handle.fileno()).st_mode):
            raise ValueError(f"trace input must be a regular file: {path}")
        source = handle.read(TRACE_LIMIT + 1)
    if len(source) > TRACE_LIMIT:
        raise ValueError(f"trace exceeds the {TRACE_LIMIT}-byte limit")
    return score_trace(parse_strict_json_bytes(source), source)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("trace", type=Path)
    args = parser.parse_args()
    try:
        document = load_and_score(args.trace)
    except ExpectedMismatch as error:
        print(f"declawd textgrain reference: {error}", file=sys.stderr)
        return 3
    except (OSError, ValueError, RecursionError) as error:
        print(f"declawd textgrain reference: {error}", file=sys.stderr)
        return 2
    sys.stdout.buffer.write((json.dumps(document, indent=2) + "\n").encode("utf-8"))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
