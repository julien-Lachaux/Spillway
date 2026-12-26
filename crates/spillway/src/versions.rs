//! Which version of Spillway each environment runs, and whether a newer one is published. Read
//! only: updating stays a request to the environment, or `spillway-env install`.

use std::thread;

use semver::Version;
use spillway_common::environment::Role;
use spillway_common::release::{self, Curl, Http, RELEASES};
use spillway_common::request::Actor;
use spillway_routing::plain;

use crate::client::{self, Environment, Problem};
use crate::environments::LOCAL;
use crate::transport::Program;

const MAX_LIST_BYTES: usize = 8 * 1024 * 1024;

/// What an installed program is, next to the newest stable release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    UpToDate,
    /// Blocks nothing.
    UpdateAvailable,
    /// The contract ranges do not meet: every action is blocked.
    Incompatible,
    /// The program did not answer, or there is no release to compare with.
    Unknown,
}

impl Standing {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UpToDate => "up-to-date",
            Self::UpdateAvailable => "update-available",
            Self::Incompatible => "incompatible",
            Self::Unknown => "unknown",
        }
    }
}

/// One program on one environment.
#[derive(Debug)]
pub struct Installed {
    pub program: &'static str,
    pub environment: String,
    /// `None`: it did not answer.
    pub version: Option<String>,
    pub standing: Standing,
    /// Why it is unknown or incompatible, when the program is the cause.
    pub reason: Option<String>,
}

/// The newest stable release, asked to GitHub without any account. `None`: none is published.
pub fn latest() -> Result<Option<Version>, String> {
    latest_from(&Curl {
        program: "curl".into(),
        user_agent: "spillway",
        // Windows: without the system's variables, `curl` cannot open a connection.
        clean_env: false,
    })
}

fn latest_from(http: &dyn Http) -> Result<Option<Version>, String> {
    let list = release::text(http, RELEASES, MAX_LIST_BYTES)
        .map_err(|e| format!("cannot read the releases: {}", plain(&e.to_string())))?;
    release::stable_versions(&list)
        .map(|versions| versions.into_iter().next())
        .ok_or_else(|| "the list of releases is not understood".into())
}

/// A version newer than the newest release (a build from the sources) is up to date.
fn standing(version: &str, latest: Option<&Version>) -> Standing {
    match (Version::parse(version), latest) {
        (Ok(installed), Some(latest)) if installed < *latest => Standing::UpdateAvailable,
        (Ok(_), Some(_)) => Standing::UpToDate,
        _ => Standing::Unknown,
    }
}

/// Whether `wanted` is a stable release newer than `installed`: the only version an update may
/// be asked to.
pub fn is_update(installed: &str, wanted: &str) -> bool {
    Version::parse(wanted).is_ok_and(|w| {
        w.pre.is_empty() && standing(installed, Some(&w)) == Standing::UpdateAvailable
    })
}

/// The client, then the programs of every environment, read at the same time; the order is kept.
pub fn installed(
    environments: &[Environment],
    latest: Option<&Version>,
    actor: &Actor,
) -> Vec<Installed> {
    let own = spillway_common::version();
    let client = Installed {
        program: "spillway",
        environment: LOCAL.into(),
        version: Some(own.into()),
        standing: standing(own, latest),
        reason: None,
    };
    let programs = thread::scope(|scope| {
        let calls: Vec<_> = environments
            .iter()
            .map(|e| scope.spawn(move || of(e, latest, actor)))
            .collect();
        calls
            .into_iter()
            .zip(environments)
            .flat_map(|(call, e)| {
                call.join().unwrap_or_else(|_| {
                    let problem = Problem::Unreachable("internal error".into());
                    vec![failed(e, Program::Env, &problem)]
                })
            })
            .collect::<Vec<_>>()
    });
    std::iter::once(client).chain(programs).collect()
}

fn of(environment: &Environment, latest: Option<&Version>, actor: &Actor) -> Vec<Installed> {
    let env = one(environment, Program::Env, latest);
    let answers = !matches!(env.standing, Standing::Incompatible) && env.version.is_some();
    let mut list = vec![env];
    if environment.remote.is_none() {
        // The workstation runs its own orchestrator whatever its roles say.
        let orchestrator = one(environment, Program::Orchestrator, latest);
        let absent = orchestrator
            .reason
            .as_deref()
            .is_some_and(|why| why.contains("cannot start spillway-orchestrator"));
        if !absent {
            list.push(orchestrator);
        }
        return list;
    }
    let roles = answers
        .then(|| environment.info(actor).ok())
        .flatten()
        .or_else(|| client::cached(&environment.name).info)
        .and_then(|info| info.roles);
    if roles.is_some_and(|r| r.contains(&Role::Orchestrator)) {
        list.push(one(environment, Program::Orchestrator, latest));
    }
    list
}

fn one(environment: &Environment, program: Program, latest: Option<&Version>) -> Installed {
    let answer = match environment.installed(program) {
        Ok(answer) => answer,
        Err(problem) => return failed(environment, program, &problem),
    };
    let blocked = client::compatible(&answer).err();
    Installed {
        program: program.name(),
        environment: environment.name.clone(),
        standing: match blocked {
            Some(_) => Standing::Incompatible,
            None => standing(&answer.version, latest),
        },
        version: Some(answer.version),
        reason: blocked.map(|p| p.text()),
    }
}

fn failed(environment: &Environment, program: Program, problem: &Problem) -> Installed {
    Installed {
        program: program.name(),
        environment: environment.name.clone(),
        version: None,
        standing: Standing::Unknown,
        reason: Some(problem.text()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Write};

    struct Page(Result<&'static str, &'static str>);

    impl Http for Page {
        fn get(&self, url: &str, out: &mut dyn Write) -> io::Result<()> {
            assert_eq!(url, RELEASES);
            out.write_all(self.0.map_err(io::Error::other)?.as_bytes())
        }
    }

    #[test]
    fn the_newest_release_none_and_a_failure_are_told_apart() {
        let list = r#"[{"tag_name":"v0.4.0","draft":false,"prerelease":false},
                       {"tag_name":"v0.5.0","draft":false,"prerelease":false}]"#;
        assert_eq!(
            latest_from(&Page(Ok(list))),
            Ok(Some(Version::new(0, 5, 0)))
        );
        assert_eq!(latest_from(&Page(Ok("[]"))), Ok(None));
        assert!(latest_from(&Page(Ok("{}"))).is_err());
        let e = latest_from(&Page(Err("offline\u{1b}"))).unwrap_err();
        assert!(e.contains("offline") && !e.contains('\u{1b}'), "{e}");
    }

    #[test]
    fn only_a_newer_stable_release_is_an_update() {
        assert!(is_update("0.9.0", "0.10.0"));
        for wanted in ["0.9.0", "0.8.0", "0.10.0-rc.1", "latest", ""] {
            assert!(!is_update("0.9.0", wanted), "{wanted}");
        }
        assert!(!is_update("unreadable", "1.0.0"));
    }

    #[test]
    fn a_version_is_compared_as_semver() {
        let latest = Version::new(0, 10, 0);
        for (version, expected) in [
            ("0.9.0", Standing::UpdateAvailable),
            ("0.10.0-rc.1", Standing::UpdateAvailable),
            ("0.10.0", Standing::UpToDate),
            ("0.11.0", Standing::UpToDate),
            ("unreadable", Standing::Unknown),
        ] {
            assert_eq!(standing(version, Some(&latest)), expected, "{version}");
        }
        assert_eq!(standing("0.9.0", None), Standing::Unknown);
    }
}
