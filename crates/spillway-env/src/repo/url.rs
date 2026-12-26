//! Repository URLs of the supported forges, and the names derived from them. A URL is untrusted:
//! only characters the forges allow in paths are kept.

use spillway_common::envelope::{ContractError, ErrorCode};

/// Longest URL read.
const MAX_URL_LEN: usize = 512;
/// The alias names files: it must stay a file name.
const MAX_PATH_LEN: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forge {
    Github,
    Gitlab,
}

impl Forge {
    pub const ALL: [Self; 2] = [Self::Github, Self::Gitlab];

    pub fn host(self) -> &'static str {
        match self {
            Self::Github => "github.com",
            Self::Gitlab => "gitlab.com",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Gitlab => "gitlab",
        }
    }
}

/// One repository of a forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub forge: Forge,
    /// `<owner>/<repo>`, with GitLab subgroups, without `.git`.
    pub path: String,
}

impl Source {
    pub fn parse(url: &str) -> Result<Self, ContractError> {
        parse(url).ok_or_else(|| {
            ContractError::new(
                ErrorCode::UnsupportedUrl,
                "unsupported URL: expected a github.com or gitlab.com repository, owner/repo",
            )
        })
    }

    /// SSH host alias, one per repository: `github-jane-doe-mywebsitev3`.
    pub fn alias(&self) -> String {
        let mut alias = self.forge.name().to_string();
        for part in self.path.split(|c: char| !c.is_ascii_alphanumeric()) {
            if !part.is_empty() {
                alias.push('-');
                alias.push_str(&part.to_ascii_lowercase());
            }
        }
        alias
    }

    /// The remote URL of a clone.
    pub fn remote_url(&self) -> String {
        format!("git@{}:{}.git", self.alias(), self.path)
    }

    /// Without a user or a token.
    pub fn web_url(&self) -> String {
        format!("https://{}/{}", self.forge.host(), self.path)
    }

    /// The page of the forge where a deploy key is added.
    pub fn deploy_key_page(&self) -> String {
        let (host, path) = (self.forge.host(), &self.path);
        match self.forge {
            Forge::Github => format!("https://{host}/{path}/settings/keys/new"),
            Forge::Gitlab => {
                format!("https://{host}/{path}/-/settings/repository#js-deploy-keys-settings")
            }
        }
    }

    /// The folder name of the project: the last part of the path.
    pub fn project(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    /// Whether both name the same repository: the forges ignore case.
    pub fn same(&self, other: &Self) -> bool {
        self.forge == other.forge && self.path.eq_ignore_ascii_case(&other.path)
    }

    /// From the remote URL of a clone made with [`Source::remote_url`]. Anything else is `None`:
    /// the alias names a key file, so it must be the one of the path.
    pub fn from_remote_url(url: &str) -> Option<Self> {
        let (alias, path) = url.strip_prefix("git@")?.split_once(':')?;
        let forge = Forge::ALL
            .into_iter()
            .find(|f| alias.split('-').next() == Some(f.name()))?;
        let source = checked(forge, path.strip_suffix(".git")?)?;
        (source.alias() == alias).then_some(source)
    }
}

/// The repository a remote URL names, in one form for SSH and HTTPS: `github.com/owner/repo`. No
/// user, no token, no port, which differs from one protocol to the other, and no case, which the
/// forges ignore. `None` for a local path, and for an SSH alias other than Spillway's: it means
/// nothing on another machine.
pub fn identity(url: &str) -> Option<String> {
    if let Some(source) = Source::from_remote_url(url) {
        return identity(&source.web_url());
    }
    if url.len() > MAX_URL_LEN {
        return None;
    }
    let (authority, path) = match url.split_once("://") {
        Some(("https" | "http" | "ssh" | "git", rest)) => rest.split_once('/')?,
        Some(_) => return None,
        None => url.split_once(':')?,
    };
    let host = authority.rsplit('@').next()?;
    let host = match host.split_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => host,
        Some(_) => return None,
        None => host,
    };
    let named = |text: &str, others: &str| {
        text.chars()
            .all(|c| c.is_ascii_alphanumeric() || others.contains(c))
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let fine = host.contains('.')
        && host.starts_with(|c: char| c.is_ascii_alphanumeric())
        && named(host, ".-")
        && !path.contains("..")
        && path.split('/').all(|part| !part.is_empty())
        && named(path, "/._~+-");
    let identity = format!("{host}/{path}").to_ascii_lowercase();
    (fine && identity.len() <= MAX_PATH_LEN).then_some(identity)
}

fn parse(url: &str) -> Option<Source> {
    if url.len() > MAX_URL_LEN {
        return None;
    }
    let (host, path) = if let Some(rest) = url.strip_prefix("https://") {
        rest.split_once('/')?
    } else if let Some(rest) = url.strip_prefix("ssh://git@") {
        rest.split_once('/')?
    } else {
        url.strip_prefix("git@")?.split_once(':')?
    };
    let forge = Forge::ALL.into_iter().find(|f| f.host() == host)?;
    let path = path.strip_suffix('/').unwrap_or(path);
    checked(forge, path.strip_suffix(".git").unwrap_or(path))
}

fn checked(forge: Forge, path: &str) -> Option<Source> {
    let parts: Vec<_> = path.split('/').collect();
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    let fine = path.len() <= MAX_PATH_LEN
        && !path.contains("..")
        && parts.len() >= 2
        // No subgroups on GitHub.
        && (forge == Forge::Gitlab || parts.len() == 2)
        && parts
            .iter()
            .all(|p| !p.is_empty() && !matches!(*p, "." | ".git") && p.chars().all(plain));
    fine.then(|| Source {
        forge,
        path: path.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(url: &str) -> (&'static str, String) {
        let source = Source::parse(url).unwrap();
        (source.forge.host(), source.path)
    }

    #[test]
    fn one_repository_has_one_identity() {
        for url in [
            "git@github-jane-doe-shop:Jane-Doe/Shop.git",
            "git@github.com:jane-doe/shop.git",
            "ssh://git@github.com/jane-doe/shop",
            "ssh://git@github.com:22/jane-doe/shop.git",
            "https://github.com/jane-doe/shop",
            "https://GitHub.com/jane-doe/shop.git/",
            "https://jane:s3cret@github.com/jane-doe/shop.git",
        ] {
            assert_eq!(
                identity(url).as_deref(),
                Some("github.com/jane-doe/shop"),
                "{url}"
            );
        }
        for url in [
            "git@forge.example.com:team/tools/shop.git",
            "https://forge.example.com:8443/team/tools/shop",
        ] {
            assert_eq!(
                identity(url).as_deref(),
                Some("forge.example.com/team/tools/shop"),
                "{url}"
            );
        }
        let long = format!("https://github.com/jane/{}", "a".repeat(200));
        for url in [
            "",
            "/srv/git/shop.git",
            "../shop",
            "file:///srv/git/shop.git",
            "git@work:jane/shop.git",
            "https://github.com",
            "https://github.com/",
            "https://github.com/jane/../shop",
            "https://github.com/jane//shop",
            "https://github.com/jane/sh op",
            "https://jane:s3/cret@github.com/jane/shop",
            "https://-x.example.com/jane/shop",
            &long,
        ] {
            assert_eq!(identity(url), None, "{url}");
        }
    }

    #[test]
    fn the_url_forms_of_both_forges() {
        for (url, host, path) in [
            (
                "https://github.com/jane/myWebsiteV3",
                "github.com",
                "jane/myWebsiteV3",
            ),
            (
                "https://github.com/jane/site.git/",
                "github.com",
                "jane/site",
            ),
            ("git@github.com:jane/site.git", "github.com", "jane/site"),
            (
                "git@gitlab.com:group/sub/project.git",
                "gitlab.com",
                "group/sub/project",
            ),
            (
                "ssh://git@gitlab.com/group/project.git",
                "gitlab.com",
                "group/project",
            ),
            (
                "git@github.com:jane-Doe/my_Website_V3.git",
                "github.com",
                "jane-Doe/my_Website_V3",
            ),
        ] {
            assert_eq!(parsed(url), (host, path.to_string()), "{url}");
        }
    }

    #[test]
    fn everything_else_is_unsupported() {
        for url in [
            "",
            "https://bitbucket.org/a/b",
            "https://github.com/onlyrepo",
            "https://github.com/a/b/c",
            "https://github.com/a/../../etc",
            "https://github.com/a/b;rm -rf ~",
            "https://github.com/a//b",
            "https://github.com/a/.",
            "https://github.com/a/.git.git",
            "https://user@github.com/a/b",
            "file:///etc/passwd",
            "ext::sh -c id",
            "--upload-pack=id",
            "git@github.com:a/b\nHost *",
        ] {
            let error = Source::parse(url).unwrap_err();
            assert_eq!(error.code, ErrorCode::UnsupportedUrl, "{url:?}");
        }
        let long = format!("https://github.com/a/{}", "b".repeat(MAX_PATH_LEN));
        assert!(Source::parse(&long).is_err());
    }

    #[test]
    fn the_alias_and_the_project_name() {
        let alias = |url: &str| Source::parse(url).unwrap().alias();
        assert_eq!(
            alias("git@github.com:Jane-Doe/myWebsiteV3"),
            "github-jane-doe-mywebsitev3"
        );
        assert_eq!(
            alias("git@github.com:jane-Doe/my_Website_V3"),
            "github-jane-doe-my-website-v3"
        );
        assert_eq!(
            alias("git@gitlab.com:Group/Sub.Team/my_project"),
            "gitlab-group-sub-team-my-project"
        );
        assert_ne!(
            alias("git@github.com:a/b"),
            alias("git@gitlab.com:a/b"),
            "one forge does not take the key of the other"
        );
        for (url, name) in [
            ("git@github.com:owner/my_site.git", "my_site"),
            ("git@gitlab.com:group/sub/my_site.git", "my_site"),
            ("https://github.com/owner/repo/", "repo"),
            ("git@github.com:owner/My_Site-2", "My_Site-2"),
        ] {
            assert_eq!(Source::parse(url).unwrap().project(), name);
        }
    }

    #[test]
    fn the_page_where_a_key_is_added() {
        let page = |url: &str| Source::parse(url).unwrap().deploy_key_page();
        assert_eq!(
            page("git@github.com:a/b"),
            "https://github.com/a/b/settings/keys/new"
        );
        assert_eq!(
            page("git@gitlab.com:g/s/p"),
            "https://gitlab.com/g/s/p/-/settings/repository#js-deploy-keys-settings"
        );
    }

    #[test]
    fn a_remote_url_is_read_back_only_with_its_own_alias() {
        let source = Source::parse("https://gitlab.com/g/s/p").unwrap();
        assert_eq!(source.remote_url(), "git@gitlab-g-s-p:g/s/p.git");
        assert_eq!(Source::from_remote_url(&source.remote_url()), Some(source));
        for url in [
            "git@github.com:a/b.git",
            "git@github-other:a/b.git",
            "git@../../x:a/b.git",
            "https://github.com/a/b",
        ] {
            assert_eq!(Source::from_remote_url(url), None, "{url}");
        }
    }
}
