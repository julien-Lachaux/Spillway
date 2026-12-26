//! The real OpenSSH in a test: keys, and a server on the loopback.

use std::fs;
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// `\` is an escape in the files of OpenSSH, and Windows takes `/` as well.
pub fn slashes(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

pub struct Stopped(pub Child);

impl Drop for Stopped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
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

/// An OpenSSH server that lets the keys of the file `authorized` in, and runs `command` whatever it is
/// asked. `home` holds its key, `host`, and its log.
pub fn server(sshd: &Path, home: &Path, address: &str, port: u16, command: &str) -> Stopped {
    fs::write(
        home.join("sshd_config"),
        format!(
            "ListenAddress {address}:{port}\nHostKey {}\nAuthorizedKeysFile {}\nPidFile none\n\
             StrictModes no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n\
             PermitRootLogin prohibit-password\nForceCommand {command}\n",
            slashes(&home.join("host")),
            slashes(&home.join("authorized")),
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
