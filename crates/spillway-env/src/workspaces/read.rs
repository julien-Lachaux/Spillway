//! `workspace.list`, `show`, `stats` and `logs`. They take no lock and probe no URL.

use spillway_common::envelope::ContractError;
use spillway_common::workspace::{
    ContainerCount, ContainerUsage, LogEntry, Workspace, WorkspaceState,
};
use spillway_engine::workspace;
use spillway_engine::{ContainerEngine, ContainerState, LogQuery};

use super::store::Record;
use super::{engine_error, Context, Output};

/// The record as a workspace object, with its containers as the engine sees them now.
pub async fn show_record(
    context: &Context<'_>,
    engine: &dyn ContainerEngine,
    record: Record,
) -> Result<Workspace, ContractError> {
    let scope = context.scope(&record.slug, &context.store.load_all()?)?;
    let found = workspace::containers(engine, &scope)
        .await
        .map_err(engine_error)?;
    let running = found
        .iter()
        .filter(|c| c.state == ContainerState::Running)
        .count();
    let containers = ContainerCount {
        running: u32::try_from(running).unwrap_or(u32::MAX),
        total: u32::try_from(found.len()).unwrap_or(u32::MAX),
    };
    let record = context.store.observed(record);
    let state = match record.state {
        // Ready, with an application, and none of it runs.
        WorkspaceState::Running if record.url.is_some() && running == 0 => WorkspaceState::Stopped,
        state => state,
    };
    Ok(Workspace {
        slug: record.slug,
        project: record.project,
        branch: record.branch,
        worktree: record.worktree.display().to_string(),
        url: record.url,
        state,
        step: record.step,
        error: record.error,
        containers,
        warnings: record.warnings,
        created_at: record.created_at,
        created_by: record.created_by,
    })
}

pub async fn list(context: &Context<'_>, project: Option<&str>) -> Result<Output, ContractError> {
    let engine = context.engine()?;
    let mut workspaces = Vec::new();
    for record in context.store.load_all()?.records {
        if project.is_none_or(|p| p == record.project) {
            workspaces.push(show_record(context, engine.as_ref(), record).await?);
        }
    }
    Ok(Output::Workspaces { workspaces })
}

pub async fn show(context: &Context<'_>, slug: &str) -> Result<Output, ContractError> {
    let record = context.store.load(slug)?;
    let engine = context.engine()?;
    let shown = show_record(context, engine.as_ref(), record).await?;
    Ok(Output::Workspace(Box::new(shown)))
}

pub async fn stats(context: &Context<'_>, slug: &str) -> Result<Output, ContractError> {
    let record = context.store.load(slug)?;
    let engine = context.engine()?;
    let scope = context.scope(slug, &context.store.load_all()?)?;
    let found = workspace::containers(engine.as_ref(), &scope)
        .await
        .map_err(engine_error)?;
    let measured = workspace::stats(engine.as_ref(), &scope)
        .await
        .map_err(engine_error)?;
    let containers = found
        .into_iter()
        .map(|container| {
            let now = measured.iter().find(|s| s.name == container.name);
            ContainerUsage {
                name: container.name.to_string(),
                state: serde_json::to_value(container.state)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default(),
                cpu_percent: now.map(|s| s.cpu_percent),
                mem_bytes: now.map(|s| s.mem_bytes),
                mem_limit_bytes: now.map(|s| s.mem_limit_bytes),
                pids: now.map(|s| s.pids),
                limits: record.limits.clone(),
            }
        })
        .collect();
    Ok(Output::Stats { containers })
}

pub async fn logs(
    context: &Context<'_>,
    slug: &str,
    container: Option<&str>,
    tail: u32,
) -> Result<Output, ContractError> {
    let record = context.store.observed(context.store.load(slug)?);
    let engine = context.engine()?;
    let scope = context.scope(slug, &context.store.load_all()?)?;
    let query = LogQuery::tail(tail);
    let lines = match container {
        None => workspace::logs(engine.as_ref(), &scope, &query)
            .await
            .map_err(engine_error)?,
        // Only a container of this workspace.
        Some(name) => {
            let found = workspace::containers(engine.as_ref(), &scope)
                .await
                .map_err(engine_error)?;
            let found = found
                .iter()
                .find(|c| c.name.as_str() == name)
                .ok_or_else(|| {
                    ContractError::invalid("this workspace has no container of that name")
                        .detail("argument", "container")
                })?;
            engine.logs(&found.id, &query).await.map_err(engine_error)?
        }
    };
    let lines = lines
        .into_iter()
        .map(|l| LogEntry {
            container: l.container.to_string(),
            time: l.time.to_string(),
            text: l.text,
        })
        .collect();
    let failed = record.state == WorkspaceState::Failed;
    Ok(Output::Logs {
        lines,
        hook_output: if failed {
            record.hook_output
        } else {
            Vec::new()
        },
    })
}
