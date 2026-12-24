use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Output};

use assert_cmd::Command;
use assert_cmd::assert::Assert;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::tempdir;

const TRACES: [&str; 4] = [
    "trace-marked-v1.json",
    "trace-unmarked-v1.json",
    "trace-repeated-v1.json",
    "trace-short-v1.json",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn fixture(name: &str) -> PathBuf {
    root().join("fixtures/textgrain").join(name)
}

fn load(name: &str) -> Value {
    serde_json::from_slice(&fs::read(fixture(name)).unwrap()).unwrap()
}

fn validator(schema_name: &str) -> jsonschema::Validator {
    let schema: Value =
        serde_json::from_slice(&fs::read(root().join("spec").join(schema_name)).unwrap()).unwrap();
    jsonschema::validator_for(&schema).unwrap()
}

fn rust(trace: &Path) -> Assert {
    Command::cargo_bin("declawd")
        .unwrap()
        .args(["lab", "textgrain", "score", "--json"])
        .arg(trace)
        .assert()
}

fn python(trace: &Path) -> Output {
    ProcessCommand::new("python3")
        .arg(root().join("reference/textgrain_reference.py"))
        .arg(trace)
        .output()
        .unwrap()
}

/// Runs both programs on the same bytes, expects the same exit code and returns both error texts.
fn both_exit(code: i32, name: &str, source: &[u8]) -> [String; 2] {
    let directory = tempdir().unwrap();
    let path = directory.path().join("trace.json");
    fs::write(&path, source).unwrap();
    let rust = rust(&path).get_output().clone();
    let python = python(&path);
    [("Rust", rust), ("Python", python)].map(|(runtime, output)| {
        let error = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            output.status.code(),
            Some(code),
            "{runtime} {name}: {error}"
        );
        assert!(output.stdout.is_empty(), "{runtime} {name}");
        error
    })
}

fn changed(name: &str, change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut trace = load(name);
    change(&mut trace);
    serde_json::to_vec(&trace).unwrap()
}

fn report(source: &[u8]) -> Value {
    let directory = tempdir().unwrap();
    let path = directory.path().join("trace.json");
    fs::write(&path, source).unwrap();
    serde_json::from_slice(&rust(&path).success().get_output().stdout).unwrap()
}

#[test]
fn profile_traces_and_reports_match_their_schemas() {
    validator("textgrain-profile-v1.schema.json")
        .validate(&load("profile-v1.json"))
        .unwrap();
    let traces = validator("textgrain-trace-v1.schema.json");
    let reports = validator("textgrain-score-v1.schema.json");
    for name in TRACES {
        traces.validate(&load(name)).unwrap();
        reports
            .validate(&report(&fs::read(fixture(name)).unwrap()))
            .unwrap();
    }
}

#[test]
fn profile_schema_pins_every_value() {
    let profile = load("profile-v1.json");
    let validator = validator("textgrain-profile-v1.schema.json");
    let mut checked = 0;
    for (section, fields) in profile.as_object().unwrap() {
        let pointers = match fields.as_object() {
            Some(fields) => fields
                .keys()
                .map(|field| format!("/{section}/{field}"))
                .collect(),
            None => vec![format!("/{section}")],
        };
        for pointer in pointers {
            let mut different = profile.clone();
            let value = different.pointer_mut(&pointer).unwrap();
            *value = match value.as_u64() {
                Some(number) => json!(number + 1),
                None => json!(format!("{} ", value.as_str().unwrap())),
            };
            assert!(validator.validate(&different).is_err(), "{pointer}");
            checked += 1;
        }
    }
    assert_eq!(checked, 24);
}

#[test]
fn profile_bytes_and_runtime_constants_are_bound_together() {
    use declawd::textgrain::{BLOCKS, COLUMN, KEY, PROFILE_SHA256, WINDOW};

    let bytes = fs::read(fixture("profile-v1.json")).unwrap();
    assert_eq!(hex::encode(Sha256::digest(&bytes)), PROFILE_SHA256);
    let profile: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        profile["parameters"],
        json!({"key_hex": hex::encode(KEY), "window": WINDOW, "blocks": BLOCKS, "column": COLUMN})
    );

    let constants = ProcessCommand::new("python3")
        .arg("-c")
        .arg("import sys; sys.path.insert(0, 'reference'); import textgrain_reference as t; print(t.PROFILE_SHA256, t.KEY.hex(), t.WINDOW, t.BLOCKS, t.COLUMN)")
        .current_dir(root())
        .output()
        .unwrap();
    assert!(constants.status.success());
    assert_eq!(
        String::from_utf8(constants.stdout).unwrap().trim_end(),
        format!(
            "{PROFILE_SHA256} {} {WINDOW} {BLOCKS} {COLUMN}",
            hex::encode(KEY)
        )
    );
}

#[test]
fn rust_and_python_reports_are_byte_identical() {
    for name in TRACES {
        let rust = rust(&fixture(name)).success();
        let python = python(&fixture(name));
        assert!(
            python.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&python.stderr)
        );
        assert_eq!(rust.get_output().stdout, python.stdout, "{name}");
    }
}

#[test]
fn trace_results_are_pinned() {
    for (name, scored, repeated, mean, tail) in [
        (TRACES[0], 231, 6, "2.525739", "1.31814e-62"),
        (TRACES[1], 235, 2, "1.136830", "2.11589e-2"),
        (TRACES[2], 7, 2, "0.795785", "6.74926e-1"),
    ] {
        let report = report(&fs::read(fixture(name)).unwrap());
        assert_eq!(report["status"], "scored");
        assert_eq!(report["scored_position_count"], scored);
        assert_eq!(report["repeated_context_count"], repeated);
        assert_eq!(report["mean_score"], mean);
        assert_eq!(report["tail_probability"], tail);
    }
    let short = report(&fs::read(fixture(TRACES[3])).unwrap());
    assert_eq!(short["status"], "insufficient_data");
    assert_eq!(short["candidate_position_count"], 0);
    for decimal in ["score_sum", "mean_score", "tail_probability"] {
        assert!(short[decimal].is_null());
    }
}

#[test]
fn human_summary_names_its_limits() {
    let output = Command::cargo_bin("declawd")
        .unwrap()
        .args(["lab", "textgrain", "score"])
        .arg(fixture(TRACES[0]))
        .assert()
        .success();
    let text = String::from_utf8(output.get_output().stdout.clone()).unwrap();
    for line in [
        "Tail probability: 1.31814e-62",
        "Scope: teaching profile with a public test key. It cannot check text from ChatGPT.",
        "No detector threshold or authorship verdict is applied.",
    ] {
        assert!(text.lines().any(|found| found == line), "{text}");
    }
}

#[test]
fn official_blake3_rows_match_the_crate() {
    let vectors = load("blake3-vectors-v1.json");
    let key: [u8; 32] = vectors["key"]
        .as_str()
        .unwrap()
        .as_bytes()
        .try_into()
        .unwrap();
    let context = vectors["context_string"].as_str().unwrap();
    let cases = vectors["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 11);
    for case in cases {
        let input = (0..case["input_len"].as_u64().unwrap() as u8).collect::<Vec<_>>();
        for (name, mut hasher) in [
            ("keyed_hash", blake3::Hasher::new_keyed(&key)),
            ("derive_key", blake3::Hasher::new_derive_key(context)),
        ] {
            let expected = hex::decode(case[name].as_str().unwrap()).unwrap();
            assert_eq!(expected.len(), 131);
            let mut output = vec![0; expected.len()];
            hasher.update(&input).finalize_xof().fill(&mut output);
            assert_eq!(output, expected, "{name} at {}", case["input_len"]);
        }
    }
}

#[test]
fn python_blake3_matches_the_crate_far_into_the_stream() {
    for offset in [62, (1 << 38) - 2, u64::MAX - 63] {
        let mut stream = blake3::Hasher::new_keyed(&declawd::textgrain::KEY)
            .update(b"far")
            .finalize_xof();
        stream.set_position(offset);
        let mut expected = [0; 8];
        stream.fill(&mut expected);
        let python = ProcessCommand::new("python3")
            .arg("-c")
            .arg(format!("import sys; sys.path.insert(0, 'reference'); import textgrain_reference as t; print(t.blake3_keyed(t.KEY, b'far', {offset}, 8).hex())"))
            .current_dir(root())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(python.stdout).unwrap().trim_end(),
            hex::encode(expected),
            "offset {offset}"
        );
    }
}

#[test]
fn every_expected_field_is_compared() {
    let other_digest = "0".repeat(64);
    for (pointer, value) in [
        ("/expected/token_count", json!(239)),
        ("/expected/candidate_position_count", json!(236)),
        ("/expected/repeated_context_count", json!(5)),
        ("/expected/scored_position_count", json!(230)),
        ("/expected/blocks/count", json!(230)),
        ("/expected/blocks/sha256", json!(other_digest)),
        ("/expected/score_words/byte_length", json!(920)),
        ("/expected/score_words/sha256", json!(other_digest)),
        ("/expected/score_sum", json!("583.445682")),
        ("/expected/mean_score", json!("2.525740")),
        ("/expected/tail_probability", json!("1.31815e-62")),
    ] {
        let source = changed(TRACES[0], |trace| {
            *trace.pointer_mut(pointer).unwrap() = value;
        });
        for error in both_exit(3, pointer, &source) {
            assert!(error.contains("expected result does not match"), "{error}");
        }
    }
}

#[test]
fn malformed_expected_values_are_input_errors_in_both_runtimes() {
    let schema = validator("textgrain-trace-v1.schema.json");
    for (name, pointer, value) in [
        ("null", "/expected", Value::Null),
        ("unknown", "/expected/extra", json!(1)),
        ("wrong-type", "/expected/token_count", json!("240")),
        ("float-count", "/expected/token_count", json!(240.0)),
        ("status", "/expected/status", json!("insufficient_data")),
        ("status-name", "/expected/status", json!("detected")),
        ("status-tag", "/expected/status", json!({"scored": null})),
        (
            "nothing-scored",
            "/expected/scored_position_count",
            json!(0),
        ),
        ("null-sum", "/expected/score_sum", Value::Null),
        ("tokens", "/expected/token_count", json!(100_001)),
        (
            "positions",
            "/expected/candidate_position_count",
            json!(99_998),
        ),
        ("bytes", "/expected/blocks/byte_length", json!(399_989)),
        (
            "digest-case",
            "/expected/blocks/sha256",
            json!("A".repeat(64)),
        ),
        ("digest-extra", "/expected/score_words/extra", json!(1)),
    ] {
        let source = changed(TRACES[0], |trace| {
            let (parent, field) = pointer.rsplit_once('/').unwrap();
            trace.pointer_mut(parent).unwrap()[field] = value;
        });
        both_exit(2, name, &source);
        // JSON Schema counts 240.0 as an integer. The programs ask for an integer literal.
        let document = serde_json::from_slice(&source).unwrap();
        assert_eq!(schema.is_valid(&document), name == "float-count", "{name}");
    }
}

#[test]
fn schema_and_both_runtimes_accept_the_same_decimals() {
    let schema = validator("textgrain-trace-v1.schema.json");
    for (field, accepted, refused) in [
        (
            "score_sum",
            &["0.000000", "9999999.999999"][..],
            &[
                "10000000.000000",
                "01.000000",
                ".500000",
                "1.00000",
                "-1.000000",
                "1",
                "NaN",
                "",
            ][..],
        ),
        (
            "mean_score",
            &["0.000001", "22.873856"],
            &["100.000000", "00.000000", "1.0000000", "1,000000"],
        ),
        (
            "tail_probability",
            &["1.00000e0", "9.99999e-1", "1.00000e-814013"],
            &[
                "9.99999e0",
                "1.00000e1",
                "0.10000e-1",
                "10.00000e-1",
                "1.0000e-1",
                "1.00000e-01",
                "1.00000e-0",
                "1.00000E-1",
                "1.00000e-1000000",
                "1.00000",
                "0.000000",
            ],
        ),
    ] {
        for (code, values) in [(3, accepted), (2, refused)] {
            for value in values {
                let source = changed(TRACES[0], |trace| trace["expected"][field] = json!(value));
                both_exit(code, &format!("{field} {value:?}"), &source);
                let document = serde_json::from_slice(&source).unwrap();
                assert_eq!(schema.is_valid(&document), code == 3, "{field} {value:?}");
            }
        }
    }
}

#[test]
fn required_fields_cannot_be_omitted() {
    let schema = validator("textgrain-trace-v1.schema.json");
    for (parent, fields) in [
        (
            "",
            &[
                "schema",
                "trace_id",
                "profile",
                "sequence_role",
                "tokenizer",
                "token_ids",
            ][..],
        ),
        ("/tokenizer", &["model_id", "revision"]),
        (
            "/expected",
            &["status", "score_sum", "mean_score", "tail_probability"],
        ),
    ] {
        for field in fields {
            let source = changed(TRACES[3], |trace| {
                let object = trace.pointer_mut(parent).unwrap().as_object_mut().unwrap();
                object.remove(*field).unwrap();
            });
            both_exit(2, field, &source);
            assert!(!schema.is_valid(&serde_json::from_slice(&source).unwrap()));
        }
    }
}

#[test]
fn non_object_json_roots_are_input_errors_in_both_runtimes() {
    for source in ["null", "true", "1", "[]", "\"trace\"", ""] {
        for error in both_exit(2, source, source.as_bytes()) {
            assert!(
                source.is_empty() || error.contains("a JSON object"),
                "{error}"
            );
        }
    }
}

#[test]
fn arrays_in_place_of_objects_are_input_errors_in_both_runtimes() {
    let schema = validator("textgrain-trace-v1.schema.json");
    for pointer in [
        "",
        "/profile",
        "/tokenizer",
        "/expected",
        "/expected/blocks",
        "/expected/score_words",
    ] {
        // The values keep the order of the file, which is the order serde would read them in.
        let source = changed(TRACES[0], |trace| {
            let object = trace.pointer_mut(pointer).unwrap();
            *object = object.as_object().unwrap().values().cloned().collect();
        });
        let [rust, _] = both_exit(2, pointer, &source);
        assert!(rust.contains("expected a JSON object"), "{pointer}: {rust}");
        assert!(!schema.is_valid(&serde_json::from_slice(&source).unwrap()));
    }
}

#[test]
fn non_canonical_json_encodings_are_input_errors_in_both_runtimes() {
    let source = fs::read_to_string(fixture(TRACES[3])).unwrap();
    let twice = |field: &str| {
        let line = source
            .lines()
            .find(|line| line.contains(field))
            .unwrap()
            .trim_end_matches(',');
        source
            .replacen(line, &format!("{line},\n{line}"), 1)
            .into_bytes()
    };
    let tokens = |first: &str| {
        source
            .replacen("\"token_ids\": [", &format!("\"token_ids\": [{first}, "), 1)
            .into_bytes()
    };
    let utf16 = |bytes: fn(u16) -> [u8; 2]| {
        "\u{feff}"
            .encode_utf16()
            .chain(source.encode_utf16())
            .flat_map(bytes)
            .collect::<Vec<_>>()
    };
    for (name, bytes) in [
        ("duplicate schema", twice("\"schema\"")),
        ("duplicate model", twice("\"model_id\"")),
        ("duplicate status", twice("\"status\"")),
        ("not a number", tokens("NaN")),
        ("infinity", tokens("-Infinity")),
        ("negative zero", tokens("-0")),
        ("leading zero", tokens("01")),
        ("exponent", tokens("1e2")),
        ("huge integer", tokens(&"9".repeat(5_000))),
        ("trailing data", format!("{source}{source}").into_bytes()),
        ("byte order mark", format!("\u{feff}{source}").into_bytes()),
        ("utf-16 little endian", utf16(u16::to_le_bytes)),
        ("utf-16 big endian", utf16(u16::to_be_bytes)),
        ("invalid utf-8", [source.as_bytes(), b"\xff"].concat()),
        (
            "deep nesting",
            format!("{}0{}", "[".repeat(2_000), "]".repeat(2_000)).into_bytes(),
        ),
    ] {
        both_exit(2, name, &bytes);
    }
}

#[test]
fn trace_metadata_is_checked_in_both_runtimes() {
    for (name, pointer, value, message) in [
        (
            "schema",
            "/schema",
            json!("declawd.synthid-trace/v1"),
            "trace schema",
        ),
        (
            "profile",
            "/profile/file_sha256",
            json!("0".repeat(64)),
            "profile reference",
        ),
        (
            "role",
            "/sequence_role",
            json!("prompt_and_output"),
            "sequence_role must be",
        ),
        ("empty-id", "/trace_id", json!(""), "trace_id must contain"),
        (
            "upper-id",
            "/trace_id",
            json!("Marked"),
            "trace_id must contain",
        ),
        (
            "newline-id",
            "/trace_id",
            json!("marked\n"),
            "trace_id must contain",
        ),
        (
            "long-id",
            "/trace_id",
            json!("a".repeat(129)),
            "trace_id must contain",
        ),
        (
            "empty-model",
            "/tokenizer/model_id",
            json!(""),
            "1 to 256 characters",
        ),
        (
            "long-model",
            "/tokenizer/model_id",
            json!("\u{e9}".repeat(257)),
            "1 to 256 characters",
        ),
        ("prose", "/text", json!("not accepted"), "unknown"),
        ("logits", "/tokenizer/logits", json!([0.5]), "unknown field"),
    ] {
        let source = changed(TRACES[3], |trace| {
            let (parent, field) = pointer.rsplit_once('/').unwrap();
            trace.pointer_mut(parent).unwrap()[field] = value;
        });
        for error in both_exit(2, name, &source) {
            assert!(error.contains(message), "{name}: {error}");
        }
    }
    let longest = changed(TRACES[3], |trace| {
        trace["trace_id"] = json!("a".repeat(128));
        trace["tokenizer"]["model_id"] = json!("\u{e9}".repeat(256));
    });
    assert_eq!(report(&longest)["token_count"], 3);
}

#[test]
fn lone_surrogate_metadata_is_rejected_by_both_runtimes() {
    let source = fs::read_to_string(fixture(TRACES[3])).unwrap().replacen(
        "declawd/model-neutral-token-ids",
        "declawd/\\ud800-tokenizer",
        1,
    );
    let [_, python] = both_exit(2, "surrogate", source.as_bytes());
    assert!(python.contains("1 to 256 characters"), "{python}");
}

fn tokens(token_ids: Value) -> Vec<u8> {
    changed(TRACES[3], |trace| {
        trace.as_object_mut().unwrap().remove("expected");
        trace["token_ids"] = token_ids;
    })
}

#[test]
fn token_bounds_are_the_same_in_both_runtimes() {
    let largest = tokens(json!([u32::MAX, u32::MAX, u32::MAX, u32::MAX]));
    assert_eq!(report(&largest)["scored_position_count"], 1);
    for (name, token) in [
        ("above-u32", json!(4_294_967_296_u64)),
        ("negative", json!(-1)),
        ("float", json!(5.5)),
        ("whole-float", json!(5.0)),
        ("boolean", json!(true)),
        ("string", json!("5")),
        ("null", Value::Null),
    ] {
        both_exit(2, name, &tokens(json!([1, 2, 3, token])));
    }
    both_exit(2, "too-many", &tokens(json!(vec![0; 100_001])));
}

#[test]
fn the_largest_trace_keeps_its_digits() {
    let report = report(&tokens(json!((0..100_000).collect::<Vec<u32>>())));
    validator("textgrain-score-v1.schema.json")
        .validate(&report)
        .unwrap();
    assert_eq!(report["scored_position_count"], 99_997);
    // The Python reference and 60-digit decimal arithmetic give the same digits.
    assert_eq!(report["score_sum"], "99888.081369");
    assert_eq!(report["tail_probability"], "6.34391e-1");
}

#[test]
fn a_repeated_context_is_scored_once() {
    let report = report(&tokens(json!(vec![7; 100])));
    assert_eq!(report["candidate_position_count"], 97);
    assert_eq!(report["repeated_context_count"], 96);
    assert_eq!(report["scored_position_count"], 1);
}

#[test]
fn oversized_traces_are_refused() {
    let oversized = vec![b' '; declawd::synthid::TRACE_LIMIT as usize + 1];
    for error in both_exit(2, "oversized", &oversized) {
        assert!(error.contains("8388608-byte limit"), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn symlinks_and_fifos_are_refused_without_blocking() {
    use std::ffi::CString;

    let directory = tempdir().unwrap();
    let link = directory.path().join("link.json");
    std::os::unix::fs::symlink(fixture(TRACES[3]), &link).unwrap();
    let fifo = directory.path().join("trace.fifo");
    let fifo_path = CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo_path.as_ptr(), 0o600) }, 0);
    for (path, message) in [(link, "symlink inputs are refused"), (fifo, "regular file")] {
        let rust = rust(&path).code(2).get_output().stderr.clone();
        let python = python(&path);
        assert_eq!(python.status.code(), Some(2));
        for error in [rust, python.stderr] {
            let error = String::from_utf8(error).unwrap();
            assert!(error.contains(message), "{error}");
        }
    }
}
