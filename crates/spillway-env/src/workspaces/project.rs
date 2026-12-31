//! The projects of the environment (`<root>/[<group>/]<project>/repo`) and what a worktree of
//! one declares: its commands, its limits and the Spillway version it pins. Everything read in
//! a worktree is untrusted.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use semver::Version;
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::workspace::{ApplicableLimits, LimitOrigin};
use spillway_engine::{DeclaredLimits, ResourceLimits};
use spillway_project::definition::{self, EnvFile, Level, Severity, WorkspaceContainer};

use super::store::canonical;
use crate::machine::read_bounded;
use crate::repo::layout;

const LOCK_PATH: &str = ".spillway/lock.toml";
const MAX_LOCK_BYTES: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// `[<group>/]<project>`.
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
    pub repo: PathBuf,
}

impl Project {
    pub fn worktrees(&self) -> PathBuf {
        self.dir.join("worktrees")
    }
}

/// Every project, sorted by id: those the `repo` commands see.
pub fn all(root: &Path) -> Vec<Project> {
    layout::projects(root)
        .into_iter()
        .map(|found| Project {
            id: found.id(),
            dir: found.folder(root),
            repo: found.clone_folder(root),
            name: found.name,
        })
        .collect()
}

/// `reference`: `<project>`, `<group>/<project>`, or the absolute path of a clone.
pub fn resolve(root: &Path, reference: &str) -> Result<Project, ContractError> {
    let unknown = |why: String| ContractError::new(ErrorCode::UnknownRepo, why);
    let projects = all(root);
    let found: Vec<&Project> = if reference.starts_with('/') {
        let wanted = canonical(Path::new(reference));
        projects
            .iter()
            .filter(|p| canonical(&p.repo) == wanted)
            .collect()
    } else {
        let exact: Vec<_> = projects.iter().filter(|p| p.id == reference).collect();
        match exact[..] {
            [] if !reference.contains('/') => {
                projects.iter().filter(|p| p.name == reference).collect()
            }
            _ => exact,
        }
    };
    match found[..] {
        [project] => Ok(project.clone()),
        [] => Err(unknown(
            "no project of this environment has this name".into(),
        )),
        _ => {
            let ids: Vec<_> = found.iter().map(|p| p.id.as_str()).collect();
            Err(unknown(format!(
                "several projects have this name: {}",
                ids.join(", ")
            ))
            .detail("candidates", ids))
        }
    }
}

/// `worktree/<relative>`, if it stays inside the worktree once every link is followed.
pub fn inside(worktree: &Path, relative: &str) -> Option<PathBuf> {
    let resolved = fs::canonicalize(worktree.join(relative)).ok()?;
    resolved
        .starts_with(fs::canonicalize(worktree).ok()?)
        .then_some(resolved)
}

/// The facts of a definition this program uses.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Definition {
    pub up: Option<Vec<String>>,
    pub down: Option<Vec<String>>,
    /// Files and folders that `up` and `down` read, for their approval to cover.
    pub reads: Vec<String>,
    pub timeout_seconds: Option<u64>,
    pub limits: DeclaredLimits,
    /// For an isolated project, instead of `up` and `down`.
    pub containers: BTreeMap<String, WorkspaceContainer>,
    /// To fill in for each workspace.
    pub env_file: Option<EnvFile>,
}

impl Definition {
    /// What the project asks for, else the environment's default; never above its maximum.
    pub fn timeout(&self, default: u32, max: u32) -> std::time::Duration {
        let seconds = self.timeout_seconds.unwrap_or(default.into());
        std::time::Duration::from_secs(seconds.min(max.into()))
    }
}

fn broken(message: String) -> ContractError {
    ContractError::new(ErrorCode::HookFailed, message)
}

/// Read and validate `.spillway/project.toml`. No file: a project that declares nothing.
pub fn definition(worktree: &Path) -> Result<Definition, ContractError> {
    let file = worktree.join(definition::DEFINITION_PATH);
    match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Definition::default()),
        _ => {}
    }
    let file = inside(worktree, definition::DEFINITION_PATH).ok_or_else(|| {
        broken("the project definition cannot be read inside the worktree".into())
    })?;
    let text = read_bounded(&file, definition::MAX_BYTES as u64)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| {
            broken("the project definition is not a text file of at most 64 KiB".into())
        })?;
    parse_definition(&text)
}

fn parse_definition(text: &str) -> Result<Definition, ContractError> {
    let problems = definition::validate_toml(definition::DEFINITION_PATH, text, Level::Draft);
    if let Some(problem) = problems.iter().find(|p| p.severity == Severity::Error) {
        // Pointer and rule only: the message never repeats a rejected value at length.
        return Err(broken(format!(
            "the project definition is invalid at {}: {} (see `spillway-project check`)",
            if problem.pointer.is_empty() {
                "/"
            } else {
                &problem.pointer
            },
            problem.message
        )));
    }
    let tree: toml::Table = text
        .parse()
        .map_err(|_| broken("the project definition is not valid TOML".into()))?;
    let empty = toml::Table::new();
    let workspace = tree
        .get("workspace")
        .and_then(toml::Value::as_table)
        .unwrap_or(&empty);
    let argv = |key: &str| match workspace.get(key) {
        None => Ok(None),
        Some(toml::Value::Array(items)) => Ok(items
            .iter()
            .map(|i| i.as_str().map(str::to_string))
            .collect::<Option<Vec<_>>>()),
        Some(_) => Err(broken(format!("workspace.{key} is still to be decided"))),
    };
    let limits = workspace
        .get("limits")
        .and_then(toml::Value::as_table)
        .unwrap_or(&empty);
    let number = |v: &toml::Value| v.as_float().or_else(|| v.as_integer().map(|n| n as f64));
    let containers = definition::workspace_containers(text)
        .map_err(|_| broken("workspace.containers cannot be read".into()))?;
    let env_file = definition::workspace_env_file(text)
        .map_err(|_| broken("workspace.env_file cannot be read".into()))?;
    Ok(Definition {
        containers,
        env_file,
        up: argv("up")?,
        down: argv("down")?,
        reads: argv("reads")?.unwrap_or_default(),
        timeout_seconds: workspace
            .get("timeout_seconds")
            .and_then(toml::Value::as_integer)
            .and_then(|n| u64::try_from(n).ok()),
        limits: DeclaredLimits {
            cpus: limits.get("cpus").and_then(number),
            memory_bytes: limits
                .get("memory")
                .and_then(toml::Value::as_str)
                .and_then(memory_bytes),
            pids: limits
                .get("pids")
                .and_then(toml::Value::as_integer)
                .and_then(|n| u32::try_from(n).ok()),
        },
    })
}

/// The test commands of a definition, `tests.unit` then `tests.e2e`, with their names.
pub fn test_commands(text: &str) -> Result<Vec<(String, Vec<String>)>, ContractError> {
    parse_definition(text)?;
    let tree: toml::Table = text
        .parse()
        .map_err(|_| broken("the project definition is not valid TOML".into()))?;
    let tests = tree.get("tests").and_then(toml::Value::as_table);
    let mut commands = Vec::new();
    for name in ["unit", "e2e"] {
        let Some(test) = tests.and_then(|t| t.get(name)) else {
            continue;
        };
        let argv = test
            .get("command")
            .and_then(toml::Value::as_array)
            .and_then(|a| {
                a.iter()
                    .map(|i| i.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
            })
            .filter(|a| !a.is_empty())
            .ok_or_else(|| broken(format!("tests.{name}.command is still to be decided")))?;
        commands.push((format!("tests.{name}"), argv));
    }
    Ok(commands)
}

/// What a definition says of the runs of the project on a runner.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Runs {
    pub project_name: Option<String>,
    pub prepare: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub env_template: Option<String>,
    /// `None` too while it is to be decided.
    pub image: Option<String>,
}

pub fn runs(text: &str) -> Result<Runs, ContractError> {
    parse_definition(text)?;
    let tree: toml::Table = text
        .parse()
        .map_err(|_| broken("the project definition is not valid TOML".into()))?;
    let Some(runs) = tree.get("runs").and_then(toml::Value::as_table) else {
        return Ok(Runs::default());
    };
    let string = |v: &toml::Value| v.as_str().map(str::to_string);
    let prepare = match runs.get("prepare") {
        None => Vec::new(),
        Some(value) => value
            .as_array()
            .and_then(|items| items.iter().map(string).collect::<Option<Vec<_>>>())
            .ok_or_else(|| broken("runs.prepare is still to be decided".into()))?,
    };
    Ok(Runs {
        project_name: runs.get("project_name").and_then(string),
        prepare,
        env: runs
            .get("env")
            .and_then(toml::Value::as_table)
            .into_iter()
            .flatten()
            .filter_map(|(name, value)| Some((name.clone(), string(value)?)))
            .collect(),
        env_template: runs.get("env_template").and_then(string),
        image: runs
            .get("image")
            .and_then(string)
            .filter(|image| image != definition::TO_BE_DECIDED),
    })
}

/// The rules of a rules file that start a run, with their argv. A file with an error has none.
pub fn rule_runs(text: &str) -> Vec<(String, Vec<String>)> {
    let (rules, _) = definition::read_rules(text, None);
    rules
        .into_iter()
        .filter_map(|rule| match rule.action {
            definition::Action::Run { argv } => Some((rule.name, argv)),
            definition::Action::Agent { .. } => None,
        })
        .collect()
}

/// `<n>k`, `<n>m` or `<n>g`, in bytes.
pub fn memory_bytes(text: &str) -> Option<u64> {
    let shift = match text.chars().last()? {
        'k' => 10,
        'm' => 20,
        'g' => 30,
        _ => return None,
    };
    let number: u64 = text[..text.len() - 1].parse().ok()?;
    number.checked_mul(1 << shift)
}

/// The limits of each container: the project's where it declares them, else the environment's
/// (`SPILLWAY_WORKSPACE_CONTAINER_*`), else 1 CPU, 512m, 256 PIDs. In the form the project
/// command receives, and in the form the audit compares with.
pub fn limits(
    environment: [Option<&str>; 3],
    declared: &DeclaredLimits,
) -> Result<(ApplicableLimits, ResourceLimits), ContractError> {
    let [cpus, memory, pids] = environment;
    let cpus = cpus
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| (0.01..=1024.0).contains(v))
        .unwrap_or(1.0);
    let mut memory = memory
        .filter(|v| memory_bytes(v).is_some_and(|b| b >= ResourceLimits::MIN_MEMORY_BYTES))
        .unwrap_or("512m")
        .to_string();
    let pids = pids
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| (1..=4_194_304).contains(v))
        .unwrap_or(256);
    let refused = |e: spillway_engine::EngineError| broken(format!("workspace.limits: {e}"));
    let of_environment =
        ResourceLimits::new(cpus, memory_bytes(&memory).unwrap_or(512 << 20), pids)
            .map_err(refused)?;
    let applicable = of_environment.with_declared(declared).map_err(refused)?;
    if let Some(bytes) = declared.memory_bytes {
        memory = if bytes % (1 << 30) == 0 {
            format!("{}g", bytes >> 30)
        } else {
            format!("{}m", bytes >> 20)
        };
    }
    let origin = if *declared == DeclaredLimits::default() {
        LimitOrigin::Environment
    } else {
        LimitOrigin::Project
    };
    let shown = ApplicableLimits {
        cpus: applicable.cpus(),
        memory,
        pids: applicable.pids(),
        origin,
    };
    Ok((shown, applicable))
}

/// CPUs, memory and processes, in the form of the settings.
pub fn resources([cpus, memory, pids]: [&str; 3]) -> Result<ResourceLimits, ContractError> {
    let wrong = |why: &str| {
        ContractError::new(
            ErrorCode::NotConfigured,
            format!("SPILLWAY_AGENT_CONTAINER_*: {why}"),
        )
    };
    let (Ok(cpus), Some(memory), Ok(pids)) = (cpus.parse(), memory_bytes(memory), pids.parse())
    else {
        return Err(wrong("not a number of CPUs, a size and a number"));
    };
    ResourceLimits::new(cpus, memory, pids).map_err(|e| wrong(&e.to_string()))
}

/// Refuse a worktree that pins a newer Spillway than this one. No lock file: no minimum.
pub fn check_version(worktree: &Path, own: &str) -> Result<(), ContractError> {
    match fs::symlink_metadata(worktree.join(LOCK_PATH)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        _ => {}
    }
    let pinned = inside(worktree, LOCK_PATH)
        .and_then(|file| read_bounded(&file, MAX_LOCK_BYTES).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| text.parse::<toml::Table>().ok())
        // `version` is readable in every lock format.
        .and_then(|lock| Version::parse(lock.get("version")?.as_str()?).ok())
        .ok_or_else(|| broken(format!("cannot read the version pinned in {LOCK_PATH}")))?;
    let own =
        Version::parse(own).map_err(|e| ContractError::new(ErrorCode::Internal, e.to_string()))?;
    if own >= pinned {
        return Ok(());
    }
    Err(ContractError::new(
        ErrorCode::ProjectRequiresNewer,
        format!("the project pins Spillway {pinned}, this environment has {own}: update it first"),
    )
    .detail("required", pinned.to_string())
    .detail("version", own.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clone_at(root: &Path, path: &str) {
        fs::create_dir_all(root.join(path).join("repo")).unwrap();
    }

    #[test]
    fn a_reference_is_an_id_a_unique_name_or_a_clone_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        clone_at(root, "demo");
        clone_at(root, "shop/site");
        clone_at(root, "blog/site");
        fs::write(root.join("shop/.spillway-group"), "").unwrap();
        fs::write(root.join("blog/.spillway-group"), "").unwrap();
        let ids: Vec<_> = all(root).into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["blog/site", "demo", "shop/site"]);
        assert_eq!(resolve(root, "demo").unwrap().id, "demo");
        assert_eq!(resolve(root, "shop/site").unwrap().name, "site");
        let path = root.join("demo/repo");
        assert_eq!(resolve(root, path.to_str().unwrap()).unwrap().id, "demo");
        for bad in ["site", "nope", "../demo", "demo/../demo", "/etc", "a/b/c"] {
            let error = resolve(root, bad).unwrap_err();
            assert_eq!(error.code, ErrorCode::UnknownRepo, "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_a_project_nor_a_way_out_of_a_worktree() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        clone_at(outside.path(), "x");
        symlink(outside.path().join("x"), dir.path().join("linked")).unwrap();
        assert!(all(dir.path()).is_empty());

        let worktree = dir.path().join("wt");
        fs::create_dir_all(worktree.join(".spillway")).unwrap();
        fs::write(outside.path().join("project.toml"), "schema_version = 1").unwrap();
        symlink(
            outside.path().join("project.toml"),
            worktree.join(definition::DEFINITION_PATH),
        )
        .unwrap();
        assert_eq!(
            definition(&worktree).unwrap_err().code,
            ErrorCode::HookFailed
        );
        assert_eq!(inside(&worktree, "../.."), None);
    }

    const FULL: &str = r#"
schema_version = 1
languages = ["C"]
[project]
name = "demo"
[workspace]
up = [".spillway/up", "a b"]
down = ["true"]
reads = ["compose.yaml", ".spillway/lib"]
timeout_seconds = 7
[workspace.limits]
cpus = 2
memory = "1g"
"#;

    #[test]
    fn the_definition_gives_the_commands_and_limits() {
        let found = parse_definition(FULL).unwrap();
        assert_eq!(found.up.as_deref().unwrap(), [".spillway/up", "a b"]);
        assert_eq!(found.reads, ["compose.yaml", ".spillway/lib"]);
        assert_eq!(found.timeout(300, 1800).as_secs(), 7);
        assert_eq!(found.limits.memory_bytes, Some(1 << 30));

        let (shown, applicable) = limits([None, Some("256m"), Some("10")], &found.limits).unwrap();
        assert_eq!(
            (shown.cpus, shown.memory.as_str(), shown.pids),
            (2.0, "1g", 10)
        );
        assert_eq!(shown.origin, LimitOrigin::Project);
        assert_eq!(applicable.memory_bytes(), 1 << 30);
        let (shown, _) = limits([Some("0.5"), None, None], &DeclaredLimits::default()).unwrap();
        assert_eq!(
            (shown.cpus, shown.memory.as_str(), shown.pids),
            (0.5, "512m", 256)
        );
        assert_eq!(shown.origin, LimitOrigin::Environment);
    }

    #[test]
    fn the_environment_gives_the_time_limit_and_caps_it() {
        let asks = |seconds| Definition {
            timeout_seconds: seconds,
            ..Definition::default()
        };
        assert_eq!(asks(None).timeout(300, 1800).as_secs(), 300);
        assert_eq!(asks(None).timeout(300, 60).as_secs(), 60);
        assert_eq!(asks(Some(1800)).timeout(300, 600).as_secs(), 600);
        assert_eq!(asks(Some(7)).timeout(300, 1800).as_secs(), 7);
    }

    #[test]
    fn an_invalid_definition_runs_nothing() {
        for bad in [
            "not toml [",
            "schema_version = 1",
            &FULL.replace("[\"true\"]", "\"true\""),
            &FULL.replace("[\"true\"]", "[\"a b\"]"),
        ] {
            let error = parse_definition(bad).unwrap_err();
            assert_eq!(error.code, ErrorCode::HookFailed, "{bad}");
        }
    }

    #[test]
    fn a_newer_pinned_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        check_version(dir.path(), "0.1.0").unwrap();
        fs::create_dir(dir.path().join(".spillway")).unwrap();
        let lock = |text: &str| fs::write(dir.path().join(LOCK_PATH), text).unwrap();
        lock("lock_format = 9\nversion = \"0.1.0\"\n");
        check_version(dir.path(), "0.1.0").unwrap();
        lock("version = \"0.2.0\"\n");
        let error = check_version(dir.path(), "0.1.0").unwrap_err();
        assert_eq!(error.code, ErrorCode::ProjectRequiresNewer);
        lock("version = \"latest\"\n");
        let error = check_version(dir.path(), "0.1.0").unwrap_err();
        assert_eq!(error.code, ErrorCode::HookFailed);
    }
}
