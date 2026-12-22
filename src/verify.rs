//! The fail-first check: a task is fair only if its grading can tell a
//! solution from the starting point.
//!
//! Hidden tests must fail where the agent starts and pass on a correct
//! answer. Transcript predicates can't be run against a model here, so
//! they are checked against two canned transcripts the task carries:
//! `hidden/should-pass.ndjson` must pass every predicate and
//! `hidden/should-fail.ndjson` must fail at least one. A predicate set
//! that passes both, or fails both, is the transcript version of a free
//! or impossible task. A task that excuses hidden tests (`[check.excused]`)
//! carries more: `hidden/excused-pass.ndjson` must pass every predicate and
//! every `when` predicate, and each `hidden/excused-fail*.ndjson` must fail
//! a `when` predicate.
//!
//! A task's earlier sessions (`[[earlier]]`) can't be held without a model
//! either. Loading the task already checked how they are written; here the
//! other projects they run in are written out once, as a run would, and the
//! note says what the hidden tests' start doesn't cover: a session allowed
//! to change the graded project runs before the graded one, so the start
//! `verify` checked is the one before it. `--earlier-trust` checks the
//! tasks as a variant with that `earlier_trust` runs them (`run.rs`): the
//! hidden tests are the same two stages, and the note names the mode each
//! session is held in, with the same warning where one may now write.
//!
//! Run it before a task joins a suite. It also makes the task's seed
//! (`seed.rs`), so the agent's first build doesn't start cold.

use std::path::Path;

use anyhow::{Context, Result};

use crate::check::{self, HiddenOutcome, TranscriptOutcome};
use crate::project::{self, Stage};
use crate::task::{Excused, Task};
use crate::transcript::Transcript;
use crate::util;

/// Check every task; true when all of them are fair. `earlier_trust` is a
/// variant's: the mode every earlier session is held in, over its own.
pub fn verify(tasks: &[&Task], koda_repo: &Path, earlier_trust: Option<&str>) -> Result<bool> {
    util::seal_cache()?;
    let mut all_fair = true;
    for task in tasks {
        // The seed first: building one prints a line of its own.
        if task.has_hidden() && crate::seed::ensure(task, koda_repo)?.is_none() {
            eprintln!("{}: {}", task.id(), crate::seed::COLD);
        }
        eprint!("{} ... ", task.id());
        let mut fair = true;
        let mut notes = Vec::new();

        if task.has_hidden() {
            let (ok, note) = verify_hidden(task, koda_repo)?;
            fair &= ok;
            notes.push(note);
        }
        if task.has_predicates() {
            let (ok, note) = verify_predicates(task)?;
            fair &= ok;
            notes.push(note);
        }
        if let Some(excused) = &task.spec.check.excused {
            let (ok, note) = verify_excused(task, excused)?;
            fair &= ok;
            notes.push(note);
        }
        if task.history_script().is_some() {
            let (ok, note) = verify_history(task, koda_repo);
            fair &= ok;
            notes.push(note);
        }
        if task.needs_serve() {
            // Steps act on what a model does, so only a run takes them;
            // loading the task checked how they are written, and the
            // canned transcripts carry what they leave in the stream.
            notes.push(match task.spec.serve.steps.len() {
                0 => "runs through koda serve".to_string(),
                n => format!(
                    "runs through koda serve with {n} scripted step(s), taken only in a run"
                ),
            });
        }
        if !task.spec.earlier.is_empty() {
            let (ok, note) = verify_earlier(task, earlier_trust);
            fair &= ok;
            notes.push(note);
        }

        all_fair &= fair;
        let verdict = if fair { "fair" } else { "NOT FAIR" };
        eprintln!("{verdict}: {}", notes.join("; "));
    }
    Ok(all_fair)
}

/// Hidden tests: fail at the start, pass on the solution.
///
/// Both stages build in a directory of `verify`'s own, started from the
/// task's seed and removed afterwards with the stages: what the solved
/// stage compiles to holds the hidden tests and the solution, and an agent
/// can read the cache. Only the logs of an unfair task stay.
fn verify_hidden(task: &Task, koda_repo: &Path) -> Result<(bool, String)> {
    let work = util::cache_dir().join("verify").join(task.id());
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let target = work.join("target");
    let stages = (|| -> Result<(HiddenOutcome, HiddenOutcome)> {
        if let Some(seed) = crate::seed::ensure(task, koda_repo)? {
            project::seed_target(&seed, &target)?;
        }
        let start = check_stage(task, Stage::Start, koda_repo, &work, &target)?;
        let solved = check_stage(task, Stage::Solved, koda_repo, &work, &target)?;
        Ok((start, solved))
    })();
    for built in ["start", "solved", "target"] {
        let _ = std::fs::remove_dir_all(work.join(built));
    }
    let (start, solved) = match stages {
        Ok(stages) => stages,
        // A project that can't be written out (a `history` script that
        // fails over the solution, say) is this task's failure; the tasks
        // after it are still checked.
        Err(e) if !e.is::<crate::proc::CleanupFailed>() => {
            let _ = std::fs::remove_dir_all(&work);
            return Ok((false, format!("a stage can't be set up: {e:#}")));
        }
        Err(e) => return Err(e),
    };

    if !start.passed() && solved.passed() {
        let _ = std::fs::remove_dir_all(&work);
        return Ok((
            true,
            format!("start {}, solution passes", start.failure_kind()),
        ));
    }
    let start = if start.passed() {
        "start already passes (the task is free)"
    } else {
        start.failure_kind()
    };
    let solved = if solved.passed() {
        "passes"
    } else {
        solved.failure_kind()
    };
    Ok((
        false,
        format!("start {start}, solution {solved}. Logs: {}", work.display()),
    ))
}

/// A project with a past: the task's `history` script runs and leaves the
/// fixture committed, and the note counts what it made. Hidden tests would
/// run it anyway; a task graded by predicates alone never writes its
/// project out here otherwise.
fn verify_history(task: &Task, koda_repo: &Path) -> (bool, String) {
    let work = util::cache_dir()
        .join("verify")
        .join(format!("{}.history", task.id()));
    let _ = std::fs::remove_dir_all(&work);
    let made = project::materialize(task, Stage::Start, koda_repo, &work)
        .and_then(|()| project::history_summary(&work));
    let _ = std::fs::remove_dir_all(&work);
    match made {
        Ok(summary) => (true, format!("history: {summary}")),
        Err(e) => (false, format!("history can't be made: {e:#}")),
    }
}

/// Earlier sessions: each other project can be written out, and the note
/// names where each session runs and what it may do there.
fn verify_earlier(task: &Task, earlier_trust: Option<&str>) -> (bool, String) {
    let work = util::cache_dir()
        .join("verify")
        .join(format!("{}.earlier", task.id()));
    let _ = std::fs::remove_dir_all(&work);
    let written = task
        .earlier_folders()
        .into_iter()
        .try_for_each(|(name, from)| {
            project::materialize_folder(&from, &work.join(name))
                .with_context(|| format!("earlier folder {name}"))
        });
    let _ = std::fs::remove_dir_all(&work);
    if let Err(e) = written {
        return (false, format!("earlier sessions can't be set up: {e:#}"));
    }
    (true, earlier_note(task, earlier_trust))
}

/// Where each earlier session runs and in which mode: its own, or the one
/// a variant's `earlier_trust` holds it in, with the task's beside it where
/// the two differ.
fn earlier_note(task: &Task, earlier_trust: Option<&str>) -> String {
    let sessions = &task.spec.earlier;
    fn held_in<'a>(variant: Option<&'a str>, own: &'a str) -> &'a str {
        variant.unwrap_or(own)
    }
    let mode = |own| held_in(earlier_trust, own);
    let places: Vec<String> = sessions
        .iter()
        .map(|s| {
            let place = s.folder.as_deref().unwrap_or("the project");
            let turns = match s.turns.len() {
                0 => String::new(),
                n => format!(", {} turns", n + 1),
            };
            let held = mode(&s.trust);
            let written = if held == s.trust {
                String::new()
            } else {
                format!(" ({} in the task)", s.trust)
            };
            format!("{held}{written} in {place}{turns}")
        })
        .collect();
    let mut note = format!(
        "{} earlier session(s): {}",
        sessions.len(),
        places.join("; ")
    );
    if sessions
        .iter()
        .any(|s| s.folder.is_none() && mode(&s.trust) != "plan")
    {
        note.push_str(
            " (a session that can change the project runs first: the hidden tests' \
             start was checked before it)",
        );
    }
    if sessions.iter().any(|s| mode(&s.trust) != "plan") {
        note.push_str(
            "; a session that can write may put what it was told in a file, which the \
             graded session can read whatever tools it is offered",
        );
    }
    note
}

/// Predicates: pass the should-pass transcript, fail the should-fail one.
fn verify_predicates(task: &Task) -> Result<(bool, String)> {
    let predicates = &task.spec.check.transcript;
    let read = |path: &Path| -> Result<TranscriptOutcome> {
        let t = Transcript::read(path).with_context(|| format!("read {}", path.display()))?;
        Ok(check::evaluate_predicates(predicates, &t, None))
    };
    let should_pass = read(&task.canned_pass())?;
    let should_fail = read(&task.canned_fail())?;
    Ok(predicate_verdict(&should_pass, &should_fail))
}

/// `[check.excused]`: the excused transcript passes the task's predicates
/// and every `when` predicate; each of the others fails a `when` predicate.
/// The names in `tests` were checked against the hidden tests when the task
/// loaded.
fn verify_excused(task: &Task, excused: &Excused) -> Result<(bool, String)> {
    let read = |path: &Path| -> Result<Transcript> {
        Transcript::read(path).with_context(|| format!("read {}", path.display()))
    };
    let name = |path: &Path| {
        path.file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let pass = read(&task.canned_excused_pass())?;
    let own = check::evaluate_predicates(&task.spec.check.transcript, &pass, None);
    let when = check::evaluate_predicates(&excused.when, &pass, None);
    if let Some(v) = own.first_failure().or(when.first_failure()) {
        return Ok((
            false,
            format!(
                "excused-pass fails {} ({}); the predicates or the transcript are wrong",
                v.predicate, v.detail
            ),
        ));
    }
    let mut fails = Vec::new();
    for path in task.canned_excused_fail() {
        let when = check::evaluate_predicates(&excused.when, &read(&path)?, None);
        match when.first_failure() {
            // By type alone: these predicates' patterns run long.
            Some(v) => fails.push(format!("{} fails {}", name(&path), check::kind(v))),
            None => {
                return Ok((
                    false,
                    format!(
                        "{} passes every when predicate; a run like it would be excused",
                        name(&path)
                    ),
                ));
            }
        }
    }
    Ok((
        true,
        format!(
            "{} excused test(s), {} when predicate(s): excused-pass passes, {}",
            excused.tests.len(),
            excused.when.len(),
            fails.join(", ")
        ),
    ))
}

fn predicate_verdict(
    should_pass: &TranscriptOutcome,
    should_fail: &TranscriptOutcome,
) -> (bool, String) {
    let n = should_pass.predicates.len();
    match (should_pass.first_failure(), should_fail.first_failure()) {
        (None, Some(v)) => (
            true,
            format!(
                "{n} predicate(s): should-pass passes, should-fail fails {} ({})",
                v.predicate, v.detail
            ),
        ),
        (Some(v), Some(_)) => (
            false,
            format!(
                "should-pass fails {} ({}); the predicates or the transcript are wrong",
                v.predicate, v.detail
            ),
        ),
        (None, None) => (
            false,
            format!(
                "should-fail passes all {n} predicate(s); the set can't fail (the task is free)"
            ),
        ),
        (Some(a), None) => (
            false,
            format!(
                "should-pass fails {} ({}) and should-fail passes; the transcripts are \
                 swapped or the predicates are inverted",
                a.predicate, a.detail
            ),
        ),
    }
}

fn check_stage(
    task: &Task,
    stage: Stage,
    koda_repo: &Path,
    work: &Path,
    target: &Path,
) -> Result<HiddenOutcome> {
    let name = match stage {
        Stage::Start => "start",
        Stage::Solved => "solved",
    };
    let project = work.join(name);
    project::materialize(task, stage, koda_repo, &project)?;
    project::inject_hidden(task, &project)?;
    check::run(task, &project, target, &work.join(format!("{name}.log")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::Verdict;

    fn outcome(fails: &[&str]) -> TranscriptOutcome {
        let predicates = ["no_edit", "turn_end complete"]
            .iter()
            .map(|p| Verdict {
                predicate: p.to_string(),
                pass: !fails.contains(p),
                detail: format!("detail of {p}"),
            })
            .collect::<Vec<_>>();
        TranscriptOutcome {
            pass: predicates.iter().all(|v| v.pass),
            predicates,
        }
    }

    /// The note says where each earlier session runs and what it may do,
    /// and a folder that can't be written out makes the task unfair.
    #[test]
    fn earlier_sessions_are_set_up_and_described() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("k");
        for (rel, text) in [
            ("fixture/src/lib.rs", ""),
            ("solution/src/lib.rs", ""),
            ("hidden/t.rs", ""),
            ("importer/README.md", "The importer.\n"),
        ] {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let toml = |earlier: &str| {
            format!(
                "id = \"k\"\nprompt = \"p\"\n[repo]\nfixture = \"fixture\"\nsolution = \"solution\"\n\
                 [check]\nhidden = [{{ file = \"src/lib.rs\", test = \"hidden/t.rs\" }}]\n\
                 command = \"true\"\n{earlier}"
            )
        };
        std::fs::write(
            dir.join("task.toml"),
            toml(
                "[[earlier]]\nprompt = \"a\"\n[[earlier]]\nprompt = \"b\"\nfolder = \"importer\"\n\
                 [[earlier.turns]]\nprompt = \"c\"\n",
            ),
        )
        .unwrap();
        let task = Task::load(&dir).unwrap();
        assert_eq!(
            earlier_note(&task, None),
            "2 earlier session(s): plan in the project; plan in importer, 2 turns"
        );
        // As a variant with `earlier_trust = "auto"` runs it: both may
        // write, and the note says what that opens.
        assert_eq!(
            earlier_note(&task, Some("auto")),
            "2 earlier session(s): auto (plan in the task) in the project; \
             auto (plan in the task) in importer, 2 turns \
             (a session that can change the project runs first: the hidden tests' \
             start was checked before it); a session that can write may put what it \
             was told in a file, which the graded session can read whatever tools it \
             is offered"
        );
        // The mode the task already has changes nothing.
        assert_eq!(earlier_note(&task, Some("plan")), earlier_note(&task, None));

        std::fs::write(
            dir.join("task.toml"),
            toml("[[earlier]]\nprompt = \"a\"\ntrust = \"auto\"\n"),
        )
        .unwrap();
        let task = Task::load(&dir).unwrap();
        let note = earlier_note(&task, None);
        assert!(
            note.starts_with("1 earlier session(s): auto in the project (a session that can"),
            "{note}"
        );
        assert_eq!(earlier_note(&task, Some("auto")), note);
        // Held read-only by the variant, it can change nothing.
        assert_eq!(
            earlier_note(&task, Some("plan")),
            "1 earlier session(s): plan (auto in the task) in the project"
        );
    }

    #[test]
    fn a_set_is_fair_only_when_it_splits_the_two_transcripts() {
        let (fair, note) = predicate_verdict(&outcome(&[]), &outcome(&["no_edit"]));
        assert!(fair);
        assert!(
            note.contains("should-fail fails no_edit (detail of no_edit)"),
            "{note}"
        );

        let (fair, note) = predicate_verdict(&outcome(&[]), &outcome(&[]));
        assert!(!fair);
        assert!(note.contains("can't fail"), "{note}");

        let (fair, note) =
            predicate_verdict(&outcome(&["turn_end complete"]), &outcome(&["no_edit"]));
        assert!(!fair);
        assert!(
            note.contains("should-pass fails turn_end complete"),
            "{note}"
        );

        let (fair, _) = predicate_verdict(&outcome(&["no_edit"]), &outcome(&[]));
        assert!(!fair);
    }
}
