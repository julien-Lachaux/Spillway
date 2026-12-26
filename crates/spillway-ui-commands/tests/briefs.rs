//! Describing a project with a brief through the commands of the interface: before its
//! repository exists, then by a pull request. GitHub, `git`, `spillway-project` and
//! `spillway-env` are fakes; a file `remote` stands for what the default branch holds.
#![cfg(target_os = "linux")]

#[path = "support/home.rs"]
mod home;

use home::{refused, Home};
use serde_json::{json, Value};

const SECRET: &str = concat!("ghp", "_0123456789abcdefghijABCDEFGHIJ012345");
const REPOSITORY: &str = "octo/demo";
const IDEA: &str = "An app to take notes.";
const ANSWER: &str = r#"Here:
```json
{"schema_version": 1}
```"#;

fn answer() -> String {
    json!({
        "schema_version": 1,
        "project": {"name": "model-name", "surfaces": ["ui"]},
        "languages": ["TypeScript"],
        "workspace": {"up": "to-be-decided"},
        "tests": {"unit": {"tool": "Vitest", "command": ["touch", "marker"]}},
        "open_questions": [{"question": "Offline?\u{1b}[31m"}],
    })
    .to_string()
}

fn api(home: &Home, call: &str, status: u16, body: Value) {
    let name = call.replace([' ', '/'], "_");
    home.write(&format!("github/{name}"), &body.to_string());
    home.write(&format!("github/{name}.status"), &status.to_string());
}

fn fakes(home: &Home) {
    home.program(
        "curl",
        "case \"$*\" in *' --url '*) for url; do :; done\n\
         cat \"$HOME/release/${url##*/}\" 2>/dev/null && exit\n\
         echo 'curl: (22) The requested URL returned error: 404' >&2; exit 22 ;; esac\n\
         config=$(cat)\n\
         url=$(printf '%s\\n' \"$config\" | sed -n 's/^url = \"https:\\/\\/\\(.*\\)\"$/\\1/p')\n\
         method=GET\n\
         case \"$config\" in *data-binary*) method=POST ;; esac\n\
         name=$(printf '%s %s' \"$method\" \"${url%%\\?*}\" | tr ' /' '__')\n\
         printf '%s\\n' \"$name\" >> \"$HOME/calls\"\n\
         printf '%s\\n' \"$config\" >> \"$HOME/asked\"\n\
         case \"$name\" in\n\
         *_contents_.spillway_project.toml) if [ -f \"$HOME/remote/project.toml\" ]; then\n\
         printf '{\"type\":\"file\",\"encoding\":\"base64\",\"content\":\"%s\"}\\n200' \
         \"$(base64 -w0 \"$HOME/remote/project.toml\")\"; exit; fi ;;\n\
         esac\n\
         if [ -f \"$HOME/github/$name\" ]; then\n\
         cat \"$HOME/github/$name\"; printf '\\n'; cat \"$HOME/github/$name.status\"\n\
         else printf '{\"message\":\"Not Found\"}\\n404'; fi",
    );
    home.program(
        "secret-tool",
        "[ \"$1\" != lookup ] || cat \"$HOME/keychain\"",
    );
    // A clone holds what `remote` does; a commit is copied to `committed`.
    home.program(
        "git",
        "printf '%s\\n' \"$*\" >> \"$HOME/git.args\"\n\
         case \"$*\" in\n\
         *\" clone \"*) for last; do :; done; mkdir -p \"$last/.spillway\"\n\
         cp \"$HOME\"/remote/* \"$last/.spillway/\" 2>/dev/null ;;\n\
         *\" commit \"*) rm -rf \"$HOME/committed\"; cp -r .spillway \"$HOME/committed\" ;;\n\
         esac; exit 0",
    );
    home.program("ssh", "exit 0");
    home.program(
        "spillway-project",
        concat!(
            "[ \"$1\" != --version ] || echo 'spillway-project ",
            env!("CARGO_PKG_VERSION"),
            "'"
        ),
    );
    home.write(
        "release/checksums.txt",
        &format!("{}  another-program\n", "a".repeat(64)),
    );
    home.program(
        "spillway-env",
        "if [ \"$1\" = version ]; then\n\
         echo '{\"name\":\"spillway-env\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}'\n\
         exit; fi\n\
         request=$(cat)\n\
         case \"$request\" in *workspace.list*) data='{\"workspaces\":[]}' ;;\n\
         *) data=$(cat \"$HOME/info\") ;; esac\n\
         printf '{\"ok\":true,\"contract\":1,\"data\":%s}\\n' \"$data\"",
    );
    home.write(
        "info",
        &json!({"name": "local", "kind": "local", "roles": ["dev"], "runner": null, "os": null,
               "engine": "podman", "version": "9.9.9", "domain": "localhost",
               "url_scheme": "http",
               "limits": {"max_workspaces": 4, "ceiling": null, "max_runs": 1,
                          "runs_ceiling": 4, "editable": true},
               "usage": {"workspaces": 0}, "auto_update": null, "update": null,
               "operator_set": true, "warnings": []})
        .to_string(),
    );
    home.write("keychain", "app1:Iv1.abc:9999999999:ghu_a:ghr_b");
    api(
        home,
        "GET api.github.com/user",
        200,
        json!({"login": "octo"}),
    );
    api(
        home,
        "GET api.github.com/user/installations",
        200,
        json!({"installations": [{"id": 7, "account": {"login": "octo", "type": "User"}}]}),
    );
}

fn content(step: u8, idea: &str, answer: &str, decisions: Value) -> Value {
    json!({"repository": REPOSITORY, "content": {
        "step": step, "copied": true, "idea": idea, "answer": answer, "decisions": decisions}})
}

/// One test, since each home sets the variables of the process.
#[test]
fn briefs() {
    a_project_is_described_before_it_exists_then_completed_by_a_pull_request();
    a_secret_is_written_nowhere();
    a_failure_after_the_creation_leaves_a_deployment();
}

fn a_project_is_described_before_it_exists_then_completed_by_a_pull_request() {
    let home = Home::new();
    fakes(&home);
    let app = home.app();
    let run = |command: &str, args: Value| app.dispatch(command, args).unwrap();
    let of = || json!({"repository": REPOSITORY});
    let drafts = || home.read("state/spillway/client/briefs.json");
    let creation = "POST_api.github.com_user_repos";

    // Nothing is known, and nothing is asked to GitHub while a creation is described.
    assert_eq!(run("briefs", json!({})), json!([]));
    let none = content(1, IDEA, "", json!({}));
    assert_eq!(refused(&app, "brief_save", none).0, "invalid_request");
    let start = json!({"repository": REPOSITORY, "environment": "local", "public": true});
    let reading = run("brief_start", start.clone());
    assert_eq!(
        (&reading["step"], &reading["whole"]),
        (&json!(1), &json!(true))
    );
    for (command, args) in [
        (
            "brief_start",
            json!({"repository": "demo", "environment": "local", "public": true}),
        ),
        ("brief_open", json!({"repository": "../demo"})),
        (
            "brief_save",
            json!({"repository": REPOSITORY, "content": {"step": 1}}),
        ),
        ("project_definition", json!({"repository": "demo"})),
    ] {
        assert_eq!(
            refused(&app, command, args).0,
            "invalid_request",
            "{command}"
        );
    }

    // A secret is told by its line, and written nowhere.
    let secret = format!("{IDEA}\nmy key is {SECRET}");
    let reading = run("brief_save", content(2, &secret, "", json!({})));
    assert_eq!(reading["suspicious"], json!([2]));
    assert_eq!(
        (&reading["kept"], &reading["step"]),
        (&json!(false), &json!(1))
    );
    assert!(!drafts().contains(SECRET));
    let large = content(1, &"a".repeat(70_000), "", json!({}));
    assert_eq!(refused(&app, "brief_save", large).0, "brief_too_large");

    let reading = run("brief_save", content(3, IDEA, ANSWER, json!({})));
    assert!(reading["prompt"].as_str().unwrap().contains(IDEA));
    assert_eq!(reading["problems"][0]["code"], "definition_parse_error");
    assert!(reading["correction"].is_string());
    let new = json!({"environment": "local", "name": "demo", "owner": "octo", "public": true,
        "brief": true});
    assert_eq!(
        refused(&app, "project_create", new.clone()).0,
        "definition_refused"
    );

    // Left aside, then found again.
    assert_eq!(
        run("briefs", json!({})),
        json!([{"repository": REPOSITORY, "environment": "local", "public": true, "step": 3}])
    );
    assert_eq!(run("brief_open", of())["answer"], ANSWER);

    let decide = |value: &str| {
        json!({"/workspace/up": {"value": value, "later": false},
               "?Offline?\u{1b}[31m": {"value": "Yes.", "later": true}})
    };
    let reading = run("brief_save", content(4, IDEA, &answer(), decide("a && b")));
    assert_eq!(reading["refused"][0]["why"], "shell_syntax");
    assert!(!reading["points"][1]["question"]
        .as_str()
        .unwrap()
        .contains('\u{1b}'));
    assert_eq!(
        refused(&app, "project_create", new.clone()).0,
        "brief_unfinished"
    );
    let reading = run(
        "brief_save",
        content(5, IDEA, &answer(), decide("pnpm dev")),
    );
    assert_eq!((&reading["left"], &reading["step"]), (&json!(1), &json!(5)));
    assert_eq!(reading["commands"].as_array().unwrap().len(), 2);
    assert!(!home.read("calls").contains("contents"));
    assert_eq!(refused(&app, "brief_propose", of()).0, "invalid_request");

    // GitHub refuses the creation: the brief is still there.
    api(
        &home,
        "POST api.github.com/user/repos",
        422,
        json!({"message": "name exists"}),
    );
    assert!(home.read("calls").matches(creation).count() == 0);
    assert_eq!(refused(&app, "project_create", new.clone()).0, "failed");
    assert_eq!(run("briefs", json!({})).as_array().unwrap().len(), 1);

    api(&home, "POST api.github.com/user/repos", 201, json!({}));
    assert_eq!(run("project_create", new)["next"], "adopt");
    assert_eq!(run("briefs", json!({})), json!([]));
    api(
        &home,
        "GET api.github.com/repos/octo/demo",
        200,
        json!({"permissions": {"admin": true}, "default_branch": "trunk"}),
    );
    let step = json!({"environment": "local", "repository": REPOSITORY});
    assert_eq!(run("project_step", step)["next"], "key");
    let committed = home.read("committed/project.toml");
    assert!(committed.contains("name = \"demo\""), "{committed}");
    assert!(committed.contains("remote = \"github/octo/demo\""));
    assert!(committed.contains("up = [\"pnpm\", \"dev\"]"));
    assert_eq!(
        home.read("committed/starting-prompt.md"),
        format!("{IDEA}\n")
    );
    assert_eq!(drafts(), "{}");

    // The project page: one point is left.
    home.write("remote/project.toml", &committed);
    home.write("remote/starting-prompt.md", IDEA);
    api(
        &home,
        "GET api.github.com/repos/octo/demo/pulls",
        200,
        json!([]),
    );
    assert_eq!(
        run("project_definition", of()),
        json!({"defined": true, "left": 1, "pending": null})
    );
    let reading = run("brief_open", of());
    assert_eq!(
        (&reading["step"], &reading["whole"]),
        (&json!(4), &json!(false))
    );
    let key = reading["points"][0]["key"].as_str().unwrap().to_string();
    assert_eq!(refused(&app, "brief_propose", of()).0, "nothing_decided");
    let decisions = json!({key.clone(): {"value": "Yes, always.", "later": false}});
    assert_eq!(run("brief_save", content(5, "", "", decisions))["left"], 0);

    // Changed on GitHub meanwhile: nothing is pushed over it.
    home.write("remote/project.toml", &format!("{committed}# reviewed\n"));
    assert_eq!(refused(&app, "brief_propose", of()).0, "definition_changed");
    let reading = run("brief_open", of());
    assert_eq!(reading["left"], 0, "the decisions are still there");
    api(
        &home,
        "POST api.github.com/repos/octo/demo/pulls",
        201,
        json!({"number": 9, "title": "t"}),
    );
    let git = home.read("git.args").len();
    let pending = run("brief_propose", of());
    assert_eq!(pending["url"], "https://github.com/octo/demo/pull/9");
    let git = home.read("git.args")[git..].to_string();
    assert!(
        git.contains("switch --quiet --create spillway/definition-"),
        "{git}"
    );
    assert!(!git.contains("force"));
    let committed = home.read("committed/project.toml");
    assert!(!committed.contains("open_questions") && committed.contains("# reviewed"));
    let prompt = home.read("committed/starting-prompt.md");
    assert!(
        prompt.starts_with(IDEA) && prompt.contains("Yes, always."),
        "{prompt}"
    );
    assert_eq!(drafts(), "{}");

    // While it waits, another one is not opened.
    api(
        &home,
        "GET api.github.com/repos/octo/demo/pulls",
        200,
        json!([{"number": 9, "title": "t", "head": {"ref": "spillway/definition-1",
            "repo": {"full_name": REPOSITORY}}}]),
    );
    assert_eq!(run("project_definition", of())["pending"]["number"], 9);
    run("brief_open", of());
    let decisions = json!({key: {"value": "No.", "later": false}});
    run("brief_save", content(5, "", "", decisions));
    assert_eq!(refused(&app, "brief_propose", of()).0, "change_pending");
    assert_eq!(run("brief_drop", of()), json!({"dropped": true}));
    assert_eq!(run("brief_drop", of()), json!({"dropped": false}));

    // Without a definition, all of it goes through the pull request.
    for file in ["project.toml", "starting-prompt.md"] {
        std::fs::remove_file(home.path(&format!("remote/{file}"))).unwrap();
    }
    api(
        &home,
        "GET api.github.com/repos/octo/demo/pulls",
        200,
        json!([]),
    );
    assert_eq!(run("project_definition", of())["defined"], false);
    assert_eq!(run("brief_open", of())["whole"], true);
    run("brief_save", content(5, IDEA, &answer(), json!({})));
    run("brief_propose", of());
    assert!(home
        .read("committed/project.toml")
        .contains("to-be-decided"));

    // A creation without its brief keeps the idea for later.
    run("brief_start", start);
    run("brief_save", content(1, IDEA, "", json!({})));
    let skipped = json!({"environment": "local", "name": "demo", "owner": "octo", "public": true});
    run("project_create", skipped);
    assert_eq!(run("briefs", json!({})), json!([]));
    assert_eq!(run("brief_open", of())["idea"], IDEA);

    // No command of the model ran, and no secret was sent or written.
    assert!(!home.path("marker").exists());
    let all = drafts() + &home.read("asked") + &home.read("state/errors.log");
    assert!(!all.contains(SECRET));
}

/// Whatever way it is typed, a secret is not in the file of the briefs.
fn a_secret_is_written_nowhere() {
    let home = Home::new();
    fakes(&home);
    let app = home.app();
    let start = json!({"repository": REPOSITORY, "environment": "local", "public": true});
    app.dispatch("brief_start", start).unwrap();
    let decided = |key: &str, later: bool| json!({key: {"value": SECRET, "later": later}});
    let remote = format!("model-name\",\"remote\":\"github/{SECRET}/demo");
    for (case, answer, decisions) in [
        ("set aside", answer(), decided("/workspace/up", true)),
        ("without a point", answer(), decided("?Gone?", false)),
        ("name", answer().replace("model-name", SECRET), json!({})),
        (
            "address",
            answer().replace("model-name", &remote),
            json!({}),
        ),
    ] {
        let content = content(5, IDEA, &answer, decisions);
        let reading = app.dispatch("brief_save", content).unwrap();
        assert_eq!(reading["kept"], false, "{case}");
        let written = home.read("state/spillway/client/briefs.json");
        assert!(!written.contains(SECRET), "{case}");
    }
}

/// The repository is created but its brief cannot be written: the deployment is there to go on.
fn a_failure_after_the_creation_leaves_a_deployment() {
    let home = Home::new();
    fakes(&home);
    let app = home.app();
    let start = json!({"repository": REPOSITORY, "environment": "local", "public": true});
    app.dispatch("brief_start", start).unwrap();
    app.dispatch("brief_save", content(5, IDEA, &answer(), json!({})))
        .unwrap();
    api(&home, "POST api.github.com/user/repos", 201, json!({}));
    let lock = home.path("state/spillway/client/briefs.lock");
    std::fs::remove_file(&lock).unwrap();
    std::fs::create_dir(&lock).unwrap();
    let new = json!({"environment": "local", "name": "demo", "owner": "octo", "public": true,
        "brief": true});
    assert_eq!(refused(&app, "project_create", new.clone()).0, "failed");
    let deployments = home.read("state/spillway/client/deployments.json");
    assert!(deployments.contains(REPOSITORY), "{deployments}");

    // Asked again: nothing is created twice, and the brief is ready.
    std::fs::remove_dir(&lock).unwrap();
    assert_eq!(
        app.dispatch("project_create", new).unwrap()["next"],
        "adopt"
    );
    let creation = "POST_api.github.com_user_repos";
    assert_eq!(home.read("calls").matches(creation).count(), 1);
    assert_eq!(app.dispatch("briefs", json!({})).unwrap(), json!([]));
}
