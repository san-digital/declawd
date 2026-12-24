# textGrain lab

[textGrain](https://openai.com/index/eu-text-provenance/) is OpenAI's watermark for text. It adds no characters. It tilts the model's choice between likely tokens, so that the choices follow a pattern which only the holder of the key can recompute. This lab reproduces the scoring half of [OpenAI's Python reference](https://github.com/openai/textgrain) with the key that file uses in its own tests. It takes token IDs and returns a sum, a mean, a tail probability and digests of the values behind them.

The key OpenAI uses for ChatGPT is secret, so the lab cannot check text from there. Nothing in the reference says that its default settings match OpenAI's products either.

## Fixed traces

Run these commands from the repository root:

```sh
cargo run --locked -- lab textgrain score fixtures/textgrain/trace-marked-v1.json --json
python3 reference/textgrain_reference.py fixtures/textgrain/trace-marked-v1.json
```

The Rust and standard-library Python reports are byte-identical. A trace holds token IDs, the name of their tokeniser and an optional expected result. Input is limited to 8 MiB and 100,000 token IDs, with unknown JSON fields refused.

| Trace | Tokens | Scored positions | Score sum | Mean score | Tail probability |
|---|---|---|---|---|---|
| [Marked](../fixtures/textgrain/trace-marked-v1.json) | 240 | 231 | 583.445681 | 2.525739 | 1.31814e-62 |
| [Unmarked](../fixtures/textgrain/trace-unmarked-v1.json) | 240 | 235 | 267.155070 | 1.136830 | 2.11589e-2 |
| [Repeated](../fixtures/textgrain/trace-repeated-v1.json) | 12 | 7 | 5.570498 | 0.795785 | 6.74926e-1 |
| [Short](../fixtures/textgrain/trace-short-v1.json) | 3 | 0 | null | null | null |

The first two are drawn from the toy vocabulary of 24 tokens in OpenAI's demo, one through OpenAI's sampler with the public key and one without the mark. In the repeated trace one run of three tokens comes back twice. The short trace has nothing to score.

## One position

A position is scored when three output tokens stand before it. The key and those three tokens (the context) put every token ID into one of 32 blocks and give every block a number `u` between 0 and 1. The position scores `-ln(1 - u)` for the block its own token is in. OpenAI's sampler leans towards blocks with a high score, so marked text adds up to more.

A context that comes up again would give the same blocks and the same numbers, so only its first position counts.

## Reading results

Without the mark each score averages 1. The sum is then near the number of scored positions and the mean is near 1.

The tail probability is the chance that unmarked text would reach this sum or a higher one, with the same number of scored positions and a key picked at random. A small value can still be luck. The seed of the unmarked trace was fixed before its score was known, and its tail came out at about 2%. Among a thousand unmarked texts, about twenty would score as high.

The tail probability is an average over random keys, while a detector works with one key. Dao, Wu, Wu and Block measured the difference in [Are AI Watermarks Valid?](https://arxiv.org/abs/2611.41706v1), using their own rebuild of textGrain and a four-token context. At a 1% target their 1,000 keys flagged about 1% of unmarked text on average. On the worst of the 11 text collections in that test, though, 4.5% of the keys flagged more than 1.5% of it. This lab has the three-token context of OpenAI's file, so their figures warn about single keys in general and give no rate for this one.

## Out of reach

The lab cannot tell whether a passage came from ChatGPT, another model or a person. It has one public key, takes token IDs in place of prose, and gives no threshold or verdict. A mean near 1 with a large tail probability shows no sign of this key, but a mark may still be there. Text marked with any other key scores like unmarked text, and text marked with this one can do the same when the model had little choice (where one token has a 99% chance, the sampler has almost nothing to tilt).

## Contracts

| Contract | Contents |
|---|---|
| [Profile](../spec/textgrain-profile-v1.schema.json) | Public test key, window, block count and hash arithmetic |
| [Trace](../spec/textgrain-trace-v1.schema.json) | Token IDs, tokeniser name and optional expected result |
| [Score](../spec/textgrain-score-v1.schema.json) | Counts, digests and decimals without a decision |

The [normative specification](../spec/textgrain-v1.md) gives the byte layout, the summation and the rounding. Rust and Python both reproduce [OpenAI's own test rows](../fixtures/textgrain/published-values-v1.json). The Python reference has its own small BLAKE3, which matches [rows of the official test vectors](../fixtures/textgrain/blake3-vectors-v1.json).

## Upstream check

```sh
./scripts/check-textgrain-upstream.sh
```

This fetches the pinned commit of `openai/textgrain` and the pinned `blake3` package into a temporary folder, redraws the marked and unmarked traces from their recorded seeds, and compares OpenAI's `detect()` with all four committed results. CI runs it too. It needs network access and CPython 3.12 on Linux x86_64 or macOS arm64, the two platforms whose `blake3` wheels are pinned.

If you already have the file and the package, run the comparison alone with `python3 reference/verify_textgrain_upstream.py path/to/textgrain.py`. It refuses a file with any other SHA-256.

The test rows quoted from OpenAI are Apache-2.0 and are recorded in [NOTICE](../NOTICE).
