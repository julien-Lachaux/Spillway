//! End-to-end tests of `spillway github` and `spillway project` against a fake GitHub: `curl`,
//! `secret-tool`, `git`, `spillway-project` and `spillway-env` are all fakes. No network.
#![cfg(target_os = "linux")]

#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

use executable::write_executable;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_spillway");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const TOKEN: &str = "ghu_SECRETSECRET123";
const REFRESH: &str = "ghr_SECRETREFRESH123";
const DEPLOY: [&str; 5] = ["project", "deploy", "acme/demo", "--env", "local"];

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        let home = Self(tempfile::tempdir().unwrap());
        // Each call is answered by the file of its method and path; the status by `.status`.
        home.program(
            "curl",
            "printf '%s\\n' \"$*\" >> \"$HOME/curl.args\"\n\
             case \"$*\" in *' --url '*) for url; do :; done\n\
             file=\"$HOME/release/${url##*/download/}\"\n\
             printf '%s\\n' \"$url\" >> \"$HOME/downloads\"\n\
             if [ -f \"$file\" ]; then cat \"$file\"; exit; fi\n\
             echo 'curl: (22) The requested URL returned error: 404' >&2; exit 22 ;; esac\n\
             config=$(cat)\n\
             printf '%s\\n' \"$config\" >> \"$HOME/curl.config\"\n\
             url=$(printf '%s\\n' \"$config\" | sed -n 's/^url = \"https:\\/\\/\\(.*\\)\"$/\\1/p')\n\
             method=GET\n\
             case \"$config\" in *data-binary*) method=POST ;; esac\n\
             name=$(printf '%s %s' \"$method\" \"${url%%\\?*}\" | tr ' /' '__')\n\
             case \"$name\" in POST*_repos) cp \"$HOME\"/created/* \"$HOME/github/\" 2>/dev/null ;; esac\n\
             if [ -f \"$HOME/github/$name\" ]; then\n\
             cat \"$HOME/github/$name\"; printf '\\n'\n\
             cat \"$HOME/github/$name.status\" 2>/dev/null || printf 200\n\
             else printf '{\"message\":\"Not Found\"}\\n404'; fi",
        );
        home.program(
            "secret-tool",
            "printf '%s\\n' \"$*\" >> \"$HOME/keychain.args\"\n\
             for account; do :; done\n\
             f=\"$HOME/keychain\"; [ \"$account\" = github ] || f=\"$f.$account\"\n\
             case \"$1\" in\n\
             store) cat > \"$f\" ;;\n\
             lookup) cat \"$f\" 2>/dev/null ;;\n\
             clear) rm -f \"$f\" ;;\n\
             esac",
        );
        home.program(
            "git",
            "printf '%s\\n' \"$*\" >> \"$HOME/git.args\"\n\
             case \"$*\" in\n\
             *\" clone \"*) for last; do :; done; mkdir -p \"$last\" ;;\n\
             *\" ls-remote \"*) cat \"$HOME/git.refused\" >&2 2>/dev/null && exit 128; exit 0 ;;\n\
             *\" push \"*) if [ -f \"$HOME/protected\" ]; then\n\
             echo 'remote: error: GH006: Protected branch update failed' >&2; exit 1; fi ;;\n\
             esac",
        );
        home.program(
            "spillway-project",
            &format!(
                "if [ \"$1\" = --version ]; then echo 'spillway-project {VERSION}'; exit; fi\n\
                 printf '%s\\n' \"$*\" >> \"$HOME/project.args\""
            ),
        );
        home.program("ssh", "exit 0");
        home.write(
            &format!("release/v{VERSION}/checksums.txt"),
            &format!("{}  spillway-project\n", "a".repeat(64)),
        );
        home.program(
            "spillway-env",
            "if [ \"$1\" = version ]; then\n\
             echo '{\"name\":\"spillway-env\",\"version\":\"1.0.0\",\"contract_min\":1,\"contract_max\":1}'\n\
             exit; fi\n\
             request=$(cat)\n\
             printf '%s\\n' \"$request\" >> \"$HOME/requests\"\n\
             command=$(printf '%s' \"$request\" | sed 's/.*\"command\":\"\\([^\"]*\\)\".*/\\1/')\n\
             cat \"$HOME/env/$command\" || exit 255\n\
             exit $(cat \"$HOME/env/$command.status\" 2>/dev/null || echo 0)",
        );
        home.api("GET api.github.com/user", 200, json!({"login": "octo"}));
        home.api(
            "GET api.github.com/repos/acme/demo",
            200,
            json!({"permissions": {"admin": true}}),
        );
        home.env("repo.prepare", key(true));
        home.env("repo.clone", repository(true));
        home.env("workspace.up", workspace());
        home.env("workspace.list", json!({"workspaces": []}));
        home.env("environment.info", info(4));
        home
    }

    fn linked() -> Self {
        let home = Self::new();
        home.keep(9_999_999_999);
        home.installed(json!([]));
        home
    }

    /// A link whose access token ends at `expires_at`.
    fn keep(&self, expires_at: u64) {
        let kept = format!("app1:Iv1.abc:{expires_at}:{TOKEN}:{REFRESH}");
        self.write("keychain", &kept);
    }

    /// The repositories the app has access to, on one account.
    fn installed(&self, repositories: Value) {
        self.api(
            "GET api.github.com/user/installations",
            200,
            json!({"installations": [{"id": 7, "account": {"login": "octo", "type": "User"},
                "permissions": {"repository_creation": "write"},
                "html_url": "https://github.com/settings/installations/7"}]}),
        );
        self.api(
            "GET api.github.com/user/installations/7/repositories",
            200,
            json!({"repositories": repositories}),
        );
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.path().join(relative)
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.path(relative)).unwrap_or_default()
    }

    fn program(&self, name: &str, body: &str) {
        let file = self.path(&format!("bin/{name}"));
        write_executable(&file, &format!("#!/bin/sh\n{body}\n"));
    }

    fn api(&self, call: &str, status: u16, body: Value) {
        let name = call.replace([' ', '/'], "_");
        self.write(&format!("github/{name}"), &body.to_string());
        self.write(&format!("github/{name}.status"), &status.to_string());
    }

    /// What GitHub answers once a repository is created, and not before.
    fn once_created(&self, call: &str, body: Value) {
        let name = call.replace([' ', '/'], "_");
        self.write(&format!("created/{name}"), &body.to_string());
    }

    fn env(&self, command: &str, data: Value) {
        let line = json!({"ok": true, "contract": 1, "data": data});
        self.write(&format!("env/{command}"), &format!("{line}\n"));
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_with(args, &[])
    }

    fn run_with(&self, args: &[&str], variables: &[(&str, &str)]) -> Output {
        let o = Command::new(BIN)
            .args(args)
            .env_clear()
            .envs(variables.iter().copied())
            .env("HOME", self.0.path())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .stdin(Stdio::null())
            .output()
            .expect("the binary runs");
        // A token is nowhere but in the keychain and on the input of curl.
        for bytes in [&o.stdout, &o.stderr] {
            assert!(!String::from_utf8_lossy(bytes).contains("SECRET"));
        }
        for file in [
            "curl.args",
            "keychain.args",
            "git.args",
            "project.args",
            "requests",
            ".local/state/spillway/client/deployments.json",
        ] {
            assert!(!self.read(file).contains("SECRET"), "{file}");
        }
        o
    }
}

fn key(read: bool) -> Value {
    json!({"project": "demo", "public_key": "ssh-ed25519 AAAAfake title",
           "fingerprint": "SHA256:fake", "key_title": "spillway-agent@box", "read": read})
}

fn repository(read: bool) -> Value {
    json!({"project": "demo", "forge": "github.com", "dir": "/d", "remote": "github/acme/demo",
           "default_branch": "main", "key": {"fingerprint": "SHA256:fake", "read": read,
           "write": true}, "has_up_command": true, "min_version": null, "last_fetch": null})
}

fn workspace() -> Value {
    json!({"slug": "demo-first-workspace", "project": "demo", "branch": "first-workspace",
           "worktree": "/w", "url": "http://demo.localhost", "state": "running", "error": null,
           "containers": {"running": 1, "total": 1}, "warnings": [],
           "created_at": "2026-12-22T10:00:00Z", "created_by": "operator"})
}

fn info(max_workspaces: u32) -> Value {
    json!({"name": "local", "kind": "local", "roles": ["dev"], "runner": null, "os": null,
           "engine": "podman", "version": "9.9.9", "domain": "localhost", "url_scheme": "http",
           "limits": {"max_workspaces": max_workspaces, "ceiling": null, "max_runs": 1,
                      "runs_ceiling": 4, "editable": true},
           "usage": {"workspaces": 0}, "auto_update": null, "update": null,
           "operator_set": true, "warnings": []})
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("UTF-8")
}

#[track_caller]
fn ok(o: &Output) -> &str {
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    text(&o.stdout)
}

#[track_caller]
fn fails(o: &Output, expected: &str) {
    let said = text(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{said}");
    assert!(said.contains(expected), "{said}");
}

#[test]
fn the_device_flow_links_checks_and_unlinks() {
    let home = Home::new();
    fails(&home.run(&["github", "status"]), "not linked");
    home.api(
        "POST github.com/login/device/code",
        200,
        json!({"device_code": "d", "user_code": "ABCD-1234", "interval": 1,
               "verification_uri": "https://github.com/login/device"}),
    );
    home.api(
        "POST github.com/login/oauth/access_token",
        200,
        json!({"access_token": TOKEN, "expires_in": 28800, "refresh_token": REFRESH}),
    );
    let o = home.run(&["github", "link", "--client-id", "Iv1.abc"]);
    assert_eq!(ok(&o), "linked as octo\n");
    assert!(text(&o.stderr).contains("ABCD-1234"));
    let kept = home.read("keychain");
    // Nothing is left of the trial of the keychain.
    let files = fs::read_dir(home.path("")).unwrap().flatten();
    let trials = files.filter(|f| f.file_name().to_string_lossy().contains("keychain.check"));
    assert_eq!(trials.count(), 0);
    assert!(kept.starts_with("app1:Iv1.abc:") && kept.ends_with(&format!(":{TOKEN}:{REFRESH}")));
    assert!(home.read("curl.config").contains(TOKEN));
    assert!(!home.read("curl.config").contains("scope"));
    ok(&home.run(&["github", "status"]));
    home.api(
        "GET api.github.com/user",
        401,
        json!({"message": "Bad credentials"}),
    );
    fails(&home.run(&["github", "status"]), "no longer accepts");
    home.program("secret-tool", "echo 'no keyring' >&2; exit 1");
    fails(&home.run(&["github", "unlink"]), "not erased");
    home.program(
        "secret-tool",
        "case \"$1\" in clear) rm -f \"$HOME/keychain\" ;; lookup) cat \"$HOME/keychain\" 2>/dev/null ;; esac",
    );
    let o = home.run(&["github", "unlink"]);
    assert!(ok(&o).contains("Authorized GitHub Apps > Revoke"));
    assert!(!home.path("keychain").exists());
}

#[test]
fn the_link_goes_through_the_app_the_operator_saved() {
    let home = Home::new();
    let link = ["github", "link"];
    // None is built in: nothing is asked of GitHub, and the operator learns what to do.
    let o = home.run(&link);
    assert_eq!(o.status.code(), Some(2));
    let said = text(&o.stderr);
    assert!(
        said.contains("https://github.com/settings/apps/new?"),
        "{said}"
    );
    assert!(said.contains("spillway github app --client-id"), "{said}");
    assert_eq!(home.read("curl.config"), "");
    assert!(ok(&home.run(&["github", "app"])).contains("Enable Device Flow"));

    let o = home.run(&["github", "app", "--client-id", "a b"]);
    assert_eq!(o.status.code(), Some(2));
    ok(&home.run(&["github", "app", "--client-id", "Iv1.saved"]));
    assert!(home
        .read(".config/spillway/github.toml")
        .contains("client_id = \"Iv1.saved\""));
    assert_eq!(ok(&home.run(&["github", "app"])), "GitHub App: Iv1.saved\n");

    let other = [("SPILLWAY_GITHUB_CLIENT_ID", "Iv1.variable")];
    let shown = home.run_with(&["github", "app", "--json"], &other);
    let shown: Value = serde_json::from_str(ok(&shown)).unwrap();
    assert_eq!(shown["client_id"], "Iv1.variable");
    assert_eq!(shown["from_variable"], true);

    // GitHub answers 404: only the app it is asked for matters here.
    let asked = |args: &[&str], variables: &[(&str, &str)]| {
        home.write("curl.config", "");
        assert_eq!(home.run_with(args, variables).status.code(), Some(1));
        home.read("curl.config")
    };
    assert!(asked(&link, &[]).contains("Iv1.saved"));
    assert!(asked(&link, &other).contains("Iv1.variable"));
    let given = ["github", "link", "--client-id", "Iv1.option"];
    assert!(asked(&given, &other).contains("Iv1.option"));
}

#[test]
fn a_keychain_that_would_not_keep_the_token_is_told_before_a_code_is_asked() {
    let home = Home::new();
    let link = ["github", "link", "--client-id", "Iv1.abc"];
    // As `secret-tool` does: a locked keychain answers nothing to a lookup.
    for (said, why) in [
        (
            "Cannot create an item in a locked collection",
            "refused to keep",
        ),
        ("The name is not activatable", "keychain is missing"),
    ] {
        home.program(
            "secret-tool",
            &format!("[ \"$1\" != store ] || echo 'secret-tool: {said}' >&2; exit 1"),
        );
        let o = home.run(&link);
        fails(&o, why);
        assert!(text(&o.stderr).contains(said));
        assert!(!home.path("curl.config").exists());
    }
}

#[test]
fn a_locked_link_is_not_taken_for_none() {
    let home = Home::linked();
    // `search` lists an entry it cannot open.
    home.program(
        "secret-tool",
        "case \"$1\" in search) echo '[/1]' ;; *) exit 1 ;; esac",
    );
    fails(&home.run(&["github", "status"]), "keychain is locked");
    // Above all, it is not said to be erased.
    fails(&home.run(&["github", "unlink"]), "keychain is locked");
    assert!(home.path("keychain").exists());
}

#[test]
fn an_app_whose_tokens_never_expire_is_refused() {
    let home = Home::new();
    home.api(
        "POST github.com/login/device/code",
        200,
        json!({"device_code": "d", "user_code": "ABCD-1234", "interval": 1,
               "verification_uri": "https://github.com/login/device"}),
    );
    home.api(
        "POST github.com/login/oauth/access_token",
        200,
        json!({"access_token": TOKEN}),
    );
    let o = home.run(&["github", "link", "--client-id", "Iv1.abc"]);
    fails(&o, "never expire");
    assert!(!home.path("keychain").exists());
}

#[test]
fn an_expired_token_is_renewed_and_both_are_replaced() {
    let home = Home::linked();
    home.keep(1);
    home.api(
        "POST github.com/login/oauth/access_token",
        200,
        json!({"access_token": "ghu_SECRETNEW", "expires_in": 28800,
               "refresh_token": "ghr_SECRETNEWREFRESH"}),
    );
    ok(&home.run(&["github", "status"]));
    let sent = home.read("curl.config");
    assert!(
        sent.contains(r#"\"grant_type\":\"refresh_token\""#),
        "{sent}"
    );
    assert!(sent.contains(REFRESH) && !sent.contains("client_secret"));
    assert!(sent.contains("Bearer ghu_SECRETNEW"));
    assert!(home
        .read("keychain")
        .ends_with(":ghu_SECRETNEW:ghr_SECRETNEWREFRESH"));
    // Still good: not renewed again.
    fs::remove_file(home.path("curl.config")).unwrap();
    ok(&home.run(&["github", "status"]));
    assert!(!home.read("curl.config").contains("refresh_token"));
}

#[test]
fn a_renewal_that_fails_keeps_the_link_as_it_is() {
    let home = Home::linked();
    home.keep(1);
    let before = home.read("keychain");
    home.api(
        "POST github.com/login/oauth/access_token",
        200,
        json!({"error": "bad_refresh_token"}),
    );
    fails(&home.run(&["github", "status"]), "link' again");
    assert_eq!(home.read("keychain"), before);
    home.api("POST github.com/login/oauth/access_token", 502, json!({}));
    fails(&home.run(&["github", "status"]), "GitHub answered 502");
    assert_eq!(home.read("keychain"), before);
    // A keychain that cannot be written to: the refresh token is not used.
    fs::remove_file(home.path("curl.config")).unwrap();
    home.program(
        "secret-tool",
        "case \"$1\" in lookup) cat \"$HOME/keychain\" ;; *) exit 1 ;; esac",
    );
    fails(&home.run(&["github", "status"]), "refused to keep");
    assert_eq!(home.read("curl.config"), "");
}

#[test]
fn a_link_of_an_earlier_version_is_made_again() {
    let home = Home::new();
    home.write("keychain", "gho_SECRETOLD");
    fails(&home.run(&["github", "status"]), "earlier version");
    ok(&home.run(&["github", "unlink"]));
    assert!(!home.path("keychain").exists());
}

#[test]
fn repositories_say_whether_they_have_spillway() {
    let home = Home::linked();
    home.installed(json!([
        {"full_name": "acme/other", "private": false, "pushed_at": "2026-01-01T00:00:00Z"},
        {"full_name": "acme/demo", "private": true, "pushed_at": "2026-02-01T00:00:00Z"},
    ]));
    home.api(
        "GET api.github.com/repos/acme/demo/contents/.spillway",
        200,
        json!([]),
    );
    let listed: Value =
        serde_json::from_str(ok(&home.run(&["github", "repos", "--json"]))).unwrap();
    assert_eq!(listed["repositories"][0]["spillway"], true);
    assert_eq!(listed["repositories"][1]["spillway"], false);
    // Only what the installations list.
    assert!(!home.read("curl.config").contains("/user/repos"));
    let next: Value =
        serde_json::from_str(ok(&home.run(&["github", "repos", "--page", "2", "--json"]))).unwrap();
    assert_eq!(next["repositories"], json!([]));
}

#[test]
fn a_refused_creation_says_how_to_do_it_by_hand() {
    let home = Home::linked();
    home.api(
        "POST api.github.com/user/repos",
        403,
        json!({"message": "Resource not accessible by integration"}),
    );
    let o = home.run(&["project", "create", "fresh", "--env", "local"]);
    fails(&o, "GitHub refuses the creation");
    let said = text(&o.stderr);
    assert!(said.contains("https://github.com/new"), "{said}");
    assert!(said.contains("give the app access"), "{said}");
    assert!(said.contains("spillway project deploy octo/fresh --env local"));
}

#[test]
fn a_new_repository_the_app_cannot_reach_is_told() {
    let home = Home::linked();
    home.api("POST api.github.com/user/repos", 201, json!({}));
    let o = home.run(&["project", "create", "fresh", "--env", "local"]);
    fails(&o, "the app has no");
    assert!(text(&o.stderr).contains("https://github.com/settings/installations/7"));
}

#[test]
fn a_project_is_adopted_cloned_and_started() {
    let home = Home::linked();
    let o = home.run(&DEPLOY);
    assert!(ok(&o).contains("http://demo.localhost"));
    assert!(home.read("project.args").starts_with("init --version "));
    let git = home.read("git.args");
    assert!(git.contains("clone") && git.contains("git@github.com:acme/demo.git"));
    for line in git.lines() {
        assert!(line.starts_with("-c core.hooksPath=/dev/null "), "{line}");
    }
    let requests = home.read("requests");
    for command in ["repo.prepare", "repo.clone", "workspace.up"] {
        assert!(requests.contains(command), "{command}");
    }
    assert!(ok(&home.run(&["project", "ls"])).contains("deployed"));
    // A clone of a private repository may stay there.
    let adopt = fs::metadata(home.path(".local/state/spillway/client/adopt")).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::mode(&adopt.permissions());
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn a_refusal_of_the_adoption_is_told_and_nothing_is_pushed() {
    let home = Home::linked();
    home.program(
        "spillway-project",
        &format!(
            "if [ \"$1\" = --version ]; then echo 'spillway-project {VERSION}'; exit; fi\n\
             echo 'Fetching.' >&2\n\
             echo '{{\"ok\":false,\"contract\":1,\"error\":{{\"code\":\"path_conflict\",\
             \"message\":\"taken.\",\"details\":{{\"problems\":[{{\"code\":\"path_conflict\",\
             \"path\":\"a/b\",\"message\":\"taken.\",\"fix\":\"Move it.\"}}]}}}}}}'; exit 1"
        ),
    );
    let o = home.run(&DEPLOY);
    fails(&o, "spillway-project init failed: a/b: taken. Move it.");
    assert!(!home.read("git.args").contains(" push "));
}

/// The real `git`, except where it would reach GitHub: what is pushed is told in `pushed`.
fn real_git(home: &Home) {
    home.program(
        "git",
        "PATH=/usr/bin:/bin\n\
         case \"$*\" in\n\
         *\" clone \"*) for last; do url=$folder; folder=$last; done\n\
         git init --quiet \"$folder\" && git -C \"$folder\" remote add origin \"$url\" ;;\n\
         *\" ls-remote \"*) ;;\n\
         *\" push \"*) git log -1 --format='%an <%ae> %cn <%ce>' > \"$HOME/pushed\" ;;\n\
         *) exec git \"$@\" ;; esac",
    );
    home.program(
        "spillway-project",
        &format!(
            "if [ \"$1\" = --version ]; then echo 'spillway-project {VERSION}'; exit; fi\n\
             for last; do :; done; echo x > \"$last/adopted\""
        ),
    );
}

fn identity(name: &str) -> Value {
    json!({"name": name, "env": {"GIT_AUTHOR_NAME": name, "GIT_COMMITTER_NAME": name,
                                 "SPILLWAY_MODEL": "human"}})
}

/// What `spillway-env identity setup` leaves: Git guesses nothing, and only the address of the
/// forge is known.
fn without_a_name(home: &Home) {
    let address = home.path("github.gitconfig");
    home.write(
        ".gitconfig",
        &format!(
            "[user]\n\tuseConfigOnly = true\n\
             [includeIf \"hasconfig:remote.*.url:git@github.com:*/**\"]\n\tpath = {}\n",
            address.display()
        ),
    );
    home.write("github.gitconfig", "[user]\n\temail = jane@example.com\n");
}

#[test]
fn a_commit_takes_its_name_from_the_local_environment_when_git_has_none() {
    let home = Home::linked();
    real_git(&home);
    without_a_name(&home);
    let name = "Jane Doe via Spillway Agent (human)";
    home.env("identity.show", identity(name));
    ok(&home.run(&DEPLOY));
    assert!(home.read("requests").contains(r#""human":true"#));
    let who = format!("{name} <jane@example.com>");
    assert_eq!(home.read("pushed"), format!("{who} {who}\n"));

    // The operator's own name wins.
    home.write(
        "github.gitconfig",
        "[user]\n\tname = Jane\n\temail = jane@example.com\n",
    );
    ok(&home.run(&DEPLOY));
    let who = "Jane <jane@example.com>";
    assert_eq!(home.read("pushed"), format!("{who} {who}\n"));
}

#[test]
fn nothing_is_created_nor_pushed_when_git_cannot_sign_a_commit() {
    // No name anywhere, then no address: a name alone is not enough.
    for (forge, named) in [("[user]\n\temail = jane@example.com\n", false), ("", true)] {
        let home = Home::linked();
        real_git(&home);
        without_a_name(&home);
        home.write("github.gitconfig", forge);
        if named {
            home.env("identity.show", identity("Jane Doe"));
        }
        home.api("POST api.github.com/user/repos", 201, json!({}));
        let o = home.run(&["project", "create", "fresh", "--env", "local"]);
        fails(&o, "Git has no name or no e-mail address");
        assert!(!home.read("curl.config").contains("/user/repos"));
        fails(&home.run(&DEPLOY), "Git has no name or no e-mail address");
        assert_eq!(home.read("pushed"), "");
    }
}

#[test]
fn an_adopted_repository_is_only_deployed() {
    let home = Home::linked();
    home.api(
        "GET api.github.com/repos/acme/demo/contents/.spillway/lock.toml",
        200,
        json!({}),
    );
    ok(&home.run(&DEPLOY));
    assert_eq!(home.read("git.args"), "");
    assert_eq!(home.read("project.args"), "");
}

#[test]
fn a_deployment_stops_at_the_key_and_is_resumed() {
    let home = Home::linked();
    home.env("repo.prepare", key(false));
    let o = home.run(&DEPLOY);
    fails(&o, "does not accept the key yet");
    assert!(text(&o.stderr).contains("https://github.com/acme/demo/settings/keys/new"));
    assert!(text(&o.stderr).contains("ssh-ed25519 AAAAfake"));
    assert!(!home.read("requests").contains("repo.clone"));
    assert!(ok(&home.run(&["project", "ls"])).contains("incomplete, next step: key"));
    home.env("repo.prepare", key(true));
    ok(&home.run(&DEPLOY));
}

#[test]
fn each_refusal_is_explained() {
    let home = Home::linked();
    home.write("protected", "");
    fails(&home.run(&DEPLOY), "the default branch is protected");
    fs::remove_file(home.path("protected")).unwrap();

    let refusal = json!({"ok": false, "contract": 1, "error":
        {"code": "hook_failed", "message": "up exited with status 1", "details": {}}});
    home.write("env/workspace.up", &format!("{refusal}\n"));
    home.write("env/workspace.up.status", "1");
    fails(&home.run(&DEPLOY), "the first workspace does not start");
    assert!(ok(&home.run(&["project", "ls"])).contains("next step: workspace"));

    home.api(
        "GET api.github.com/repos/acme/demo",
        200,
        json!({"permissions": {"admin": false}}),
    );
    fails(&home.run(&DEPLOY), "no administration right");

    home.api(
        "POST api.github.com/user/repos",
        422,
        json!({"message": "Repository creation failed.",
               "errors": [{"message": "name already exists on this account"}]}),
    );
    fails(
        &home.run(&["project", "create", "taken", "--env", "local"]),
        "name already exists",
    );
}

#[test]
fn a_new_repository_is_private_by_default() {
    let home = Home::linked();
    home.api("POST api.github.com/user/repos", 201, json!({}));
    home.once_created(
        "GET api.github.com/repos/octo/fresh",
        json!({"permissions": {"admin": true}}),
    );
    ok(&home.run(&["project", "create", "fresh", "--env", "local"]));
    assert!(home.read("curl.config").contains(r#"\"private\":true"#));
}

#[test]
fn the_state_of_a_deploy_key_is_told_and_it_can_be_rotated() {
    let home = Home::linked();
    let args = ["project", "key", "acme/demo", "--env", "local"];
    home.env("repo.list", json!({"repositories": []}));
    assert_eq!(ok(&home.run(&args)), "absent\n");
    home.env("repo.list", json!({"repositories": [repository(true)]}));
    for (read, state) in [(true, "active\n"), (false, "revoked\n")] {
        home.env("repo.check", repository(read));
        assert_eq!(ok(&home.run(&args)), state);
    }
    let mut rotated = key(false);
    rotated["old_fingerprint"] = json!("SHA256:old");
    home.env("repo.prepare", rotated);
    let mut with_rotate = args.to_vec();
    with_rotate.push("--rotate");
    let o = home.run(&with_rotate);
    ok(&o);
    assert!(text(&o.stderr).contains("SHA256:old"));
    assert!(home.read("requests").contains("\"rotate\":true"));
}

#[test]
fn unlinking_waits_for_a_renewal_in_progress() {
    let home = Home::linked();
    let folder = home.path(".local/state/spillway/client");
    fs::create_dir_all(&folder).unwrap();
    // What a command renewing the token holds.
    let held = fs::File::create(folder.join("github.lock")).unwrap();
    held.lock().unwrap();
    std::thread::scope(|scope| {
        let unlink = scope.spawn(|| home.run(&["github", "unlink"]));
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!unlink.is_finished());
        assert!(home.path("keychain").exists());
        held.unlock().unwrap();
        ok(&unlink.join().unwrap());
    });
    assert!(!home.path("keychain").exists());
}

/// Each problem is found before GitHub is asked to create anything.
#[test]
fn nothing_is_created_unless_every_check_passes() {
    type Break = fn(&Home);
    const REFUSED: &str = "git@github.com: Permission denied (publickey).\n";
    let cases: [(Break, &str); 13] = [
        (
            |h| fs::remove_file(h.path("bin/spillway-project")).unwrap(),
            "spillway-project is not on this workstation",
        ),
        (
            |h| h.program("spillway-project", "echo 'spillway-project 0.0.1'"),
            "spillway-project is at version 0.0.1",
        ),
        (
            |h| {
                let open = std::os::unix::fs::PermissionsExt::from_mode(0o777);
                fs::set_permissions(h.path("bin/spillway-project"), open).unwrap();
            },
            "can be written by other accounts",
        ),
        (
            |h| fs::remove_dir_all(h.path("release")).unwrap(),
            "is not published",
        ),
        (
            |h| h.write("git.refused", REFUSED),
            "this account has no SSH key",
        ),
        (
            |h| {
                h.write("git.refused", REFUSED);
                h.write(".ssh/id_ed25519.pub", "ssh-ed25519 AAAA test\n");
            },
            "Permission denied (publickey)",
        ),
        (
            |h| {
                h.api(
                    "GET api.github.com/user/installations",
                    200,
                    json!({"installations": []}),
                )
            },
            "the app is not installed on the account octo",
        ),
        (
            |h| {
                h.api(
                    "GET api.github.com/user/installations",
                    200,
                    json!({"installations": [{"id": 7, "account": {"login": "octo"},
                        "permissions": {"repository_creation": "read"}}]}),
                )
            },
            "no permission 'Repository creation'",
        ),
        (
            |h| h.api("GET api.github.com/repos/octo/fresh", 200, json!({})),
            "github.com/octo/fresh exists",
        ),
        (
            |h| h.api("GET api.github.com/repos/octo/fresh", 500, json!({})),
            "GitHub answered 500",
        ),
        (
            |h| h.env("environment.info", info(0)),
            "no room for the first workspace: 0 of 0",
        ),
        (
            |h| fs::remove_file(h.path("env/environment.info")).unwrap(),
            "local:",
        ),
        (|h| h.program("spillway-env", "exit 127"), "local:"),
    ];
    for (break_it, expected) in cases {
        let home = Home::linked();
        home.api("POST api.github.com/user/repos", 201, json!({}));
        break_it(&home);
        let o = home.run(&["project", "create", "fresh", "--env", "local"]);
        assert!(!o.status.success(), "{expected}");
        assert!(text(&o.stderr).contains(expected), "{}", text(&o.stderr));
        assert!(
            !home.read("curl.config").contains("/user/repos"),
            "{expected}"
        );
        assert_eq!(
            ok(&home.run(&["project", "ls", "--json"])),
            "{\"deployments\":[]}\n"
        );
    }
}

#[test]
fn a_repository_is_not_cloned_when_it_could_not_be_adopted() {
    let home = Home::linked();
    fs::remove_dir_all(home.path("release")).unwrap();
    fails(&home.run(&DEPLOY), "is not published");
    fs::remove_file(home.path("bin/spillway-project")).unwrap();
    fails(
        &home.run(&DEPLOY),
        "spillway-project is not on this workstation",
    );
    assert_eq!(home.read("git.args"), "");
}

const DEFINITION: &str = "schema_version = 1\nlanguages = [\"C\"]\n\n[project]\nname = \"demo\"\n";

/// A home whose repository holds this definition, on GitHub and in what `git` clones.
fn with_definition(text: &str, on_github: &str) -> Home {
    let home = Home::linked();
    home.api(
        "GET api.github.com/repos/acme/demo/contents/.spillway/project.toml",
        200,
        json!({"type": "file", "encoding": "base64", "content": on_github}),
    );
    home.api(
        "GET api.github.com/repos/acme/demo",
        200,
        json!({"default_branch": "trunk"}),
    );
    home.api("GET api.github.com/repos/acme/demo/pulls", 200, json!([]));
    home.write("definition", text);
    home.program(
        "git",
        "printf '%s\\n' \"$*\" >> \"$HOME/git.args\"\n\
         case \"$*\" in\n\
         *\" clone \"*) for last; do :; done; mkdir -p \"$last/.spillway\"\n\
         cp \"$HOME/definition\" \"$last/.spillway/project.toml\" ;;\n\
         *\" commit \"*) cp .spillway/project.toml \"$HOME/committed\" ;;\n\
         *\" push \"*) if [ -f \"$HOME/refused\" ]; then echo 'no access' >&2; exit 1; fi ;;\n\
         esac",
    );
    home
}

fn base64(text: &str) -> String {
    let mut encoder = Command::new("base64")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut encoder.stdin.take().unwrap(), text.as_bytes()).unwrap();
    String::from_utf8(encoder.wait_with_output().unwrap().stdout).unwrap()
}

#[test]
fn the_mode_of_the_agents_changes_by_a_pull_request() {
    let home = with_definition(DEFINITION, &base64(DEFINITION));
    let show = ["project", "mode", "acme/demo"];
    assert_eq!(ok(&home.run(&show)), "standard\n");
    let same = home.run(&["project", "mode", "acme/demo", "standard"]);
    assert_eq!(same.status.code(), Some(0));
    home.api(
        "POST api.github.com/repos/acme/demo/pulls",
        201,
        json!({"number": 7, "title": "chore: run the agents in containers"}),
    );
    let image = format!("example.com/agent:1@sha256:{}", "ab".repeat(32));
    let container = ["project", "mode", "acme/demo", "container", "--json"];
    fails(&home.run(&container), "image");
    let with = |image| [&container[..], &["--image", image]].concat();
    fails(&home.run(&with("example.com/agent:1")), "/agents/image");

    let o = home.run(&with(&image));
    let value: Value = serde_json::from_str(ok(&o)).unwrap();
    let url = "https://github.com/acme/demo/pull/7";
    assert_eq!(value["pull_request"]["url"], url);
    let committed = home.read("committed");
    assert!(committed.starts_with(DEFINITION), "{committed}");
    assert!(committed.contains("isolation = \"container\""));
    assert!(committed.contains(&image));
    let git = home.read("git.args");
    assert!(git.contains("switch --quiet --create spillway/agents-container-"));
    assert!(git.contains("push --quiet origin HEAD"));
    assert!(!git.contains("force"));
    let sent = home.read("curl.config");
    assert!(sent.contains(r#"\"base\":\"trunk\""#), "{sent}");
    let clones = home.path(".local/state/spillway/client/mode");
    assert_eq!(fs::read_dir(clones).unwrap().count(), 0);

    // While it waits, it is shown, and another one is not opened.
    home.api(
        "GET api.github.com/repos/acme/demo/pulls",
        200,
        json!([{"number": 7, "title": "t", "head": {"ref": "spillway/agents-container-1",
            "repo": {"full_name": "acme/demo"}}}]),
    );
    assert!(ok(&home.run(&show)).contains(url));
    fails(&home.run(&with(&image)), url);
}

#[test]
fn a_mode_that_cannot_be_asked_for_leaves_no_clone() {
    let isolated = format!("{DEFINITION}[agents]\nisolation = \"container\"\n");
    let home = with_definition(&isolated, &base64(&isolated));
    let o = home.run(&["project", "mode", "acme/demo", "shared"]);
    assert_eq!(o.status.code(), Some(2));
    home.write("refused", "");
    let shared = ["project", "mode", "acme/demo", "standard"];
    fails(&home.run(&shared), "cannot push: no access");
    let clones = home.path(".local/state/spillway/client/mode");
    assert_eq!(fs::read_dir(clones).unwrap().count(), 0);
    assert!(!home.read("curl.config").contains("data-binary"));

    home.api(
        "GET api.github.com/repos/acme/demo/contents/.spillway/project.toml",
        404,
        json!({"message": "Not Found"}),
    );
    fails(&home.run(&shared), "has no .spillway/project.toml");
}

/// "Decide later" is an answer the application offers: it must not end in a failure.
#[test]
fn a_start_command_to_be_decided_does_not_fail_the_deployment() {
    let undecided = format!("{DEFINITION}[workspace]\nup = \"to-be-decided\"\n");
    let home = with_definition(&undecided, &base64(&undecided));
    home.api(
        "GET api.github.com/repos/acme/demo",
        200,
        json!({"default_branch": "trunk", "permissions": {"admin": true}}),
    );
    let o = home.run(&DEPLOY);
    let said = ok(&o);
    assert!(said.contains("without a first workspace"), "{said}");
    assert!(said.contains("Decide workspace.up"), "{said}");
    assert!(text(&o.stderr).contains("no workspace is started"));
    assert!(home.read("requests").contains("repo.clone"));
    assert!(!home.read("requests").contains("workspace.up"));
    assert!(ok(&home.run(&["project", "ls"])).contains("deployed"));
    let json = [&DEPLOY[..], &["--json"]].concat();
    let value: Value = serde_json::from_str(ok(&home.run(&json))).unwrap();
    assert!(value
        .to_string()
        .contains("\"undecided\":[\"workspace.up\"]"));

    // Once it is decided, the same command starts it.
    let decided = format!("{DEFINITION}[workspace]\nup = [\"true\"]\n");
    home.api(
        "GET api.github.com/repos/acme/demo/contents/.spillway/project.toml",
        200,
        json!({"type": "file", "encoding": "base64", "content": base64(&decided)}),
    );
    assert!(ok(&home.run(&DEPLOY)).contains("http://demo.localhost"));
}
