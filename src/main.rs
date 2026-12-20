//! Command-line front end: argument parsing, opening inputs, errors, exit codes and rendering.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use std::cmp::Reverse;

use clap::{Parser, ValueEnum};
use serde::Serialize;
use tally::{Counts, Tally, count};

/// Count lines, words and characters like wc, but Unicode-aware.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Files to count; reads standard input when none are given, and `-` means standard input
    #[arg(value_name = "FILES", value_parser = clap::value_parser!(PathBuf))]
    files: Vec<PathBuf>,
    /// Also report the byte count
    #[arg(long)]
    bytes: bool,
    /// Write the result as one JSON object
    #[arg(long)]
    json: bool,
    /// Leave the total row out of text output
    #[arg(long)]
    no_total: bool,
    /// Order per-file rows by KEY (lines, words and bytes largest first; name A to Z)
    #[arg(long, value_name = "KEY")]
    sort: Option<SortKey>,
}

/// What `--sort` orders the per-file rows by.
#[derive(Clone, Copy, ValueEnum)]
enum SortKey {
    Lines,
    Words,
    Bytes,
    Name,
}

/// One counted input: its display name (`None` for implicit stdin) and its counts.
struct Row {
    name: Option<String>,
    counts: Counts,
}

/// One input in the order given: a counted row or a failure with its reason.
enum Entry {
    Counted(Row),
    Failed { name: String, error: String },
}

#[derive(Serialize)]
struct JsonRow {
    lines: u64,
    words: u64,
    chars: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    bytes: Option<u64>,
}

#[derive(Serialize)]
struct JsonOk {
    name: String,
    #[serde(flatten)]
    row: JsonRow,
}

#[derive(Serialize)]
#[serde(untagged)]
enum JsonEntry {
    Ok(JsonOk),
    Err { name: String, error: String },
}

#[derive(Serialize)]
struct JsonOut {
    files: Vec<JsonEntry>,
    total: JsonRow,
}

/// The error text without the trailing ` (os error N)` the standard library appends.
fn reason(e: &io::Error) -> String {
    let mut s = e.to_string();
    if s.ends_with(')')
        && let Some(i) = s.rfind(" (os error ")
    {
        s.truncate(i);
    }
    s
}

fn count_input(name: &Path) -> Result<Tally, String> {
    if name.as_os_str() == "-" {
        return count(io::stdin().lock()).map_err(|e| reason(&e));
    }
    let meta = fs::metadata(name).map_err(|e| reason(&e))?;
    if meta.is_dir() {
        return Err("Is a directory".to_string());
    }
    let file = File::open(name).map_err(|e| reason(&e))?;
    count(BufReader::new(file)).map_err(|e| reason(&e))
}

/// Count every input, warning on stderr as each one is read.
fn read_all(files: &[PathBuf]) -> Vec<Entry> {
    let inputs: Vec<(Option<String>, PathBuf)> = if files.is_empty() {
        vec![(None, PathBuf::from("-"))]
    } else {
        files
            .iter()
            .map(|f| (Some(f.to_string_lossy().into_owned()), f.clone()))
            .collect()
    };
    inputs
        .into_iter()
        .map(|(shown, path)| {
            let display = path.to_string_lossy().into_owned();
            match count_input(&path) {
                Ok(t) => {
                    if t.invalid_utf8 {
                        let _ = writeln!(
                            io::stderr(),
                            "tally: {display}: invalid UTF-8, replaced with U+FFFD"
                        );
                    }
                    Entry::Counted(Row {
                        name: shown,
                        counts: t.counts,
                    })
                }
                Err(error) => {
                    let _ = writeln!(io::stderr(), "tally: {display}: {error}");
                    Entry::Failed {
                        name: display,
                        error,
                    }
                }
            }
        })
        .collect()
}

/// Order counted rows by `key` (ties keep operand order); failed inputs follow in operand order.
fn sort_entries(entries: Vec<Entry>, key: SortKey) -> Vec<Entry> {
    let mut rows = Vec::new();
    let mut failed = Vec::new();
    for e in entries {
        match e {
            Entry::Counted(r) => rows.push(r),
            f @ Entry::Failed { .. } => failed.push(f),
        }
    }
    match key {
        SortKey::Lines => rows.sort_by_key(|r| Reverse(r.counts.lines)),
        SortKey::Words => rows.sort_by_key(|r| Reverse(r.counts.words)),
        SortKey::Bytes => rows.sort_by_key(|r| Reverse(r.counts.bytes)),
        SortKey::Name => rows.sort_by_key(|r| r.name.clone().unwrap_or_else(|| "-".to_string())),
    }
    rows.into_iter().map(Entry::Counted).chain(failed).collect()
}

fn digits(n: u64) -> usize {
    n.to_string().len()
}

fn text_line(c: &Counts, bytes: bool, width: usize, name: Option<&str>) -> String {
    let mut nums = vec![c.lines, c.words, c.chars];
    if bytes {
        nums.push(c.bytes);
    }
    let mut line = nums
        .iter()
        .map(|n| format!("{n:>width$}"))
        .collect::<Vec<_>>()
        .join(" ");
    if let Some(name) = name {
        line.push(' ');
        line.push_str(name);
    }
    line
}

fn render_text<W: Write>(
    out: &mut W,
    rows: &[&Row],
    total: Option<&Counts>,
    pad: bool,
    bytes: bool,
) -> io::Result<()> {
    // Numbers share one column width with two or more operands; a lone row is unpadded.
    let width = if pad {
        rows.iter()
            .map(|r| &r.counts)
            .chain(total)
            .flat_map(|c| [c.lines, c.words, c.chars, if bytes { c.bytes } else { 0 }])
            .map(digits)
            .max()
            .unwrap_or(1)
    } else {
        1
    };
    for r in rows {
        writeln!(
            out,
            "{}",
            text_line(&r.counts, bytes, width, r.name.as_deref())
        )?;
    }
    if let Some(t) = total {
        writeln!(out, "{}", text_line(t, bytes, width, Some("total")))?;
    }
    Ok(())
}

fn json_row(c: &Counts, bytes: bool) -> JsonRow {
    JsonRow {
        lines: c.lines,
        words: c.words,
        chars: c.chars,
        bytes: bytes.then_some(c.bytes),
    }
}

fn render_json<W: Write>(
    out: &mut W,
    entries: &[Entry],
    total: &Counts,
    bytes: bool,
) -> io::Result<()> {
    let files = entries
        .iter()
        .map(|e| match e {
            Entry::Counted(r) => JsonEntry::Ok(JsonOk {
                name: r.name.clone().unwrap_or_else(|| "-".to_string()),
                row: json_row(&r.counts, bytes),
            }),
            Entry::Failed { name, error } => JsonEntry::Err {
                name: name.clone(),
                error: error.clone(),
            },
        })
        .collect();
    let doc = JsonOut {
        files,
        total: json_row(total, bytes),
    };
    serde_json::to_writer(&mut *out, &doc).map_err(io::Error::from)?;
    writeln!(out)
}

fn write_output(args: &Args, entries: &[Entry], total: &Counts) -> io::Result<()> {
    let mut out = BufWriter::new(io::stdout().lock());
    if args.json {
        render_json(&mut out, entries, total, args.bytes)?;
    } else {
        let rows: Vec<&Row> = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Counted(r) => Some(r),
                Entry::Failed { .. } => None,
            })
            .collect();
        let multi = args.files.len() >= 2;
        let total = (multi && !args.no_total).then_some(total);
        render_text(&mut out, &rows, total, multi, args.bytes)?;
    }
    out.flush()
}

fn main() -> ExitCode {
    let args = Args::parse();
    let mut entries = read_all(&args.files);
    if let Some(key) = args.sort {
        entries = sort_entries(entries, key);
    }
    let mut total = Counts::default();
    let mut failed = false;
    for e in &entries {
        match e {
            Entry::Counted(r) => total += r.counts,
            Entry::Failed { .. } => failed = true,
        }
    }
    match write_output(&args, &entries, &total) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::BrokenPipe => return ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(io::stderr(), "tally: write error: {e}");
            return ExitCode::from(1);
        }
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
