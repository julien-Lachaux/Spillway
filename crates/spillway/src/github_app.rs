//! The operator's own GitHub App. Spillway ships none: the owner of an app shared by every user
//! could reach their repositories. Its client id, not a secret, is kept in `github.toml`, next to
//! the list of environments.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::Deserialize;
use spillway_routing::plain;

use crate::environments::{self, write_private};
use crate::failure::{failed, usage, Failure};
use crate::github::is_client_id;

/// The variable holding a client id: it wins over the saved one.
pub const VARIABLE: &str = "SPILLWAY_GITHUB_CLIENT_ID";
/// The apps of the account: from there, each one's settings and 'Install App'. The address of the
/// installation page needs the name of the app, which its client id does not give.
pub const APPS: &str = "https://github.com/settings/apps";
/// Where the code of a link is typed.
pub const DEVICE: &str = "https://github.com/login/device";
/// GitHub's form for a new app, filled in with what Spillway needs. The form has no parameter for
/// the device flow.
pub const NEW_APP: &str = "https://github.com/settings/apps/new\
    ?url=https://github.com/julien-Lachaux/Spillway&public=false&webhook_active=false\
    &contents=read&pull_requests=write&repository_creation=write";
/// [`NEW_APP`] with a name filled in too. It must be unique on GitHub: `seed` makes it so. The
/// operator can change it there.
pub fn new_app(seed: u32) -> String {
    format!("{NEW_APP}&name=spillway-{seed:08x}")
}

const FILE: &str = "github.toml";
const MAX_BYTES: u64 = 4 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    client_id: String,
}

/// The app in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub client_id: String,
    /// It comes from [`VARIABLE`]: saving another one changes nothing while it is set.
    pub from_variable: bool,
}

/// The saved client id, if any.
fn saved(folder: &Path) -> Result<Option<String>, String> {
    let path = folder.join(FILE);
    let shown = plain(&path.display().to_string());
    // Checked before opening: opening a named pipe would block.
    let meta = match fs::metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {shown}: {e}")),
    };
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(format!("{shown} is not a file of a reasonable size"));
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {shown}: {e}"))?;
    let file: File =
        toml::from_str(&text).map_err(|e| format!("{shown} is refused: {}", plain(e.message())))?;
    if !is_client_id(&file.client_id) {
        return Err(format!("{shown} is refused: malformed client_id"));
    }
    Ok(Some(file.client_id))
}

/// The variable, else the saved one. An empty variable is an unset one; a malformed value is
/// refused, never replaced by the next.
fn choose(folder: &Path, variable: Option<String>) -> Result<Option<Chosen>, Failure> {
    if let Some(client_id) = variable.filter(|id| !id.is_empty()) {
        if !is_client_id(&client_id) {
            return Err(usage(format!("{VARIABLE} is not a client id")));
        }
        return Ok(Some(Chosen {
            client_id,
            from_variable: true,
        }));
    }
    let chosen = saved(folder).map_err(failed)?.map(|client_id| Chosen {
        client_id,
        from_variable: false,
    });
    Ok(chosen)
}

pub fn chosen(folder: &Path) -> Result<Option<Chosen>, Failure> {
    choose(folder, std::env::var(VARIABLE).ok())
}

pub fn check(client_id: &str) -> Result<(), Failure> {
    if is_client_id(client_id) {
        Ok(())
    } else {
        Err(usage(
            "this is not a client id: copy the 'Client ID' of the app's page",
        ))
    }
}

pub fn save(folder: &Path, client_id: &str) -> Result<(), Failure> {
    check(client_id)?;
    // A client id has no character to escape.
    let text = format!(
        "# Your GitHub App. Written by 'spillway github app'.\nclient_id = \"{client_id}\"\n"
    );
    write_private(&folder.join(FILE), &text).map_err(failed)
}

/// The app to link through: the one given, else the one in use.
pub fn to_link(given: Option<&str>) -> Result<String, Failure> {
    if let Some(client_id) = given {
        check(client_id)?;
        return Ok(client_id.into());
    }
    let folder = environments::folder().map_err(failed)?;
    chosen(&folder)?.map(|app| app.client_id).ok_or_else(|| {
        usage(format!(
            "no GitHub App is set on this workstation.\n{}",
            how_to_create()
        ))
    })
}

/// What to do on GitHub, once.
pub fn how_to_create() -> String {
    format!(
        "Create your own GitHub App, once. It is yours alone: nobody else gets access to your \
         repositories.\n\
         1. Open {NEW_APP}\n\
         2. Give it a name, select 'Enable Device Flow', keep 'Expire user authorization \
         tokens' selected, then create it.\n\
         3. 'Install App', on the repositories you choose.\n\
         4. Save its Client ID (page 'General', not the App ID):\n   \
         spillway github app --client-id <client id>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saved_client_id_is_read_back_and_the_variable_wins() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("spillway");
        let app = |client_id: &str, from_variable| {
            Some(Chosen {
                client_id: client_id.into(),
                from_variable,
            })
        };
        let choose = |variable: Option<&str>| choose(&folder, variable.map(String::from));
        assert_eq!(choose(None).unwrap(), None);
        save(&folder, "Iv1.saved").unwrap();
        assert_eq!(choose(None).unwrap(), app("Iv1.saved", false));
        assert_eq!(choose(Some("")).unwrap(), app("Iv1.saved", false));
        assert_eq!(choose(Some("Iv1.other")).unwrap(), app("Iv1.other", true));
        // Malformed: refused, never replaced by the saved one.
        assert_eq!(choose(Some("a b")).unwrap_err().code, "invalid_request");
        save(&folder, "Iv1.new").unwrap();
        assert_eq!(choose(None).unwrap(), app("Iv1.new", false));
    }

    #[test]
    fn a_malformed_client_id_is_neither_saved_nor_read() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["", "a b", "a\"b", "a\nb", &"a".repeat(101)] {
            assert!(save(dir.path(), bad).is_err(), "{bad:?}");
        }
        assert!(!dir.path().join(FILE).exists());
        for bad in ["client_id = \"a b\"", "client_id = 3", "", "other = \"x\""] {
            fs::write(dir.path().join(FILE), bad).unwrap();
            assert!(saved(dir.path()).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_form_asks_for_no_administration_and_stays_private() {
        assert!(NEW_APP.starts_with("https://github.com/settings/apps/new?"));
        assert!(!NEW_APP.contains("administration") && !NEW_APP.contains(' '));
        assert!(NEW_APP.contains("public=false") && NEW_APP.contains("webhook_active=false"));
        // GitHub accepts 34 characters at most.
        assert!(new_app(7).ends_with("&name=spillway-00000007"));
    }
}
