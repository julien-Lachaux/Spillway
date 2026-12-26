//! `configuration.import`: what a remote orchestrator needs from the workstation. The matrix, the
//! environments chosen by the operator with their confirmed host keys, and an SSH key of its own,
//! made here: its private part never leaves this machine. Nothing of GitHub is ever part of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spillway::environments::{self, Named, LOCAL};
use spillway_common::request::{Actor, Request};
use spillway_routing::{plain, Matrix, MAX_BYTES};

use crate::api;
use crate::environments::Environments;
use crate::error::Failure;
use crate::store::Store;

const KEY_FILE: &str = "orchestrator_key";
const MATRIX_FILE: &str = "routing.toml";
const MAX_ENVIRONMENTS: usize = 32;
/// A machine has a few host keys, one line each.
const MAX_HOST_KEY_BYTES: usize = 16 * 1024;

/// One environment, as the workstation gives it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Given {
    pub name: String,
    pub address: String,
    pub fingerprint: String,
    /// The lines of its confirmed host key file.
    pub host_key: String,
}

/// The private key this orchestrator presents to its environments.
pub fn key_file(folder: &Path) -> PathBuf {
    folder.join(KEY_FILE)
}

/// Base64, as `ssh` writes it.
fn is_base64(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

/// Only plain keys under the alias of `name`: no marker, pattern or other machine.
fn check_host_key(name: &str, text: &str) -> Result<(), String> {
    let alias = environments::key_alias(name);
    let good = |line: &str| {
        let words: Vec<&str> = line.split(' ').collect();
        matches!(words[..], [host, kind, key] if host == alias
            && !kind.is_empty()
            && kind.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'@'))
            && is_base64(key))
    };
    let mut lines = text.lines().peekable();
    if text.len() > MAX_HOST_KEY_BYTES || lines.peek().is_none() || !lines.all(good) {
        return Err(format!("the host key of {name} is not one"));
    }
    Ok(())
}

fn check(given: &[Given]) -> Result<Vec<Named>, String> {
    if given.len() > MAX_ENVIRONMENTS {
        return Err(format!("at most {MAX_ENVIRONMENTS} environments"));
    }
    let mut list: Vec<Named> = Vec::new();
    for g in given {
        environments::check_name(&g.name)?;
        environments::check_address(&g.address)?;
        check_host_key(&g.name, &g.host_key)?;
        if !g.fingerprint.strip_prefix("SHA256:").is_some_and(is_base64) {
            return Err(format!("the fingerprint of {} is not one", g.name));
        }
        if list.iter().any(|n| n.name == g.name) {
            return Err("an environment is given twice".into());
        }
        list.push(Named {
            name: g.name.clone(),
            address: g.address.clone(),
            fingerprint: g.fingerprint.clone(),
        });
    }
    Ok(list)
}

/// The public part of the key of this orchestrator, made at the first call.
fn public_key(folder: &Path) -> Result<String, String> {
    let key = key_file(folder);
    let keygen = |args: &[&str]| {
        let output = Command::new("ssh-keygen")
            .args(args)
            .arg("-f")
            .arg(&key)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot start ssh-keygen: {e}"))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            let said = String::from_utf8_lossy(&output.stderr);
            Err(format!(
                "ssh-keygen cannot make or read the key of the orchestrator: {}",
                plain(said.trim())
            ))
        }
    };
    if !key.exists() {
        keygen(&[
            "-q",
            "-t",
            "ed25519",
            "-N",
            "",
            "-C",
            "spillway-orchestrator",
        ])?;
    }
    let text = String::from_utf8(keygen(&["-y"])?).unwrap_or_default();
    match text.split_whitespace().collect::<Vec<_>>()[..] {
        ["ssh-ed25519", key, ..] if is_base64(key) => Ok(format!("ssh-ed25519 {key}")),
        _ => Err("the key of the orchestrator is not an ed25519 key".into()),
    }
}

/// Replace the matrix, and the environments when they are given.
///
/// Where agents also work on this machine, they could read the key and use it on every environment
/// that authorizes it: refused unless the operator accepts it with `shared_agents`.
pub fn import(
    store: &Store,
    folder: &Path,
    calls: &dyn Environments,
    request: &Request,
) -> Result<Value, Failure> {
    request.allow_args(&["matrix", "environments", "shared_agents"])?;
    if request.actor != Actor::Operator {
        return Err(Failure::new(
            "not_permitted",
            "configuration.import is for the operator",
        ));
    }
    let accepted = match request.args.get("shared_agents") {
        None | Some(Value::Null) => false,
        Some(value) => value
            .as_bool()
            .ok_or_else(|| Failure::invalid("`shared_agents` must be true or false"))?,
    };
    if !accepted && api::shared_environment(calls).is_some() {
        return Err(Failure::new(
            "not_permitted",
            "this machine also has the role dev: its agents could read the SSH key of the \
             orchestrator. Use a machine without agents, or accept it with `shared_agents`",
        ));
    }
    let matrix = request
        .args
        .get("matrix")
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::invalid("`matrix` is required"))?;
    if matrix.len() as u64 > MAX_BYTES || Matrix::parse(matrix).is_err() {
        return Err(Failure::invalid(
            "`matrix` is refused: check it with 'spillway routing check'",
        ));
    }
    let given: Option<Vec<Given>> = match request.args.get("environments") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            Vec::deserialize(value)
                .map_err(|_| Failure::invalid("`environments` is not in the expected format"))?,
        ),
    };
    let list = given
        .as_deref()
        .map(check)
        .transpose()
        .map_err(Failure::invalid)?;

    // Never over what the operator wrote on this machine.
    let refused = |why: String| Failure::new("invalid_state", why);
    let before = environments::read_copy(folder).map_err(refused)?;
    let matrix_file = folder.join(MATRIX_FILE);
    if before.is_none() && matrix_file.exists() {
        let same = fs::read_to_string(&matrix_file).is_ok_and(|text| text == matrix);
        if !same {
            return Err(refused(
                "this machine has its own matrix, which is kept: remove it to receive a copy"
                    .into(),
            ));
        }
    }
    let before = before.unwrap_or_default();
    let after = list.unwrap_or_else(|| before.clone());
    let known = |name: &String| name == LOCAL || after.iter().any(|n| n.name == *name);
    for (project, settings) in store.projects()? {
        if let Some(name) = settings.environments.iter().find(|n| !known(n)) {
            return Err(refused(format!(
                "the project {project} of this orchestrator works on {name}: it cannot be left out"
            )));
        }
    }

    let failed = Failure::runtime;
    fs::create_dir_all(folder)
        .map_err(|e| failed(format!("cannot make the configuration folder: {e}")))?;
    let public_key = public_key(folder).map_err(failed)?;
    for g in given.iter().flatten() {
        let text = g.host_key.trim_end().to_string() + "\n";
        environments::write_private(&environments::key_file(folder, &g.name), &text)
            .map_err(failed)?;
    }
    // Before the matrix: it says that the rest is a copy, so an import cut short can be sent again.
    environments::write_copy(folder, &after).map_err(failed)?;
    environments::write_private(&matrix_file, matrix).map_err(failed)?;
    for gone in before.iter().filter(|b| !known(&b.name)) {
        let _ = fs::remove_file(environments::key_file(folder, &gone.name));
    }
    let names: Vec<&str> = after.iter().map(|n| n.name.as_str()).collect();
    Ok(json!({ "environments": names, "public_key": public_key }))
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::environments::CallError;
    use crate::store::Project;

    const MATRIX: &str = include_str!("../../spillway-routing/examples/routing.toml");

    /// This machine, with its roles.
    struct Local(Value);

    impl Environments for Local {
        fn call(&self, environment: &str, command: &str, _: Value) -> Result<Value, CallError> {
            assert_eq!((environment, command), (LOCAL, "environment.info"));
            Ok(json!({ "roles": self.0 }))
        }
    }

    struct World {
        roles: Value,
        dir: tempfile::TempDir,
        store: Store,
    }

    fn given(name: &str) -> Value {
        json!({"name": name, "address": format!("agent@{name}"), "fingerprint": "SHA256:abc",
               "host_key": format!("spillway-{name} ssh-ed25519 AAAA\n")})
    }

    impl World {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Store {
                switches: crate::activation::Switches::Declared,
                root: dir.path().join("state"),
            };
            store.prepare().unwrap();
            Self {
                roles: json!(["orchestrator"]),
                dir,
                store,
            }
        }

        fn folder(&self) -> PathBuf {
            self.dir.path().join("config")
        }

        fn text(&self, file: &str) -> String {
            fs::read_to_string(self.folder().join(file)).unwrap()
        }

        fn import_as(&self, actor: Actor, args: Value) -> Result<Value, Failure> {
            let request = Request {
                command: "configuration.import".into(),
                actor,
                args: args.as_object().unwrap().clone(),
            };
            import(
                &self.store,
                &self.folder(),
                &Local(self.roles.clone()),
                &request,
            )
        }

        fn import(&self, args: Value) -> Result<Value, Failure> {
            self.import_as(Actor::Operator, args)
        }

        fn refuses(&self, args: Value, code: &str) {
            assert_eq!(self.import(args.clone()).unwrap_err().code, code, "{args}");
        }
    }

    #[test]
    fn the_copy_is_private_complete_and_keeps_its_key() {
        let world = World::new();
        let first = world
            .import(json!({"matrix": MATRIX, "environments": [given("dev-1"), given("dev-2")]}))
            .unwrap();
        assert_eq!(first["environments"], json!(["dev-1", "dev-2"]));
        let public = first["public_key"].as_str().unwrap();
        assert!(public.starts_with("ssh-ed25519 AAAA"), "{public}");
        assert!(!first.to_string().contains("PRIVATE"));
        assert_eq!(world.text("routing.toml"), MATRIX);
        assert_eq!(
            world.text("known_hosts.d/dev-1"),
            "spillway-dev-1 ssh-ed25519 AAAA\n"
        );
        for file in [
            "routing.toml",
            "environments.toml",
            "known_hosts.d/dev-1",
            KEY_FILE,
        ] {
            let mode = fs::metadata(world.folder().join(file)).unwrap();
            assert_eq!(mode.permissions().mode() & 0o777, 0o600, "{file}");
        }

        // A new matrix alone: the environments and the key stay.
        let edited = format!("# edited\n{MATRIX}");
        let second = world.import(json!({ "matrix": edited })).unwrap();
        assert_eq!(second, first);
        assert_eq!(world.text("routing.toml"), edited);

        // One less: its host key goes.
        let third = world
            .import(json!({"matrix": MATRIX, "environments": [given("dev-2")]}))
            .unwrap();
        assert_eq!(third["environments"], json!(["dev-2"]));
        assert!(!world.folder().join("known_hosts.d/dev-1").exists());
        assert!(world.folder().join("known_hosts.d/dev-2").exists());
    }

    #[test]
    fn a_machine_with_agents_gets_a_key_only_if_the_operator_accepts_it() {
        let mut world = World::new();
        world.roles = json!(["dev", "orchestrator"]);
        world.refuses(json!({ "matrix": MATRIX }), "not_permitted");
        world.refuses(
            json!({"matrix": MATRIX, "shared_agents": "yes"}),
            "invalid_request",
        );
        assert!(!world.folder().exists());
        world
            .import(json!({"matrix": MATRIX, "shared_agents": true}))
            .unwrap();
        assert!(key_file(&world.folder()).exists());
    }

    #[test]
    fn a_bad_request_changes_nothing() {
        let world = World::new();
        let with = |field: &str, value: &str| {
            let mut one = given("dev-1");
            one[field] = json!(value);
            json!({"matrix": MATRIX, "environments": [one]})
        };
        for args in [
            json!({}),
            json!({"matrix": "format = 1"}),
            json!({"matrix": MATRIX, "token": "x"}),
            json!({"matrix": MATRIX, "environments": ["agent@dev-1"]}),
            json!({"matrix": MATRIX, "environments": [given("dev-1"), given("dev-1")]}),
            with("name", "local"),
            with("name", "../x"),
            with("address", "-oProxyCommand=id@x"),
            with("fingerprint", "MD5:1"),
            with("token", "x"),
            with("host_key", ""),
            with("host_key", "* ssh-ed25519 AAAA"),
            with("host_key", "spillway-dev-2 ssh-ed25519 AAAA"),
            with(
                "host_key",
                "@cert-authority spillway-dev-1 ssh-ed25519 AAAA",
            ),
            with(
                "host_key",
                "spillway-dev-1 ssh-ed25519 AAAA\n* ssh-ed25519 AAAA",
            ),
        ] {
            world.refuses(args, "invalid_request");
        }
        let args = json!({ "matrix": MATRIX });
        for actor in [Actor::Orchestrator, Actor::Unknown] {
            let refusal = world.import_as(actor, args.clone()).unwrap_err();
            assert_eq!(refusal.code, "not_permitted");
        }
        assert!(!world.folder().exists());
    }

    #[test]
    fn what_the_operator_wrote_on_this_machine_is_kept() {
        let world = World::new();
        fs::create_dir_all(world.folder()).unwrap();
        fs::write(world.folder().join("routing.toml"), "# mine").unwrap();
        world.refuses(json!({ "matrix": MATRIX }), "invalid_state");
        assert_eq!(world.text("routing.toml"), "# mine");
        assert!(!key_file(&world.folder()).exists());

        // The same matrix, copied by hand earlier.
        fs::write(world.folder().join("routing.toml"), MATRIX).unwrap();
        world.import(json!({ "matrix": MATRIX })).unwrap();

        environments::update(&world.folder(), |_| Ok(())).unwrap();
        world.refuses(json!({ "matrix": MATRIX }), "invalid_state");
    }

    #[test]
    fn an_import_cut_short_can_be_sent_again_with_another_matrix() {
        let world = World::new();
        // A folder in its place: the matrix cannot be written.
        let matrix = world.folder().join("routing.toml");
        fs::create_dir_all(world.folder()).unwrap();
        environments::write_copy(&world.folder(), &[]).unwrap();
        fs::create_dir(&matrix).unwrap();
        world.refuses(json!({ "matrix": MATRIX }), "runtime_error");
        fs::remove_dir(&matrix).unwrap();
        // Half written by the import that failed.
        fs::write(&matrix, "# other").unwrap();
        world.import(json!({ "matrix": MATRIX })).unwrap();
        assert_eq!(world.text("routing.toml"), MATRIX);
    }

    #[test]
    fn an_environment_a_project_works_on_cannot_be_left_out() {
        let world = World::new();
        let both = json!({"matrix": MATRIX, "environments": [given("dev-1"), given("dev-2")]});
        world.import(both).unwrap();
        let project = Project {
            environments: vec!["dev-1".into(), LOCAL.into()],
            assigned_at: "2026-12-26T10:00:00Z".into(),
            max_attempts: None,
            session_timeout_seconds: None,
            exported: false,
            stopped_at: None,
        };
        let projects = [("demo".to_string(), project)].into_iter().collect();
        world.store.save_projects(&projects).unwrap();
        let without = json!({"matrix": MATRIX, "environments": [given("dev-2")]});
        world.refuses(without, "invalid_state");
        assert!(world.text("environments.toml").contains("dev-1"));
        let without = json!({"matrix": MATRIX, "environments": [given("dev-1")]});
        world.import(without).unwrap();
    }
}
