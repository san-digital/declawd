# Declawd 0.4.0

Version 0.4.0 adds a second version of the hidden-character list and a textGrain lab. The report schema, exit codes and recorded experiment bytes keep their existing contracts, and version 1 of the list stays as published. The one new direct dependency is `blake3`.

## Characters

`inspect` and `clean` now read [version 2 of the list](../spec/unicode-registry-v2.json). It holds everything in version 1 and adds two things:

- U+034F COMBINING GRAPHEME JOINER, in a new class `grapheme-joiner`. Hebrew text, Slovak sorting and some German library records use it, so read a finding in its context.
- The sequence U+200B U+034F U+2060 U+200B, in a new class `windows-ai-text`. Microsoft [documents it](https://learn.microsoft.com/en-us/windows/ai/apis/text-watermarking) as the mark that seven Windows AI text methods add to generated text. `--remove-class windows-ai-text` removes complete copies and leaves the same characters alone elsewhere. A duty to mark generated text may apply, so check that before removing it. The report repeats this warning whenever a complete copy is in the input, whatever you select.

Some results change for the same input:

- A file whose only listed character is U+034F now has a finding, and `inspect` exits with 1 instead of 0. A pre-commit hook or CI job that stops on findings will stop on it.
- Each copy of the sequence gives one finding for the whole sequence, with a `name` and no `code_point`, and four for its characters.
- The new findings count towards the limit of 10,000, so `inspect` can refuse a file that 0.3.8 accepted. Examples are a file with more than 2,000 copies of the sequence, where 0.3.8 reported up to 3,333, and one with more than 10,000 of U+034F, where 0.3.8 reported nothing. A refusal exits with 2, with or without `--exit-zero`.
- `--remove U+034F` and `--replace U+034F=...` change the same characters as before, and their findings now carry the class `grapheme-joiner` and a name.
- An error message shows control characters and listed characters from a file name or a trace as escapes, such as `\u{1b}`. 0.3.8 printed them to the terminal as they were.

The older selectors accept the same files and give the same output text as before. For users of the Rust library, `UnicodeRegistry` has a new required field, `sequences`.

## textGrain

`declawd lab textgrain score` reproduces the detection arithmetic of [OpenAI's published reference](https://github.com/openai/textgrain) from a file of token IDs. It uses the public key from that reference's own tests and agrees with every block, score word and tail probability those tests publish. It cannot check text from ChatGPT, and it gives no threshold or verdict. The [textGrain guide](TEXTGRAIN.md) explains the numbers and their limits.

## Checks

CI runs the Rust tests on Linux, macOS and Windows, compiles the Intel Mac target, verifies the crate package and inventories, and checks the full Rust and Python dependency locks. A new job runs OpenAI's pinned file and compares it with the lab's committed results. The release workflow repeats validation and supplies checksums and GitHub provenance for all eight payloads.
