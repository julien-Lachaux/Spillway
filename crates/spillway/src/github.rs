//! The GitHub API, from the workstation only, through the system's `curl`, and the tokens in the
//! system keychain. A token goes to `curl` and to the keychain of macOS and Linux on their
//! standard input, and to Windows Credential Manager through its system calls: never in an
//! argument, a variable of another program, a log or an error.
//!
//! The link is a user access token of a GitHub App: what it may do comes from the app's
//! permissions and the repositories it is installed on. It expires after a few hours and is
//! renewed with a refresh token that changes at each use. The app holds
//! `Repository creation: write`, not `Administration`, which could delete repositories. The only
//! writes sent to the API are [`create_repository`] and [`open_pull_request`].

use std::fmt;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};
use spillway_routing::plain;

#[cfg(windows)]
use crate::credential;
use crate::failure::{coded, Failure};

const API: &str = "https://api.github.com";
const DEVICE_CODE: &str = "https://github.com/login/device/code";
const ACCESS_TOKEN: &str = "https://github.com/login/oauth/access_token";
/// The first field of what the keychain holds.
const STORED_FORMAT: &str = "app1";
/// A token this close to its end is renewed first.
const MARGIN_SECONDS: u64 = 300;
/// Items per page of a list of GitHub, and the most pages read.
const PER_PAGE: usize = 100;
const MAX_PAGES: u32 = 20;
/// How a failure of the network starts.
pub(crate) const UNREACHABLE: &str = "cannot reach GitHub";
const LINK_AGAIN: &str = "run 'spillway github link' again";
const KEYCHAIN_SERVICE: &str = "spillway";
const KEYCHAIN_ACCOUNT: &str = "github";
/// How every failure of the keychain starts. There may be none, or one that refuses: what the
/// operator has to do is not the same.
const KEYCHAIN: &str = "the system keychain";
const NO_KEYCHAIN: &str = "the system keychain is missing";
/// What the two D-Bus brokers say when no program offers the service asked for.
#[cfg(not(windows))]
const NO_SERVICE: [&str; 2] = [
    "is not activatable",
    "was not provided by any .service files",
];
pub(crate) const KEYCHAIN_MISSING: &str = "keychain_missing";
pub(crate) const KEYCHAIN_UNAVAILABLE: &str = "keychain_unavailable";
const MAX_TOKEN_CHARS: usize = 255;
const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;
const MAX_MESSAGE_CHARS: usize = 200;
const PASSED_TO_CURL: [&str; 9] = [
    "PATH",
    // Windows: without it, `curl` cannot open a connection.
    "SystemRoot",
    "HOME",
    "HTTPS_PROXY",
    "https_proxy",
    "NO_PROXY",
    "no_proxy",
    "ALL_PROXY",
    "all_proxy",
];

pub struct Token(String);

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(hidden)")
    }
}

impl Token {
    /// GitHub tokens are letters, digits and `_`: anything else is not one.
    fn new(text: &str) -> Option<Self> {
        let good = !text.is_empty()
            && text.len() <= MAX_TOKEN_CHARS
            && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        good.then(|| Self(text.into()))
    }
}

/// Run a program, `input` on its standard input.
fn run(command: &mut Command, input: &str) -> Result<Output, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let cannot = |e: std::io::Error| format!("cannot run {name}: {e}");
    // From the desktop application, no console window (`CREATE_NO_WINDOW`).
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot)?;
    if let Some(mut stdin) = child.stdin.take() {
        // Far smaller than a pipe holds. If the program stopped, its status says why.
        let _ = stdin.write_all(input.as_bytes());
    }
    child.wait_with_output().map_err(cannot)
}

/// What a link holds. One keychain entry, so that a renewal replaces everything at once.
pub struct Session {
    client_id: String,
    pub access: Token,
    expires_at: u64,
    refresh: Token,
}

pub(crate) fn is_client_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 100
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

impl Session {
    /// From an answer of the token endpoint. An app whose tokens never expire is refused.
    fn from_answer(client_id: &str, answer: &Answer) -> Result<Self, String> {
        let body = &answer.body;
        let access = body["access_token"].as_str().and_then(Token::new);
        let refresh = body["refresh_token"].as_str().and_then(Token::new);
        let lasts = body["expires_in"].as_u64();
        match (access, refresh, lasts) {
            (Some(access), Some(refresh), Some(lasts)) => Ok(Self {
                client_id: client_id.into(),
                access,
                expires_at: now().saturating_add(lasts),
                refresh,
            }),
            (Some(_), _, _) => Err(
                "this app gives tokens that never expire: select 'Expire user \
                 authorization tokens' in its settings, then link again"
                    .into(),
            ),
            _ => Err("GitHub's answer is not understood".into()),
        }
    }

    /// The text kept in the keychain: no space nor quote, for `security -i`.
    fn text(&self) -> String {
        format!(
            "{STORED_FORMAT}:{}:{}:{}:{}",
            self.client_id, self.expires_at, self.access.0, self.refresh.0
        )
    }

    fn parse(text: &str) -> Option<Self> {
        let fields: Vec<&str> = text.split(':').collect();
        let [STORED_FORMAT, client_id, expires_at, access, refresh] = fields[..] else {
            return None;
        };
        Some(Self {
            client_id: is_client_id(client_id).then(|| client_id.into())?,
            access: Token::new(access)?,
            expires_at: expires_at.parse().ok()?,
            refresh: Token::new(refresh)?,
        })
    }

    fn fresh(&self) -> bool {
        self.expires_at > now().saturating_add(MARGIN_SECONDS)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The keychain of macOS and Linux, through its command line.
#[cfg(not(windows))]
fn keychain(action: &str, account: &str, secret: &str) -> Result<Output, String> {
    let service = KEYCHAIN_SERVICE;
    if cfg!(target_os = "macos") {
        let mut command = Command::new("security");
        return match action {
            // Read from the standard input, so that the token is not an argument.
            "store" => run(
                command.arg("-i"),
                &format!("add-generic-password -U -s {service} -a {account} -w {secret}\n"),
            ),
            "lookup" => run(
                command.args(["find-generic-password", "-s", service, "-a", account, "-w"]),
                "",
            ),
            _ => run(
                command.args(["delete-generic-password", "-s", service, "-a", account]),
                "",
            ),
        };
    }
    if cfg!(not(unix)) {
        return Err(format!(
            "{NO_KEYCHAIN}: that of this system is not supported yet"
        ));
    }
    let mut command = Command::new("secret-tool");
    command.arg(action);
    if action == "store" {
        command.arg("--label=Spillway GitHub token");
    }
    command.args(["service", service, "account", account]);
    run(&mut command, secret)
        .map_err(|why| format!("{NO_KEYCHAIN}: {why} (it needs 'secret-tool', from libsecret)"))
}

/// What `secret-tool` says of its failure, if it says anything. Other lines come from its libraries
/// and mean no failure.
#[cfg(not(windows))]
fn told(output: &Output) -> Option<String> {
    let said = String::from_utf8_lossy(&output.stderr);
    let line = said.lines().find_map(|l| l.strip_prefix("secret-tool: "))?;
    let cut: String = line.trim().chars().take(MAX_MESSAGE_CHARS).collect();
    Some(plain(&cut))
}

/// Why the keychain did not do what was asked, `what` being the refusal.
#[cfg(not(windows))]
fn keychain_failure(what: &str, output: &Output) -> String {
    match told(output) {
        Some(why) if NO_SERVICE.iter().any(|none| why.contains(none)) => {
            format!("{NO_KEYCHAIN}: no program keeps secrets in this session ({why})")
        }
        Some(why) => format!("{KEYCHAIN} {what}: {why}"),
        None => format!("{KEYCHAIN} {what}"),
    }
}

#[cfg(not(windows))]
fn keychain_store(account: &str, secret: &str) -> Result<(), String> {
    let stored = keychain("store", account, secret)?;
    if stored.status.success() {
        return Ok(());
    }
    Err(keychain_failure("refused to keep the token", &stored))
}

#[cfg(not(windows))]
fn keychain_lookup(account: &str) -> Result<Option<String>, String> {
    let output = keychain("lookup", account, "")?;
    if output.status.success() {
        return Ok(String::from_utf8(output.stdout).ok());
    }
    if told(&output).is_some() {
        return Err(keychain_failure("cannot be reached", &output));
    }
    // `lookup` answers the same for a locked entry as for none; `search` lists it.
    if cfg!(target_os = "linux") && !keychain("search", account, "")?.stdout.is_empty() {
        return Err(format!("{KEYCHAIN} is locked: the token cannot be read"));
    }
    Ok(None)
}

#[cfg(not(windows))]
fn keychain_clear(account: &str) -> Result<(), String> {
    let cleared = keychain("clear", account, "")?;
    // A keychain that cannot be reached says so; `security` uses 44 for "nothing stored".
    if !cleared.status.success() && !cleared.stderr.is_empty() && cleared.status.code() != Some(44)
    {
        let what = "cannot be reached: the token is not erased";
        return Err(keychain_failure(what, &cleared));
    }
    Ok(())
}

/// The name of the entry in Windows Credential Manager.
#[cfg(windows)]
fn target(account: &str) -> String {
    format!("{KEYCHAIN_SERVICE}:{account}")
}

#[cfg(windows)]
fn keychain_store(account: &str, secret: &str) -> Result<(), String> {
    credential::store(&credential::CredentialManager, &target(account), secret)
}

#[cfg(windows)]
fn keychain_lookup(account: &str) -> Result<Option<String>, String> {
    credential::lookup(&credential::CredentialManager, &target(account))
}

#[cfg(windows)]
fn keychain_clear(account: &str) -> Result<(), String> {
    credential::delete(&credential::CredentialManager, &target(account))
}

pub fn store(session: &Session) -> Result<(), String> {
    keychain_store(KEYCHAIN_ACCOUNT, &session.text())
}

/// Fails when the keychain would not keep a token. A locked one looks empty and only refuses to
/// store: an entry of its own is written, read back and erased, and the link is not touched.
pub fn keychain_ready() -> Result<(), String> {
    const TRIED: &str = "trial";
    let account = format!("check-{}", std::process::id());
    keychain_store(&account, TRIED)?;
    let read = keychain_lookup(&account);
    keychain_clear(&account)?;
    match read? {
        Some(text) if text.trim() == TRIED => Ok(()),
        _ => Err(format!("{KEYCHAIN} did not keep what was stored")),
    }
}

/// What the keychain holds, whatever it is.
fn kept() -> Result<Option<String>, String> {
    Ok(keychain_lookup(KEYCHAIN_ACCOUNT)?
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty()))
}

fn session() -> Result<Session, String> {
    let text = kept()?.ok_or("not linked to GitHub: run 'spillway github link'")?;
    Session::parse(&text)
        .ok_or_else(|| format!("the link was made by an earlier version of Spillway: {LINK_AGAIN}"))
}

/// Held while the stored session changes: it is released when dropped.
pub fn lock(folder: &Path) -> Result<fs::File, String> {
    let cannot = |e: std::io::Error| format!("cannot lock the GitHub link: {e}");
    fs::create_dir_all(folder).map_err(cannot)?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("github.lock"))
        .map_err(cannot)?;
    lock.lock().map_err(cannot)?;
    Ok(lock)
}

/// A token that works now, renewed when it has expired. `folder` holds the lock that keeps two
/// commands from using the same refresh token, which works once.
pub fn linked(folder: &Path) -> Result<Token, String> {
    let current = session()?;
    if current.fresh() {
        return Ok(current.access);
    }
    let _lock = lock(folder)?;
    // Another command may have renewed it while this one waited.
    let current = session()?;
    if current.fresh() {
        return Ok(current.access);
    }
    // A keychain that cannot be written to would lose the next token: try it first.
    store(&current)?;
    let renewed = refresh(&current)?;
    store(&renewed).map_err(|why| format!("{why}: the old one no longer works, {LINK_AGAIN}"))?;
    Ok(renewed.access)
}

fn refresh(current: &Session) -> Result<Session, String> {
    let body = json!({
        "client_id": current.client_id,
        "grant_type": "refresh_token",
        "refresh_token": current.refresh.0,
    });
    let answer = call(ACCESS_TOKEN, None, Some(&body))?;
    // A refusal comes as `error`; anything else may pass, and the stored token is left as is.
    if answer.body["error"].is_string() {
        return Err(format!("GitHub no longer renews the link: {LINK_AGAIN}"));
    }
    if answer.status != 200 {
        return Err(answer.why());
    }
    Session::from_answer(&current.client_id, &answer)
}

/// Erase the tokens. Nothing stored is not an error.
pub fn forget() -> Result<(), String> {
    keychain_clear(KEYCHAIN_ACCOUNT)?;
    match kept()? {
        None => Ok(()),
        Some(_) => Err(format!("{KEYCHAIN} did not erase the token")),
    }
}

/// A quoted value of a `curl` configuration file.
fn quoted(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", escaped.replace(['\n', '\r'], " "))
}

pub struct Answer {
    pub status: u16,
    pub body: Value,
}

impl Answer {
    /// What GitHub says about a refusal, cleaned.
    pub fn why(&self) -> String {
        let text = |v: &Value| v.as_str().map(str::to_string);
        let mut said = text(&self.body["message"]).unwrap_or_default();
        if let Some(detail) = text(&self.body["errors"][0]["message"]) {
            said = format!("{said}: {detail}");
        }
        let cut: String = said.chars().take(MAX_MESSAGE_CHARS).collect();
        format!("GitHub answered {}: {}", self.status, plain(&cut))
    }
}

fn call(url: &str, token: Option<&Token>, body: Option<&Value>) -> Result<Answer, String> {
    let accept = if url.starts_with(API) {
        "application/vnd.github+json"
    } else {
        "application/json"
    };
    let (status, text) = send(url, accept, token, body)?;
    Ok(Answer {
        status,
        body: serde_json::from_str(&text).unwrap_or(Value::Null),
    })
}

/// One call: its status and the text it answers. The whole request, token included, is a
/// configuration read by `curl` on its input.
fn send(
    url: &str,
    accept: &str,
    token: Option<&Token>,
    body: Option<&Value>,
) -> Result<(u16, String), String> {
    let mut config = format!("url = {}\nheader = \"Accept: {accept}\"\n", quoted(url));
    if let Some(token) = token {
        config += &format!("header = \"Authorization: Bearer {}\"\n", token.0);
    }
    if let Some(body) = body {
        config += "header = \"Content-Type: application/json\"\n";
        config += &format!("data-binary = {}\n", quoted(&body.to_string()));
    }
    let mut command = Command::new("curl");
    command.env_clear().envs(
        PASSED_TO_CURL
            .iter()
            .filter_map(|name| Some((*name, std::env::var_os(name)?))),
    );
    command
        // `-q` first: a `.curlrc` must not change what is sent or where. No redirect is followed.
        .args(["-q", "--silent", "--show-error", "--proto", "=https"])
        .args(["--connect-timeout", "10", "--max-time", "60"])
        .args(["--user-agent", "spillway", "--write-out", "\n%{http_code}"])
        .args(["--config", "-"]);
    let output = run(&mut command, &config)?;
    if !output.status.success() {
        // curl's own message names the host and the failure, never a header.
        let why: String = String::from_utf8_lossy(&output.stderr)
            .trim()
            .chars()
            .take(MAX_MESSAGE_CHARS)
            .collect();
        return Err(format!("{UNREACHABLE}: {}", plain(&why)));
    }
    let unreadable = || "GitHub's answer is not understood".to_string();
    if output.stdout.len() > MAX_ANSWER_BYTES {
        return Err("GitHub's answer is too large".into());
    }
    let text = String::from_utf8(output.stdout).map_err(|_| unreadable())?;
    let (body, status) = text.rsplit_once('\n').ok_or_else(unreadable)?;
    let status = status.trim().parse().map_err(|_| unreadable())?;
    Ok((status, body.to_string()))
}

pub fn get(token: &Token, path: &str) -> Result<Answer, String> {
    call(&format!("{API}{path}"), Some(token), None)
}

/// The text of a file on the default branch of `repository`; `None` when it is not there.
pub fn file(token: &Token, repository: &str, path: &str) -> Result<Option<String>, String> {
    let url = format!("{API}/repos/{repository}/contents/{path}");
    let accept = "application/vnd.github.raw+json";
    match send(&url, accept, Some(token), None)? {
        (200, text) => Ok(Some(text)),
        (404, _) => Ok(None),
        (status, text) => Err(Answer {
            status,
            body: serde_json::from_str(&text).unwrap_or(Value::Null),
        }
        .why()),
    }
}

/// The rulesets of `repository`, the disabled ones and those of its organisation included.
pub enum Rulesets {
    /// Each one as GitHub details it.
    Read(Vec<Value>),
    /// The plan of the account has none for a private repository.
    NotInPlan,
    /// GitHub does not show them.
    Refused(String),
}

pub fn rulesets(token: &Token, repository: &str) -> Result<Rulesets, String> {
    let path = format!("/repos/{repository}/rulesets");
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let answer = get(token, &format!("{path}?per_page={PER_PAGE}&page={page}"))?;
        let listed = match answer.status {
            200 => answer
                .body
                .as_array()
                .ok_or("GitHub's answer is not understood")?,
            403 if answer.body["message"]
                .as_str()
                .is_some_and(|m| m.starts_with("Upgrade to")) =>
            {
                return Ok(Rulesets::NotInPlan)
            }
            403 | 404 => return Ok(Rulesets::Refused(answer.why())),
            _ => return Err(answer.why()),
        };
        for one in listed {
            let id = one["id"]
                .as_u64()
                .ok_or("GitHub's answer is not understood")?;
            // The list does not say what each one requires.
            let detail = get(token, &format!("{path}/{id}"))?;
            if detail.status != 200 {
                return Err(detail.why());
            }
            all.push(detail.body);
        }
        if listed.len() < PER_PAGE {
            return Ok(Rulesets::Read(all));
        }
    }
    Err("GitHub lists more than Spillway reads".into())
}

/// Create a repository for the account, or for `org`.
pub fn create_repository(
    token: &Token,
    org: Option<&str>,
    name: &str,
    private: bool,
) -> Result<Answer, String> {
    let path = org.map_or("/user/repos".into(), |o| format!("/orgs/{o}/repos"));
    // A first commit, so that there is a default branch to work from.
    let body = json!({"name": name, "private": private, "auto_init": true});
    call(&format!("{API}{path}"), Some(token), Some(&body))
}

/// Open the pull request of `head` into `base`, or find the one already there. Its number and
/// title.
pub fn open_pull_request(
    token: &Token,
    repository: &str,
    head: &str,
    base: &str,
    title: &str,
    body: &str,
) -> Result<(u64, String), String> {
    let path = format!("/repos/{repository}/pulls");
    let request = json!({"title": title, "head": head, "base": base, "body": body});
    let answer = call(&format!("{API}{path}"), Some(token), Some(&request))?;
    let found = if answer.status == 422 {
        let owner = repository.split('/').next().unwrap_or_default();
        let head = encoded(head);
        let list = get(token, &format!("{path}?state=open&head={owner}:{head}"))?;
        list.body[0].clone()
    } else {
        answer.body.clone()
    };
    match found["number"].as_u64() {
        Some(number) => Ok((number, plain(found["title"].as_str().unwrap_or(title)))),
        None => Err(answer.why()),
    }
}

/// What GitHub has of a branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OnGithub {
    /// The branch is there. It is often erased once its pull request is merged.
    pub branch: bool,
    /// Of those opened from this branch, the open one, else the last one.
    pub pull_request: Option<PullRequest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub state: PullRequestState,
    /// Its last commit. A branch may have gone on, or its name may be used again, since a merge.
    pub commit: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PullRequestState {
    Draft,
    Open,
    Merged,
    Closed,
}

impl PullRequest {
    /// One item of a list of pull requests: there, `merged_at` tells a merge.
    fn read(found: &Value) -> Option<Self> {
        let state = match found["state"].as_str()? {
            "open" if found["draft"] == true => PullRequestState::Draft,
            "open" => PullRequestState::Open,
            "closed" if found["merged_at"].is_string() => PullRequestState::Merged,
            "closed" => PullRequestState::Closed,
            _ => return None,
        };
        Some(Self {
            number: found["number"].as_u64()?,
            title: plain(found["title"].as_str()?),
            state,
            commit: plain(found["head"]["sha"].as_str()?),
        })
    }

    fn is_open(&self) -> bool {
        matches!(self.state, PullRequestState::Draft | PullRequestState::Open)
    }
}

/// A name of a branch inside an address: it comes from a repository.
fn encoded(name: &str) -> String {
    name.bytes().fold(String::new(), |mut all, b| {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            all.push(char::from(b));
        } else {
            all += &format!("%{b:02X}");
        }
        all
    })
}

/// Ask GitHub for `branch` of `repository` (`owner/name`) and its pull request.
pub fn branch_on_github(token: &Token, repository: &str, branch: &str) -> Result<OnGithub, String> {
    let owner = repository.split('/').next().unwrap_or_default();
    let head = encoded(branch);
    // The most recent first.
    let query = format!("state=all&head={owner}:{head}&per_page={PER_PAGE}");
    let answer = get(token, &format!("/repos/{repository}/pulls?{query}"))?;
    let Some(listed) = answer.body.as_array().filter(|_| answer.status == 200) else {
        return Err(answer.why());
    };
    let mut found: Vec<_> = listed.iter().filter_map(PullRequest::read).collect();
    let chosen = found.iter().position(PullRequest::is_open).unwrap_or(0);
    let pull_request = (chosen < found.len()).then(|| found.swap_remove(chosen));
    // GitHub closes a pull request whose branch is erased.
    if pull_request.as_ref().is_some_and(PullRequest::is_open) {
        return Ok(OnGithub {
            branch: true,
            pull_request,
        });
    }
    Ok(OnGithub {
        branch: branch_commit(token, repository, branch)?.is_some(),
        pull_request,
    })
}

/// The commit GitHub has for a branch; `None` when it does not have the branch.
pub fn branch_commit(
    token: &Token,
    repository: &str,
    branch: &str,
) -> Result<Option<String>, String> {
    let branch = encoded(branch);
    let answer = get(
        token,
        &format!("/repos/{repository}/git/ref/heads/{branch}"),
    )?;
    let commit = answer.body["object"]["sha"].as_str();
    match (answer.status, commit) {
        (200, Some(commit)) => Ok(Some(plain(commit))),
        (404, _) => Ok(None),
        _ => Err(answer.why()),
    }
}

/// `open`, `merged` or `closed`.
pub fn pull_request_state(
    token: &Token,
    repository: &str,
    number: u64,
) -> Result<&'static str, String> {
    let answer = get(token, &format!("/repos/{repository}/pulls/{number}"))?;
    match answer.body["state"].as_str() {
        Some(_) if answer.body["merged"] == true => Ok("merged"),
        Some("open") => Ok("open"),
        Some("closed") => Ok("closed"),
        _ => Err(answer.why()),
    }
}

/// Every item of a paged list, found under `key`.
fn every(token: &Token, path: &str, key: &str) -> Result<Vec<Value>, String> {
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let answer = get(token, &format!("{path}?per_page={PER_PAGE}&page={page}"))?;
        let Some(items) = answer.body[key].as_array().filter(|_| answer.status == 200) else {
            return Err(answer.why());
        };
        all.extend(items.iter().cloned());
        if items.len() < PER_PAGE {
            return Ok(all);
        }
    }
    Err("GitHub lists more than Spillway reads".into())
}

/// What Spillway needs of the app on each account, in the words of GitHub's API.
const NEEDED: [(&str, &str); 3] = [
    ("metadata", "read"),
    ("contents", "read"),
    ("pull_requests", "write"),
];

/// An account the app is installed on.
pub struct Installation {
    id: u64,
    pub account: String,
    /// Where its repositories are chosen.
    pub settings: Option<String>,
    pub suspended: bool,
    /// The name of the app in the addresses of GitHub.
    pub app: Option<String>,
    /// The account is an organisation.
    pub organization: bool,
    /// The app sees every repository of the account.
    pub all_repositories: bool,
    /// The permissions the app lacks there.
    pub missing: Vec<&'static str>,
    /// Whether the app may create repositories there; `None` when GitHub does not say.
    pub creates: Option<bool>,
}

impl Installation {
    fn read(found: &Value) -> Option<Self> {
        let granted = |name: &str| found["permissions"][name].as_str();
        let allows = |name: &str, level: &str| {
            granted(name).is_some_and(|given| given == level || given == "write")
        };
        Some(Self {
            id: found["id"].as_u64()?,
            account: plain(found["account"]["login"].as_str()?),
            settings: found["html_url"]
                .as_str()
                .filter(|u| u.starts_with("https://github.com/"))
                .map(plain),
            suspended: !found["suspended_at"].is_null(),
            app: found["app_slug"].as_str().map(plain),
            organization: found["account"]["type"] == "Organization",
            all_repositories: found["repository_selection"] == "all",
            missing: NEEDED
                .iter()
                .filter(|(name, level)| !allows(name, level))
                .map(|(name, _)| *name)
                .collect(),
            creates: creates(&found["permissions"]),
        })
    }
}

/// GitHub does not document the name under which this permission is listed: only what is there is
/// taken for an answer.
fn creates(permissions: &Value) -> Option<bool> {
    let level = |name: &str| permissions[name].as_str();
    match (level("repository_creation"), level("administration")) {
        (Some("write"), _) | (_, Some("write")) => Some(true),
        (Some(_), _) => Some(false),
        _ => None,
    }
}

/// The installations of the app that the account can reach.
pub fn installations(token: &Token) -> Result<Vec<Installation>, String> {
    Ok(every(token, "/user/installations", "installations")?
        .iter()
        .filter_map(Installation::read)
        .collect())
}

/// The repositories of the installations: those the app has access to, and no other.
pub fn repositories(token: &Token, installations: &[Installation]) -> Result<Vec<Value>, String> {
    let mut all = Vec::new();
    for installation in installations.iter().filter(|i| !i.suspended) {
        let path = format!("/user/installations/{}/repositories", installation.id);
        all.extend(every(token, &path, "repositories")?);
    }
    Ok(all)
}

/// The account the token belongs to.
pub fn login(token: &Token) -> Result<String, String> {
    let answer = get(token, "/user")?;
    match answer.body["login"].as_str() {
        Some(login) if answer.status == 200 => Ok(plain(login)),
        _ if answer.status == 401 => {
            Err(format!("GitHub no longer accepts the link: {LINK_AGAIN}"))
        }
        _ => Err(answer.why()),
    }
}

/// Why the link cannot be verified: GitHub refuses it, does not answer, or something else.
pub fn link_failure(why: String) -> Failure {
    let code = if why.starts_with(UNREACHABLE) {
        "github_unreachable"
    } else if why.ends_with(LINK_AGAIN) {
        "github_link_lost"
    } else {
        return failure(why);
    };
    coded(code, why)
}

/// Any failure of the link: those of the keychain have their codes, as the operator can act on them.
pub fn failure(why: String) -> Failure {
    let code = if why.starts_with(NO_KEYCHAIN) {
        KEYCHAIN_MISSING
    } else if why.starts_with(KEYCHAIN) {
        KEYCHAIN_UNAVAILABLE
    } else {
        "failed"
    };
    coded(code, why)
}

/// Whether the keychain holds a link. Fails when it cannot be reached, or is locked with a link in
/// it. One that would refuse a new link may still answer: see [`keychain_ready`].
pub fn is_linked() -> Result<bool, String> {
    Ok(kept()?.is_some())
}

/// Why a link stopped: a code for the desktop application, a message for both.
#[derive(Debug)]
pub struct Refused {
    pub code: &'static str,
    pub message: String,
}

impl Refused {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<String> for Refused {
    fn from(message: String) -> Self {
        Self::new("failed", message)
    }
}

/// A device flow that was started: the operator types `code` at `page`, then it is polled.
pub struct DeviceFlow {
    client_id: String,
    /// Fetches the token once the code is typed: as secret as it is.
    device: String,
    pub code: String,
    pub page: String,
    /// Seconds to wait before the next poll.
    pub interval: u64,
    deadline: Instant,
}

impl DeviceFlow {
    pub fn start(client_id: &str) -> Result<Self, Refused> {
        // No scope: a GitHub App has its own permissions.
        let asked = call(DEVICE_CODE, None, Some(&json!({"client_id": client_id})))?;
        let field = |name: &str| asked.body[name].as_str();
        let (Some(device), Some(code), Some(page)) = (
            field("device_code"),
            field("user_code"),
            field("verification_uri"),
        ) else {
            if asked.body["error"] == "device_flow_disabled" {
                return Err(Refused::new(
                    "device_flow_disabled",
                    "select 'Enable Device Flow' in the settings of the app",
                ));
            }
            if asked.status == 404 {
                return Err(Refused::new(
                    "unknown_client_id",
                    "GitHub knows no app with this client id",
                ));
            }
            return Err(asked.why().into());
        };
        if !page.starts_with("https://github.com/") {
            return Err("GitHub's answer is not understood".to_string().into());
        }
        let lasts = asked.body["expires_in"].as_u64().unwrap_or(900).min(1800);
        Ok(Self {
            client_id: client_id.into(),
            device: device.into(),
            code: plain(code),
            page: plain(page),
            interval: asked.body["interval"].as_u64().unwrap_or(5).clamp(1, 60),
            deadline: Instant::now() + Duration::from_secs(lasts),
        })
    }

    pub fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }

    /// `None` while GitHub waits for the code or cannot be asked. An error ends the flow.
    pub fn poll(&mut self) -> Result<Option<Session>, Refused> {
        let poll = json!({
            "client_id": self.client_id,
            "device_code": self.device,
            "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
        });
        let answer = match call(ACCESS_TOKEN, None, Some(&poll)) {
            Ok(answer) if answer.status < 500 => answer,
            // GitHub out of reach or in trouble: the code is still good, ask less often.
            _ => {
                self.interval = (self.interval * 2).min(60);
                return Ok(None);
            }
        };
        if answer.body["access_token"].is_string() {
            return Ok(Some(Session::from_answer(&self.client_id, &answer)?));
        }
        match answer.body["error"].as_str() {
            Some("authorization_pending") => Ok(None),
            Some("slow_down") => {
                self.interval = (self.interval + 5).min(60);
                Ok(None)
            }
            Some("access_denied") => Err(Refused::new(
                "link_refused",
                "the link was refused on GitHub",
            )),
            Some("expired_token") => Err(code_expired()),
            _ => Err(answer.why().into()),
        }
    }
}

pub fn code_expired() -> Refused {
    Refused::new("code_expired", format!("the code expired: {LINK_AGAIN}"))
}

/// The device flow at a terminal: the operator types a code on github.com while this waits.
pub fn device_flow(client_id: &str, show: impl Fn(&str, &str)) -> Result<Session, Refused> {
    let mut flow = DeviceFlow::start(client_id)?;
    show(&flow.code, &flow.page);
    while !flow.expired() {
        thread::sleep(Duration::from_secs(flow.interval));
        if let Some(session) = flow.poll()? {
            return Ok(session);
        }
    }
    Err(code_expired())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_never_shown_and_a_value_stays_one_line() {
        let token = Token::new("gho_abc123").unwrap();
        assert_eq!(format!("{token:?}"), "Token(hidden)");
        for bad in ["", "a b", "a\"b", "a\nurl = x"] {
            assert!(Token::new(bad).is_none(), "{bad:?}");
        }
        assert_eq!(quoted("a\"\\\nb"), r#""a\"\\ b""#);
    }

    #[test]
    fn a_pull_request_says_what_became_of_it() {
        let item = |state: &str, draft: bool, merged_at: Value| {
            let found = json!({"number": 7, "title": "A\u{1b}[2J", "state": state, "draft": draft,
                "merged_at": merged_at, "head": {"sha": "abc"}});
            PullRequest::read(&found).unwrap()
        };
        for (state, draft, merged_at, expected) in [
            ("open", true, Value::Null, PullRequestState::Draft),
            ("open", false, Value::Null, PullRequestState::Open),
            (
                "closed",
                false,
                json!("2026-01-01T00:00:00Z"),
                PullRequestState::Merged,
            ),
            ("closed", true, Value::Null, PullRequestState::Closed),
        ] {
            let read = item(state, draft, merged_at);
            assert_eq!((read.state, read.commit.as_str()), (expected, "abc"));
            assert!(!read.title.contains('\u{1b}'));
        }
        assert_eq!(PullRequest::read(&json!({"message": "Not Found"})), None);
    }

    #[test]
    fn a_branch_stays_a_name_in_an_address() {
        assert_eq!(encoded("feat/a-b_c.1"), "feat/a-b_c.1");
        assert_eq!(
            encoded("a&state=open#?%é"),
            "a%26state%3Dopen%23%3F%25%C3%A9"
        );
    }

    #[test]
    fn a_failure_of_the_link_says_whether_to_link_again() {
        for (why, code) in [
            (format!("{UNREACHABLE}: curl: (6)"), "github_unreachable"),
            (
                format!("GitHub no longer accepts the link: {LINK_AGAIN}"),
                "github_link_lost",
            ),
            ("GitHub answered 500".to_string(), "failed"),
            (
                format!("{KEYCHAIN} is locked: the token cannot be read"),
                "keychain_unavailable",
            ),
            (
                format!("{NO_KEYCHAIN}: cannot run secret-tool"),
                "keychain_missing",
            ),
            // The keychain has to work first, but the link is lost all the same.
            (
                format!("{KEYCHAIN} refused to keep the token: {LINK_AGAIN}"),
                "github_link_lost",
            ),
        ] {
            assert_eq!(link_failure(why).code, code);
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_absent_keychain_is_told_from_one_that_refuses() {
        use std::os::unix::process::ExitStatusExt;
        let said = |stderr: &str| {
            let output = Output {
                status: std::process::ExitStatus::from_raw(256),
                stdout: Vec::new(),
                stderr: stderr.into(),
            };
            failure(keychain_failure("refused to keep the token", &output))
        };
        for (stderr, code) in [
            (
                "secret-tool: The name is not activatable\n",
                KEYCHAIN_MISSING,
            ),
            (
                "secret-tool: The name org.freedesktop.secrets was not provided by any .service files",
                KEYCHAIN_MISSING,
            ),
            (
                "warning of a library\nsecret-tool: Cannot create an item in a locked collection",
                KEYCHAIN_UNAVAILABLE,
            ),
            ("", KEYCHAIN_UNAVAILABLE),
        ] {
            assert_eq!(said(stderr).code, code, "{stderr}");
        }
        let locked = said("a warning\nsecret-tool: a locked collection").message;
        assert!(locked.ends_with("refused to keep the token: a locked collection"));
    }

    #[test]
    fn an_installation_says_what_the_app_lacks() {
        let read = |permissions: Value| {
            let found = json!({"id": 1, "account": {"login": "octo"}, "app_slug": "my-app",
                "repository_selection": "selected", "suspended_at": null,
                "html_url": "https://github.com/settings/installations/1",
                "permissions": permissions});
            Installation::read(&found).unwrap()
        };
        let full = read(json!({"metadata": "read", "contents": "write",
            "pull_requests": "write", "repository_creation": "write"}));
        assert!(full.missing.is_empty() && full.creates == Some(true) && !full.all_repositories);
        assert_eq!(full.app.as_deref(), Some("my-app"));
        let less = read(json!({"metadata": "read", "pull_requests": "read"}));
        assert_eq!(less.missing, ["contents", "pull_requests"]);
        assert!(less.creates.is_none());
    }

    #[test]
    fn a_permission_that_is_not_listed_is_not_taken_for_a_refusal() {
        for (permissions, expected) in [
            (json!({"repository_creation": "write"}), Some(true)),
            (json!({"administration": "write"}), Some(true)),
            (json!({"repository_creation": "read"}), Some(false)),
            (json!({"contents": "read", "administration": "read"}), None),
            (Value::Null, None),
        ] {
            assert_eq!(creates(&permissions), expected, "{permissions}");
        }
    }

    #[test]
    fn a_session_is_read_back_and_anything_else_is_refused() {
        let kept = "app1:Iv1.abc:42:ghu_a:ghr_b";
        let session = Session::parse(kept).unwrap();
        assert_eq!(session.text(), kept);
        assert!(!session.fresh());
        for bad in [
            "gho_abc123",
            "app1:Iv1.abc:soon:ghu_a:ghr_b",
            "app1:a b:42:ghu_a:ghr_b",
            "app1:Iv1.abc:42:ghu_a",
            "app1:Iv1.abc:42:ghu_a:ghr_b:more",
        ] {
            assert!(Session::parse(bad).is_none(), "{bad}");
        }
    }
}
