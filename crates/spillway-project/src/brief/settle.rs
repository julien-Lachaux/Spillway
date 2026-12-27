//! What a draft definition leaves open, and what a person decides of it. The answers are typed by
//! a person in one line each: they are read as data, and nothing here is run.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use toml_edit::{Array, DocumentMut, Item};

use crate::definition::{
    file_problem, suspicious_lines, validate_toml, Level, Problem, Severity, DEFINITION_PATH,
    TO_BE_DECIDED,
};

/// The title of the answers, at the end of the starting prompt.
const ANSWERS: &str = "## Answers";

/// How the answer to a point is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Names separated by commas.
    List,
    /// A command line, split into a program and its arguments.
    Command,
    Text,
    /// A question of the model: its answer joins the starting prompt.
    Question,
}

/// One thing left open: a field still `to-be-decided`, or a question of the model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Point {
    /// The JSON pointer of the field, or `?` followed by the question. It does not depend on the
    /// order of the questions, so a decision stays with its own.
    pub key: String,
    pub kind: Kind,
    /// The words of the model, when it asked: data, like the rest of its answer.
    pub question: Option<String>,
    #[serde(skip)]
    path: Vec<String>,
}

/// Why a decision cannot be kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    UnfinishedQuote,
    /// A command runs without a shell: `&&`, `|`, `>` or `$VAR` would be plain arguments, and
    /// `VAR=value` before it the program to start.
    ShellSyntax,
    /// The schema does not accept this value there.
    NotValid,
    SecretSuspected,
    /// The point is not open, or not any more.
    Gone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refused {
    pub key: String,
    pub why: Why,
}

/// A definition once the decisions are in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    pub definition: String,
    /// The questions that no field holds, with their answers.
    pub answers: Vec<(String, String)>,
}

/// The JSON tree of a definition that is valid as a draft.
pub fn read_draft(text: &str) -> Result<Value, Vec<Problem>> {
    let mut problems = validate_toml(DEFINITION_PATH, text, Level::Draft);
    problems.retain(|p| p.severity == Severity::Error);
    if !problems.is_empty() {
        return Err(problems);
    }
    // Valid, so it parses.
    Ok(toml::from_str(text).unwrap_or_default())
}

/// The values of a definition that look like a secret: a draft is accepted with them, but it is
/// neither kept nor committed.
pub fn secrets_in(text: &str) -> Vec<Problem> {
    let mut problems = validate_toml(DEFINITION_PATH, text, Level::Final);
    problems.retain(|p| p.code == "secret_suspected");
    problems
}

/// The lines of an answer, as it was pasted, that seem to hold a secret: also around the JSON, and
/// in the values that are replaced later.
pub fn secrets_in_answer(answer: &str) -> Vec<Problem> {
    // Compact JSON has no space between its values: it would read as one long random word.
    let words = answer
        .replace("\":", "\" ")
        .replace(['{', '}', '[', ']', ','], " ");
    suspicious_lines(&words)
        .into_iter()
        .map(|line| {
            let mut problem = file_problem(
                "answer",
                "secret_suspected",
                &format!("line {line} looks like a secret"),
                "remove it, and take it out of what the model was given",
            );
            problem.line = Some(line);
            problem
        })
        .collect()
}

/// What `tree` leaves open: the fields by their name, then the questions.
pub fn points(tree: &Value) -> Vec<Point> {
    let mut found = Vec::new();
    undecided(tree, &mut Vec::new(), &mut found);
    for entry in tree["open_questions"].as_array().into_iter().flatten() {
        let Some(question) = entry["question"].as_str() else {
            continue;
        };
        let field = entry["field"].as_str();
        let of_field = found
            .iter_mut()
            .find(|p| p.question.is_none() && Some(p.key.as_str()) == field);
        if let Some(point) = of_field {
            point.question = Some(question.into());
            continue;
        }
        let key = format!("?{question}");
        if found.iter().all(|p| p.key != key) {
            found.push(Point {
                key,
                kind: Kind::Question,
                question: Some(question.into()),
                path: Vec::new(),
            });
        }
    }
    found
}

fn undecided(value: &Value, path: &mut Vec<String>, found: &mut Vec<Point>) {
    match value {
        Value::String(text) if text == TO_BE_DECIDED => found.push(point(path)),
        // One value of a list is not decided apart from the others.
        Value::Array(items) if items.iter().any(|item| item == TO_BE_DECIDED) => {
            found.push(Point {
                kind: match kind(path) {
                    Kind::Command => Kind::Command,
                    _ => Kind::List,
                },
                ..point(path)
            });
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(index.to_string());
                undecided(item, path, found);
                path.pop();
            }
        }
        Value::Object(map) => {
            for (name, child) in map {
                // The words of a question are not a field.
                if path.is_empty() && name == "open_questions" {
                    continue;
                }
                path.push(name.clone());
                undecided(child, path, found);
                path.pop();
            }
        }
        _ => {}
    }
}

fn point(path: &[String]) -> Point {
    let segments = path
        .iter()
        .map(|name| format!("/{}", name.replace('~', "~0").replace('/', "~1")));
    Point {
        key: segments.collect(),
        kind: kind(path),
        question: None,
        path: path.to_vec(),
    }
}

fn kind(path: &[String]) -> Kind {
    let names: Vec<&str> = path.iter().map(String::as_str).collect();
    match names.as_slice() {
        ["languages"] | ["project", "surfaces"] => Kind::List,
        ["workspace", "up" | "down"] | ["runs", "prepare"] | [.., "command"] => Kind::Command,
        _ => Kind::Text,
    }
}

/// Put `decisions`, by the key of their point, into the text of a definition. Its comments and
/// its order stay. All the decisions are taken, or none.
pub fn settle(text: &str, decisions: &BTreeMap<String, String>) -> Result<Settled, Vec<Refused>> {
    let refuse = |key: &str, why| Refused {
        key: key.into(),
        why,
    };
    let all = |why| {
        decisions
            .keys()
            .map(|key| refuse(key, why))
            .collect::<Vec<_>>()
    };
    let tree = read_draft(text).map_err(|_| all(Why::NotValid))?;
    let mut document: DocumentMut = text.parse().map_err(|_| all(Why::NotValid))?;
    let open = points(&tree);
    let mut refused = Vec::new();
    let mut answers = Vec::new();
    let mut closed = Vec::new();
    for (key, answer) in decisions {
        let answer = answer.trim();
        let Some(point) = open.iter().find(|p| p.key == *key) else {
            refused.push(refuse(key, Why::Gone));
            continue;
        };
        let empty = answer.is_empty() || answer == TO_BE_DECIDED;
        let value = match point.kind {
            _ if empty => Err(Why::NotValid),
            // The fields are searched with the whole definition, which knows the pinned images.
            Kind::Question if !suspicious_lines(answer).is_empty() => Err(Why::SecretSuspected),
            Kind::Question => {
                let question = point.question.clone().unwrap_or_default();
                answers.push((question, answer.to_string()));
                Ok(None)
            }
            Kind::Text => Ok(Some(answer.into())),
            Kind::List => Ok(Some(list(answer).into())),
            Kind::Command => {
                words(answer).map(|words| Some(words.into_iter().collect::<Array>().into()))
            }
        };
        match value {
            Err(why) => {
                refused.push(refuse(key, why));
                continue;
            }
            Ok(Some(value)) => match at(document.as_item_mut(), &point.path) {
                Some(item) => replace(item, value),
                None => refused.push(refuse(key, Why::Gone)),
            },
            Ok(None) => {}
        }
        closed.extend(point.question.clone());
    }
    close(&mut document, &closed);
    let definition = document.to_string();
    if refused.is_empty() {
        refused = rejected(&definition, decisions, &open);
    }
    if refused.is_empty() {
        Ok(Settled {
            definition,
            answers,
        })
    } else {
        Err(refused)
    }
}

/// The decisions that make the definition invalid, or that look like a secret.
fn rejected(text: &str, decisions: &BTreeMap<String, String>, open: &[Point]) -> Vec<Refused> {
    let mut problems = read_draft(text).err().unwrap_or_default();
    problems.extend(secrets_in(text));
    let refuse = |key: &String, why| Refused {
        key: key.clone(),
        why,
    };
    let mut named = Vec::new();
    for key in decisions.keys() {
        if !open
            .iter()
            .any(|p| p.key == *key && p.kind != Kind::Question)
        {
            continue;
        }
        let problem = problems.iter().find(|p| {
            p.pointer
                .strip_prefix(key.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
        if let Some(problem) = problem {
            named.push(match problem.severity {
                Severity::Error => refuse(key, Why::NotValid),
                Severity::Warning => refuse(key, Why::SecretSuspected),
            });
        }
    }
    // A problem of the whole, as its size: every decision has its part in it.
    if named.is_empty() && problems.iter().any(|p| p.severity == Severity::Error) {
        return decisions
            .keys()
            .map(|key| refuse(key, Why::NotValid))
            .collect();
    }
    named
}

/// The commands a definition declares, by the pointer of their field. Shown, never run.
pub fn commands(tree: &Value) -> Vec<(String, Vec<String>)> {
    let mut found = Vec::new();
    declared(tree, &mut Vec::new(), &mut found);
    found
}

fn declared(value: &Value, path: &mut Vec<String>, found: &mut Vec<(String, Vec<String>)>) {
    if let (Kind::Command, Some(items)) = (kind(path), value.as_array()) {
        let words: Option<Vec<_>> = items.iter().map(Value::as_str).collect();
        match words {
            Some(words) if !words.contains(&TO_BE_DECIDED) => {
                let words = words.into_iter().map(str::to_string).collect();
                found.push((point(path).key, words));
            }
            _ => {}
        }
        return;
    }
    for (name, child) in value.as_object().into_iter().flatten() {
        path.push(name.clone());
        declared(child, path, found);
        path.pop();
    }
}

/// Write the name and the address the repository has: known facts, whatever the model wrote. A
/// name the schema does not accept is left as the model wrote it, without an address, since the
/// two must agree.
pub fn identify(text: &str, name: &str, remote: &str) -> Result<String, Vec<Problem>> {
    read_draft(text)?;
    let mut document: DocumentMut = text.parse().unwrap_or_default();
    let mut known = document.clone();
    replace(&mut known["project"]["name"], name.into());
    replace(&mut known["project"]["remote"], remote.into());
    let known = known.to_string();
    if read_draft(&known).is_ok() {
        return Ok(known);
    }
    if let Some(project) = document["project"].as_table_like_mut() {
        project.remove("remote");
    }
    Ok(document.to_string())
}

/// The starting prompt followed by the answers to the questions of the model.
pub fn with_answers(prompt: &str, answers: &[(String, String)]) -> String {
    let mut text = prompt.trim_end().to_string();
    if answers.is_empty() {
        return text + "\n";
    }
    // Earlier answers are the last part: these ones join them.
    let last = text.lines().rfind(|line| line.starts_with("## "));
    if last == Some(ANSWERS) {
        text += "\n";
    } else {
        if !text.is_empty() {
            text += "\n\n";
        }
        text += &format!("{ANSWERS}\n");
    }
    for (question, answer) in answers {
        let question = question.split_whitespace().collect::<Vec<_>>().join(" ");
        text += &format!("\n- {question}\n  {answer}\n");
    }
    text
}

fn at<'d>(root: &'d mut Item, path: &[String]) -> Option<&'d mut Item> {
    let mut item = root;
    for name in path {
        item = match item {
            // The lists of the schema that hold a text to decide are lists of tables.
            Item::ArrayOfTables(_) => return None,
            _ => item.get_mut(name.as_str())?,
        };
    }
    Some(item)
}

/// Replace a value, and keep the comment beside it.
fn replace(item: &mut Item, mut value: toml_edit::Value) {
    if let Some(old) = item.as_value() {
        *value.decor_mut() = old.decor().clone();
    }
    *item = Item::Value(value);
}

/// Take the questions that have an answer off the list.
fn close(document: &mut DocumentMut, closed: &[String]) {
    let is_closed =
        |question: Option<&str>| question.is_some_and(|q| closed.iter().any(|c| c == q));
    let left = match document.get_mut("open_questions") {
        Some(Item::ArrayOfTables(tables)) => {
            tables.retain(|t| !is_closed(t.get("question").and_then(Item::as_str)));
            tables.len()
        }
        Some(Item::Value(toml_edit::Value::Array(list))) => {
            list.retain(|v| {
                let question = v.as_inline_table().and_then(|t| t.get("question"));
                !is_closed(question.and_then(toml_edit::Value::as_str))
            });
            list.len()
        }
        _ => return,
    };
    if left == 0 {
        document.remove("open_questions");
    }
}

fn list(text: &str) -> Array {
    let mut names: Vec<&str> = Vec::new();
    for name in text.split(',').map(str::trim) {
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names.into_iter().collect()
}

/// The words of a command line, with quotes as a shell reads them. Nothing is expanded, and what
/// only a shell would understand is refused rather than passed on as an argument.
fn words(line: &str) -> Result<Vec<String>, Why> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut before = ' ';
    for c in line.chars() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some(_), _) => word.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, '|' | '&' | ';' | '<' | '>' | '`') => return Err(Why::ShellSyntax),
            (None, '(' | '{' | '_' | 'a'..='z' | 'A'..='Z') if before == '$' => {
                return Err(Why::ShellSyntax)
            }
            (None, _) if c.is_whitespace() => words.extend(word.take()),
            (None, _) => word.get_or_insert_default().push(c),
        }
        before = c;
    }
    if quote.is_some() {
        return Err(Why::UnfinishedQuote);
    }
    words.extend(word);
    if words.first().is_some_and(|first| sets_variable(first)) {
        return Err(Why::ShellSyntax);
    }
    Ok(words)
}

/// `NAME=value`, which a shell reads before the program.
fn sets_variable(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAFT: &str = r#"schema_version = 1
languages = "to-be-decided" # most used first

[project]
name = "demo"
surfaces = "to-be-decided"

[workspace]
up = ["to-be-decided"]

[tests.e2e]
tool = "to-be-decided"
command = "to-be-decided"

[[open_questions]]
field = "/languages"
question = "Which languages?"

[[open_questions]]
question = "Readable offline?"

[[open_questions]]
field = "/project/name"
question = "Final name?"
"#;

    fn decide(decisions: &[(&str, &str)]) -> Result<Settled, Vec<(String, Why)>> {
        let decisions = decisions
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        settle(DRAFT, &decisions)
            .map_err(|refused| refused.into_iter().map(|r| (r.key, r.why)).collect())
    }

    #[test]
    fn what_is_open_is_listed_once_with_the_words_of_the_model() {
        let found = points(&read_draft(DRAFT).unwrap());
        let shown: Vec<_> = found
            .iter()
            .map(|p| (p.key.as_str(), p.kind, p.question.as_deref()))
            .collect();
        assert_eq!(
            shown,
            [
                ("/languages", Kind::List, Some("Which languages?")),
                ("/project/surfaces", Kind::List, None),
                ("/tests/e2e/command", Kind::Command, None),
                ("/tests/e2e/tool", Kind::Text, None),
                ("/workspace/up", Kind::Command, None),
                (
                    "?Readable offline?",
                    Kind::Question,
                    Some("Readable offline?")
                ),
                ("?Final name?", Kind::Question, Some("Final name?")),
            ]
        );
        assert!(points(&Value::Null).is_empty());
    }

    #[test]
    fn decisions_go_to_their_field_and_the_rest_stays() {
        let done = decide(&[
            ("/languages", "Rust, TypeScript,, Rust"),
            ("/project/surfaces", "ui"),
            ("/workspace/up", "./up.sh --name 'a b' \"\""),
            ("?Readable offline?", " yes "),
        ])
        .unwrap();
        let text = &done.definition;
        assert!(
            text.contains("languages = [\"Rust\", \"TypeScript\"] # most used first\n"),
            "{text}"
        );
        assert_eq!(done.answers, [("Readable offline?".into(), "yes".into())]);
        let tree = read_draft(text).unwrap();
        assert_eq!(
            tree["workspace"]["up"],
            serde_json::json!(["./up.sh", "--name", "a b", ""])
        );
        let left: Vec<_> = points(&tree).into_iter().map(|p| p.key).collect();
        assert_eq!(
            left,
            ["/tests/e2e/command", "/tests/e2e/tool", "?Final name?"]
        );
        let up = ["./up.sh", "--name", "a b", ""].map(String::from).to_vec();
        assert_eq!(commands(&tree), [("/workspace/up".to_string(), up)]);
        // Nothing decided: not a byte changes.
        assert_eq!(decide(&[]).unwrap().definition, DRAFT);
    }

    #[test]
    fn an_argument_with_a_dollar_or_an_equal_sign_is_kept() {
        for (line, argv) in [
            ("env CI=1 a", vec!["env", "CI=1", "a"]),
            ("a --port=1 cost$ $1", vec!["a", "--port=1", "cost$", "$1"]),
            ("sh -c 'a $PORT'", vec!["sh", "-c", "a $PORT"]),
            ("./a=b", vec!["./a=b"]),
        ] {
            assert_eq!(words(line).unwrap(), argv);
        }
    }

    #[test]
    fn the_last_question_takes_the_list_with_it() {
        let text = "schema_version = 1\nlanguages = [\"C\"]\nopen_questions = [{ question = \"a\" }]\n[project]\nname = \"demo\"\n";
        let decisions = BTreeMap::from([("?a".to_string(), "b".to_string())]);
        let done = settle(text, &decisions).unwrap();
        assert!(!done.definition.contains("open_questions"));
    }

    #[test]
    fn a_decision_that_cannot_be_kept_is_named_and_none_is_taken() {
        for (key, value, why) in [
            ("/workspace/up", "a && b", Why::ShellSyntax),
            ("/workspace/up", "a $(b)", Why::ShellSyntax),
            ("/workspace/up", "a --port $PORT", Why::ShellSyntax),
            ("/workspace/up", "a ${PORT}", Why::ShellSyntax),
            ("/workspace/up", "CI=1 a", Why::ShellSyntax),
            ("/workspace/up", "a 'b", Why::UnfinishedQuote),
            ("/workspace/up", "''", Why::NotValid),
            ("/project/surfaces", "ui, desktop", Why::NotValid),
            ("/languages", " , ", Why::NotValid),
            ("/tests/e2e/tool", "to-be-decided", Why::NotValid),
            ("/tests/e2e/tool", "  ", Why::NotValid),
            ("?Readable offline?", "", Why::NotValid),
            (
                "?Readable offline?",
                "with API_TOKEN=hunter2",
                Why::SecretSuspected,
            ),
            (
                "/tests/e2e/tool",
                concat!("ghp", "_0123456789abcdefghijABCDEFGHIJ012345"),
                Why::SecretSuspected,
            ),
            ("/project/name", "other", Why::Gone),
        ] {
            let mut decisions = vec![(key, value)];
            if key != "/tests/e2e/command" {
                decisions.push(("/tests/e2e/command", "npm test"));
            }
            assert_eq!(
                decide(&decisions).unwrap_err(),
                [(key.to_string(), why)],
                "{key} {value}"
            );
        }
        assert!(settle("not toml [", &BTreeMap::new()).is_err());
    }

    #[test]
    fn the_name_and_the_address_are_those_of_the_repository() {
        let text = identify(DRAFT, "site", "github/acme/site").unwrap();
        let tree = read_draft(&text).unwrap();
        assert_eq!(tree["project"]["name"], "site");
        assert_eq!(tree["project"]["remote"], "github/acme/site");
        let text = identify(&text, "-site", "github/acme/-site").unwrap();
        let tree = read_draft(&text).unwrap();
        assert_eq!(tree["project"]["name"], "site");
        assert!(tree["project"].get("remote").is_none());
        assert!(identify("languages = 3", "site", "github/acme/site").is_err());
    }

    #[test]
    fn the_answers_end_the_starting_prompt() {
        let answers = [("Offline\nreading?".to_string(), "Yes.".to_string())];
        assert_eq!(
            with_answers("An idea.\n\n", &answers),
            "An idea.\n\n## Answers\n\n- Offline reading?\n  Yes.\n"
        );
        let more = [("Sync?".to_string(), "No.".to_string())];
        assert_eq!(
            with_answers(&with_answers("An idea.", &answers), &more),
            "An idea.\n\n## Answers\n\n- Offline reading?\n  Yes.\n\n- Sync?\n  No.\n"
        );
        assert_eq!(with_answers("An idea.", &[]), "An idea.\n");
        assert!(with_answers("", &answers).starts_with("## Answers\n"));
    }
}
