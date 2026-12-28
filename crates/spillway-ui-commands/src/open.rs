//! Opening an address in the browser of the workstation: the URL of a workspace, or a link of the
//! view. It may come from an environment or a repository: it is checked, then given to one program
//! as one argument, never to a shell.

use std::process::{Command, Stdio};
use std::thread;

const MAX_URL_BYTES: usize = 2048;

/// A plain web address: `http` or `https`, a host, printable ASCII without quoting characters,
/// and no user part that would hide the host.
pub(crate) fn is_web_address(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    url.len() <= MAX_URL_BYTES
        && url
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"\"'<>\\^`{|}".contains(&b))
        && !authority.is_empty()
        && !authority.contains('@')
}

/// A link followed in the view, which opens in the browser and never in the application.
pub fn follow_link(url: &str) -> Result<(), String> {
    follow(url, in_browser)
}

fn follow(url: &str, open: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    if !is_web_address(url) {
        return Err("not a plain web address".into());
    }
    open(url)
}

/// Hand a checked address to the desktop. Not waited for: an opener may stay as long as the
/// browser it started.
pub(crate) fn in_browser(url: &str) -> Result<(), String> {
    let (program, before): (&str, &[&str]) = if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else if cfg!(target_os = "macos") {
        ("open", &[])
    } else {
        ("xdg-open", &[])
    };
    let mut child = Command::new(program)
        .args(before)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_web_address_is_opened() {
        for good in [
            "https://demo.dev.example.com",
            "http://demo.localhost:8880/a?b=1&c=%20#d",
        ] {
            assert!(is_web_address(good), "{good}");
        }
        for bad in [
            "",
            "https://",
            "https:///path",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "-https://a",
            "HTTPS://a",
            "https://a b",
            "https://a\n",
            "https://a\"",
            "https://a\\b",
            "https://user@example.com",
            "https://é.example.com",
        ] {
            assert!(!is_web_address(bad), "{bad:?}");
        }
        assert!(!is_web_address(&format!("https://{}", "a".repeat(3000))));
    }

    #[test]
    fn a_link_is_checked_before_the_browser_has_it() {
        let mut opened = Vec::new();
        for url in [
            "https://demo.dev.example.com/",
            "file:///etc/passwd",
            "https://github.com@other.example/",
        ] {
            let _ = follow(url, |url| {
                opened.push(url.to_string());
                Ok(())
            });
        }
        assert_eq!(opened, ["https://demo.dev.example.com/"]);
        assert!(follow("javascript:alert(1)", |_| Ok(())).is_err());
        assert!(follow("https://a.example/", |_| Err("no browser".into())).is_err());
    }
}
