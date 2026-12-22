//! The command line. Two readings: a lenient one, enough for the launcher to find the project and
//! hand over to a version that may know other options, and a strict one before running a command.

use std::ffi::OsString;

use crate::output::Problem;

pub const HELP: &str = "\
spillway-project: the base layer inside every Spillway project

Usage: spillway-project <command>

Commands (implemented progressively, see specs/):
  init       install the Spillway-managed files in this project (not implemented yet)
  sync       re-apply them after a Spillway update (not implemented yet)
  check      verify they are intact (offline, read-only)
  upgrade    update them to a newer pinned Spillway version (not implemented yet)
  version    print name, version and formats as one line of JSON

Options of check:
  --rev <commit>        check this commit instead of the working tree
  --project-dir <path>  use the project containing this folder (default: current folder)
  --json                print one JSON object on stdout, nothing else
  --quiet               do not print the success line

Exit status of check:
  0  everything matches
  1  the project has problems to fix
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
    pub json: bool,
    pub quiet: bool,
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
                "--project-dir" | "--rev" => {
                    let value = inline.or_else(|| it.next().cloned());
                    match value.filter(|v| !v.is_empty()) {
                        None => a.note(format!("Option {name} needs a value.")),
                        Some(v) if name == "--project-dir" => a.project_dir = Some(v),
                        Some(v) => match v.into_string() {
                            Ok(v) if !v.starts_with('-') => a.rev = Some(v),
                            _ => a.note("Option --rev needs a commit.".into()),
                        },
                    }
                }
                "--json" if inline.is_none() => a.json = true,
                "--quiet" if inline.is_none() => a.quiet = true,
                "--help" | "-h" if inline.is_none() => a.help = true,
                _ if arg.starts_with('-') => a.note(format!("Unknown option '{arg}'.")),
                _ if a.command.is_none() => a.command = Some(arg.into_owned()),
                _ => a.note(format!("Unexpected argument '{arg}'.")),
            }
        }
        a
    }

    fn note(&mut self, message: String) {
        self.error.get_or_insert(message);
    }

    /// The strict reading: anything unknown is a usage error.
    pub fn strict(&self) -> Result<(), Problem> {
        match &self.error {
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
        for cmd in ["init", "sync", "check", "upgrade", "version"] {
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
    fn usage_errors() {
        for args in [
            &["check", "extra"][..],
            &["check", "--rev"],
            &["check", "--rev="],
            &["check", "--rev", "--json"],
            &["check", "--project-dir"],
            &["check", "--json=1"],
            &["check", "-x"],
        ] {
            assert!(read(args).strict().is_err(), "{args:?}");
        }
    }
}
