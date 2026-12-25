# Security policy

Please report security vulnerabilities privately through GitHub's security advisory feature for `san-digital/declawd`. Use that private route for vulnerabilities that could expose a user's content or filesystem.

The CLI makes no network requests and follows no remote C2PA references. It limits input sizes, refuses existing outputs and verifies successful writes before an atomic rename. Keep the CLI updated when handling untrusted files. The [file contract](docs/CLI.md#file-contract) records the limits and output behaviour.

The final input file entry is opened with operating-system no-follow semantics, then checked on the same handle before reading. Symbolic links and Windows reparse points are refused. Parent-directory links remain subject to ordinary operating-system path resolution.

SynthID traces use the same no-follow input boundary, are limited to 8 MiB and 100,000 non-negative i32 token IDs, and reject unknown JSON fields. The lab accepts token traces and uses no production keys or detector threshold. textGrain traces have the same boundary and limits, and accept any u32 token ID.

## ZIP fix

The 0.3.3 release uses c2pa 0.91.8, ZIP 9.2.2 and typed-path 0.13.0, with Rust 1.96 as its minimum. [GHSA-m665-v7pm-7grj](https://github.com/advisories/GHSA-m665-v7pm-7grj) concerns disagreement between ZIP central-directory inspection and streaming extraction. Its first patched release was ZIP 9.0.5, selected by the preceding 29 October SDK update. That update also removed exceptions for three earlier ZIP advisories.

`scripts/check-security-advisories.sh` rejects every ZIP version below 9.0.5, prerelease versions and a missing ZIP dependency before invoking the audit. It checks all ZIP entries, including additional versions. This check covers the GitHub advisory while it is absent from the RustSec database. The dependency version is patched even though the CLI's PNG/JPEG operations use neither ZIP reader and provide no archive approval or extraction service.

Current source selects c2pa 0.92.10, ZIP 9.9.0 and c2pa_raw_crypto 0.3.0. Version 0.92.10 is a non-yanked crates.io release with a stable semantic version, while its GitHub release is labelled pre-release. Its `jumbf_io` module and PNG and JPEG handlers are byte-identical to 0.92.1, which tightened incomplete APP11 handling. The PNG/JPEG preservation tests are retained. The SDK pin, software inventories and dependency notices use the locked versions. The ZIP guard retains 9.0.5 as its patched minimum.

The OpenSSL backend also removes `crypto-bigint` from the current lock. The preceding SDK update had selected 0.7.10, above the patched minimum 0.7.6 for [RUSTSEC-2026-0387](https://rustsec.org/advisories/RUSTSEC-2026-0387.html), and removed its exception.

## Rustix update

Reviewed on 13 November 2026. The lock selects `rustix 1.1.6`, which fixes [RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486.html). Earlier 1.x releases can mark unwritten extended-attribute buffer bytes as initialised when the caller supplies a zero-length buffer. The affected API has not been shown to be reachable through Declawd. The package is updated without an advisory exception, and the dependency notices are regenerated from the lock.

## December crates

Reviewed on 9 December 2026. Five advisories published between 20 November and 6 December name three crates in the 0.3.6 lock. Version 0.3.7 updates each one, with no advisory exception.

`serde_json 1.0.157` fixes [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649.html), [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650.html) and [RUSTSEC-2026-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659.html). They concern `RawValue` deserialised from a map, a bypass of the nesting limit and the error message for a boolean map key. `url 2.5.9` fixes [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592.html), a stack overflow in `Url::origin()` on nested `blob:` URLs. `curve25519-dalek 5.1.0` fixes [RUSTSEC-2026-0620](https://rustsec.org/advisories/RUSTSEC-2026-0620.html), an arithmetic bug in the AVX-512 backend. The 4.x series has no fixed release. c2pa 0.92.5 requires ed25519-dalek 3.0.0, which removes `curve25519-dalek 4.1.3` from the lock.

The affected APIs have not been shown to be reachable through Declawd. The 0.3.6 binaries were built with stable Rust 1.96.0 and no AVX-512 target features, which is outside the conditions the advisory lists for that backend.

The update also replaces four yanked releases: `serde`, `serde_core` and `serde_derive` 1.0.229, and `pin-project-lite 0.2.17`.

## C2PA bulletins

Reviewed on 24 December 2026. Adobe's [APSB26-184](https://www.adobe.com/trust/security/products/content-credentials-sdk/apsb26-184.html) of 10 November names 13 CVEs in c2pa 0.91.10 and earlier, fixed in 0.91.11. Every Declawd release before 0.3.4 uses a version in that range, so update from any of them. Releases from 0.3.4 onwards use c2pa 0.92.1 or later.

[APSB26-163](https://www.adobe.com/trust/security/products/content-credentials-sdk/apsb26-163.html) of 13 October names 32 CVEs, fixed in 0.91.1. Adobe lists 0.90.15 and earlier as affected, which covers Declawd 0.1.0 to 0.2.2. NVD counts every version below 0.91.1, which also covers 0.3.0 and 0.3.1.

[APSB26-147](https://helpx.adobe.com/security/products/content-authenticity-sdk/apsb26-147.html) of 22 September names seven CVEs, fixed in 0.90.17. Adobe lists 0.89.2 and earlier as affected, which covers no Declawd release. NVD counts every version below 0.90.17 for two of them, CVE-2026-76194 and CVE-2026-89277, which covers 0.1.0 to 0.2.2.

The CVE descriptions name no function or file format, and the affected code has not been shown to be reachable through Declawd. OSV and the GitHub Advisory Database list none of these bulletins against the c2pa crate, so the lock checks do not report them.

All three bulletins also name Adobe's `c2patool`. CI, the release workflow and contributors use it as a comparison tool, on the committed fixtures and on files Declawd writes from them. They now use version 0.29.1, which is above the `c2patool` ranges in all three (the highest ends at 0.28.5). Releases 0.1.0 to 0.4.0 were checked with 0.27.12, which is in Adobe's October and November ranges and in NVD's range for the two September CVEs above. The TrustMark replay in `experiments/trustmark-v1` still needs 0.27.12 to sign and read the images it generates. Avoid that version for other files.

## RSA removal

`c2pa 0.92.10` selects its OpenSSL API backend, with Rust OpenSSL configured to use OpenSSL 3.5 LTS. It contains no `rsa` crate. [RUSTSEC-2023-0071](https://rustsec.org/advisories/RUSTSEC-2023-0071.html) identifies RSA 0.10.0 as patched, but the Rust-crypto backend that c2pa 0.92.10 offers still requires 0.9.10. Selecting the OpenSSL backend removes that dependency without changing the CLI's PNG/JPEG inspection and removal operations.

Version 0.3.5 removed the Rust RSA dependency using AWS-LC. Version 0.3.6 selects OpenSSL LTS and retains that removal. A build check accepts OpenSSL 3.5 releases from 3.5.10 onwards. It rejects development builds, older versions, other series and AWS-LC. OpenSSL 3 gives a release and its development builds the same version number, so the check reads the pre-release tag from `opensslv.h`. The RustSec audit and GitHub dependency review have no RSA exclusions. The OSV reviewer blocks the advisory and every alias. The dependency guard rejects any reintroduced RSA version below 0.10.0, including prereleases, before invoking the audit.

Published release 0.3.4 retains its original Rust-crypto dependency and historical exception. A source merge does not change that crate or its binary archives. Its immutable release notes and dependency inventory remain the record for that version.

## Native backend

Releases 0.3.7, 0.3.8 and 0.4.0 are built with the static libraries of the OpenSSL 3.5.10 release, pinned to the commit of the official `openssl-3.5.10` tag, `938b2b47eb2a7c2d12fd0f23aa14b560249883ca`. The source archive hash, advisory links and support date are recorded in [native/openssl-lts.json](native/openssl-lts.json). Each platform archive includes an `openssl-build.json` receipt with the target and static library hashes, plus OpenSSL's Apache-2.0 licence.

OpenSSL 3.5 is [supported until 8 April 2030](https://openssl-library.org/source/). Release 0.3.6 was built with maintenance commit `84dda7853c130429210b37bee9e5b62366ca8bce`, which included the five fixes in the [10 November advisory](https://openssl-library.org/news/secadv/20261110.txt). The advisories of [17 November](https://openssl-library.org/news/secadv/20261117.txt), [24 November](https://openssl-library.org/news/secadv/20261124.txt) and [1 December](https://openssl-library.org/news/secadv/20261201.txt) name eight further Low severity issues in the 3.5 series, all fixed in 3.5.10. They concern TLS, QUIC, DANE, PEM, CRL and AES-SIV handling. The CLI makes no network requests, and those paths have not been shown to be reachable through Declawd.

Reviewed on 24 December 2026. OpenSSL 3.5.10 is the newest 3.5 release. The [22 December advisory](https://openssl-library.org/news/secadv/20261222.txt) names two Low severity issues that affect it, with the fixed 3.5.11 release scheduled for 26 January 2027. CVE-2026-95690 concerns memory use while a DTLS endpoint reassembles handshake messages, and CVE-2026-120664 concerns the cost of RFC 3779 path validation when an application's verify callback accepts errors. The CLI opens no DTLS connection and verifies no certificate chain. Its two C2PA calls read or remove an embedded store. The third issue in that advisory affects only the 4.0 and 4.1 series.

C2PA enables the vendored feature, leaving the openssl-src 300.6.1+3.6.3 Rust build helper in Cargo.lock. Source builds must set `OPENSSL_NO_VENDOR=1` to bypass it and select a patched OpenSSL installation. The release builder also sets `OPENSSL_STATIC=1`. The unused native 3.6 source is neither compiled nor linked. The inventory lists the selected native C source separately from that Rust helper. Cargo users are responsible for the provenance and updates of their selected LTS installation.

## OSV check

CI and releases run OSV-Scanner 2.7.0 against the full Cargo.lock. Its installer verifies the published binary's SHA-256. The inventory must match every locked package, including repeated names at different versions.

Scanner errors, malformed results, missing packages and unreviewed vulnerability records stop the check. An empty scanner configuration and disabled call analysis prevent exclusions or inferred reachability from hiding a dependency finding. CI retains raw results and the review summary. OSV receives locked package names and versions.

Pull requests also run GitHub dependency review, rejecting introduced high or critical advisories without an RSA allowance. The RustSec and OSV checks block unreviewed vulnerabilities at every severity.

OSV's [GHSA-qwgh-2vcv-g2f7 record](https://osv.dev/vulnerability/GHSA-qwgh-2vcv-g2f7) now carries the range in the [maintainer's advisory](https://github.com/RustCrypto/utils/security/advisories/GHSA-qwgh-2vcv-g2f7), `>=0.11.0,<0.12.1`, and no longer matches `block-buffer 0.10.4`. The reviewed classification for that version ended on 28 November 2026 and is removed from the check. A finding against either locked block-buffer version stops it.

`RUSTSEC-2024-0370` is retained as an informational notice that `proc-macro-error 1.0.4` is unmaintained. The SDK selects it through the `static-regular-grammar 2.0.2` procedural macro used by `iref-core 3.2.2`, both directly through `iref 3.2.2` and through `static-iref 3.0.0`. It executes during compilation. The selected SDK still requires this dependency path.

`RUSTSEC-2026-0543` is retained on the same terms for `chrono 0.4.45`, which c2pa 0.92.10 and rasn 0.28.14 require. The advisory names no vulnerability and no fixed release. Neither notice adds a vulnerability exception. A changed classification or another advisory against either package stops the check.

## Python audit

The active Python runner closure was updated on 29 October to certifi 2026.10.23, filelock 4.2.4 and setuptools 84.1.0, with verified wheel hashes. On 9 December it moved to filelock 4.3.3, because 30 advisories name 4.2.4 and the 4.3 series fixes them all. On 24 December it moved to transformers 5.25.1 and filelock 4.4.2. [CVE-2026-145808](https://github.com/advisories/GHSA-p9cj-vqc4-6qf6) covers every transformers release before 5.25.0 and concerns the `transformers serve` command, which the runner does not start. Two Low severity advisories of 10 December, [GHSA-wr33-425q-xc9r](https://github.com/tox-dev/filelock/security/advisories/GHSA-wr33-425q-xc9r) and [GHSA-57mj-2m8m-5rrq](https://github.com/tox-dev/filelock/security/advisories/GHSA-57mj-2m8m-5rrq), name filelock 4.3.3 and are fixed in 4.4.2. Both need another local account that can write to the folder holding the lock.

The new transformers release requires the kernels package and huggingface-hub 2. The closure gains kernels 0.19.3, tomlkit 0.15.3, httpx2 2.18.2, httpcore2 2.18.2 and truststore 0.10.5, and loses certifi, httpcore and httpx. huggingface-hub moves to 2.5.0 and tokenizers to 0.23.3. Two advisories published on 24 December, [GHSA-wwwj-544w-g5v6](https://github.com/pydantic/httpx2/security/advisories/GHSA-wwwj-544w-g5v6) and [GHSA-h5wf-h55x-73m2](https://github.com/pydantic/httpx2/security/advisories/GHSA-h5wf-h55x-73m2), name httpx2 2.18.1 and earlier. The new transformers release uses the kernels package by default, which can replace model layers with code from the Hugging Face Hub. The runner passes `use_kernels=False` to turn that off.

httpx2 requires AnyIO. [GHSA-g36m-r6gw-cj73](https://github.com/agronholm/anyio/security/advisories/GHSA-g36m-r6gw-cj73), a High severity advisory of 19 November, names every AnyIO release from 4.5.0 to 4.16.0, including the locked 4.14.2, and has no fixed release. It concerns a command passed to `run_process` or `open_process` as a single path object, which AnyIO hands to the shell. The Hub client's HTTP library imports AnyIO when the runner downloads a model, but nothing on that path calls either function. Outside AnyIO itself, the locked packages mention them only in the Hub client's MCP command line tool, which the runner does not start.

The other direct model libraries, the profile, the source oracle and the trace fixtures are unchanged. Earlier release tags preserve their original dependency locks. The Python audit checks every package in the current 42-package closure against OSV and permits no vulnerability exclusions. On 24 December OSV listed neither the two filelock advisories of 10 December nor the httpx2 and AnyIO ones, so that review also read the advisories each project publishes on GitHub.
