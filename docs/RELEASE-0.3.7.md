# Declawd 0.3.7

Version 0.3.7 updates the crates named in five advisories published since 0.3.6 and links the OpenSSL 3.5.10 release. The CLI commands, report formats and recorded experiment bytes retain their existing contracts. Earlier releases retain their original bytes.

## Crates

| Crate | 0.3.6 | 0.3.7 | Advisories |
| --- | --- | --- | --- |
| serde_json | 1.0.154 | 1.0.157 | RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659 |
| url | 2.5.8 | 2.5.9 | RUSTSEC-2026-0592 |
| curve25519-dalek | 5.0.0 | 5.1.0 | RUSTSEC-2026-0620 |
| curve25519-dalek | 4.1.3 | removed | RUSTSEC-2026-0620 |

The 4.x series of curve25519-dalek has no fixed release. C2PA 0.92.5 requires ed25519-dalek 3.0.0, which removes it from the lock. That SDK update also selects ZIP 9.9.0. The two SDK calls the CLI makes, and the PNG and JPEG handlers behind them, are byte-identical to 0.92.1.

No advisory exception is applied. The affected APIs have not been shown to be reachable through Declawd, and the [security policy](../SECURITY.md#december-crates) records the review. The lock also replaces four yanked serde and pin-project-lite releases.

## OpenSSL

The four platform binaries statically link OpenSSL 3.5.10, built from the commit of the official `openssl-3.5.10` tag. Release 0.3.6 linked a maintenance commit from 14 November. Three later OpenSSL advisories name eight Low severity issues in the 3.5 series, all fixed in 3.5.10.

Source installs need an OpenSSL 3.5 release from 3.5.10 onwards. The 0.3.6 build guard expected a release marker in the version number, which OpenSSL 3 headers leave at zero, so it refused the 3.5.10 release. The guard now reads the pre-release tag from `opensslv.h` and refuses development builds. The [development guide](DEVELOPMENT.md#openssl-setup) has the setup commands and the pinned source builder.

## Notices

The OSV check keeps two informational notices, for proc-macro-error and chrono, which the SDK still requires. Each names an unmaintained crate with no fixed release. The expired block-buffer classification is removed, since OSV's record no longer matches the locked version.

## Runner

The frozen Python runner lock for the SynthID lab moves filelock from 4.2.4 to 4.3.3. Thirty advisories name 4.2.4 and the 4.3 series fixes them all. The other 39 packages keep their versions and hashes, and the CLI binaries do not include this runner.

## Checks

CI runs the Rust tests on Linux, macOS and Windows, compiles the Intel Mac target, verifies the crate package and inventories, and checks the full Rust and Python dependency locks. The c2patool comparison retains two signed fixtures and nine public or derived cases. The release workflow repeats validation and supplies checksums and GitHub provenance for all eight payloads.
