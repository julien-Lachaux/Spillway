//! The operator's list of reachable domain names, `egress.toml` beside the settings file:
//!
//! ```toml
//! domains = ["api.example.com", "*.docs.example.com"]
//! ```
//!
//! A name allows itself only; `*.` before it adds all its subdomains, whatever their depth.

use std::net::IpAddr;

use serde::Deserialize;

const MAX_FILE_BYTES: usize = 64 * 1024;
const MAX_DOMAINS: usize = 500;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    domains: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Domain {
    name: String,
    subdomains: bool,
}

/// Empty: nothing is reachable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Domains(Vec<Domain>);

/// A host name in the form names are compared, or `None` when it is not one: an address is never a
/// domain name, in any of the notations a resolver accepts (`127.1`, `0x7f000001`).
pub fn host_name(text: &str) -> Option<String> {
    let name = text.strip_suffix('.').unwrap_or(text).to_ascii_lowercase();
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
    };
    let labels: Vec<&str> = name.split('.').collect();
    let last = labels.last()?;
    let ok = name.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|l| label(l))
        // No top-level domain starts with a digit.
        && last.starts_with(|c: char| c.is_ascii_lowercase())
        && name.parse::<IpAddr>().is_err();
    ok.then_some(name)
}

impl Domains {
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > MAX_FILE_BYTES {
            return Err("above 64 KiB".into());
        }
        // The parser's message may quote the file: only the fact is reported.
        let file: File = toml::from_str(text)
            .map_err(|_| "not the expected TOML: domains = [\"api.example.com\"]".to_string())?;
        if file.domains.len() > MAX_DOMAINS {
            return Err(format!("more than {MAX_DOMAINS} domains"));
        }
        file.domains
            .iter()
            .enumerate()
            .map(|(at, entry)| {
                let (name, subdomains) = match entry.strip_prefix("*.") {
                    Some(name) => (name, true),
                    None => (entry.as_str(), false),
                };
                host_name(name)
                    .map(|name| Domain { name, subdomains })
                    .ok_or_else(|| {
                        format!(
                            "domain {} is not a name of two labels at least, such as \
                             api.example.com or *.example.com",
                            at + 1
                        )
                    })
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }

    /// `host` as [`host_name`] gives it.
    pub fn allow(&self, host: &str) -> bool {
        self.0.iter().any(|domain| {
            host == domain.name
                || (domain.subdomains
                    && host
                        .strip_suffix(&domain.name)
                        .is_some_and(|rest| rest.ends_with('.')))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_allows_itself_and_a_star_its_subdomains() {
        let domains =
            Domains::parse("domains = [\"api.example.com\", \"*.Docs.example.org.\"]").unwrap();
        for host in [
            "api.example.com",
            "docs.example.org",
            "a.b.docs.example.org",
        ] {
            assert!(domains.allow(host), "{host}");
        }
        for host in [
            "example.com",
            "x.api.example.com",
            "notapi.example.com",
            "api.example.com.evil.net",
            "evildocs.example.org",
            "example.org",
            "",
        ] {
            assert!(!domains.allow(host), "{host}");
        }
    }

    #[test]
    fn nothing_is_reachable_without_a_list() {
        for text in ["", "domains = []"] {
            assert_eq!(Domains::parse(text), Ok(Domains::default()));
        }
        assert!(!Domains::default().allow("example.com"));
    }

    #[test]
    fn a_wrong_list_is_refused_as_a_whole() {
        for entry in [
            "*",
            "*.com",
            "com",
            "a.*.com",
            "**.example.com",
            ".example.com",
            "127.0.0.1",
            "https://example.com",
            "example.com/path",
            "example.com:443",
            "exa mple.com",
            "[::1]",
            "",
            "-a.example.com",
        ] {
            let text = format!("domains = [\"good.example.com\", \"{entry}\"]");
            let error = Domains::parse(&text).unwrap_err();
            assert!(error.starts_with("domain 2"), "{entry}: {error}");
        }
        for text in ["domains = 3", "domain = [\"a.example.com\"]", "not toml ["] {
            assert!(Domains::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn an_address_is_never_a_name() {
        for text in [
            "127.0.0.1",
            "127.1",
            "2130706433",
            "0x7f.0.0.1",
            "0x7f000001",
            "::1",
            "[::1]",
            "localhost",
            "a..b",
            "a.example.com\r\nx",
        ] {
            assert_eq!(host_name(text), None, "{text}");
        }
        assert_eq!(host_name("API.Example.COM.").unwrap(), "api.example.com");
    }
}
