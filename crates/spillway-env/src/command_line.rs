//! The arguments of the `repo`, `group`, `identity`, `trust` and `environment request-*` commands on
//! the command line, turned into the arguments of the RPC form.

use serde_json::{json, Map, Value};

/// What follows `<group> <verb>`. The error is a usage message.
pub fn args(command: &str, rest: &[&str]) -> Result<Map<String, Value>, String> {
    let mut args = Map::new();
    let mut names: &[&str] = match command {
        "repo.prepare" | "repo.clone" => &["url"],
        "repo.check" | "repo.remove" => &["project"],
        "repo.move" => &["project", "group"],
        "trust.add" | "trust.remove" => &["repository"],
        "group.set" | "group.sync" => &["name"],
        "identity.show" | "identity.export" => &["model"],
        "environment.request-update" => &["version"],
        "environment.request-runner" => &["runner"],
        _ => &[],
    };
    let mut emails = Map::new();
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        match (command, *word) {
            ("environment.request-runner", "--none") => set(&mut args, "runner", Value::Null)?,
            ("repo.prepare", "--rotate") => set(&mut args, "rotate", json!(true))?,
            ("repo.remove", "--force") => set(&mut args, "force", json!(true))?,
            ("repo.move", "--root") => set(&mut args, "group", Value::Null)?,
            ("group.set", "--no-context") => set(&mut args, "context", Value::Null)?,
            ("group.set", "--description" | "--context") | ("group.sync", "--context") => {
                let value = words
                    .next()
                    .ok_or_else(|| format!("{word} needs a value"))?;
                set(&mut args, &word[2..], json!(value))?;
            }
            ("identity.show" | "identity.export", "--human") => {
                set(&mut args, "human", json!(true))?;
            }
            ("identity.setup", "--github-email" | "--gitlab-email") => {
                let forge = if *word == "--github-email" {
                    "github"
                } else {
                    "gitlab"
                };
                let value = words
                    .next()
                    .ok_or_else(|| format!("{word} needs a value"))?;
                set(&mut emails, forge, json!(value))?;
            }
            // What is typed here may be an address: it is not repeated.
            ("environment.request-limit", "--max-workspaces" | "--max-runs") => {
                let name = if *word == "--max-runs" {
                    "max_runs"
                } else {
                    "max_workspaces"
                };
                let value = words
                    .next()
                    .and_then(|v| v.parse::<u32>().ok())
                    .ok_or_else(|| format!("{word} needs a number"))?;
                set(&mut args, name, json!(value))?;
            }
            ("identity.setup", _) => {
                return Err("identity setup takes --github-email and --gitlab-email".into());
            }
            (_, option) if option.starts_with('-') => {
                return Err(format!("unknown option {option:?}"));
            }
            ("environment.request-roles", value) if !value.starts_with('-') => {
                let roles: Vec<_> = value.split(',').collect();
                set(&mut args, "roles", json!(roles))?;
            }
            (_, value) => {
                let (name, others) = names
                    .split_first()
                    .ok_or_else(|| format!("unexpected argument {value:?}"))?;
                set(&mut args, name, json!(value))?;
                names = others;
            }
        }
    }
    if command == "identity.setup" {
        args.insert("emails".into(), Value::Object(emails));
    }
    Ok(args)
}

fn set(args: &mut Map<String, Value>, name: &str, value: Value) -> Result<(), String> {
    match args.insert(name.into(), value) {
        None => Ok(()),
        Some(_) => Err(format!("{name} is given twice")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(command: &str, line: &str) -> Result<Value, String> {
        let words: Vec<_> = line.split_whitespace().collect();
        args(command, &words).map(Value::Object)
    }

    #[test]
    fn positionals_and_options_become_rpc_arguments() {
        for (command, line, expected) in [
            (
                "repo.prepare",
                "u --rotate",
                json!({"url":"u","rotate":true}),
            ),
            (
                "repo.remove",
                "--force p",
                json!({"project":"p","force":true}),
            ),
            ("repo.move", "p g", json!({"project":"p","group":"g"})),
            ("repo.move", "p --root", json!({"project":"p","group":null})),
            (
                "group.set",
                "g --description d --context u",
                json!({"name":"g","description":"d","context":"u"}),
            ),
            (
                "group.set",
                "g --no-context",
                json!({"name":"g","context":null}),
            ),
            (
                "group.sync",
                "g --context u",
                json!({"name":"g","context":"u"}),
            ),
            ("trust.add", "g/o/r", json!({"repository":"g/o/r"})),
            ("identity.export", "--human", json!({"human":true})),
            (
                "environment.request-roles",
                "dev,runner",
                json!({"roles":["dev","runner"]}),
            ),
            (
                "environment.request-runner",
                "--none",
                json!({"runner":null}),
            ),
            (
                "identity.setup",
                "--github-email a@b --gitlab-email c@d",
                json!({"emails":{"github":"a@b","gitlab":"c@d"}}),
            ),
        ] {
            assert_eq!(parse(command, line), Ok(expected), "{command} {line}");
        }
    }

    #[test]
    fn a_misplaced_address_is_not_repeated() {
        for line in ["jane@example.com", "--github-email=jane@example.com"] {
            let error = parse("identity.setup", line).unwrap_err();
            assert!(!error.contains("jane"), "{error}");
        }
    }

    #[test]
    fn wrong_usage_is_refused() {
        for (command, line) in [
            ("repo.list", "x"),
            ("repo.clone", "a b"),
            ("trust.list", "x"),
            ("trust.add", "a b"),
            ("trust.remove", "a --force"),
            ("repo.clone", "u --rotate"),
            ("repo.move", "p g --root"),
            ("group.set", "g --context u --no-context"),
            ("group.set", "g --description"),
            ("group.sync", "g h"),
            ("group.sync", "g --no-context"),
            ("identity.setup", "--github-email"),
            ("identity.status", "--human"),
        ] {
            assert!(parse(command, line).is_err(), "{command} {line}");
        }
    }
}
