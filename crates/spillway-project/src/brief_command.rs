//! `brief-prompt` and `validate`: the files and the output around the library
//! `spillway_project::brief`. Results on stdout, everything else on stderr.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use serde_json::{json, Value};
use spillway_project::brief;
use spillway_project::definition::{suspicious_lines, MAX_BYTES, MAX_LISTED};

use crate::cli::Args;
use crate::git;
use crate::output::{self, Problem, Severity, CONTRACT};
use crate::paths::{DEFINITION, STARTING_PROMPT};
use crate::tree::{Entry, Tree, WorkTree};
use crate::validator;

/// Run the command of `args`, in a project already known to pin this version.
pub fn run(args: &Args) -> Result<u8, Problem> {
    let dir = args.project_dir.as_deref().unwrap_or(".".as_ref());
    let project = WorkTree {
        root: git::project_root(Path::new(dir))?,
    };
    match args.command.as_deref() {
        Some("validate") => validate(args, &project),
        _ => brief_prompt(args, &project),
    }
}

fn brief_prompt(args: &Args, project: &WorkTree) -> Result<u8, Problem> {
    let mut warnings = Vec::new();
    if let Some(file) = &args.starting_prompt {
        let bytes = read_input(file)?;
        let text = starting_prompt(&bytes)?;
        let written = place(
            project,
            STARTING_PROMPT,
            &bytes,
            args.force,
            "starting_prompt_exists",
        )?;
        warnings = secret_warnings(text);
        if !args.json && !args.quiet {
            output::err(&placed(STARTING_PROMPT, written));
        }
    }
    let prompt = brief::prompt();
    if args.json {
        success(json!({
            "version": spillway_common::version(),
            "prompt": prompt,
            "starting_prompt": args.starting_prompt.as_ref().map(|_| STARTING_PROMPT),
            "warnings": objects(&warnings),
        }));
    } else {
        for warning in &warnings {
            output::err(&warning.render());
        }
        output::out(prompt.trim_end());
    }
    Ok(0)
}

fn starting_prompt(bytes: &[u8]) -> Result<&str, Problem> {
    let invalid = |why: String| Problem::error("starting_prompt_invalid", "", why);
    if bytes.len() > MAX_BYTES {
        return Err(invalid(format!(
            "the starting prompt is larger than {MAX_BYTES} bytes."
        )));
    }
    match std::str::from_utf8(bytes) {
        Err(_) => Err(invalid("the starting prompt is not UTF-8 text.".into())),
        Ok(text) if text.trim().is_empty() => Err(invalid("the starting prompt is empty.".into())),
        Ok(text) => Ok(text),
    }
}

/// One warning per suspicious line, and never anything of the line itself.
fn secret_warnings(text: &str) -> Vec<Problem> {
    let lines = suspicious_lines(text);
    let omitted = lines.len().saturating_sub(MAX_LISTED);
    let mut warnings: Vec<_> = lines
        .iter()
        .take(MAX_LISTED)
        .map(|&line| {
            let mut warning = Problem::error(
                "secret_suspected",
                STARTING_PROMPT,
                "this line seems to hold a secret.",
            )
            .fix(
                "Remove it from this file before committing, and from the text given to the model.",
            );
            warning.severity = Severity::Warning;
            warning.line = Some(line);
            warning
        })
        .collect();
    if let (1.., Some(last)) = (omitted, warnings.last_mut()) {
        last.message = format!("{} ({omitted} more lines, not listed)", last.message);
    }
    warnings
}

fn validate(args: &Args, project: &WorkTree) -> Result<u8, Problem> {
    let file = args.file.as_deref().ok_or_else(|| {
        Problem::usage("The command validate needs the file of the model's answer, or '-'.")
            .fix("See 'spillway-project --help'.")
    })?;
    let label = match file.to_str() {
        Some("-") => "stdin".into(),
        _ => file.to_string_lossy(),
    };
    let toml = match brief::read_answer(&label, &read_input(file)?) {
        Ok(toml) => toml,
        Err(problems) => {
            let correction = brief::correction(&problems);
            let problems: Vec<_> = problems.into_iter().map(validator::convert).collect();
            return Ok(refused(args, &problems, &correction));
        }
    };
    let written = place(
        project,
        DEFINITION,
        toml.as_bytes(),
        args.force,
        "definition_exists",
    )?;
    // What `check` will say of this file: the person's part of the work, not a failure.
    let (left, warnings): (Vec<_>, Vec<_>) = validator::work_tree(project)
        .into_iter()
        .partition(|p| p.severity == Severity::Error);
    if args.json {
        success(json!({
            "version": spillway_common::version(),
            "path": DEFINITION,
            "written": written,
            "to_complete": objects(&left),
            "warnings": objects(&warnings),
        }));
        return Ok(0);
    }
    if !args.quiet {
        let line = placed(DEFINITION, written);
        // With --for-llm, stdout only ever holds a message to paste.
        if args.for_llm {
            output::err(&line);
        } else {
            output::out(&line);
        }
    }
    for problem in &left {
        let line = problem.render();
        let line = line.strip_prefix("error: ").unwrap_or(&line);
        output::err(&format!("to complete: {line}"));
    }
    for warning in &warnings {
        output::err(&warning.render());
    }
    Ok(0)
}

/// Report an answer that is not valid.
fn refused(args: &Args, problems: &[Problem], correction: &str) -> u8 {
    const CODE: &str = "definition_invalid";
    let count = problems.len();
    let mut summary = format!(
        "validate failed: {count} problem{} in the answer.",
        if count == 1 { "" } else { "s" }
    );
    if args.json {
        output::out(
            &json!({"ok": false, "contract": CONTRACT, "error": {
                "code": CODE,
                "message": summary,
                "details": {
                    "version": spillway_common::version(),
                    "problems": objects(problems),
                    "correction": correction,
                },
            }})
            .to_string(),
        );
        return output::exit_status(CODE);
    }
    if args.for_llm {
        output::out(correction.trim_end());
        summary.push_str(" Send the correction message back to the model.");
    } else {
        for problem in problems {
            output::err(&problem.render());
        }
    }
    output::err(&summary);
    output::exit_status(CODE)
}

fn success(data: Value) {
    output::out(&json!({"ok": true, "contract": CONTRACT, "data": data}).to_string());
}

fn objects(problems: &[Problem]) -> Vec<Value> {
    problems.iter().map(Problem::to_json).collect()
}

fn placed(path: &str, written: bool) -> String {
    if written {
        format!("ok: {path} written.")
    } else {
        format!("ok: {path} already has this content.")
    }
}

/// The content of a file given on the command line, or of stdin for `-`: at most one byte over
/// the limit, which is enough to refuse it.
fn read_input(file: &OsStr) -> Result<Vec<u8>, Problem> {
    let name = file.to_string_lossy();
    let failed = |e: io::Error| Problem::io(&name, format!("cannot read the file: {e}."));
    let source: Box<dyn Read> = if file == "-" {
        Box::new(io::stdin())
    } else {
        match File::open(file) {
            Ok(file) => Box::new(file),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(Problem::usage(format!("The file '{name}' does not exist.")))
            }
            Err(e) => return Err(failed(e)),
        }
    };
    let mut bytes = Vec::new();
    source
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    Ok(bytes)
}

/// Put a file in the project. `false` when it already has this content; `exists` is the code of
/// the refusal to replace another content.
fn place(
    project: &WorkTree,
    path: &str,
    content: &[u8],
    force: bool,
    exists: &str,
) -> Result<bool, Problem> {
    let taken = || {
        Problem::error(exists, path, "it already exists, with other content.")
            .fix("Move it away, or replace it with --force.")
    };
    // Reads through real folders and files only, so a link never leads the write elsewhere.
    match project.read(path, content.len() as u64)? {
        Entry::File(old) if old == content => return Ok(false),
        Entry::NotAFile => {
            return Err(Problem::error(
                exists,
                path,
                "it is not a regular file: it is not replaced.",
            )
            .fix("Move it away."))
        }
        Entry::File(_) | Entry::TooLarge if !force => return Err(taken()),
        _ => {}
    }
    let target = project.root.join(path);
    let failed = |e: io::Error| Problem::io(path, format!("cannot write the file: {e}."));
    if !force {
        return match create(&target, content) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(taken()),
            Err(e) => Err(failed(e)),
        };
    }
    let mut name = target.clone().into_os_string();
    name.push(format!(".tmp-{}", std::process::id()));
    let temporary = Path::new(&name);
    create(temporary, content).map_err(failed)?;
    fs::rename(temporary, &target).map_err(|e| {
        let _ = fs::remove_file(temporary);
        failed(e)
    })?;
    Ok(true)
}

/// Write a file that must not exist yet, or leave nothing.
fn create(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let result = file.write_all(content).and_then(|()| file.sync_all());
    if result.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_starting_prompt_is_bounded_text() {
        assert_eq!(starting_prompt(b"An idea.\n").unwrap(), "An idea.\n");
        let largest = "a".repeat(MAX_BYTES);
        assert!(starting_prompt(largest.as_bytes()).is_ok());
        for bad in [&b""[..], b" \n\t", b"\xff\xfe", (largest + "a").as_bytes()] {
            let problem = starting_prompt(bad).unwrap_err();
            assert_eq!(problem.code, "starting_prompt_invalid");
        }
    }

    #[test]
    fn a_long_list_of_warnings_says_what_it_leaves_out() {
        let warnings = secret_warnings(&"API_TOKEN=hunter2\n".repeat(MAX_LISTED + 3));
        assert_eq!(warnings.len(), MAX_LISTED);
        assert!(warnings[MAX_LISTED - 1].message.contains("3 more lines"));
        assert!(warnings.iter().all(|w| !w.render().contains("hunter2")));
    }
}
