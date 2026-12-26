//! The Podman adapter: drives the `podman` CLI with JSON output, as the agent account.
//!
//! Arguments only, never a shell; a time limit on every call; output capped in size and parsed
//! with strict types. This is the only module that knows Podman.

mod args;
mod exec;
mod parse;
mod seccomp;
mod unit;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::OnceCell;

use crate::{
    satisfies, Capabilities, CapabilityName, ContainerEngine, ContainerId, ContainerInfo,
    ContainerPosture, ContainerSpec, ContainerStats, DnsLabel, EngineCheck, EngineError,
    EngineKind, ExitOutcome, GroupName, GroupSpec, ImageId, ImageRef, LogLine, LogQuery,
    NetworkInfo, NetworkName, NetworkSpec, PullPolicy, RemoveOpts, Removed, Selector, VolumeInfo,
    VolumeName, VolumeSpec,
};
use exec::{Exec, ProcessExec};
pub use unit::{proxy_unit, unit_path, ProxyUnit, UnitFile};

pub const PODMAN_KIND: EngineKind = EngineKind::new("podman");

/// Oldest version supported, as (major, minor): `podman update --restart`, which removes a
/// restart policy, appeared in 5.1.
const MIN_VERSION: (u32, u32) = (5, 1);

/// Containers whose stats are asked for in one call, to bound the command line.
const STATS_BATCH: usize = 100;

#[derive(Debug, Clone)]
pub struct PodmanConfig {
    /// Absolute path of the CLI: it is never looked up in `PATH`.
    pub program: PathBuf,
    /// Absolute path of `systemd-run`, for the containers of a group.
    pub scope_program: PathBuf,
    /// The network shared with the proxy, looked at by `check`.
    pub edge_network: NetworkName,
    /// Time limit of a call, on top of the time the operation itself was given.
    pub call_timeout: Duration,
    /// Time limit of an image pull.
    pub pull_timeout: Duration,
}

impl PodmanConfig {
    pub fn new(edge_network: NetworkName) -> Self {
        Self {
            program: PathBuf::from("/usr/bin/podman"),
            scope_program: PathBuf::from("/usr/bin/systemd-run"),
            edge_network,
            call_timeout: Duration::from_secs(60),
            pull_timeout: Duration::from_secs(600),
        }
    }
}

pub struct PodmanEngine {
    config: PodmanConfig,
    exec: Box<dyn Exec>,
    /// Facts read once: they do not change while the program runs.
    facts: OnceCell<Facts>,
}

#[derive(Debug, Clone)]
struct Facts {
    capabilities: Capabilities,
    /// Path of the engine's API socket, whether it listens or not.
    socket: Option<PathBuf>,
    /// The seccomp profile it gives to containers. `None`: not enabled.
    seccomp: Option<PathBuf>,
    storage: parse::Storage,
}

fn answer(output: exec::Output) -> Result<Vec<u8>, EngineError> {
    if output.success {
        Ok(output.stdout)
    } else {
        Err(parse::error(&output.stderr))
    }
}

impl PodmanEngine {
    /// Does not contact the engine; use [`ContainerEngine::check`] for that.
    pub fn new(config: PodmanConfig) -> Result<Self, EngineError> {
        if !config.program.is_absolute() || !config.scope_program.is_absolute() {
            return Err(EngineError::InvalidSpec(
                "the path of the engine CLI must be absolute".into(),
            ));
        }
        let exec = Box::new(ProcessExec::new(
            config.program.clone(),
            config.scope_program.clone(),
        ));
        Ok(Self::with_exec(config, exec))
    }

    fn with_exec(config: PodmanConfig, exec: Box<dyn Exec>) -> Self {
        Self {
            config,
            exec,
            facts: OnceCell::new(),
        }
    }

    async fn call(&self, args: Vec<String>) -> Result<Vec<u8>, EngineError> {
        self.call_within(args, Some(self.config.call_timeout)).await
    }

    async fn call_within(
        &self,
        args: Vec<String>,
        limit: Option<Duration>,
    ) -> Result<Vec<u8>, EngineError> {
        answer(self.exec.run(&args, limit).await?)
    }

    async fn read_facts(&self) -> Result<Facts, EngineError> {
        let version = self.call(args::strings(["version", "--format", "json"]));
        let info = self.call(args::strings(["info", "--format", "json"]));
        let (version, info) = tokio::try_join!(version, info)?;
        parse::facts(&version, &info)
    }

    async fn facts(&self) -> Result<&Facts, EngineError> {
        self.facts.get_or_try_init(|| self.read_facts()).await
    }

    /// Refuse before anything is created.
    async fn require(&self, names: &[CapabilityName]) -> Result<&Facts, EngineError> {
        let facts = self.facts().await?;
        match satisfies(&facts.capabilities, names) {
            Ok(()) => Ok(facts),
            Err(missing) => Err(EngineError::Unsupported(missing[0])),
        }
    }

    async fn inspect_one(&self, id: &ContainerId) -> Result<parse::Inspected, EngineError> {
        parse::inspect(&self.call(args::inspect(id)).await?)
    }

    /// `remove`-like calls: an object already gone is a success.
    async fn call_remove(&self, args: Vec<String>) -> Result<Removed, EngineError> {
        match self.call(args).await {
            // With `--force`, a missing container is a silent success.
            Ok(stdout) if stdout.trim_ascii().is_empty() => Ok(Removed::NotFound),
            Ok(_) => Ok(Removed::Removed),
            Err(EngineError::NotFound(_)) => Ok(Removed::NotFound),
            Err(error) => Err(error),
        }
    }

    async fn network_exists(&self, name: &NetworkName) -> Result<bool, EngineError> {
        let rule = crate::NameRule::new(name.as_str(), &[])?;
        Ok(!self.list_networks(&Selector::name(rule)).await?.is_empty())
    }

    async fn volume_exists(&self, name: &VolumeName) -> Result<bool, EngineError> {
        let rule = crate::NameRule::new(name.as_str(), &[])?;
        Ok(!self.list_volumes(&Selector::name(rule)).await?.is_empty())
    }
}

/// Resolve the symbolic links of a bind source, then check it again: the link may lead to the
/// engine's socket. The resolved path is the one given to the engine.
fn resolve_bind(source: &str, socket: Option<&Path>) -> Result<args::Source, EngineError> {
    let refuse = |why: &str| EngineError::InvalidSpec(format!("bind source: {why}"));
    let resolved =
        std::fs::canonicalize(source).map_err(|_| refuse("not found or not readable"))?;
    let text = resolved
        .to_str()
        .ok_or_else(|| refuse("not valid UTF-8"))?
        .to_string();
    crate::spec::check_bind_source(&text)?;
    if parse::exposes_socket(&resolved, socket) {
        return Err(refuse("gives access to the engine socket"));
    }
    Ok(args::Source {
        relabel: owned(&resolved),
        path: text,
    })
}

/// `text` in a file that only this account can read, removed when dropped.
fn private_file(text: &str) -> Result<tempfile::NamedTempFile, EngineError> {
    use std::io::Write;
    tempfile::Builder::new()
        .prefix("spillway-seccomp-")
        .suffix(".json")
        .tempfile()
        .and_then(|mut file| file.write_all(text.as_bytes()).map(|()| file))
        .map_err(|e| EngineError::Runtime {
            message: format!("cannot write the seccomp profile of the container: {e}"),
        })
}

/// Whether this account owns `path`. Only an owner can relabel; what belongs to root, in `/usr` for
/// instance, has a label that containers can read already.
#[cfg(unix)]
fn owned(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let owner = |path: &Path| std::fs::metadata(path).map(|m| m.uid());
    matches!((owner(path), owner(Path::new("/proc/self"))), (Ok(a), Ok(b)) if a == b)
}

#[cfg(not(unix))]
fn owned(_path: &Path) -> bool {
    false
}

#[async_trait]
impl ContainerEngine for PodmanEngine {
    fn kind(&self) -> EngineKind {
        PODMAN_KIND
    }

    async fn capabilities(&self) -> Result<Capabilities, EngineError> {
        Ok(self.facts().await?.capabilities.clone())
    }

    async fn check(&self) -> Result<Vec<EngineCheck>, EngineError> {
        let entry = |id: &str, ok: bool, message: String| EngineCheck {
            id: id.to_string(),
            ok,
            message,
        };
        // Read again rather than from the cache: this is a diagnostic.
        let caps = match self.read_facts().await {
            Ok(facts) => facts.capabilities,
            Err(error) => return Ok(vec![entry("engine-reachable", false, error.to_string())]),
        };
        let mut checks = vec![entry(
            "engine-reachable",
            true,
            format!("{} {}", caps.kind.as_str(), caps.version),
        )];
        // A version that cannot be read is refused.
        let supported = parse::release(&caps.version).is_some_and(|found| found >= MIN_VERSION);
        let (major, minor) = MIN_VERSION;
        checks.push(entry(
            "engine-version",
            supported,
            format!("Podman {}, {major}.{minor} or later required", caps.version),
        ));
        checks.push(entry(
            "engine-rootless",
            caps.rootless,
            if caps.rootless {
                "runs without root privileges".into()
            } else {
                "runs as root: refused".into()
            },
        ));
        let limits = [
            CapabilityName::CpuLimit,
            CapabilityName::MemoryLimit,
            CapabilityName::PidsLimit,
        ];
        checks.push(match satisfies(&caps, &limits) {
            Ok(()) => entry(
                "engine-limits",
                true,
                "CPU, memory and PIDs limits enforced".into(),
            ),
            Err(missing) => {
                let names: Vec<_> = missing.iter().map(|m| m.as_str()).collect();
                entry(
                    "engine-limits",
                    false,
                    format!("not enforced: {}", names.join(", ")),
                )
            }
        });
        let edge = &self.config.edge_network;
        checks.push(match self.network_exists(edge).await {
            Ok(true) => entry("edge-network", true, format!("network {edge} present")),
            Ok(false) => entry("edge-network", false, format!("network {edge} missing")),
            Err(error) => entry("edge-network", false, error.to_string()),
        });
        Ok(checks)
    }

    async fn ensure_image(
        &self,
        image: &ImageRef,
        policy: PullPolicy,
    ) -> Result<ImageId, EngineError> {
        self.require(&[CapabilityName::Rootless]).await?;
        // `pull --policy` does not exist in every supported version: look first.
        if policy != PullPolicy::Always {
            let found = match self.call(args::image_inspect(image)).await {
                Ok(stdout) => parse::image_id(&stdout),
                Err(error) => Err(error),
            };
            match found {
                Err(EngineError::NotFound(_)) if policy == PullPolicy::Missing => {}
                found => return found,
            }
        }
        // A plain pull asks the registry again.
        let pull = args::strings(["pull", "--quiet", image.as_str()]);
        self.call_within(pull, Some(self.config.pull_timeout))
            .await?;
        // What was pulled is read back in a format with a schema.
        parse::image_id(&self.call(args::image_inspect(image)).await?)
    }

    async fn create(&self, spec: &ContainerSpec) -> Result<ContainerId, EngineError> {
        spec.validate()?;
        let facts = self.require(&spec.required_capabilities()).await?;
        let mut args = args::create(spec, |source| resolve_bind(source, facts.socket.as_deref()))?;
        let profile = private_file(&seccomp::profile(facts.seccomp.as_deref())?)?;
        // An option, so before the image. The engine reads the file now and keeps what it says.
        let option = format!("--security-opt=seccomp={}", profile.path().display());
        args.insert(1, option);
        parse::container_id(&self.call(args).await?)
    }

    async fn start(&self, id: &ContainerId) -> Result<(), EngineError> {
        let facts = self.require(&[CapabilityName::Rootless]).await?;
        // Without systemd, there is no scope to make: `conmon` stays with the caller.
        let manager = facts.capabilities.details.get("cgroup_manager");
        if manager.is_some_and(|m| m == "systemd") {
            let pod = self.call(args::pod_of(id)).await?;
            if !pod.trim_ascii().is_empty() {
                let program = self.config.program.to_string_lossy();
                let args = args::start_in_scope(&program, id);
                let limit = self.config.call_timeout;
                let output = self.exec.run_scope(&args, limit).await?;
                if let Some(error) = parse::no_scope(&output.stderr).filter(|_| !output.success) {
                    return Err(error);
                }
                answer(output)?;
                return Ok(());
            }
        }
        self.call(args::strings(["start", id.as_str()])).await?;
        Ok(())
    }

    async fn stop(&self, id: &ContainerId, grace: Duration) -> Result<(), EngineError> {
        let limit = grace.saturating_add(self.config.call_timeout);
        self.call_within(args::stop(id, grace), Some(limit)).await?;
        Ok(())
    }

    async fn disable_restart(&self, id: &ContainerId) -> Result<(), EngineError> {
        self.call(args::disable_restart(id)).await?;
        Ok(())
    }

    async fn remove(&self, id: &ContainerId, opts: RemoveOpts) -> Result<Removed, EngineError> {
        self.call_remove(args::remove(id, opts)).await
    }

    async fn wait(
        &self,
        id: &ContainerId,
        timeout: Option<Duration>,
    ) -> Result<ExitOutcome, EngineError> {
        let args = args::strings(["wait", id.as_str()]);
        match self.call_within(args, timeout).await {
            Ok(_) => {}
            Err(EngineError::Timeout(_)) => return Ok(ExitOutcome::TimedOut),
            Err(error) => return Err(error),
        }
        // `wait` prints a code only; the OOM kill is in the state.
        Ok(self.inspect_one(id).await?.outcome())
    }

    async fn list_containers(&self, sel: &Selector) -> Result<Vec<ContainerInfo>, EngineError> {
        let args = args::list(&["ps", "--all", "--no-trunc"], sel);
        parse::containers(&self.call(args).await?, sel)
    }

    async fn inspect(&self, id: &ContainerId) -> Result<ContainerPosture, EngineError> {
        let facts = self.facts().await?;
        let inspected = self.inspect_one(id).await?;
        // A named volume can itself be a bind mount, and has an owner: look at each one.
        let named = inspected.volume_names()?;
        let by_path = inspected.volume_paths(&facts.storage);
        let mut volumes = BTreeMap::new();
        for (name, required) in named
            .into_iter()
            .map(|n| (n, true))
            .chain(by_path.into_iter().map(|n| (n, false)))
        {
            if volumes.contains_key(name.as_str()) {
                continue;
            }
            let answer = self
                .call(args::strings(["volume", "inspect", name.as_str()]))
                .await;
            let stdout = match answer {
                // Not a volume after all: the path is judged as part of the storage.
                Err(EngineError::NotFound(_)) if !required => continue,
                // Not "the container is gone", which an audit would skip.
                Err(EngineError::NotFound(_)) => {
                    return Err(EngineError::UntrustedOutput(
                        "a volume of the container cannot be found".into(),
                    ))
                }
                other => other?,
            };
            volumes.insert(name.to_string(), parse::volume_details(&stdout)?);
        }
        Ok(inspected.posture(&volumes, facts.socket.as_deref(), &facts.storage))
    }

    async fn stats(&self, ids: &[ContainerId]) -> Result<Vec<ContainerStats>, EngineError> {
        // Without an identifier, the CLI answers for every container of the account.
        let mut all = Vec::with_capacity(ids.len());
        for batch in ids.chunks(STATS_BATCH) {
            all.extend(parse::stats(&self.call(args::stats(batch)).await?, batch)?);
        }
        Ok(all)
    }

    async fn logs(&self, id: &ContainerId, query: &LogQuery) -> Result<Vec<LogLine>, EngineError> {
        let name = self.inspect_one(id).await?.name()?;
        if query.lines() == 0 {
            return Ok(Vec::new());
        }
        let output = self
            .exec
            .run_lines(
                &args::logs(id, query),
                self.config.call_timeout,
                query.lines(),
            )
            .await?;
        if !output.success {
            return Err(parse::error(&output.stderr.join("\n")));
        }
        Ok(parse::logs(&name, [output.stdout, output.stderr], query))
    }

    async fn ensure_network(&self, spec: &NetworkSpec) -> Result<NetworkName, EngineError> {
        self.require(&[CapabilityName::Rootless]).await?;
        if !self.network_exists(&spec.name).await? {
            match self.call(args::network_create(spec)).await {
                // Created by someone else in the meantime.
                Ok(_) | Err(EngineError::Conflict(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(spec.name.clone())
    }

    async fn connect(
        &self,
        id: &ContainerId,
        net: &NetworkName,
        aliases: &[DnsLabel],
    ) -> Result<(), EngineError> {
        if !aliases.is_empty() {
            self.require(&[CapabilityName::NetworkAliases]).await?;
        }
        self.call(args::connect(id, net, aliases)).await?;
        Ok(())
    }

    async fn list_networks(&self, sel: &Selector) -> Result<Vec<NetworkInfo>, EngineError> {
        let args = args::list(&["network", "ls"], sel);
        parse::networks(&self.call(args).await?, sel)
    }

    async fn remove_network(&self, name: &NetworkName) -> Result<Removed, EngineError> {
        self.call_remove(args::strings(["network", "rm", name.as_str()]))
            .await
    }

    async fn create_group(&self, spec: &GroupSpec) -> Result<(), EngineError> {
        self.require(&[
            CapabilityName::Rootless,
            CapabilityName::CpuLimit,
            CapabilityName::MemoryLimit,
        ])
        .await?;
        self.call(args::group_create(spec)).await?;
        Ok(())
    }

    async fn remove_group(&self, name: &GroupName) -> Result<Removed, EngineError> {
        self.call_remove(args::strings(["pod", "rm", name.as_str()]))
            .await
    }

    async fn ensure_volume(&self, spec: &VolumeSpec) -> Result<VolumeName, EngineError> {
        self.require(&[CapabilityName::Rootless]).await?;
        if !self.volume_exists(&spec.name).await? {
            match self.call(args::volume_create(spec)).await {
                Ok(_) | Err(EngineError::Conflict(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(spec.name.clone())
    }

    async fn list_volumes(&self, sel: &Selector) -> Result<Vec<VolumeInfo>, EngineError> {
        let args = args::list(&["volume", "ls"], sel);
        parse::volumes(&self.call(args).await?, sel)
    }

    async fn remove_volume(&self, name: &VolumeName) -> Result<Removed, EngineError> {
        self.call_remove(args::strings(["volume", "rm", name.as_str()]))
            .await
    }
}

#[cfg(test)]
mod tests;
