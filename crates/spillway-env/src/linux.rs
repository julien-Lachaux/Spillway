//! The Linux adapter: `/proc`, `/etc/os-release` and systemd. Nothing else in the crate knows
//! about them.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use spillway_common::environment::EnvironmentStats;
use spillway_engine::{clean_text, Timestamp};

use crate::machine::{read_bounded, Machine};
use crate::process;
use crate::workspaces::store::write_atomically;

/// `/proc/stat` has one line per CPU and per interrupt: large on a large machine.
const MAX_PROC_BYTES: u64 = 4 << 20;
const MAX_OS_RELEASE_BYTES: u64 = 64 * 1024;
const MAX_OS_NAME_CHARS: usize = 100;
/// Time between the two readings of the CPU counters.
const CPU_INTERVAL: Duration = Duration::from_millis(250);
const SERVICE_LIMIT: Duration = Duration::from_secs(10);

/// `PRETTY_NAME` of `/etc/os-release`.
pub fn os_name(machine: &Machine) -> Option<String> {
    let bytes = read_bounded(&machine.path("etc/os-release"), MAX_OS_RELEASE_BYTES).ok()?;
    parse_os_name(&String::from_utf8_lossy(&bytes))
}

fn parse_os_name(text: &str) -> Option<String> {
    let value = text
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))?;
    let name = clean_text(value.trim().trim_matches(['"', '\'']), MAX_OS_NAME_CHARS);
    (!name.is_empty()).then_some(name)
}

/// The machine's own name, as `hostname` prints it, when it is one.
pub fn host_name(machine: &Machine) -> Option<String> {
    let bytes = read_bounded(&machine.path("proc/sys/kernel/hostname"), 256).ok()?;
    let name = String::from_utf8(bytes).ok()?.trim().to_string();
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    (!name.is_empty() && name.chars().all(plain)).then_some(name)
}

/// Whether a service of this account runs.
pub async fn service_active(machine: &Machine, unit: &str) -> Result<bool, String> {
    let program = machine
        .program("systemctl")
        .ok_or("systemctl is not installed")?;
    let args = ["--user", "is-active", "--quiet", unit];
    let done = process::run(machine, &program, &args, SERVICE_LIMIT).await?;
    Ok(done.code == Some(0))
}

/// Longer than a unit takes to start or to give up.
const CONTROL_LIMIT: Duration = Duration::from_secs(120);

/// `systemctl --user <args>`, which must succeed.
pub async fn service_control(machine: &Machine, args: &[&str]) -> Result<(), String> {
    let program = machine
        .program("systemctl")
        .ok_or("systemctl is not installed")?;
    let args = [&["--user"], args].concat();
    let done = process::run_with(machine, &program, &args, CONTROL_LIMIT, &[], true).await?;
    match done.code {
        Some(0) => Ok(()),
        _ => Err(format!(
            "systemctl {} failed: {}",
            args.join(" "),
            clean_text(done.stderr.trim(), 300)
        )),
    }
}

const COLLECTOR_DIR: &str = ".config/systemd/user";
/// The user service of the metrics collector.
pub const COLLECTOR_UNIT: &str = "spillway-env-metrics.service";
/// First line of the unit: a file without it is someone else's.
const COLLECTOR_MARKER: &str = "# Managed by spillway-env - do not edit by hand.";
const MAX_UNIT_BYTES: u64 = 64 * 1024;

/// Where the unit of the collector goes. A file there that this program did not write is
/// refused: it is not ours to replace.
pub fn collector_file(machine: &Machine) -> Result<PathBuf, String> {
    let file = machine
        .in_home(COLLECTOR_DIR)
        .ok_or("the home folder of the account is not known")?
        .join(COLLECTOR_UNIT);
    match read_bounded(&file, MAX_UNIT_BYTES) {
        Ok(bytes) if bytes.starts_with(COLLECTOR_MARKER.as_bytes()) => Ok(file),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(file),
        _ => Err(format!(
            "{} was not written by spillway-env: move it away first",
            file.display()
        )),
    }
}

/// Write the user unit of the collector, enable it and (re)start it. Nothing needs root.
pub async fn install_collector(machine: &Machine) -> Result<String, String> {
    let program = std::env::current_exe()
        .map_err(|e| format!("cannot find the path of spillway-env: {e}"))?;
    let unit = collector_unit(&program)?;
    let file = collector_file(machine)?;
    write_atomically(&file, unit.as_bytes(), 0o644)
        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    for args in [
        &["daemon-reload"][..],
        &["enable", COLLECTOR_UNIT],
        // Also replaces a collector of an earlier version.
        &["restart", COLLECTOR_UNIT],
    ] {
        service_control(machine, args).await?;
    }
    Ok(format!("{COLLECTOR_UNIT} is installed and started\n"))
}

fn collector_unit(program: &Path) -> Result<String, String> {
    let path = program
        .to_str()
        .filter(|p| !p.chars().any(char::is_control))
        .ok_or("the path of spillway-env cannot be written in a unit")?;
    // Quoted for systemd, which also expands `%` and `$`.
    let path = path
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");
    Ok(format!(
        "{COLLECTOR_MARKER}\n\
         [Unit]\n\
         Description=Spillway: CPU and memory history of this environment\n\
         \n\
         [Service]\n\
         ExecStart=\"{path}\" metrics collect\n\
         Restart=always\n\
         RestartSec=10\n\
         Nice=10\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n"
    ))
}

const SYSTEM_UNIT_DIR: &str = "etc/systemd/system";
/// The root service that applies requests and updates.
pub const UPDATE_UNIT: &str = "spillway-env-update.service";
const UPDATE_PATH: &str = "spillway-env-update.path";
const UPDATE_TIMER: &str = "spillway-env-update.timer";

/// The three units: the service, started when a request arrives and by a timer. The timer also
/// retries what waits for an idle moment; releases are looked up once a day.
fn update_units(agent_user: &str) -> Result<[(&'static str, String); 3], String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    if agent_user.is_empty() || !agent_user.chars().all(plain) {
        return Err("the name of the agent account cannot be written in a unit".into());
    }
    let unit = |text: String| format!("{COLLECTOR_MARKER}\n{text}");
    Ok([
        (
            UPDATE_UNIT,
            unit(format!(
                "[Unit]\n\
                 Description=Spillway: requests and updates of this environment\n\
                 Wants=network-online.target\n\
                 After=network-online.target\n\
                 \n\
                 [Service]\n\
                 Type=oneshot\n\
                 ExecStart=/{}/spillway-env self-update --agent-user {agent_user}\n",
                crate::update::BIN_DIR
            )),
        ),
        (
            UPDATE_PATH,
            unit(format!(
                "[Unit]\n\
                 Description=Spillway: a request was dropped\n\
                 \n\
                 [Path]\n\
                 PathChanged=/{}\n\
                 \n\
                 [Install]\n\
                 WantedBy=multi-user.target\n",
                crate::requests::REQUESTS_DIR
            )),
        ),
        (
            UPDATE_TIMER,
            unit(
                "[Unit]\n\
                 Description=Spillway: look for updates\n\
                 \n\
                 [Timer]\n\
                 OnBootSec=5min\n\
                 OnUnitInactiveSec=5min\n\
                 \n\
                 [Install]\n\
                 WantedBy=timers.target\n"
                    .into(),
            ),
        ),
    ])
}

/// Write and enable the units of the update service, as root. A file that this program did not
/// write is not replaced.
pub async fn install_update_service(machine: &Machine, agent_user: &str) -> Result<(), String> {
    let folder = machine.path(SYSTEM_UNIT_DIR);
    let units = update_units(agent_user)?;
    for (name, _) in &units {
        let file = folder.join(name);
        match read_bounded(&file, MAX_UNIT_BYTES) {
            Ok(bytes) if bytes.starts_with(COLLECTOR_MARKER.as_bytes()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => {
                return Err(format!(
                    "{} was not written by spillway-env: move it away first",
                    file.display()
                ))
            }
        }
    }
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    for (name, text) in units {
        let file = folder.join(name);
        std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    }
    let program = machine
        .program("systemctl")
        .ok_or("systemctl is not installed")?;
    for args in [
        &["daemon-reload"][..],
        &["enable", "--now", UPDATE_PATH, UPDATE_TIMER],
    ] {
        let done = process::run_with(machine, &program, args, CONTROL_LIMIT, &[], true).await?;
        if done.code != Some(0) {
            return Err(format!(
                "systemctl {} failed: {}",
                args.join(" "),
                clean_text(done.stderr.trim(), 300)
            ));
        }
    }
    Ok(())
}

/// The CPU counters since the machine started.
pub fn cpu(machine: &Machine) -> Result<Cpu, String> {
    read(&machine.path("proc"), "stat", parse_cpu)
}

/// The memory in use now.
pub fn memory(machine: &Machine) -> Result<Memory, String> {
    read(&machine.path("proc"), "meminfo", parse_memory)
}

/// One sample of the whole machine.
pub async fn stats(machine: &Machine) -> Result<EnvironmentStats, String> {
    let proc = machine.path("proc");
    let before = read(&proc, "stat", parse_cpu)?;
    tokio::time::sleep(CPU_INTERVAL).await;
    let after = read(&proc, "stat", parse_cpu)?;
    let memory = read(&proc, "meminfo", parse_memory)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| Timestamp::from_unix(i64::try_from(d.as_secs()).ok()?))
        .ok_or("the clock of the environment is wrong")?;
    Ok(EnvironmentStats {
        cpu_percent: cpu_percent(&before, &after),
        cpus: after.cpus,
        mem_used_bytes: memory.used,
        mem_total_bytes: memory.total,
        sampled_at: now.to_string(),
    })
}

fn read<T>(proc: &Path, name: &str, parse: fn(&str) -> Option<T>) -> Result<T, String> {
    let bytes = read_bounded(&proc.join(name), MAX_PROC_BYTES)
        .map_err(|e| format!("cannot read /proc/{name}: {e}"))?;
    parse(&String::from_utf8_lossy(&bytes))
        .ok_or_else(|| format!("/proc/{name} has an unexpected format"))
}

/// Counters since the machine started, in ticks, all CPUs together.
#[derive(Debug, PartialEq, Eq)]
pub struct Cpu {
    busy: u64,
    idle: u64,
    cpus: u32,
}

fn parse_cpu(text: &str) -> Option<Cpu> {
    let mut lines = text.lines();
    // user nice system idle iowait irq softirq steal; the guest times that follow are already
    // part of user and nice.
    let ticks: Vec<u64> = lines
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace()
        .take(8)
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    let idle = ticks.get(3)?.saturating_add(*ticks.get(4)?);
    let total = ticks.iter().fold(0u64, |sum, n| sum.saturating_add(*n));
    let cpus = lines.take_while(|l| l.starts_with("cpu")).count();
    Some(Cpu {
        busy: total.saturating_sub(idle),
        idle,
        cpus: u32::try_from(cpus).ok().filter(|n| *n > 0)?,
    })
}

/// One decimal. The kernel's idle counters may go back a little: never below 0.
pub fn cpu_percent(before: &Cpu, after: &Cpu) -> f64 {
    let busy = after.busy.saturating_sub(before.busy) as f64;
    let idle = after.idle.saturating_sub(before.idle) as f64;
    if busy + idle == 0.0 {
        return 0.0;
    }
    (busy / (busy + idle) * 1000.0).round() / 10.0
}

#[derive(Debug, PartialEq, Eq)]
pub struct Memory {
    pub used: u64,
    total: u64,
}

/// Used: what is not available to a new program (caches are available).
fn parse_memory(text: &str) -> Option<Memory> {
    let bytes = |name: &str| -> Option<u64> {
        let line = text.lines().find_map(|l| l.strip_prefix(name))?;
        let kib: u64 = line
            .strip_prefix(':')?
            .trim()
            .strip_suffix("kB")?
            .trim()
            .parse()
            .ok()?;
        kib.checked_mul(1024)
    };
    let total = bytes("MemTotal")?;
    Some(Memory {
        used: total.saturating_sub(bytes("MemAvailable")?),
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAT: &str = "cpu  100 10 50 800 40 0 0 0 60 0\ncpu0 50 5 25 400 20 0 0 0 30 0\n\
                        cpu1 50 5 25 400 20 0 0 0 30 0\nintr 12345\ncpufreq x\n";

    #[test]
    fn cpu_counters_are_read_without_counting_guests_twice() {
        assert_eq!(
            parse_cpu(STAT),
            Some(Cpu {
                busy: 160,
                idle: 840,
                cpus: 2
            })
        );
        for bad in [
            "",
            "intr 1",
            "cpu  1 2 3",
            "cpu  1 2 x 4 5",
            "cpu  1 2 3 4 5\nintr 1",
        ] {
            assert_eq!(parse_cpu(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn cpu_use_is_a_share_of_the_interval() {
        let at = |busy, idle| Cpu {
            busy,
            idle,
            cpus: 1,
        };
        assert_eq!(cpu_percent(&at(100, 100), &at(125, 175)), 25.0);
        assert_eq!(cpu_percent(&at(0, 0), &at(1, 2)), 33.3);
        assert_eq!(cpu_percent(&at(5, 5), &at(5, 5)), 0.0);
        assert_eq!(cpu_percent(&at(5, 5), &at(6, 4)), 100.0);
    }

    #[test]
    fn used_memory_leaves_the_caches_out() {
        let text = "MemTotal:       1000 kB\nMemFree:   100 kB\nMemAvailable:    600 kB\n";
        assert_eq!(
            parse_memory(text),
            Some(Memory {
                used: 400 * 1024,
                total: 1000 * 1024
            })
        );
        for bad in [
            "",
            "MemTotal: 1 kB",
            "MemTotal: x kB\nMemAvailable: 1 kB",
            "MemTotal: 99999999999999999999 kB\nMemAvailable: 1 kB",
        ] {
            assert_eq!(parse_memory(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_unit_runs_this_program_whatever_its_path() {
        let unit = collector_unit(Path::new("/opt/a b/%h$X\"/spillway-env")).unwrap();
        assert!(
            unit.contains("ExecStart=\"/opt/a b/%%h$$X\\\"/spillway-env\" metrics collect\n"),
            "{unit}"
        );
        assert!(collector_unit(Path::new("/a\nExecStartPre=x")).is_err());
    }

    #[test]
    fn the_os_name_is_unquoted_and_cleaned() {
        assert_eq!(
            parse_os_name("ID=debian\nPRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\n").unwrap(),
            "Debian GNU/Linux 13 (trixie)"
        );
        assert_eq!(parse_os_name("PRETTY_NAME=a\u{1b}[31mb").unwrap(), "a[31mb");
        assert_eq!(parse_os_name("ID=x\n"), None);
        assert_eq!(parse_os_name("PRETTY_NAME=\"\"\n"), None);
    }
}
