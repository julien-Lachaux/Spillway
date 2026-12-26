//! The real fleet: the client's list, and the constant command lines sent through a fake `ssh`
//! and fake local programs.
#![cfg(unix)]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use std::fs;

use executable::write_executable;
use serde_json::{json, Map};
use spillway_ui_commands::{Fleet, Member, Program, SshFleet};

/// One test only: it sets the variables of the process.
#[test]
fn programs_are_called_locally_and_over_ssh_with_constant_command_lines() {
    let home = tempfile::tempdir().unwrap();
    let at = |relative: &str| home.path().join(relative);
    let program = |name: &str, body: &str| {
        write_executable(&at(&format!("bin/{name}")), &format!("#!/bin/sh\n{body}\n"));
    };
    let answering = |name: &str| {
        format!(
            "if [ \"$1\" = version ]; then echo '{{\"name\":\"{name}\",\"version\":\"1.0.0\",\
             \"contract_min\":1,\"contract_max\":1}}'; exit; fi\n\
             cat >> \"$HOME/requests\"; echo >> \"$HOME/requests\"\n\
             echo '{{\"ok\":true,\"contract\":1,\"data\":{{\"from\":\"{name}\"}}}}'"
        )
    };
    program("spillway-env", &answering("spillway-env"));
    program("spillway-orchestrator", &answering("spillway-orchestrator"));
    program(
        "ssh",
        "printf '%s\\n' \"$*\" >> \"$HOME/ssh.args\"\n\
         for last; do verb=$last; done\n\
         while [ $# -gt 2 ]; do shift; done\n\
         exec \"$HOME/bin/$1\" \"$verb\"",
    );
    let config = at("config/spillway");
    fs::create_dir_all(&config).unwrap();
    let list = config.join("environments.toml");
    fs::write(
        &list,
        "environments = [ \"agent@bare\", \
         { name = \"dev-1\", address = \"agent@dev-1\", fingerprint = \"SHA256:x\" } ]\n",
    )
    .unwrap();
    fs::set_permissions(&list, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders = vec![at("bin")];
    folders.extend(std::env::split_paths(&path));
    std::env::set_var("PATH", std::env::join_paths(folders).unwrap());
    std::env::set_var("HOME", home.path());
    std::env::set_var("XDG_CONFIG_HOME", at("config"));

    let member = |name: Option<&str>, address: Option<&str>| Member {
        name: name.map(String::from),
        address: address.map(String::from),
        // The one the list above pins.
        fingerprint: (name == Some("dev-1")).then(|| "SHA256:x".into()),
    };
    assert_eq!(
        SshFleet.members().unwrap(),
        [
            member(Some("local"), None),
            member(None, Some("agent@bare")),
            member(Some("dev-1"), Some("agent@dev-1")),
        ]
    );
    for environment in ["local", "dev-1"] {
        for target in [Program::Env, Program::Orchestrator] {
            assert_eq!(
                SshFleet.version(environment, target).unwrap().name,
                target.name()
            );
            let data = SshFleet
                .call(environment, target, "status", Map::new())
                .unwrap();
            assert_eq!(data, json!({"from": target.name()}));
        }
    }
    assert!(SshFleet.version("gone", Program::Env).is_err());

    let sent = fs::read_to_string(at("ssh.args")).unwrap();
    for line in sent.lines() {
        let remote = line.split_once("-- agent@dev-1 ").unwrap().1;
        assert!(
            [
                "spillway-env version",
                "spillway-env rpc",
                "spillway-orchestrator version",
                "spillway-orchestrator rpc",
            ]
            .contains(&remote),
            "{remote}"
        );
        assert!(line.contains("StrictHostKeyChecking=yes"), "{line}");
    }
    assert_eq!(sent.lines().count(), 4);
    let requests = fs::read_to_string(at("requests")).unwrap();
    assert!(requests.lines().all(|r| r.contains("\"operator\"")));
}
