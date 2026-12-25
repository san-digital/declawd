use std::fs;
use std::io;
use std::process::{Command as ProcessCommand, Output, Stdio};

use assert_cmd::Command;
use declawd::{MAX_FINDINGS, TEXT_LIMIT};
use predicates::prelude::*;
use serde_json::Value;
use tempfile::tempdir;

const MARK: &str = "\u{200b}\u{34f}\u{2060}\u{200b}";

#[test]
fn inspect_findings_exit_one_and_exit_zero_is_available() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    fs::write(&input, "a\u{200b}b").unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", input.to_str().unwrap(), "--json"])
        .assert()
        .code(1)
        .stdout(predicate::str::contains(
            "\"schema\": \"declawd.report/v1\"",
        ));
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", input.to_str().unwrap(), "--exit-zero"])
        .assert()
        .success();
}

fn run_into(stdout: impl Into<Stdio>, arguments: &[&str]) -> Output {
    ProcessCommand::new(assert_cmd::cargo::cargo_bin("declawd"))
        .args(arguments)
        .stdout(stdout)
        .output()
        .unwrap()
}

#[test]
fn a_reader_that_closes_the_pipe_changes_no_exit_code() {
    let directory = tempdir().unwrap();
    let path = |name: &str| directory.path().join(name).to_str().unwrap().to_owned();
    let [marked, dense, text, image] = ["a.txt", "b.txt", "c.txt", "d.jpg"].map(path);
    fs::write(&marked, "a\u{200b}b").unwrap();
    fs::write(&dense, "\u{200b}".repeat(MAX_FINDINGS)).unwrap();
    let synthid = "fixtures/synthid/trace-prepared-v1.json";
    let textgrain = "fixtures/textgrain/trace-marked-v1.json";
    let clean_text = ["clean", "text", &marked, "--remove", "U+200B", "--output"];
    for (code, arguments) in [
        (1, &["inspect", &marked][..]),
        (1, &["inspect", &marked, "--json"]),
        (1, &["inspect", &marked, "--sarif"]),
        (1, &["inspect", &dense]),
        (0, &["inspect", &dense, "--exit-zero"]),
        (0, &["inspect", "README.md"]),
        (0, &[&clean_text[..], &[&text]].concat()),
        (
            0,
            &[
                "clean",
                "c2pa",
                "fixtures/c2pa/signed.jpg",
                "--output",
                &image,
                "--json",
            ],
        ),
        (0, &["lab", "synthid", "score", synthid]),
        (0, &["lab", "synthid", "score", synthid, "--json"]),
        (0, &["lab", "textgrain", "score", textgrain]),
        (0, &["lab", "textgrain", "score", textgrain, "--json"]),
        (0, &["--help"]),
    ] {
        let (reader, writer) = io::pipe().unwrap();
        drop(reader);
        let output = run_into(writer, arguments);
        assert_eq!(output.status.code(), Some(code), "{arguments:?}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "",
            "{arguments:?}"
        );
    }
    assert_eq!(fs::read(&text).unwrap(), b"ab");
    assert_eq!(
        fs::read(&image).unwrap(),
        fs::read("fixtures/c2pa/source.jpg").unwrap()
    );
}

#[cfg(unix)]
#[test]
fn a_reader_that_closes_a_socket_changes_no_exit_code() {
    use std::io::Read;
    use std::os::{fd::OwnedFd, unix::net::UnixStream};
    use std::{thread, time::Duration};

    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    fs::write(&input, "\u{200b}".repeat(MAX_FINDINGS)).unwrap();
    let (mut reader, writer) = UnixStream::pair().unwrap();
    let child = ProcessCommand::new(assert_cmd::cargo::cargo_bin("declawd"))
        .args(["inspect", input.to_str().unwrap()])
        .stdout(OwnedFd::from(writer))
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The report is larger than the socket holds, so the program is waiting in a write when the reader closes. Linux then fails that write with ECONNRESET.
    reader.read_exact(&mut [0]).unwrap();
    thread::sleep(Duration::from_millis(100));
    drop(reader);
    let output = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert_eq!(output.status.code(), Some(1));
}

#[cfg(target_os = "linux")]
#[test]
fn several_runs_can_share_an_output() {
    use std::os::{fd::OwnedFd, unix::net::UnixDatagram};
    use std::thread;

    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    fs::write(&input, "\u{200b}".repeat(150)).unwrap();
    for format in [&[][..], &["--json"], &["--sarif"]] {
        // A datagram socket keeps each write apart. The empty message at the end stops the reader.
        let (reader, writer) = UnixDatagram::pair().unwrap();
        let end = writer.try_clone().unwrap();
        let writes = thread::spawn(move || {
            let mut message = vec![0; 1 << 18];
            let mut writes = Vec::new();
            loop {
                match reader.recv(&mut message).unwrap() {
                    0 => return writes,
                    length => writes.push(message[..length].to_vec()),
                }
            }
        });
        let arguments = [&["inspect", input.to_str().unwrap()], format].concat();
        let output = run_into(OwnedFd::from(writer), &arguments);
        end.send(&[]).unwrap();
        let writes = writes.join().unwrap();
        assert_eq!(output.status.code(), Some(1), "{format:?}");
        assert!(writes.concat().len() > 8192, "{format:?}");
        assert!(
            writes.iter().all(|write| write.ends_with(b"\n")),
            "{format:?}"
        );
        assert!(format.is_empty() || writes.len() == 1, "{format:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_report_that_cannot_be_written_exits_two() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    fs::write(&input, "a\u{200b}b").unwrap();
    for format in [&[][..], &["--json"], &["--sarif"]] {
        let full = fs::File::options().write(true).open("/dev/full").unwrap();
        let arguments = [&["inspect", input.to_str().unwrap()], format].concat();
        let output = run_into(full, &arguments);
        assert_eq!(output.status.code(), Some(2), "{format:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.starts_with("declawd: cannot write the report: No space left on device"),
            "{format:?}: {error}"
        );
    }
}

#[test]
fn human_reports_name_every_untested_channel() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    fs::write(&input, "plain text").unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", input.to_str().unwrap()])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Not tested: statistical token-choice watermarks",
        ))
        .stdout(predicate::str::contains(
            "Not tested: pixel-level or perceptual watermarks",
        ));
}

#[test]
fn selective_text_cleaning_emits_report_and_never_overwrites() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    let output = directory.path().join("output.txt");
    fs::write(&input, "a\u{202f}b\u{200b}c").unwrap();
    let result = Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--replace",
            "U+202F=U+0020",
            "--remove",
            "U+200B",
            "--json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(fs::read_to_string(&output).unwrap(), "a bc");
    let report: Value = serde_json::from_slice(&result).unwrap();
    assert_eq!(report["changed"], true);
    assert_eq!(report["verification"]["supported_carriers_remaining"], 0);

    Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--remove",
            "U+200B",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("refusing to overwrite"));
}

#[test]
fn bare_output_filename_is_written_in_the_current_directory() {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("input.txt"), "a\u{200b}b").unwrap();

    Command::cargo_bin("declawd")
        .unwrap()
        .current_dir(directory.path())
        .args([
            "clean",
            "text",
            "input.txt",
            "--output",
            "output.txt",
            "--remove",
            "U+200B",
        ])
        .assert()
        .success();

    assert_eq!(
        fs::read_to_string(directory.path().join("output.txt")).unwrap(),
        "ab"
    );
}

#[test]
fn bare_input_and_dot_relative_output_alias_is_refused() {
    let directory = tempdir().unwrap();
    fs::write(directory.path().join("input.txt"), "plain text").unwrap();

    Command::cargo_bin("declawd")
        .unwrap()
        .current_dir(directory.path())
        .args([
            "clean",
            "text",
            "input.txt",
            "--output",
            "./input.txt",
            "--remove",
            "U+200B",
        ])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains(
            "input and output resolve to the same path",
        ));

    assert_eq!(
        fs::read_to_string(directory.path().join("input.txt")).unwrap(),
        "plain text"
    );
}

#[test]
fn text_no_op_requires_allow_empty_to_create_output() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    let output = directory.path().join("output.txt");
    fs::write(&input, "plain text\r\n").unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--remove-class",
            "zero-width",
            "--json",
        ])
        .assert()
        .success();
    assert!(!output.exists());

    Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--remove-class",
            "zero-width",
            "--allow-empty",
        ])
        .assert()
        .success();
    assert_eq!(fs::read(output).unwrap(), b"plain text\r\n");
}

#[test]
fn invalid_utf8_utf16_and_selector_conflicts_exit_two() {
    let directory = tempdir().unwrap();
    let invalid = directory.path().join("invalid.txt");
    fs::write(&invalid, [0xff, 0xfe, b'a', 0]).unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", invalid.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not valid UTF-8"));

    let input = directory.path().join("input.txt");
    let output = directory.path().join("output.txt");
    fs::write(&input, "a\u{200b}b").unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--remove",
            "U+200B",
            "--replace",
            "U+200B=U+0020",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("both removed and replaced"));
}

#[test]
fn encoding_contract_distinguishes_bom_markers_from_valid_utf8_with_nuls() {
    let directory = tempdir().unwrap();
    let bomless = directory.path().join("bomless.txt");
    fs::write(&bomless, [b'A', 0, b'B', 0]).unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", bomless.to_str().unwrap()])
        .assert()
        .success();

    Command::cargo_bin("declawd")
        .unwrap()
        .args(["clean", "text", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("UTF-16 with a BOM"));
}

#[test]
fn format_control_is_not_a_selectable_class() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    let output = directory.path().join("output.txt");
    fs::write(&input, "a\u{200c}b").unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--remove-class",
            "format-control",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("not selectable"));
}

#[cfg(unix)]
#[test]
fn symlink_inputs_are_refused() {
    use std::os::unix::fs::symlink;

    let directory = tempdir().unwrap();
    let target = directory.path().join("target.txt");
    let input = directory.path().join("input.txt");
    fs::write(&target, "plain text").unwrap();
    symlink(&target, &input).unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", input.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("symlink inputs are refused"));
}

#[test]
fn reading_preserves_the_first_eight_bytes() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    let output = directory.path().join("output.txt");
    let text = "12345678plain text";
    fs::write(&input, text).unwrap();
    Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--remove-class",
            "zero-width",
            "--allow-empty",
        ])
        .assert()
        .success();
    assert_eq!(fs::read_to_string(output).unwrap(), text);
}

#[test]
fn oversized_text_is_rejected_before_processing() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("oversized.txt");
    let file = fs::File::create(&input).unwrap();
    file.set_len(TEXT_LIMIT + 1).unwrap();

    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", input.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("limit is 10485760 bytes"));
}

#[test]
fn dense_unicode_findings_fail_at_the_report_bound() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("dense.txt");
    fs::write(&input, "\u{200b}".repeat(MAX_FINDINGS + 1)).unwrap();

    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", input.to_str().unwrap(), "--json", "--exit-zero"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("more than 10000"));
}

#[test]
fn json_escapes_registered_controls_in_opt_in_context() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("bidi.txt");
    fs::write(&input, "prefix \u{202e} txt").unwrap();
    let stdout = Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "inspect",
            input.to_str().unwrap(),
            "--json",
            "--include-context",
            "--exit-zero",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(stdout.windows(6).any(|window| window == br"\u202e"));
    assert!(!stdout.windows(3).any(|window| window == [0xe2, 0x80, 0xae]));
    let parsed: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(parsed["findings"][0]["context"]["character"], "\u{202e}");
}

#[test]
fn a_windows_mark_is_one_line_before_its_four_scalars() {
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-"])
        .write_stdin(format!("one\ntwo{MARK}"))
        .assert()
        .code(1)
        .stdout(predicate::str::contains("Supported findings: 5\n"))
        .stdout(predicate::str::contains(
            "\
- windows-ai-text Windows AI text mark at scalar 7 (line 2, column 4): reported
- zero-width U+200B at scalar 7 (line 2, column 4): reported
- grapheme-joiner U+034F at scalar 8 (line 2, column 5): reported
- zero-width U+2060 at scalar 9 (line 2, column 6): reported
- zero-width U+200B at scalar 10 (line 2, column 7): reported
",
        ));
}

#[test]
fn every_format_says_the_mark_is_not_evidence_of_ai() {
    for format in [&[][..], &["--json"], &["--sarif"]] {
        Command::cargo_bin("declawd")
            .unwrap()
            .args(["inspect", "-"])
            .args(format)
            .write_stdin(MARK)
            .assert()
            .code(1)
            .stdout(predicate::str::contains(
                "A finding is not evidence that AI was involved.",
            ));
    }
}

/// An edit can break a mark without selecting its class, so the warning follows the input.
#[test]
fn a_complete_mark_in_the_input_brings_its_warning() {
    let warning = "Warning: Windows AI text mark: Microsoft adds this sequence to show that text is AI-generated. The same characters can be copied into other text. A duty to mark generated text may apply, so check that before removing the sequence.\n";
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    for (text, times) in [
        (format!("a{MARK}b{MARK}"), 1),
        ("a\u{200b}\u{34f}b\u{2060}\u{200b}".to_owned(), 0),
    ] {
        fs::write(&input, text).unwrap();
        let output = directory.path().join(format!("{times}.txt"));
        let (input, output) = (input.to_str().unwrap(), output.to_str().unwrap());
        for arguments in [
            &["inspect", input, "--exit-zero"][..],
            &[
                "clean",
                "text",
                input,
                "--output",
                output,
                "--remove-class",
                "zero-width",
            ],
        ] {
            Command::cargo_bin("declawd")
                .unwrap()
                .args(arguments)
                .assert()
                .success()
                .stdout(predicate::str::contains(warning).count(times));
        }
    }
}

#[test]
fn json_escapes_the_mark_in_opt_in_context() {
    let stdout = Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-", "--json", "--include-context", "--exit-zero"])
        .write_stdin(format!("a{MARK}b"))
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let rendered = String::from_utf8(stdout).unwrap();
    assert!(rendered.is_ascii());
    assert!(rendered.contains(r#""character": "\u200b\u034f\u2060\u200b""#));
    let report: Value = serde_json::from_str(&rendered).unwrap();
    assert_eq!(
        report["findings"][0],
        serde_json::json!({
            "carrier": "unicode",
            "class": "windows-ai-text",
            "name": "Windows AI text mark",
            "scalar_offset": 1,
            "line": 1,
            "column": 2,
            "byte_length": 11,
            "disposition": "reported",
            "context": { "before": "a", "character": MARK, "after": "b" },
        })
    );
    assert_eq!(report["findings"][2]["code_point"], "U+034F");
    assert_eq!(report["findings"][2]["context"]["character"], "\u{34f}");
}

#[test]
fn removing_the_mark_leaves_other_uses_of_its_scalars() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    let output = directory.path().join("output.txt");
    let trema = "Nou\u{34f}\u{308}y";
    fs::write(
        &input,
        format!("{MARK}{trema}\u{200b}\u{34f}{MARK}\u{2060}\u{200b}."),
    )
    .unwrap();
    let stdout = Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--remove-class",
            "windows-ai-text",
            "--json",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(fs::read_to_string(&output).unwrap(), format!("{trema}."));
    let report: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(
        report["completed_actions"],
        serde_json::json!([
            { "action": "remove-class", "selector": "windows-ai-text", "matches": 3 },
        ])
    );
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 15);
    assert_eq!(
        findings[..2],
        [
            serde_json::json!({
                "carrier": "unicode",
                "class": "windows-ai-text",
                "name": "Windows AI text mark",
                "scalar_offset": 0,
                "line": 1,
                "column": 1,
                "byte_length": 11,
                "disposition": "removed",
            }),
            serde_json::json!({
                "carrier": "unicode",
                "class": "zero-width",
                "code_point": "U+200B",
                "name": "ZERO WIDTH SPACE",
                "scalar_offset": 0,
                "line": 1,
                "column": 1,
                "disposition": "removed",
            }),
        ]
    );
    assert_eq!(report["verification"]["supported_carriers_remaining"], 0);

    Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "clean",
            "text",
            input.to_str().unwrap(),
            "--output",
            directory.path().join("refused.txt").to_str().unwrap(),
            "--remove-class",
            "windows-ai-text",
            "--replace",
            "U+034F=U+0020",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains(
            "U+034F cannot be replaced while class \"windows-ai-text\" is removed",
        ));
}

#[test]
fn standard_input_is_inspected_and_matches_the_same_bytes_from_a_file() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    fs::write(&input, "a\u{200b}b").unwrap();
    let from_file = Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", input.to_str().unwrap(), "--json", "--exit-zero"])
        .assert()
        .success();
    let from_stdin = Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-", "--json", "--exit-zero"])
        .write_stdin("a\u{200b}b")
        .assert()
        .success();
    // The report describes bytes, so the same bytes give the same report
    // whichever way they arrived. Nothing in it names a path.
    let file_report: Value = serde_json::from_slice(&from_file.get_output().stdout).unwrap();
    let stdin_report: Value = serde_json::from_slice(&from_stdin.get_output().stdout).unwrap();
    assert_eq!(file_report, stdin_report);
}

#[test]
fn standard_input_reports_findings_through_the_exit_code() {
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-"])
        .write_stdin("a\u{200b}b")
        .assert()
        .code(1);
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-"])
        .write_stdin("plain text")
        .assert()
        .success();
}

#[test]
fn standard_input_keeps_the_limits_a_file_has() {
    // The cap cannot be read from metadata here, so it is counted while reading.
    let over = "a".repeat(TEXT_LIMIT as usize + 1);
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-"])
        .write_stdin(over)
        .assert()
        .failure()
        .stderr(predicate::str::contains("standard input exceeds"));
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-"])
        .write_stdin(vec![0xff, 0xfe, 0x41, 0x00])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not valid UTF-8"));
}

#[test]
fn sarif_places_a_finding_and_says_what_was_not_read() {
    let directory = tempdir().unwrap();
    let input = directory.path().join("input.txt");
    fs::write(&input, "a\u{200b}b").unwrap();
    let assertion = Command::cargo_bin("declawd")
        .unwrap()
        .args([
            "inspect",
            input.to_str().unwrap(),
            "--sarif",
            "--sarif-uri",
            "docs/page.txt",
            "--exit-zero",
        ])
        .assert()
        .success();
    let sarif: Value = serde_json::from_slice(&assertion.get_output().stdout).unwrap();
    assert_eq!(sarif["version"], "2.1.0");
    let run = &sarif["runs"][0];
    assert_eq!(run["tool"]["driver"]["name"], "declawd");

    // The report carries no path, so the location is the one the caller gave.
    let artifact = &run["artifacts"][0];
    assert_eq!(artifact["location"]["uri"], "docs/page.txt");
    assert_eq!(artifact["hashes"]["sha-256"].as_str().unwrap().len(), 64);

    let results = run["results"].as_array().unwrap();
    let finding = results
        .iter()
        .find(|result| result["ruleId"] == "unicode/zero-width")
        .expect("the zero-width carrier is reported");
    assert_eq!(finding["kind"], "review");
    let region = &finding["locations"][0]["physicalLocation"]["region"];
    assert_eq!(region["startLine"], 1);
    assert_eq!(region["startColumn"], 2);
    assert_eq!(
        finding["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "docs/page.txt"
    );

    /* An empty results array in a security dashboard reads as a clean bill of
    health, so every channel this run did not read is stated rather than
    left to be inferred from silence. */
    let untested: Vec<&Value> = results
        .iter()
        .filter(|result| result["ruleId"] == "declawd/untested-channel")
        .collect();
    assert_eq!(untested.len(), 2);
    assert!(
        untested
            .iter()
            .all(|result| result["kind"] == "notApplicable")
    );
    let notifications = run["invocations"][0]["toolExecutionNotifications"]
        .as_array()
        .unwrap();
    assert!(
        notifications.iter().any(|note| note["message"]["text"]
            .as_str()
            .unwrap()
            .contains("No provider verifier ran")),
        "the run says that nothing was verified"
    );
}

#[test]
fn sarif_defaults_its_location_to_the_argument_and_reads_standard_input() {
    let assertion = Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-", "--sarif", "--exit-zero"])
        .write_stdin("plain text")
        .assert()
        .success();
    let sarif: Value = serde_json::from_slice(&assertion.get_output().stdout).unwrap();
    assert_eq!(sarif["runs"][0]["artifacts"][0]["location"]["uri"], "-");
    // Nothing found, and the file still says what it did not look at.
    let results = sarif["runs"][0]["results"].as_array().unwrap();
    assert!(!results.is_empty());
    assert!(
        results
            .iter()
            .all(|result| result["kind"] == "notApplicable")
    );
}

#[test]
fn sarif_and_json_cannot_both_be_asked_for() {
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-", "--json", "--sarif"])
        .write_stdin("plain text")
        .assert()
        .failure();
}

#[test]
fn sarif_regions_use_code_points_and_exclude_a_leading_bom() {
    let assertion = Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-", "--sarif", "--exit-zero"])
        .write_stdin("\u{feff}\u{1f600}\u{200b}z\r\n\u{200b}")
        .assert()
        .success();
    let sarif: Value = serde_json::from_slice(&assertion.get_output().stdout).unwrap();
    let run = &sarif["runs"][0];
    assert_eq!(run["columnKind"], "unicodeCodePoints");
    assert_eq!(run["defaultEncoding"], "utf-8");
    assert_eq!(
        run["newlineSequences"],
        serde_json::json!(["\r\n", "\r", "\n"])
    );
    let results = run["results"].as_array().unwrap();
    assert!(
        results[0]["locations"][0]["physicalLocation"]
            .get("region")
            .is_none()
    );
    let regions: Vec<&Value> = results
        .iter()
        .filter(|result| result["ruleId"] == "unicode/zero-width")
        .map(|result| &result["locations"][0]["physicalLocation"]["region"])
        .collect();
    assert_eq!(
        regions[0],
        &serde_json::json!({
            "startLine": 1, "startColumn": 2, "endColumn": 3, "charOffset": 1, "charLength": 1,
        })
    );
    assert_eq!(
        regions[1],
        &serde_json::json!({
            "startLine": 2, "startColumn": 1, "endColumn": 2, "charOffset": 5, "charLength": 1,
        })
    );
    assert!(results.iter().all(|result| result["level"] == "none"));
}

#[test]
fn sarif_gives_the_mark_its_own_rule_and_a_four_character_region() {
    let assertion = Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-", "--sarif", "--exit-zero"])
        .write_stdin(format!("\u{feff}{MARK}\r\n\u{1f600}{MARK}"))
        .assert()
        .success();
    let sarif: Value = serde_json::from_slice(&assertion.get_output().stdout).unwrap();
    let run = &sarif["runs"][0];
    let rules: Vec<&Value> = run["tool"]["driver"]["rules"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|rule| rule["id"] == "unicode/windows-ai-text")
        .collect();
    assert_eq!(rules.len(), 1);
    assert!(
        rules[0]["fullDescription"]["text"]
            .as_str()
            .unwrap()
            .contains("A duty to mark generated text may apply")
    );
    let results: Vec<&Value> = run["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|result| result["ruleId"] == "unicode/windows-ai-text")
        .collect();
    assert_eq!(
        results[0]["message"]["text"],
        "Windows AI text mark (windows-ai-text) is present."
    );
    let regions: Vec<&Value> = results
        .iter()
        .map(|result| &result["locations"][0]["physicalLocation"]["region"])
        .collect();
    assert_eq!(
        regions,
        [
            &serde_json::json!({
                "startLine": 1, "startColumn": 1, "endColumn": 5, "charOffset": 0, "charLength": 4,
            }),
            &serde_json::json!({
                "startLine": 2, "startColumn": 2, "endColumn": 6, "charOffset": 7, "charLength": 4,
            }),
        ]
    );
}

#[test]
fn sarif_escapes_filesystem_paths() {
    let directory = tempdir().unwrap();
    let file = "a #100% é.txt";
    fs::write(directory.path().join(file), "a\u{200b}").unwrap();
    let assertion = Command::cargo_bin("declawd")
        .unwrap()
        .current_dir(directory.path())
        .args(["inspect", file, "--sarif", "--exit-zero"])
        .assert()
        .success();
    let sarif: Value = serde_json::from_slice(&assertion.get_output().stdout).unwrap();
    assert_eq!(
        sarif["runs"][0]["artifacts"][0]["location"]["uri"],
        "a%20%23100%25%20%C3%A9.txt"
    );
}

#[test]
fn standard_input_images_match_files_and_sarif_does_not_invent_a_byte_region() {
    for file in ["fixtures/c2pa/signed.png", "fixtures/c2pa/signed.jpg"] {
        let bytes = fs::read(file).unwrap();
        let from_stdin = Command::cargo_bin("declawd")
            .unwrap()
            .args(["inspect", "-", "--json", "--exit-zero"])
            .write_stdin(bytes.clone())
            .assert()
            .success();
        let from_file = Command::cargo_bin("declawd")
            .unwrap()
            .args(["inspect", file, "--json", "--exit-zero"])
            .assert()
            .success();
        assert_eq!(
            from_stdin.get_output().stdout,
            from_file.get_output().stdout
        );
        let assertion = Command::cargo_bin("declawd")
            .unwrap()
            .args(["inspect", "-", "--sarif", "--exit-zero"])
            .write_stdin(bytes)
            .assert()
            .success();
        let sarif: Value = serde_json::from_slice(&assertion.get_output().stdout).unwrap();
        let run = &sarif["runs"][0];
        assert!(run.get("columnKind").is_none());
        assert_eq!(run["results"][0]["ruleId"], "embedded-c2pa/c2pa-jumbf");
        assert!(
            run["results"][0]["locations"][0]["physicalLocation"]
                .get("region")
                .is_none()
        );
    }
}

#[test]
fn sarif_uri_requires_sarif_output() {
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", "-", "--sarif-uri", "page.txt"])
        .write_stdin("plain text")
        .assert()
        .code(2);
}

#[test]
fn errors_show_control_and_hidden_characters_as_escapes() {
    let directory = tempdir().unwrap();
    for (lab, trace) in [
        ("synthid", "fixtures/synthid/trace-prepared-v1.json"),
        ("textgrain", "fixtures/textgrain/trace-marked-v1.json"),
    ] {
        let input = directory.path().join(format!("{lab}.json"));
        let text = fs::read_to_string(trace).unwrap();
        let field = r#"{ "\u001b[2J\u009b\u202e\n\"é\"": 1,"#;
        fs::write(&input, text.replacen('{', field, 1)).unwrap();
        Command::cargo_bin("declawd")
            .unwrap()
            .args(["lab", lab, "score", input.to_str().unwrap()])
            .assert()
            .code(2)
            .stdout("")
            .stderr(predicate::str::starts_with(
                "declawd: invalid trace JSON: unknown field `\\u{1b}[2J\\u{9b}\\u{202e}\\u{a}\"é\"`, expected",
            ));
    }
    let missing = directory.path().join("cafe\u{301}\u{202e}txt.png");
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["inspect", missing.to_str().unwrap()])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("cafe\u{301}\\u{202e}txt.png"));
    for arguments in [
        &["inspect", "a.txt", "b\u{1b}[2J\u{202e}\n\"é\".txt"][..],
        &["b\u{1b}[2J\u{202e}\n\"é\".txt"],
    ] {
        Command::cargo_bin("declawd")
            .unwrap()
            .args(arguments)
            .assert()
            .code(2)
            .stdout("")
            .stderr(predicate::str::contains(
                "'b\\u{1b}[2J\\u{202e}\\u{a}\"é\".txt'",
            ));
    }
}
