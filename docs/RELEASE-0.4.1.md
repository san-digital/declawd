# Declawd 0.4.1

Version 0.4.1 fixes a crash when the reader of a report closes the pipe early, makes the SynthID lab refuse traces that its schema refuses, and completes the licence notices. The character list, the report schema and the recorded experiment bytes keep their existing contracts, and every dependency keeps its version.

## Pipes

`inspect`, `clean` and both labs crashed with exit code 101 when the reader closed the pipe before the end of a report, as `declawd inspect notes.txt | head -1` can. They now keep their normal exit code. The same holds for the socket that Node and Bun use to read a program's output.

A report that cannot be written for another reason, such as a full disk, now gives a message and exit code 2. By the time `clean` reports, its output file is already in place, and it stays there.

A JSON or SARIF report now goes out in one write, so reports that several runs add to one file stay whole.

## SynthID traces

`declawd lab synthid score` now refuses an array in place of an object in a trace, and `{"scored": null}` in place of a status, with exit code 2. Earlier releases scored such traces, although the schema and the Python reference refuse them. Where a trace needs an object, the error now says `expected a JSON object`. The Python reference now refuses `-0`, and its report lists the keys of `profile` in a fixed order, as the CLI does.

## Archives

The macOS and Linux archives no longer hold an entry for the folder itself. GNU tar gave the mode of that entry to the folder you unpacked into. If you unpacked as root, tar also gave that folder and the files to the build account (user 1001 in the 0.4.0 Linux archive, 501 in the macOS ones), so check who owns them. The files in the archive now belong to root and keep their names and modes. The Windows zip keeps its layout.

## Licences

`THIRD_PARTY_LICENSES.txt` now also reproduces the licence, copyright, notice, author and acknowledgement files at the top of each Rust package and in its `src` folder. It covers the Rust standard library too, because every binary contains parts of it. The file grows from 418 KB to 748 KB. Earlier archives keep the shorter one.

## Checks

CI runs the Rust tests on Linux, macOS and Windows, compiles the Intel Mac target, verifies the crate package and inventories, and checks the full Rust and Python dependency locks. CI and the release workflow now compare the C2PA fixtures with c2patool 0.29.1, where 0.4.0 used 0.27.12. The release workflow repeats validation and supplies checksums and GitHub provenance for all eight payloads.
