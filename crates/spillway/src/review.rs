//! `spillway routing review` and `spillway routing proposals`: the weekly report of proposed
//! changes to the matrix, and the reports saved so far. The matrix is read, never written.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::Serialize;
use serde_json::{json, Value};
use spillway_log::review::{review, Proposal, Report, FIGURES_WEEKS};
use spillway_log::{journal, stats, view};
use spillway_routing::{default_path, load, plain, LoadError, Matrix};

use crate::collect::{self, Collected};
use crate::routing::{emit, CONTRACT, EXIT_INTERNAL, EXIT_INVALID};

/// Lines of one journal named on stderr before they are only counted.
const MAX_WARNINGS: usize = 20;

/// A report is far smaller than this.
const MAX_REPORT_BYTES: u64 = 16 * 1024 * 1024;

const HELP: &str = "\
spillway routing review: proposals of changes to the model matrix, from the attempt journal

Usage:
  spillway routing review [--since YYYY-MM-DD] [--format table|markdown|json | --json]
        [--env <ssh destination>]... [--file <journal>]... [--matrix <path>]
  spillway routing proposals [--json]

Options:
  --file <journal>   a journal to read, repeatable: the journals of several machines make one
                     report. Without it, the journal of this machine
  --env <dest>       collect the journal of this environment over SSH too, repeatable. Those
                     listed in environments.toml, next to the matrix file, are always collected
                     (not when --file is given)
  --matrix <path>    matrix file (default: the one of 'spillway routing check')
  --since <date>     figures from this day, UTC (default: the last 8 weeks)
  --format <f>       table (default), markdown or json
  --json             the same as --format json
  -h, --help         print this help

No model is called and the matrix is never written. Each review is saved as <date>.md and
<date>.json under ~/.local/state/spillway/routing-reviews, and 'proposals' lists them.

An environment that cannot be collected is named in the report; the status stays 0.

Exit status: 0 done, 2 invalid usage, matrix, environment list or journal, 1 internal error.
";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Format {
    Table,
    Markdown,
    Json,
}

#[derive(Debug)]
struct Options {
    format: Format,
    files: Vec<PathBuf>,
    matrix: Option<PathBuf>,
    since: Option<String>,
    environments: Vec<String>,
}

enum Failure {
    Invalid(String),
    Internal(String),
}

/// `None` when help is asked for. `list` is `proposals`, which only takes `--json`.
fn options(
    mut args: impl Iterator<Item = OsString>,
    list: bool,
) -> Result<Option<Options>, String> {
    let mut format = None;
    let (mut files, mut matrix, mut since) = (Vec::new(), None, None);
    let mut environments = Vec::new();
    let choose = |format: &mut Option<Format>, wanted| match format.replace(wanted) {
        Some(before) if before != wanted => Err("two different output formats".to_string()),
        _ => Ok(()),
    };
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        let mut value = || args.next().ok_or(format!("{text} needs a value"));
        match text.as_str() {
            "-h" | "--help" => return Ok(None),
            "--json" => choose(&mut format, Format::Json)?,
            "--format" if !list => {
                let wanted = match value()?.to_str() {
                    Some("table") => Format::Table,
                    Some("markdown") => Format::Markdown,
                    Some("json") => Format::Json,
                    _ => return Err("--format takes 'table', 'markdown' or 'json'".into()),
                };
                choose(&mut format, wanted)?;
            }
            "--env" if !list => environments.push(value()?.to_string_lossy().into_owned()),
            "--file" if !list => files.push(PathBuf::from(value()?)),
            "--matrix" if !list && matrix.is_none() => matrix = Some(value()?.into()),
            "--since" if !list && since.is_none() => {
                since = Some(value()?.to_string_lossy().into_owned());
            }
            _ => return Err(format!("unknown argument '{}'", plain(&text))),
        }
    }
    Ok(Some(Options {
        format: format.unwrap_or(Format::Table),
        files,
        matrix,
        since,
        environments,
    }))
}

pub fn run(args: impl Iterator<Item = OsString>, list: bool) -> ExitCode {
    let result = match options(args, list) {
        Ok(Some(o)) if list => proposals(o.format == Format::Json),
        Ok(Some(o)) => weekly(&o),
        Ok(None) => return emit(HELP, 0),
        Err(message) => Err(Failure::Invalid(format!(
            "{message} (see 'spillway routing review --help')"
        ))),
    };
    let (message, code) = match result {
        Ok(text) => return emit(&text, 0),
        Err(Failure::Invalid(message)) => (message, EXIT_INVALID),
        Err(Failure::Internal(message)) => (message, EXIT_INTERNAL),
    };
    eprintln!("spillway routing: {}", plain(&message));
    ExitCode::from(code)
}

fn matrix(file: Option<&Path>) -> Result<Matrix, Failure> {
    let path = match file {
        Some(path) => path.to_path_buf(),
        None => default_path(&|name| std::env::var_os(name)).map_err(Failure::Invalid)?,
    };
    load(&path).map_err(|e| match e {
        LoadError::Unusable(message) => Failure::Invalid(message),
        LoadError::Io(message) => Failure::Internal(message),
        LoadError::Invalid(_) => {
            Failure::Invalid("the matrix file is refused: run 'spillway routing check'".into())
        }
    })
}

/// Where the reports are saved: next to the journal of this machine.
fn folder() -> Result<PathBuf, Failure> {
    let journal = journal::default_path().map_err(Failure::Invalid)?;
    Ok(journal.with_file_name("routing-reviews"))
}

/// What is printed and saved: the report, and what it was made from.
#[derive(Serialize)]
struct Output {
    contract: u32,
    journals: usize,
    attempts_read: usize,
    skipped_lines: usize,
    /// The environments asked for their journal, collected or not.
    environments: Vec<Collected>,
    #[serde(flatten)]
    report: Report,
}

fn weekly(o: &Options) -> Result<String, Failure> {
    let since = o
        .since
        .as_deref()
        .map(stats::day)
        .transpose()
        .map_err(Failure::Invalid)?;
    let matrix = matrix(o.matrix.as_deref())?;
    let read = |path: &Path| {
        journal::read(path).map_err(|e| Failure::Internal(format!("cannot read a journal: {e}")))
    };
    // Refused before anything is contacted.
    let destinations =
        collect::destinations(&o.environments, o.files.is_empty()).map_err(Failure::Invalid)?;
    let now = jiff::Timestamp::now();
    let mut journals = Vec::new();
    // What each journal is called in messages.
    let mut names = Vec::new();
    if o.files.is_empty() {
        journals.push(read(&journal::default_path().map_err(Failure::Invalid)?)?);
        names.push("of this machine".to_string());
    }
    for (index, file) in o.files.iter().enumerate() {
        // A missing local journal means no attempt; a named one that is missing is a mistake.
        if !file.exists() {
            let number = index + 1;
            return Err(Failure::Invalid(format!(
                "--file number {number} does not exist"
            )));
        }
        journals.push(read(file)?);
        names.push(format!("number {}", index + 1));
    }
    // At least the period of the figures, which the waits also look at.
    let weeks = jiff::SignedDuration::from_hours(FIGURES_WEEKS * 7 * 24);
    let from = since.map_or(now - weeks, |since| since.min(now - weeks));
    let mut environments = Vec::new();
    let mut remote_skipped = 0usize;
    for (collected, content) in collect::collect(&destinations, from) {
        if let Some(content) = content {
            // The events refused here are counted by the merge; these are the other lines.
            let unreadable = collected
                .skipped_lines
                .saturating_sub(content.skipped.len());
            remote_skipped = remote_skipped.saturating_add(unreadable);
            names.push(format!("of {}", collected.destination));
            journals.push(content);
        } else {
            eprintln!(
                "spillway routing: {} not collected: {}",
                plain(&collected.destination),
                plain(collected.error.as_deref().unwrap_or_default())
            );
        }
        environments.push(collected);
    }
    let count = journals.len();
    let (attempts, skipped) = stats::merge(journals);
    // An environment may send millions of bad events: the report counts them all.
    for lines in skipped.chunk_by(|a, b| a.journal == b.journal) {
        let name = plain(&names[lines[0].journal]);
        for s in lines.iter().take(MAX_WARNINGS) {
            eprintln!(
                "spillway routing: journal {name} line {} ignored: {}",
                s.line,
                plain(&s.why)
            );
        }
        if let Some(more @ 1..) = lines.len().checked_sub(MAX_WARNINGS) {
            eprintln!("spillway routing: journal {name}: {more} more lines ignored");
        }
    }
    let output = Output {
        contract: CONTRACT,
        journals: count,
        attempts_read: attempts.len(),
        skipped_lines: skipped.len().saturating_add(remote_skipped),
        environments,
        report: review(&matrix, &attempts, since, now),
    };
    let as_json = view::json(&output)
        .map(|text| text + "\n")
        .map_err(|e| Failure::Internal(e.to_string()))?;
    let as_markdown = markdown(&output);
    let folder = folder()?;
    let date = now.strftime("%Y-%m-%d").to_string();
    for (extension, content) in [("json", &as_json), ("md", &as_markdown)] {
        save(&folder, &format!("{date}.{extension}"), content)
            .map_err(|e| Failure::Internal(format!("cannot save the report: {e}")))?;
    }
    eprintln!(
        "spillway routing: saved {date}.md and {date}.json in {}",
        plain(&folder.display().to_string())
    );
    Ok(match o.format {
        Format::Json => as_json,
        Format::Markdown => as_markdown,
        Format::Table => table(&output),
    })
}

/// Written aside then renamed, in mode 600: a link in place of the report is replaced, never
/// followed.
fn save(folder: &Path, name: &str, content: &str) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)?;
    let aside = folder.join(format!(".{name}.{}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&aside)
        .and_then(|mut file| file.write_all(content.as_bytes()))
        .and_then(|()| fs::rename(&aside, folder.join(name)));
    if written.is_err() {
        let _ = fs::remove_file(&aside);
    }
    written
}

const MISSING: &str = "the attempts of these environments are missing from this report";

fn unreachable(o: &Output) -> Vec<&Collected> {
    o.environments.iter().filter(|e| !e.collected).collect()
}

fn header(o: &Output) -> Vec<String> {
    let r = &o.report;
    let missing = unreachable(o).len();
    let mut lines = vec![
        format!("Generated: {}", r.generated_at),
        format!("Figures: attempts started since {}", r.since),
        format!("Week: since {}", r.week_since),
        format!(
            "Read: {} attempts from {} journal(s), {} line(s) ignored",
            o.attempts_read, o.journals, o.skipped_lines
        ),
        "The matrix was not changed: edit routing.toml to apply a proposal, then run \
         'spillway routing check'."
            .to_string(),
    ];
    if !o.environments.is_empty() {
        lines.insert(
            3,
            format!(
                "Environments: {} collected, {missing} not collected",
                o.environments.len() - missing
            ),
        );
    }
    lines
}

fn name(p: &Proposal) -> String {
    p.model
        .as_deref()
        .map_or_else(|| "(whole level)".into(), view::escape)
}

fn figures(figures: &BTreeMap<&str, Value>) -> String {
    let list: Vec<String> = figures.iter().map(|(k, v)| format!("{k}={v}")).collect();
    list.join(", ")
}

/// Plain columns, each as wide as its widest value.
fn columns(rows: &[Vec<String>]) -> String {
    let mut widths = Vec::new();
    for row in rows {
        widths.resize(widths.len().max(row.len()), 0);
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut out = String::new();
    for row in rows {
        let line: Vec<String> = row
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect();
        out.push_str(line.join("  ").trim_end());
        out.push('\n');
    }
    out
}

fn table(o: &Output) -> String {
    let r = &o.report;
    let mut out = header(o).join("\n");
    out.push('\n');
    let missing = unreachable(o);
    if !missing.is_empty() {
        let _ = writeln!(out, "\nNOT COLLECTED ({MISSING})");
        for e in missing {
            let _ = writeln!(
                out,
                "- {}: {}",
                view::escape(&e.destination),
                view::escape(e.error.as_deref().unwrap_or_default())
            );
        }
    }
    out.push_str("\nPROPOSALS\n");
    if r.proposals.is_empty() {
        out.push_str("No proposal.\n");
    } else {
        let mut rows = vec![["NUMBER", "PROPOSAL", "LEVEL", "LANE", "MODEL", "CHANGE"]
            .map(String::from)
            .to_vec()];
        for (i, p) in r.proposals.iter().enumerate() {
            rows.push(vec![
                (i + 1).to_string(),
                p.kind.words().into(),
                p.level.to_string(),
                p.lane.into(),
                name(p),
                view::escape(&p.change),
            ]);
        }
        out.push_str(&columns(&rows));
        out.push_str("\nEVIDENCE\n");
        for (i, p) in r.proposals.iter().enumerate() {
            let _ = writeln!(
                out,
                "{}. {}: {}\n   figures: {}\n   attempts ({}): {}",
                i + 1,
                p.kind.words(),
                view::escape(&p.reason),
                figures(&p.figures),
                p.attempts.len(),
                view::escape(&p.attempts.join(" ")),
            );
        }
    }
    if !r.notes.is_empty() {
        out.push_str("\nNOTES (no change proposed)\n");
        for n in &r.notes {
            let _ = writeln!(
                out,
                "- level {}, {} lane, {}: {}\n   attempts ({}): {}",
                n.level,
                n.lane,
                view::escape(&n.model),
                view::escape(&n.message),
                n.attempts.len(),
                view::escape(&n.attempts.join(" ")),
            );
        }
    }
    if !r.not_enough_data.is_empty() {
        out.push_str("\nNOT ENOUGH DATA\n");
        let mut rows = vec![["LEVEL", "LANE", "MODEL", "ATTEMPTS", "NEEDED"]
            .map(String::from)
            .to_vec()];
        rows.extend(r.not_enough_data.iter().map(|m| {
            vec![
                m.level.to_string(),
                m.lane.into(),
                view::escape(&m.model),
                m.attempts.to_string(),
                m.needed.to_string(),
            ]
        }));
        out.push_str(&columns(&rows));
    }
    out.push_str("\nFIGURES BY MODEL\n");
    out.push_str(&stats::text(&r.models));
    out.push_str("\nFIGURES BY AGENT AND LANGUAGE\n");
    out.push_str(&stats::text(&r.cells));
    out
}

/// Identifiers between backticks are not read as Markdown; none can hold a backtick.
fn code(text: &str) -> String {
    format!("`{}`", view::escape(text).replace(['`', '|'], "?"))
}

fn markdown_table(out: &mut String, headers: &[&str], rows: Vec<Vec<String>>) {
    let _ = writeln!(out, "| {} |", headers.join(" | "));
    let _ = writeln!(out, "|{}", " --- |".repeat(headers.len()));
    for row in rows {
        let _ = writeln!(out, "| {} |", row.join(" | "));
    }
}

fn markdown(o: &Output) -> String {
    let r = &o.report;
    let mut out = String::from("# Routing review\n\n");
    for line in header(o) {
        let _ = writeln!(out, "- {line}");
    }
    let missing = unreachable(o);
    if !missing.is_empty() {
        let _ = writeln!(out, "\n## Not collected\n\n{MISSING}.\n");
        for e in missing {
            let _ = writeln!(
                out,
                "- {}: {}",
                code(&e.destination),
                code(e.error.as_deref().unwrap_or_default())
            );
        }
    }
    out.push_str("\n## Proposals\n\n");
    if r.proposals.is_empty() {
        out.push_str("No proposal.\n");
    }
    for (i, p) in r.proposals.iter().enumerate() {
        let subject = p
            .model
            .as_deref()
            .map_or_else(String::new, |m| format!(" {}", code(m)));
        let _ = writeln!(
            out,
            "### {}. {}{subject}, level {}, {} lane\n",
            i + 1,
            p.kind.words(),
            p.level,
            p.lane
        );
        let ids: Vec<String> = p.attempts.iter().map(|id| code(id)).collect();
        let _ = writeln!(
            out,
            "- Change: {}\n- Reason: {}\n- Figures: {}\n- Attempts ({}): {}\n",
            view::escape(&p.change),
            view::escape(&p.reason),
            code(&figures(&p.figures)),
            ids.len(),
            ids.join(" "),
        );
    }
    if !r.notes.is_empty() {
        out.push_str("\n## Notes (no change proposed)\n\n");
        for n in &r.notes {
            let ids: Vec<String> = n.attempts.iter().map(|id| code(id)).collect();
            let _ = writeln!(
                out,
                "- Level {}, {} lane, {}: {}. Attempts ({}): {}",
                n.level,
                n.lane,
                code(&n.model),
                view::escape(&n.message),
                ids.len(),
                ids.join(" "),
            );
        }
    }
    if !r.not_enough_data.is_empty() {
        out.push_str("\n## Not enough data\n\n");
        let rows = r.not_enough_data.iter().map(|m| {
            vec![
                m.level.to_string(),
                m.lane.to_string(),
                code(&m.model),
                m.attempts.to_string(),
                m.needed.to_string(),
            ]
        });
        markdown_table(
            &mut out,
            &["Level", "Lane", "Model", "Attempts", "Needed"],
            rows.collect(),
        );
    }
    for (title, cells) in [
        ("Figures by model", &r.models),
        ("Figures by agent and language", &r.cells),
    ] {
        let _ = writeln!(out, "\n## {title}\n");
        if cells.is_empty() {
            out.push_str("No attempt matches.\n");
            continue;
        }
        let rows = cells.iter().map(|c| {
            let mut row = stats::row(c).to_vec();
            // Agent, language and model are names, not Markdown.
            for column in [0, 1, 4] {
                row[column] = format!("`{}`", row[column].replace(['`', '|'], "?"));
            }
            row
        });
        markdown_table(&mut out, &stats::HEADERS, rows.collect());
    }
    out
}

/// The saved reports, the latest first.
fn saved(folder: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut dates = Vec::new();
    for entry in entries {
        let name = entry?.file_name();
        let date = name.to_str().and_then(|n| n.strip_suffix(".json"));
        if let Some(date) = date.filter(|d| stats::day(d).is_ok()) {
            dates.push(date.to_string());
        }
    }
    dates.sort_by(|a, b| b.cmp(a));
    Ok(dates)
}

/// What `proposals` shows of a saved report.
struct Saved {
    proposals: Vec<Value>,
    not_collected: Vec<String>,
}

/// The proposals of a saved report and the environments it could not collect; `None` if it cannot be read as one.
fn read_saved(path: &Path) -> Option<Saved> {
    // Checked before opening: opening a named pipe would block.
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_REPORT_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_REPORT_BYTES {
        return None;
    }
    let report: Value = serde_json::from_slice(&bytes).ok()?;
    if report["contract"] != json!(CONTRACT) {
        return None;
    }
    let proposals = report["proposals"].as_array()?;
    let proposals = proposals
        .iter()
        .map(|p| {
            json!({"kind": p["kind"], "model": p["model"], "level": p["level"],
                   "lane": p["lane"], "change": p["change"]})
        })
        .collect();
    // Reports saved before the collection have no environment.
    let missing = report["environments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["collected"] == json!(false))
        .filter_map(|e| e["destination"].as_str().map(str::to_string))
        .collect();
    Some(Saved {
        proposals,
        not_collected: missing,
    })
}

fn proposals(as_json: bool) -> Result<String, Failure> {
    let folder = folder()?;
    let dates =
        saved(&folder).map_err(|e| Failure::Internal(format!("cannot list the reports: {e}")))?;
    let reviews: Vec<(String, Option<Saved>)> = dates
        .into_iter()
        .map(|date| {
            let found = read_saved(&folder.join(format!("{date}.json")));
            (date, found)
        })
        .collect();
    let shown = |extension: &str, date: &str| {
        folder
            .join(format!("{date}.{extension}"))
            .display()
            .to_string()
    };
    if as_json {
        let list: Vec<Value> = reviews
            .iter()
            .map(|(date, found)| {
                json!({"date": date, "readable": found.is_some(),
                       "json": shown("json", date), "markdown": shown("md", date),
                       "proposals": found.as_ref().map(|f| &f.proposals),
                       "not_collected": found.as_ref().map(|f| &f.not_collected)})
            })
            .collect();
        return view::json(&json!({"contract": CONTRACT, "reviews": list}))
            .map(|text| text + "\n")
            .map_err(|e| Failure::Internal(e.to_string()));
    }
    if reviews.is_empty() {
        return Ok("No saved review: run 'spillway routing review'.\n".into());
    }
    let mut out = String::new();
    for (date, found) in reviews {
        let path = view::escape(&shown("md", &date));
        let Some(Saved {
            proposals: found,
            not_collected: missing,
        }) = found
        else {
            let _ = writeln!(out, "{date}: the report cannot be read ({path})");
            continue;
        };
        let _ = writeln!(out, "{date}: {} proposal(s), {path}", found.len());
        if !missing.is_empty() {
            let _ = writeln!(out, "  not collected: {}", view::escape(&missing.join(" ")));
        }
        for p in found {
            let word = |key: &str| match &p[key] {
                Value::String(s) => view::escape(s),
                Value::Null => "(whole level)".into(),
                other => view::escape(&other.to_string()),
            };
            let _ = writeln!(
                out,
                "  {}: {}, level {}, {} lane: {}",
                word("kind").replace('-', " "),
                word("model"),
                word("level"),
                word("lane"),
                word("change"),
            );
        }
    }
    Ok(out)
}
