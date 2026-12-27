//! The arguments of these commands, from the command line or from a request.

use serde_json::{Map, Value};
use spillway_common::envelope::ContractError;
use spillway_common::request::Request;

use super::approval;

const MAX_ARGUMENT_BYTES: usize = 4096;
const DEFAULT_TAIL: u32 = 200;

/// Command, positional arguments in order, options with a value, flags.
type Shape = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
    &'static [&'static str],
);

const SHAPES: [Shape; 25] = [
    (
        "project.approve",
        &["project"],
        &["workspace", "fingerprint", "commands"],
        &[],
    ),
    (
        "project.review",
        &["project"],
        &["workspace"],
        &["pending", "contents"],
    ),
    ("workspace.list", &[], &["project"], &[]),
    ("workspace.show", &["slug"], &[], &[]),
    ("workspace.up", &["repo", "branch"], &["base"], &[]),
    ("workspace.down", &["slug"], &[], &["force"]),
    ("workspace.stats", &["slug"], &[], &[]),
    ("workspace.logs", &["slug"], &["container", "tail"], &[]),
    ("worktree.list", &[], &["project"], &[]),
    ("worktree.remove", &["path"], &[], &["force"]),
    ("route.list", &[], &[], &["probe"]),
    ("route.remove", &["address"], &[], &[]),
    (
        "agent.start",
        &["slug"],
        &[
            "role",
            "provider",
            "model",
            "brief",
            "attempt",
            "timeout_seconds",
        ],
        &["top_level"],
    ),
    ("agent.show", &["slug"], &[], &[]),
    ("agent.stop", &["slug"], &[], &[]),
    ("agent.logs", &["slug"], &["tail"], &[]),
    ("workspace.changes", &["slug"], &["base"], &[]),
    ("provider.check", &[], &["provider"], &["test"]),
    ("project.definition", &["project"], &["base"], &["fetch"]),
    ("project.run-settings", &["project"], &["base"], &[]),
    ("workspace.tests-start", &["slug"], &["base"], &[]),
    ("workspace.tests-show", &["slug"], &["tail"], &[]),
    ("project.refs", &["project"], &[], &[]),
    (
        "rule.start",
        &["project", "rule"],
        &["base", "commit", "id"],
        &[],
    ),
    ("rule.show", &["id"], &["tail"], &[]),
];

fn shape(command: &str) -> Option<&'static Shape> {
    SHAPES.iter().find(|s| s.0 == command)
}

/// The `args` object of what follows `<group> <verb>`. Missing arguments are reported when the
/// command runs, as for a request.
pub fn from_cli(command: &str, rest: &[&str]) -> Result<Map<String, Value>, ContractError> {
    let wrong = |what: String| ContractError::invalid(format!("{what} (see spillway-env --help)"));
    let Some((_, positional, values, flags)) = shape(command) else {
        return Err(wrong(format!("{command} takes no argument")));
    };
    let mut positional = positional.iter();
    let mut args = Map::new();
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        let (name, value) = match word.strip_prefix("--") {
            Some(option) => {
                let (name, attached) = match option.split_once('=') {
                    Some((name, value)) => (name, Some(value)),
                    None => (option, None),
                };
                // A brief is too long for a command line: it is read from a file.
                let from_file = command == "agent.start" && name == "brief-file";
                let copied = command == "project.approve" && name == "from";
                let name = match name {
                    "brief-file" if from_file => "brief",
                    "from" if copied => "commands",
                    "commands" => "",
                    "timeout-seconds" => "timeout_seconds",
                    "top-level" => "top_level",
                    name => name,
                };
                let value = if values.contains(&name) {
                    let value = attached.or_else(|| words.next().copied());
                    let value = value.ok_or_else(|| wrong(format!("--{name} needs a value")))?;
                    match name {
                        "tail" | "attempt" | "timeout_seconds" => value
                            .parse::<u32>()
                            .map(Value::from)
                            .map_err(|_| wrong(format!("--{name} needs a number")))?,
                        "brief" if from_file => std::fs::read_to_string(value)
                            .map(Value::from)
                            .map_err(|e| wrong(format!("cannot read the brief: {e}")))?,
                        "commands" => approval::read_copy(value).map_err(wrong)?,
                        _ => value.into(),
                    }
                } else if flags.contains(&name) && attached.is_none() {
                    true.into()
                } else {
                    return Err(wrong(format!("unknown option {word:?}")));
                };
                (name, value)
            }
            None if word.starts_with('-') => return Err(wrong(format!("unknown option {word:?}"))),
            None => {
                let name = positional
                    .next()
                    .ok_or_else(|| wrong(format!("unexpected argument {word:?}")))?;
                (*name, (*word).into())
            }
        };
        if args.insert(name.into(), value).is_some() {
            return Err(wrong(format!("{name} is given twice")));
        }
    }
    // A path to a clone or a worktree, given from the current folder.
    for name in ["repo", "path"] {
        if let Some(Value::String(path)) = args.get(name) {
            if path == "." || path.starts_with("./") || path.starts_with("../") {
                let absolute = std::fs::canonicalize(path)
                    .ok()
                    .and_then(|p| p.to_str().map(str::to_string))
                    .ok_or_else(|| wrong(format!("no folder at {path:?}")))?;
                args.insert(name.into(), absolute.into());
            }
        }
    }
    Ok(args)
}

/// The arguments of a request, its names already checked.
pub struct Args<'a>(&'a Request);

impl<'a> Args<'a> {
    pub fn check(request: &'a Request) -> Result<Self, ContractError> {
        let known: Vec<&str> = shape(&request.command)
            .map(|(_, a, b, c)| [*a, *b, *c].concat())
            .unwrap_or_default();
        request.allow_args(&known)?;
        Ok(Self(request))
    }

    fn wrong(&self, name: &str, expected: &str) -> ContractError {
        ContractError::invalid(format!("{}: `{name}` {expected}", self.0.command))
            .detail("argument", name)
    }

    /// An optional string; `null` is the same as absent.
    pub fn text(&self, name: &str) -> Result<Option<&'a str>, ContractError> {
        match self.0.args.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text))
                if !text.is_empty()
                    && text.len() <= MAX_ARGUMENT_BYTES
                    && !text.chars().any(char::is_control) =>
            {
                Ok(Some(text))
            }
            Some(_) => Err(self.wrong(name, "must be a short, non-empty string")),
        }
    }

    pub fn required(&self, name: &str) -> Result<&'a str, ContractError> {
        self.text(name)?
            .ok_or_else(|| self.wrong(name, "is required"))
    }

    pub fn flag(&self, name: &str) -> Result<bool, ContractError> {
        match self.0.args.get(name) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(value)) => Ok(*value),
            Some(_) => Err(self.wrong(name, "must be true or false")),
        }
    }

    pub fn tail(&self) -> Result<u32, ContractError> {
        match self.0.args.get("tail") {
            None | Some(Value::Null) => Ok(DEFAULT_TAIL),
            Some(value) => value
                .as_u64()
                .filter(|n| *n <= u64::from(spillway_engine::MAX_LOG_TAIL))
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| self.wrong("tail", "must be a number, 5000 at most")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spillway_common::request::Actor;

    #[test]
    fn every_command_has_a_shape() {
        for command in super::super::COMMANDS {
            assert!(shape(command).is_some(), "{command}");
        }
    }

    #[test]
    fn a_command_line_becomes_the_same_args_as_a_request() {
        let parse = |command, line: &str| {
            let words: Vec<_> = line.split_whitespace().collect();
            from_cli(command, &words).map(Value::Object)
        };
        assert_eq!(
            parse("workspace.logs", "--tail 3 demo --container=c").unwrap(),
            serde_json::json!({"slug": "demo", "tail": 3, "container": "c"})
        );
        assert_eq!(
            parse("workspace.up", "demo feat --base=main").unwrap(),
            serde_json::json!({"repo": "demo", "branch": "feat", "base": "main"})
        );
        for (command, line) in [
            ("workspace.show", "a b"),
            ("workspace.show", "a --force"),
            ("workspace.down", "a --force=yes"),
            ("workspace.down", "-f a"),
            ("workspace.logs", "a --tail x"),
            ("workspace.logs", "a --tail"),
            ("workspace.logs", "a --tail 1 --tail 2"),
        ] {
            assert!(parse(command, line).is_err(), "{command} {line}");
        }
    }

    #[test]
    fn arguments_are_typed_and_bounded() {
        let request = |args: Value| Request {
            command: "workspace.logs".into(),
            actor: Actor::Unknown,
            args: args.as_object().unwrap().clone(),
        };
        for bad in [
            serde_json::json!({"slug": 3}),
            serde_json::json!({"slug": ""}),
            serde_json::json!({"slug": "a\nb"}),
            serde_json::json!({"slug": "a".repeat(5000)}),
        ] {
            let request = request(bad);
            assert!(Args::check(&request).unwrap().required("slug").is_err());
        }
        let many = request(serde_json::json!({"tail": 5001, "force": true}));
        assert!(Args::check(&many).is_err(), "force is not one of logs");
        let many = request(serde_json::json!({"tail": 5001}));
        assert!(Args::check(&many).unwrap().tail().is_err());
    }
}
