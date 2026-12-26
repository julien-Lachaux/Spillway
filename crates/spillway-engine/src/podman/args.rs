//! Command lines. Every value comes from a validated type or a checked spec.

use std::time::Duration;

use crate::{
    ContainerId, ContainerSpec, DnsLabel, EngineError, GroupSpec, ImageRef, LogQuery, Mount,
    NetworkName, NetworkSpec, RemoveOpts, Selector, VolumeSpec,
};

pub(super) fn strings<const N: usize>(args: [&str; N]) -> Vec<String> {
    args.map(str::to_string).to_vec()
}

fn push(args: &mut Vec<String>, flag: &str, value: impl Into<String>) {
    args.push(flag.to_string());
    args.push(value.into());
}

/// Whole seconds, rounded up.
fn seconds(duration: Duration) -> String {
    let more = u64::from(duration.subsec_nanos() > 0);
    duration.as_secs().saturating_add(more).to_string()
}

/// A bind source once checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Source {
    /// Its real path.
    pub path: String,
    /// Give it the SELinux label that containers may use: with SELinux enforcing, they can read
    /// nothing of a home folder otherwise. Shared (`z`), not private: several containers of a
    /// workspace mount its worktree. Podman ignores it without SELinux.
    pub relabel: bool,
}

/// `podman create`. What the user's own `containers.conf` could change (host environment,
/// proxy variables, namespaces, privileged mode) is stated on the command line.
/// `resolve_bind` checks a bind source and says how to mount it.
pub(super) fn create(
    spec: &ContainerSpec,
    resolve_bind: impl Fn(&str) -> Result<Source, EngineError>,
) -> Result<Vec<String>, EngineError> {
    let mut args = strings([
        "create",
        "--pull=never",
        "--privileged=false",
        "--env-host=false",
        "--http-proxy=false",
        "--cap-drop=all",
        "--security-opt=no-new-privileges",
        "--cgroupns=private",
        "--ipc=private",
        "--pid=private",
        "--uts=private",
        "--restart=no",
        // Volumes the image declares are not asked for by the spec.
        "--image-volume=ignore",
        // No writable /tmp or /run besides the mounts of the spec.
        "--read-only-tmpfs=false",
        // A container that prints without end must not fill the disk, nor the system's journal.
        "--log-driver=k8s-file",
        "--log-opt=max-size=16mb",
    ]);
    args.push(format!("--read-only={}", spec.security.read_only_rootfs));
    push(&mut args, "--name", spec.name.as_str());
    for (key, value) in spec.labels.as_map() {
        push(&mut args, "--label", format!("{key}={value}"));
    }
    let memory = spec.resources.memory_bytes().to_string();
    push(&mut args, "--cpus", format!("{:.3}", spec.resources.cpus()));
    push(&mut args, "--memory", memory.as_str());
    // Memory plus swap: equal to the memory, so no swap.
    push(&mut args, "--memory-swap", memory);
    push(&mut args, "--pids-limit", spec.resources.pids().to_string());
    push(&mut args, "--stop-timeout", seconds(spec.stop_timeout));
    if let Some(group) = &spec.group {
        push(&mut args, "--pod", group.as_str());
        // Podman puts the process that watches a container (`conmon`) beside it, in the pod's
        // control group: at the ceiling the kernel kills it first, and the logs and the state of
        // the container are lost. This leaves it where `start` runs: see `start_in_scope`.
        args.push("--cgroups=no-conmon".into());
    }
    for cap in &spec.security.cap_add {
        push(&mut args, "--cap-add", cap.as_str());
    }
    if let Some(user) = &spec.security.user {
        push(&mut args, "--user", user.as_str());
    }
    if let Some(dir) = &spec.workdir {
        push(&mut args, "--workdir", dir.as_str());
    }
    for (key, value) in &spec.env {
        push(&mut args, "--env", format!("{key}={value}"));
    }
    for mount in &spec.mounts {
        let option = match mount {
            Mount::Bind {
                source,
                target,
                read_only,
            } => {
                let Source { path, relabel } = resolve_bind(source)?;
                let label = if relabel { ",relabel=shared" } else { "" };
                format!("type=bind,src={path},dst={target},ro={read_only}{label}")
            }
            Mount::Volume {
                name,
                target,
                read_only,
            } => format!("type=volume,src={name},dst={target},ro={read_only}"),
            Mount::Tmpfs { target, size_bytes } => {
                format!("type=tmpfs,dst={target},tmpfs-size={size_bytes},tmpfs-mode=1777")
            }
        };
        push(&mut args, "--mount", option);
    }
    if spec.networks.is_empty() {
        push(&mut args, "--network", "none");
    }
    for attachment in &spec.networks {
        let aliases: Vec<_> = attachment
            .aliases
            .iter()
            .map(|a| format!("alias={a}"))
            .collect();
        let mut value = attachment.network.to_string();
        if !aliases.is_empty() {
            value = format!("{value}:{}", aliases.join(","));
        }
        push(&mut args, "--network", value);
    }
    if spec.skip_entrypoint {
        args.push("--entrypoint=".into());
    }
    // Everything after the image goes to the container, even if it looks like an option.
    args.push(spec.image.to_string());
    args.extend(spec.argv.iter().cloned());
    Ok(args)
}

/// The name of the pod of a container, if it is in one.
pub(super) fn pod_of(id: &ContainerId) -> Vec<String> {
    strings(["container", "inspect", "--format={{.Pod}}", id.as_str()])
}

/// `podman start` for a container made with `--cgroups=no-conmon`, in a scope of its own of the
/// user's systemd: its `conmon` stays there. In the control group of the caller, it would end
/// with the service or the session that called.
pub(super) fn start_in_scope(program: &str, id: &ContainerId) -> Vec<String> {
    let mut args = strings(["--user", "--scope", "--quiet", "--collect"]);
    args.push(format!("--description=Spillway: watches container {id}"));
    args.extend(strings(["--", program, "start", id.as_str()]));
    args
}

pub(super) fn stop(id: &ContainerId, grace: Duration) -> Vec<String> {
    strings(["stop", "--time", &seconds(grace), id.as_str()])
}

pub(super) fn disable_restart(id: &ContainerId) -> Vec<String> {
    strings(["update", "--restart=no", id.as_str()])
}

pub(super) fn remove(id: &ContainerId, opts: RemoveOpts) -> Vec<String> {
    let mut args = strings(["rm"]);
    if opts.force {
        args.extend(strings(["--force", "--time", "0"]));
    }
    if opts.anonymous_volumes {
        args.push("--volumes".into());
    }
    args.push(id.to_string());
    args
}

pub(super) fn inspect(id: &ContainerId) -> Vec<String> {
    strings(["inspect", "--type", "container", id.as_str()])
}

pub(super) fn image_inspect(image: &ImageRef) -> Vec<String> {
    strings(["image", "inspect", image.as_str()])
}

/// A listing filtered by label. Name rules are applied on the parsed result only.
pub(super) fn list(command: &[&str], sel: &Selector) -> Vec<String> {
    let mut args: Vec<String> = command.iter().map(ToString::to_string).collect();
    push(&mut args, "--format", "json");
    for (key, value) in sel.labels() {
        push(&mut args, "--filter", format!("label={key}={value}"));
    }
    args
}

pub(super) fn stats(ids: &[ContainerId]) -> Vec<String> {
    let mut args = strings(["stats", "--no-stream", "--format", "json"]);
    args.extend(ids.iter().map(ToString::to_string));
    args
}

pub(super) fn logs(id: &ContainerId, query: &LogQuery) -> Vec<String> {
    let mut args = strings(["logs", "--timestamps"]);
    push(&mut args, "--tail", query.lines().to_string());
    if let Some(since) = query.since {
        push(&mut args, "--since", since.to_string());
    }
    args.push(id.to_string());
    args
}

pub(super) fn network_create(spec: &NetworkSpec) -> Vec<String> {
    let mut args = strings(["network", "create"]);
    if spec.internal {
        args.push("--internal".into());
    }
    for (key, value) in spec.labels.as_map() {
        push(&mut args, "--label", format!("{key}={value}"));
    }
    args.push(spec.name.to_string());
    args
}

/// A pod used for its control group only: no container of its own, and nothing shared, so its
/// containers keep their networks and namespaces.
pub(super) fn group_create(spec: &GroupSpec) -> Vec<String> {
    let mut args = strings(["pod", "create", "--infra=false", "--share=none"]);
    let memory = spec.memory_bytes().to_string();
    push(&mut args, "--cpus", format!("{:.3}", spec.cpus()));
    push(&mut args, "--memory", memory.as_str());
    push(&mut args, "--memory-swap", memory);
    for (key, value) in spec.labels.as_map() {
        push(&mut args, "--label", format!("{key}={value}"));
    }
    push(&mut args, "--name", spec.name.as_str());
    args
}

pub(super) fn volume_create(spec: &VolumeSpec) -> Vec<String> {
    let mut args = strings(["volume", "create"]);
    for (key, value) in spec.labels.as_map() {
        push(&mut args, "--label", format!("{key}={value}"));
    }
    args.push(spec.name.to_string());
    args
}

pub(super) fn connect(id: &ContainerId, net: &NetworkName, aliases: &[DnsLabel]) -> Vec<String> {
    let mut args = strings(["network", "connect"]);
    for alias in aliases {
        push(&mut args, "--alias", alias.as_str());
    }
    args.push(net.to_string());
    args.push(id.to_string());
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AddedCapability, ContainerName, Labels, NameRule, NetworkAttachment, ObjectKind,
        ResourceLimits, Timestamp, VolumeName,
    };

    fn spec() -> ContainerSpec {
        ContainerSpec::new(
            ContainerName::new("ws-demo-web").unwrap(),
            ImageRef::new("localhost/app:1").unwrap(),
            Labels::new(ObjectKind::Workspace, "dev").unwrap(),
            ResourceLimits::new(0.5, 64 << 20, 64).unwrap(),
        )
    }

    fn as_is(source: &str) -> Result<Source, EngineError> {
        Ok(Source {
            path: source.to_string(),
            relabel: source.starts_with("/home/"),
        })
    }

    fn has(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2).any(|w| w[0] == flag && w[1] == value)
    }

    #[test]
    fn a_group_shares_limits_and_nothing_else() {
        let name = crate::GroupName::new("ws-demo_limits").unwrap();
        let labels = Labels::new(ObjectKind::Workspace, "dev").unwrap();
        let group = GroupSpec::new(name.clone(), labels, 1.5, 256 << 20).unwrap();
        let args = group_create(&group);
        assert_eq!(
            args[..4],
            ["pod", "create", "--infra=false", "--share=none"]
        );
        for (flag, value) in [
            ("--cpus", "1.500"),
            ("--memory", "268435456"),
            ("--memory-swap", "268435456"),
            ("--name", "ws-demo_limits"),
        ] {
            assert!(has(&args, flag, value), "{flag} {value}: {args:?}");
        }
        let mut s = spec();
        s.group = Some(name);
        let args = create(&s, |_| unreachable!()).unwrap();
        assert!(has(&args, "--pod", "ws-demo_limits"));
        assert!(args.contains(&"--cgroups=no-conmon".to_string()));
        // Its own limits stay.
        assert!(has(&args, "--memory", "67108864"));
    }

    #[test]
    fn create_states_the_whole_baseline() {
        let args = create(&spec(), as_is).unwrap();
        for flag in [
            "--privileged=false",
            "--env-host=false",
            "--http-proxy=false",
            "--cap-drop=all",
            "--security-opt=no-new-privileges",
            "--read-only=true",
            "--read-only-tmpfs=false",
            "--pull=never",
            "--pid=private",
            "--log-opt=max-size=16mb",
        ] {
            assert!(args.iter().any(|a| a == flag), "{flag}");
        }
        assert!(has(&args, "--cpus", "0.500"));
        assert!(has(&args, "--memory", "67108864") && has(&args, "--memory-swap", "67108864"));
        assert!(has(&args, "--pids-limit", "64"));
        assert!(has(&args, "--network", "none"));
        assert!(has(&args, "--label", "io.spillway.kind=workspace"));
        assert_eq!(args.last().unwrap(), "localhost/app:1");
        assert!(!args.iter().any(|a| a == "--device" || a == "--publish"));
    }

    #[test]
    fn create_passes_the_options_of_the_spec() {
        let mut s = spec();
        s.argv = vec!["--privileged".into(), "a b; c".into()];
        s.env.insert("KEY".into(), "v=1\n2".into());
        s.workdir = Some("/app".into());
        s.security.user = Some("1000".into());
        s.security.cap_add = vec![AddedCapability::Chown];
        s.security.read_only_rootfs = false;
        s.stop_timeout = Duration::from_millis(1500);
        s.mounts = vec![
            Mount::Bind {
                source: "/srv/a".into(),
                target: "/a".into(),
                read_only: true,
            },
            Mount::Volume {
                name: VolumeName::new("v").unwrap(),
                target: "/v".into(),
                read_only: false,
            },
            Mount::Tmpfs {
                target: "/t".into(),
                size_bytes: 1024,
            },
        ];
        let label = |l: &str| DnsLabel::new(l).unwrap();
        s.networks = vec![
            NetworkAttachment {
                network: NetworkName::new("edge").unwrap(),
                aliases: vec![label("ws-demo-web"), label("b")],
            },
            NetworkAttachment {
                network: NetworkName::new("back").unwrap(),
                aliases: vec![],
            },
        ];
        let args = create(&s, |source| as_is(&format!("/real{source}"))).unwrap();
        for (flag, value) in [
            ("--env", "KEY=v=1\n2"),
            ("--workdir", "/app"),
            ("--user", "1000"),
            ("--cap-add", "CAP_CHOWN"),
            ("--stop-timeout", "2"),
            ("--mount", "type=bind,src=/real/srv/a,dst=/a,ro=true"),
            ("--mount", "type=volume,src=v,dst=/v,ro=false"),
            (
                "--mount",
                "type=tmpfs,dst=/t,tmpfs-size=1024,tmpfs-mode=1777",
            ),
            ("--network", "edge:alias=ws-demo-web,alias=b"),
            ("--network", "back"),
        ] {
            assert!(has(&args, flag, value), "{flag} {value}");
        }
        assert!(args.contains(&"--read-only=false".to_string()));
        // The container's own arguments stay behind the image.
        assert_eq!(
            args[args.len() - 3..],
            ["localhost/app:1", "--privileged", "a b; c"]
        );
    }

    #[test]
    fn create_stops_on_a_refused_bind() {
        let mut s = spec();
        s.mounts = vec![Mount::Bind {
            source: "/srv/a".into(),
            target: "/a".into(),
            read_only: true,
        }];
        let refuse = |_: &str| Err(EngineError::InvalidSpec("no".into()));
        assert!(create(&s, refuse).is_err());
    }

    #[test]
    fn only_what_the_adapter_says_is_relabelled() {
        let mut s = spec();
        s.mounts = ["/home/a/tree", "/usr/lib/agent"]
            .map(|source| Mount::Bind {
                source: source.into(),
                target: format!("/in{source}"),
                read_only: true,
            })
            .to_vec();
        let args = create(&s, as_is).unwrap();
        assert!(has(
            &args,
            "--mount",
            "type=bind,src=/home/a/tree,dst=/in/home/a/tree,ro=true,relabel=shared"
        ));
        assert!(has(
            &args,
            "--mount",
            "type=bind,src=/usr/lib/agent,dst=/in/usr/lib/agent,ro=true"
        ));
    }

    #[test]
    fn the_entry_point_of_the_image_is_left_out_on_request() {
        let mut s = spec();
        assert!(!create(&s, as_is).unwrap().contains(&"--entrypoint=".into()));
        s.skip_entrypoint = true;
        assert!(s.validate().is_err(), "nothing to run");
        s.argv = vec!["/program".into(), "a".into()];
        s.validate().unwrap();
        let args = create(&s, as_is).unwrap();
        assert_eq!(
            args[args.len() - 4..],
            ["--entrypoint=", "localhost/app:1", "/program", "a"]
        );
    }

    #[test]
    fn listings_never_pass_the_name_rule() {
        let sel = Selector::label("io.spillway.workspace", "demo")
            .unwrap()
            .and_name(NameRule::new("ws-demo", &['-']).unwrap());
        assert_eq!(
            list(&["volume", "ls"], &sel),
            strings([
                "volume",
                "ls",
                "--format",
                "json",
                "--filter",
                "label=io.spillway.workspace=demo"
            ])
        );
    }

    #[test]
    fn other_commands() {
        let id = ContainerId::new("abc").unwrap();
        assert_eq!(remove(&id, RemoveOpts::default()), strings(["rm", "abc"]));
        let all = RemoveOpts {
            force: true,
            anonymous_volumes: true,
        };
        assert_eq!(
            remove(&id, all),
            strings(["rm", "--force", "--time", "0", "--volumes", "abc"])
        );
        assert_eq!(
            stop(&id, Duration::from_secs(3)),
            strings(["stop", "--time", "3", "abc"])
        );
        let mut query = LogQuery::tail(9);
        query.since = Timestamp::from_unix(0);
        assert_eq!(
            logs(&id, &query),
            strings([
                "logs",
                "--timestamps",
                "--tail",
                "9",
                "--since",
                "1970-01-01T00:00:00Z",
                "abc"
            ])
        );
        let net = NetworkName::new("edge").unwrap();
        assert_eq!(
            connect(&id, &net, &[DnsLabel::new("web").unwrap()]),
            strings(["network", "connect", "--alias", "web", "edge", "abc"])
        );
        let labels = Labels::new(ObjectKind::Infra, "dev").unwrap();
        let network = NetworkSpec {
            name: net,
            labels,
            internal: true,
        };
        let args = network_create(&network);
        assert!(args.contains(&"--internal".to_string()));
        assert_eq!(args.last().unwrap(), "edge");
    }
}
