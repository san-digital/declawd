# Declawd textGrain teaching contracts v1

These contracts reproduce the detection arithmetic of one file for one public key. The file is `textgrain.py` from `openai/textgrain` at commit `3894f49d0814425427524a20c833d1fb599e9974`, with SHA-256 `2db992830b124bd470770a0eefdd3069a2947c4560438b05025395cb6470ef29`. OpenAI's production key, detector and decision rule are outside them.

## Trace boundary

`declawd.textgrain-trace/v1` accepts generated-output token IDs only. It rejects unknown fields, so there is no place for prose, logits, keys or thresholds. Files are limited to 8 MiB, sequences to 100,000 IDs and each ID to an integer from 0 to 4,294,967,295. Integers are written as unsigned literals, so `-0`, `5.0` and `1e2` are refused. The file is UTF-8 without a byte order mark, and an object key may appear once.

`profile.file_sha256` binds the trace to the exact bytes of `fixtures/textgrain/profile-v1.json`. The prompt stays out of the trace: `sequence_role` is always `generated_output_only`. The `tokenizer` object records where the IDs came from and has no effect on the score.

## Profile

The key is `454777585d65c26fa14d560b5123e4aa90edd303b96d4a8d4ad2457af3193383`, which the upstream self-tests call `fixture_key` and use as the stream key directly. The window is 3 tokens and the block count is 32, both upstream's defaults. The detection column is 0, the only one upstream's `detect()` reads.

Both streams are BLAKE3 in keyed mode with extendable output. The message is a domain ending in a zero byte, then the context: the window's token IDs in output order, each as a little-endian u32.

```text
partition  = BLAKE3(key, "tg/block/blake3/v1" 00 context)
scores     = BLAKE3(key, "tg/table/blake3/v1" 00 context)
block      = u32le(partition, 4 * token_id) & (blocks - 1)
score_word = u32le(scores, 4 * (blocks * column + block))
u          = (score_word + 0.5) / 2^32
score      = -ln(1 - u)
```

`u32le(stream, n)` reads the four bytes from byte `n` of the output as a little-endian u32.

## Scored positions

A candidate position has three output tokens before it, so there are `max(token_count - 3, 0)` candidates. A candidate is scored when its context has not occurred earlier in the output, and otherwise counts towards `repeated_context_count`. The token at the position plays no part in that choice.

The published file keeps the first occurrence of each context, and so does section 3.2 of the [October 2026 report](https://cdn.openai.com/pdf/e9508624-d767-41b6-a26d-e34ca798ada6/textgrain-entropy-calibrated-watermarking-for-language-model-text.pdf) it cites. OpenAI's [December 2026 paper](https://arxiv.org/abs/2612.12290v1) keeps the first occurrence of each pair of context and block in section 3.2, and of each context for the figures listed in its Appendix F.1. These contracts follow the file.

`blocks` and `score_words` each hold one u32 per scored position, in output order. The report gives their count, their byte length and the SHA-256 of the values packed as little-endian u32. An empty list hashes the zero-byte string, whose SHA-256 is `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`.

## Decimals

For `n` scored positions whose scores add up to `T`:

```text
score_sum        = T
mean_score       = T / n
tail_probability = exp(-T) * sum(T^j / j!, j = 0..n-1)
```

The arithmetic is IEEE 754 binary64. `T` is Neumaier's compensated sum of the scores in output order. It adds back what each addition rounds off, so the printed digits do not depend on the order of the additions.

The tail is worked out as a logarithm, which keeps it from underflowing to 0 or overflowing at 100,000 tokens:

```text
ln term(j) = -T + ln(T/1) + ln(T/2) + ... + ln(T/j), with the same compensated sum

T >= n:  ln tail = ln term(n-1) + ln(1 + (n-1)/T + (n-1)(n-2)/T^2 + ...)
T <  n:  ln tail = ln(1 - term(n) * (1 + T/(n+1) + T^2/((n+1)(n+2)) + ...))
```

The first series sums downwards from the term `j = n-1` and ends at `j = 0`. The second is the part of the Poisson series that starts at `j = n`. Either one stops early at the first term too small to change its sum.

`score_sum` and `mean_score` have exactly six decimal places. `tail_probability` has six significant digits and a decimal exponent without leading zeros, for example `4.95795e-1`. With `E = floor(ln tail / ln 10)` its digits are `exp(ln tail - E * ln 10)`. Digits that round to `10.00000` are written as `1.00000` with the exponent `E + 1`, so a tail that rounds to 1 is `1.00000e0`.

All three are rounded from binary64, unlike the exact fractions of the SynthID contracts. Six digits are given because the last bits depend on the machine's logarithm. If the last bit of every logarithm moved in the same direction, the sum would change by less than `1e-9` and the tail by less than one part in a billion, even at the input limits. Two machines can then print different digits only when a value sits that close to a rounding boundary.

When nothing is scored the status is `insufficient_data` and all three decimals are null. NaN and infinity are not emitted.

## Expected results

The optional trace `expected` object contains derived fields only. It leaves out trace identity and hashes to avoid a self-referential document. A valid object that differs from the computed result is a verification failure and exits 3. A null, malformed or schema-invalid object is an input error and exits 2.

The report warnings are fixed identifiers:

- `public-reference-key-only`
- `tail-probability-averages-over-random-keys`
- `no-detector-threshold-or-authorship-verdict`

The CLI summary and `docs/TEXTGRAIN.md` explain them.

## Published values

`declawd.textgrain-published-values/v1` is a frozen vector of OpenAI's own test rows, each with the name of its upstream test. It has nine rows from `test_partition_and_replay`, six from `test_keyed_score_encoding`, three from `test_gamma_tail`, and the `detect()` rows of `test_experimental_layout` (window 2, 64 blocks) and `test_large_sparse_partition` (2^32 blocks). Rust and Python reproduce every row, the tails to ten decimal places as upstream does for the longest one. Upstream derives layout keys in its tests but publishes no value for one, so the file has no such row.

`declawd.textgrain-blake3-vectors/v1` holds the `keyed_hash` and `derive_key` outputs of the 11 official BLAKE3 rows with at most 64 bytes of input. They were read from `BLAKE3-team/BLAKE3` at commit `3d2992d47ca48a023da9f20dd458d1dadc3ab895`, which is release 1.8.9. The Python reference carries its own BLAKE3 for messages of one 64-byte block, enough for windows of up to 11 tokens. Rust uses the official crate.

## Traces

The marked and unmarked traces are 240 tokens each from the toy law of upstream's `demo()`, where token `t` from 0 to 23 has weight `1 / (t + 5)`. Both sequences come from upstream's `embed()` with the profile key and are drawn with Python's `random.Random`. The marked one uses seed 20261224 and upstream's default `beta` of 0.36. The unmarked one uses seed 20261225 and a `beta` of 0, which returns the law unchanged. Both seeds were fixed before either score was known.

In the repeated trace one context comes back twice. The short trace has three tokens and nothing to score.

## Upstream oracle

`reference/verify_textgrain_upstream.py` takes the path of a `textgrain.py` and refuses it unless the SHA-256 matches. It redraws the marked and unmarked sequences, then compares upstream's blocks, score words, `detect()` sum and p-value with the results of all four traces. It also compares the derive-key mode with upstream's `derived_layout_key()`. It needs the PyPI package `blake3`, which `reference/textgrain-verifier-requirements.txt` pins by version and hash.
