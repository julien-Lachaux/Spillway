//! The Tauri shell (`crates/spillway/src-tauri`) is built apart, where a webview exists. What it
//! must keep equal to the rest of the workspace is checked here, on its files.

use std::fs;
use std::path::Path;

use serde_json::Value;
use spillway_ui_commands::{COMMANDS, SHELL_COMMANDS};

fn file(name: &str) -> String {
    let shell = Path::new(env!("CARGO_MANIFEST_DIR")).join("../spillway/src-tauri");
    fs::read_to_string(shell.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn json(name: &str) -> Value {
    serde_json::from_str(&file(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The lines between the line `opening` and the next line `closing`, trimmed.
fn block(text: &str, opening: &str, closing: &str) -> Vec<String> {
    text.lines()
        .skip_while(|line| *line != opening)
        .skip(1)
        .take_while(|line| *line != closing)
        .map(|line| line.trim().to_string())
        .collect()
}

#[test]
fn the_shell_declares_the_commands_of_the_core_and_no_other() {
    let declared: Vec<String> = block(&file("build.rs"), "const COMMANDS: &[&str] = &[", "];")
        .iter()
        .map(|line| line.trim_matches(['"', ',']).to_string())
        .collect();
    let all: Vec<&str> = COMMANDS.iter().chain(&SHELL_COMMANDS).copied().collect();
    assert_eq!(declared, all);

    let registered: Vec<String> = block(&file("src/main.rs"), "commands! {", "}")
        .iter()
        .map(|line| line.split('(').next().unwrap_or_default().to_string())
        .collect();
    assert_eq!(registered, COMMANDS);
    let own = format!("$($name),*, {}]", SHELL_COMMANDS.join(", "));
    assert!(file("src/main.rs").contains(&own), "{own}");
}

/// The window has no frame of the system: what the view's own bar asks of it, its zoom, that it
/// is asked to quit, and no more.
const WINDOW_PERMISSIONS: [&str; 9] = [
    "core:window:allow-minimize",
    "core:window:allow-toggle-maximize",
    "core:window:allow-close",
    "core:window:allow-is-maximized",
    "core:window:allow-start-dragging",
    "core:window:allow-internal-toggle-maximize",
    "core:webview:allow-set-webview-zoom",
    "core:event:allow-listen",
    "core:event:allow-unlisten",
];

#[test]
fn the_window_is_allowed_these_commands_only() {
    let capability = json("capabilities/main.json");
    let allowed: Vec<String> = COMMANDS
        .iter()
        .chain(&SHELL_COMMANDS)
        .map(|name| format!("allow-{}", name.replace('_', "-")))
        .chain(WINDOW_PERMISSIONS.map(String::from))
        .collect();
    assert!(file("src/main.rs").contains(".decorations(false)"));
    assert_eq!(capability["permissions"], serde_json::json!(allowed));
    assert_eq!(capability["windows"], serde_json::json!(["main"]));
    assert!(capability.get("remote").is_none());
    // No other capability file.
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../spillway/src-tauri/capabilities");
    assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
}

#[test]
fn nothing_remote_is_loaded() {
    let settings = json("tauri.conf.json");
    let security = &settings["app"]["security"];
    assert_eq!(security["capabilities"], serde_json::json!(["main"]));
    let csp = security["csp"].as_str().unwrap();
    assert!(csp.starts_with("default-src 'none';"), "{csp}");
    for source in csp.split([' ', ';']).filter(|s| s.contains(':')) {
        assert!(
            ["ipc:", "http://ipc.localhost"].contains(&source),
            "{source}"
        );
    }
    assert!(!csp.contains("unsafe") && !csp.contains('*'), "{csp}");
    assert!(settings["build"].get("devUrl").is_none());
}

#[test]
fn the_application_has_the_version_of_spillway() {
    // Its own workspace cannot inherit it.
    let manifest = file("Cargo.toml");
    let line = format!("version = \"{}\"", env!("CARGO_PKG_VERSION"));
    assert!(manifest.lines().any(|l| l == line), "expected {line}");
    assert!(json("tauri.conf.json").get("version").is_none());
}
