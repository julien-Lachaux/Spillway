//! Calls under the operator account, with the real OpenSSH: a server on the loopback, a key with a
//! passphrase, and this program as what `ssh` starts to ask for it. It has its own `main` for
//! that, where it is also the `spillway-env` that the server runs. Nothing outside a temporary
//! folder is written.

#[cfg(not(any(target_os = "linux", windows)))]
fn main() {}

#[cfg(any(target_os = "linux", windows))]
fn main() -> std::process::ExitCode {
    if let Some(ended) = spillway::operator::answer_ssh() {
        return ended;
    }
    let args: Vec<_> = std::env::args().collect();
    match &args[..] {
        [_, asked, home] if asked == common::FAKE_ENV => common::fake_env(home.as_ref()),
        _ => system::run(),
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(target_os = "linux")]
#[path = "../../spillway-common/tests/support/executable.rs"]
mod executable;

#[cfg(any(target_os = "linux", windows))]
mod common {
    use std::fs;
    use std::io::Read;
    use std::net::TcpStream;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    use serde_json::{json, Map, Value};
    use spillway::environments::Named;
    use spillway::operator::{call, Key, Passphrase, Refused, Unlock};
    use spillway::transport::Program;

    pub const SECRET: &str = "correct horse battery";
    pub const FAKE_ENV: &str = "fake-env";

    pub struct Stopped(pub Child);

    impl Drop for Stopped {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// What the server runs, whatever it is asked: it notes it in `home`.
    pub fn fake_env(home: &Path) {
        let mut request = String::new();
        std::io::stdin().read_to_string(&mut request).unwrap();
        fs::write(home.join("request"), request).unwrap();
        let asked = std::env::var("SSH_ORIGINAL_COMMAND").unwrap_or_default();
        fs::write(home.join("asked"), asked).unwrap();
        println!(
            "{}",
            json!({"ok": true, "contract": 1, "data": {"approved": true}})
        );
    }

    pub fn output(program: &str, args: &[&str]) -> String {
        let done = Command::new(program).args(args).output().unwrap();
        assert!(done.status.success(), "{program}: {done:?}");
        String::from_utf8(done.stdout).unwrap().trim().to_string()
    }

    pub fn keygen(file: &Path, secret: &str) {
        let file = file.to_str().unwrap();
        output(
            "ssh-keygen",
            &["-q", "-t", "ed25519", "-N", secret, "-C", "", "-f", file],
        );
    }

    /// The keys of the server and of the operator.
    pub fn keys(home: &Path) {
        keygen(&home.join("host"), "");
        keygen(&home.join("op"), SECRET);
        keygen(&home.join("other"), SECRET);
    }

    /// The host keys that the operator confirmed, in the `folder` of the configuration. The one of
    /// `dev-2` is not the one of the server.
    pub fn confirm(home: &Path, folder: &Path) {
        fs::create_dir_all(folder).unwrap();
        for (name, key) in [("dev-1", "host.pub"), ("dev-2", "other.pub")] {
            let key = fs::read_to_string(home.join(key)).unwrap();
            fs::write(folder.join(name), format!("spillway-{name} {key}")).unwrap();
        }
    }

    /// It lets one key in, and runs this program.
    pub fn server(sshd: &Path, home: &Path, address: &str, port: u16) -> Stopped {
        // `\` is an escape in this file, and Windows takes `/` as well.
        let at = |path: &Path| path.display().to_string().replace('\\', "/");
        fs::write(
            home.join("sshd_config"),
            format!(
                "ListenAddress {address}:{port}\nHostKey {}\nAuthorizedKeysFile {}\nPidFile none\n\
                 StrictModes no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n\
                 PermitRootLogin prohibit-password\nForceCommand {} {FAKE_ENV} {}\n",
                at(&home.join("host")),
                at(&home.join("op.pub")),
                at(&std::env::current_exe().unwrap()),
                at(home),
            ),
        )
        .unwrap();
        let config = home.join("sshd_config");
        // Since OpenSSH 9.8, a server turns away for a while an address that failed several times,
        // as these tests do on purpose. An older one does not know the option.
        let lenient = ["-o", "PerSourcePenalties=no"];
        let known = Command::new(sshd)
            .args(["-t", "-f"])
            .arg(&config)
            .args(lenient)
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        let child = Command::new(sshd)
            .args(["-D", "-e", "-f"])
            .arg(&config)
            .args(lenient.iter().filter(|_| known))
            .stderr(fs::File::create(home.join("sshd.log")).unwrap())
            .spawn()
            .unwrap();
        let server = Stopped(child);
        for _ in 0..200 {
            if TcpStream::connect((address, port)).is_ok() {
                return server;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{}", fs::read_to_string(home.join("sshd.log")).unwrap());
    }

    pub struct World {
        pub home: PathBuf,
        pub user: String,
        pub address: String,
    }

    impl World {
        pub fn call(&self, name: &str, key: &str, unlock: &Unlock) -> Result<Value, Refused> {
            self.call_at(&self.address, name, key, unlock)
        }

        pub fn call_at(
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

        pub fn secret(text: &str) -> Unlock {
            Unlock::Passphrase(Passphrase::new(text.into()).unwrap())
        }

        pub fn read(&self, name: &str) -> String {
            fs::read_to_string(self.home.join(name)).unwrap_or_default()
        }

        pub fn approved(&self, done: Result<Value, Refused>) {
            let done = done.unwrap_or_else(|e| panic!("{e:?}\n{}", self.read("sshd.log")));
            assert_eq!(done, json!({"approved": true}));
        }

        pub fn the_right_passphrase_opens_the_account(&self) {
            self.approved(self.call("dev-1", "op", &Self::secret(SECRET)));
            assert_eq!(self.read("asked"), "spillway-env rpc");
            let request: Value = serde_json::from_str(&self.read("request")).unwrap();
            assert_eq!(request["command"], "project.approve");
            for name in ["request", "sshd.log"] {
                assert!(!self.read(name).contains(SECRET), "{name}");
            }
        }

        pub fn a_wrong_passphrase_is_told_apart(&self) {
            fs::remove_file(self.home.join("request")).unwrap();
            let refused = self.call("dev-1", "op", &Self::secret("not it"));
            assert!(matches!(refused, Err(Refused::Passphrase)), "{refused:?}");
            assert_eq!(self.read("request"), "");
        }

        pub fn a_key_the_account_does_not_accept_is_told_apart(&self) {
            let refused = self.call("dev-1", "other", &Self::secret(SECRET));
            assert!(
                matches!(&refused, Err(Refused::Key(why)) if why.contains("does not accept")),
                "{refused:?}"
            );
            let refused = self.call("dev-1", "absent", &Self::secret(SECRET));
            assert!(matches!(refused, Err(Refused::Key(_))), "{refused:?}");
        }

        /// Another host key than the one confirmed: `ssh` stops before it asks for anything.
        pub fn another_machine_gets_nothing(&self) {
            let refused = self.call("dev-2", "op", &Self::secret(SECRET));
            assert!(matches!(refused, Err(Refused::Problem(_))), "{refused:?}");
            assert_eq!(self.read("request"), "");
        }
    }
}

#[cfg(windows)]
mod system {
    use std::fs;
    use std::io::{Read, Write};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::common::{confirm, keys, server, World, SECRET};

    /// Not the usual loopback address, where the machine may have a server of its own on this port.
    const ADDRESS: &str = "127.0.0.2";

    pub fn run() {
        let system = std::env::var_os("SystemRoot").unwrap();
        let openssh = PathBuf::from(system).join(r"System32\OpenSSH");
        let sshd = openssh.join("sshd.exe");
        if !sshd.is_file() {
            assert!(std::env::var_os("CI").is_none(), "no OpenSSH server");
            eprintln!("skipped: no OpenSSH server on this machine");
            return;
        }
        // The only thread of this process. The `ssh` of Git may come first in the path.
        let mut path = vec![openssh];
        path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        std::env::set_var("PATH", std::env::join_paths(path).unwrap());
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        std::env::set_var("APPDATA", home);
        for name in ["SPILLWAY_ROUTING_FILE", "SSH_AUTH_SOCK"] {
            std::env::remove_var(name);
        }
        keys(home);
        confirm(home, &home.join(r"spillway\known_hosts.d"));
        let _server = server(&sshd, home, ADDRESS, 22);

        let user = std::env::var("USERNAME").unwrap();
        let world = World {
            home: home.into(),
            address: format!("agent@{ADDRESS}"),
            user,
        };
        world.the_right_passphrase_opens_the_account();
        world.a_wrong_passphrase_is_told_apart();
        world.a_key_the_account_does_not_accept_is_told_apart();
        world.another_machine_gets_nothing();
        a_program_that_ssh_did_not_start_gets_nothing(&world);
        assert!(pipes().is_empty());
        println!("operator: ok");
    }

    fn pipes() -> Vec<PathBuf> {
        let all = fs::read_dir(r"\\.\pipe\").unwrap();
        all.filter_map(|pipe| Some(pipe.ok()?.path()))
            .filter(|pipe| {
                let name = pipe.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with("spillway-askpass-")
            })
            .collect()
    }

    /// `None`: the pipe was taken or gone.
    fn steal(pipe: &Path, key: &Path) -> Option<String> {
        let mut pipe = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe)
            .ok()?;
        let key = key.display().to_string().replace('\\', "/");
        let mut answer = String::new();
        let _ = writeln!(pipe, "Enter passphrase for key '{key}': ");
        let _ = pipe.read_to_string(&mut answer);
        Some(answer)
    }

    /// Same account, same question, while `ssh` runs. `ssh` still gets its answer.
    fn a_program_that_ssh_did_not_start_gets_nothing(world: &World) {
        let (over, tried) = (AtomicBool::new(false), AtomicU32::new(0));
        let key = world.home.join("op");
        thread::scope(|threads| {
            let thief = threads.spawn(|| {
                while !over.load(Ordering::SeqCst) {
                    for pipe in pipes() {
                        if let Some(answer) = steal(&pipe, &key) {
                            assert_eq!(answer, "");
                            tried.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    thread::sleep(Duration::from_millis(20));
                }
            });
            let done = world.call("dev-1", "op", &World::secret(SECRET));
            over.store(true, Ordering::SeqCst);
            thief.join().unwrap();
            world.approved(done);
        });
        assert!(tried.load(Ordering::SeqCst) > 0);
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::fs;
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use spillway::operator::{Refused, Unlock};

    use super::common::{confirm, keys, output, server, Stopped, World, SECRET};
    use super::executable::write_executable;

    const SSHD: &str = "/usr/sbin/sshd";

    pub fn run() {
        if !Path::new(SSHD).is_file() {
            assert!(std::env::var_os("CI").is_none(), "no OpenSSH server");
            eprintln!("skipped: no OpenSSH server on this machine");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        fs::set_permissions(home, fs::Permissions::from_mode(0o755)).unwrap();
        keys(home);
        // Only root needs this folder of the system.
        if output("id", &["-u"]) == "0" {
            fs::create_dir_all("/run/sshd").unwrap();
        }
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let _server = server(Path::new(SSHD), home, "127.0.0.1", port);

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
        confirm(home, &home.join(".config/spillway/known_hosts.d"));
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
            address: "agent@machine".into(),
            user: output("id", &["-un"]),
        };
        world.the_right_passphrase_opens_the_account();
        the_passphrase_is_left_nowhere(&world, &runtime);
        an_alias_with_an_account_of_its_own_opens_the_operator_account(&world);
        world.a_wrong_passphrase_is_told_apart();
        world.a_key_the_account_does_not_accept_is_told_apart();
        world.another_machine_gets_nothing();
        a_key_that_others_can_read_is_told_apart(&world);
        the_agent_is_used_only_when_asked(&world);
        assert_eq!(fs::read_dir(&runtime).unwrap().count(), 0);
        println!("operator: ok, with {ssh}");
    }

    fn the_passphrase_is_left_nowhere(world: &World, runtime: &Path) {
        for name in ["args", "environment"] {
            assert!(!world.read(name).contains(SECRET), "{name}");
        }
        let account = format!("{}@machine", world.user);
        assert!(world.read("args").contains(&account));
        assert_eq!(fs::read_dir(runtime).unwrap().count(), 0);
    }

    fn an_alias_with_an_account_of_its_own_opens_the_operator_account(world: &World) {
        world.approved(world.call_at("alias", "dev-1", "op", &World::secret(SECRET)));
        let account = format!("{}@alias", world.user);
        assert!(world.read("args").contains(&account));
    }

    fn a_key_that_others_can_read_is_told_apart(world: &World) {
        let mode = |mode| {
            let file = world.home.join("op");
            fs::set_permissions(file, fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(0o644);
        let refused = world.call("dev-1", "op", &World::secret(SECRET));
        mode(0o600);
        assert!(
            matches!(&refused, Err(Refused::Key(why)) if why.contains("can read it")),
            "{refused:?}"
        );
    }

    fn the_agent_is_used_only_when_asked(world: &World) {
        let refused = world.call("dev-1", "op", &Unlock::Agent);
        assert!(
            matches!(&refused, Err(Refused::Key(why)) if why.contains("SSH_AUTH_SOCK")),
            "{refused:?}"
        );
        let socket = world.home.join("agent");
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
        let refused = world.call("dev-1", "op", &Unlock::Agent);
        assert!(matches!(refused, Err(Refused::Key(_))), "{refused:?}");
        let askpass = world.home.join("askpass");
        write_executable(&askpass, &format!("#!/bin/sh\necho '{SECRET}'\n"));
        let added = Command::new("ssh-add")
            .arg(world.home.join("op"))
            .env("SSH_ASKPASS", &askpass)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(added.status.success(), "{added:?}");
        world.approved(world.call("dev-1", "op", &Unlock::Agent));
        // The passphrase is asked again even so.
        let refused = world.call("dev-1", "op", &World::secret("not it"));
        assert!(matches!(refused, Err(Refused::Passphrase)), "{refused:?}");
    }
}
