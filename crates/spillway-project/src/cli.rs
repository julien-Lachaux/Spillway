//! The command line. Two readings: a lenient one, enough for the launcher to find the project and
//! hand over to a version that may know other options, and a strict one before running a command.

use std::ffi::OsString;

use crate::output::Problem;

pub const HELP: &str = "\
spillway-project: the base layer inside every Spillway project

Usage: spillway-project <command>

Commands (implemented progressively, see specs/):
  init       adopt Spillway in this project: managed files, lock and hook
  sync       restore the managed files of the pinned version
  check      verify they are intact (offline, read-only)
  agents     list the agents and conventions, active or not, and why
  upgrade    move the project to a newer Spillway version
  fetch      put the pinned version in your cache, for a check that never downloads
  prune      remove cached versions from your cache (never automatic)
  version    print name, version and formats as one line of JSON

  brief prompt         print the prompt that has a model describe the project
  brief import <file>  check the model's JSON answer ('-' for stdin) and write
                       it to .spillway/project.toml; when it is not valid, print
                       the message to send back to the model

Options of brief prompt:
  --starting-prompt <file>  keep your own prompt ('-' for stdin) in .spillway/
  --force                   replace the one already kept

Options of brief import:
  --force  replace an existing .spillway/project.toml

Options of init and upgrade (required):
  --version <x.y.z|latest>  init: the version to pin
  --to <x.y.z|latest>       upgrade: the version to move to
  'latest' is the newest stable release; the lock records its exact number.

Options of upgrade:
  --list                show the published stable versions instead of upgrading

Options of check, agents and fetch:
  --rev <commit>        read this commit instead of the working tree

Options of init, sync, upgrade, fetch, prune, check, agents, brief prompt and brief import:
  --project-dir <path>  use the project containing this folder (default: current folder)
  --json                print one JSON object on stdout, nothing else
  --quiet               do not print the success line

Exit status of these commands:
  0  done, or everything matches; the prompt is printed; the answer is valid and written
  1  the project or the answer has problems to fix
  2  usage error
  3  the files are newer than this version can read
  4  this machine is at fault: pinned version missing or corrupt, unreadable file

Options:
  -h, --help     print this help
  -V, --version  print the version (shared by all Spillway binaries)
";

/// What the command line asks for. The last value of a repeated option wins.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub command: Option<String>,
    pub project_dir: Option<OsString>,
    pub rev: Option<String>,
    /// `init --version`.
    pub version: Option<String>,
    /// `upgrade --to`.
    pub to: Option<String>,
    pub json: bool,
    pub quiet: bool,
    /// The model's answer (`brief import`).
    pub file: Option<OsString>,
    pub starting_prompt: Option<OsString>,
    pub force: bool,
    /// `upgrade --list`.
    pub list: bool,
    pub help: bool,
    /// The first thing this version does not understand.
    pub error: Option<String>,
}

impl Args {
    /// Read everything known, and note the first error instead of stopping there.
    pub fn read(args: &[OsString]) -> Self {
        let mut a = Self::default();
        let mut it = args.iter();
        while let Some(raw) = it.next() {
            let arg = raw.to_string_lossy();
            let (name, inline) = match arg.split_once('=') {
                Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(OsString::from(v))),
                _ => (arg.to_string(), None),
            };
            match name.as_str() {
                "--project-dir" | "--rev" | "--starting-prompt" | "--version" | "--to" => {
                    let value = inline.or_else(|| it.next().cloned());
                    match value.filter(|v| !v.is_empty()) {
                        None => a.note(format!("Option {name} needs a value.")),
                        Some(v) if name == "--project-dir" => a.project_dir = Some(v),
                        Some(v) if name == "--starting-prompt" => a.starting_prompt = Some(v),
                        Some(v) if name == "--version" => {
                            a.version = Some(v.to_string_lossy().into_owned());
                        }
                        Some(v) if name == "--to" => a.to = Some(v.to_string_lossy().into_owned()),
                        Some(v) => match v.into_string() {
                            Ok(v) if !v.starts_with('-') => a.rev = Some(v),
                            _ => a.note("Option --rev needs a commit.".into()),
                        },
                    }
                }
                "--json" if inline.is_none() => a.json = true,
                "--quiet" if inline.is_none() => a.quiet = true,
                "--force" if inline.is_none() => a.force = true,
                "--list" if inline.is_none() => a.list = true,
                "--help" | "-h" if inline.is_none() => a.help = true,
                _ if arg.starts_with('-') && arg != "-" => {
                    a.note(format!("Unknown option '{arg}'."))
                }
                _ if a.command.is_none() => a.command = Some(arg.into_owned()),
                // `brief` is a group: its command is the two words.
                _ if a.command.as_deref() == Some("brief") => {
                    a.command = Some(format!("brief {arg}"));
                }
                _ if a.file.is_none() && a.command.as_deref() == Some("brief import") => {
                    a.file = Some(raw.clone());
                }
                _ => a.note(format!("Unexpected argument '{arg}'.")),
            }
        }
        a
    }

    fn note(&mut self, message: String) {
        self.error.get_or_insert(message);
    }

    /// An option of another command: ignoring it would hide a mistake.
    fn misplaced(&self) -> Option<String> {
        let command = self.command.as_deref()?;
        let brief = matches!(command, "brief prompt" | "brief import");
        let writes = matches!(command, "init" | "sync" | "upgrade" | "prune");
        let name = match command {
            _ if self.starting_prompt.is_some() && command != "brief prompt" => "--starting-prompt",
            _ if self.force && !brief => "--force",
            _ if self.list && command != "upgrade" => "--list",
            _ if self.rev.is_some() && (brief || writes) => "--rev",
            _ if self.version.is_some() && command != "init" => "--version",
            _ if self.to.is_some() && command != "upgrade" => "--to",
            _ => return None,
        };
        Some(format!("Option {name} does not apply to {command}."))
    }

    /// The strict reading: anything unknown is a usage error.
    pub fn strict(&self) -> Result<(), Problem> {
        let both = || {
            (self.list && self.to.is_some())
                .then(|| "Options --list and --to do not go together.".to_string())
        };
        match self
            .error
            .clone()
            .or_else(|| self.misplaced())
            .or_else(both)
        {
            None => Ok(()),
            Some(e) => Err(Problem::usage(e).fix("See 'spillway-project --help'.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Args {
        Args::read(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn help_lists_the_commands() {
        for cmd in [
            "init",
            "sync",
            "check",
            "agents",
            "upgrade",
            "fetch",
            "prune",
            "version",
            "brief prompt",
            "brief import",
        ] {
            assert!(HELP.contains(&format!("\n  {cmd}")), "help misses {cmd}");
        }
    }

    #[test]
    fn options_in_both_forms_and_any_order() {
        let expected = Args {
            command: Some("check".into()),
            project_dir: Some("p q".into()),
            rev: Some("HEAD~1".into()),
            json: true,
            quiet: true,
            ..Default::default()
        };
        assert_eq!(
            read(&[
                "check",
                "--rev",
                "HEAD~1",
                "--project-dir",
                "p q",
                "--json",
                "--quiet"
            ]),
            expected
        );
        assert_eq!(
            read(&[
                "--project-dir=p q",
                "--quiet",
                "--json",
                "check",
                "--rev=HEAD~1"
            ]),
            expected
        );
        assert!(expected.strict().is_ok());
    }

    #[test]
    fn unknown_things_are_noted_but_the_rest_is_still_read() {
        let a = read(&["check", "--future", "--project-dir", "p"]);
        assert_eq!(a.project_dir, Some("p".into()));
        let e = a.strict().unwrap_err();
        assert_eq!(e.code, "invalid_usage");
        assert!(e.message.contains("--future"));
    }

    #[test]
    fn the_brief_commands() {
        let a = read(&["brief", "import", "-", "--force"]);
        assert!(a.strict().is_ok());
        assert_eq!(a.command.as_deref(), Some("brief import"));
        assert!(a.force);
        assert_eq!(a.file, Some("-".into()));
        let a = read(&["brief", "--json", "prompt", "--starting-prompt", "-"]);
        assert!(a.strict().is_ok());
        assert_eq!(a.starting_prompt, Some("-".into()));
    }

    #[test]
    fn usage_errors() {
        for args in [
            &["check", "extra"][..],
            &["check", "--rev"],
            &["check", "--rev="],
            &["check", "--rev", "--json"],
            &["check", "--project-dir"],
            &["check", "--json=1"],
            &["check", "-x"],
            &["check", "-"],
            &["check", "--force"],
            &["check", "--list"],
            &["upgrade", "--list", "--to", "1.0.0"],
            &["check", "--starting-prompt", "f"],
            &["version", "--force"],
            &["brief", "prompt", "f"],
            &["brief", "prompt", "--starting-prompt"],
            &["brief", "prompt", "--rev", "HEAD"],
            &["brief", "import", "f", "g"],
            &["brief", "import", "f", "--for-llm"],
            &["brief", "import", "f", "--rev", "HEAD"],
            &["brief", "import", "f", "--starting-prompt", "g"],
            &["check", "--version", "1.0.0"],
            &["sync", "--to", "1.0.0"],
            &["upgrade", "--version", "1.0.0"],
            &["init", "--version"],
            &["sync", "--rev", "HEAD"],
        ] {
            assert!(read(args).strict().is_err(), "{args:?}");
        }
    }
}
