//! Educational scoring for a fixed profile of OpenAI's public textGrain reference.
//!
//! This module reproduces the detection arithmetic of one pinned file, with the key that file uses in its own tests. It does not implement OpenAI's production detector, a detector threshold or an authorship decision.

use std::collections::HashSet;
use std::f64::consts::LN_10;
use std::fmt;
use std::iter;
use std::marker::PhantomData;
use std::path::Path;

use serde::de::value::MapAccessDeserializer;
use serde::de::{IntoDeserializer, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::synthid::{
    ProfileReference, ScoreStatus, TOKEN_LIMIT, deserialize_required_option, is_lower_hex_sha256,
    read_trace, sha256,
};

pub const PROFILE_ID: &str = "declawd.textgrain-profile/v1";
pub const PROFILE_SHA256: &str = "edbaf3195cc25ae75aa09589ac0bf95a632e869db11747f7de2db20697a1c441";
pub const TRACE_SCHEMA: &str = "declawd.textgrain-trace/v1";
pub const SCORE_SCHEMA: &str = "declawd.textgrain-score/v1";
pub const KEY: [u8; 32] = [
    0x45, 0x47, 0x77, 0x58, 0x5d, 0x65, 0xc2, 0x6f, 0xa1, 0x4d, 0x56, 0x0b, 0x51, 0x23, 0xe4, 0xaa,
    0x90, 0xed, 0xd3, 0x03, 0xb9, 0x6d, 0x4a, 0x8d, 0x4a, 0xd2, 0x45, 0x7a, 0xf3, 0x19, 0x33, 0x83,
];
pub const WINDOW: usize = 3;
pub const BLOCKS: u64 = 32;
pub const COLUMN: u64 = 0;

const PARTITION_DOMAIN: &[u8] = b"tg/block/blake3/v1\0";
const SCORE_DOMAIN: &[u8] = b"tg/table/blake3/v1\0";
const MAX_POSITIONS: u64 = (TOKEN_LIMIT - WINDOW) as u64;
const WARNINGS: [&str; 3] = [
    "public-reference-key-only",
    "tail-probability-averages-over-random-keys",
    "no-detector-threshold-or-authorship-verdict",
];

#[derive(Debug, Error)]
pub enum TextGrainError {
    #[error("{0}")]
    Input(String),
    #[error("{0}")]
    ExpectedMismatch(String),
}

impl TextGrainError {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Input(_) => 2,
            Self::ExpectedMismatch(_) => 3,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextGrainTrace {
    pub schema: String,
    pub trace_id: String,
    #[serde(deserialize_with = "deserialize_object")]
    pub profile: ProfileReference,
    pub sequence_role: String,
    #[serde(deserialize_with = "deserialize_object")]
    pub tokenizer: TokenizerReference,
    pub token_ids: Vec<u32>,
    #[serde(default, deserialize_with = "deserialize_expected")]
    pub expected: Option<Score>,
}

fn deserialize_expected<'de, D>(deserializer: D) -> Result<Option<Score>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_object(deserializer).map(Some)
}

/// Refuses the array that a derived struct also reads, one item per field in declared order.
fn deserialize_object<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct ObjectVisitor<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("a JSON object")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_map(ObjectVisitor(PhantomData))
}

/// Refuses the object `{"scored": null}` that a derived enum also reads.
fn deserialize_status<'de, D>(deserializer: D) -> Result<ScoreStatus, D::Error>
where
    D: Deserializer<'de>,
{
    ScoreStatus::deserialize(String::deserialize(deserializer)?.into_deserializer())
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenizerReference {
    pub model_id: String,
    pub revision: String,
}

/// The derived part of a report, which is also the shape of a trace's `expected` object.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Score {
    #[serde(deserialize_with = "deserialize_status")]
    pub status: ScoreStatus,
    pub token_count: u64,
    pub candidate_position_count: u64,
    pub repeated_context_count: u64,
    pub scored_position_count: u64,
    #[serde(deserialize_with = "deserialize_object")]
    pub blocks: WordDigest,
    #[serde(deserialize_with = "deserialize_object")]
    pub score_words: WordDigest,
    #[serde(deserialize_with = "deserialize_required_option")]
    pub score_sum: Option<String>,
    #[serde(deserialize_with = "deserialize_required_option")]
    pub mean_score: Option<String>,
    #[serde(deserialize_with = "deserialize_required_option")]
    pub tail_probability: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WordDigest {
    pub count: u64,
    pub byte_length: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScoreReport {
    pub schema: &'static str,
    pub trace_id: String,
    pub profile: ProfileReference,
    pub trace_sha256: String,
    #[serde(flatten)]
    pub score: Score,
    pub warnings: [&'static str; 3],
}

pub fn score_trace_file(path: &Path) -> Result<ScoreReport, TextGrainError> {
    let bytes = read_trace(path).map_err(|error| TextGrainError::Input(error.to_string()))?;
    let trace = parse_trace(&bytes)
        .map_err(|error| TextGrainError::Input(format!("invalid trace JSON: {error}")))?;
    let report = score_trace(&trace, &bytes)?;
    if trace
        .expected
        .is_some_and(|expected| expected != report.score)
    {
        return Err(TextGrainError::ExpectedMismatch(
            "trace expected result does not match the computed score".to_owned(),
        ));
    }
    Ok(report)
}

fn parse_trace(bytes: &[u8]) -> Result<TextGrainTrace, serde_json::Error> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let trace = deserialize_object(&mut deserializer)?;
    deserializer.end()?;
    Ok(trace)
}

pub fn score_trace(
    trace: &TextGrainTrace,
    source_bytes: &[u8],
) -> Result<ScoreReport, TextGrainError> {
    validate_trace(trace)?;
    let token_count = trace.token_ids.len();
    let replay = replay(&trace.token_ids, &KEY, WINDOW, BLOCKS, COLUMN);
    let scored = replay.score_words.len() as u64;
    let total = compensated_sum(replay.score_words.iter().copied().map(position_score));
    let status = if scored == 0 {
        ScoreStatus::InsufficientData
    } else {
        ScoreStatus::Scored
    };
    Ok(ScoreReport {
        schema: SCORE_SCHEMA,
        trace_id: trace.trace_id.clone(),
        profile: trace.profile.clone(),
        trace_sha256: sha256(source_bytes),
        score: Score {
            status,
            token_count: token_count as u64,
            candidate_position_count: token_count.saturating_sub(WINDOW) as u64,
            repeated_context_count: replay.repeated_context_count,
            scored_position_count: scored,
            blocks: word_digest(&replay.block_ids),
            score_words: word_digest(&replay.score_words),
            score_sum: (scored > 0).then(|| format!("{total:.6}")),
            mean_score: (scored > 0).then(|| format!("{:.6}", total / scored as f64)),
            tail_probability: (scored > 0).then(|| six_digits(ln_gamma_tail(scored, total))),
        },
        warnings: WARNINGS,
    })
}

fn validate_trace(trace: &TextGrainTrace) -> Result<(), TextGrainError> {
    if trace.schema != TRACE_SCHEMA {
        return Err(TextGrainError::Input(format!(
            "unsupported trace schema {:?}, expected {TRACE_SCHEMA}",
            trace.schema
        )));
    }
    if trace.profile.id != PROFILE_ID || trace.profile.file_sha256 != PROFILE_SHA256 {
        return Err(TextGrainError::Input(format!(
            "unsupported textGrain profile reference, expected {PROFILE_ID} at {PROFILE_SHA256}"
        )));
    }
    if trace.sequence_role != "generated_output_only" {
        return Err(TextGrainError::Input(
            "sequence_role must be generated_output_only".to_owned(),
        ));
    }
    if !(1..=128).contains(&trace.trace_id.len())
        || !trace
            .trace_id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(TextGrainError::Input(
            "trace_id must contain 1 to 128 lowercase ASCII letters, digits or hyphens".to_owned(),
        ));
    }
    if [&trace.tokenizer.model_id, &trace.tokenizer.revision]
        .iter()
        .any(|value| !(1..=256).contains(&value.chars().count()))
    {
        return Err(TextGrainError::Input(
            "tokenizer model_id and revision must contain 1 to 256 characters".to_owned(),
        ));
    }
    if let Some(expected) = &trace.expected {
        validate_expected(expected)?;
    }
    if trace.token_ids.len() > TOKEN_LIMIT {
        return Err(TextGrainError::Input(format!(
            "trace has more than {TOKEN_LIMIT} token IDs"
        )));
    }
    Ok(())
}

fn validate_expected(expected: &Score) -> Result<(), TextGrainError> {
    let invalid = |detail: &str| {
        Err(TextGrainError::Input(format!(
            "trace expected result does not match the v1 expected-result schema: {detail}"
        )))
    };
    if expected.token_count > TOKEN_LIMIT as u64 {
        return invalid("token_count is out of range");
    }
    if expected.candidate_position_count > MAX_POSITIONS
        || expected.repeated_context_count > MAX_POSITIONS
        || expected.scored_position_count > MAX_POSITIONS
    {
        return invalid("position count is out of range");
    }
    for digest in [&expected.blocks, &expected.score_words] {
        if digest.count > MAX_POSITIONS
            || digest.byte_length > 4 * MAX_POSITIONS
            || !is_lower_hex_sha256(&digest.sha256)
        {
            return invalid("invalid blocks or score_words digest");
        }
    }
    let decimals = (
        expected.score_sum.as_deref(),
        expected.mean_score.as_deref(),
        expected.tail_probability.as_deref(),
    );
    match (expected.status, expected.scored_position_count, decimals) {
        (ScoreStatus::InsufficientData, 0, (None, None, None)) => Ok(()),
        (ScoreStatus::InsufficientData, _, _) => {
            invalid("insufficient_data requires zero scored positions and null decimals")
        }
        (ScoreStatus::Scored, 1.., (Some(sum), Some(mean), Some(tail))) => {
            if is_decimal(sum, 7, 6) && is_decimal(mean, 2, 6) && is_tail_probability(tail) {
                Ok(())
            } else {
                invalid("invalid score_sum, mean_score or tail_probability")
            }
        }
        (ScoreStatus::Scored, _, _) => {
            invalid("scored requires a positive scored_position_count and all three decimals")
        }
    }
}

fn is_decimal(value: &str, max_integer_digits: usize, places: usize) -> bool {
    value.split_once('.').is_some_and(|(integer, fraction)| {
        (1..=max_integer_digits).contains(&integer.len())
            && (integer == "0" || !integer.starts_with('0'))
            && fraction.len() == places
            && integer
                .bytes()
                .chain(fraction.bytes())
                .all(|byte| byte.is_ascii_digit())
    })
}

fn is_tail_probability(value: &str) -> bool {
    value == "1.00000e0"
        || value.split_once("e-").is_some_and(|(mantissa, exponent)| {
            is_decimal(mantissa, 1, 5)
                && !mantissa.starts_with('0')
                && (1..=6).contains(&exponent.len())
                && !exponent.starts_with('0')
                && exponent.bytes().all(|byte| byte.is_ascii_digit())
        })
}

#[derive(Default)]
struct Replay {
    repeated_context_count: u64,
    block_ids: Vec<u32>,
    score_words: Vec<u32>,
}

fn replay(tokens: &[u32], key: &[u8; 32], window: usize, blocks: u64, column: u64) -> Replay {
    let mut replay = Replay::default();
    let mut seen = HashSet::new();
    for run in tokens.windows(window + 1) {
        let (context, token) = (&run[..window], run[window]);
        if !seen.insert(context) {
            replay.repeated_context_count += 1;
            continue;
        }
        let block = block_id(key, context, token, blocks);
        replay.block_ids.push(block);
        replay
            .score_words
            .push(score_word(key, context, block, blocks, column));
    }
    replay
}

fn stream_word(key: &[u8; 32], domain: &[u8], context: &[u32], index: u64) -> u32 {
    let mut hasher = blake3::Hasher::new_keyed(key);
    hasher.update(domain);
    for token in context {
        hasher.update(&token.to_le_bytes());
    }
    let mut stream = hasher.finalize_xof();
    stream.set_position(4 * index);
    let mut word = [0; 4];
    stream.fill(&mut word);
    u32::from_le_bytes(word)
}

fn block_id(key: &[u8; 32], context: &[u32], token: u32, blocks: u64) -> u32 {
    // At most 2^32 blocks, so the mask fits the word.
    stream_word(key, PARTITION_DOMAIN, context, u64::from(token)) & (blocks - 1) as u32
}

fn score_word(key: &[u8; 32], context: &[u32], block: u32, blocks: u64, column: u64) -> u32 {
    stream_word(
        key,
        SCORE_DOMAIN,
        context,
        blocks * column + u64::from(block),
    )
}

fn position_score(word: u32) -> f64 {
    -(-((f64::from(word) + 0.5) / 4_294_967_296.0)).ln_1p()
}

/// Neumaier's sum. The Python reference adds in the same order, so both print the same digits.
fn compensated_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut total = 0.0_f64;
    let mut lost = 0.0;
    for value in values {
        let following = total + value;
        lost += if total.abs() >= value.abs() {
            (total - following) + value
        } else {
            (value - following) + total
        };
        total = following;
    }
    total + lost
}

/// Returns ln(exp(-T) * T^j / j!).
fn ln_poisson_term(count: u64, total: f64) -> f64 {
    let factors = (1..=count).map(|divisor| (total / divisor as f64).ln());
    compensated_sum(iter::once(-total).chain(factors))
}

/// Returns ln(exp(-T) * sum(T^j / j!, j = 0..n-1)) for a positive T.
fn ln_gamma_tail(scored: u64, total: f64) -> f64 {
    let mut series = 1.0;
    let mut term = 1.0;
    if total >= scored as f64 {
        for count in (1..scored).rev() {
            term *= count as f64 / total;
            if series + term == series {
                break;
            }
            series += term;
        }
        return ln_poisson_term(scored - 1, total) + series.ln();
    }
    let mut count = scored;
    loop {
        count += 1;
        term *= total / count as f64;
        if series + term == series {
            break;
        }
        series += term;
    }
    (-(ln_poisson_term(scored, total).exp() * series)).ln_1p()
}

/// Writes exp(ln_value) with six significant digits, including values far below the binary64 range.
fn six_digits(ln_value: f64) -> String {
    let mut exponent = (ln_value / LN_10).floor() as i64;
    let mut mantissa = format!("{:.5}", (ln_value - exponent as f64 * LN_10).exp());
    if mantissa == "10.00000" {
        mantissa = "1.00000".to_owned();
        exponent += 1;
    }
    format!("{mantissa}e{exponent}")
}

fn word_digest(words: &[u32]) -> WordDigest {
    let packed = words
        .iter()
        .flat_map(|word| word.to_le_bytes())
        .collect::<Vec<_>>();
    WordDigest {
        count: words.len() as u64,
        byte_length: packed.len() as u64,
        sha256: sha256(&packed),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn published(rows: &str) -> Vec<Value> {
        let document: Value = serde_json::from_str(include_str!(
            "../fixtures/textgrain/published-values-v1.json"
        ))
        .unwrap();
        assert_eq!(document["key_hex"], hex::encode(KEY));
        document[rows].as_array().unwrap().clone()
    }

    fn integer(value: &Value) -> u64 {
        value.as_u64().unwrap()
    }

    fn context(row: &Value) -> Vec<u32> {
        serde_json::from_value(row["context"].clone()).unwrap()
    }

    #[test]
    fn published_positions_are_reproduced() {
        let rows = published("column_zero_positions");
        assert_eq!(rows.len(), 11);
        for row in rows {
            let mut tokens = context(&row);
            assert_eq!(tokens.len() as u64, integer(&row["window"]));
            tokens.push(integer(&row["token"]) as u32);
            let replay = replay(&tokens, &KEY, tokens.len() - 1, integer(&row["blocks"]), 0);
            assert_eq!(replay.repeated_context_count, 0);
            assert_eq!(replay.block_ids, [integer(&row["block"]) as u32], "{row}");
            assert_eq!(
                replay.score_words,
                [integer(&row["score_word"]) as u32],
                "{row}"
            );
        }
    }

    #[test]
    fn published_score_words_are_reproduced() {
        let rows = published("score_words");
        assert_eq!(rows.len(), 6);
        for row in rows {
            let word = score_word(
                &KEY,
                &context(&row),
                integer(&row["block"]) as u32,
                integer(&row["blocks"]),
                integer(&row["column"]),
            );
            assert_eq!(u64::from(word), integer(&row["score_word"]), "{row}");
        }
    }

    #[test]
    fn the_smallest_and_largest_words_have_finite_scores() {
        assert!((position_score(0) - 2f64.powi(-33)).abs() < 1e-19);
        assert!((position_score(u32::MAX) - 33.0 * 2f64.ln()).abs() < 1e-14);
    }

    #[test]
    fn published_tail_probabilities_are_reproduced() {
        let rows = published("tail_probabilities");
        assert_eq!(rows.len(), 3);
        for row in rows {
            let tail = ln_gamma_tail(
                integer(&row["scored_position_count"]),
                row["score_sum"].as_f64().unwrap(),
            )
            .exp();
            let difference = tail - row["tail_probability"].as_f64().unwrap();
            assert!(difference.abs() < 1e-10, "{row}: {tail}");
        }
    }

    // The strings come from the same formula in 60-digit decimal arithmetic.
    #[test]
    fn tails_keep_six_digits_at_the_input_limits() {
        for (scored, total, expected) in [
            (1, 1e-9, "1.00000e0"),
            (1, 22.87, "1.16865e-10"),
            (1_000, 999.9999, "4.95796e-1"),
            (1_000, 1_000.0, "4.95795e-1"),
            (99_997, 98_000.0, "1.00000e0"),
            (99_997, 99_996.9, "4.99706e-1"),
            (99_997, 99_997.0, "4.99579e-1"),
            (99_997, 120_000.0, "6.26731e-771"),
            (99_997, 2_287_308.9, "9.53880e-814013"),
        ] {
            assert_eq!(six_digits(ln_gamma_tail(scored, total)), expected);
        }
    }

    #[test]
    fn rounding_up_to_ten_moves_the_exponent() {
        assert_eq!(six_digits(-0.0), "1.00000e0");
        assert_eq!(six_digits(-1e-20), "1.00000e0");
        assert_eq!(six_digits(0.099_999_999_f64.ln()), "1.00000e-1");
        assert_eq!(six_digits(0.099_999_f64.ln()), "9.99990e-2");
    }

    #[test]
    fn compensated_sum_keeps_what_plain_addition_loses() {
        assert_eq!(compensated_sum([1.0, 1e100, 1.0, -1e100]), 2.0);
        assert_eq!(compensated_sum([]), 0.0);
    }
}
