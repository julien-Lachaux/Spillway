//! `workspace.up` of an isolated project: the containers its worktree declares, created by
//! Spillway (`spillway_engine::application`). An agent may have written the declaration: what it
//! cannot say, it cannot have, and its limits are never above the environment's.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_engine::application::{self, Application, Front, Service};
use spillway_engine::{
    AddedCapability, ContainerEngine, DnsLabel, ImageRef, NetworkName, ResourceLimits,
    WorkspaceNames,
};
use spillway_project::definition::{WorkspaceContainer, WorktreeAccess, TO_BE_DECIDED};

use super::project::memory_bytes;
use super::store::{canonical, create_private_dir, Record};
use super::{contained, engine_error, route, runtime, Context};
use crate::settings;

/// In the state folder: what the front of each workspace reads.
const FRONTS: &str = "fronts";
const CPUS: &str = "2";
const MEMORY: &str = "2g";

/// The folder of the front of a workspace. Its container mounts the program from there for as
/// long as it lives.
pub fn front_dir(context: &Context<'_>, slug: &str) -> PathBuf {
    // The state folder exists, the front's may not: a link above it is followed all the same.
    canonical(context.store.dir()).join(FRONTS).join(slug)
}

/// Remove what is left of the application of a workspace that has no container any more.
pub async fn forget(context: &Context<'_>, slug: &str) -> Result<(), ContractError> {
    if was_started(context, slug) {
        let workspace = WorkspaceNames::new(slug).map_err(engine_error)?;
        let engine = context.engine_for_changes()?;
        application::remove_group(engine.as_ref(), &workspace)
            .await
            .map_err(engine_error)?;
    }
    forget_front(context, slug)
}

fn forget_front(context: &Context<'_>, slug: &str) -> Result<(), ContractError> {
    match fs::remove_dir_all(front_dir(context, slug)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(runtime(format!("cannot remove the front's folder: {e}")))
        }
        _ => Ok(()),
    }
}

/// Whether an earlier `up` created the application of the workspace, while its project was an
/// isolated one.
pub fn was_started(context: &Context<'_>, slug: &str) -> bool {
    front_dir(context, slug).symlink_metadata().is_ok()
}

/// Remove what [`start`] created, but the volumes: the names are free again for the project's own
/// command.
pub async fn remove(
    context: &Context<'_>,
    engine: &dyn ContainerEngine,
    slug: &str,
) -> Result<(), ContractError> {
    let workspace = WorkspaceNames::new(slug).map_err(engine_error)?;
    let scope = {
        let _environment = context.store.lock_environment()?;
        context.scope(slug, &context.store.load_all()?)?
    };
    application::remove(engine, &scope, &workspace)
        .await
        .map_err(engine_error)?;
    forget_front(context, slug)
}

/// [`settings::WORKSPACE_CPUS`] and [`settings::WORKSPACE_MEMORY`].
fn ceiling(settings: &settings::Settings) -> Result<(f64, u64), ContractError> {
    let get = |name: &str, default| settings.get(name).unwrap_or(default);
    let cpus = get(settings::WORKSPACE_CPUS, CPUS).parse().ok();
    let memory = memory_bytes(get(settings::WORKSPACE_MEMORY, MEMORY));
    cpus.zip(memory).ok_or_else(|| {
        ContractError::new(
            ErrorCode::NotConfigured,
            "SPILLWAY_WORKSPACE_CPUS or SPILLWAY_WORKSPACE_MEMORY is not a number of CPUs or a size",
        )
    })
}

fn refused(why: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::HookFailed, why)
}

fn service(
    name: &str,
    declared: &WorkspaceContainer,
    env: &BTreeMap<String, String>,
) -> Result<Service, ContractError> {
    if declared.image == TO_BE_DECIDED {
        return Err(refused(format!(
            "workspace.containers.{name}.image is still to be decided"
        )));
    }
    let label = |text: &str| DnsLabel::new(text).map_err(engine_error);
    let mut all = declared.env.clone();
    all.extend(env.clone());
    Ok(Service {
        name: label(name)?,
        image: ImageRef::new(declared.image.as_str()).map_err(engine_error)?,
        argv: declared.command.clone(),
        env: all,
        worktree: declared
            .worktree
            .map(|access| access == WorktreeAccess::ReadOnly),
        volumes: declared
            .volumes
            .iter()
            .map(|(name, target)| Ok((label(name)?, target.clone())))
            .collect::<Result<_, ContractError>>()?,
        tmpfs: declared.tmpfs.clone(),
        user: declared.user.clone(),
        capabilities: AddedCapability::ALL
            .into_iter()
            .filter(|known| {
                let name = known.as_str().trim_start_matches("CAP_");
                declared.capabilities.iter().any(|c| c == name)
            })
            .collect(),
    })
}

/// The container that serves the URL, with its port, and the others.
fn services(
    declared: &BTreeMap<String, WorkspaceContainer>,
    env: &BTreeMap<String, String>,
) -> Result<((Service, u16), Vec<Service>), ContractError> {
    let mut serving = Vec::new();
    let mut others = Vec::new();
    for (name, container) in declared {
        let service = service(name, container, env)?;
        match container.port {
            Some(port) => serving.push((service, port)),
            None => others.push(service),
        }
    }
    match (serving.pop(), serving.is_empty()) {
        (Some(one), true) => Ok((one, others)),
        _ => Err(refused(
            "exactly one of workspace.containers must declare a port: it serves the URL",
        )),
    }
}

/// Create and start the containers of the workspace, in place of those of an earlier `up`. Its
/// volumes are kept.
pub async fn start(
    context: &Context<'_>,
    engine: &dyn ContainerEngine,
    record: &Record,
    declared: &BTreeMap<String, WorkspaceContainer>,
    resources: ResourceLimits,
    edge: &NetworkName,
) -> Result<(), ContractError> {
    let url = record.url.clone().unwrap_or_default();
    let env = BTreeMap::from([
        ("SPILLWAY_WORKSPACE_SLUG".to_string(), record.slug.clone()),
        (
            "SPILLWAY_WORKSPACE_HOST".into(),
            route::host_in(&url).to_string(),
        ),
        ("SPILLWAY_WORKSPACE_URL".into(), url),
    ]);
    let (serving, others) = services(declared, &env)?;
    let front_image = contained::gateway_image(&context.settings)?;
    let images = others.iter().chain([&serving.0]).map(|s| &s.image);
    contained::present(engine, images.chain([&front_image])).await?;

    let folder = front_dir(context, &record.slug);
    let program = create_private_dir(&folder)
        .and_then(|()| contained::copy_this_program(&folder))
        .map_err(|e| runtime(format!("cannot write the program of the front: {e}")))?;
    let workspace = WorkspaceNames::new(record.slug.as_str()).map_err(engine_error)?;
    let plan = application::plan(Application {
        workspace: &workspace,
        environment: context.settings.get(settings::ENV_NAME).unwrap_or("local"),
        project: &record.project,
        worktree: &record.worktree,
        serving,
        others,
        resources,
        ceiling: ceiling(&context.settings)?,
        front: Front {
            image: front_image,
            program: &program,
            edge,
        },
    })
    .map_err(engine_error)?;
    let scope = {
        let _environment = context.store.lock_environment()?;
        context.scope(&record.slug, &context.store.load_all()?)?
    };
    application::start(engine, &scope, &plan)
        .await
        .map_err(engine_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spillway_project::definition::workspace_containers;

    fn declared(more: &str) -> BTreeMap<String, WorkspaceContainer> {
        let image = format!("example.com/app@sha256:{}", "0a".repeat(32));
        let text = format!(
            "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n{}",
            more.replace("IMAGE", &image)
        );
        workspace_containers(&text).unwrap()
    }

    #[test]
    fn a_declaration_becomes_what_the_engine_is_asked_for() {
        let env = BTreeMap::from([("SPILLWAY_WORKSPACE_SLUG".to_string(), "demo-x".to_string())]);
        let found = declared(
            "[workspace.containers.app]\nimage = \"IMAGE\"\nport = 3000\n\
             worktree = \"read-only\"\nenv = { A = \"b\" }\n\
             [workspace.containers.db]\nimage = \"IMAGE\"\ncapabilities = [\"SETUID\", \"CHOWN\"]\n\
             volumes = { data = \"/data\" }\n",
        );
        let ((app, port), others) = services(&found, &env).unwrap();
        assert_eq!((app.name.as_str(), port), ("app", 3000));
        assert_eq!(app.worktree, Some(true));
        assert_eq!((app.env["A"].as_str(), app.env.len()), ("b", 2));
        assert_eq!(others.len(), 1);
        assert_eq!(
            others[0].capabilities,
            [AddedCapability::Chown, AddedCapability::Setuid]
        );
        assert_eq!(others[0].worktree, None);
    }

    #[test]
    fn a_declaration_that_is_not_finished_is_refused() {
        for (more, why) in [
            ("[workspace.containers.app]\nimage = \"IMAGE\"\n", "a port"),
            (
                "[workspace.containers.a]\nimage = \"IMAGE\"\nport = 1\n\
                 [workspace.containers.b]\nimage = \"IMAGE\"\nport = 2\n",
                "a port",
            ),
            (
                "[workspace.containers.app]\nimage = \"to-be-decided\"\nport = 1\n",
                "containers.app.image",
            ),
        ] {
            let error = services(&declared(more), &BTreeMap::new()).unwrap_err();
            assert!(error.message.contains(why), "{}", error.message);
        }
    }
}
