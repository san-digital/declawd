#!/usr/bin/env python3
"""Compare the textGrain lab with OpenAI's pinned reference file. Needs the PyPI package blake3."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import random
import sys
from types import ModuleType


ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(Path(__file__).resolve().parent))

import textgrain_reference as exact


UPSTREAM_SHA256 = "2db992830b124bd470770a0eefdd3069a2947c4560438b05025395cb6470ef29"
GENERATED_LENGTH = 240
# The seed and the upstream beta of each generated trace. A beta of 0 leaves the toy law as it is.
GENERATED = {
    "trace-marked-v1.json": (20261224, 0.36),
    "trace-unmarked-v1.json": (20261225, 0.0),
}
TRACES = (*GENERATED, "trace-repeated-v1.json", "trace-short-v1.json")


def load_upstream(path: Path) -> ModuleType:
    """Run the bytes that were hashed. Reading the file again to import it could give different ones."""
    source = path.read_bytes()
    found = hashlib.sha256(source).hexdigest()
    if found != UPSTREAM_SHA256:
        raise SystemExit(f"refused {path}: SHA-256 is {found}, expected {UPSTREAM_SHA256}")
    if exact.KEY.hex().encode() not in source:
        raise SystemExit("the profile key is not in the upstream file")
    module = ModuleType("textgrain")
    # The dataclass decorator looks up the module by name while the file runs.
    sys.modules[module.__name__] = module
    exec(compile(source, str(path), "exec"), module.__dict__)
    return module


def draw_tokens(upstream: ModuleType, layout: object, seed: int, beta: float) -> list[int]:
    """Draw from the 24-token toy law of upstream's demo() with upstream's own sampler."""
    law = {token: 1 / (token + 5) for token in range(24)}
    history = upstream.History(layout)
    generator = random.Random(seed)
    tokens = []
    for _ in range(GENERATED_LENGTH):
        step = upstream.embed(law, history, exact.KEY, beta)
        token = upstream._draw(step.probabilities, generator)
        history.accept(token)
        tokens.append(token)
    return tokens


def upstream_score(upstream: ModuleType, layout: object, tokens: list[int]) -> dict[str, object]:
    history = upstream.History(layout)
    block_ids = []
    score_words = []
    for token in tokens:
        context = history.eligible_context()
        if context is not None:
            partition_stream, scores_stream = upstream._keyed_streams(exact.KEY, context)
            block = upstream._block_id(partition_stream, token, layout.blocks)
            uniform = upstream._uniform(scores_stream, layout, block, exact.COLUMN)
            block_ids.append(block)
            score_words.append(int(uniform * 2**32))
        history.accept(token)
    # detect() asks for a threshold and answers with a verdict. The lab has neither, so the verdict is dropped.
    detection = upstream.detect(tokens, exact.KEY, layout, alpha=0.5)
    tail = None
    if detection.p_value is not None:
        mantissa, exponent = f"{detection.p_value:.5e}".split("e")
        tail = f"{mantissa}e{int(exponent)}"
    return {
        "scored_position_count": detection.scored,
        "blocks": exact.word_digest(block_ids),
        "score_words": exact.word_digest(score_words),
        "score_sum": f"{detection.score_sum:.6f}" if detection.scored else None,
        "tail_probability": tail,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("upstream", type=Path, help="textgrain.py from openai/textgrain")
    args = parser.parse_args()
    sources = {name: (ROOT / "fixtures/textgrain" / name).read_bytes() for name in TRACES}
    upstream = load_upstream(args.upstream)
    layout = upstream.Layout(window=exact.WINDOW, blocks=exact.BLOCKS)
    if layout != upstream.DEFAULT_LAYOUT:
        raise SystemExit("the profile window and blocks differ from the upstream defaults")
    layout_context = f"textgrain/layout-key/v1/window={layout.window}/blocks={layout.blocks}"
    if exact.blake3_derive_key(layout_context, exact.KEY) != upstream.derived_layout_key(
        exact.KEY, layout
    ):
        raise SystemExit("the derive-key mode differs from upstream")

    for name, source in sources.items():
        trace = json.loads(source)
        report = exact.score_trace(trace, source)
        tokens = trace["token_ids"]
        if name in GENERATED and tokens != draw_tokens(upstream, layout, *GENERATED[name]):
            raise SystemExit(f"{name}: upstream draws a different token sequence")
        for field, value in upstream_score(upstream, layout, tokens).items():
            if report[field] != value:
                raise SystemExit(f"{name}: {field} is {report[field]}, upstream gives {value}")
    print(f"verified {len(TRACES)} traces, {len(GENERATED)} of them redrawn, with openai/textgrain")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
