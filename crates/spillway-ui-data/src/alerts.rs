//! What the system is told: which notifications become an alert of the desktop, and its text.
//!
//! An alert can be read on a locked screen. It says what happened and where, never a title, a
//! branch, a label, a command or a message: those come from an agent or a repository.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{Ended, Issue, Notice, Status, Waiting, What};

/// Alerts given one by one at a time; more are told as a number.
const MAX_ALERTS: usize = 3;
/// A measure or a connection that comes and goes is not told again within this time (seconds).
const QUIET: i64 = 30 * 60;
/// Longer than a notice is given: a forgotten identifier never comes back.
const KEPT: i64 = 90 * 86_400;
const MAX_NAME_BYTES: usize = 80;
/// Before the environment and the key of a command, among what was already seen.
const COMMAND: &str = "command:";

/// What the operator chose, in `ui.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Notifications {
    pub task_done: bool,
    pub task_failed: bool,
    pub review: bool,
    pub approval: bool,
    /// Commands of a project wait for the approval of the operator.
    pub commands: bool,
    pub run_failed: bool,
    pub threshold: bool,
    pub unreachable: bool,
    pub pull_request_merged: bool,
    pub update: bool,
    /// The icon in the notification area.
    pub tray: bool,
    /// Closing the window leaves the application running. Needs the icon.
    pub background: bool,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            task_done: true,
            task_failed: true,
            review: true,
            approval: true,
            commands: true,
            run_failed: true,
            threshold: true,
            unreachable: true,
            pull_request_merged: false,
            update: false,
            tray: true,
            background: true,
        }
    }
}

impl Notifications {
    pub fn untouched(&self) -> bool {
        *self == Self::default()
    }

    /// Whether anything needs the environments to be read while nobody looks at the window.
    pub fn watching(&self) -> bool {
        self.tray
            || self.task_done
            || self.task_failed
            || self.review
            || self.approval
            || self.commands
            || self.run_failed
            || self.threshold
            || self.unreachable
            || self.pull_request_merged
            || self.update
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub body: String,
}

/// The notifications already seen by the watcher, told or not, and when.
pub type Told = BTreeMap<String, i64>;

/// A name as an alert may show it. Some desktops read markup in an alert, and a name that is not
/// a plain one could say anything.
fn plain(name: &str) -> Option<&str> {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"._-/".contains(&b);
    ((1..=MAX_NAME_BYTES).contains(&name.len()) && name.bytes().all(allowed)).then_some(name)
}

fn alert(title: &str, body: Option<String>) -> Alert {
    Alert {
        title: title.into(),
        body: body.unwrap_or_else(|| "Ouvrez Spillway pour le détail.".into()),
    }
}

/// `None`: not a case the system is told about, or one that is turned off.
fn of_issue(issue: &Issue, on: &Notifications) -> Option<Alert> {
    // An environment without a name goes by its address, which stays in the window.
    let name = plain(&issue.environment).filter(|_| issue.named);
    let place = name.map(|n| format!("Environnement {n}"));
    let measure = |what: &str, value: u64| {
        let body = name.map(|n| format!("{what} de {n} à {value} %"));
        on.threshold.then(|| alert("Seuil dépassé", body))
    };
    match &issue.what {
        What::TaskFailed { .. } => on.task_failed.then(|| alert("Tâche en échec", place)),
        What::TaskReview { .. } => on.review.then(|| alert("Revue en attente", place)),
        What::TaskPublish { .. } => on.review.then(|| alert("Une tâche est à publier", place)),
        What::TaskDecide { .. } => on
            .review
            .then(|| alert("Une pull request a été fermée sans fusion", place)),
        What::TaskApproval { .. } => on
            .approval
            .then(|| alert("Une tâche attend votre validation", place)),
        // Neither the command nor its project: the window shows what is approved.
        What::Commands { commands } => on.commands.then(|| {
            let title = match commands.len() {
                1 => "Une commande attend votre accord",
                _ => "Des commandes attendent votre accord",
            };
            alert(title, place)
        }),
        What::Cpu { value, .. } => measure("CPU", *value),
        What::Memory { value, .. } => measure("Mémoire", *value),
        What::Status {
            status: Status::Stale,
            ..
        } => on
            .unreachable
            .then(|| alert("Environnement injoignable", name.map(String::from))),
        // Refused by the environment, or failed there.
        What::Update { .. } => on.update.then(|| alert("Mise à jour non installée", place)),
        _ => None,
    }
}

fn of_notice(notice: &Notice, on: &Notifications) -> Option<Alert> {
    let project = |p: &str| plain(p).map(|p| format!("Projet {p}"));
    match &notice.what {
        Ended::RunFailed { project: p, .. } => {
            on.run_failed.then(|| alert("Run en échec", project(p)))
        }
        Ended::PullRequestMerged { project: p, .. } if on.pull_request_merged => {
            Some(alert("PR fusionnée", project(p)))
        }
        // The task is finished all the same.
        Ended::TaskDone { project: p, .. } | Ended::PullRequestMerged { project: p, .. } => {
            on.task_done.then(|| alert("Tâche terminée", project(p)))
        }
        Ended::UpdateAvailable { .. } => on.update.then(|| {
            let place = plain(&notice.environment).map(|n| format!("Environnement {n}"));
            alert("Mise à jour disponible", place)
        }),
        Ended::EnvironmentUpdated { .. } => None,
    }
}

/// The identifier without its occurrence.
fn condition(id: &str) -> &str {
    id.rsplit_once('/').map_or(id, |(key, _)| key)
}

/// The commands an issue asks to approve, as they are kept among what was already seen.
fn commands(issue: &Issue) -> Vec<String> {
    let What::Commands { commands } = &issue.what else {
        return Vec::new();
    };
    let key = |c: &Waiting| format!("{COMMAND}{}/{}", issue.environment, c.key());
    commands.iter().map(key).collect()
}

/// What to tell now, and what is then known. `told` is `None` the first time: what is already
/// there is on the screen, and nothing is told. Neither is what was read in the window, what came
/// while alerts were paused, nor what came while its case was off: turning it on tells no past.
pub fn alerts(
    on: &Notifications,
    paused: bool,
    issues: &[Issue],
    notices: &[Notice],
    told: Option<Told>,
    now: i64,
) -> (Told, Vec<Alert>) {
    let first = told.is_none();
    let mut told = told.unwrap_or_default();
    let recent: BTreeSet<String> = told
        .iter()
        .filter(|(_, at)| now - **at < QUIET)
        .map(|(id, _)| condition(id).to_string())
        .collect();
    let waiting: BTreeSet<String> = issues.iter().flat_map(commands).collect();
    // One approved among several makes another issue of the rest, which is not news.
    let rest: BTreeSet<&str> = issues
        .iter()
        .filter(|issue| {
            let asked = commands(issue);
            !asked.is_empty() && asked.iter().all(|c| told.contains_key(c))
        })
        .map(|issue| issue.id.as_str())
        .collect();
    let mut found = Vec::new();
    let mut current = BTreeSet::new();
    let mut see = |id: &str, read: bool, flaps: bool, alert: Option<Alert>| {
        current.insert(id.to_string());
        if told.contains_key(id) {
            return;
        }
        told.insert(id.to_string(), now);
        let quiet = flaps && recent.contains(condition(id));
        if !first && !paused && !read && !quiet {
            found.extend(alert);
        }
    };
    for issue in issues {
        let flaps = matches!(
            issue.what,
            What::Cpu { .. } | What::Memory { .. } | What::Status { .. }
        );
        let alert = of_issue(issue, on).filter(|_| !rest.contains(issue.id.as_str()));
        see(&issue.id, issue.read, flaps, alert);
    }
    for notice in notices {
        see(&notice.id, notice.read, false, of_notice(notice, on));
    }
    // Forgotten once approved: the same command asked again is news.
    told.retain(|id, at| match id.starts_with(COMMAND) {
        true => waiting.contains(id),
        false => current.contains(id) || now - *at < KEPT,
    });
    for command in waiting {
        told.entry(command).or_insert(now);
    }
    if found.len() > MAX_ALERTS {
        let body = format!("{} nouvelles notifications", found.len());
        found = vec![alert("Spillway", Some(body))];
    }
    (told, found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Severity, Tone};

    const NOW: i64 = 1_800_000_000;

    fn issue(id: &str, what: What) -> Issue {
        Issue {
            id: id.into(),
            severity: Severity::Danger,
            environment: "dev-1".into(),
            named: true,
            since: "2026-12-26T10:00:00Z".into(),
            read: false,
            what,
        }
    }

    fn notice(id: &str, what: Ended) -> Notice {
        Notice {
            id: id.into(),
            at: "2026-12-26T10:00:00Z".into(),
            severity: Tone::Info,
            environment: "dev-1".into(),
            read: false,
            what,
        }
    }

    fn failed() -> What {
        What::TaskFailed {
            task: "t-1".into(),
            title: "<b>secret title</b>".into(),
            error: Some("model output".into()),
        }
    }

    fn cpu() -> What {
        What::Cpu {
            value: 92,
            threshold: 85,
        }
    }

    fn merged() -> Ended {
        Ended::PullRequestMerged {
            task: "t-1".into(),
            project: "demo".into(),
            title: Some("secret title".into()),
            number: 8,
        }
    }

    fn tell(on: &Notifications, issues: &[Issue], notices: &[Notice]) -> Vec<Alert> {
        alerts(on, false, issues, notices, Some(Told::new()), NOW).1
    }

    #[test]
    fn each_case_has_its_switch_and_never_shows_what_an_agent_wrote() {
        let on = Notifications::default();
        let stale = What::Status {
            status: Status::Stale,
            code: None,
            reason: Some("secret".into()),
        };
        let title = || ("t-1".to_string(), "secret title".to_string());
        let (task, name) = title();
        let review = What::TaskReview { task, title: name };
        let (task, name) = title();
        let publish = What::TaskPublish {
            task,
            title: name,
            project: "secret".into(),
        };
        let (task, name) = title();
        let decide = What::TaskDecide {
            task,
            title: name,
            project: "secret".into(),
            number: 7,
        };
        let (task, name) = title();
        let approval = What::TaskApproval { task, title: name };
        let one = |n: &str| Waiting {
            project: "secret".into(),
            command: "rm -rf secret".into(),
            fingerprint: n.into(),
        };
        let command = What::Commands {
            commands: vec![one("1")],
        };
        let commands = What::Commands {
            commands: vec![one("1"), one("2")],
        };
        let update = What::Update {
            version: "0.2.0".into(),
            message: Some("secret".into()),
        };
        type Switch = fn(&mut Notifications) -> &mut bool;
        let issues: [(What, Switch, bool, &str, &str); 11] = [
            (
                failed(),
                |n| &mut n.task_failed,
                true,
                "Tâche en échec",
                "Environnement dev-1",
            ),
            (
                review,
                |n| &mut n.review,
                true,
                "Revue en attente",
                "Environnement dev-1",
            ),
            (
                publish,
                |n| &mut n.review,
                true,
                "Une tâche est à publier",
                "Environnement dev-1",
            ),
            (
                decide,
                |n| &mut n.review,
                true,
                "Une pull request a été fermée sans fusion",
                "Environnement dev-1",
            ),
            (
                approval,
                |n| &mut n.approval,
                true,
                "Une tâche attend votre validation",
                "Environnement dev-1",
            ),
            (
                command,
                |n| &mut n.commands,
                true,
                "Une commande attend votre accord",
                "Environnement dev-1",
            ),
            (
                commands,
                |n| &mut n.commands,
                true,
                "Des commandes attendent votre accord",
                "Environnement dev-1",
            ),
            (
                cpu(),
                |n| &mut n.threshold,
                true,
                "Seuil dépassé",
                "CPU de dev-1 à 92 %",
            ),
            (
                What::Memory {
                    value: 90,
                    threshold: 85,
                },
                |n| &mut n.threshold,
                true,
                "Seuil dépassé",
                "Mémoire de dev-1 à 90 %",
            ),
            (
                stale,
                |n| &mut n.unreachable,
                true,
                "Environnement injoignable",
                "dev-1",
            ),
            (
                update,
                |n| &mut n.update,
                false,
                "Mise à jour non installée",
                "Environnement dev-1",
            ),
        ];
        let run = Ended::RunFailed {
            run: "r".into(),
            project: "group/demo".into(),
            label: "secret".into(),
            state: "failed".into(),
        };
        let done = Ended::TaskDone {
            task: "t".into(),
            project: "demo".into(),
            title: Some("secret title".into()),
        };
        let newer = Ended::UpdateAvailable {
            version: "0.2.0".into(),
        };
        let ended: [(Ended, Switch, bool, &str, &str); 4] = [
            (
                run,
                |n| &mut n.run_failed,
                true,
                "Run en échec",
                "Projet group/demo",
            ),
            (
                done,
                |n| &mut n.task_done,
                true,
                "Tâche terminée",
                "Projet demo",
            ),
            (
                merged(),
                |n| &mut n.pull_request_merged,
                false,
                "PR fusionnée",
                "Projet demo",
            ),
            (
                newer,
                |n| &mut n.update,
                false,
                "Mise à jour disponible",
                "Environnement dev-1",
            ),
        ];
        let check = |tell: &dyn Fn(&Notifications) -> Vec<Alert>,
                     switch: Switch,
                     default,
                     title: &str,
                     body: &str| {
            assert_eq!(*switch(&mut on.clone()), default, "{title}");
            let mut on = on.clone();
            *switch(&mut on) = true;
            let expected = Alert {
                title: title.into(),
                body: body.into(),
            };
            assert_eq!(tell(&on), [expected]);
            *switch(&mut on) = false;
            on.task_done = false;
            assert_eq!(tell(&on), []);
        };
        for (what, switch, default, title, body) in issues {
            check(
                &|on| tell(on, &[issue("a", what.clone())], &[]),
                switch,
                default,
                title,
                body,
            );
        }
        for (what, switch, default, title, body) in ended {
            check(
                &|on| tell(on, &[], &[notice("a", what.clone())]),
                switch,
                default,
                title,
                body,
            );
        }
    }

    #[test]
    fn a_merged_task_is_told_as_finished_while_merges_are_not_told() {
        let on = Notifications::default();
        assert_eq!(
            tell(&on, &[], &[notice("a", merged())])[0].title,
            "Tâche terminée"
        );
    }

    #[test]
    fn a_name_that_is_not_plain_and_an_address_stay_in_the_window() {
        let on = Notifications::default();
        let mut odd = issue("a", failed());
        odd.environment = "<img src=x>".into();
        let mut address = issue("b", failed());
        address.environment = "server.example.org".into();
        address.named = false;
        for alert in tell(&on, &[odd, address], &[]) {
            assert_eq!(alert.body, "Ouvrez Spillway pour le détail.");
        }
        for name in ["", "a b", "a&b", "é", &"a".repeat(81)] {
            assert_eq!(plain(name), None, "{name}");
        }
    }

    #[test]
    fn nothing_past_read_paused_or_turned_off_is_told_later() {
        let on = Notifications::default();
        let one = [issue("dev-1/task-failed/t-1/x", failed())];
        // The first time.
        let (told, said) = alerts(&on, false, &one, &[], None, NOW);
        assert_eq!(said, []);
        assert_eq!(alerts(&on, false, &one, &[], Some(told), NOW + 60).1, []);
        // Paused, then resumed.
        let (told, said) = alerts(&on, true, &one, &[], Some(Told::new()), NOW);
        assert_eq!(said, []);
        assert_eq!(alerts(&on, false, &one, &[], Some(told), NOW + 60).1, []);
        // Turned off, then on.
        let off = Notifications {
            task_failed: false,
            ..on.clone()
        };
        let (told, _) = alerts(&off, false, &one, &[], Some(Told::new()), NOW);
        assert_eq!(alerts(&on, false, &one, &[], Some(told), NOW + 60).1, []);
        // Read in the window.
        let mut read = one.clone();
        read[0].read = true;
        assert_eq!(tell(&on, &read, &[]), []);
    }

    #[test]
    fn what_comes_and_goes_is_told_once_in_half_an_hour() {
        let on = Notifications::default();
        let at = |occurrence: &str| [issue(&format!("dev-1/cpu/-/{occurrence}"), cpu())];
        let (told, said) = alerts(&on, false, &at("1"), &[], Some(Told::new()), NOW);
        assert_eq!(said.len(), 1);
        let (told, said) = alerts(&on, false, &at("2"), &[], Some(told), NOW + 300);
        assert_eq!(said, []);
        let (_, said) = alerts(&on, false, &at("3"), &[], Some(told), NOW + 300 + QUIET);
        assert_eq!(said.len(), 1);
        // A task that fails again is told again.
        let task = |n: &str| [issue(&format!("dev-1/task-failed/t-1/{n}"), failed())];
        let (told, _) = alerts(&on, false, &task("1"), &[], Some(Told::new()), NOW);
        assert_eq!(
            alerts(&on, false, &task("2"), &[], Some(told), NOW + 60)
                .1
                .len(),
            1
        );
    }

    #[test]
    fn only_a_command_not_seen_yet_is_told() {
        let on = Notifications::default();
        // As the attention names them: another set of commands is another issue.
        let asked = |prints: &[&str], occurrence: &str| {
            let id = format!("dev-1/commands/{}/{occurrence}", prints.concat());
            let commands = prints.iter().map(|print| Waiting {
                project: "demo".into(),
                command: "workspace.up".into(),
                fingerprint: (*print).into(),
            });
            [issue(
                &id,
                What::Commands {
                    commands: commands.collect(),
                },
            )]
        };
        let mut told = Some(Told::new());
        let mut tells = |issues: &[Issue], after: i64| {
            let (known, said) = alerts(&on, false, issues, &[], told.take(), NOW + after);
            told = Some(known);
            said.len()
        };
        assert_eq!(tells(&asked(&["a", "b"], "1"), 0), 1);
        assert_eq!(tells(&asked(&["a", "b"], "1"), 60), 0);
        assert_eq!(
            tells(&asked(&["b"], "2"), 120),
            0,
            "one of the two approved"
        );
        assert_eq!(tells(&asked(&["b", "c"], "3"), 180), 1, "another content");
        assert_eq!(tells(&[], 240), 0);
        assert_eq!(tells(&asked(&["b"], "4"), 300), 1, "asked again");
        // Not known for a while, as when the environment does not answer: the same issue.
        assert_eq!(tells(&[], 360), 0);
        assert_eq!(tells(&asked(&["b"], "4"), 420), 0);
        // The same command of another environment is approved there.
        let mut other = asked(&["b"], "4");
        other[0].id = "dev-2/commands/b/4".into();
        other[0].environment = "dev-2".into();
        assert_eq!(tells(&[other, asked(&["b"], "4")].concat(), 480), 1);
    }

    #[test]
    fn the_same_content_is_told_for_each_project_and_each_command() {
        let on = Notifications::default();
        let asked = |commands: &[(&str, &str)]| {
            let id = format!("dev-1/commands/{commands:?}/1");
            let commands = commands.iter().map(|(project, command)| Waiting {
                project: (*project).into(),
                command: (*command).into(),
                fingerprint: "same".into(),
            });
            let commands = commands.collect();
            [issue(&id, What::Commands { commands })]
        };
        let (a, b) = (("a", "workspace.up"), ("b", "workspace.up"));
        let down = ("a", "workspace.down");
        for other in [b, down] {
            let (told, _) = alerts(&on, false, &asked(&[a]), &[], Some(Told::new()), NOW);
            let (told, said) = alerts(&on, false, &asked(&[a, other]), &[], Some(told), NOW + 60);
            assert_eq!(said.len(), 1, "{other:?}");
            let (_, said) = alerts(&on, false, &asked(&[other]), &[], Some(told), NOW + 120);
            assert_eq!(said, [], "{other:?}");
        }
    }

    #[test]
    fn many_at_once_are_told_as_a_number_and_old_ones_are_forgotten() {
        let on = Notifications::default();
        let many: Vec<Issue> = (0..4).map(|n| issue(&format!("i{n}"), failed())).collect();
        let (told, said) = alerts(&on, false, &many, &[], Some(Told::new()), NOW);
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].body, "4 nouvelles notifications");
        // Gone for a while, as when an environment is silent, then back.
        let (told, _) = alerts(&on, false, &many[..1], &[], Some(told), NOW + 86_400);
        assert_eq!(told.len(), 4);
        let (told, _) = alerts(&on, false, &many[..1], &[], Some(told), NOW + KEPT);
        assert_eq!(told.len(), 1);
    }

    #[test]
    fn it_watches_unless_everything_is_off() {
        assert!(Notifications::default().watching());
        let off: Notifications = serde_json::from_value(serde_json::json!({
            "task_done": false, "task_failed": false, "review": false, "approval": false,
            "commands": false,
            "run_failed": false, "threshold": false, "unreachable": false, "tray": false,
        }))
        .unwrap();
        assert!(!off.watching());
    }
}
