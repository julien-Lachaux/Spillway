//! What only the operator decides, on an environment whose agents run under another account: a
//! folder of the operator account, that the agents' account reads and cannot write. Root makes it
//! (`spillway-env setup`). Anything unexpected about it is refused, never worked around.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// From `/`. Its parents belong to root.
pub const OPERATOR_DIR: &str = "var/lib/spillway/operator";
const LOCK: &str = "lock";

/// Root's settings: there on a remote environment, and only there.
const SETTINGS: &str = "etc/spillway/environment.conf";
/// The setting that names the Unix account of the operator, apart from the agents'.
pub const OPERATOR_USER: &str = "SPILLWAY_OPERATOR_USER";
pub const DEFAULT_OPERATOR_USER: &str = "spillway-operator";

/// An account of the machine, as `/etc/passwd` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub uid: u32,
    pub gid: u32,
    pub home: PathBuf,
}

/// The account of this name in the text of `/etc/passwd`; never root.
pub fn account(passwd: &str, name: &str) -> Option<Account> {
    let fields: Vec<&str> = passwd
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .find(|f| f.len() == 7 && f[0] == name)?;
    let account = Account {
        uid: fields[2].parse().ok()?,
        gid: fields[3].parse().ok()?,
        home: PathBuf::from(fields[5]),
    };
    (account.uid != 0 && account.home.is_absolute()).then_some(account)
}

pub fn is_account_name(value: &str) -> bool {
    let first = value.bytes().next();
    value.len() <= 31
        && first.is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
        && value
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// Also true when the file cannot be looked at: its folder may be closed to this account.
pub fn may_exist(file: &Path) -> bool {
    match fs::metadata(file) {
        Ok(_) => true,
        Err(e) => !matches!(
            e.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
        ),
    }
}

pub struct OperatorStore {
    dir: PathBuf,
    /// The user id of the operator account.
    owner: u32,
}

impl OperatorStore {
    /// `root`: `/`, except in tests.
    pub fn new(root: &Path, owner: u32) -> Self {
        Self {
            dir: root.join(OPERATOR_DIR),
            owner,
        }
    }

    /// That of this machine; `None` on a local environment, which has one account. For a program
    /// that does not read the settings otherwise. The error says what is missing.
    pub fn of_machine(root: &Path) -> Option<Result<Self, String>> {
        let settings = root.join(SETTINGS);
        if !may_exist(&settings) {
            return None;
        }
        let read = |path: &Path| {
            let mut text = String::new();
            File::open(path)
                .and_then(|f| f.take(1 << 20).read_to_string(&mut text))
                .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            Ok::<_, String>(text)
        };
        Some((|| {
            let text = read(&settings)?;
            // The last line of a key wins.
            let named = text
                .lines()
                .filter_map(|l| l.trim_end().split_once('='))
                .rfind(|(key, _)| *key == OPERATOR_USER)
                .map(|(_, name)| name)
                .filter(|name| is_account_name(name))
                .unwrap_or(DEFAULT_OPERATOR_USER);
            let found = account(&read(&root.join("etc/passwd"))?, named);
            found
                .map(|account| Self::new(root, account.uid))
                .ok_or_else(|| format!("this environment has no operator account ({named})"))
        })())
    }

    /// The user id of the operator account.
    pub fn owner(&self) -> u32 {
        self.owner
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Root's or the operator's, and nobody else can write it.
    fn trusted(&self, what: &Path, meta: &Metadata) -> Result<(), String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.uid() != 0 && meta.uid() != self.owner {
                return Err(format!(
                    "{} does not belong to the operator account",
                    what.display()
                ));
            }
            if meta.mode() & 0o022 != 0 {
                return Err(format!(
                    "{} can be written by another account",
                    what.display()
                ));
            }
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = (meta, self.owner);
            Err(format!("{}: only on Unix", what.display()))
        }
    }

    /// Once this passes, only root and the operator can change what the folder holds: the
    /// checks of its files cannot be raced by another account.
    pub fn check(&self) -> Result<(), String> {
        let parent = self.dir.parent().unwrap_or(&self.dir);
        for folder in [parent, &self.dir] {
            let meta = fs::symlink_metadata(folder)
                .map_err(|e| format!("cannot use {}: {e}", folder.display()))?;
            if !meta.is_dir() {
                return Err(format!("{} is not a folder", folder.display()));
            }
            self.trusted(folder, &meta)?;
        }
        Ok(())
    }

    /// `None`: the operator has decided nothing yet.
    pub fn read(&self, name: &str, max: u64) -> Result<Option<Vec<u8>>, String> {
        self.check()?;
        let path = self.dir.join(name);
        let failed = |e: io::Error| format!("cannot read {}: {e}", path.display());
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            meta => meta.map_err(failed)?,
        };
        if !meta.is_file() {
            return Err(format!("{} is not a regular file", path.display()));
        }
        self.trusted(&path, &meta)?;
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
            .map_err(failed)?;
        if bytes.len() as u64 > max {
            return Err(format!("{} is larger than {max} bytes", path.display()));
        }
        Ok(Some(bytes))
    }

    /// Change one file, alone: `change` gets what it holds and gives what it is to hold. Only the
    /// operator account can do it.
    pub fn update(
        &self,
        name: &str,
        max: u64,
        change: impl FnOnce(Option<Vec<u8>>) -> Result<Vec<u8>, String>,
    ) -> Result<(), String> {
        self.check()?;
        let failed = |e: io::Error| format!("cannot write in {}: {e}", self.dir.display());
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join(LOCK))
            .map_err(failed)?;
        // Whoever can open the file can hold the lock.
        #[cfg(unix)]
        lock.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .map_err(failed)?;
        lock.lock().map_err(failed)?;
        let bytes = change(self.read(name, max)?)?;
        if bytes.len() as u64 > max {
            return Err(format!("{name} would be larger than {max} bytes"));
        }
        let temporary = self.dir.join(format!(".{name}.tmp"));
        let _ = fs::remove_file(&temporary);
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .and_then(|mut file| {
                // Whatever the umask: the agents' account has to read it.
                #[cfg(unix)]
                file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
                file.write_all(&bytes)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&temporary, self.dir.join(name)));
        written.map_err(|e| {
            let _ = fs::remove_file(&temporary);
            failed(e)
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

    use super::*;

    const MAX: u64 = 100;

    /// Folders of the account that runs the tests, taken as the operator.
    fn store() -> (tempfile::TempDir, OperatorStore) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join(OPERATOR_DIR);
        fs::create_dir_all(&dir).unwrap();
        for folder in [&dir, dir.parent().unwrap()] {
            mode(folder, 0o755);
        }
        let owner = fs::metadata(&dir).unwrap().uid();
        let store = OperatorStore::new(root.path(), owner);
        (root, store)
    }

    fn mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn put(store: &OperatorStore, text: &str) -> Result<(), String> {
        store.update("f.json", MAX, |_| Ok(text.into()))
    }

    #[test]
    fn what_the_operator_writes_is_read_back() {
        let (_root, store) = store();
        assert_eq!(store.read("f.json", MAX), Ok(None));
        put(&store, "a").unwrap();
        store
            .update("f.json", MAX, |before| {
                assert_eq!(before.as_deref(), Some(&b"a"[..]));
                Ok(b"b".to_vec())
            })
            .unwrap();
        assert_eq!(store.read("f.json", MAX), Ok(Some(b"b".to_vec())));
        let written = fs::metadata(store.dir().join("f.json")).unwrap();
        assert_eq!(written.mode() & 0o777, 0o644);
        let lock = fs::metadata(store.dir().join(LOCK)).unwrap();
        assert_eq!(lock.mode() & 0o777, 0o600);
        assert!(put(&store, &"x".repeat(101)).is_err());
        assert_eq!(store.read("f.json", MAX), Ok(Some(b"b".to_vec())));
    }

    #[test]
    fn a_folder_or_file_that_others_can_write_is_refused() {
        let (_root, store) = store();
        put(&store, "a").unwrap();
        let file = store.dir().join("f.json");
        let parent = store.dir().parent().unwrap().to_path_buf();
        for (path, open, closed) in [
            (file.clone(), 0o664, 0o644),
            (file, 0o646, 0o644),
            (store.dir().to_path_buf(), 0o775, 0o755),
            (parent, 0o757, 0o755),
        ] {
            mode(&path, open);
            assert!(store.read("f.json", MAX).is_err(), "{path:?} {open:o}");
            mode(&path, closed);
            store.read("f.json", MAX).unwrap();
        }
    }

    #[test]
    fn a_link_is_not_followed_and_a_missing_folder_is_an_error() {
        let (root, store) = store();
        let elsewhere = root.path().join("forged.json");
        fs::write(&elsewhere, "a").unwrap();
        symlink(&elsewhere, store.dir().join("f.json")).unwrap();
        assert!(store.read("f.json", MAX).is_err());
        fs::remove_dir_all(store.dir()).unwrap();
        assert!(store.read("f.json", MAX).is_err());
        symlink(root.path(), store.dir()).unwrap();
        assert!(store.read("forged.json", MAX).is_err());
    }

    #[test]
    fn what_belongs_to_another_account_is_refused() {
        let (root, store) = store();
        put(&store, "a").unwrap();
        let owner = fs::metadata(store.dir()).unwrap().uid();
        let other = OperatorStore::new(root.path(), owner + 1);
        // Root's files are trusted whoever the operator is.
        assert_eq!(other.read("f.json", MAX).is_err(), owner != 0);
    }
}
