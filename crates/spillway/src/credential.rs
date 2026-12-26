//! Windows Credential Manager, through `advapi32`. The secret goes to the system in memory:
//! no program is run, and it is in no file, variable or argument. The rules are apart from the
//! system calls, so that they are tested on any system.

/// The most bytes a generic credential holds (`CRED_MAX_CREDENTIAL_BLOB_SIZE`).
const MAX_SECRET_BYTES: usize = 2560;
/// `ERROR_NOT_FOUND`: there is no such entry.
const NOT_FOUND: u32 = 1168;

/// The three calls. An error is the code of the system.
pub trait Vault {
    fn write(&self, target: &str, secret: &[u8]) -> Result<(), u32>;
    fn read(&self, target: &str) -> Result<Vec<u8>, u32>;
    fn delete(&self, target: &str) -> Result<(), u32>;
}

pub fn store(vault: &impl Vault, target: &str, secret: &str) -> Result<(), String> {
    if secret.len() > MAX_SECRET_BYTES {
        return Err("the token is too long for the system keychain".into());
    }
    vault
        .write(target, secret.as_bytes())
        .map_err(|code| format!("the system keychain refused to keep the token (error {code})"))
}

/// `None` when nothing is stored. A refused access is an error, not an absent entry.
pub fn lookup(vault: &impl Vault, target: &str) -> Result<Option<String>, String> {
    match vault.read(target) {
        Ok(bytes) => Ok(String::from_utf8(bytes)
            .ok()
            .filter(|text| !text.is_empty())),
        Err(NOT_FOUND) => Ok(None),
        Err(code) => Err(format!(
            "the system keychain cannot be reached (error {code})"
        )),
    }
}

/// Nothing stored is not an error.
pub fn delete(vault: &impl Vault, target: &str) -> Result<(), String> {
    match vault.delete(target) {
        Ok(()) | Err(NOT_FOUND) => Ok(()),
        Err(code) => Err(format!(
            "the system keychain cannot be reached: the token is not erased (error {code})"
        )),
    }
}

#[cfg(windows)]
pub use system::CredentialManager;

#[cfg(windows)]
mod system {
    use std::io;
    use std::ptr;

    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    use super::Vault;

    /// Generic credentials of the signed-in user, kept on this computer: they do not roam.
    pub struct CredentialManager;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Read at once after a call that failed.
    fn last_error() -> u32 {
        io::Error::last_os_error()
            .raw_os_error()
            .map_or(0, i32::cast_unsigned)
    }

    impl Vault for CredentialManager {
        fn write(&self, target: &str, secret: &[u8]) -> Result<(), u32> {
            let mut target = wide(target);
            let mut blob = secret.to_vec();
            let credential = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_mut_ptr(),
                // The caller keeps it under the limit, far below `u32::MAX`.
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            // SAFETY: the pointers of `credential` are to `target` and `blob`, which outlive
            // the call; the system copies them.
            if unsafe { CredWriteW(&credential, 0) } == 0 {
                return Err(last_error());
            }
            Ok(())
        }

        fn read(&self, target: &str) -> Result<Vec<u8>, u32> {
            let target = wide(target);
            let mut found: *mut CREDENTIALW = ptr::null_mut();
            // SAFETY: `target` ends with a zero, and `found` receives a pointer.
            if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } == 0 {
                return Err(last_error());
            }
            // SAFETY: after a success, `found` points to a credential whose blob has the size
            // it gives, until `CredFree`; the bytes are copied before.
            unsafe {
                let blob = (*found).CredentialBlob;
                let secret = if blob.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(blob, (*found).CredentialBlobSize as usize).to_vec()
                };
                CredFree(found.cast());
                Ok(secret)
            }
        }

        fn delete(&self, target: &str) -> Result<(), u32> {
            let target = wide(target);
            // SAFETY: `target` ends with a zero.
            if unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
                return Err(last_error());
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct Fake {
        entries: RefCell<HashMap<String, Vec<u8>>>,
        /// The code every call fails with.
        refusal: Option<u32>,
    }

    impl Fake {
        fn open(&self) -> Result<(), u32> {
            self.refusal.map_or(Ok(()), Err)
        }
    }

    impl Vault for Fake {
        fn write(&self, target: &str, secret: &[u8]) -> Result<(), u32> {
            self.open()?;
            self.entries
                .borrow_mut()
                .insert(target.into(), secret.to_vec());
            Ok(())
        }

        fn read(&self, target: &str) -> Result<Vec<u8>, u32> {
            self.open()?;
            self.entries.borrow().get(target).cloned().ok_or(NOT_FOUND)
        }

        fn delete(&self, target: &str) -> Result<(), u32> {
            self.open()?;
            match self.entries.borrow_mut().remove(target) {
                Some(_) => Ok(()),
                None => Err(NOT_FOUND),
            }
        }
    }

    /// Store, replace, read and delete, with an entry of the largest size.
    fn round_trip(vault: &impl Vault, target: &str) {
        assert_eq!(lookup(vault, target), Ok(None));
        assert_eq!(delete(vault, target), Ok(()));
        store(vault, target, "first").unwrap();
        let largest = "a".repeat(MAX_SECRET_BYTES);
        store(vault, target, &largest).unwrap();
        assert_eq!(lookup(vault, target), Ok(Some(largest.clone())));
        // Too long: refused, and what was there stays.
        assert!(store(vault, target, &format!("{largest}a")).is_err());
        assert_eq!(lookup(vault, target), Ok(Some(largest)));
        assert_eq!(delete(vault, target), Ok(()));
        assert_eq!(lookup(vault, target), Ok(None));
    }

    #[test]
    fn an_entry_is_stored_replaced_read_and_deleted() {
        round_trip(&Fake::default(), "spillway-test:fake");
    }

    #[test]
    fn a_refused_access_is_not_an_absent_entry() {
        // `ERROR_NO_SUCH_LOGON_SESSION`: no credential set, as for some network sign-ins.
        let vault = Fake {
            refusal: Some(1312),
            ..Fake::default()
        };
        let said = store(&vault, "t", "secret-value").unwrap_err();
        assert!(said.contains("refused") && !said.contains("secret-value"));
        assert!(lookup(&vault, "t").unwrap_err().contains("1312"));
        assert!(delete(&vault, "t").unwrap_err().contains("not erased"));
    }

    /// The real Credential Manager, under a name of its own that is deleted even on failure.
    #[cfg(windows)]
    #[test]
    fn the_credential_manager_keeps_an_entry() {
        struct Removed(String);
        impl Drop for Removed {
            fn drop(&mut self) {
                let _ = CredentialManager.delete(&self.0);
            }
        }
        let entry = Removed(format!("spillway-test:{}", std::process::id()));
        round_trip(&CredentialManager, &entry.0);
    }

    /// The system accepts what the rules allow, and no more.
    #[cfg(windows)]
    #[test]
    fn the_size_limit_is_that_of_the_system() {
        let target = format!("spillway-test:{}-limit", std::process::id());
        let refused = CredentialManager.write(&target, &[b'a'; MAX_SECRET_BYTES + 1]);
        let _ = CredentialManager.delete(&target);
        assert!(refused.is_err());
    }
}
