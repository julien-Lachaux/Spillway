//! `spillway routing show` and `spillway routing check`: reading commands over the model
//! matrix. `review` and `proposals` are in `review.rs`,
//! `schedule` in `schedule.rs`. Plain text, one row per model, everything said in words.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::{json, Value};
use spillway_routing::{default_path, load, plain, Lane, LoadError, Matrix, Model, Problem};

/// Version of the `--json` output of these commands.
pub const CONTRACT: u32 = 1;
pub const EXIT_INTERNAL: u8 = 1;
pub const EXIT_INVALID: u8 = 2;

const HELP: &str = "\
spillway routing: the model matrix (routing.toml)

Usage: spillway routing <command> [options]

Commands:
  show    print the models by level, in the order of the pick
  check   verify the matrix file
  review  propose changes to the matrix from the attempt journal (see 'review --help')
  proposals
          list the saved reviews
  schedule install|remove|status
          run 'review' every week (systemd user timer, see 'schedule --help')

Options:
  --file <path>         matrix file (default: spillway/routing.toml under
                        $XDG_CONFIG_HOME or ~/.config, %APPDATA% on Windows)
  --json                print one JSON object on stdout
  --level <n>           show: only this level
  --lane agent|single   show: only this lane
  -h, --help            print this help

Exit status: 0 done, 2 invalid usage or matrix, 1 internal error.
";

#[derive(Default)]
struct Options {
    show: bool,
    file: Option<PathBuf>,
    json: bool,
    level: Option<u32>,
    lane: Option<Lane>,
}

/// `None` when help is asked for.
fn options(mut args: impl Iterator<Item = OsString>) -> Result<Option<Options>, String> {
    let mut o = Options::default();
    let mut command = None;
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        let mut value = || args.next().ok_or(format!("{text} needs a value"));
        match text.as_str() {
            "-h" | "--help" => return Ok(None),
            "--json" => o.json = true,
            "--file" => o.file = Some(value()?.into()),
            "--level" => {
                let level = value()?.to_str().and_then(|v| v.parse().ok());
                o.level = Some(level.ok_or("--level takes a level number")?);
            }
            "--lane" => {
                o.lane = Some(match value()?.to_str() {
                    Some("agent") => Lane::Agent,
                    Some("single") => Lane::Single,
                    _ => return Err("--lane takes 'agent' or 'single'".into()),
                });
            }
            "show" | "check" if command.is_none() => command = Some(text),
            _ => return Err(format!("unknown argument '{}'", plain(&text))),
        }
    }
    o.show = match command.as_deref() {
        Some("show") => true,
        Some(_) => false,
        None => return Err("expected 'show', 'check', 'review', 'proposals' or 'schedule'".into()),
    };
    if !o.show && (o.level.is_some() || o.lane.is_some()) {
        return Err("--level and --lane are options of 'show'".into());
    }
    Ok(Some(o))
}

/// Print the output. A reader that stops early (`| head`) is not an error.
pub fn emit(text: &str, code: u8) -> ExitCode {
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
            eprintln!("spillway routing: cannot write the output: {e}");
            ExitCode::from(EXIT_INTERNAL)
        }
        _ => ExitCode::from(code),
    }
}

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let mut args = args.peekable();
    let first = args.peek().and_then(|a| a.to_str());
    if let Some(list) = match first {
        Some("review") => Some(false),
        Some("proposals") => Some(true),
        _ => None,
    } {
        args.next();
        return crate::review::run(args, list);
    }
    if first == Some("schedule") {
        args.next();
        return crate::schedule::run(args);
    }
    let usage = |message: &str| {
        eprintln!("spillway routing: {message} (see 'spillway routing --help')");
        ExitCode::from(EXIT_INVALID)
    };
    let o = match options(args) {
        Ok(Some(o)) => o,
        Ok(None) => return emit(HELP, 0),
        Err(message) => return usage(&message),
    };
    let path = match o.file.clone() {
        Some(path) => Ok(path),
        None => default_path(&|name| std::env::var_os(name)),
    };
    let path = match path {
        Ok(path) => path,
        Err(message) => return failure(&o, "", &[problem(message)], EXIT_INVALID),
    };
    let shown = plain(&path.display().to_string());
    let matrix = match load(&path) {
        Ok(matrix) => matrix,
        Err(LoadError::Unusable(m)) => return failure(&o, &shown, &[problem(m)], EXIT_INVALID),
        Err(LoadError::Io(m)) => return failure(&o, &shown, &[problem(m)], EXIT_INTERNAL),
        Err(LoadError::Invalid(problems)) => return failure(&o, &shown, &problems, EXIT_INVALID),
    };
    if o.level.is_some_and(|n| n < 1 || n > matrix.top_level()) {
        return usage(&format!(
            "unknown level: the matrix has levels 1 to {}",
            matrix.top_level()
        ));
    }
    let text = match (o.show, o.json) {
        (true, true) => format!("{}\n", show_json(&matrix, &o)),
        (true, false) => show_text(&matrix, &o),
        (false, true) => format!(
            "{}\n",
            json!({"contract": CONTRACT, "ok": true, "file": shown,
                   "levels": matrix.levels.len(), "models": matrix.model_count()})
        ),
        (false, false) => format!(
            "valid: {shown} (levels: {}, models: {})\n",
            matrix.levels.len(),
            matrix.model_count()
        ),
    };
    emit(&text, 0)
}

fn problem(message: String) -> Problem {
    Problem {
        line: None,
        message: plain(&message),
    }
}

fn failure(o: &Options, file: &str, problems: &[Problem], code: u8) -> ExitCode {
    if o.json {
        let list: Vec<Value> = problems
            .iter()
            .map(|p| json!({"line": p.line, "message": p.message}))
            .collect();
        let out = json!({"contract": CONTRACT, "ok": false, "file": file, "problems": list});
        return emit(&format!("{out}\n"), code);
    }
    for p in problems {
        let place = match p.line {
            Some(line) => format!("{file}:{line}: "),
            None if file.is_empty() || p.message.contains(file) => String::new(),
            None => format!("{file}: "),
        };
        eprintln!("error: {place}{}", p.message);
    }
    ExitCode::from(code)
}

/// The selected models with their position in the order of the pick, which starts again for
/// each level and lane.
fn rows<'a>(matrix: &'a Matrix, o: &Options) -> Vec<(usize, &'a Model)> {
    let mut rows = Vec::new();
    for level in &matrix.levels {
        for lane in [Lane::Agent, Lane::Single] {
            if o.level.is_none_or(|n| n == level.number) && o.lane.is_none_or(|l| l == lane) {
                let models = matrix.models_at(level.number, lane);
                rows.extend(models.into_iter().enumerate().map(|(i, m)| (i + 1, m)));
            }
        }
    }
    rows
}

fn show_json(matrix: &Matrix, o: &Options) -> Value {
    let levels: Vec<Value> = matrix
        .levels
        .iter()
        .filter(|l| o.level.is_none_or(|n| n == l.number))
        .map(|l| {
            json!({"number": l.number, "meaning": l.meaning,
                   "validation": l.number == matrix.top_level()})
        })
        .collect();
    let models: Vec<Value> = rows(matrix, o)
        .into_iter()
        .map(|(order, m)| {
            json!({"level": m.level, "lane": m.lane.word(), "order": order, "id": m.id,
                   "provider": m.provider, "access": m.access.word(),
                   "validation": m.validation, "private_code": m.private_code})
        })
        .collect();
    json!({
        "contract": CONTRACT,
        "ok": true,
        "levels": levels,
        "models": models,
        "level_5_by_default": {
            "projects": matrix.level_5_projects(),
            "agents": matrix.level_5_agents(),
        },
    })
}

fn show_text(matrix: &Matrix, o: &Options) -> String {
    let mut table = vec![[
        "LEVEL",
        "LANE",
        "ORDER",
        "MODEL",
        "PROVIDER",
        "ACCESS",
        "APPROVAL",
        "PRIVATE CODE",
    ]
    .map(String::from)];
    for (order, m) in rows(matrix, o) {
        table.push([
            m.level.to_string(),
            m.lane.word().into(),
            order.to_string(),
            m.id.clone(),
            m.provider.clone(),
            m.access.word().into(),
            if m.validation {
                "required"
            } else {
                "not required"
            }
            .into(),
            if m.private_code {
                "allowed"
            } else {
                "not allowed"
            }
            .into(),
        ]);
    }
    let mut out = String::new();
    if table.len() == 1 {
        out.push_str("No model matches.\n");
    } else {
        let widths: [usize; 8] = std::array::from_fn(|i| {
            table
                .iter()
                .map(|row| row[i].chars().count())
                .max()
                .unwrap_or(0)
        });
        for row in &table {
            let line: Vec<String> = row
                .iter()
                .zip(widths)
                .map(|(cell, width)| format!("{cell:<width$}"))
                .collect();
            out.push_str(line.join("  ").trim_end());
            out.push('\n');
        }
    }
    out.push_str("\nLevels:\n");
    for l in &matrix.levels {
        if o.level.is_none_or(|n| n == l.number) {
            out.push_str(&format!("  {}: {}\n", l.number, plain(&l.meaning)));
        }
    }
    let list = |names: Vec<&str>| {
        if names.is_empty() {
            "none".to_string()
        } else {
            names.join(", ")
        }
    };
    out.push_str(&format!(
        "\nLevel {} without a per-task approval:\n  projects: {}\n  agent roles: {}\n",
        matrix.top_level(),
        list(matrix.level_5_projects()),
        list(matrix.level_5_agents())
    ));
    out
}
