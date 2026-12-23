//! The command line: `<command> [<id>] [--option value]...`. Errors never repeat what was typed
//! as a value.

use std::collections::BTreeMap;

pub const HELP: &str = "\
spillway-log: the journal of agent attempts on this machine

Usage:
  spillway-log start --task <id> --repo <owner/repo> --type <type> --level <n>
        --model <provider/model@version> --agent <agent> --language <id>
        --lane agent|single --picked-by matrix|escalation|fallback-up|operator
        [--project <id>] [--escalated-from <attempt-id>] [--approval <approval-id>]
  spillway-log finish <attempt-id> --outcome done|gave-up|quota|error
        --tests-first-pass yes|no --attempts <n> --escalated yes|no
        --tokens-in <n|unknown> --tokens-out <n|unknown>
  spillway-log review <attempt-id> --verdict accepted|changes|rejected
        --reviewer <provider/model@version|operator>
  spillway-log approve --task <id> --repo <owner/repo> --level <n> --by <who>
        [--reason <text>]
  spillway-log show <attempt-id>
  spillway-log chain <task-id>
  spillway-log stats [--agent <agent>] [--language <id>] [--level <n>]
        [--model <provider/model@version>] [--type <type>] [--since YYYY-MM-DD]
        [--file <journal>]...

Options:
      --json     print JSON
  -h, --help     print this help
  -V, --version  print the version (shared by all Spillway binaries)

When the matrix file exists (spillway/routing.toml under $XDG_CONFIG_HOME or ~/.config,
%APPDATA% on Windows), start and approve refuse a level it does not declare, and start needs
--approval at the highest level unless the project or the agent role has it by default.
An approval is of one task of one repository; it serves every attempt of that task.

The journal is ~/.local/state/spillway/attempts.jsonl (metadata only: no prompt, code or key).
";

#[derive(Debug, Default)]
pub struct Args {
    pub json: bool,
    /// `--file` is the one option that can be repeated.
    pub files: Vec<String>,
    positionals: Vec<String>,
    options: BTreeMap<String, String>,
}

impl Args {
    /// Read what follows the command.
    pub fn read(words: &[String]) -> Result<Self, String> {
        let mut args = Self::default();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            if word == "--json" {
                args.json = true;
            } else if let Some(option) = word.strip_prefix("--") {
                let (name, value) = match option.split_once('=') {
                    Some((name, value)) => (name, value.to_string()),
                    None => {
                        let value = words
                            .next()
                            .filter(|v| !v.starts_with("--"))
                            .ok_or("an option is missing its value")?;
                        (option, value.clone())
                    }
                };
                if name == "file" {
                    args.files.push(value);
                } else if args.options.insert(name.to_string(), value).is_some() {
                    return Err("an option is given twice".into());
                }
            } else {
                args.positionals.push(word.clone());
            }
        }
        Ok(args)
    }

    /// The single positional argument.
    pub fn one(&mut self, what: &str) -> Result<String, String> {
        match self.positionals.len() {
            1 => Ok(self.positionals.remove(0)),
            _ => Err(format!("give exactly one {what}")),
        }
    }

    pub fn optional(&mut self, name: &str) -> Option<String> {
        self.options.remove(name)
    }

    pub fn required(&mut self, name: &str) -> Result<String, String> {
        self.optional(name)
            .ok_or_else(|| format!("--{name} is required"))
    }

    pub fn number(&mut self, name: &str) -> Result<u64, String> {
        let value = self.required(name)?;
        digits(&value).ok_or_else(|| format!("--{name} must be a whole number"))
    }

    pub fn level(&mut self) -> Result<u32, String> {
        let level = u32::try_from(self.number("level")?).unwrap_or(u32::MAX);
        crate::fields::level(level)?;
        Ok(level)
    }

    pub fn optional_level(&mut self) -> Result<Option<u32>, String> {
        if self.options.contains_key("level") {
            self.level().map(Some)
        } else {
            Ok(None)
        }
    }

    /// Once everything expected was taken: anything left is a mistake.
    pub fn done(&self) -> Result<(), String> {
        if self.options.is_empty() && self.positionals.is_empty() && self.files.is_empty() {
            Ok(())
        } else {
            Err("unknown option or extra argument (see --help)".into())
        }
    }
}

/// Digits only: no sign, no space.
pub fn digits(value: &str) -> Option<u64> {
    value
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| value.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Args, String> {
        let words: Vec<String> = line.split(' ').map(String::from).collect();
        Args::read(&words)
    }

    #[test]
    fn options_positionals_and_json() {
        let mut args = read("abc --verdict=accepted --json --reviewer operator").unwrap();
        assert!(args.json);
        assert_eq!(args.one("id").unwrap(), "abc");
        assert_eq!(args.required("verdict").unwrap(), "accepted");
        assert!(args.done().is_err(), "--reviewer is left");
        assert_eq!(args.required("reviewer").unwrap(), "operator");
        assert!(args.done().is_ok());
    }

    #[test]
    fn only_file_can_be_repeated() {
        let args = read("--file a --file=b").unwrap();
        assert_eq!(args.files, ["a", "b"]);
        assert!(args.done().is_err(), "a command that takes no file");
    }

    #[test]
    fn mistakes_are_refused() {
        for bad in ["--a", "--a --b 1", "--a 1 --a 2"] {
            assert!(read(bad).is_err(), "{bad}");
        }
        for bad in ["-1", "+1", "1.0", "x", "", "99999999999999999999"] {
            assert!(digits(bad).is_none() || bad.is_empty(), "{bad}");
        }
        assert!(read("--level 0").unwrap().level().is_err());
        assert!(read("--level 4294967297").unwrap().level().is_err());
    }
}
