//! The operator's providers of agents, read and changed: `provider.show`, `provider.set`,
//! `provider.set-key` and `provider.remove`. What a provider is: [`crate::workspaces::provider`].
//!
//! A provider is a command this environment runs. On a remote environment its file is root's, and
//! nothing here writes it: `provider.set` only gives, with `dry_run`, the text root adds. On a local
//! environment, which has one account, the operator's file is changed; being the operator is
//! declared there, not verified, as for the trusted repositories.
//!
//! No provider is named here: which ones exist is the operator's choice.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Map, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Kind;
use spillway_common::request::{Actor, Request};
use spillway_common::secrets::has_credential_shape;
use toml_edit::{Array, DocumentMut, Item, Table};

use crate::command::{row, Answer};
use crate::egress::Domains;
use crate::local;
use crate::machine::{open_untrusted, Machine};
use crate::settings::Settings;
use crate::workspaces::contained::{list, list_path};
use crate::workspaces::provider::{self, Provider, MAX_SHOWN_CHARS};
use crate::workspaces::store::{canonical, write_atomically};

const LOCAL_KEYS: &str = ".config/spillway/keys";
const REMOTE_KEYS: &str = "etc/spillway/keys";
const MAX_WORDS: usize = 64;
const MAX_WORD_BYTES: usize = 4096;
const MAX_MODELS: usize = 100;
const MAX_LOOKED_FOR: usize = 20;
const MAX_NAME_BYTES: usize = 64;
/// What an agent session reads at most.
const MAX_KEY_BYTES: usize = 16 * 1024;
const MAX_INPUT_BYTES: u64 = 64 * 1024;
/// In the place of what looks like a secret in the file.
const REDACTED: &str = "[redacted]";

/// The arguments of `provider.set`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    provider: String,
    command: Vec<String>,
    test: Option<Vec<String>>,
    #[serde(default)]
    models: BTreeMap<String, String>,
    quota: Option<String>,
    note: Option<String>,
    container: Option<AskedContainer>,
    /// Added to `egress.toml`; the names already there stay.
    #[serde(default)]
    domains: Vec<String>,
    /// Checks everything and says what would be written.
    #[serde(default)]
    dry_run: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AskedContainer {
    program: String,
    command: Vec<String>,
    key: Option<String>,
    key_file: Option<String>,
}

fn not_configured(why: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::NotConfigured, why)
}

/// It names a table, and the file of a key.
fn is_name(text: &str) -> bool {
    text.len() <= MAX_NAME_BYTES
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn wrong(name: &str, why: &str) -> ContractError {
    ContractError::invalid(format!("`{name}` {why}")).detail("argument", name)
}

/// The value itself is never repeated: it may be a key put at the wrong place.
fn checked<'a>(name: &str, text: &'a str) -> Result<&'a str, ContractError> {
    if text.is_empty() || text.len() > MAX_WORD_BYTES || text.chars().any(char::is_control) {
        return Err(wrong(name, "holds an empty, too long or multi-line text"));
    }
    if has_credential_shape(text) || text.contains(REDACTED) {
        return Err(wrong(
            name,
            "holds what looks like a key: a key goes in its own file (provider set-key)",
        ));
    }
    Ok(text)
}

/// `~/` is the home folder of the operator; anything else is an absolute path or, for a program
/// that is not mounted, a name.
fn located(
    home: Option<&Path>,
    name: &str,
    path: &str,
    bare: bool,
) -> Result<String, ContractError> {
    let path = checked(name, path)?;
    if let Some(rest) = path.strip_prefix("~/") {
        let home = home.ok_or_else(|| wrong(name, "must be an absolute path, without `~`"))?;
        return home
            .join(rest)
            .to_str()
            .map(str::to_string)
            .ok_or_else(|| wrong(name, "is not UTF-8"));
    }
    if Path::new(path).is_absolute() || (bare && !path.contains(['/', '\\'])) {
        return Ok(path.into());
    }
    Err(wrong(name, "must be an absolute path"))
}

fn argv(home: Option<&Path>, name: &str, words: &[String]) -> Result<Array, ContractError> {
    let Some((program, rest)) = words.split_first() else {
        return Err(wrong(name, "has no program"));
    };
    if words.len() > MAX_WORDS {
        return Err(wrong(name, "has too many arguments"));
    }
    let mut argv = Array::new();
    argv.push(located(home, name, program, true)?);
    for word in rest {
        argv.push(checked(name, word)?);
    }
    Ok(argv)
}

/// The table `[providers.<name>]`, every value checked.
fn table(home: Option<&Path>, asked: &Asked) -> Result<Table, ContractError> {
    let mut table = Table::new();
    table["command"] = toml_edit::value(argv(home, "command", &asked.command)?);
    if let Some(test) = &asked.test {
        table["test"] = toml_edit::value(argv(home, "test", test)?);
    }
    for (name, text) in [("quota", &asked.quota), ("note", &asked.note)] {
        if let Some(text) = text {
            if checked(name, text)?.chars().count() > MAX_SHOWN_CHARS {
                return Err(wrong(name, "is longer than 200 characters"));
            }
            table[name] = toml_edit::value(text);
        }
    }
    if asked.models.len() > MAX_MODELS {
        return Err(wrong("models", "names too many models"));
    }
    if !asked.models.is_empty() {
        let mut models = Table::new();
        for (id, name) in &asked.models {
            if !provider::is_model(id) || !provider::is_model(name) {
                return Err(wrong("models", "holds what is not the name of a model"));
            }
            models[id] = toml_edit::value(checked("models", name)?);
        }
        table["models"] = Item::Table(models);
    }
    if let Some(asked) = &asked.container {
        let mut container = Table::new();
        let program = located(home, "container.program", &asked.program, false)?;
        container["program"] = toml_edit::value(program);
        // Its program is in the container: nothing of this account is put in its place.
        container["command"] = toml_edit::value(argv(None, "container.command", &asked.command)?);
        if let Some(key) = &asked.key {
            container["key"] = toml_edit::value(checked("container.key", key)?);
        }
        if let Some(file) = &asked.key_file {
            let file = located(home, "container.key_file", file, false)?;
            container["key_file"] = toml_edit::value(file);
        }
        table["container"] = Item::Table(container);
    }
    Ok(table)
}

fn put(document: &mut DocumentMut, name: &str, table: Table) -> Result<(), &'static str> {
    let providers = document.entry("providers").or_insert_with(|| {
        let mut providers = Table::new();
        providers.set_implicit(true);
        Item::Table(providers)
    });
    let providers = providers
        .as_table_mut()
        .ok_or("its providers are not written as [providers.<name>]")?;
    providers.insert(name, Item::Table(table));
    Ok(())
}

fn document(text: &str) -> Result<DocumentMut, &'static str> {
    text.parse().map_err(|_| "not TOML")
}

/// The list with the names of `more` it does not have yet, and these names.
fn with_domains(text: &str, more: &[String]) -> Result<(String, Vec<String>), String> {
    let mut document = document(text)?;
    let domains = document
        .entry("domains")
        .or_insert(toml_edit::value(Array::new()))
        .as_array_mut()
        .ok_or("its `domains` is not a list")?;
    let mut added: Vec<String> = Vec::new();
    for name in more {
        let there = |one: &str| one.eq_ignore_ascii_case(name);
        if !domains.iter().filter_map(|d| d.as_str()).any(there) {
            domains.push(name);
            added.push(name.clone());
        }
    }
    let text = document.to_string();
    Domains::parse(&text)?;
    Ok((text, added))
}

/// Where everything is on this environment.
struct Places {
    kind: Kind,
    file: PathBuf,
    egress: PathBuf,
    keys: PathBuf,
}

impl Places {
    fn of(machine: &Machine, settings: &Settings) -> Result<Self, ContractError> {
        let kind = settings.kind;
        let keys = match kind {
            Kind::Remote => Some(machine.path(REMOTE_KEYS)),
            Kind::Local => machine.in_home(LOCAL_KEYS),
        };
        match (
            provider::path(machine, kind),
            list_path(machine, kind),
            keys,
        ) {
            (Some(file), Some(egress), Some(keys)) => Ok(Self {
                kind,
                file,
                egress,
                keys,
            }),
            _ => Err(not_configured(
                "the home folder of the account is not known",
            )),
        }
    }

    fn cannot(&self, why: &str) -> ContractError {
        not_configured(format!("cannot use {}: {why}", self.file.display()))
    }
}

/// Only the operator, and only where the file is theirs.
fn may_change(places: &Places, actor: &Actor) -> Result<(), ContractError> {
    let refused = |why: String| Err(ContractError::new(ErrorCode::NotPermitted, why));
    if places.kind == Kind::Remote {
        return refused(format!(
            "{} belongs to root on a remote environment: root changes it",
            places.file.display()
        ));
    }
    if *actor != Actor::Operator {
        return refused("only the operator changes the providers: `--actor operator`".into());
    }
    Ok(())
}

/// The `provider.*` commands, `provider.check` excepted.
pub fn run(
    machine: &Machine,
    settings: &Settings,
    request: &Request,
) -> Result<Answer, ContractError> {
    let places = Places::of(machine, settings)?;
    match request.command.as_str() {
        "provider.show" => {
            request.allow_args(&["look_for"])?;
            show(machine, &places, request.args.get("look_for"))
        }
        "provider.set" => set(machine, &places, request),
        "provider.set-key" => {
            request.allow_args(&["provider", "key"])?;
            may_change(&places, &request.actor)?;
            set_key(&places, name_of(request)?, request.args.get("key"))
        }
        _ => {
            request.allow_args(&["provider"])?;
            may_change(&places, &request.actor)?;
            remove(machine, &places, name_of(request)?)
        }
    }
}

fn name_of(request: &Request) -> Result<&str, ContractError> {
    let name = request.args.get("provider").and_then(Value::as_str);
    name.filter(|n| is_name(n)).ok_or_else(bad_name)
}

fn bad_name() -> ContractError {
    wrong(
        "provider",
        "must be a name of 1 to 64 letters, digits, `.`, `_` or `-`",
    )
}

fn set(machine: &Machine, places: &Places, request: &Request) -> Result<Answer, ContractError> {
    // The parser's message may quote a key: only the fact is reported.
    let asked: Asked = serde_json::from_value(Value::Object(request.args.clone()))
        .map_err(|_| ContractError::invalid("provider.set: not the description of a provider"))?;
    if !is_name(&asked.provider) {
        return Err(bad_name());
    }
    if !asked.dry_run {
        may_change(places, &request.actor)?;
    }
    let home = match places.kind {
        Kind::Local => machine.home.as_deref(),
        // Root's file: `~` would be the folder of the agents' account.
        Kind::Remote => None,
    };
    let table = table(home, &asked)?;

    // Two changes at once would lose one of them.
    let store = match asked.dry_run {
        true => None,
        false => Some(local::store(machine)?),
    };
    let _environment = store.as_ref().map(|s| s.lock_environment()).transpose()?;

    let mut alone = DocumentMut::new();
    let mut whole = document(&provider::read(&places.file)?).map_err(|why| places.cannot(why))?;
    put(&mut alone, &asked.provider, table.clone()).map_err(|why| places.cannot(why))?;
    put(&mut whole, &asked.provider, table).map_err(|why| places.cannot(why))?;
    // The section first: what is wrong in it is not a problem of the file.
    let (section, whole) = (alone.to_string(), whole.to_string());
    provider::parse(&section).map_err(ContractError::invalid)?;
    provider::parse(&whole).map_err(|why| places.cannot(why))?;
    let (egress, added) = with_domains(&list(machine, places.kind)?, &asked.domains)
        .map_err(|why| wrong("domains", &why))?;

    if !asked.dry_run {
        // The domains first: a provider that is written can be reached.
        if !added.is_empty() {
            write(&places.egress, &egress)?;
        }
        write(&places.file, &whole)?;
    }
    let egress = (!added.is_empty()).then_some(egress);
    let mut text = row(
        if asked.dry_run {
            "NOT WRITTEN"
        } else {
            "WRITTEN"
        },
        &places.file.display().to_string(),
    ) + &section;
    if let Some(egress) = &egress {
        text += &row("DOMAINS", &places.egress.display().to_string());
        text += egress;
    }
    Ok(Answer::Other {
        json: json!({
            "provider": asked.provider,
            "written": !asked.dry_run,
            "file": places.file,
            "section": section,
            "egress_file": places.egress,
            "domains_added": added,
            // The whole list: it is one line of the file.
            "egress": egress,
        }),
        text,
    })
}

/// A link to a file elsewhere is followed, not replaced.
fn write(file: &Path, text: &str) -> Result<(), ContractError> {
    let file = canonical(file);
    write_atomically(&file, text.as_bytes(), 0o600).map_err(|e| {
        ContractError::new(
            ErrorCode::Internal,
            format!("cannot write {}: {e}", file.display()),
        )
    })
}

fn set_key(places: &Places, name: &str, key: Option<&Value>) -> Result<Answer, ContractError> {
    let key = key
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|k| !k.is_empty() && k.len() <= MAX_KEY_BYTES && !k.chars().any(char::is_control))
        .ok_or_else(|| wrong("key", "must be one line, not empty"))?;
    let file = places.keys.join(name);
    write(&file, key)?;
    Ok(Answer::Other {
        json: json!({ "key_file": file }),
        text: row("KEY FILE", &file.display().to_string()),
    })
}

fn remove(machine: &Machine, places: &Places, name: &str) -> Result<Answer, ContractError> {
    let store = local::store(machine)?;
    let _environment = store.lock_environment()?;
    let mut whole = document(&provider::read(&places.file)?).map_err(|why| places.cannot(why))?;
    let providers = whole.get_mut("providers").and_then(Item::as_table_like_mut);
    if providers.and_then(|p| p.remove(name)).is_none() {
        return Err(wrong("provider", "is not one of this environment"));
    }
    write(&places.file, &whole.to_string())?;
    // Only the key `provider.set-key` wrote: another file is the operator's.
    let key = places.keys.join(name);
    let key_removed = match fs::remove_file(&key) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => {
            return Err(ContractError::new(
                ErrorCode::Internal,
                format!(
                    "the provider is removed, not its key {}: {e}",
                    key.display()
                ),
            ))
        }
    };
    Ok(Answer::Other {
        json: json!({ "provider": name, "key_removed": key_removed }),
        text: row("REMOVED", name),
    })
}

fn readable(file: &Path) -> bool {
    // Opening a pipe would block.
    file.is_file() && File::open(file).is_ok()
}

/// The programs of `names` that are on this environment, whether a provider uses them or not. They
/// are looked for, never run: only what the operator's file names is.
fn found(machine: &Machine, names: Option<&Value>) -> Result<Vec<Value>, ContractError> {
    let names: Vec<String> = match names {
        None | Some(Value::Null) => Vec::new(),
        Some(names) => serde_json::from_value(names.clone())
            .ok()
            .filter(|n: &Vec<String>| n.len() <= MAX_LOOKED_FOR)
            .ok_or_else(|| wrong("look_for", "must be a short list of programs"))?,
    };
    let mut found = Vec::new();
    for name in names {
        let path = located(machine.home.as_deref(), "look_for", &name, true)?;
        if let Some(path) = provider::program(machine, &path) {
            found.push(json!({ "name": name, "path": path }));
        }
    }
    Ok(found)
}

fn show(
    machine: &Machine,
    places: &Places,
    look_for: Option<&Value>,
) -> Result<Answer, ContractError> {
    let found = found(machine, look_for)?;
    let all = provider::load(machine, places.kind)?;
    // What cannot be read is said by the commands that need it: the providers are shown anyway.
    let (domains, egress_problem) = match list(machine, places.kind) {
        Ok(text) => (domains_of(&text), None),
        Err(e) => (Vec::new(), Some(e.message)),
    };
    let account = machine
        .home
        .as_deref()
        .and_then(|home| machine.account_name(home));
    let shown: Vec<Value> = all.iter().map(|(name, one)| described(name, one)).collect();
    let mut text = row("FILE", &places.file.display().to_string());
    for (name, one) in &all {
        let words = redacted(&one.command);
        text += &row(name, &words.join(" "));
    }
    Ok(Answer::Other {
        json: json!({
            "file": places.file,
            "editable": places.kind == Kind::Local,
            "account": account,
            "egress_file": places.egress,
            "egress_problem": egress_problem,
            "domains": domains,
            "keys_folder": places.keys,
            "providers": shown,
            "found": found,
        }),
        text,
    })
}

fn domains_of(text: &str) -> Vec<String> {
    let document = document(text).unwrap_or_default();
    let list = document.get("domains").and_then(Item::as_array);
    list.into_iter()
        .flatten()
        .filter_map(|d| d.as_str().map(str::to_string))
        .collect()
}

/// A key written in a command by hand does not leave the environment.
fn redacted(words: &[String]) -> Vec<&str> {
    words
        .iter()
        .map(|w| match has_credential_shape(w) {
            true => REDACTED,
            false => w,
        })
        .collect()
}

fn described(name: &str, one: &Provider) -> Value {
    let text = |text: &Option<String>| {
        text.as_ref()
            .map(|t| redacted(std::slice::from_ref(t))[0].to_string())
    };
    json!({
        "provider": name,
        "command": redacted(&one.command),
        "test": one.test.as_ref().map(|t| redacted(t)),
        "models": one.models,
        "quota": text(&one.quota),
        "note": text(&one.note),
        "container": one.container.as_ref().map(|c| json!({
            "program": c.program,
            "program_found": c.program.exists(),
            "command": redacted(&c.command),
            "key": c.key,
            "key_file": c.key_file,
            // `null`: it needs none.
            "key_readable": c.key_file.as_deref().map(readable),
        })),
    })
}

/// The arguments of these commands on the command line. The description of a provider and its key
/// are read from a file or from stdin: a command line is seen by the other accounts.
pub fn from_cli(verb: &str, rest: &[&str]) -> Result<Map<String, Value>, String> {
    let mut args =
        match (verb, rest) {
            ("show", []) => return Ok(Map::new()),
            ("set", [_, "--from", from] | [_, "--from", from, "--dry-run"]) => {
                let mut read = Vec::new();
                match *from {
                    "-" => io::stdin()
                        .lock()
                        .take(MAX_INPUT_BYTES)
                        .read_to_end(&mut read),
                    path => open_untrusted(Path::new(path))
                        .and_then(|f| f.take(MAX_INPUT_BYTES).read_to_end(&mut read)),
                }
                .map_err(|e| format!("cannot read the provider: {e}"))?;
                let Ok(Value::Object(mut args)) = serde_json::from_slice(&read) else {
                    return Err("the description of a provider is one JSON object".into());
                };
                args.insert("dry_run".into(), rest.contains(&"--dry-run").into());
                args
            }
            ("set-key", [_]) => {
                if io::stdin().is_terminal() {
                    return Err("set-key reads the key on stdin, not from a terminal".into());
                }
                let mut key = String::new();
                io::stdin()
                    .lock()
                    .take(MAX_INPUT_BYTES)
                    .read_to_string(&mut key)
                    .map_err(|e| format!("cannot read the key: {e}"))?;
                Map::from_iter([("key".to_string(), key.into())])
            }
            ("remove", [_]) => Map::new(),
            _ => return Err(
                "expected provider show | set <name> --from <file|-> [--dry-run] | set-key <name> \
                 | remove <name>"
                    .into(),
            ),
        };
    args.insert("provider".into(), rest[0].into());
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(more: Value) -> Asked {
        let mut all = json!({"provider": "example", "command": ["agent", "{model}"]});
        let all_of = all.as_object_mut().unwrap();
        all_of.extend(more.as_object().unwrap().clone());
        serde_json::from_value(all).unwrap()
    }

    fn written(more: Value) -> Result<String, ContractError> {
        let mut document = DocumentMut::new();
        let table = table(Some(Path::new("/home/jane")), &asked(more))?;
        put(&mut document, "example", table).unwrap();
        Ok(document.to_string())
    }

    #[test]
    fn a_provider_becomes_the_section_an_agent_session_reads() {
        let text = written(json!({
            "command": ["~/bin/agent", "--say", "a \"b\" ~/c"],
            "test": ["agent", "--version"],
            "models": {"acme/one@1": "one-1"},
            "quota": "40 a minute",
            "container": {"program": "~/bin/agent", "command": ["/agent", "{model}"],
                          "key": "EXAMPLE_KEY", "key_file": "~/.config/spillway/keys/example"},
        }))
        .unwrap();
        let read = provider::parse(&text).unwrap();
        let one = &read["example"];
        assert_eq!(
            one.command,
            ["/home/jane/bin/agent", "--say", "a \"b\" ~/c"]
        );
        assert_eq!(one.model("acme/one@1"), "one-1");
        assert_eq!(one.model("acme/two@1"), "acme/two@1");
        let container = one.container.as_ref().unwrap();
        assert_eq!(container.program, Path::new("/home/jane/bin/agent"));
        assert_eq!(container.command[0], "/agent");
    }

    #[test]
    fn what_could_hide_a_key_or_run_something_else_is_refused() {
        let key = format!("sk-{}", "a".repeat(40));
        for bad in [
            json!({"command": []}),
            json!({"command": [""]}),
            json!({"command": ["bin/agent"]}),
            json!({"command": ["agent", "a\nb"]}),
            json!({"command": ["agent", key]}),
            json!({"command": ["agent", "[redacted]"]}),
            json!({"test": ["../agent"]}),
            json!({"note": key}),
            json!({"quota": "a".repeat(201)}),
            json!({"models": {"acme/one@1": "--help"}}),
            json!({"container": {"program": "agent", "command": ["/agent"]}}),
            json!({"container": {"program": "/opt/a", "command": ["~/agent"]}}),
        ] {
            let error = written(bad.clone()).expect_err(&bad.to_string());
            assert!(!error.message.contains(&key), "{error}");
        }
    }

    #[test]
    fn the_other_lines_of_the_file_stay() {
        let before = "# mine\n[providers.other] # keep\ncommand = [ 'x' ]\n";
        let mut document = document(before).unwrap();
        let new = table(None, &asked(json!({}))).unwrap();
        put(&mut document, "example", new).unwrap();
        let after = document.to_string();
        assert!(after.starts_with(before), "{after}");
        assert_eq!(provider::parse(&after).unwrap().len(), 2);
    }

    #[test]
    fn domains_are_added_once() {
        let more = ["API.example.com".to_string(), "b.example.com".into()];
        let (text, added) =
            with_domains("domains = [\"api.example.com\"] # mine\n", &more).unwrap();
        assert_eq!(added, ["b.example.com"]);
        assert_eq!(
            text,
            "domains = [\"api.example.com\", \"b.example.com\"] # mine\n"
        );
        assert_eq!(with_domains("", &more).unwrap().1, more);
        assert!(with_domains("", &["10.0.0.1".to_string()]).is_err());
    }

    #[test]
    fn a_name_cannot_leave_the_folder_of_the_keys() {
        for good in ["anthropic", "a.b-c_1"] {
            assert!(is_name(good), "{good}");
        }
        for bad in ["", ".", "..", "../a", "a/b", "-a", "a b", &"a".repeat(65)] {
            assert!(!is_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_key_in_a_command_is_not_shown() {
        let words = ["agent".to_string(), format!("--key=sk-{}", "a".repeat(40))];
        assert_eq!(redacted(&words), ["agent", REDACTED]);
    }
}
