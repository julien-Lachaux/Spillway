//! The GitHub API, from the workstation only, through the system's `curl`, and the token in the
//! system keychain. The token goes to `curl` and to the keychain on their standard input: never
//! in an argument, a variable of another program, a log or an error.

use std::fmt;
use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};
use spillway_routing::plain;

const API: &str = "https://api.github.com";
const DEVICE_CODE: &str = "https://github.com/login/device/code";
const ACCESS_TOKEN: &str = "https://github.com/login/oauth/access_token";
/// Create and read repositories, and list the organisations.
const SCOPES: &str = "repo read:org";
const KEYCHAIN_SERVICE: &str = "spillway";
const KEYCHAIN_ACCOUNT: &str = "github";
const MAX_TOKEN_CHARS: usize = 255;
const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;
const MAX_MESSAGE_CHARS: usize = 200;
const PASSED_TO_CURL: [&str; 8] = [
    "PATH",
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

fn keychain(action: &str, token: Option<&Token>) -> Result<Output, String> {
    let secret = token.map_or("", |t| t.0.as_str());
    let (service, account) = (KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT);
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
        return Err("no system keychain is supported on this system yet".into());
    }
    let mut command = Command::new("secret-tool");
    command.arg(action);
    if action == "store" {
        command.arg("--label=Spillway GitHub token");
    }
    command.args(["service", service, "account", account]);
    run(&mut command, secret)
        .map_err(|why| format!("{why} (the system keychain needs 'secret-tool', from libsecret)"))
}

pub fn store(token: &Token) -> Result<(), String> {
    if keychain("store", Some(token))?.status.success() {
        Ok(())
    } else {
        Err("the system keychain refused to keep the token".into())
    }
}

/// `None`: this workstation is not linked.
pub fn stored() -> Result<Option<Token>, String> {
    let output = keychain("lookup", None)?;
    Ok(output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())
        .flatten()
        .and_then(|text| Token::new(text.trim())))
}

pub fn linked() -> Result<Token, String> {
    stored()?.ok_or_else(|| "not linked to GitHub: run 'spillway github link'".into())
}

/// Erase the token. Nothing stored is not an error.
pub fn forget() -> Result<(), String> {
    let cleared = keychain("clear", None)?;
    // A keychain that cannot be reached says so; `security` uses 44 for "nothing stored".
    if !cleared.status.success() && !cleared.stderr.is_empty() && cleared.status.code() != Some(44)
    {
        return Err("the system keychain cannot be reached: the token is not erased".into());
    }
    match stored()? {
        None => Ok(()),
        Some(_) => Err("the system keychain did not erase the token".into()),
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

/// One call. The whole request, token included, is a configuration read by `curl` on its input.
fn call(url: &str, token: Option<&Token>, body: Option<&Value>) -> Result<Answer, String> {
    let mut config = format!(
        "url = {}\nheader = \"Accept: {}\"\n",
        quoted(url),
        if url.starts_with(API) {
            "application/vnd.github+json"
        } else {
            "application/json"
        }
    );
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
        return Err(format!("cannot reach GitHub: {}", plain(&why)));
    }
    let unreadable = || "GitHub's answer is not understood".to_string();
    if output.stdout.len() > MAX_ANSWER_BYTES {
        return Err("GitHub's answer is too large".into());
    }
    let text = String::from_utf8(output.stdout).map_err(|_| unreadable())?;
    let (body, status) = text.rsplit_once('\n').ok_or_else(unreadable)?;
    Ok(Answer {
        status: status.trim().parse().map_err(|_| unreadable())?,
        body: serde_json::from_str(body).unwrap_or(Value::Null),
    })
}

pub fn get(token: &Token, path: &str) -> Result<Answer, String> {
    call(&format!("{API}{path}"), Some(token), None)
}

pub fn post(token: &Token, path: &str, body: &Value) -> Result<Answer, String> {
    call(&format!("{API}{path}"), Some(token), Some(body))
}

/// The account the token belongs to.
pub fn login(token: &Token) -> Result<String, String> {
    let answer = get(token, "/user")?;
    match answer.body["login"].as_str() {
        Some(login) if answer.status == 200 => Ok(plain(login)),
        _ if answer.status == 401 => {
            Err("GitHub no longer accepts the link: run 'spillway github link' again".into())
        }
        _ => Err(answer.why()),
    }
}

/// The device flow: the operator types a code on github.com while this waits.
pub fn device_flow(client_id: &str, show: impl Fn(&str, &str)) -> Result<Token, String> {
    let asked = call(
        DEVICE_CODE,
        None,
        Some(&json!({"client_id": client_id, "scope": SCOPES})),
    )?;
    let field = |name: &str| asked.body[name].as_str();
    let (Some(device), Some(code), Some(page)) = (
        field("device_code"),
        field("user_code"),
        field("verification_uri"),
    ) else {
        return Err(asked.why());
    };
    if !page.starts_with("https://github.com/") {
        return Err("GitHub's answer is not understood".into());
    }
    show(&plain(code), &plain(page));
    let mut interval = asked.body["interval"].as_u64().unwrap_or(5).clamp(1, 60);
    let mut left = asked.body["expires_in"].as_u64().unwrap_or(900).min(1800);
    let poll = json!({
        "client_id": client_id,
        "device_code": device,
        "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
    });
    while left > 0 {
        thread::sleep(Duration::from_secs(interval));
        left = left.saturating_sub(interval);
        let answer = call(ACCESS_TOKEN, None, Some(&poll))?;
        if let Some(token) = answer.body["access_token"].as_str() {
            return Token::new(token).ok_or_else(|| "GitHub's answer is not understood".into());
        }
        match answer.body["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval = (interval + 5).min(60),
            Some("access_denied") => return Err("the link was refused on GitHub".into()),
            Some("expired_token") => break,
            _ => return Err(answer.why()),
        }
    }
    Err("the code expired: run 'spillway github link' again".into())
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
}
