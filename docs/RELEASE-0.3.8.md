# Declawd 0.3.8

Version 0.3.8 updates C2PA to 0.92.10 and moves the optional Python runner to a transformers release without CVE-2026-145808. The CLI commands, report formats and recorded experiment bytes retain their existing contracts. Earlier releases retain their original bytes.

## Older releases

Every release before 0.3.4 uses a C2PA version named in Adobe's November bulletin for that SDK, so update from any of them. The affected code has not been shown to be reachable through Declawd, and the [security policy](../SECURITY.md#c2pa-bulletins) lists the ranges.

## Crates

| Crate | 0.3.7 | 0.3.8 | Use |
| --- | --- | --- | --- |
| c2pa | 0.92.5 | 0.92.10 | Reading and removing embedded stores |
| clap | 4.6.7 | 4.6.10 | Command line |
| crc32fast | 1.5.5 | 1.5.6 | PNG chunk checksums |
| jsonschema | 0.60.2 | 0.61.2 | Tests only |

None of these four updates fixes a published advisory. The two SDK calls the CLI makes, and the PNG and JPEG handlers behind them, are byte-identical in C2PA 0.92.5 and 0.92.10.

## OpenSSL

The four platform binaries are built with OpenSSL 3.5.10 from the same pinned source as 0.3.7. It is the newest 3.5 release on 24 December 2026. OpenSSL's 22 December advisory names two Low severity issues in it, and the fixed 3.5.11 release is scheduled for 26 January 2027. One concerns DTLS and the other certificate chain validation, and the CLI does neither.

## Runner

The frozen Python runner for the SynthID lab moves from transformers 5.15.0 to 5.25.1. CVE-2026-145808 covers every release before 5.25.0 and concerns the `transformers serve` command, which the runner does not start. The lock grows from 40 packages to 42, because the new release requires the kernels package and huggingface-hub 2. Thirty-four packages keep their versions and hashes. The runner passes `use_kernels=False`, so transformers does not replace model layers with code from the Hugging Face Hub. The committed GPT-2 trace is unchanged, and the CLI binaries do not include this runner.

## Checks

CI runs the Rust tests on Linux, macOS and Windows, compiles the Intel Mac target, verifies the crate package and inventories, and checks the full Rust and Python dependency locks. It also regenerates the GPT-2 trace with the new runner lock and compares it with the committed one. The c2patool comparison retains two signed fixtures and nine public or derived cases. The release workflow repeats validation and supplies checksums and GitHub provenance for all eight payloads.
