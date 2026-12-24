//! Removing an environment through the commands of the interface: what the client holds of it
//! goes, and the machine is not contacted. A fake `ssh` would record any attempt.
#![cfg(unix)]

#[path = "support/home.rs"]
mod home;

use home::{refused, Home};
use serde_json::json;

#[test]
fn a_removed_environment_leaves_nothing_on_the_workstation() {
    let home = Home::new();
    home.program("ssh", "echo \"$@\" >> \"$HOME/ssh.args\"; exit 255");
    let list = "config/spillway/environments.toml";
    let entry = |name: &str| {
        format!("{{ name = \"{name}\", address = \"agent@{name}\", fingerprint = \"SHA256:x\" }}")
    };
    home.write(
        list,
        &format!(
            "environments = [\"agent@bare\", {}, {}]\n",
            entry("dev-1"),
            entry("dev-2")
        ),
    );
    let file = home.path(list);
    std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    home.write("config/spillway/known_hosts.d/dev-1", "key");
    home.write("state/spillway/client/dev-1.json", "{}");
    let app = home.app();

    for (name, code) in [
        ("local", "invalid_request"),
        ("elsewhere", "unknown_environment"),
        ("agent@bare", "unknown_environment"),
    ] {
        let args = json!({"environment": name});
        assert_eq!(refused(&app, "environment_remove", args).0, code, "{name}");
    }
    app.dispatch("environment_remove", json!({"environment": "dev-1"}))
        .unwrap();

    let kept = home.read(list);
    assert!(!kept.contains("dev-1"), "{kept}");
    assert!(
        kept.contains("dev-2") && kept.contains("agent@bare"),
        "{kept}"
    );
    assert!(!home.path("config/spillway/known_hosts.d/dev-1").exists());
    assert!(!home.path("state/spillway/client/dev-1.json").exists());
    assert_eq!(home.read("ssh.args"), "", "nothing is contacted");
    let args = json!({"environment": "dev-1"});
    assert_eq!(
        refused(&app, "environment_remove", args).0,
        "unknown_environment"
    );
}
