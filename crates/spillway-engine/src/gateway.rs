//! The only way out of an isolated container: a proxy in a container of its own, that lets through
//! the domain names the operator allows on this environment and nothing else
//! (`specs/spec-hostile-agent.md`, step 2). Engine-neutral: no adapter is named here.
//!
//! The isolated containers are on a network without a route to the outside; the gateway is on that
//! network and on another one that has a route. The program is `spillway-env` itself, mounted
//! read-only in an image that only gives it its system libraries.

use std::path::Path;
use std::time::Duration;

use crate::{
    clean_text, ContainerEngine, ContainerId, ContainerName, ContainerSpec, DnsLabel, EngineError,
    ExitOutcome, ImageRef, Labels, LogQuery, Mount, NetworkAttachment, NetworkName, ResourceLimits,
};

/// Its name on the network of the isolated containers.
pub const ALIAS: &str = "gateway";
/// Where the proxy listens.
pub const PORT: u16 = 3128;

/// What the proxy prints once it listens.
pub const READY: &str = "gateway: ready";
/// Looks at a starting gateway, this far apart: ten seconds at least.
const LOOKS: usize = 50;
const LOOK_EVERY: Duration = Duration::from_millis(200);

const PROGRAM: &str = "/spillway-env";
const RULES: &str = "/egress.toml";
/// A user of its own, that owns nothing.
const USER: &str = "65534:65534";
const CPUS: f64 = 0.5;
const MEMORY_BYTES: u64 = 64 << 20;
const PIDS: u32 = 32;

/// What every gateway of an environment is made of.
#[derive(Debug, Clone)]
pub struct Gateway<'a> {
    /// Pinned by digest.
    pub image: ImageRef,
    /// The `spillway-env` program, absolute.
    pub program: &'a Path,
    /// The operator's list of domain names, absolute.
    pub rules: &'a Path,
}

/// The limits of a gateway.
pub fn limits() -> Result<ResourceLimits, EngineError> {
    ResourceLimits::new(CPUS, MEMORY_BYTES, PIDS)
}

/// The variables that send the HTTPS and HTTP clients of an isolated agent to the gateway, which it
/// sees as `host`.
pub fn variables(host: &str) -> [(&'static str, String); 6] {
    let url = format!("http://{host}:{PORT}");
    let direct = "localhost,127.0.0.1,::1".to_string();
    [
        ("HTTPS_PROXY", url.clone()),
        ("https_proxy", url.clone()),
        ("HTTP_PROXY", url.clone()),
        ("http_proxy", url),
        ("NO_PROXY", direct.clone()),
        ("no_proxy", direct),
    ]
}

pub(crate) fn utf8<'a>(what: &str, path: &'a Path) -> Result<&'a str, EngineError> {
    path.to_str()
        .ok_or_else(|| EngineError::InvalidSpec(format!("{what}: expected a UTF-8 path")))
}

pub(crate) fn pinned(what: &str, image: &ImageRef) -> Result<(), EngineError> {
    if image.is_pinned() {
        Ok(())
    } else {
        Err(EngineError::InvalidSpec(format!(
            "{what}: the image must be pinned by digest"
        )))
    }
}

/// `spillway-env` itself in a container, with `args`: a user that owns nothing, no network yet.
pub(crate) fn program_container(
    name: ContainerName,
    image: ImageRef,
    program: &Path,
    args: &[&str],
    labels: Labels,
) -> Result<ContainerSpec, EngineError> {
    pinned("gateway", &image)?;
    let mut spec = ContainerSpec::new(name, image, labels, limits()?);
    spec.argv = [PROGRAM]
        .iter()
        .chain(args)
        .map(ToString::to_string)
        .collect();
    spec.skip_entrypoint = true;
    spec.security.user = Some(USER.into());
    spec.mounts.push(Mount::Bind {
        source: utf8("gateway program", program)?.into(),
        target: PROGRAM.into(),
        read_only: true,
    });
    Ok(spec)
}

/// The gateway between `inside`, a network without a route, and `outside`.
pub fn container(
    gateway: Gateway<'_>,
    name: ContainerName,
    labels: Labels,
    inside: &NetworkName,
    outside: &NetworkName,
) -> Result<ContainerSpec, EngineError> {
    let mut spec = program_container(
        name,
        gateway.image,
        gateway.program,
        &["egress", RULES],
        labels,
    )?;
    spec.mounts.push(Mount::Bind {
        source: utf8("allowed domains", gateway.rules)?.into(),
        target: RULES.into(),
        read_only: true,
    });
    spec.networks = vec![
        NetworkAttachment {
            network: inside.clone(),
            aliases: vec![DnsLabel::new(ALIAS)?],
        },
        NetworkAttachment {
            network: outside.clone(),
            aliases: Vec::new(),
        },
    ];
    spec.validate()?;
    Ok(spec)
}

/// Create and start a gateway, and wait until it listens: what is behind it may need it at once.
pub async fn start(
    engine: &dyn ContainerEngine,
    spec: &ContainerSpec,
) -> Result<ContainerId, EngineError> {
    let id = engine.create(spec).await?;
    engine.start(&id).await?;
    for _ in 0..LOOKS {
        let outcome = engine.wait(&id, Some(LOOK_EVERY)).await?;
        let lines = engine.logs(&id, &LogQuery::tail(20)).await?;
        if outcome != ExitOutcome::TimedOut {
            let last = lines.last().map_or("it said nothing", |l| l.text.as_str());
            return Err(EngineError::Runtime {
                message: format!("the gateway stopped: {}", clean_text(last, 300)),
            });
        }
        if lines.iter().any(|l| l.text == READY) {
            return Ok(id);
        }
    }
    Err(EngineError::Timeout("the gateway is not ready".into()))
}
