use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, ErrorKind, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use declawd::synthid::{ScoreReport, SynthIdError, score_trace_file};
use declawd::textgrain::{self, TextGrainError};
use declawd::unicode::parse_code_point;
use declawd::{
    Report, TextSelectors, ToolError, clean_c2pa_file, clean_text_file, inspect_file,
    inspect_stdin, to_sarif,
};

#[derive(Debug, Parser)]
#[command(
    name = "declawd",
    version,
    about = "Inspect known carriers and reproduce fixed public scoring for education",
    long_about = "Inspect and selectively remove known Unicode and embedded C2PA carriers, or reproduce fixed public SynthID-Text and textGrain teaching scores from token IDs.\n\nThis tool does not detect or certify removal of Claude's watermark. A finding or score is not evidence that AI was involved."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Inspect UTF-8 text, PNG or JPEG without changing it.
    Inspect(InspectArgs),
    /// Create a new output after an explicit, verified transformation.
    Clean(CleanArgs),
    /// Run fixed-data educational laboratories; never emits an authorship verdict.
    Lab(LabArgs),
}

#[derive(Debug, Args)]
struct InspectArgs {
    /// UTF-8 text, PNG or JPEG file to inspect, or - to read standard input.
    file: PathBuf,
    /// Emit the versioned JSON report rather than the human summary.
    #[arg(long, conflicts_with = "sarif")]
    json: bool,
    /// Emit a SARIF 2.1.0 run rather than the human summary.
    #[arg(long)]
    sarif: bool,
    /// The location recorded in SARIF output. Defaults to the file, or - for standard input.
    #[arg(long, value_name = "URI", requires = "sarif")]
    sarif_uri: Option<String>,
    /// Include up to 32 Unicode scalars of source context on either side.
    #[arg(long)]
    include_context: bool,
    /// Return zero even when supported carriers are found.
    #[arg(long)]
    exit_zero: bool,
}

#[derive(Debug, Args)]
struct CleanArgs {
    #[command(subcommand)]
    command: CleanCommand,
}

#[derive(Debug, Subcommand)]
enum CleanCommand {
    /// Selectively remove or replace Unicode scalars in UTF-8 text.
    Text(CleanTextArgs),
    /// Remove only an embedded C2PA/JUMBF store from PNG or JPEG.
    C2pa(CleanC2paArgs),
}

#[derive(Debug, Args)]
struct LabArgs {
    #[command(subcommand)]
    command: LabCommand,
}

#[derive(Debug, Subcommand)]
enum LabCommand {
    /// Reproduce the public SynthID-Text teaching profile.
    Synthid(SynthIdArgs),
    /// Reproduce the public textGrain teaching profile. It cannot check text from ChatGPT.
    Textgrain(TextGrainArgs),
}

#[derive(Debug, Args)]
struct SynthIdArgs {
    #[command(subcommand)]
    command: SynthIdCommand,
}

#[derive(Debug, Subcommand)]
enum SynthIdCommand {
    /// Score a token-ID trace against the fixed public profile.
    Score(SynthIdScoreArgs),
}

#[derive(Debug, Args)]
struct SynthIdScoreArgs {
    /// JSON token trace. Prose input is not accepted.
    trace: PathBuf,
    /// Emit the versioned JSON report rather than the human summary.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct TextGrainArgs {
    #[command(subcommand)]
    command: TextGrainCommand,
}

#[derive(Debug, Subcommand)]
enum TextGrainCommand {
    /// Score a token-ID trace against the fixed public profile.
    Score(TextGrainScoreArgs),
}

#[derive(Debug, Args)]
struct TextGrainScoreArgs {
    /// JSON token trace. Prose input is not accepted.
    trace: PathBuf,
    /// Emit the versioned JSON report rather than the human summary.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct CleanTextArgs {
    /// UTF-8 input file. UTF-16 with a BOM and invalid UTF-8 are refused.
    input: PathBuf,
    /// New output path. Existing files are never overwritten.
    #[arg(long, short)]
    output: PathBuf,
    /// Remove this exact scalar, for example U+200B. Repeatable.
    #[arg(long, value_name = "U+XXXX")]
    remove: Vec<String>,
    /// Remove a named registry class. Repeatable; `bom` is not selectable.
    #[arg(long, value_name = "CLASS")]
    remove_class: Vec<String>,
    /// Replace one scalar with another, for example U+202F=U+0020. Repeatable.
    #[arg(long, value_name = "U+XXXX=U+YYYY")]
    replace: Vec<String>,
    /// Write a byte-identical output when no requested target is found.
    #[arg(long)]
    allow_empty: bool,
    /// Emit the versioned JSON report rather than the human summary.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct CleanC2paArgs {
    /// PNG or JPEG input identified by file signature.
    input: PathBuf,
    /// New output path. Existing files are never overwritten.
    #[arg(long, short)]
    output: PathBuf,
    /// Write a byte-identical output when no embedded C2PA store is found.
    #[arg(long)]
    allow_empty: bool,
    /// Emit the versioned JSON report rather than the human summary.
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    let cli = Cli::try_parse().unwrap_or_else(|error| exit_with_usage(error));
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let message = escape_for_terminal(&error.to_string());
            let _ = writeln!(io::stderr(), "declawd: {message}");
            ExitCode::from(error.exit_code() as u8)
        }
    }
}

fn run(cli: Cli) -> Result<u8, ToolError> {
    match cli.command {
        Command::Inspect(args) => {
            // A single hyphen is the conventional name for standard input, and
            // a file really called - can still be reached as ./- .
            let from_stdin = args.file.as_os_str() == "-";
            let report = if from_stdin {
                inspect_stdin(args.include_context)?
            } else {
                inspect_file(&args.file, args.include_context)?
            };
            let findings = report.findings.len();
            if args.sarif {
                let uri = args
                    .sarif_uri
                    .clone()
                    .unwrap_or_else(|| declawd::sarif::path_uri(&args.file));
                print_sarif(&report, &uri)?;
            } else {
                print_report(&report, args.json)?;
            }
            Ok(if findings > 0 && !args.exit_zero {
                1
            } else {
                0
            })
        }
        Command::Clean(args) => match args.command {
            CleanCommand::Text(args) => {
                let selectors = parse_selectors(args.remove, args.remove_class, args.replace)?;
                let report =
                    clean_text_file(&args.input, &args.output, &selectors, args.allow_empty)?;
                print_report(&report, args.json)?;
                Ok(0)
            }
            CleanCommand::C2pa(args) => {
                let report = clean_c2pa_file(&args.input, &args.output, args.allow_empty)?;
                print_report(&report, args.json)?;
                Ok(0)
            }
        },
        Command::Lab(args) => match args.command {
            LabCommand::Synthid(args) => match args.command {
                SynthIdCommand::Score(args) => {
                    let report = score_trace_file(&args.trace).map_err(map_synthid_error)?;
                    print_synthid_report(&report, args.json)?;
                    Ok(0)
                }
            },
            LabCommand::Textgrain(args) => match args.command {
                TextGrainCommand::Score(args) => {
                    let report =
                        textgrain::score_trace_file(&args.trace).map_err(map_textgrain_error)?;
                    print_textgrain_report(&report, args.json)?;
                    Ok(0)
                }
            },
        },
    }
}

fn map_synthid_error(error: SynthIdError) -> ToolError {
    match error {
        SynthIdError::Input(message) => ToolError::Input(message),
        SynthIdError::ExpectedMismatch(message) => ToolError::Verification(message),
    }
}

fn print_synthid_report(report: &ScoreReport, json: bool) -> Result<(), ToolError> {
    if json {
        let rendered = serde_json::to_string_pretty(report).map_err(|error| {
            ToolError::Verification(format!("cannot render SynthID JSON report: {error}"))
        })?;
        return print_json(rendered);
    }
    print(|out| {
        writeln!(
            out,
            "Profile: {} ({})",
            report.profile.id, report.profile.file_sha256
        )?;
        writeln!(out, "Status: {:?}", report.status)?;
        writeln!(out, "Tokens: {}", report.token_count)?;
        writeln!(
            out,
            "Candidate contexts: {}",
            report.candidate_context_count
        )?;
        writeln!(out, "Valid contexts: {}", report.valid_context_count)?;
        for (label, score) in [
            ("Raw mean", &report.raw_score),
            ("Weighted mean", &report.weighted_score),
        ] {
            if let Some(score) = score {
                writeln!(
                    out,
                    "{label}: {} ({}/{})",
                    score.decimal, score.numerator, score.denominator
                )?;
            } else {
                writeln!(out, "{label}: insufficient data")?;
            }
        }
        writeln!(
            out,
            "Scope: educational public reference profile; not Anthropic's production watermark."
        )?;
        writeln!(
            out,
            "No detector threshold or authorship verdict is applied."
        )
    })
}

fn map_textgrain_error(error: TextGrainError) -> ToolError {
    match error {
        TextGrainError::Input(message) => ToolError::Input(message),
        TextGrainError::ExpectedMismatch(message) => ToolError::Verification(message),
    }
}

fn print_textgrain_report(report: &textgrain::ScoreReport, json: bool) -> Result<(), ToolError> {
    if json {
        let rendered = serde_json::to_string_pretty(report).map_err(|error| {
            ToolError::Verification(format!("cannot render textGrain JSON report: {error}"))
        })?;
        return print_json(rendered);
    }
    let score = &report.score;
    print(|out| {
        writeln!(
            out,
            "Profile: {} ({})",
            report.profile.id, report.profile.file_sha256
        )?;
        writeln!(out, "Status: {:?}", score.status)?;
        writeln!(out, "Tokens: {}", score.token_count)?;
        writeln!(
            out,
            "Candidate positions: {}",
            score.candidate_position_count
        )?;
        writeln!(out, "Repeated contexts: {}", score.repeated_context_count)?;
        writeln!(out, "Scored positions: {}", score.scored_position_count)?;
        for (label, value) in [
            ("Score sum", &score.score_sum),
            ("Mean score", &score.mean_score),
            ("Tail probability", &score.tail_probability),
        ] {
            let value = value.as_deref().unwrap_or("insufficient data");
            writeln!(out, "{label}: {value}")?;
        }
        writeln!(
            out,
            "Scope: teaching profile with a public test key. It cannot check text from ChatGPT."
        )?;
        writeln!(
            out,
            "The mean score averages 1 without the mark. The tail probability averages over keys."
        )?;
        writeln!(
            out,
            "No detector threshold or authorship verdict is applied."
        )
    })
}

fn parse_selectors(
    remove: Vec<String>,
    remove_class: Vec<String>,
    replace: Vec<String>,
) -> Result<TextSelectors, ToolError> {
    let remove = remove
        .iter()
        .map(|value| parse_code_point(value).map_err(ToolError::Usage))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let remove_classes = remove_class.into_iter().collect::<BTreeSet<_>>();
    let mut replacements = BTreeMap::new();
    for value in replace {
        let Some((from, to)) = value.split_once('=') else {
            return Err(ToolError::Usage(format!(
                "expected U+XXXX=U+YYYY, got {value:?}"
            )));
        };
        if to.contains('=') {
            return Err(ToolError::Usage(format!(
                "expected U+XXXX=U+YYYY, got {value:?}"
            )));
        }
        let from = parse_code_point(from).map_err(ToolError::Usage)?;
        let to = parse_code_point(to).map_err(ToolError::Usage)?;
        if let Some(previous) = replacements.insert(from, to)
            && previous != to
        {
            return Err(ToolError::Usage(format!(
                "{} has conflicting replacement targets",
                declawd::unicode::format_code_point(from)
            )));
        }
    }
    let selectors = TextSelectors {
        remove,
        remove_classes,
        replacements,
    };
    selectors.validate().map_err(ToolError::Usage)?;
    Ok(selectors)
}

fn print_sarif(report: &Report, uri: &str) -> Result<(), ToolError> {
    let rendered = serde_json::to_string_pretty(&to_sarif(report, uri))
        .map_err(|error| ToolError::Verification(format!("cannot render SARIF: {error}")))?;
    print_json(rendered)
}

fn print_report(report: &Report, json: bool) -> Result<(), ToolError> {
    if json {
        let mut rendered = serde_json::to_string_pretty(report).map_err(|error| {
            ToolError::Verification(format!("cannot render JSON report: {error}"))
        })?;
        escape_registered_controls(&mut rendered);
        return print_json(rendered);
    }
    print(|out| {
        writeln!(out, "Operation: {}", report.operation)?;
        writeln!(
            out,
            "Input: {} bytes, SHA-256 {}",
            report.input.byte_length, report.input.sha256
        )?;
        writeln!(out, "Supported findings: {}", report.findings.len())?;
        if let Some(output) = &report.output {
            writeln!(
                out,
                "Output: {} bytes, SHA-256 {}",
                output.byte_length, output.sha256
            )?;
        } else if report.operation.starts_with("clean-") {
            writeln!(out, "Output: none")?;
        }
        writeln!(out, "Changed: {}", report.changed)?;
        for finding in &report.findings {
            let label = finding.code_point.as_ref().or(finding.name.as_ref());
            match (label, finding.scalar_offset) {
                (Some(label), Some(offset)) => writeln!(
                    out,
                    "- {} {} at scalar {} (line {}, column {}): {}",
                    finding.class,
                    label,
                    offset,
                    finding.line.unwrap_or(0),
                    finding.column.unwrap_or(0),
                    finding.disposition
                )?,
                _ => writeln!(out, "- {}: {}", finding.class, finding.disposition)?,
            }
        }
        for channel in &report.untested_channels {
            writeln!(out, "Not tested: {channel}")?;
        }
        for warning in &report.warnings {
            writeln!(out, "Warning: {warning}")?;
        }
        Ok(())
    })
}

/// Writes a JSON or SARIF report in one piece, so that reports from several runs stay whole in a file they share.
fn print_json(mut rendered: String) -> Result<(), ToolError> {
    rendered.push('\n');
    print(|out| out.write_all(rendered.as_bytes()))
}

/// Writes a report to standard output. The command has done its work by then, so a reader that closes the pipe early, as `head` can, is not a failure. Standard output sends one line at a time, and a larger buffer would cut lines where several runs share a pipe.
fn print(write: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> Result<(), ToolError> {
    let mut out = io::stdout().lock();
    match write(&mut out).and_then(|()| out.flush()) {
        Err(error) if !reader_closed(error.kind()) => Err(ToolError::Input(format!(
            "cannot write the report: {error}"
        ))),
        _ => Ok(()),
    }
}

/// Node and Bun read a program's output from a socket. A write after they close it can fail with ECONNRESET on Linux and ENOTCONN on macOS. A file on a lost network share can give the same errors, so they count only for a socket.
fn reader_closed(kind: ErrorKind) -> bool {
    match kind {
        ErrorKind::BrokenPipe => true,
        ErrorKind::ConnectionReset | ErrorKind::NotConnected => stdout_is_a_socket(),
        _ => false,
    }
}

#[cfg(unix)]
fn stdout_is_a_socket() -> bool {
    use std::os::unix::fs::FileTypeExt;

    std::fs::metadata("/dev/stdout").is_ok_and(|data| data.file_type().is_socket())
}

#[cfg(not(unix))]
fn stdout_is_a_socket() -> bool {
    false
}

/// Clap repeats a rejected argument as it was given, so its message is taken from a second parse of the escaped arguments.
fn exit_with_usage(error: clap::Error) -> ! {
    let shown = std::env::args_os().map(|value| escape_for_terminal(&value.to_string_lossy()));
    Cli::try_parse_from(shown).err().unwrap_or(error).exit()
}

/// An error can repeat a file name or a JSON field name, and a terminal acts on some characters in those and hides others.
fn escape_for_terminal(message: &str) -> String {
    let mut shown = String::with_capacity(message.len());
    for character in message.chars() {
        if character.is_control() || declawd::unicode::is_registered_scalar(u32::from(character)) {
            shown.extend(character.escape_unicode());
        } else {
            shown.push(character);
        }
    }
    shown
}

fn escape_registered_controls(rendered: &mut String) {
    let mut escaped = String::with_capacity(rendered.len());
    for character in rendered.chars() {
        let scalar = character as u32;
        if declawd::unicode::is_registered_scalar(scalar) {
            if scalar <= 0xffff {
                escaped.push_str(&format!("\\u{scalar:04x}"));
            } else {
                let adjusted = scalar - 0x1_0000;
                let high = 0xd800 + (adjusted >> 10);
                let low = 0xdc00 + (adjusted & 0x3ff);
                escaped.push_str(&format!("\\u{high:04x}\\u{low:04x}"));
            }
        } else {
            escaped.push(character);
        }
    }
    *rendered = escaped;
}
