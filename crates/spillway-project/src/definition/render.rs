//! Output of problems: for people, for programs and for the model.

use std::fmt::Write;

use super::{Problem, Severity};

/// One problem per line in the format of the spec, each followed by its hint. Never any ANSI
/// escape sequence: colour, if wanted, is added by the caller.
pub fn render_human(problems: &[Problem]) -> String {
    let mut out = String::new();
    for p in problems {
        // Writing to a String cannot fail.
        let _ = writeln!(
            out,
            "{}:{}:{}: {}[{}]: {}\n  hint: {}",
            printable(&p.file),
            p.line.unwrap_or(0),
            shown_pointer(p),
            severity(p),
            p.code,
            p.message,
            p.hint
        );
    }
    out
}

/// One JSON object per line and per problem (`--json`).
pub fn render_json(problems: &[Problem]) -> String {
    let mut out = String::new();
    for p in problems {
        if let Ok(line) = serde_json::to_string(p) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

/// Correction message to give back to the model verbatim; empty when there is no problem.
pub fn render_for_model(problems: &[Problem]) -> String {
    let mut out = String::new();
    let mut section = |title: &str, wanted: Severity| {
        let mut items = problems.iter().filter(|p| p.severity == wanted).peekable();
        if items.peek().is_none() {
            return;
        }
        let _ = writeln!(out, "{title}");
        for p in items {
            let _ = writeln!(
                out,
                "- {}: {}: {}\n  hint: {}",
                shown_pointer(p),
                p.code,
                p.message,
                p.hint
            );
        }
    };
    section(
        "Your JSON is not valid. Fix only these fields:",
        Severity::Error,
    );
    section(
        "Check these fields, and change them only if needed:",
        Severity::Warning,
    );
    out
}

fn severity(problem: &Problem) -> &'static str {
    match problem.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    }
}

fn shown_pointer(problem: &Problem) -> String {
    if problem.pointer.is_empty() {
        "/".into()
    } else {
        printable(&problem.pointer)
    }
}

/// Escape what could forge a line, drive a terminal or hide text: control characters, line
/// separators, zero-width and bidirectional formatting characters.
pub(super) fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            c if hidden(c) => out.extend(c.escape_unicode()),
            c if c.is_control() => out.extend(c.escape_default()),
            c => out.push(c),
        }
    }
    out
}

/// Characters that are not control characters but hide text or change its order.
pub(crate) fn hidden(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}'
        | '\u{2028}'..='\u{202E}'
        | '\u{2060}'..='\u{2069}'
        | '\u{FEFF}')
}
