//! Recorded answers of Podman 5.4 (`tests/fixtures/`), and hostile variants of them.

use serde_json::{json, Value};

use super::*;
use crate::posture::{audit, Violation};
use crate::NameRule;

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!("../../tests/fixtures/", $name))
    };
}

const INSPECT: &[u8] = fixture!("inspect.json");
const INSPECT_PROJECT: &[u8] = fixture!("inspect-project.json");
const INFO: &[u8] = fixture!("info.json");
const VERSION: &[u8] = fixture!("version.json");
const PS: &[u8] = fixture!("ps.json");
const SOCKET: &str = "/run/user/1000/podman/podman.sock";

/// A fixture with one value replaced.
fn with(bytes: &[u8], pointer: &str, value: Value) -> Vec<u8> {
    let mut json: Value = serde_json::from_slice(bytes).unwrap();
    *json.pointer_mut(pointer).expect("pointer in fixture") = value;
    serde_json::to_vec(&json).unwrap()
}

fn demo() -> Selector {
    Selector::name(NameRule::new("ws-demo", &['-', '_']).unwrap())
}

fn posture(bytes: &[u8]) -> ContainerPosture {
    inspect(bytes).unwrap().posture(
        &BTreeMap::new(),
        Some(Path::new(SOCKET)),
        &Storage::default(),
    )
}

fn variant<T: std::fmt::Debug>(result: Result<T, EngineError>) -> &'static str {
    result.unwrap_err().variant()
}

#[test]
fn facts_from_info() {
    let facts = facts(VERSION, INFO).unwrap();
    let caps = &facts.capabilities;
    assert_eq!(caps.version, "5.4.2");
    assert_eq!(caps.api_version.as_deref(), Some("5.4.2"));
    assert_eq!(caps.isolation, Isolation::UserNamespace);
    assert_eq!(caps.cgroup_version, Some(2));
    assert_eq!(crate::satisfies(caps, &crate::CapabilityName::ALL), Ok(()));
    assert_eq!(caps.details["cgroup_manager"], "systemd");
    assert_eq!(facts.socket.as_deref(), Some(Path::new(SOCKET)));
    assert_eq!(release("5.4.2"), Some((5, 4)));
    assert_eq!(release("5.1.0-rc1"), Some((5, 1)));
    assert_eq!(release("10.0"), Some((10, 0)));
    assert_eq!(release("5"), None);
    assert_eq!(release("5-dev"), None);
    assert_eq!(release("dev"), None);
}

#[test]
fn an_undetected_capability_is_absent() {
    let caps = |pointer: &str, value: Value| {
        facts(VERSION, &with(INFO, pointer, value))
            .unwrap()
            .capabilities
    };
    let rootful = caps("/host/security/rootless", json!(false));
    assert!(!rootful.rootless && rootful.isolation == Isolation::Rootful);
    let v1 = caps("/host/cgroupVersion", json!("v1"));
    assert_eq!(v1.limits, LimitSupport::default());
    let undelegated = caps("/host/cgroupControllers", json!(["memory", "pids"]));
    assert!(!undelegated.limits.cpu && undelegated.limits.memory && undelegated.limits.pids);
    assert!(!caps("/host/networkBackend", json!("cni")).network_aliases);
    assert!(!caps("/host/networkBackendInfo/dns/path", json!("")).network_aliases);
}

#[test]
fn a_remote_engine_is_refused() {
    let info = with(INFO, "/host/serviceIsRemote", json!(true));
    assert_eq!(variant(facts(VERSION, &info).map(|_| ())), "unavailable");
}

#[test]
fn containers_are_listed() {
    let list = containers(PS, &demo()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name.as_str(), "ws-demo-web");
    assert_eq!(list[0].state, ContainerState::Running);
    assert_eq!(list[0].networks, ["ws-demo_app"]);
    assert_eq!(list[0].labels["io.spillway.workspace"], "demo");
    assert_eq!(list[0].created_at.unwrap().unix_seconds(), 1_797_888_100);
    let other = Selector::name(NameRule::new("ws-dem", &['-']).unwrap());
    assert_eq!(containers(PS, &other), Ok(vec![]));
}

#[test]
fn hostile_listings() {
    // Wrong types are refused.
    for (pointer, value) in [
        ("/0/Id", json!(12)),
        ("/0/Names", json!("ws-demo-web")),
        ("/0/Labels", json!(["a"])),
        ("/0/Created", json!("yesterday")),
        ("/0/Id", json!("--help")),
        ("/0/Names/0", json!("ws-demo-$(reboot)")),
        ("/0/Names/0", json!("ws-demo-a\u{1b}[2J")),
    ] {
        let result = containers(&with(PS, pointer, value), &demo());
        assert_eq!(variant(result), "untrusted_output", "{pointer}");
    }
    // An odd object that was not asked for does not hide the others.
    let mut list: Value = serde_json::from_slice(PS).unwrap();
    let mut odd = list[0].clone();
    odd["Names"][0] = json!("else where\n");
    odd["Id"] = json!("?");
    list.as_array_mut().unwrap().insert(0, odd);
    let bytes = serde_json::to_vec(&list).unwrap();
    assert_eq!(containers(&bytes, &demo()).unwrap().len(), 1);
    // Labels are cleaned; null lists are empty.
    let bytes = with(PS, "/0/Labels", json!({"note": "a\u{1b}[31mb\n"}));
    assert_eq!(
        containers(&bytes, &demo()).unwrap()[0].labels["note"],
        "a[31mb"
    );
    for pointer in ["/0/Labels", "/0/Networks"] {
        assert!(containers(&with(PS, pointer, Value::Null), &demo()).is_ok());
    }
    let nameless = containers(&with(PS, "/0/Names", json!([])), &demo());
    assert_eq!(nameless, Ok(vec![]));
}

#[test]
fn garbage_is_refused_without_panic_or_echo() {
    let nested = "[".repeat(100_000);
    for bytes in [
        b"".as_slice(),
        b"secret",
        b"{}",
        b"[1]",
        b"\xff\xfe",
        nested.as_bytes(),
        &PS[..PS.len() / 2],
    ] {
        let error = containers(bytes, &demo()).unwrap_err();
        assert_eq!(error.variant(), "untrusted_output");
        assert!(!error.to_string().contains("secret"));
        assert!(inspect(bytes).is_err() && stats(bytes, &[]).is_err());
        assert!(networks(bytes, &demo()).is_err() && volumes(bytes, &demo()).is_err());
        assert!(image_id(bytes).is_err() && container_id(bytes).is_err());
        assert!(volume_details(bytes).is_err() && facts(bytes, bytes).is_err());
    }
}

#[test]
fn networks_and_volumes_are_listed() {
    let nets = networks(fixture!("network-ls.json"), &demo()).unwrap();
    assert_eq!((nets.len(), nets[0].name.as_str()), (1, "ws-demo_app"));
    let vols = volumes(fixture!("volume-ls.json"), &demo()).unwrap();
    assert_eq!((vols.len(), vols[0].name.as_str()), (1, "ws-demo_data"));
    let none = Selector::label("io.spillway.workspace", "other").unwrap();
    assert_eq!(networks(fixture!("network-ls.json"), &none), Ok(vec![]));
    assert_eq!(volumes(fixture!("volume-ls.json"), &none), Ok(vec![]));
    let odd = with(
        fixture!("volume-ls.json"),
        "/0/Name",
        json!("ws-demo_a/../b"),
    );
    assert_eq!(variant(volumes(&odd, &demo())), "untrusted_output");
}

#[test]
fn identifiers() {
    let id = "ab".repeat(32);
    assert_eq!(
        container_id(format!("{id}\n").as_bytes()).unwrap().as_str(),
        id
    );
    for bad in ["", "abc", "--all", &"zz".repeat(32)] {
        assert_eq!(variant(container_id(bad.as_bytes())), "untrusted_output");
    }
    assert!(image_id(fixture!("image-inspect.json")).is_ok());
    assert_eq!(variant(image_id(b"[]")), "not_found");
}

#[test]
fn a_container_created_through_the_trait_is_compliant() {
    let found = posture(INSPECT);
    assert_eq!(audit(&found, &[], &Default::default()), []);
    assert_eq!(crate::posture::advisories(&found), []);
    assert_eq!(found.limits.cpus, Some(0.5));
    assert_eq!(found.limits.memory_bytes, Some(64 << 20));
    assert_eq!(found.limits.pids, Some(64));
}

#[test]
fn a_project_container_shows_what_it_breaks() {
    let inspected = inspect(INSPECT_PROJECT).unwrap();
    let names = inspected.volume_names().unwrap();
    assert_eq!(names[0].as_str(), "ws-demo_engine");
    let details = volume_details(fixture!("volume-inspect-bind.json")).unwrap();
    assert!(!details.sources.is_empty());
    let volumes = BTreeMap::from([(names[0].to_string(), details)]);
    let posture = inspected.posture(&volumes, Some(Path::new(SOCKET)), &Storage::default());
    let found = audit(&posture, &[], &Default::default());
    for expected in [
        Violation::EngineSocketMounted,
        Violation::NewPrivilegesAllowed,
        Violation::NoCpuLimit,
        Violation::EnvironmentNetwork,
    ] {
        assert!(found.contains(&expected), "{expected:?} in {found:?}");
    }
    assert!(found.iter().any(|v| matches!(
        v,
        Violation::CapabilitiesNotAllowed(caps) if caps.contains(&"CAP_NET_ADMIN".to_string())
    )));
}

#[test]
fn each_unsafe_setting_is_seen() {
    let host = |field: &str, value: Value| {
        posture(&with(INSPECT, &format!("/0/HostConfig/{field}"), value))
    };
    assert!(host("Privileged", json!(true)).privileged);
    for mode in ["host", "ns:/proc/1/ns/net"] {
        assert!(host("NetworkMode", json!(mode)).shares_environment_network);
    }
    assert_eq!(
        host("NetworkMode", json!("container:abc"))
            .joined_container
            .as_deref(),
        Some("abc")
    );
    assert_eq!(
        host("PidMode", json!("host")).environment_namespaces,
        ["pid"]
    );
    assert_eq!(
        host("IpcMode", json!("host")).environment_namespaces,
        ["ipc"]
    );
    assert_eq!(
        host("UTSMode", json!("host")).environment_namespaces,
        ["uts"]
    );
    assert!(!host("SecurityOpt", json!([])).no_new_privileges);
    assert!(!host("SecurityOpt", json!(["no-new-privileges:false"])).no_new_privileges);
    assert!(!host("ReadonlyRootfs", json!(false)).read_only_rootfs);
    for unlimited in [0, -1] {
        assert_eq!(host("Memory", json!(unlimited)).limits.memory_bytes, None);
        assert_eq!(host("NanoCpus", json!(unlimited)).limits.cpus, None);
        assert_eq!(host("PidsLimit", json!(unlimited)).limits.pids, None);
    }
    // Rootless Podman leaves this list empty even with `--device` (seen with 5.4); a version
    // or a mode that fills it is covered.
    let device = json!([{"PathOnHost": "/dev/fuse", "PathInContainer": "/dev/fuse"}]);
    assert_eq!(host("Devices", device).devices, ["/dev/fuse"]);
    assert!(host("MemorySwap", json!(-1)).swap_beyond_memory);
    let socket = posture(&with(INSPECT, "/0/Mounts/1/Source", json!(SOCKET)));
    assert!(socket.engine_socket_mounted);
    let writable = posture(&with(INSPECT, "/0/Mounts/1/RW", json!(true)));
    assert_eq!(writable.writable_binds, ["/srv/project"]);
}

#[test]
fn every_binding_of_a_port_is_read() {
    let ports = |bindings: Value| {
        let value = json!({ "80/tcp": bindings });
        posture(&with(INSPECT, "/0/HostConfig/PortBindings", value)).published_ports
    };
    let port = |address: Option<&str>, port| PublishedPort {
        container: "80/tcp".into(),
        address: address.map(|a| a.parse().unwrap()),
        port,
    };
    assert_eq!(
        ports(json!([
            {"HostIp": "127.0.0.1", "HostPort": "20000"},
            {"HostIp": "0.0.0.0", "HostPort": "20000"},
            {"HostIp": "::1", "HostPort": "20001"}
        ])),
        [
            port(Some("127.0.0.1"), Some(20000)),
            port(Some("0.0.0.0"), Some(20000)),
            port(Some("::1"), Some(20001)),
        ]
    );
    // What cannot be read is published all the same, and is no address or port.
    for (binding, expected) in [
        (json!([{"HostPort": "8080"}]), port(None, Some(8080))),
        (
            json!([{"HostIp": "", "HostPort": "8080"}]),
            port(None, Some(8080)),
        ),
        (
            json!([{"HostIp": "127.0.0.1", "HostPort": ""}]),
            port(Some("127.0.0.1"), None),
        ),
        (
            json!([{"HostIp": "127.0.0.1", "HostPort": "0"}]),
            port(Some("127.0.0.1"), None),
        ),
        (
            json!([{"HostIp": "localhost", "HostPort": "20000-20002"}]),
            port(None, None),
        ),
        (json!([1]), port(None, None)),
        (json!([]), port(None, None)),
        (json!(null), port(None, None)),
        (json!("20000"), port(None, None)),
    ] {
        assert_eq!(ports(binding.clone()), [expected], "{binding}");
    }
}

#[test]
fn only_no_is_read_as_no_restart_policy() {
    let policy = |value: Value| with(INSPECT, "/0/HostConfig/RestartPolicy", value);
    assert!(!posture(&policy(json!({"Name": "no"}))).restarts);
    for name in [
        "always",
        "unless-stopped",
        "on-failure",
        "something-new",
        "",
    ] {
        assert!(posture(&policy(json!({"Name": name}))).restarts, "{name:?}");
    }
    for unreadable in [json!(null), json!({}), json!({"Name": 1}), json!("no")] {
        let bytes = policy(unreadable.clone());
        assert_eq!(variant(inspect(&bytes)), "untrusted_output", "{unreadable}");
    }
}

#[test]
fn a_missing_security_field_is_not_read_as_safe() {
    for field in [
        "Privileged",
        "NetworkMode",
        "Memory",
        "ReadonlyRootfs",
        "PidMode",
        "RestartPolicy",
    ] {
        let mut json: Value = serde_json::from_slice(INSPECT).unwrap();
        json[0]["HostConfig"].as_object_mut().unwrap().remove(field);
        let bytes = serde_json::to_vec(&json).unwrap();
        assert_eq!(variant(inspect(&bytes)), "untrusted_output", "{field}");
    }
    assert_eq!(variant(inspect(b"[]")), "not_found");
}

#[test]
fn socket_exposure() {
    let engine = Some(Path::new(SOCKET));
    for yes in [
        "/",
        "/run",
        "/run/user",
        "/run/user/1000/podman",
        SOCKET,
        "/srv/docker.sock",
        "/run/docker.sock",
    ] {
        assert!(exposes_socket(Path::new(yes), engine), "{yes}");
    }
    for no in [
        "/srv",
        "/run/user/1000/pod",
        "/run/user/1001",
        "/srv/app.sock.d",
    ] {
        assert!(!exposes_socket(Path::new(no), engine), "{no}");
    }
}

#[test]
fn outcomes() {
    let outcome = |oom: bool, code: i32| {
        let bytes = with(INSPECT, "/0/State/OOMKilled", json!(oom));
        inspect(&with(&bytes, "/0/State/ExitCode", json!(code)))
            .unwrap()
            .outcome()
    };
    assert_eq!(outcome(false, 0), ExitOutcome::Exited(0));
    assert_eq!(outcome(false, 125), ExitOutcome::Exited(125));
    assert_eq!(outcome(false, 137), ExitOutcome::Killed);
    assert_eq!(outcome(false, 143), ExitOutcome::Killed);
    assert_eq!(outcome(true, 137), ExitOutcome::OomKilled);
}

#[test]
fn stats_become_numbers() {
    const STATS: &[u8] = fixture!("stats.json");
    let full = "6e0ab36f1bb9f8c94256dbc60994d0d4a8c14f2fe715aff8d94c39533fe95ab2";
    let asked = [ContainerId::new(full).unwrap()];
    let list = stats(STATS, &asked).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name.as_str(), "ws-demo-web");
    assert_eq!(list[0].mem_bytes, 53_250);
    assert_eq!(list[0].mem_limit_bytes, 67_110_000);
    assert!((list[0].cpu_percent - 1.0).abs() < 1e-9);
    assert_eq!(list[0].pids, 1);
    let other = [ContainerId::new("f".repeat(64)).unwrap()];
    assert_eq!(stats(STATS, &other), Ok(vec![]));
    let absent = with(STATS, "/0/mem_usage", json!("--"));
    assert_eq!(stats(&absent, &asked).unwrap()[0].mem_bytes, 0);
    for (field, value) in [
        ("cpu_percent", json!("NaN%")),
        ("cpu_percent", json!("-1%")),
        ("cpu_percent", json!(1.0)),
        ("mem_usage", json!("1MB")),
        ("mem_usage", json!("1XB / 2MB")),
        ("mem_usage", json!("1e999GB / 2MB")),
        ("pids", json!("-4")),
    ] {
        let bytes = with(STATS, &format!("/0/{field}"), value);
        assert_eq!(
            variant(stats(&bytes, &asked)),
            "untrusted_output",
            "{field}"
        );
    }
}

#[test]
fn sizes() {
    for (text, bytes) in [
        ("0B", 0),
        ("53.25kB", 53_250),
        ("1.5GiB", 1_610_612_736),
        ("35.3GB", 35_300_000_000),
        ("--", 0),
    ] {
        assert_eq!(size(text), Some(bytes), "{text}");
    }
    for bad in ["", "12", "B", "1.2.3MB", "-1MB", "1 MB", "99999999PB"] {
        assert_eq!(size(bad), None, "{bad}");
    }
}

#[test]
fn log_streams_are_merged_cleaned_and_cut() {
    let name = ContainerName::new("ws-demo-web").unwrap();
    let out = vec![
        "2026-12-21T21:21:41.975871000Z out".to_string(),
        "2026-12-21T21:21:43.000000000Z a\u{1b}[31mb".to_string(),
        "2026-12-21T21:21:44.000000000Z".to_string(),
    ];
    let err = vec![
        "time=\"2026-12-21\" level=warning msg=\"from the CLI\"".to_string(),
        format!("2026-12-21T21:21:42.000000000Z {}", "x".repeat(20_000)),
    ];
    let lines = logs(&name, [out, err], &LogQuery::tail(3));
    let texts: Vec<_> = lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts.len(), 3);
    assert_eq!(texts[0].len(), MAX_LOG_LINE_CHARS);
    assert_eq!(texts[1..], ["a[31mb", ""]);
}

/// Messages recorded from Podman 5.4.
#[test]
fn error_messages() {
    for (stderr, expected) in [
        ("Error: no container with name or ID \"x\" found: no such container", "not_found"),
        ("Error: no pod with name or ID x found: no such pod", "not_found"),
        ("Error: adding pod to state: name \"x\" is in use: pod already exists", "conflict"),
        ("Error: no volume with name \"x\" found: no such volume", "not_found"),
        ("Error: unable to find network with name or ID x: network not found", "not_found"),
        ("Error: localhost/x: image not known", "not_found"),
        ("Error: creating container storage: the container name \"x\" is already in use by 6e0a. You have to remove that container to be able to reuse that name: that name is already in use, or use --replace to instruct Podman to do so.", "conflict"),
        ("Error: volume x is being used by the following container(s): 6e0a: volume is being used", "conflict"),
        ("Error: \"x\" has associated containers with it. Use -f to forcibly delete containers and pods: network is being used", "conflict"),
        ("Error: network name x already used: network already exists", "conflict"),
        ("Error: container x is already connected to network y: network is already connected", "conflict"),
        ("Error: container x has dependent containers which must be removed before it: y: container already exists", "conflict"),
        ("Error: unable to start container \"x\": crun: executable file `/nope` not found: No such file or directory", "runtime"),
        ("", "runtime"),
    ] {
        assert_eq!(error(stderr).variant(), expected, "{stderr}");
    }
    let noisy = "time=\"x\" level=warning msg=\"no such container\"\nError: \u{1b}[31mboom\n";
    assert_eq!(
        error(noisy),
        EngineError::Runtime {
            message: "[31mboom".into()
        }
    );
    let EngineError::Runtime { message } = error(&format!("Error: {}", "y".repeat(5000))) else {
        panic!("expected a runtime error");
    };
    assert_eq!(message.len(), MAX_TEXT);
}

#[test]
fn the_namespaces_of_a_foreign_container_cannot_be_joined() {
    for field in ["PidMode", "IpcMode", "UTSMode"] {
        let pointer = format!("/0/HostConfig/{field}");
        let joined = posture(&with(INSPECT, &pointer, json!("container:abc")));
        let broken = |siblings: &[&str]| {
            crate::posture::audit(&joined, siblings, &Default::default())
                .iter()
                .any(|v| v.to_string().contains("outside the workspace"))
        };
        assert!(broken(&[]), "{field}");
        assert!(!broken(&["abc"]), "{field}");
    }
}

const STORAGE_INFO: &str = r#"{"graphRoot": "/srv/store", "volumePath": "/srv/store/volumes"}"#;

fn storage() -> Storage {
    let store: Value = serde_json::from_str(STORAGE_INFO).unwrap();
    facts(VERSION, &with(INFO, "/store", store))
        .unwrap()
        .storage
}

#[test]
fn mounts_and_network_names_are_reported() {
    let details = VolumeDetails {
        sources: Vec::new(),
        unknown_options: Vec::new(),
        labels: BTreeMap::from([("io.spillway.workspace".into(), "demo".into())]),
    };
    let volumes = BTreeMap::from([("ws-demo_data".to_string(), details.clone())]);
    let found = inspect(INSPECT)
        .unwrap()
        .posture(&volumes, None, &storage());
    assert_eq!(
        found.mounts,
        [
            ObservedMount::Volume {
                name: "ws-demo_data".into(),
                labels: details.labels,
                unknown_options: Vec::new(),
                writable: true,
            },
            ObservedMount::Path {
                paths: vec!["/srv/project".into()],
                writable: false,
            },
        ]
    );
    assert!(!found.engine_storage_mounted);
    for name in ["ws-demo-web", "6e0ab36f1bb9"] {
        assert!(found.network_names.iter().any(|n| n == name), "{name}");
    }
    let named = posture(&with(INSPECT, "/0/Config/Hostname", json!("ws-other-web")));
    assert!(named.network_names.iter().any(|n| n == "ws-other-web"));
}

#[test]
fn a_path_into_the_engines_storage_is_seen() {
    let at = |source: &str| {
        let bytes = with(INSPECT, "/0/Mounts/1/Source", json!(source));
        let inspected = inspect(&bytes).unwrap();
        let by_path = inspected.volume_paths(&storage());
        let volumes = by_path
            .iter()
            .filter(|n| n.as_str() == "ws-other_data")
            .map(|n| (n.to_string(), VolumeDetails::default()))
            .collect();
        inspected.posture(&volumes, None, &storage())
    };
    // One volume, by its folder: it is that volume.
    let volume = at("/srv/store/volumes/ws-other_data/_data");
    assert!(!volume.engine_storage_mounted);
    assert!(volume
        .mounts
        .iter()
        .any(|m| matches!(m, ObservedMount::Volume { name, .. } if name == "ws-other_data")));
    for source in [
        "/srv",
        "/srv/store",
        "/srv/store/overlay",
        "/srv/store/volumes",
        "/srv/store/volumes/unknown/_data",
    ] {
        assert!(at(source).engine_storage_mounted, "{source}");
    }
    assert!(!at("/srv/other").engine_storage_mounted);
}

#[test]
fn every_option_of_a_volume_that_names_a_folder_is_judged() {
    let options = json!({
        "type": "overlay",
        "device": "overlay",
        "o": "lowerdir=/srv/a:/srv/b\\:c,upperdir=/srv/up,workdir=/srv/work,uid=1000,novelty=1",
        "Sparkle": "yes",
    });
    let bytes = with(fixture!("volume-inspect-bind.json"), "/0/Options", options);
    let details = volume_details(&bytes).unwrap();
    let found: Vec<_> = details
        .sources
        .iter()
        .map(|s| (s.path.as_str(), s.read_only))
        .collect();
    assert_eq!(
        found,
        [
            ("overlay", false),
            ("/srv/a", true),
            ("/srv/b:c", true),
            ("/srv/up", false),
            ("/srv/work", false),
        ]
    );
    assert_eq!(details.unknown_options, ["Sparkle", "o=novelty"]);
}

#[test]
fn a_folder_named_by_a_volume_option_is_a_mount() {
    let options = json!({"type": "overlay", "o": "lowerdir=/srv/low,upperdir=/srv/up"});
    let bytes = with(fixture!("volume-inspect-bind.json"), "/0/Options", options);
    let details = volume_details(&bytes).unwrap();
    let inspected = inspect(INSPECT_PROJECT).unwrap();
    let name = inspected.volume_names().unwrap()[0].to_string();
    let volumes = BTreeMap::from([(name, details)]);
    let posture = inspected.posture(&volumes, None, &Storage::default());
    for expected in ["/srv/low", "/srv/up"] {
        assert!(
            posture.mounts.iter().any(|m| matches!(
                m,
                ObservedMount::Path { paths, .. } if paths[0] == Path::new(expected)
            )),
            "{expected}: {:?}",
            posture.mounts
        );
    }
}
