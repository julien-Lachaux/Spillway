//! Problems, exit statuses and rendering. The output is plain text: meaning is always in the
//! words, never in a colour, so there is no ANSI sequence to switch off.

use std::io::Write;

use serde_json::{json, Map, Value};

/// Version of the `--json` envelope of this binary.
pub const CONTRACT: u32 = 1;

pub const EXIT_PROJECT: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
pub const EXIT_INCOMPATIBLE: u8 = 3;
pub const EXIT_MACHINE: u8 = 4;

/// The stable exit status of a problem code (table of `spec-spillway-project.md`).
pub fn exit_status(code: &str) -> u8 {
    match code {
        "invalid_usage" => EXIT_USAGE,
        // The two specs name the same case differently: accept both.
        "lock_format_unsupported"
        | "definition_schema_newer"
        | "definition_too_new"
        | "rules_too_new" => EXIT_INCOMPATIBLE,
        "version_not_installed"
        | "binary_checksum_mismatch"
        | "io_error"
        | "network_error"
        | "release_signature_invalid"
        | "hook_not_installed" => EXIT_MACHINE,
        _ => EXIT_PROJECT,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    fn word(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

/// One problem: what is wrong, where, and what to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub severity: Severity,
    pub code: String,
    /// Path of the file concerned; empty when no file is.
    pub path: String,
    pub line: Option<u32>,
    /// JSON pointer inside the definition; empty elsewhere.
    pub pointer: String,
    pub message: String,
    pub fix: String,
}

impl Problem {
    pub fn error(code: &str, path: &str, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            code: code.to_string(),
            path: path.to_string(),
            line: None,
            pointer: String::new(),
            message: message.into(),
            fix: String::new(),
        }
    }

    pub fn warning(code: &str, path: &str, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            ..Self::error(code, path, message)
        }
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::error("invalid_usage", "", message)
    }

    pub fn io(path: &str, message: impl Into<String>) -> Self {
        Self::error("io_error", path, message)
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = fix.into();
        self
    }

    /// One line: `error: <path>[:<line>][:<pointer>]: <code>: <message> <fix>`.
    pub fn render(&self) -> String {
        let mut place = self.path.clone();
        if let Some(line) = self.line {
            place.push_str(&format!(":{line}"));
        }
        if !self.pointer.is_empty() {
            place.push_str(&format!(":{}", self.pointer));
        }
        if !place.is_empty() {
            place.push_str(": ");
        }
        let fix = if self.fix.is_empty() {
            String::new()
        } else {
            format!(" {}", self.fix)
        };
        plain(&format!(
            "{}: {place}{}: {}{fix}",
            self.severity.word(),
            self.code,
            self.message
        ))
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("severity".into(), json!(self.severity.word()));
        o.insert("code".into(), json!(self.code));
        o.insert("path".into(), json!(self.path));
        if let Some(line) = self.line {
            o.insert("line".into(), json!(line));
        }
        if !self.pointer.is_empty() {
            o.insert("pointer".into(), json!(self.pointer));
        }
        o.insert("message".into(), json!(self.message));
        if !self.fix.is_empty() {
            o.insert("fix".into(), json!(self.fix));
        }
        Value::Object(o)
    }
}

/// Escape control and text-direction characters: names and values come from files that may be
/// hostile, and must not drive the terminal or forge a line of the report.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let direction = matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if c.is_control() || direction {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// Result of a `check`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The Spillway version the project is checked against, when known.
    pub version: String,
    pub managed_files: usize,
    problems: Vec<Problem>,
}

impl Report {
    pub fn new(version: String, managed_files: usize, mut problems: Vec<Problem>) -> Self {
        problems.sort_by(|a, b| {
            (&a.path, a.line, &a.pointer, a.severity, &a.code)
                .cmp(&(&b.path, b.line, &b.pointer, b.severity, &b.code))
        });
        Self {
            version,
            managed_files,
            problems,
        }
    }

    #[cfg(test)]
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    fn errors(&self) -> impl Iterator<Item = &Problem> {
        self.problems
            .iter()
            .filter(|p| p.severity == Severity::Error)
    }

    /// 0 without errors. Otherwise the highest status: a fault of the machine (4) comes before
    /// an incompatibility (3), which comes before what the project can fix (1).
    pub fn exit(&self) -> u8 {
        self.errors()
            .map(|p| exit_status(&p.code))
            .max()
            .unwrap_or(0)
    }

    pub fn to_json(&self) -> Value {
        let list = |it: Vec<&Problem>| it.into_iter().map(Problem::to_json).collect::<Vec<_>>();
        if self.exit() == 0 {
            let mut data = json!({"version": self.version, "managed_files": self.managed_files});
            if !self.problems.is_empty() {
                data["warnings"] = Value::Array(list(self.problems.iter().collect()));
            }
            return json!({"ok": true, "contract": CONTRACT, "data": data});
        }
        json!({"ok": false, "contract": CONTRACT, "error": {
            "code": "check_failed",
            "message": self.summary(),
            "details": {"version": self.version, "problems": list(self.problems.iter().collect())},
        }})
    }

    pub fn summary(&self) -> String {
        let count = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
        let errors = self.errors().count();
        if errors == 0 {
            return format!(
                "ok: {} checked (spillway-project {}).",
                count(self.managed_files, "managed file"),
                self.version
            );
        }
        let version = if self.version.is_empty() {
            String::new()
        } else {
            format!(" (spillway-project {})", self.version)
        };
        format!("check failed: {}{version}.", count(errors, "problem"))
    }

    /// Print the report: problems on stderr, the success line on stdout; with `json`, one object
    /// on stdout and nothing else. `quiet` drops the success line only.
    pub fn print(&self, json: bool, quiet: bool) -> u8 {
        if json {
            out(&self.to_json().to_string());
            return self.exit();
        }
        for p in &self.problems {
            err(&p.render());
        }
        if self.exit() != 0 {
            err(&plain(&self.summary()));
        } else if !quiet {
            out(&plain(&self.summary()));
        }
        self.exit()
    }
}

/// Print a failure that is not a result of the check (usage error, bug).
pub fn print_failure(problem: &Problem, json: bool) -> u8 {
    if json {
        out(&json!({"ok": false, "contract": CONTRACT, "error": {
            "code": problem.code, "message": problem.message, "details": {},
        }})
        .to_string());
    } else {
        err(&problem.render());
    }
    exit_status(&problem.code)
}

/// Print a line; a closed pipe is not an error worth a panic.
pub fn out(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

pub fn err(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_the_exit_status_of_the_spec() {
        for (code, status) in [
            ("lock_missing", 1),
            ("lock_invalid", 1),
            ("lock_mismatch", 1),
            ("managed_file_missing", 1),
            ("managed_file_modified", 1),
            ("definition_missing", 1),
            ("definition_invalid", 1),
            ("definition_outdated", 1),
            ("internal", 1),
            ("invalid_usage", 2),
            ("lock_format_unsupported", 3),
            ("definition_schema_newer", 3),
            ("definition_too_new", 3),
            ("rules_too_new", 3),
            ("version_not_installed", 4),
            ("binary_checksum_mismatch", 4),
            ("io_error", 4),
            ("network_error", 4),
            ("release_signature_invalid", 4),
        ] {
            assert_eq!(exit_status(code), status, "{code}");
        }
    }

    #[test]
    fn a_problem_is_one_plain_line_with_the_path_first() {
        let mut p = Problem::error("definition_invalid", ".spillway/project.toml", "Bad value.")
            .fix("Fix it.");
        p.line = Some(12);
        p.pointer = "/tests/unit".into();
        assert_eq!(
            p.render(),
            "error: .spillway/project.toml:12:/tests/unit: definition_invalid: Bad value. Fix it."
        );
        assert_eq!(
            Problem::usage("Unknown option.").render(),
            "error: invalid_usage: Unknown option."
        );
    }

    #[test]
    fn hostile_text_cannot_drive_the_terminal_or_forge_a_line() {
        let line = Problem::error("lock_invalid", "a\x1b[31m\nok: b", "\u{202e}x").render();
        assert!(!line.contains(['\x1b', '\n', '\u{202e}']), "{line}");
        assert!(line.contains("\\u{1b}[31m\\nok: b"), "{line}");
    }

    #[test]
    fn problems_are_sorted_and_the_worst_status_wins() {
        let r = Report::new(
            "0.4.0".into(),
            2,
            vec![
                Problem::error("managed_file_missing", "b", "Gone."),
                Problem::io("a", "Unreadable."),
                Problem::warning("secret_suspected", "c", "Hm."),
            ],
        );
        let paths: Vec<_> = r.problems().iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths, ["a", "b", "c"]);
        assert_eq!(r.exit(), 4);
        assert_eq!(
            r.summary(),
            "check failed: 2 problems (spillway-project 0.4.0)."
        );
    }

    #[test]
    fn json_envelopes() {
        let ok = Report::new("0.4.0".into(), 12, vec![]);
        assert_eq!(
            ok.to_json(),
            json!({"ok": true, "contract": 1, "data": {"version": "0.4.0", "managed_files": 12}})
        );
        let warned = Report::new(
            "0.4.0".into(),
            1,
            vec![Problem::warning("secret_suspected", "c", "Hm.")],
        );
        assert_eq!(warned.exit(), 0);
        assert_eq!(
            warned.to_json()["data"]["warnings"][0]["severity"],
            "warning"
        );
        let bad = Report::new(
            "0.4.0".into(),
            1,
            vec![Problem::error("managed_file_modified", "f", "Differs.").fix("Do x.")],
        );
        assert_eq!(
            bad.to_json(),
            json!({"ok": false, "contract": 1, "error": {
                "code": "check_failed",
                "message": "check failed: 1 problem (spillway-project 0.4.0).",
                "details": {"version": "0.4.0", "problems": [{
                    "severity": "error", "code": "managed_file_modified", "path": "f",
                    "message": "Differs.", "fix": "Do x."}]}}})
        );
    }
}
