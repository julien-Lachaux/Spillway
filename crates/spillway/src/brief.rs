//! The guided writing of a project definition (`specs/spec-project-brief.md`): before its
//! repository exists on GitHub, or later by a pull request. What is typed is kept on the
//! workstation only, until it is committed; a text that seems to hold a secret is not kept at
//! all. The answer of the model is data: nothing it declares is run here.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use spillway_project::brief::{self, Point, Refused, Settled, Why, STARTING_PROMPT_PATH};
use spillway_project::catalog::{deduce, Item, Kind};
use spillway_project::definition::{suspicious_lines, Problem, DEFINITION_PATH, MAX_BYTES};

use crate::deploy::{edit_list, full_name, read_list, token};
use crate::failure::{coded, usage, Failure};
use crate::mode::{self, Change, Pending};

const BRIEFS: &str = "briefs";
const BRANCH: &str = "spillway/definition";
const STEPS: u8 = 5;
/// The points to decide, then the agents: all there is to do once a definition exists.
const POINTS: u8 = 4;

/// What a person decided of one point.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub value: String,
    pub later: bool,
}

/// What a person typed or pasted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Content {
    /// From 1: the idea, the prompt, the answer, the points, the agents.
    pub step: u8,
    /// The prompt was copied once.
    pub copied: bool,
    pub idea: String,
    /// The answer of the model, as it was pasted.
    pub answer: String,
    /// By the key of the point.
    pub decisions: BTreeMap<String, Decision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Place {
    /// The repository is still to be created.
    New { environment: String, public: bool },
    /// It exists, with this definition on its default branch when the brief was opened.
    Existing { definition: Option<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Draft {
    repository: String,
    place: Place,
    /// The repository was created: the files go with the adoption of Spillway.
    ready: bool,
    content: Content,
}

/// A creation set aside before anything exists on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Paused {
    pub repository: String,
    pub environment: String,
    pub public: bool,
    pub step: u8,
}

/// Where the definition of a repository stands on its default branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    pub defined: bool,
    /// The points still to decide.
    pub left: usize,
    pub pending: Option<Pending>,
}

/// A command the definition declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Declared {
    /// The pointer of its field.
    pub key: String,
    pub words: Vec<String>,
}

/// A brief, and what follows from what was typed.
#[derive(Debug, Clone, Serialize)]
pub struct Reading {
    pub repository: String,
    /// The repository is still to be created, there.
    pub creation: Option<Paused>,
    /// The definition is to be written. Else only its points are to be decided.
    pub whole: bool,
    #[serde(flatten)]
    pub content: Content,
    /// Everything was kept. Else a text that seems to hold a secret was left out.
    pub kept: bool,
    /// The lines of the idea that seem to hold a secret.
    pub suspicious: Vec<u32>,
    /// What to give to a model: the prompt and the idea. Empty while the idea is not usable.
    pub prompt: String,
    /// What is wrong with the answer.
    pub problems: Vec<Problem>,
    /// The message to send back to the model.
    pub correction: Option<String>,
    /// There is a valid definition, from which the rest is computed.
    pub defined: bool,
    pub points: Vec<Point>,
    /// The decisions that cannot be kept.
    pub refused: Vec<Refused>,
    /// The points that stay open.
    pub left: usize,
    pub agents: Vec<Item>,
    pub commands: Vec<Declared>,
}

/// The files a finished brief gives.
struct Files {
    definition: String,
    prompt: String,
}

fn key(full: &str) -> String {
    full.to_ascii_lowercase()
}

fn drafts() -> Result<BTreeMap<String, Draft>, Failure> {
    read_list(BRIEFS)
}

fn draft(full: &str) -> Result<Option<Draft>, Failure> {
    full_name(full)?;
    Ok(drafts()?.remove(&key(full)))
}

fn missing() -> Failure {
    usage("no brief of this repository was started")
}

/// The creations set aside.
pub fn paused() -> Result<Vec<Paused>, Failure> {
    Ok(drafts()?.values().filter_map(Draft::creation).collect())
}

/// Describe a project before its repository is created, or go on where it was left.
pub fn start(full: &str, environment: &str, public: bool) -> Result<Reading, Failure> {
    full_name(full)?;
    edit_list(BRIEFS, |all: &mut BTreeMap<String, Draft>| {
        let draft = all.entry(key(full)).or_insert_with(|| Draft::empty(full));
        draft.repository = full.into();
        draft.ready = false;
        draft.place = Place::New {
            environment: environment.into(),
            public,
        };
        draft.reading()
    })
}

/// Go on with a brief, or start one for a repository that exists: its definition is then read
/// on GitHub.
pub fn open(full: &str) -> Result<Reading, Failure> {
    let known = draft(full)?;
    if let Some(draft) = known.as_ref().filter(|d| d.creation().is_some()) {
        return Ok(draft.reading());
    }
    let found = mode::found(&token()?, full)?;
    if let Some(text) = &found {
        brief::read_draft(text).map_err(|problems| mode::refused(&problems))?;
    }
    edit_list(BRIEFS, |all: &mut BTreeMap<String, Draft>| {
        let draft = all.entry(key(full)).or_insert_with(|| Draft::empty(full));
        // The definition was written meanwhile: the idea and the answer are of no use any more.
        if found.is_some() && draft.whole() {
            draft.content = Content::default();
        }
        draft.place = Place::Existing { definition: found };
        draft.ready = false;
        draft.reading()
    })
}

/// Keep what was typed, but a secret, and tell what follows from it.
pub fn save(full: &str, content: Content) -> Result<Reading, Failure> {
    full_name(full)?;
    if content.idea.len() > MAX_BYTES {
        return Err(coded(
            "brief_too_large",
            format!("the starting text is larger than {MAX_BYTES} bytes"),
        ));
    }
    edit_list(BRIEFS, |all: &mut BTreeMap<String, Draft>| {
        let draft = all.get_mut(&key(full))?;
        draft.content = content;
        let mut reading = draft.reading();
        draft.content = reading.content.clone();
        reading.kept = draft.forget_secrets(&reading);
        Some(reading)
    })?
    .ok_or_else(missing)
}

/// Erase a brief from this workstation. Whether there was one.
pub fn forget(full: &str) -> Result<bool, Failure> {
    if draft(full)?.is_none() {
        return Ok(false);
    }
    edit_list(BRIEFS, |all: &mut BTreeMap<String, Draft>| {
        all.remove(&key(full)).is_some()
    })
}

/// Checked before the repository is created: its brief gives a definition.
pub fn complete(full: &str) -> Result<(), Failure> {
    draft(full)?.ok_or_else(missing)?.files().map(|_| ())
}

/// The repository was created. `described`: with what the brief says, which is committed with
/// the adoption of Spillway. Else what was typed waits for the page of the project.
pub fn created(full: &str, described: bool) -> Result<(), Failure> {
    if draft(full)?.is_none() {
        return Ok(());
    }
    edit_list(BRIEFS, |all: &mut BTreeMap<String, Draft>| {
        let Some(draft) = all.get_mut(&key(full)) else {
            return;
        };
        if described {
            draft.ready = true;
        } else if draft.content.idea.trim().is_empty() {
            all.remove(&key(full));
        } else {
            draft.place = Place::Existing { definition: None };
        }
    })
}

/// Write the files of a finished brief in a clone that has no definition yet.
pub(crate) fn place(full: &str, clone: &Path) -> Result<(), Failure> {
    let Some(draft) = draft(full)?.filter(|d| d.ready) else {
        return Ok(());
    };
    if mode::read_file(clone, DEFINITION_PATH)?.is_some() {
        return Ok(());
    }
    draft.files()?.write(clone)
}

/// The files are on GitHub: the brief is over.
pub(crate) fn placed(full: &str) -> Result<(), Failure> {
    if draft(full)?.is_some_and(|d| d.ready) {
        forget(full)?;
    }
    Ok(())
}

/// Where the definition stands, and the change that waits for a review if there is one.
pub fn status(full: &str) -> Result<Status, Failure> {
    let full = full_name(full)?;
    let token = token()?;
    let text = mode::found(&token, full)?;
    let left = match &text {
        None => 0,
        Some(text) => {
            let tree = brief::read_draft(text).map_err(|problems| mode::refused(&problems))?;
            brief::points(&tree).len()
        }
    };
    Ok(Status {
        defined: text.is_some(),
        left,
        pending: mode::pending(&token, full, BRANCH)?,
    })
}

/// Open the pull request that writes the definition, or completes it. The brief is then over.
pub fn propose(full: &str) -> Result<Pending, Failure> {
    let draft = draft(full)?.ok_or_else(missing)?;
    let full = full_name(full)?;
    let Place::Existing { definition } = &draft.place else {
        return Err(usage("this repository is still to be created"));
    };
    let files = draft.files()?;
    if definition.as_ref() == Some(&files.definition) {
        return Err(coded("nothing_decided", "no point is decided"));
    }
    let token = token()?;
    let changed = || {
        coded(
            "definition_changed",
            format!("{DEFINITION_PATH} changed on GitHub since this brief was opened"),
        )
    };
    if mode::found(&token, full)? != *definition {
        return Err(changed());
    }
    if let Some(waiting) = mode::pending(&token, full, BRANCH)? {
        return Err(coded(
            "change_pending",
            format!(
                "a change of the definition already waits for a review: merge or close {}",
                waiting.url
            ),
        ));
    }
    let (title, does) = match definition {
        None => ("chore: describe the project", "Adds"),
        Some(_) => ("chore: complete the project definition", "Completes"),
    };
    let body = format!(
        "{does} `{DEFINITION_PATH}`, from which Spillway deduces the agents of the project. \
         The commands it declares were not run: the first run of each asks for an approval."
    );
    let change = Change {
        branch: BRANCH,
        title,
        body: &body,
        paths: &[DEFINITION_PATH, STARTING_PROMPT_PATH],
    };
    let pending = mode::propose(&token, full, &change, |clone| {
        if mode::read_file(clone, DEFINITION_PATH)? != *definition {
            return Err(changed());
        }
        if definition.is_none() {
            return files.write(clone);
        }
        let answers = draft.settled()?.answers;
        let prompt = mode::read_file(clone, STARTING_PROMPT_PATH)?.unwrap_or_default();
        let prompt = match answers.as_slice() {
            // Not a byte changes without an answer; a project may have no prompt at all.
            [] => prompt,
            answers => brief::with_answers(&prompt, answers),
        };
        Files {
            definition: files.definition,
            prompt,
        }
        .write(clone)
    })?;
    forget(full)?;
    Ok(pending)
}

impl Files {
    fn write(&self, clone: &Path) -> Result<(), Failure> {
        mode::write_file(clone, DEFINITION_PATH, &self.definition)?;
        if self.prompt.is_empty() {
            return Ok(());
        }
        mode::write_file(clone, STARTING_PROMPT_PATH, &self.prompt)
    }
}

impl Draft {
    fn empty(full: &str) -> Self {
        Self {
            repository: full.into(),
            place: Place::Existing { definition: None },
            ready: false,
            content: Content::default(),
        }
    }

    fn whole(&self) -> bool {
        !matches!(
            self.place,
            Place::Existing {
                definition: Some(_)
            }
        )
    }

    /// Unless the repository was created.
    fn creation(&self) -> Option<Paused> {
        match &self.place {
            Place::New {
                environment,
                public,
            } if !self.ready => Some(Paused {
                repository: self.repository.clone(),
                environment: environment.clone(),
                public: *public,
                step: self.content.step.clamp(1, STEPS),
            }),
            _ => None,
        }
    }

    /// The definition before any decision: that of the repository, else the answer's. `None`:
    /// nothing was pasted.
    fn definition(&self) -> Option<Result<String, Vec<Problem>>> {
        if let Place::Existing {
            definition: Some(text),
        } = &self.place
        {
            return Some(Ok(text.clone()));
        }
        if self.content.answer.trim().is_empty() {
            return None;
        }
        let name = self.repository.rsplit('/').next().unwrap_or_default();
        let remote = format!("github/{}", self.repository);
        let clean = |secrets: Vec<Problem>| match secrets.is_empty() {
            true => Ok(()),
            false => Err(secrets),
        };
        let answer = &self.content.answer;
        // Searched before the name and the address are replaced: what is kept is the answer as it
        // was pasted. Then value by value, once the escapes of JSON are read.
        let read = clean(secrets_of_answer(answer))
            .and_then(|()| brief::read_answer("answer", answer.as_bytes()))
            .and_then(|text| clean(brief::secrets_in(&text)).map(|()| text))
            .and_then(|text| brief::identify(&text, name, &remote));
        Some(read)
    }

    /// The decisions taken on points that are open: another answer leaves some without a point.
    fn taken(&self, points: &[Point]) -> BTreeMap<String, String> {
        self.content
            .decisions
            .iter()
            .filter(|(key, d)| {
                !d.later && !d.value.trim().is_empty() && points.iter().any(|p| p.key == **key)
            })
            .map(|(key, d)| (key.clone(), d.value.clone()))
            .collect()
    }

    /// The decisions put in `text`. One that would not be kept is refused, so that what is shown is
    /// what is kept.
    fn settle(&self, text: &str, points: &[Point]) -> Result<Settled, Vec<Refused>> {
        let taken = self.taken(points);
        let settled = brief::settle(text, &taken);
        let mut refused: Vec<_> = taken
            .iter()
            .filter(|(_, value)| unkept(value))
            .map(|(key, value)| Refused {
                key: key.clone(),
                why: if value.len() > MAX_BYTES {
                    Why::NotValid
                } else {
                    Why::SecretSuspected
                },
            })
            .collect();
        if refused.is_empty() {
            return settled;
        }
        let known: Vec<_> = refused.iter().map(|r| r.key.clone()).collect();
        let others = settled.err().unwrap_or_default().into_iter();
        refused.extend(others.filter(|r| !known.contains(&r.key)));
        Err(refused)
    }

    fn settled(&self) -> Result<Settled, Failure> {
        let text = self
            .definition()
            .ok_or_else(|| coded("brief_unfinished", "the answer of the model is missing"))?
            .map_err(|problems| mode::refused(&problems))?;
        let points = brief::points(&tree(&text));
        self.settle(&text, &points).map_err(|refused| {
            let keys: Vec<_> = refused.iter().map(|r| r.key.as_str()).collect();
            coded(
                "brief_unfinished",
                format!("decisions to correct: {}", keys.join(", ")),
            )
        })
    }

    fn files(&self) -> Result<Files, Failure> {
        let idea = &self.content.idea;
        let usable = !idea.trim().is_empty() && suspicious_lines(idea).is_empty();
        if self.whole() && !usable {
            return Err(coded("brief_unfinished", "the starting text is missing"));
        }
        let settled = self.settled()?;
        Ok(Files {
            prompt: brief::with_answers(idea, &settled.answers),
            definition: settled.definition,
        })
    }

    fn reading(&self) -> Reading {
        let whole = self.whole();
        let idea = self.content.idea.trim();
        let suspicious = suspicious_lines(&self.content.idea);
        let usable = !idea.is_empty() && suspicious.is_empty();
        let (text, problems) = match self.definition() {
            None => (None, Vec::new()),
            Some(Ok(text)) => (Some(text), Vec::new()),
            Some(Err(problems)) => (None, problems),
        };
        let before = text.as_deref().map(tree).unwrap_or_default();
        let points = brief::points(&before);
        let settled = self.settle(text.as_deref().unwrap_or_default(), &points);
        let (after, refused) = match (&text, settled) {
            (None, _) => (Value::Null, Vec::new()),
            (_, Ok(settled)) => (tree(&settled.definition), Vec::new()),
            (_, Err(refused)) => (before, refused),
        };
        let mut agents = match text {
            None => Vec::new(),
            Some(_) => deduce(&after),
        };
        agents.retain(|item| item.kind == Kind::Agent);

        let mut content = self.content.clone();
        // A step is reached once those before it are done.
        let (first, last) = match (whole, &text) {
            (false, _) => (POINTS, STEPS),
            _ if !usable => (1, 1),
            (_, None) => (1, POINTS - 1),
            _ => (1, STEPS),
        };
        content.step = content.step.clamp(first, last);
        Reading {
            repository: self.repository.clone(),
            creation: self.creation(),
            whole,
            content,
            kept: true,
            suspicious,
            prompt: if whole && usable {
                format!("{}\n## Starting prompt\n\n{idea}\n", brief::prompt())
            } else {
                String::new()
            },
            correction: (!problems.is_empty()).then(|| brief::correction(&problems)),
            problems,
            defined: text.is_some(),
            left: brief::points(&after).len(),
            points,
            refused,
            agents,
            commands: brief::commands(&after)
                .into_iter()
                .map(|(key, words)| Declared { key, words })
                .collect(),
        }
    }

    /// Leave out what seems to hold a secret, or is too large to be an answer. Whether nothing
    /// was.
    fn forget_secrets(&mut self, reading: &Reading) -> bool {
        let content = &mut self.content;
        let before = content.clone();
        if !reading.suspicious.is_empty() {
            content.idea.clear();
        }
        let secret = reading
            .problems
            .iter()
            .any(|p| p.code == "secret_suspected");
        let answer = &content.answer;
        if secret || answer.len() > MAX_BYTES || !secrets_of_answer(answer).is_empty() {
            content.answer.clear();
        }
        // All of them: also those set aside, and those another answer left without a point, whose
        // key holds the words of a question.
        content.decisions.retain(|key, d| {
            let refused = |r: &Refused| r.key == *key && r.why == Why::SecretSuspected;
            let open = reading.points.iter().any(|p| p.key == *key);
            !unkept(&d.value) && (open || !unkept(key)) && !reading.refused.iter().any(refused)
        });
        *content == before
    }
}

/// Too large for a decision, or seems to hold a secret.
fn unkept(text: &str) -> bool {
    text.len() > MAX_BYTES || !suspicious_lines(text).is_empty()
}

/// Nothing is searched in what is too large: it is refused, and not kept either.
fn secrets_of_answer(answer: &str) -> Vec<Problem> {
    if answer.len() > MAX_BYTES {
        return Vec::new();
    }
    brief::secrets_in_answer(answer)
}

/// The tree of a definition that was checked.
fn tree(text: &str) -> Value {
    brief::read_draft(text).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"schema_version": 1, "project": {"name": "other", "surfaces": ["ui"]},
        "languages": "to-be-decided", "tests": {"unit": {"tool": "Vitest", "command": ["pnpm", "test"]}},
        "open_questions": [{"question": "Offline?"}]}"#;

    fn draft(idea: &str, answer: &str) -> Draft {
        Draft {
            place: Place::New {
                environment: "local".into(),
                public: false,
            },
            content: Content {
                step: 5,
                idea: idea.into(),
                answer: answer.into(),
                ..Content::default()
            },
            ..Draft::empty("acme/demo")
        }
    }

    fn decide(draft: &mut Draft, key: &str, value: &str) {
        let decision = Decision {
            value: value.into(),
            later: false,
        };
        draft.content.decisions.insert(key.into(), decision);
    }

    #[test]
    fn a_step_is_reached_once_those_before_are_done() {
        let step = |idea, answer| draft(idea, answer).reading().content.step;
        assert_eq!(step("", ANSWER), 1);
        assert_eq!(step("An app.", ""), 3);
        assert_eq!(step("An app.", "{}"), 3);
        assert_eq!(step("An app.", ANSWER), 5);
        let mut draft = draft("", "");
        draft.content.step = 0;
        draft.place = Place::Existing {
            definition: Some(
                "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n".into(),
            ),
        };
        let reading = draft.reading();
        assert_eq!((reading.content.step, reading.whole), (4, false));
        assert!(reading.defined && reading.prompt.is_empty());
    }

    #[test]
    fn a_reading_tells_what_is_left_and_what_follows() {
        let mut draft = draft("An app.", ANSWER);
        let reading = draft.reading();
        assert!(reading.prompt.ends_with("## Starting prompt\n\nAn app.\n"));
        assert_eq!((reading.points.len(), reading.left), (2, 2));
        assert_eq!(reading.commands[0].words, ["pnpm", "test"]);
        assert!(reading.agents.iter().any(|a| !a.active));
        decide(&mut draft, "/languages", "TypeScript");
        decide(&mut draft, "?Offline?", "Yes.");
        decide(&mut draft, "/workspace/up", "left by another answer");
        let reading = draft.reading();
        assert_eq!((reading.points.len(), reading.left), (2, 0));
        let files = draft.files().unwrap();
        assert!(files.definition.contains("name = \"demo\""));
        assert!(files.definition.contains("remote = \"github/acme/demo\""));
        assert!(!files.definition.contains("open_questions"));
        assert_eq!(
            files.prompt,
            "An app.\n\n## Answers\n\n- Offline?\n  Yes.\n"
        );
        // Set aside: the value stays, and is not used.
        draft.content.decisions.get_mut("/languages").unwrap().later = true;
        assert_eq!(draft.reading().left, 1);
    }

    #[test]
    fn an_answer_that_is_refused_gives_the_message_for_the_model() {
        let reading = draft("An app.", r#"{"schema_version": 1, "languages": 3}"#).reading();
        assert!(!reading.defined && reading.agents.is_empty());
        assert!(reading.correction.unwrap().contains("/languages"));
        assert!(draft("An app.", "nothing").files().is_err());
        assert!(draft(" ", ANSWER).files().is_err());
    }

    #[test]
    fn a_secret_is_never_kept() {
        let secret = concat!("ghp", "_0123456789abcdefghijABCDEFGHIJ012345");
        let kept = |mut draft: Draft| {
            let reading = draft.reading();
            let all = draft.forget_secrets(&reading);
            let text = serde_json::to_string(&draft).unwrap();
            assert!(!text.contains(secret), "{text}");
            (all, reading)
        };
        assert!(kept(draft("An app.", ANSWER)).0);
        let (all, reading) = kept(draft(&format!("An app.\nkey {secret}"), ""));
        assert_eq!((all, reading.suspicious), (false, vec![2]));
        assert!(reading.prompt.is_empty());

        let (all, reading) = kept(draft("An app.", &ANSWER.replace("Vitest", secret)));
        assert!(!all && !reading.defined);
        assert_eq!(reading.problems[0].code, "secret_suspected");
        assert!(!reading.correction.unwrap().contains(secret));
        assert!(!kept(draft("An app.", &format!("no json {secret}"))).0);

        for (key, other) in [("?Offline?", "Yes."), ("/languages", "a\u{0}")] {
            let mut draft = draft("An app.", ANSWER);
            decide(&mut draft, "/languages", other);
            decide(&mut draft, key, secret);
            let (all, reading) = kept(draft);
            assert!(!all);
            assert!(reading.refused.iter().any(|r| r.key == key));
        }
    }

    const SECRET: &str = concat!("ghp", "_0123456789abcdefghijABCDEFGHIJ012345");

    /// Saved as `save` does: nothing of the secret is left, and the person is told.
    fn left_out(mut draft: Draft) -> (Draft, Reading) {
        let reading = draft.reading();
        assert!(!draft.forget_secrets(&reading));
        let text = serde_json::to_string(&draft).unwrap();
        assert!(!text.contains(SECRET), "{text}");
        (draft, reading)
    }

    #[test]
    fn a_secret_in_a_decision_set_aside_is_not_kept() {
        let mut draft = draft("An app.", ANSWER);
        decide(&mut draft, "?Offline?", SECRET);
        draft.content.decisions.get_mut("?Offline?").unwrap().later = true;
        let (draft, reading) = left_out(draft);
        assert!(reading.defined && draft.content.decisions.is_empty());
        assert_eq!(draft.content.answer, ANSWER);
    }

    #[test]
    fn a_secret_in_a_decision_without_a_point_is_not_kept() {
        let mut draft = draft("An app.", ANSWER);
        decide(&mut draft, "?Of another answer?", SECRET);
        decide(&mut draft, &format!("?Is {SECRET} right?"), "Yes.");
        decide(&mut draft, "?Offline?", "Yes.");
        let (draft, reading) = left_out(draft);
        assert!(reading.defined);
        assert_eq!(draft.content.decisions.len(), 1);
    }

    #[test]
    fn a_secret_as_the_name_in_the_answer_is_not_kept() {
        let escaped = SECRET.replacen('g', "\\u0067", 1);
        for name in [SECRET, &escaped] {
            let (draft, reading) = left_out(draft("An app.", &ANSWER.replace("other", name)));
            assert_eq!(reading.problems[0].code, "secret_suspected");
            assert!(!reading.defined && draft.content.answer.is_empty());
        }
    }

    #[test]
    fn a_secret_as_the_address_in_the_answer_is_not_kept() {
        let remote = format!(r#""other", "remote": "github/{SECRET}/demo""#);
        let (draft, reading) = left_out(draft("An app.", &ANSWER.replace(r#""other""#, &remote)));
        assert_eq!(reading.problems[0].code, "secret_suspected");
        assert!(!reading.defined && draft.content.answer.is_empty());
    }

    #[test]
    fn a_secret_around_the_json_or_beside_a_definition_is_not_kept() {
        let around = format!("I used {SECRET}:\n```json\n{ANSWER}\n```");
        let (_, reading) = left_out(draft("An app.", &around));
        assert_eq!(reading.problems[0].line, Some(1));
        // The definition comes from GitHub: the answer is of no use, but it was sent.
        let mut existing = draft("", &around);
        existing.place = Place::Existing {
            definition: Some(
                "schema_version = 1\nlanguages = [\"C\"]\n[project]\nname = \"demo\"\n".into(),
            ),
        };
        assert!(left_out(existing).1.defined);
    }

    #[test]
    fn a_compact_answer_is_not_taken_for_a_secret() {
        let tree: Value = serde_json::from_str(ANSWER).unwrap();
        let mut draft = draft("An app.", &tree.to_string());
        let reading = draft.reading();
        assert!(reading.defined, "{:?}", reading.problems);
        assert!(draft.forget_secrets(&reading));
    }
}
