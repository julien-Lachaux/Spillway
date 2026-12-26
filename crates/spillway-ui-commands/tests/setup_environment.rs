//! Adding an environment through the commands of the interface: what is confirmed is what gets
//! pinned, and nothing is kept without a confirmation. A fake `ssh` stands for the machine.
#![cfg(unix)]

#[path = "support/home.rs"]
mod home;

use std::fs;

use home::{refused, Home};
use serde_json::json;

#[test]
fn an_environment_is_added_only_with_the_confirmed_host_key() {
    let home = Home::new();
    // The key the machine presents is in `machine/key`.
    home.program(
        "ssh",
        "printf '%s\\n' \"$*\" >> \"$HOME/ssh.args\"\n\
         if [ \"$1\" = -G ]; then printf 'user agent\\nhostname 192.0.2.7\\nport 2222\\n'; exit; fi\n\
         case \"$*\" in *' spillway-env rpc') cat >> \"$HOME/requests\"\n\
         echo '{\"ok\":true,\"contract\":1,\"data\":{}}'; exit ;; esac\n\
         if [ -f \"$HOME/machine/says\" ]; then\n\
         cat \"$HOME/machine/says\" >&2; exit $(cat \"$HOME/machine/status\"); fi\n\
         file=\n\
         for word; do case \"$word\" in\n\
         UserKnownHostsFile=*) file=${word#*=}; file=${file#?}; file=${file%?} ;;\n\
         esac; done\n\
         [ -f \"$HOME/machine/key\" ] || { echo 'Permission denied (publickey).' >&2; exit 255; }\n\
         echo \"alias ssh-ed25519 $(cat \"$HOME/machine/key\")\" > \"$file\"\n\
         cat \"$HOME/machine/version\"",
    );
    home.program(
        "ssh-keygen",
        "echo \"256 SHA256:$(awk '{print $3}' \"$3\") alias (ED25519)\"",
    );
    let version = |min: u32, max: u32| {
        format!(
            "{{\"name\":\"spillway-env\",\"version\":\"9.9.9\",\
             \"contract_min\":{min},\"contract_max\":{max}}}\n"
        )
    };
    home.write("machine/key", "first");
    home.write("machine/version", &version(1, 1));
    let app = home.app();
    let asked = json!({"name": "dev-1", "address": "agent@dev-1"});
    let list = "config/spillway/environments.toml";
    let keys = || {
        fs::read_dir(home.path("config/spillway/known_hosts.d")).map_or(0, |folder| folder.count())
    };

    for (name, address) in [
        ("Dev", "agent@dev-1"),
        ("local", "a@b"),
        ("a", "-o@b"),
        ("a", "ssh://b"),
        ("a", "-oProxyCommand=id"),
    ] {
        let args = json!({"name": name, "address": address});
        assert_eq!(
            refused(&app, "environment_probe", args).0,
            "invalid_request"
        );
    }
    assert_eq!(home.read("ssh.args"), "", "nothing is contacted");

    // The test connection shows the key and keeps nothing.
    let probed = app.dispatch("environment_probe", asked.clone()).unwrap();
    assert_eq!(probed["fingerprint"], "SHA256:first");
    assert_eq!(probed["version"], "9.9.9");
    assert_eq!(probed["blocked"], json!(null));
    assert_eq!(
        probed["target"],
        json!({"user": "agent", "server": "192.0.2.7", "port": "2222"})
    );
    assert_eq!(home.read(list), "");
    assert_eq!(keys(), 0);
    let sent = home.read("ssh.args");
    for option in [
        "BatchMode=yes",
        "PreferredAuthentications=publickey",
        "ForwardAgent=no",
    ] {
        assert!(sent.contains(option), "{sent}");
    }

    // There is no way to add without a fingerprint.
    assert_eq!(
        refused(&app, "environment_add", asked.clone()).0,
        "invalid_request"
    );

    // The key changed between what was shown and the confirmation.
    home.write("machine/key", "second");
    let confirmed =
        json!({"name": "dev-1", "address": "agent@dev-1", "fingerprint": "SHA256:first"});
    let (code, message) = refused(&app, "environment_add", confirmed);
    assert_eq!(code, "fingerprint_changed");
    assert!(message.contains("SHA256:second"), "{message}");
    assert_eq!(home.read(list), "");
    assert_eq!(keys(), 0);

    let confirmed =
        json!({"name": "dev-1", "address": "agent@dev-1", "fingerprint": "SHA256:second"});
    let added = app.dispatch("environment_add", confirmed.clone()).unwrap();
    assert_eq!(added["fingerprint"], "SHA256:second");
    assert!(home.read(list).contains("SHA256:second"));
    assert_eq!(
        home.read("config/spillway/known_hosts.d/dev-1"),
        "alias ssh-ed25519 second\n"
    );
    assert_eq!(keys(), 1);

    assert_eq!(refused(&app, "environment_add", confirmed).0, "name_taken");
    assert_eq!(refused(&app, "environment_probe", asked).0, "name_taken");

    // Its roles are asked of the machine, never one it cannot have.
    for roles in [json!([]), json!(["sensei"]), json!(["dev", "root"])] {
        let args = json!({"environment": "dev-1", "roles": roles});
        assert_eq!(
            refused(&app, "environment_roles", args).0,
            "invalid_request"
        );
    }
    assert_eq!(home.read("requests"), "");
    let roles = json!({"environment": "dev-1", "roles": ["dev", "runner"]});
    app.dispatch("environment_roles", roles).unwrap();
    let sent = home.read("requests");
    assert!(sent.contains("environment.request-roles"), "{sent}");
    assert!(sent.contains("\"roles\":[\"dev\",\"runner\"]"), "{sent}");

    // An incompatible environment can be added: it says why it is blocked.
    home.write("machine/version", &version(7, 8));
    let other = json!({"name": "dev-2", "address": "agent@dev-2"});
    let probed = app.dispatch("environment_probe", other.clone()).unwrap();
    assert!(probed["blocked"]
        .as_str()
        .unwrap()
        .contains("contracts 7 to 8"));

    // A name of the `ssh` configuration is enough, and goes to `ssh` as one argument.
    let alias = json!({"name": "dev-3", "address": "dev-alias"});
    app.dispatch("environment_probe", alias).unwrap();
    assert!(home
        .read("ssh.args")
        .contains("-- dev-alias spillway-env version"));

    // Each cause has its code, and nothing is added.
    for (status, says, expected) in [
        (
            "255",
            "agent@dev-2: Permission denied (publickey).",
            "ssh_key_refused",
        ),
        (
            "255",
            "ssh: Could not resolve hostname dev-2: Name or service not known",
            "server_unknown",
        ),
        (
            "255",
            "ssh: connect to host dev-2 port 22: Connection timed out",
            "unreachable",
        ),
        (
            "127",
            "bash: line 1: spillway-env: command not found",
            "spillway_env_missing",
        ),
        (
            "1",
            "[spillway-env] ERROR: unknown command: version (up, down, ls, stats)",
            "legacy_spillway_env",
        ),
        ("1", "something else", "unexpected_answer"),
    ] {
        home.write("machine/says", says);
        home.write("machine/status", status);
        let (code, message) = refused(&app, "environment_probe", other.clone());
        assert_eq!(code, expected);
        assert!(message.contains(says), "{message}");
        assert_eq!(keys(), 1);
    }

    // Without `ssh` on the workstation, the message is about this computer.
    fs::remove_file(home.path("bin/ssh")).unwrap();
    std::env::set_var("PATH", home.path("bin"));
    assert_eq!(refused(&app, "environment_probe", other).0, "ssh_missing");
}
