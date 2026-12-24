use std::collections::{BTreeMap, BTreeSet};

use declawd::{MAX_FINDINGS, TextSelectors, clean_text, inspect_text, registry, selected_count};
use serde::Deserialize;
use serde_json::Value;

const MARK: &str = "\u{200b}\u{34f}\u{2060}\u{200b}";

#[derive(Debug, Deserialize)]
struct VectorDocument {
    schema: String,
    registry_id: String,
    cases: Vec<InspectCase>,
    transform_cases: Vec<TransformCase>,
}

#[derive(Debug, Deserialize)]
struct InspectCase {
    id: String,
    text: String,
    expected_findings: Vec<ExpectedFinding>,
}

#[derive(Debug, Deserialize)]
struct ExpectedFinding {
    code_point: Option<String>,
    name: String,
    class: String,
    scalar_offset: usize,
    line: usize,
    column: usize,
}

#[derive(Debug, Deserialize)]
struct TransformCase {
    id: String,
    text: String,
    operations: VectorOperations,
    expected_text: String,
    expected_changed: bool,
    expected_findings: Option<Vec<ExpectedTransformFinding>>,
}

#[derive(Debug, Deserialize)]
struct ExpectedTransformFinding {
    code_point: Option<String>,
    class: String,
    scalar_offset: usize,
    line: usize,
    column: usize,
    disposition: String,
}

#[derive(Debug, Deserialize)]
struct VectorOperations {
    remove_classes: Vec<String>,
    remove: Vec<String>,
    replace: Vec<String>,
}

fn vectors() -> [VectorDocument; 2] {
    [
        include_str!("../vectors/unicode-v1.json"),
        include_str!("../vectors/unicode-v2.json"),
    ]
    .map(|document| serde_json::from_str(document).unwrap())
}

fn removing(classes: &[&str], scalars: &[u32]) -> TextSelectors {
    TextSelectors {
        remove: scalars.iter().copied().collect(),
        remove_classes: classes.iter().map(|class| (*class).to_owned()).collect(),
        replacements: BTreeMap::new(),
    }
}

fn selectors(operations: &VectorOperations) -> TextSelectors {
    TextSelectors {
        remove: operations
            .remove
            .iter()
            .map(|value| declawd::unicode::parse_code_point(value).unwrap())
            .collect(),
        remove_classes: operations.remove_classes.iter().cloned().collect(),
        replacements: operations
            .replace
            .iter()
            .map(|value| {
                let (from, to) = value.split_once('=').unwrap();
                (
                    declawd::unicode::parse_code_point(from).unwrap(),
                    declawd::unicode::parse_code_point(to).unwrap(),
                )
            })
            .collect(),
    }
}

#[test]
fn registry_is_explicit_disjoint_and_has_no_format_umbrella() {
    let registry = registry();
    assert_eq!(registry.schema, "declawd.unicode-registry/v2");
    assert_eq!(registry.registry_id, "declawd-unicode-v2");
    assert_eq!(registry.entries.len(), 387);
    let scalars = registry
        .entries
        .iter()
        .map(|entry| entry.scalar)
        .collect::<BTreeSet<_>>();
    assert_eq!(scalars.len(), registry.entries.len());
    let class_ids = registry
        .classes
        .iter()
        .map(|class| class.id.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        class_ids,
        BTreeSet::from([
            "bom",
            "zero-width",
            "join-control",
            "grapheme-joiner",
            "bidi-control",
            "tag-character",
            "variation-selector",
            "windows-ai-text",
        ])
    );
    let selectable = registry
        .classes
        .iter()
        .filter(|class| class.selectable)
        .map(|class| class.id.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        selectable,
        BTreeSet::from([
            "zero-width",
            "join-control",
            "grapheme-joiner",
            "bidi-control",
            "tag-character",
            "variation-selector",
            "windows-ai-text",
        ])
    );
    let ordered_scalars = registry
        .entries
        .iter()
        .map(|entry| entry.scalar)
        .collect::<Vec<_>>();
    assert!(ordered_scalars.windows(2).all(|pair| pair[0] < pair[1]));
    for entry in &registry.entries {
        assert_eq!(entry.code_point, format!("U+{:04X}", entry.scalar));
        assert!(class_ids.contains(entry.class.as_str()));
        assert_ne!(entry.class, "bom", "BOM is positional, not an entry class");
        assert_ne!(entry.class, "windows-ai-text", "a sequence class");
    }
    assert_eq!(registry.positional_rules.len(), 1);
    let bom = &registry.positional_rules[0];
    assert_eq!(bom.code_point, "U+FEFF");
    assert_eq!(bom.when.get("scalar_offset"), Some(&0));
    assert_eq!(bom.class, "bom");
    assert_eq!(bom.otherwise_class, "zero-width");
    assert!(
        registry
            .entries
            .iter()
            .any(|entry| { entry.scalar == 0xfeff && entry.class == "zero-width" })
    );
    assert_eq!(registry.sequences.len(), 1);
    let mark = &registry.sequences[0];
    assert_eq!(mark.class, "windows-ai-text");
    assert_eq!(mark.name, "Windows AI text mark");
    assert_eq!(mark.code_points, ["U+200B", "U+034F", "U+2060", "U+200B"]);
    assert_eq!(
        mark.source,
        "https://learn.microsoft.com/en-us/windows/ai/apis/text-watermarking"
    );
}

#[test]
fn registry_v2_keeps_every_v1_value() {
    let v1: Value = serde_json::from_str(include_str!("../spec/unicode-registry-v1.json")).unwrap();
    let v2 = serde_json::to_value(registry()).unwrap();
    for key in ["unicode_names_from", "positional_rules", "position_model"] {
        assert_eq!(v2[key], v1[key], "{key}");
    }
    let without = |key: &str, field: &str, added: &[&str]| {
        v2[key]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| !added.contains(&item[field].as_str().unwrap()))
            .cloned()
            .collect::<Value>()
    };
    assert_eq!(v1["entries"].as_array().unwrap().len(), 386);
    assert_eq!(without("entries", "code_point", &["U+034F"]), v1["entries"]);
    assert_eq!(
        without("classes", "id", &["grapheme-joiner", "windows-ai-text"]),
        v1["classes"]
    );
    let class_ids = registry()
        .classes
        .iter()
        .map(|class| class.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(class_ids[2..4], ["join-control", "grapheme-joiner"]);
    assert_eq!(class_ids.last(), Some(&"windows-ai-text"));
}

#[test]
fn inspection_matches_every_normative_vector() {
    let vectors = vectors();
    for (document, version) in vectors.iter().zip(["v1", "v2"]) {
        assert_eq!(
            document.schema,
            format!("declawd.unicode-vectors/{version}")
        );
        assert_eq!(document.registry_id, format!("declawd-unicode-{version}"));
    }
    for case in vectors.into_iter().flat_map(|document| document.cases) {
        let actual = inspect_text(&case.text, false).unwrap();
        assert_eq!(actual.len(), case.expected_findings.len(), "{}", case.id);
        for (actual, expected) in actual.iter().zip(case.expected_findings) {
            assert_eq!(actual.code_point, expected.code_point, "{}", case.id);
            assert_eq!(
                actual.byte_length,
                expected.code_point.is_none().then_some(11),
                "{}",
                case.id
            );
            assert_eq!(
                actual.name.as_deref(),
                Some(expected.name.as_str()),
                "{}",
                case.id
            );
            assert_eq!(actual.class, expected.class, "{}", case.id);
            assert_eq!(
                actual.scalar_offset,
                Some(expected.scalar_offset),
                "{}",
                case.id
            );
            assert_eq!(actual.line, Some(expected.line), "{}", case.id);
            assert_eq!(actual.column, Some(expected.column), "{}", case.id);
            assert!(actual.context.is_none());
        }
    }
}

#[test]
fn transformations_match_every_normative_vector() {
    for case in vectors()
        .into_iter()
        .flat_map(|document| document.transform_cases)
    {
        let result = clean_text(&case.text, &selectors(&case.operations)).unwrap();
        assert_eq!(result.text, case.expected_text, "{}", case.id);
        assert_eq!(result.changed, case.expected_changed, "{}", case.id);
        let Some(expected_findings) = case.expected_findings else {
            continue;
        };
        assert_eq!(
            result.findings.len(),
            expected_findings.len(),
            "{}",
            case.id
        );
        for (actual, expected) in result.findings.iter().zip(expected_findings.iter()) {
            assert_eq!(actual.code_point, expected.code_point, "{}", case.id);
            assert_eq!(actual.class, expected.class, "{}", case.id);
            assert_eq!(
                actual.scalar_offset,
                Some(expected.scalar_offset),
                "{}",
                case.id
            );
            assert_eq!(actual.line, Some(expected.line), "{}", case.id);
            assert_eq!(actual.column, Some(expected.column), "{}", case.id);
            assert_eq!(actual.disposition, expected.disposition, "{}", case.id);
        }
    }
}

#[test]
fn explicit_unregistered_selector_reports_scalar_positions() {
    let text = "😀a\u{202f}b\r\nc\u{202f}d\re\u{202f}f\ng\u{202f}";
    let selectors = TextSelectors {
        remove: BTreeSet::new(),
        remove_classes: BTreeSet::new(),
        replacements: BTreeMap::from([(0x202f, 0x20)]),
    };
    let result = clean_text(text, &selectors).unwrap();
    let positions = result
        .findings
        .iter()
        .map(|finding| {
            (
                finding.scalar_offset.unwrap(),
                finding.line.unwrap(),
                finding.column.unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        positions,
        vec![(2, 1, 3), (7, 2, 2), (11, 3, 2), (15, 4, 2)]
    );
    assert_eq!(result.text, "😀a b\r\nc d\re f\ng ");
}

#[test]
fn explicit_lf_in_crlf_uses_the_pre_break_scalar_column() {
    let selectors = TextSelectors {
        remove: BTreeSet::from([0x000a]),
        remove_classes: BTreeSet::new(),
        replacements: BTreeMap::new(),
    };
    let result = clean_text("a\r\nb", &selectors).unwrap();
    assert_eq!(result.text, "a\rb");
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.findings[0].scalar_offset, Some(2));
    assert_eq!(result.findings[0].line, Some(1));
    assert_eq!(result.findings[0].column, Some(3));
}

#[test]
fn include_context_is_bounded_to_32_scalars() {
    let text = format!("{}\u{200b}{}", "a".repeat(40), "b".repeat(40));
    let finding = inspect_text(&text, true).unwrap().pop().unwrap();
    let context = finding.context.unwrap();
    assert_eq!(context.before.chars().count(), 32);
    assert_eq!(context.after.chars().count(), 32);
}

#[test]
fn sequence_context_surrounds_the_whole_sequence() {
    let text = format!("{}{MARK}{}", "a".repeat(40), "b".repeat(40));
    let findings = inspect_text(&text, true).unwrap();
    assert_eq!(findings.len(), 5);
    let context = findings[0].context.as_ref().unwrap();
    assert_eq!(context.before, "a".repeat(32));
    assert_eq!(context.character, MARK);
    assert_eq!(context.after, "b".repeat(32));
    let first_scalar = findings[1].context.as_ref().unwrap();
    assert_eq!(first_scalar.character, "\u{200b}");
    assert_eq!(
        first_scalar.after,
        format!("\u{34f}\u{2060}\u{200b}{}", "b".repeat(29))
    );

    let alone = inspect_text(MARK, true).unwrap();
    let context = alone[0].context.as_ref().unwrap();
    assert_eq!((context.before.as_str(), context.after.as_str()), ("", ""));
}

/// The cleaning rules written the slow way: split at complete copies, drop what the exact selectors match, then take out whatever has formed until nothing does.
fn slow_clean(text: &str, exact: &[u32]) -> (String, usize) {
    let mut copies = text.matches(MARK).count();
    let mut output = text
        .split(MARK)
        .flat_map(str::chars)
        .filter(|character| !exact.contains(&(*character as u32)))
        .collect::<String>();
    while let Some(start) = output.find(MARK) {
        output.replace_range(start..start + MARK.len(), "");
        copies += 1;
    }
    (output, copies)
}

#[test]
fn every_short_text_cleans_like_the_slow_version() {
    let alphabet = ['\u{200b}', '\u{34f}', '\u{2060}', 'x'];
    let mut texts = vec![String::new()];
    let mut from = 0;
    for _ in 0..7 {
        let to = texts.len();
        for index in from..to {
            for character in alphabet {
                texts.push(format!("{}{character}", texts[index]));
            }
        }
        from = to;
    }
    assert_eq!(texts.len(), 21_845);
    for exact in [&[][..], &[0x78], &[0x200b], &[0x34f, 0x78]] {
        let selectors = removing(&["windows-ai-text"], exact);
        for text in &texts {
            let (output, copies) = slow_clean(text, exact);
            let result = clean_text(text, &selectors).unwrap();
            assert_eq!(result.text, output, "{text:?} without {exact:x?}");
            let class_action = result.requested_actions.last().unwrap();
            assert_eq!(class_action.selector, "windows-ai-text");
            assert_eq!(class_action.matches, copies, "{text:?} without {exact:x?}");
            let (sequences, scalars): (Vec<_>, Vec<_>) = result
                .findings
                .iter()
                .partition(|finding| finding.code_point.is_none());
            assert_eq!(sequences.len(), copies, "{text:?} without {exact:x?}");
            assert_eq!(
                scalars.len(),
                text.chars().count() - output.chars().count(),
                "{text:?} without {exact:x?}"
            );
            assert_eq!(selected_count(&result.text, &selectors), 0, "{text:?}");
        }
    }
}

#[test]
fn selected_count_adds_one_for_each_complete_sequence() {
    let text = format!("{MARK}{MARK}\u{34f}\u{2060}\u{200b}");
    for (classes, exact, count) in [
        (&["windows-ai-text"][..], &[][..], 2),
        (&["windows-ai-text"], &[0x34f], 5),
        (&["zero-width"], &[], 8),
        (&["tag-character"], &[], 0),
    ] {
        assert_eq!(
            selected_count(&text, &removing(classes, exact)),
            count,
            "{classes:?} {exact:x?}"
        );
    }
}

#[test]
fn nested_copies_and_the_limit_on_findings() {
    let copies = MAX_FINDINGS / 5;
    let class = removing(&["windows-ai-text"], &[]);
    for text in [
        MARK.repeat(copies),
        "\u{200b}\u{34f}".repeat(copies) + &"\u{2060}\u{200b}".repeat(copies),
    ] {
        let result = clean_text(&text, &class).unwrap();
        assert_eq!(result.text, "");
        assert_eq!(result.requested_actions[0].matches, copies);
        assert_eq!(result.findings.len(), MAX_FINDINGS);
        assert!(
            clean_text(&(text + MARK), &class)
                .unwrap_err()
                .contains("more than 10000")
        );
    }
    let text = MARK.repeat(copies);
    assert_eq!(inspect_text(&text, false).unwrap().len(), MAX_FINDINGS);
    assert!(
        inspect_text(&(text + "\u{34f}"), false)
            .unwrap_err()
            .contains("more than 10000")
    );
}

#[test]
fn older_selectors_accept_as_many_marks_as_before() {
    // Registry v1 had three of the four scalars, so 3,333 copies made 9,999 findings.
    let class = removing(&["zero-width"], &[]);
    let copies = MAX_FINDINGS / 3;
    let text = MARK.repeat(copies);
    let result = clean_text(&text, &class).unwrap();
    assert_eq!(result.text, "\u{34f}".repeat(copies));
    assert_eq!(result.findings.len(), 3 * copies);
    assert!(inspect_text(&text, false).is_err());
    for refused in [
        MARK.repeat(copies + 1),
        "\u{200c}".repeat(MAX_FINDINGS + 1) + "\u{200b}",
    ] {
        assert!(
            clean_text(&refused, &class)
                .unwrap_err()
                .starts_with("input contains more than 10000")
        );
    }
}

#[test]
fn scalars_of_a_removed_sequence_are_neither_replaced_nor_targets() {
    for scalar in [0x200b, 0x034f, 0x2060] {
        let mut selectors = removing(&["windows-ai-text"], &[]);
        selectors.replacements = BTreeMap::from([(scalar, 0x20)]);
        let error = selectors.validate().unwrap_err();
        assert_eq!(
            error,
            format!("U+{scalar:04X} cannot be replaced while class \"windows-ai-text\" is removed")
        );
        selectors.replacements = BTreeMap::from([(0x20, scalar)]);
        let error = selectors.validate().unwrap_err();
        assert!(error.contains(&format!("replacement target U+{scalar:04X}")));

        selectors.remove_classes = BTreeSet::from(["tag-character".to_owned()]);
        assert_eq!(selectors.validate(), Ok(()));
    }
}

#[test]
fn selector_conflicts_and_identity_replacements_are_refused() {
    let conflict = TextSelectors {
        remove: BTreeSet::from([0x200b]),
        remove_classes: BTreeSet::new(),
        replacements: BTreeMap::from([(0x200b, 0x20)]),
    };
    assert!(
        conflict
            .validate()
            .unwrap_err()
            .contains("both removed and replaced")
    );
    let identity = TextSelectors {
        remove: BTreeSet::new(),
        remove_classes: BTreeSet::new(),
        replacements: BTreeMap::from([(0x202f, 0x202f)]),
    };
    assert!(
        identity
            .validate()
            .unwrap_err()
            .contains("replaced with itself")
    );
    let target_removed = TextSelectors {
        remove: BTreeSet::from([0x200b]),
        remove_classes: BTreeSet::new(),
        replacements: BTreeMap::from([(0x202f, 0x200b)]),
    };
    assert!(
        target_removed
            .validate()
            .unwrap_err()
            .contains("replacement target U+200B")
    );
    let target_class_removed = TextSelectors {
        remove: BTreeSet::new(),
        remove_classes: BTreeSet::from(["zero-width".to_owned()]),
        replacements: BTreeMap::from([(0x202f, 0x200b)]),
    };
    assert!(
        target_class_removed
            .validate()
            .unwrap_err()
            .contains("replacement target U+200B")
    );
}
