//! The SSH key of the account, with the real OpenSSH and the real `git`: this program is what they
//! start to ask for the passphrase, so it has its own `main`. Its home is a temporary folder.

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {}

#[cfg(any(target_os = "linux", windows))]
fn main() -> std::process::ExitCode {
    if let Some(ended) = spillway::operator::answer_ssh() {
        return ended;
    }
    spillway::programs::this_is_the_application();
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some(github::RESTARTED) {
        github::after_a_restart();
        return std::process::ExitCode::SUCCESS;
    }
    // The only thread of this process. The `ssh` and the agent of the operator are left alone.
    std::env::remove_var("SSH_AUTH_SOCK");
    alone::run();
    #[cfg(target_os = "linux")]
    github::run();
    println!("own key: ok");
    std::process::ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

#[cfg(target_os = "linux")]
#[path = "support/openssh.rs"]
mod openssh;

#[cfg(any(target_os = "linux", windows))]
mod alone {
    use std::fs;
    use std::path::Path;

    use spillway::failure::Failure;
    use spillway::operator::Passphrase;
    use spillway::own_key::{create, recover};

    pub const SECRET: &str = "correct horse battery";

    pub fn secret(text: &str) -> Option<Passphrase> {
        Some(Passphrase::new(text.into()).unwrap())
    }

    pub fn code<T>(done: Result<T, Failure>) -> String {
        done.err().map(|f| f.code).unwrap_or_default()
    }

    /// The home of this process from now on.
    pub fn live_in(home: &Path) {
        std::env::set_var("HOME", home);
        std::env::set_var("USERPROFILE", home);
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// `ssh-keygen` alone, without a server.
    pub fn run() {
        for passphrase in [None, Some(SECRET)] {
            let home = tempfile::tempdir().unwrap();
            live_in(home.path());
            let folder = home.path().join(".ssh");
            let public = folder.join("id_ed25519.pub");
            let line = create(passphrase.and_then(secret)).unwrap();
            assert!(line.starts_with("ssh-ed25519 ") && line.ends_with(" spillway"));
            assert_eq!(fs::read_to_string(&public).unwrap().trim(), line);
            assert_eq!(names(&folder), ["id_ed25519", "id_ed25519.pub"]);
            #[cfg(unix)]
            for (file, mode) in [(&folder, 0o700), (&folder.join("id_ed25519"), 0o600)] {
                let found = std::os::unix::fs::MetadataExt::mode(&fs::metadata(file).unwrap());
                assert_eq!(found & 0o777, mode, "{file:?}");
            }
            let private = fs::read(folder.join("id_ed25519")).unwrap();
            assert_eq!(code(create(None)), "key_exists");

            // Its public half is lost, then found again.
            fs::remove_file(&public).unwrap();
            if passphrase.is_some() {
                assert_eq!(code(recover(None)), "key_passphrase");
                assert_eq!(code(recover(secret("not it, not it"))), "key_passphrase");
                assert!(!public.exists());
            }
            assert_eq!(recover(passphrase.and_then(secret)).unwrap(), line);
            assert_eq!(fs::read_to_string(&public).unwrap().trim(), line);
            assert_eq!(fs::read(folder.join("id_ed25519")).unwrap(), private);
            assert_eq!(code(recover(None)), "invalid_request");
        }
    }
}

/// With a server on the loopback in the place of GitHub.
#[cfg(target_os = "linux")]
mod github {
    use std::fs;
    use std::net::TcpListener;
    use std::path::Path;
    use std::process::Command;

    use spillway::checks::{self, Check, Passed, Wanted};
    use spillway::client::Environment;
    use spillway::failure::Failure;
    use spillway::own_key::{create, open};
    use spillway_common::request::Actor;

    use super::alone::{code, live_in, secret, SECRET};
    use super::executable::write_executable;
    use super::openssh::{keygen, output, server};

    const SSHD: &str = "/usr/sbin/sshd";
    pub const RESTARTED: &str = "restarted";

    fn check() -> Result<Passed, Failure> {
        let wanted = Wanted::New {
            owner: Some("octo"),
            name: "demo",
        };
        let environment = Environment {
            name: "local".into(),
            remote: None,
        };
        checks::run(Check::Git, &environment, wanted, "0.0.0", &Actor::Operator)
    }

    pub fn run() {
        if !Path::new(SSHD).is_file() {
            assert!(std::env::var_os("CI").is_none(), "no OpenSSH server");
            eprintln!("skipped: no OpenSSH server on this machine");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        live_in(home);
        // The configuration of git of the machine may send GitHub elsewhere.
        for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("GIT_")) {
            std::env::remove_var(name);
        }
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        keygen(&home.join("host"), "");
        fs::write(home.join("authorized"), "").unwrap();
        let shown = home.display();
        output(
            "git",
            &["init", "-q", "--bare", &format!("{shown}/demo.git")],
        );
        if output("id", &["-u"]) == "0" {
            fs::create_dir_all("/run/sshd").unwrap();
        }
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let git = format!("git upload-pack {shown}/demo.git");
        let _server = server(Path::new(SSHD), home, "127.0.0.1", port, &git);

        let host = fs::read_to_string(home.join("host.pub")).unwrap();
        fs::write(home.join("known"), format!("github.com {host}")).unwrap();
        fs::write(
            home.join("ssh_config"),
            format!(
                "Host github.com\n  HostName 127.0.0.1\n  HostKeyAlias github.com\n  Port {port}\n  \
                 UserKnownHostsFile {shown}/known\n  IdentityFile {shown}/.ssh/id_ed25519\n"
            ),
        )
        .unwrap();
        let account = output("id", &["-un"]);
        fs::create_dir(home.join("bin")).unwrap();
        // What they are given is noted, to look for the passphrase in.
        let note = format!("printf '%s\\n' \"$@\" >> '{shown}/seen'; env >> '{shown}/seen'");
        for (name, more) in [
            ("ssh", format!("-F '{shown}/ssh_config' -l {account}")),
            ("ssh-keygen", String::new()),
        ] {
            let real = output("sh", &["-c", &format!("command -v {name}")]);
            write_executable(
                &home.join("bin").join(name),
                &format!("#!/bin/sh\n{note}\nexec {real} {more} \"$@\"\n"),
            );
        }
        let path = std::env::var("PATH").unwrap();
        std::env::set_var("PATH", format!("{shown}/bin:{path}"));

        assert_eq!(code(check()), "git_key_missing");
        let line = create(secret(SECRET)).unwrap();
        // GitHub does not know it yet: nothing is asked.
        assert_eq!(code(check()), "git_key_refused");
        fs::write(home.join("authorized"), format!("{line}\n")).unwrap();
        // GitHub answers, but Git does not know who commits.
        assert_eq!(code(check()), "git_identity_missing");
        fs::write(
            home.join(".gitconfig"),
            "[user]\n\tname = Operator\n\temail = operator@example.com\n",
        )
        .unwrap();
        // The passphrase was given when the key was created.
        let log = || fs::read_to_string(home.join("sshd.log")).unwrap();
        assert_eq!(
            check().unwrap_or_else(|e| panic!("{e:?}\n{}", log())),
            Passed::Good
        );

        let own = std::env::current_exe().unwrap();
        let again = Command::new(own).arg(RESTARTED).status().unwrap();
        assert!(again.success());

        fs::write(home.join("authorized"), "").unwrap();
        fs::remove_file(home.join(".ssh/id_ed25519.pub")).unwrap();
        assert_eq!(code(check()), "git_key_no_public");
        let seen = fs::read_to_string(home.join("seen")).unwrap();
        assert!(seen.contains("SSH_ASKPASS_REQUIRE=force") && !seen.contains(SECRET));
    }

    /// Another process: the passphrase was kept nowhere.
    pub fn after_a_restart() {
        assert_eq!(code(open(secret(SECRET).unwrap())), "invalid_request");
        let locked = check().unwrap_err();
        assert_eq!(locked.code, "git_key_locked");
        assert!(locked.subject.unwrap().ends_with("/.ssh/id_ed25519"));
        let wrong = open(secret("not it, not it").unwrap());
        assert_eq!(code(wrong), "key_passphrase");
        assert_eq!(code(check()), "git_key_locked");
        open(secret(SECRET).unwrap()).unwrap();
        assert_eq!(check().unwrap(), Passed::Good);
    }
}
