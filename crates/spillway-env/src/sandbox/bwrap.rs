//! bubblewrap (`bwrap`), in a scope of the account's service manager: the first builds a view of the
//! file system from nothing, the second applies the limits. Everything that is theirs is here.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Duration;

use spillway_engine::{clean_text, ResourceLimits};

use super::{filter, Confined, Launch, Sandbox};
use crate::machine::Machine;
use crate::process;
use crate::workspaces::exec::{self, Spec};

const PROGRAM: &str = "bwrap";
const SCOPES: &str = "systemd-run";
/// The first with `--disable-userns`.
const OLDEST: (u32, u32) = (0, 8);
/// The first `systemd-run` that may replace `$` in the arguments, and can be told not to.
const EXPANDS: u32 = 254;
/// The first whose scopes end as a whole when one of their programs exceeds the memory, and can be
/// told not to.
const ENDS_ALL: u32 = 253;
const LIMIT: Duration = Duration::from_secs(20);
const MEMORY_FOLDER_BYTES: u64 = 256 << 20;
const PERIOD_MICROSECONDS: f64 = 100_000.0;

/// What programs need of `/etc`: certificates, the cache of libraries, Debian's links to the
/// chosen version of a program. Never the folder itself, which holds settings and keys.
const ETC: [&str; 11] = [
    "/etc/alternatives",
    "/etc/ca-certificates",
    "/etc/crypto-policies",
    "/etc/ld.so.cache",
    "/etc/localtime",
    "/etc/mime.types",
    "/etc/pki/ca-trust/extracted",
    "/etc/pki/tls/cert.pem",
    "/etc/pki/tls/certs",
    "/etc/ssl/certs",
    "/etc/ssl/openssl.cnf",
];
/// The same, for a program that uses the network of the environment.
const NAMES: [&str; 2] = ["/etc/hosts", "/etc/resolv.conf"];
/// Links to `/usr` on a current system, folders on an older one.
const TOP: [&str; 5] = ["/bin", "/lib", "/lib32", "/lib64", "/sbin"];

/// Prints the limits of its own scope.
const READ_LIMITS: &str = "cd \"/sys/fs/cgroup$(cut -d: -f3- /proc/self/cgroup)\" && \
     cat memory.max memory.swap.max pids.max cpu.max";

pub struct Bubblewrap<'a> {
    machine: &'a Machine,
}

impl<'a> Bubblewrap<'a> {
    pub fn new(machine: &'a Machine) -> Self {
        Self { machine }
    }

    fn program(&self, name: &str) -> Result<std::path::PathBuf, String> {
        let missing = || format!("{name} is not installed");
        let found = self.machine.program(name).ok_or_else(missing)?;
        found.is_file().then_some(found).ok_or_else(missing)
    }

    /// `name --version`, as its numbers.
    async fn version(&self, name: &str) -> Result<Vec<u32>, String> {
        let program = self.program(name)?;
        let done = process::run(self.machine, &program, &["--version"], LIMIT).await;
        let said = done.map_err(|why| format!("{name}: {why}"))?.stdout;
        numbers(&said).ok_or_else(|| format!("{name} does not say its version"))
    }

    /// The scope of a program, up to that program.
    async fn scope(&self, limits: ResourceLimits) -> Result<Vec<String>, String> {
        let version = self.version(SCOPES).await?;
        Ok(scope(version[0], limits))
    }
}

impl Sandbox for Bubblewrap<'_> {
    async fn check(&self) -> Result<(), String> {
        let version = self.version(PROGRAM).await?;
        if (version[0], version.get(1).copied().unwrap_or(0)) < OLDEST {
            let (major, minor) = OLDEST;
            return Err(format!("{PROGRAM} is older than {major}.{minor}"));
        }
        // Small, and unlike the defaults of the system.
        let limits = ResourceLimits::new(0.5, 64 << 20, 50).map_err(|e| e.to_string())?;
        let mut args = self.scope(limits).await?;
        args.extend(["/bin/sh", "-c", READ_LIMITS].map(str::to_string));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let program = self.program(SCOPES)?;
        let done = process::run_with(self.machine, &program, &args, LIMIT, &[], true).await?;
        if done.code != Some(0) {
            return Err(format!(
                "the service manager of this account gives no scope ({}): it needs a session \
                 (`loginctl enable-linger`)",
                clean_text(done.stderr.trim(), 300)
            ));
        }
        applied(limits, &done.stdout)?;

        let argv = ["/bin/sh", "-c", ":"].map(str::to_string);
        let confined = Confined {
            mounts: &[],
            memory: &["/tmp"],
            workdir: Path::new("/"),
            env: &BTreeMap::new(),
            argv: &argv,
            network: false,
            limits,
        };
        let launch = self.launch(&confined).await?;
        let args: Vec<&OsStr> = launch.args.iter().map(OsString::as_os_str).collect();
        let spec = Spec {
            program: &launch.program,
            args: &args,
            cwd: Path::new("/"),
            env: &[],
            limit: LIMIT,
        };
        let mut said = String::new();
        let code = exec::stream_from(self.machine, &spec, launch.input.into(), &mut |line| {
            said.push_str(line);
            said.push(' ');
        })
        .await?;
        if code == Some(0) {
            return Ok(());
        }
        let said = clean_text(said.trim(), 300);
        let hint = match may_be_restricted(&said) {
            true => {
                "; user namespaces may be restricted here (on Ubuntu, the operator allows bwrap \
                 in AppArmor: see the documentation of the sandbox)"
            }
            false => "",
        };
        Err(format!("an empty sandbox does not start: {said}{hint}"))
    }

    async fn launch(&self, confined: &Confined<'_>) -> Result<Launch, String> {
        let input = filter_file()?;
        let bwrap = self.program(PROGRAM)?;
        let scope = self.scope(confined.limits).await?;
        let mut args: Vec<OsString> = scope.into_iter().map(OsString::from).collect();
        args.push(bwrap.into());
        args.extend(arguments(confined));
        args.extend(confined.argv.iter().map(OsString::from));
        Ok(Launch {
            program: self.program(SCOPES)?,
            args,
            input,
        })
    }
}

/// The numbers of the first word that begins with one: "bubblewrap 0.9.0", "systemd 257 (257.9-1)".
fn numbers(said: &str) -> Option<Vec<u32>> {
    let word = said
        .split_whitespace()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))?;
    let digits = |part: &str| {
        let end = part.find(|c: char| !c.is_ascii_digit());
        part[..end.unwrap_or(part.len())].parse().ok()
    };
    word.split('.').map(digits).collect()
}

fn scope(version: u32, limits: ResourceLimits) -> Vec<String> {
    let mut args: Vec<String> = ["--user", "--scope", "--quiet", "--collect"]
        .map(str::to_string)
        .to_vec();
    if version >= EXPANDS {
        args.push("--expand-environment=no".into());
    }
    if version >= ENDS_ALL {
        // A build that is too big fails; the agent goes on.
        args.push("--property=OOMPolicy=continue".into());
    }
    args.push(format!("--property=MemoryMax={}", limits.memory_bytes()));
    args.push("--property=MemorySwapMax=0".into());
    args.push(format!("--property=TasksMax={}", limits.pids()));
    // At least 1 %, in whole percents: what every version takes.
    let percent = (limits.cpus() * 100.0).round().max(1.0);
    args.push(format!("--property=CPUQuota={percent}%"));
    args.push("--".into());
    args
}

/// Whether the scope has the limits it was asked, from what [`READ_LIMITS`] prints: the service
/// manager says nothing of those it cannot apply.
fn applied(limits: ResourceLimits, said: &str) -> Result<(), String> {
    let mut lines = said.lines().map(str::trim);
    let mut next = || lines.next().unwrap_or_default();
    let number = |text: &str| text.parse::<u64>().ok();
    let mut missing = Vec::new();
    // Rounded down to a page.
    if number(next()).is_none_or(|memory| memory > limits.memory_bytes()) {
        missing.push("memory");
    }
    if number(next()) != Some(0) {
        missing.push("swap");
    }
    if number(next()) != Some(limits.pids().into()) {
        missing.push("processes");
    }
    let cpu = next();
    let mut cpu = cpu.split(' ').map(str::parse::<f64>);
    let share = match (cpu.next(), cpu.next()) {
        (Some(Ok(quota)), Some(Ok(period))) if period > 0.0 => quota / period,
        _ => f64::INFINITY,
    };
    if share > limits.cpus() + 1000.0 / PERIOD_MICROSECONDS {
        missing.push("CPU");
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the service manager of this account does not apply these limits: {} (it needs the \
         controllers memory, pids and cpu)",
        missing.join(", ")
    ))
}

/// The arguments of `bwrap`, up to the program.
fn arguments(confined: &Confined<'_>) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    let mut add = |words: &[&OsStr]| args.extend(words.iter().map(OsString::from));
    macro_rules! add {
        ($($word:expr),+) => { add(&[$(OsStr::new($word)),+]) };
    }
    // Each namespace by name: the short forms go on without the ones they cannot have.
    add!(
        "--unshare-user",
        "--disable-userns",
        "--assert-userns-disabled"
    );
    add!(
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--unshare-cgroup"
    );
    if !confined.network {
        add!("--unshare-net");
    }
    add!("--cap-drop", "ALL", "--new-session", "--die-with-parent");
    // The kernel ends all the others before the first process is seen as ended.
    add!("--as-pid-1");
    // The filter is the standard input, which the program does not get.
    add!("--seccomp", "0", "--hostname", "sandbox");
    add!("--clearenv");
    for (name, value) in confined.env {
        add!("--setenv", name, value);
    }

    add!("--ro-bind", "/usr", "/usr");
    for folder in TOP {
        match std::fs::read_link(folder) {
            Ok(target) => add!("--symlink", &target, folder),
            Err(_) => add!("--ro-bind-try", folder, folder),
        }
    }
    let names: &[&str] = if confined.network { &NAMES } else { &[] };
    for file in ETC.iter().chain(names) {
        add!("--ro-bind-try", file, file);
    }
    add!("--proc", "/proc", "--dev", "/dev");
    let size = MEMORY_FOLDER_BYTES.to_string();
    for folder in confined.memory {
        add!("--size", &size, "--tmpfs", folder);
    }
    for mount in confined.mounts {
        let how = if mount.writable {
            "--bind"
        } else {
            "--ro-bind"
        };
        add!(how, &mount.source, &mount.target);
    }
    add!("--remount-ro", "/", "--chdir", confined.workdir, "--");
    args
}

/// The filter of system calls, in a file that has no name.
fn filter_file() -> Result<File, String> {
    let program =
        filter::program().ok_or("the sandbox does not know the processor of this environment")?;
    in_memory(&program).map_err(|e| format!("cannot write the filter of system calls: {e}"))
}

#[cfg(target_os = "linux")]
fn in_memory(content: &[u8]) -> io::Result<File> {
    use std::io::{Seek, Write};
    let file = rustix::fs::memfd_create("spillway-filter", rustix::fs::MemfdFlags::CLOEXEC)?;
    let mut file = File::from(file);
    file.write_all(content)?;
    file.rewind()?;
    Ok(file)
}

#[cfg(not(target_os = "linux"))]
fn in_memory(_content: &[u8]) -> io::Result<File> {
    Err(io::Error::other("the sandbox only exists on Linux"))
}

/// Whether bubblewrap failed as it does when user namespaces are restricted: it gets none, or one
/// without any right, and then stops at the first step that needs one.
fn may_be_restricted(said: &str) -> bool {
    let words = ["uid map", "namespace", "not permitted", "Permission denied"];
    words.iter().any(|word| said.contains(word))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::sandbox::Mount;

    fn limits() -> ResourceLimits {
        ResourceLimits::new(1.5, 1 << 30, 100).unwrap()
    }

    #[test]
    fn a_restriction_of_user_namespaces_is_recognized() {
        for said in [
            "bwrap: setting up uid map: Permission denied",
            "bwrap: loopback: Failed RTM_NEWADDR: Operation not permitted",
            "bwrap: No permissions to create a new namespace",
        ] {
            assert!(may_be_restricted(said), "{said}");
        }
        for said in ["bwrap: execvp /bin/sh: No such file or directory", ""] {
            assert!(!may_be_restricted(said), "{said}");
        }
    }

    #[test]
    fn versions_are_read() {
        assert_eq!(numbers("bubblewrap 0.9.0\n"), Some(vec![0, 9, 0]));
        assert_eq!(
            numbers("systemd 257 (257.9-1~deb13u1)\n+PAM"),
            Some(vec![257])
        );
        assert_eq!(numbers("systemd 260~rc1 (260)"), Some(vec![260]));
        assert_eq!(numbers("none"), None);
    }

    #[test]
    fn a_scope_has_every_limit() {
        let args = scope(252, limits());
        for expected in [
            "--user",
            "--scope",
            "--property=MemoryMax=1073741824",
            "--property=MemorySwapMax=0",
            "--property=TasksMax=100",
            "--property=CPUQuota=150%",
        ] {
            assert!(args.iter().any(|a| a == expected), "{expected}: {args:?}");
        }
        assert_eq!(args.last().unwrap(), "--");
        let recent = |a: &String| a.starts_with("--expand") || a.contains("OOMPolicy");
        assert!(!args.iter().any(recent), "{args:?}");
        assert!(scope(253, limits()).contains(&"--property=OOMPolicy=continue".to_string()));
        assert!(scope(254, limits()).contains(&"--expand-environment=no".to_string()));
    }

    #[test]
    fn a_limit_that_is_not_applied_is_named() {
        applied(limits(), "1073741824\n0\n100\n150000 100000\n").unwrap();
        for (said, name) in [
            ("max\n0\n100\n150000 100000\n", "memory"),
            ("1073741824\nmax\n100\n150000 100000\n", "swap"),
            ("1073741824\n0\nmax\n150000 100000\n", "processes"),
            ("1073741824\n0\n100\nmax 100000\n", "CPU"),
            ("", "memory, swap, processes, CPU"),
        ] {
            let error = applied(limits(), said).unwrap_err();
            assert!(error.contains(&format!("limits: {name} (")), "{error}");
        }
    }

    #[test]
    fn a_sandbox_is_never_missing_a_wall() {
        let mounts = [
            Mount {
                source: "/srv/worktree".into(),
                target: "/workspace".into(),
                writable: true,
            },
            Mount::read_only("/srv/worktree/.git", "/workspace/.git"),
        ];
        let env = BTreeMap::from([("A".to_string(), "b c".to_string())]);
        let mut confined = Confined {
            mounts: &mounts,
            memory: &["/tmp"],
            workdir: Path::new("/workspace"),
            env: &env,
            argv: &[],
            network: false,
            limits: limits(),
        };
        let line = |confined: &Confined<'_>| {
            let words = arguments(confined).into_iter();
            let words: Vec<String> = words.map(|w| w.into_string().unwrap()).collect();
            format!(" {} ", words.join(" "))
        };
        let shown = line(&confined);
        for wall in [
            "--unshare-user --disable-userns --assert-userns-disabled",
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-uts",
            "--unshare-cgroup",
            "--unshare-net",
            "--cap-drop ALL",
            "--new-session",
            "--die-with-parent",
            "--seccomp 0",
            "--clearenv --setenv A b c",
            "--ro-bind /usr /usr",
            "--tmpfs /tmp --bind /srv/worktree /workspace --ro-bind /srv/worktree/.git \
             /workspace/.git --remount-ro /",
        ] {
            assert!(shown.contains(&format!(" {wall} ")), "{wall}: {shown}");
        }
        // Nothing more of the environment than what is listed above.
        for hidden in [
            "-try /etc ",
            "/etc/spillway",
            "/etc/resolv.conf",
            "/home",
            "/run",
            "/var",
        ] {
            assert!(!shown.contains(hidden), "{hidden}: {shown}");
        }
        assert_eq!(shown.matches(" --bind ").count(), 1);

        confined.network = true;
        let shown = line(&confined);
        assert!(!shown.contains("--unshare-net"));
        assert!(shown.contains("/etc/resolv.conf"));
    }
}
