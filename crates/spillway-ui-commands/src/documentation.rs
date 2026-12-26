//! The online documentation, opened in the browser. The view names a page: the address of the site
//! is here only.

use crate::error::CommandError;
use crate::{app::App, fleet::Fleet};

/// Where `.github/workflows/docs.yml` publishes `docs/`.
const SITE: &str = "https://julien-lachaux.github.io/Spillway";
const MAX_BYTES: usize = 128;

/// The address of a page (`guide/start`) in a language, at one of its headings if there is one.
fn address(language: &str, page: &str, part: Option<&str>) -> Option<String> {
    let name = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !["en", "fr"].contains(&language) || page.len() > MAX_BYTES || !page.split('/').all(name) {
        return None;
    }
    let mut url = format!("{SITE}/{language}/{page}.html");
    if let Some(part) = part {
        // As mdBook makes them from the headings, accents included.
        let anchor = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
        if part.is_empty() || part.len() > MAX_BYTES || !part.chars().all(anchor) {
            return None;
        }
        url.push('#');
        for byte in part.bytes() {
            if byte.is_ascii() {
                url.push(char::from(byte));
            } else {
                url.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    Some(url)
}

impl<F: Fleet> App<F> {
    pub(crate) fn documentation_open(
        &self,
        language: &str,
        page: &str,
        part: Option<&str>,
    ) -> Result<(), CommandError> {
        let url = address(language, page, part).ok_or_else(|| {
            CommandError::new("invalid_request", "not a page of the documentation")
        })?;
        self.fleet
            .open_url(&url)
            .map_err(|why| CommandError::new("failed", why))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::open::is_web_address;

    #[test]
    fn a_page_and_its_heading_make_a_plain_web_address() {
        for (language, page, part, end) in [
            ("en", "install", None, "/en/install.html"),
            (
                "en",
                "guide/start",
                Some("before-you-start"),
                "/en/guide/start.html#before-you-start",
            ),
            (
                "fr",
                "install",
                Some("mise-à-jour"),
                "/fr/install.html#mise-%C3%A0-jour",
            ),
        ] {
            let url = address(language, page, part).unwrap();
            assert_eq!(url, format!("{SITE}{end}"));
            assert!(is_web_address(&url), "{url}");
        }
    }

    #[test]
    fn nothing_else_leaves_the_site() {
        for (language, page, part) in [
            ("de", "install", None),
            ("../en", "install", None),
            ("en", "", None),
            ("en", "../index", None),
            ("en", "/install", None),
            ("en", "guide//start", None),
            ("en", "https://example.com", None),
            ("en", "install?x", None),
            ("en", "install", Some("")),
            ("en", "install", Some("a b")),
            ("en", "install", Some("a\"b")),
        ] {
            assert_eq!(
                address(language, page, part),
                None,
                "{language} {page} {part:?}"
            );
        }
        assert_eq!(address("en", &"a".repeat(200), None), None);
    }
}
