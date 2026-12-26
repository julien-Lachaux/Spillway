//! Calls under the operator account, with the real OpenSSH: a server on the loopback, a key with a
//! passphrase, and this program as what `ssh` starts to ask for it. It has its own `main` for
//! that. Nothing outside a temporary folder is read or written.

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    if let Some(ended) = spillway::operator::answer_ssh() {
        return ended;
    }
    linux::run();
    std::process::ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::net::{TcpListener, TcpStream};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    use serde_json::{json, Map, Value};
    use spillway::environments::Named;
    use spillway::operator::{call, Key, Passphrase, Refused, Unlock};
    use spillway::transport::Program;

    use super::executable::write_executable;

    const SSHD: &str = "/usr/sbin/sshd";
    const SECRET: &str = "correct horse battery";

    struct Stopped(Child);

    impl Drop for Stopped {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn output(program: &str, args: &[&str]) -> String {
        let done = Command::new(program).args(args).output().unwrap();
        assert!(done.status.success(), "{program}: {done:?}");
        String::from_utf8(done.stdout).unwrap().trim().to_string()
    }

    fn keygen(file: &Path, secret: &str) {
        let file = file.to_str().unwrap();
        output(
            "ssh-keygen",
            &["-q", "-t", "ed25519", "-N", secret, "-C", "", "-f", file],
        );
    }

    /// Its port. It lets one key in, and runs a fake `spillway-env` whatever it is asked.
    fn server(home: &Path) -> (Stopped, u16) {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let at = |name: &str| home.join(name).display().to_string();
        write_executable(
            &home.join("env"),
            &format!(
                "#!/bin/sh\ncat > '{0}/request'\nprintf '%s' \"$SSH_ORIGINAL_COMMAND\" > '{0}/asked'\n\
                 echo '{{\"ok\":true,\"contract\":1,\"data\":{{\"approved\":true}}}}'\n",
                home.display()
            ),
        );
        fs::write(
            home.join("sshd_config"),
            format!(
                "ListenAddress 127.0.0.1:{port}\nHostKey {}\nAuthorizedKeysFile {}\nPidFile none\n\
                 StrictModes no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n\
                 PermitRootLogin prohibit-password\nForceCommand {}\n",
                at("host"),
                at("op.pub"),
                at("env")
            ),
        )
        .unwrap();
        // Only root needs this folder of the system.
        if output("id", &["-u"]) == "0" {
            fs::create_dir_all("/run/sshd").unwrap();
        }
        // Since OpenSSH 9.8, a server turns away for a while an address that failed several times,
        // as these tests do on purpose. An older one does not know the option.
        let lenient = ["-o", "PerSourcePenalties=no"];
        let known = Command::new(SSHD)
            .args(["-t", "-f", &at("sshd_config")])
            .args(lenient)
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        let child = Command::new(SSHD)
            .args(["-D", "-e", "-f", &at("sshd_config")])
            .args(lenient.iter().filter(|_| known))
            .stderr(fs::File::create(home.join("sshd.log")).unwrap())
            .spawn()
            .unwrap();
        let server = Stopped(child);
        for _ in 0..200 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return (server, port);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{}", fs::read_to_string(home.join("sshd.log")).unwrap());
    }

    pub fn run() {
        if !Path::new(SSHD).is_file() {
            assert!(std::env::var_os("CI").is_none(), "no OpenSSH server");
            eprintln!("skipped: no OpenSSH server on this machine");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        fs::set_permissions(home, fs::Permissions::from_mode(0o755)).unwrap();
        keygen(&home.join("host"), "");
        keygen(&home.join("op"), SECRET);
        keygen(&home.join("other"), SECRET);
        let (_server, port) = server(home);

        // The configuration of `ssh` of the operator, which also names another key.
        fs::write(
            home.join("ssh_config"),
            format!(
                "Host alias\n  User agent\nHost *\n  HostName 127.0.0.1\n  Port {port}\n  IdentityFile {}\n",
                home.join("other").display()
            ),
        )
        .unwrap();
        let ssh = output("sh", &["-c", "command -v ssh"]);
        fs::create_dir(home.join("bin")).unwrap();
        write_executable(
            &home.join("bin/ssh"),
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{0}/args'\nenv > '{0}/environment'\n\
                 exec {ssh} -F '{0}/ssh_config' \"$@\"\n",
                home.display()
            ),
        );
        let folder = home.join(".config/spillway/known_hosts.d");
        fs::create_dir_all(&folder).unwrap();
        let host = fs::read_to_string(home.join("host.pub")).unwrap();
        fs::write(folder.join("dev-1"), format!("spillway-dev-1 {host}")).unwrap();
        fs::write(folder.join("dev-2"), {
            let other = fs::read_to_string(home.join("other.pub")).unwrap();
            format!("spillway-dev-2 {other}")
        })
        .unwrap();
        let runtime = home.join("runtime");
        fs::create_dir(&runtime).unwrap();
        let path = std::env::var("PATH").unwrap();
        // The only thread of this process, before the first call.
        std::env::set_var("PATH", format!("{}:{path}", home.join("bin").display()));
        std::env::set_var("HOME", home);
        std::env::set_var("XDG_RUNTIME_DIR", &runtime);
        for name in ["XDG_CONFIG_HOME", "SPILLWAY_ROUTING_FILE", "SSH_AUTH_SOCK"] {
            std::env::remove_var(name);
        }

        let world = World {
            home: home.into(),
            user: output("id", &["-un"]),
        };
        world.the_right_passphrase_opens_the_account_and_is_left_nowhere(&runtime);
        world.an_alias_with_an_account_of_its_own_opens_the_operator_account();
        world.a_wrong_passphrase_is_told_apart();
        world.a_key_the_account_does_not_accept_is_told_apart();
        world.another_machine_gets_nothing();
        world.the_agent_is_used_only_when_asked();
        assert_eq!(fs::read_dir(&runtime).unwrap().count(), 0);
        println!("operator: ok, with {ssh}");
    }

    struct World {
        home: PathBuf,
        user: String,
    }

    impl World {
        fn call(&self, name: &str, key: &str, unlock: &Unlock) -> Result<Value, Refused> {
            self.call_at("agent@machine", name, key, unlock)
        }

        fn call_at(
            &self,
            address: &str,
            name: &str,
            key: &str,
            unlock: &Unlock,
        ) -> Result<Value, Refused> {
            let named = Named {
                name: name.into(),
                address: address.into(),
                fingerprint: String::new(),
            };
            let key = Key::new(Some(&self.user), Some(self.home.join(key))).unwrap();
            let args: Map<String, Value> = [("fingerprint".to_string(), json!("abc"))]
                .into_iter()
                .collect();
            call(&named, &key, unlock, Program::Env, "project.approve", args)
        }

        fn secret(text: &str) -> Unlock {
            Unlock::Passphrase(Passphrase::new(text.into()).unwrap())
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.home.join(name)).unwrap_or_default()
        }

        fn log(&self) -> String {
            self.read("sshd.log")
        }

        fn the_right_passphrase_opens_the_account_and_is_left_nowhere(&self, runtime: &Path) {
            let done = self.call("dev-1", "op", &Self::secret(SECRET));
            let done = done.unwrap_or_else(|e| panic!("{e:?}\n{}", self.log()));
            assert_eq!(done, json!({"approved": true}));
            assert_eq!(self.read("asked"), "spillway-env rpc");
            let request: Value = serde_json::from_str(&self.read("request")).unwrap();
            assert_eq!(request["command"], "project.approve");
            for name in ["args", "environment", "request", "sshd.log"] {
                assert!(!self.read(name).contains(SECRET), "{name}");
            }
            assert!(self
                .read("args")
                .contains(&format!("{}@machine", self.user)));
            assert_eq!(fs::read_dir(runtime).unwrap().count(), 0);
        }

        fn an_alias_with_an_account_of_its_own_opens_the_operator_account(&self) {
            let done = self.call_at("alias", "dev-1", "op", &Self::secret(SECRET));
            let done = done.unwrap_or_else(|e| panic!("{e:?}\n{}", self.log()));
            assert_eq!(done, json!({"approved": true}));
            assert!(self.read("args").contains(&format!("{}@alias", self.user)));
        }

        fn a_wrong_passphrase_is_told_apart(&self) {
            fs::remove_file(self.home.join("request")).unwrap();
            let refused = self.call("dev-1", "op", &Self::secret("not it"));
            assert!(matches!(refused, Err(Refused::Passphrase)), "{refused:?}");
            assert_eq!(self.read("request"), "");
        }

        fn a_key_the_account_does_not_accept_is_told_apart(&self) {
            let refused = self.call("dev-1", "other", &Self::secret(SECRET));
            assert!(
                matches!(&refused, Err(Refused::Key(why)) if why.contains("does not accept")),
                "{refused:?}"
            );
            let refused = self.call("dev-1", "absent", &Self::secret(SECRET));
            assert!(matches!(refused, Err(Refused::Key(_))), "{refused:?}");
        }

        /// Another host key than the one confirmed: `ssh` stops before it asks for anything.
        fn another_machine_gets_nothing(&self) {
            let refused = self.call("dev-2", "op", &Self::secret(SECRET));
            assert!(matches!(refused, Err(Refused::Problem(_))), "{refused:?}");
            assert_eq!(self.read("request"), "");
        }

        fn the_agent_is_used_only_when_asked(&self) {
            let refused = self.call("dev-1", "op", &Unlock::Agent);
            assert!(
                matches!(&refused, Err(Refused::Key(why)) if why.contains("SSH_AUTH_SOCK")),
                "{refused:?}"
            );
            let socket = self.home.join("agent");
            let _agent = Stopped(
                Command::new("ssh-agent")
                    .args(["-D", "-a", socket.to_str().unwrap()])
                    .stdout(Stdio::null())
                    .spawn()
                    .unwrap(),
            );
            for _ in 0..200 {
                if socket.exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            std::env::set_var("SSH_AUTH_SOCK", &socket);
            // Without the key in it, nothing is asked: `ssh` stops.
            let refused = self.call("dev-1", "op", &Unlock::Agent);
            assert!(matches!(refused, Err(Refused::Key(_))), "{refused:?}");
            let askpass = self.home.join("askpass");
            write_executable(&askpass, &format!("#!/bin/sh\necho '{SECRET}'\n"));
            let added = Command::new("ssh-add")
                .arg(self.home.join("op"))
                .env("SSH_ASKPASS", &askpass)
                .env("SSH_ASKPASS_REQUIRE", "force")
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert!(added.status.success(), "{added:?}");
            let done = self.call("dev-1", "op", &Unlock::Agent).unwrap();
            assert_eq!(done, json!({"approved": true}));
            // The passphrase is asked again even so.
            let refused = self.call("dev-1", "op", &Self::secret("not it"));
            assert!(matches!(refused, Err(Refused::Passphrase)), "{refused:?}");
        }
    }
}
