//! `check`: offline and read-only. It compares the project with its lock, and never runs anything
//! that comes from the project.

use spillway_project::definition::{read_rules, MAX_BYTES};

use crate::agents;
use crate::fingerprint;
use crate::lock::{self, Lock, ManagedFile};
use crate::managed;
use crate::output::{Problem, Report};
use crate::paths::{LOCK, RULES};
use crate::tree::{Entry, Tree};
use crate::validator::convert;

/// Largest managed file read.
pub const MAX_MANAGED: u64 = 16 * 1024 * 1024;

/// The text of the lock in `tree`.
pub fn read_lock(tree: &dyn Tree) -> Result<String, Problem> {
    let invalid = |why: &str| Problem::error("lock_invalid", LOCK, why);
    match tree.read(LOCK, lock::MAX_BYTES)? {
        Entry::Missing => Err(Problem::error(
            "lock_missing",
            LOCK,
            format!("there is no Spillway lock in {}.", tree.name()),
        )
        .fix("Commit the lock, or run the command from a project that uses Spillway.")),
        Entry::NotAFile => Err(invalid("the lock must be a regular file.")),
        Entry::TooLarge => Err(invalid("the lock is larger than 1 MiB.")),
        Entry::File(bytes) => {
            String::from_utf8(bytes).map_err(|_| invalid("the lock is not UTF-8 text."))
        }
    }
}

/// Check the project in `tree`, whose lock is `lock_text`. Reports every problem found.
pub fn check(tree: &dyn Tree, lock_text: &str) -> Report {
    let lock = match Lock::parse(lock_text) {
        Ok(lock) => lock,
        Err(p) => return Report::new(String::new(), 0, vec![p]),
    };
    let version = lock.header.version.to_string();
    // The launcher runs the pinned version, so its embedded set is the one the lock must list.
    let mut problems = if version == spillway_common::version() {
        mismatches(&lock)
    } else {
        Vec::new()
    };
    let mismatched: Vec<String> = problems.iter().map(|p| p.path.clone()).collect();
    problems.extend(
        lock.managed_files
            .iter()
            .filter(|f| !mismatched.contains(&f.path))
            .filter_map(|f| managed_file(tree, f, &version)),
    );
    let definition = tree.definition();
    let deduced = agents::deduce(tree, &definition);
    problems.extend(rules(tree, deduced.as_ref()));
    if let Some(found) = deduced {
        problems.extend(found.problems);
    }
    problems.extend(definition);
    problems.extend(tree.clone_warnings());
    Report::new(version, lock.managed_files.len(), problems)
}

/// Problems of the reaction rules, if the project has any.
fn rules(tree: &dyn Tree, deduced: Option<&agents::Deduction>) -> Vec<Problem> {
    let invalid = |message: &str| {
        vec![Problem::error("rules_invalid", RULES, message)
            .fix("Write it as a regular UTF-8 text file of the project, not a link.")]
    };
    match tree.read(RULES, MAX_BYTES as u64) {
        Ok(Entry::Missing) => Vec::new(),
        Ok(Entry::NotAFile) => invalid("must be a regular file."),
        Ok(Entry::TooLarge) => vec![Problem::error(
            "rules_too_large",
            RULES,
            format!("the file is larger than {MAX_BYTES} bytes."),
        )
        .fix("Move long instructions to documentation.")],
        Ok(Entry::File(bytes)) => match std::str::from_utf8(&bytes) {
            Err(_) => invalid("the file is not valid UTF-8."),
            Ok(text) => read_rules(text, deduced.map(|d| d.items.as_slice()))
                .1
                .into_iter()
                .map(convert)
                .collect(),
        },
        Err(p) => vec![p],
    }
}

/// Where the lock differs from the managed set of this version: a lock edited by hand could
/// otherwise take a file out of the check, or make a changed one pass.
fn mismatches(lock: &Lock) -> Vec<Problem> {
    let version = &lock.header.version;
    let problem = |path: &str, why: String| {
        Problem::error("lock_mismatch", path, why)
            .fix("Run 'spillway-project sync' and review the lock's diff.")
    };
    let mut problems = Vec::new();
    for file in managed::SET {
        match lock.managed_files.iter().find(|f| f.path == file.path) {
            None => problems.push(problem(
                file.path,
                format!("Spillway {version} manages this file, and the lock does not list it."),
            )),
            Some(listed) if *listed != file.entry() => problems.push(problem(
                file.path,
                format!("the lock does not record this file as Spillway {version} has it."),
            )),
            Some(_) => {}
        }
    }
    for f in &lock.managed_files {
        if !managed::SET.iter().any(|m| m.path == f.path) {
            problems.push(problem(
                &f.path,
                format!("the lock lists this file, and Spillway {version} does not manage it."),
            ));
        }
    }
    problems
}

pub fn managed_file(tree: &dyn Tree, file: &ManagedFile, version: &str) -> Option<Problem> {
    const FIX: &str = "Restore it from Git (or run 'spillway-project sync') and \
                       put project changes in the overlay.";
    let modified = |why: String| Problem::error("managed_file_modified", &file.path, why).fix(FIX);
    match tree.read(&file.path, MAX_MANAGED) {
        Err(p) => Some(p),
        Ok(Entry::Missing) => Some(
            Problem::error(
                "managed_file_missing",
                &file.path,
                format!("this file of Spillway {version} is not in {}.", tree.name()),
            )
            .fix(FIX),
        ),
        Ok(Entry::NotAFile) => Some(modified("must be a regular file.".into())),
        Ok(Entry::TooLarge) => Some(modified("is far larger than the original.".into())),
        Ok(Entry::File(content)) => match fingerprint::of_text(&content) {
            Some(sha256) if sha256 == file.sha256 => None,
            Some(_) => Some(modified(format!("differs from Spillway {version}."))),
            None => Some(modified("is not UTF-8 text.".into())),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::{Header, Kind};
    use crate::paths::DEFINITION;
    use semver::Version;
    use std::collections::BTreeMap;

    /// Files, and the problems of the definition.
    struct FakeTree(BTreeMap<&'static str, Entry>, Vec<Problem>);

    impl Tree for FakeTree {
        fn read(&self, path: &str, max: u64) -> Result<Entry, Problem> {
            Ok(match self.0.get(path) {
                None => Entry::Missing,
                Some(Entry::File(c)) if c.len() as u64 > max => Entry::TooLarge,
                Some(e) => e.clone(),
            })
        }
        fn name(&self) -> String {
            "the test tree".into()
        }
        fn definition(&self) -> Vec<Problem> {
            self.1.clone()
        }
    }

    fn file(s: &str) -> Entry {
        Entry::File(s.as_bytes().to_vec())
    }

    fn lock() -> String {
        let managed = |path: &str, text: &str| ManagedFile {
            path: path.into(),
            sha256: fingerprint::of_text(text.as_bytes()).unwrap(),
            kind: Kind::AgentDefinition,
        };
        Lock {
            header: Header {
                version: Version::new(0, 4, 0),
                checksums: BTreeMap::new(),
            },
            managed_files: vec![managed("a.md", "a\n"), managed("b.md", "b\n")],
        }
        .to_toml()
    }

    fn tree() -> FakeTree {
        FakeTree(
            BTreeMap::from([("a.md", file("a\n")), ("b.md", file("b\r\n"))]),
            vec![],
        )
    }

    fn codes(tree: &FakeTree) -> Vec<(String, String)> {
        check(tree, &lock())
            .problems()
            .iter()
            .map(|p| (p.path.clone(), p.code.clone()))
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn a_clean_project_passes_whatever_its_line_endings() {
        let r = check(&tree(), &lock());
        assert_eq!((r.exit(), r.managed_files), (0, 2));
        assert_eq!(r.problems(), []);
    }

    #[test]
    fn every_problem_is_reported_not_only_the_first() {
        let mut t = tree();
        t.0.insert("a.md", file("changed"));
        t.0.remove("b.md");
        t.1 = vec![
            Problem::error("definition_undecided", DEFINITION, "Undecided."),
            Problem::warning("secret_suspected", DEFINITION, "Looks secret."),
        ];
        assert_eq!(
            codes(&t),
            pairs(&[
                (DEFINITION, "definition_undecided"),
                (DEFINITION, "secret_suspected"),
                ("a.md", "managed_file_modified"),
                ("b.md", "managed_file_missing"),
            ])
        );
    }

    #[test]
    fn a_lock_of_this_version_must_list_its_managed_set() {
        let mut lock = Lock::parse(&lock()).unwrap();
        lock.header.version = Version::parse(spillway_common::version()).unwrap();
        lock.managed_files = managed::SET.iter().map(|f| f.entry()).collect();
        assert_eq!(mismatches(&lock), []);

        let dropped = lock.managed_files.remove(0).path;
        lock.managed_files[0].sha256 = "0".repeat(64);
        let edited = lock.managed_files[0].path.clone();
        lock.managed_files.push(ManagedFile {
            path: "a.md".into(),
            sha256: "0".repeat(64),
            kind: Kind::AgentDefinition,
        });
        let found: Vec<_> = mismatches(&lock)
            .into_iter()
            .map(|p| (p.path, p.code))
            .collect();
        assert_eq!(
            found,
            pairs(&[
                (&dropped, "lock_mismatch"),
                (&edited, "lock_mismatch"),
                ("a.md", "lock_mismatch"),
            ])
        );
        // Each is reported once, as a mismatch, not again as a changed file.
        let r = check(&tree(), &lock.to_toml());
        assert!(!r
            .problems()
            .iter()
            .any(|p| p.path == edited && p.code != "lock_mismatch"));
    }

    #[test]
    fn odd_managed_files_count_as_modified() {
        for odd in [
            Entry::NotAFile,
            Entry::TooLarge,
            Entry::File(vec![0xff, 0xfe]),
        ] {
            let mut t = tree();
            t.0.insert("a.md", odd);
            assert_eq!(codes(&t), pairs(&[("a.md", "managed_file_modified")]));
        }
    }

    #[test]
    fn the_definition_counts_in_the_result() {
        for (problem, exit) in [
            (
                Problem::error("definition_undecided", DEFINITION, "Undecided."),
                1,
            ),
            (
                Problem::error("definition_too_new", DEFINITION, "Too new."),
                3,
            ),
            (
                Problem::warning("secret_suspected", DEFINITION, "Looks secret."),
                0,
            ),
        ] {
            let mut t = tree();
            t.1 = vec![problem.clone()];
            let r = check(&t, &lock());
            assert_eq!(r.exit(), exit);
            assert_eq!(r.problems(), [problem]);
        }
    }

    #[test]
    fn a_broken_lock_stops_the_check() {
        let mut t = tree();
        t.1 = vec![Problem::error("definition_missing", DEFINITION, "Gone.")];
        let r = check(&t, "nonsense");
        assert_eq!(r.exit(), 1);
        assert_eq!(r.problems().len(), 1);
        assert_eq!(r.problems()[0].code, "lock_invalid");
    }

    #[test]
    fn reading_the_lock() {
        let read = |e: Option<Entry>| {
            let mut t = tree();
            e.map(|e| t.0.insert(LOCK, e));
            read_lock(&t).map_err(|p| p.code)
        };
        assert_eq!(read(Some(file("x"))), Ok("x".into()));
        assert_eq!(read(None), Err("lock_missing".into()));
        for e in [Entry::NotAFile, Entry::TooLarge, Entry::File(vec![0xff])] {
            assert_eq!(read(Some(e)), Err("lock_invalid".into()));
        }
    }
}
