use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::report::{Action, Context, Finding};

pub const REGISTRY_SCHEMA: &str = "declawd.unicode-registry/v2";
pub const MAX_FINDINGS: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryClass {
    pub id: String,
    pub selectable: bool,
    pub description: String,
    pub warning: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub code_point: String,
    pub scalar: u32,
    pub name: String,
    pub class: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionalRule {
    pub code_point: String,
    pub when: BTreeMap<String, usize>,
    pub class: String,
    pub otherwise_class: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrySequence {
    pub class: String,
    pub name: String,
    pub code_points: Vec<String>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionModel {
    pub scalar_offset: String,
    pub line: String,
    pub column: String,
    pub newline_position: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnicodeRegistry {
    pub schema: String,
    pub registry_id: String,
    pub unicode_names_from: String,
    pub classes: Vec<RegistryClass>,
    pub positional_rules: Vec<PositionalRule>,
    pub sequences: Vec<RegistrySequence>,
    pub position_model: PositionModel,
    pub entries: Vec<RegistryEntry>,
}

struct RegistryIndex {
    document: UnicodeRegistry,
    by_scalar: HashMap<u32, usize>,
    selectable_classes: BTreeSet<String>,
    sequences: Vec<Sequence>,
}

struct Sequence {
    entry: RegistrySequence,
    scalars: Vec<char>,
}

impl Sequence {
    fn finding(
        &self,
        scalar_offset: usize,
        (line, column): (usize, usize),
        disposition: &str,
    ) -> Finding {
        Finding {
            carrier: "unicode".to_owned(),
            class: self.entry.class.clone(),
            code_point: None,
            name: Some(self.entry.name.clone()),
            scalar_offset: Some(scalar_offset),
            line: Some(line),
            column: Some(column),
            byte_length: Some(self.scalars.iter().map(|c| c.len_utf8() as u64).sum()),
            disposition: disposition.to_owned(),
            context: None,
        }
    }
}

fn index() -> &'static RegistryIndex {
    static INDEX: OnceLock<RegistryIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let document: UnicodeRegistry =
            serde_json::from_str(include_str!("../spec/unicode-registry-v2.json"))
                .expect("the embedded Unicode registry must be valid JSON");
        assert_eq!(document.schema, REGISTRY_SCHEMA);
        let by_scalar = document
            .entries
            .iter()
            .enumerate()
            .map(|(position, entry)| (entry.scalar, position))
            .collect::<HashMap<_, _>>();
        assert_eq!(by_scalar.len(), document.entries.len());
        let selectable_classes = document
            .classes
            .iter()
            .filter(|class| class.selectable)
            .map(|class| class.id.clone())
            .collect();
        let sequences = document
            .sequences
            .iter()
            .map(|entry| Sequence {
                entry: entry.clone(),
                scalars: entry
                    .code_points
                    .iter()
                    .map(|value| {
                        parse_code_point(value)
                            .ok()
                            .and_then(char::from_u32)
                            .expect("registry sequences hold valid code points")
                    })
                    .collect(),
            })
            .collect();
        RegistryIndex {
            document,
            by_scalar,
            selectable_classes,
            sequences,
        }
    })
}

pub fn registry() -> &'static UnicodeRegistry {
    &index().document
}

pub fn parse_code_point(value: &str) -> Result<u32, String> {
    let Some(hex) = value
        .strip_prefix("U+")
        .or_else(|| value.strip_prefix("u+"))
    else {
        return Err(format!("expected U+XXXX, got {value:?}"));
    };
    if !(4..=6).contains(&hex.len()) || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("expected U+XXXX, got {value:?}"));
    }
    let scalar =
        u32::from_str_radix(hex, 16).map_err(|_| format!("invalid code point {value:?}"))?;
    if char::from_u32(scalar).is_none() {
        return Err(format!("not a Unicode scalar value: {value:?}"));
    }
    Ok(scalar)
}

pub fn format_code_point(scalar: u32) -> String {
    format!("U+{scalar:04X}")
}

fn registry_entry(scalar: u32) -> Option<&'static RegistryEntry> {
    index()
        .by_scalar
        .get(&scalar)
        .map(|position| &index().document.entries[*position])
}

pub fn is_registered_scalar(scalar: u32) -> bool {
    registry_entry(scalar).is_some()
}

fn normative_class(scalar: u32, scalar_offset: usize) -> Option<&'static str> {
    if scalar == 0xfeff && scalar_offset == 0 {
        return Some("bom");
    }
    registry_entry(scalar).map(|entry| entry.class.as_str())
}

/// Complete sequences from left to right, without overlap.
fn sequence_matches(chars: &[char]) -> impl Iterator<Item = (usize, &'static Sequence)> {
    let mut offset = 0usize;
    std::iter::from_fn(move || {
        while offset < chars.len() {
            let start = offset;
            let found = index()
                .sequences
                .iter()
                .find(|sequence| chars[start..].starts_with(&sequence.scalars));
            offset += found.map_or(1, |sequence| sequence.scalars.len());
            if let Some(sequence) = found {
                return Some((start, sequence));
            }
        }
        None
    })
}

/// The registry's warning for each sequence that the text holds complete.
pub fn sequence_warnings(text: &str) -> Vec<String> {
    let chars = text.chars().collect::<Vec<_>>();
    let present = sequence_matches(&chars)
        .map(|(_, sequence)| (&sequence.entry.class, &sequence.entry.name))
        .collect::<BTreeMap<_, _>>();
    registry()
        .classes
        .iter()
        .filter_map(|class| {
            let name = present.get(&class.id)?;
            Some(format!("{name}: {}", class.warning))
        })
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextSelectors {
    pub remove: BTreeSet<u32>,
    pub remove_classes: BTreeSet<String>,
    pub replacements: BTreeMap<u32, u32>,
}

impl TextSelectors {
    pub fn validate(&self) -> Result<(), String> {
        if self.remove.is_empty() && self.remove_classes.is_empty() && self.replacements.is_empty()
        {
            return Err(
                "at least one --remove, --remove-class or --replace selector is required"
                    .to_owned(),
            );
        }
        for class in &self.remove_classes {
            if !index().selectable_classes.contains(class) {
                let allowed = index()
                    .selectable_classes
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!(
                    "class {class:?} is not selectable; selectable classes: {allowed}"
                ));
            }
        }
        for (scalar, target) in &self.replacements {
            if scalar == target {
                return Err(format!(
                    "{} cannot be replaced with itself",
                    format_code_point(*scalar)
                ));
            }
            if self.remove.contains(scalar) {
                return Err(format!(
                    "{} cannot be both removed and replaced",
                    format_code_point(*scalar)
                ));
            }
            if let Some(class) = self.removing_class(*scalar) {
                return Err(format!(
                    "{} cannot be replaced while class {class:?} is removed",
                    format_code_point(*scalar)
                ));
            }
            if self.remove.contains(target)
                || self.replacements.contains_key(target)
                || self.removing_class(*target).is_some()
            {
                return Err(format!(
                    "replacement target {} is also selected for removal or replacement",
                    format_code_point(*target)
                ));
            }
        }
        Ok(())
    }

    /// The selected class that can remove this scalar, alone or inside a sequence.
    fn removing_class(&self, scalar: u32) -> Option<&'static str> {
        let own_class = registry_entry(scalar).map(|entry| entry.class.as_str());
        let sequence_classes = index()
            .sequences
            .iter()
            .filter(|sequence| sequence.scalars.iter().any(|c| *c as u32 == scalar))
            .map(|sequence| sequence.entry.class.as_str());
        own_class
            .into_iter()
            .chain(sequence_classes)
            .find(|class| self.remove_classes.contains(*class))
    }

    fn removes_scalar(&self, scalar: u32, scalar_offset: usize) -> bool {
        self.remove.contains(&scalar)
            || normative_class(scalar, scalar_offset)
                .is_some_and(|class| self.remove_classes.contains(class))
    }

    fn removes_sequence(&self, sequence: &Sequence) -> bool {
        self.remove_classes.contains(&sequence.entry.class)
    }
}

/// Counts the scalars that still match a selector, plus one for each complete sequence of a selected class.
pub fn selected_count(text: &str, selectors: &TextSelectors) -> usize {
    let chars = text.chars().collect::<Vec<_>>();
    let scalars = chars
        .iter()
        .enumerate()
        .filter(|(offset, character)| {
            let scalar = **character as u32;
            selectors.removes_scalar(scalar, *offset)
                || selectors.replacements.contains_key(&scalar)
        })
        .count();
    let sequences = sequence_matches(&chars)
        .filter(|(_, sequence)| selectors.removes_sequence(sequence))
        .count();
    scalars + sequences
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextCleanResult {
    pub text: String,
    pub changed: bool,
    pub findings: Vec<Finding>,
    pub requested_actions: Vec<Action>,
    pub completed_actions: Vec<Action>,
}

fn context(chars: &[char], start: usize, length: usize) -> Context {
    let end = start + length;
    Context {
        before: chars[start.saturating_sub(32)..start].iter().collect(),
        character: chars[start..end].iter().collect(),
        after: chars[end..(end + 32).min(chars.len())].iter().collect(),
    }
}

fn input_over_limit() -> String {
    format!(
        "input contains more than {MAX_FINDINGS} supported Unicode findings; refusing an unbounded report"
    )
}

pub fn inspect_text(text: &str, include_context: bool) -> Result<Vec<Finding>, String> {
    let chars = text.chars().collect::<Vec<_>>();
    let mut sequences = sequence_matches(&chars).peekable();
    let mut findings = Vec::new();
    let mut line = 1usize;
    let mut column = 1usize;
    let mut previous_was_cr = false;

    for (scalar_offset, character) in chars.iter().copied().enumerate() {
        if previous_was_cr && character != '\n' {
            line += 1;
            column = 1;
        }
        if let Some((_, sequence)) = sequences.next_if(|(start, _)| *start == scalar_offset) {
            findings.push(Finding {
                context: include_context
                    .then(|| context(&chars, scalar_offset, sequence.scalars.len())),
                ..sequence.finding(scalar_offset, (line, column), "reported")
            });
        }
        let scalar = character as u32;
        if let Some(class) = normative_class(scalar, scalar_offset) {
            let entry = registry_entry(scalar).expect("classified scalars have registry entries");
            findings.push(Finding {
                carrier: "unicode".to_owned(),
                class: class.to_owned(),
                code_point: Some(entry.code_point.clone()),
                name: Some(entry.name.clone()),
                scalar_offset: Some(scalar_offset),
                line: Some(line),
                column: Some(column),
                byte_length: None,
                disposition: "reported".to_owned(),
                context: include_context.then(|| context(&chars, scalar_offset, 1)),
            });
        }
        if findings.len() > MAX_FINDINGS {
            return Err(input_over_limit());
        }

        match character {
            '\r' => {
                column += 1;
                previous_was_cr = true;
            }
            '\n' => {
                line += 1;
                column = 1;
                previous_was_cr = false;
            }
            _ => {
                column += 1;
                previous_was_cr = false;
            }
        }
    }
    Ok(findings)
}

fn scalar_positions(text: &str) -> Vec<(usize, usize)> {
    let mut positions = Vec::with_capacity(text.chars().count());
    let mut line = 1usize;
    let mut column = 1usize;
    let mut previous_was_cr = false;
    for character in text.chars() {
        if previous_was_cr && character != '\n' {
            line += 1;
            column = 1;
        }
        positions.push((line, column));
        match character {
            '\r' => {
                column += 1;
                previous_was_cr = true;
            }
            '\n' => {
                line += 1;
                column = 1;
                previous_was_cr = false;
            }
            _ => {
                column += 1;
                previous_was_cr = false;
            }
        }
    }
    positions
}

/// The sequences an edit removes, keyed by the offset of their first scalar, and a flag for each scalar inside one.
///
/// A sequence that is complete in the input goes whole, whatever else is selected. Removals can also bring the parts of another one together, so the offsets of kept sequence scalars go on a stack and its top is compared after each push. Every offset is pushed and popped at most once.
fn removed_sequences(
    chars: &[char],
    selectors: &TextSelectors,
) -> (BTreeMap<usize, &'static Sequence>, Vec<bool>) {
    let mut starts = BTreeMap::new();
    let mut inside = vec![false; chars.len()];
    let selected = index()
        .sequences
        .iter()
        .filter(|sequence| selectors.removes_sequence(sequence))
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return (starts, inside);
    }
    let mut complete = sequence_matches(chars)
        .filter(|(_, sequence)| selectors.removes_sequence(sequence))
        .peekable();
    let mut kept = Vec::new();
    for (offset, character) in chars.iter().enumerate() {
        if let Some((start, sequence)) = complete.next_if(|(start, _)| *start == offset) {
            starts.insert(start, sequence);
            inside[start..start + sequence.scalars.len()].fill(true);
        }
        if inside[offset] || selectors.removes_scalar(*character as u32, offset) {
            continue;
        }
        if !selected
            .iter()
            .any(|sequence| sequence.scalars.contains(character))
        {
            kept.clear();
            continue;
        }
        kept.push(offset);
        let formed = selected.iter().find(|sequence| {
            kept.len() >= sequence.scalars.len()
                && kept
                    .iter()
                    .rev()
                    .zip(sequence.scalars.iter().rev())
                    .all(|(offset, scalar)| chars[*offset] == *scalar)
        });
        if let Some(sequence) = formed {
            let members = kept.split_off(kept.len() - sequence.scalars.len());
            starts.insert(members[0], sequence);
            for member in members {
                inside[member] = true;
            }
        }
    }
    (starts, inside)
}

pub fn clean_text(text: &str, selectors: &TextSelectors) -> Result<TextCleanResult, String> {
    selectors.validate()?;
    let chars = text.chars().collect::<Vec<_>>();
    // U+034F and sequences came with registry v2. This count leaves them out so that selectors from registry v1 accept the same inputs as before. The limit on the edit's own findings still covers them.
    let registered = chars
        .iter()
        .enumerate()
        .filter_map(|(offset, character)| normative_class(*character as u32, offset))
        .filter(|class| *class != "grapheme-joiner")
        .count();
    if registered > MAX_FINDINGS {
        return Err(input_over_limit());
    }
    let all_positions = scalar_positions(text);
    let (sequences, in_sequence) = removed_sequences(&chars, selectors);
    let mut sequences = sequences.into_iter().peekable();

    let mut remove_matches = selectors
        .remove
        .iter()
        .map(|scalar| (*scalar, 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut class_matches = selectors
        .remove_classes
        .iter()
        .map(|class| (class.clone(), 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut replace_matches = selectors
        .replacements
        .keys()
        .map(|scalar| (*scalar, 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut findings = Vec::new();
    let mut output = String::with_capacity(text.len());

    for (scalar_offset, character) in chars.iter().copied().enumerate() {
        if let Some((_, sequence)) = sequences.next_if(|(start, _)| *start == scalar_offset) {
            *class_matches
                .get_mut(&sequence.entry.class)
                .expect("selector was initialised") += 1;
            findings.push(sequence.finding(scalar_offset, all_positions[scalar_offset], "removed"));
        }
        let scalar = character as u32;
        let class = normative_class(scalar, scalar_offset);
        let replacement = selectors.replacements.get(&scalar).copied();
        let remove_explicitly = selectors.remove.contains(&scalar);
        let remove_by_class = class.is_some_and(|id| selectors.remove_classes.contains(id));
        let disposition = if remove_explicitly || remove_by_class || in_sequence[scalar_offset] {
            if remove_explicitly {
                *remove_matches
                    .get_mut(&scalar)
                    .expect("selector was initialised") += 1;
            }
            if let Some(id) = class
                && remove_by_class
            {
                *class_matches.get_mut(id).expect("selector was initialised") += 1;
            }
            "removed"
        } else if let Some(target) = replacement {
            *replace_matches
                .get_mut(&scalar)
                .expect("selector was initialised") += 1;
            output.push(char::from_u32(target).expect("validated replacement scalar"));
            "replaced"
        } else {
            output.push(character);
            "preserved"
        };

        if disposition != "preserved" {
            findings.push(Finding {
                carrier: "unicode".to_owned(),
                class: class.unwrap_or("explicit-code-point").to_owned(),
                code_point: Some(format_code_point(scalar)),
                name: registry_entry(scalar).map(|entry| entry.name.clone()),
                scalar_offset: Some(scalar_offset),
                line: Some(all_positions[scalar_offset].0),
                column: Some(all_positions[scalar_offset].1),
                byte_length: None,
                disposition: disposition.to_owned(),
                context: None,
            });
            if findings.len() > MAX_FINDINGS {
                return Err(format!(
                    "selection gives more than {MAX_FINDINGS} Unicode findings; split the input or narrow the selectors"
                ));
            }
        }
    }

    let requested_actions = actions(&remove_matches, &class_matches, &replace_matches, selectors);
    let completed_actions = requested_actions
        .iter()
        .filter(|action| action.matches > 0)
        .cloned()
        .collect();
    let changed = output != text;
    Ok(TextCleanResult {
        text: output,
        changed,
        findings,
        requested_actions,
        completed_actions,
    })
}

fn actions(
    remove_matches: &BTreeMap<u32, usize>,
    class_matches: &BTreeMap<String, usize>,
    replace_matches: &BTreeMap<u32, usize>,
    selectors: &TextSelectors,
) -> Vec<Action> {
    let mut actions = Vec::new();
    for (scalar, matches) in remove_matches {
        actions.push(Action {
            action: "remove-code-point".to_owned(),
            selector: format_code_point(*scalar),
            replacement: None,
            matches: *matches,
        });
    }
    for (class, matches) in class_matches {
        actions.push(Action {
            action: "remove-class".to_owned(),
            selector: class.clone(),
            replacement: None,
            matches: *matches,
        });
    }
    for (scalar, matches) in replace_matches {
        actions.push(Action {
            action: "replace-code-point".to_owned(),
            selector: format_code_point(*scalar),
            replacement: selectors
                .replacements
                .get(scalar)
                .map(|target| format_code_point(*target)),
            matches: *matches,
        });
    }
    actions
}
