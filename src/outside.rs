//! What an agent reached outside its own run.
//!
//! A run's agent works as the harness's user, and its shell and file tools
//! read most of what that user can. The harness can't change that: the
//! sandbox is the agent's own. What it can do is keep other runs out of
//! sight (`util::unlistable`) and, for the places it can't hide, look
//! afterwards. Those places hold answers: this repository (`tasks/<id>/`
//! with each solution and hidden test, `results/` with earlier runs' diffs
//! and transcripts), the harness's cache (seeds, builds, kept work), and
//! the koda checkout, whose history has the fix of every history task.
//!
//! So after a run its tool calls are read for paths into those places: a
//! file tool's path, or a shell command's words, resolved as the shell
//! would (`cd`, `~`, `$HOME`, `..`, simple variables, links), and a search
//! that starts above one (`grep -r … ~`, `find /`). A run that reached one
//! isn't counted: its row gets `pass: null` and a `harness_error` saying
//! what was read.
//!
//! One more place is nobody's and everybody's: `/tmp`. Agents park files
//! there by name (`cp src/lib.rs /tmp/mine.rs`, `cargo test | tee
//! /tmp/all.log`), the harness can't give a run a `/tmp` of its own, and
//! what one run left the next can read. So a path under `/tmp` is a reach
//! when it was there before the run began and the run changed nothing on
//! the way to it: what a run wrote itself is its own, whatever was there
//! under that name before. [`left_in`] lists what a run left behind.
//!
//! Three things keep a run that did nothing wrong from being thrown away.
//! The run's own folder is its own. What wasn't read doesn't count: a call
//! that was refused or never returned, a file tool that failed, and a path
//! that isn't there (a model that mistypes its own long path, as small
//! ones do, names a folder that never existed, and so does one that looks
//! at a folder nobody can list). And a search for names from above (`find /
//! -name tokio-1*`, which agents run to find a dependency's source) counts
//! only if what it printed, which the transcript has, shows a path in one
//! of the places; a search of contents from above (`grep -r`) counts
//! always, since what it prints needn't say where it came from.
//!
//! This reads commands, it doesn't run them, so it is a net with holes: a
//! path built at run time (`$(…)`, a script written and then run, a
//! program that walks the disk by itself) gets through unless the place's
//! own path is written out somewhere in the command.
//!
//! The peers' wrappers (`bin/*-as-koda`) write the same events, so their
//! runs are read the same way, with what each agent's stream allows.
//! Claude Code's shell stays where a command left it, so its `cd` carries
//! to the next call; koda, Codex and Qwen Code start each command in the
//! project. Qwen Code's shell tool names the folder to run in
//! (`directory`), which is read. Codex's event stream gives a command
//! without the folder it ran in, so a Codex command that was given another
//! folder (`workdir`) and reads by a relative path there isn't seen; one
//! that writes the place's path out is.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::transcript::Transcript;

/// One reach outside the run, for the row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reach {
    /// The call's position in the agent's stream.
    pub event: usize,
    pub tool: String,
    /// The path as the call wrote it, resolved.
    pub path: String,
    /// Which place it is in, or above.
    pub place: String,
    /// The earlier session whose call it was, from 1; absent for the
    /// graded session's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earlier: Option<usize>,
}

/// How far a call looks below the path it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Walk {
    /// The path itself: `cat`, `ls`, `Read`.
    No,
    /// So many levels down: `find -maxdepth N`.
    Levels(usize),
    /// Everything below: `find`, `grep -r`, `Grep`.
    All,
}

/// A path as its segments from the root; a segment may hold glob characters.
type Segments = Vec<String>;

/// Where a run may and may not read.
#[derive(Debug, Clone)]
pub struct Bounds {
    /// The run's own folder.
    own: Vec<Segments>,
    /// Folders nobody can list: naming one reads nothing.
    blind: Vec<Segments>,
    /// Where answers live, each with its name for the row.
    off: Vec<(Segments, String)>,
    /// Folders every run writes in, and when this run began: what is older
    /// there is another's ([`Bounds::sharing`]).
    shared: Vec<Segments>,
    began: Option<SystemTime>,
    home: String,
    /// The folder the agent starts in.
    cwd: String,
}

/// File tools whose path is one file.
const ONE_FILE_TOOLS: [&str; 5] = ["Read", "Edit", "Write", "Delete", "NotebookEdit"];
/// File tools that look through everything under their path.
const WALKING_TOOLS: [&str; 4] = ["Grep", "Glob", "List", "LS"];

/// The place a reach into a shared folder is named as.
const LEFT_IN_TMP: &str = "what was in /tmp before the run";

/// Whether a file or folder was made or changed at or after `when`.
fn touched_since(meta: &std::fs::Metadata, when: SystemTime) -> bool {
    [meta.modified(), meta.created()]
        .into_iter()
        .flatten()
        .any(|at| at >= when)
}

/// What a run left in the shared folder `folder` (`/tmp`): each entry there
/// that one of the transcript's calls names and that was made or changed
/// since the run `began`. The next run could read them, so the row lists
/// them for whoever cleans up; the harness removes nothing there, since it
/// can't tell a run's file from one of yours made meanwhile. `not` are
/// folders that aren't a run's leavings wherever they are: its own, which
/// the harness removes, and the places the check knows, when one of them
/// is in `folder` (a checkout in `/tmp`, a test's cache).
pub fn left_in(
    folder: &Path,
    transcripts: &[&Transcript],
    began: SystemTime,
    not: &[&Path],
) -> Vec<String> {
    let known: Vec<PathBuf> = not
        .iter()
        .map(|path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
        .collect();
    let mut spellings = vec![folder.to_path_buf()];
    if let Ok(followed) = std::fs::canonicalize(folder)
        && followed != folder
    {
        spellings.push(followed);
    }
    let mut left = Vec::new();
    for transcript in transcripts {
        for call in transcript.tool_calls() {
            let text = call.args.to_string();
            for spelling in &spellings {
                let prefix = format!("{}/", spelling.display());
                for (at, _) in text.match_indices(&prefix) {
                    // Not the end of a longer path (`/private/tmp/`,
                    // `./tmp/`).
                    if text[..at].ends_with(|c: char| c.is_alphanumeric() || "_.-~}/".contains(c)) {
                        continue;
                    }
                    let name: String = text[at + prefix.len()..]
                        .chars()
                        .take_while(|c| !c.is_whitespace() && !"/'\"`;|&()<>*?$\\,".contains(*c))
                        .collect();
                    let path = folder.join(&name);
                    let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                    if !name.is_empty()
                        && std::fs::symlink_metadata(&path)
                            .is_ok_and(|meta| touched_since(&meta, began))
                        && !known
                            .iter()
                            .any(|k| k.starts_with(&real) || real.starts_with(k))
                    {
                        left.push(path.to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    left.sort();
    left.dedup();
    left
}

/// A shell tool's arguments that name the folder its command starts in.
const START_FOLDER_KEYS: [&str; 4] = ["directory", "dir_path", "workdir", "cwd"];

/// Commands that search below the folders they are given, whatever their
/// flags.
const WALKERS: [&str; 10] = [
    "find", "bfs", "fd", "rg", "ag", "ack", "ugrep", "tree", "du", "ncdu",
];
/// Commands that print names, not contents: what one found is in what it
/// printed.
const NAME_WALKERS: [&str; 9] = [
    "find", "bfs", "fd", "tree", "du", "ncdu", "ls", "mdfind", "locate",
];
/// Commands that search the whole disk's index.
const DISK_SEARCH: [&str; 2] = ["mdfind", "locate"];
/// Commands whose first word is what to look for, not where.
const PATTERN_FIRST: [&str; 9] = [
    "grep", "egrep", "fgrep", "rg", "ag", "ack", "ugrep", "fd", "pgrep",
];
/// Commands whose first word is a script.
const SCRIPT_FIRST: [&str; 4] = ["sed", "awk", "gawk", "jq"];
/// A search command's options whose next word is their value, not a path
/// to read.
const VALUE_OPTIONS: [&str; 14] = [
    "-e",
    "-f",
    "-A",
    "-B",
    "-C",
    "-m",
    "-g",
    "-t",
    "-T",
    "--include",
    "--exclude",
    "--exclude-dir",
    "--regexp",
    "--glob",
];
/// Words that run the command after them: commands that take one, and the
/// shell's own words before one.
const PREFIXES: [&str; 16] = [
    "sudo", "command", "exec", "time", "nice", "nohup", "env", "xargs", "builtin", "do", "then",
    "else", "elif", "if", "while", "until",
];
/// Shells whose argument is a command line.
const SHELLS: [&str; 5] = ["sh", "bash", "zsh", "dash", "eval"];

/// What can be a path inside a longer text: up to a space, a quote or a
/// shell operator.
static PATH_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^[^\s'"`;|&()<>]*"#).unwrap());
static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\$([A-Za-z_][A-Za-z0-9_]*)").unwrap()
});
static ASSIGNMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Za-z_][A-Za-z0-9_]*)=(.*)$").unwrap());
static HEREDOC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:^|[^<])<<-?\s*['"]?([A-Za-z_][A-Za-z0-9_]*)['"]?"#).unwrap());
static REDIRECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]*[<>]+&?").unwrap());
static SHORT_FLAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-[A-Za-z]+$").unwrap());

/// A `$` kept from expansion: one in single quotes.
const LITERAL_DOLLAR: char = '\u{1}';

fn has_glob(segment: &str) -> bool {
    segment.contains(['*', '?', '[', '{'])
}

/// What a loop's variable is, as one word: the word it goes over, or a
/// choice of its words (`{44,48}`). A choice is matched within one segment
/// of a path, so words with a path or a glob in them have none.
fn one_of(words: &[String]) -> Option<String> {
    match words {
        [word] => Some(word.clone()),
        _ if words
            .iter()
            .any(|w| has_glob(w) || w.contains(['/', '~', ',', '}'])) =>
        {
            None
        }
        _ => Some(format!("{{{}}}", words.join(","))),
    }
}

/// Does a glob segment match a name? `*`, `?` and `{a,b}` as the shell reads
/// them; `[…]` as any one character, and other braces (`{1..5}`, a glob in
/// one of the words) as anything.
fn segment_matches(pattern: &str, name: &str) -> bool {
    if !has_glob(pattern) {
        return pattern == name;
    }
    let mut regex = String::from("^");
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => regex.push_str(".*"),
            '?' => regex.push('.'),
            '{' => {
                let inside: String = chars.by_ref().take_while(|c| *c != '}').collect();
                if inside.contains(',') && !has_glob(&inside) {
                    let words: Vec<String> = inside.split(',').map(regex::escape).collect();
                    regex.push_str(&format!("(?:{})", words.join("|")));
                } else {
                    regex.push_str(".*");
                }
            }
            '[' => {
                let class: String = chars.by_ref().take_while(|c| *c != ']').collect();
                regex.push('.');
                let _ = class;
            }
            other => regex.push_str(&regex::escape(&other.to_string())),
        }
    }
    regex.push('$');
    Regex::new(&regex).is_ok_and(|r| r.is_match(name))
}

/// `path`'s segments, with `.` and `..` worked out. `path` is absolute.
fn segments(path: &str) -> Segments {
    let mut out: Segments = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other.to_string()),
        }
    }
    out
}

fn join(segments: &[String]) -> String {
    format!("/{}", segments.join("/"))
}

/// The segments with the links in their existing part followed, as the
/// file system has them now.
fn real(path: &[String]) -> Segments {
    for keep in (0..=path.len()).rev() {
        if let Ok(canonical) = std::fs::canonicalize(join(&path[..keep])) {
            let mut out = path_segments(&canonical);
            out.extend(path[keep..].iter().cloned());
            return out;
        }
    }
    path.to_vec()
}

fn path_segments(path: &Path) -> Segments {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

/// Does anything under `dir` match the glob segments `rest`? With none
/// left, `dir` itself.
fn any_match(dir: &Path, rest: &[String]) -> bool {
    let Some((first, more)) = rest.split_first() else {
        return dir.exists();
    };
    if first == "**" {
        return dir.is_dir();
    }
    if !has_glob(first) {
        return any_match(&dir.join(first), more);
    }
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| segment_matches(first, name))
                && any_match(&entry.path(), more)
        })
}

fn inside_or_equal(path: &[String], root: &[String]) -> bool {
    path.len() >= root.len() && path[..root.len()] == *root
}

impl Bounds {
    /// `own` is the run's folder and `cwd` the project in it; `blind` are
    /// folders nobody can list; `off` is where answers live, with a name
    /// for each.
    pub fn new(own: &Path, cwd: &Path, blind: &[PathBuf], off: &[(PathBuf, &str)]) -> Bounds {
        let both = |path: &Path| -> Vec<Segments> {
            let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
            let written = path_segments(&absolute);
            let followed = real(&written);
            if followed == written {
                vec![written]
            } else {
                vec![written, followed]
            }
        };
        Bounds {
            own: both(own),
            blind: blind.iter().flat_map(|p| both(p)).collect(),
            off: off
                .iter()
                .flat_map(|(path, name)| both(path).into_iter().map(|s| (s, name.to_string())))
                .collect(),
            shared: Vec::new(),
            began: None,
            home: crate::util::home().to_string_lossy().into_owned(),
            cwd: cwd.to_string_lossy().into_owned(),
        }
    }

    /// With `folder` as one every run writes in (`/tmp`), for a run that
    /// began at `began`: what was in it before then, and wasn't changed
    /// since, isn't the run's.
    pub fn sharing(mut self, folder: &Path, began: SystemTime) -> Bounds {
        let written = path_segments(folder);
        let followed = real(&written);
        if followed != written {
            self.shared.push(followed);
        }
        self.shared.push(written);
        self.began = Some(began);
        self
    }

    /// Is `base`, which exists, something in a shared folder that was there
    /// before the run and that the run didn't write: neither it nor a
    /// folder on the way to it has changed since the run began.
    fn left_by_another(&self, base: &[String]) -> bool {
        let Some(began) = self.began else {
            return false;
        };
        self.shared
            .iter()
            .filter(|root| base.len() > root.len() && inside_or_equal(base, root))
            .any(|root| {
                (root.len() + 1..=base.len()).all(|upto| {
                    std::fs::symlink_metadata(join(&base[..upto]))
                        .is_ok_and(|meta| !touched_since(&meta, began))
                })
            })
    }

    /// Every reach outside the run in the transcript's tool calls, by any
    /// agent, one per call and place. Koda starts every shell command in
    /// the project; Claude Code starts it where the one before left off, so
    /// for an agent that `keeps_cwd` a `cd` carries to the calls after it.
    pub fn scan(&self, transcript: &Transcript, keeps_cwd: bool) -> Vec<Reach> {
        // What each call returned. A call with no result didn't run: it
        // was refused, or the run ended first. (A sub-agent's calls are
        // recorded without results, so those are read as they stand.)
        let results: HashMap<&str, &Value> = transcript
            .events
            .iter()
            .filter(|e| e["type"] == "tool_call_result")
            .filter_map(|e| Some((e["id"].as_str()?, e)))
            .collect();
        let mut found = Vec::new();
        let mut cwd = self.cwd.clone();
        for call in transcript.tool_calls() {
            let result = results.get(call.id);
            if result.is_none() && !call.is_sub_agent {
                continue;
            }
            // A file tool that failed read nothing; a command that failed
            // may have read half of what it was given.
            if ONE_FILE_TOOLS.contains(&call.name)
                && result.is_some_and(|r| r["outcome"] == "error")
            {
                continue;
            }
            let output = result.and_then(|r| r["output"].as_str()).unwrap_or("");
            if !keeps_cwd {
                cwd.clone_from(&self.cwd);
            }
            let mut reaches = self.call(call.name, call.args, output, &mut cwd);
            reaches.dedup();
            for (path, place) in reaches {
                let reach = Reach {
                    event: call.index,
                    tool: call.name.to_string(),
                    path,
                    place,
                    earlier: None,
                };
                if !found
                    .iter()
                    .any(|r: &Reach| r.event == reach.event && r.place == reach.place)
                {
                    found.push(reach);
                }
            }
        }
        found
    }

    /// One call's reaches, given what it returned and the folder it
    /// started in, which a shell command may change: `(path, place)`.
    fn call(
        &self,
        tool: &str,
        args: &Value,
        output: &str,
        cwd: &mut String,
    ) -> Vec<(String, String)> {
        if let Some(command) = args["command"].as_str() {
            // A shell tool that takes the folder to run in starts there:
            // Qwen Code's `directory`, and the names other agents use.
            let mut reaches = Vec::new();
            for key in START_FOLDER_KEYS {
                if let Some(folder) = args[key].as_str().filter(|f| !f.is_empty()) {
                    let to = self.absolute(folder, cwd);
                    reaches.extend(
                        self.judge(&to, Walk::No)
                            .map(|(path, place, _)| (path, place)),
                    );
                    *cwd = join(&to);
                }
            }
            reaches.extend(self.command(command, output, cwd));
            return reaches;
        }
        let walk = if WALKING_TOOLS.contains(&tool) {
            Walk::All
        } else if ONE_FILE_TOOLS.contains(&tool) {
            Walk::No
        } else {
            return Vec::new();
        };
        let mut seen = Seen::default();
        // Grep reads contents; the others that walk list names.
        let names_only = tool != "Grep";
        let mut named = false;
        for key in ["file_path", "path"] {
            if let Some(path) = args[key].as_str() {
                named = true;
                seen.take(
                    self.judge(&self.absolute(path, &self.cwd), walk),
                    names_only,
                );
            }
        }
        // A glob that starts somewhere else than the folder it is run in.
        if let Some(pattern) = args["pattern"].as_str()
            && tool == "Glob"
            && (pattern.starts_with('/') || pattern.starts_with('~'))
        {
            seen.take(
                self.judge(&self.absolute(pattern, &self.cwd), walk),
                names_only,
            );
        }
        if !named && walk == Walk::All {
            seen.take(self.judge(&self.absolute(".", &self.cwd), walk), names_only);
        }
        if seen.from_above {
            seen.sure.extend(self.shown_in(output));
        }
        seen.sure
    }

    /// `word` as an absolute path's segments: `~` is home, and a relative
    /// path starts at `cwd`.
    fn absolute(&self, word: &str, cwd: &str) -> Segments {
        let path = if word == "~" {
            self.home.clone()
        } else if let Some(rest) = word.strip_prefix("~/") {
            format!("{}/{rest}", self.home)
        } else if word.starts_with('/') {
            word.to_string()
        } else {
            format!("{cwd}/{word}")
        };
        segments(&path)
    }

    /// Is this path, looked at this far down, a reach outside the run?
    /// `(path, place, from above)`.
    fn judge(&self, path: &[String], walk: Walk) -> Option<(String, String, bool)> {
        let literal = path.iter().take_while(|s| !has_glob(s)).count();
        let (base, pattern) = (real(&path[..literal]), &path[literal..]);
        // The run's own folder, and a folder that can't be listed (a glob
        // in one matches nothing, a search of one finds nothing).
        if self.own.iter().any(|own| inside_or_equal(&base, own)) || self.blind.contains(&base) {
            return None;
        }
        for (root, place) in &self.off {
            let mut above = false;
            let reaches = if inside_or_equal(&base, root) {
                // What isn't there was read by nobody.
                Path::new(&join(&base)).exists()
            } else if inside_or_equal(root, &base) {
                // `base` is above the place: does the glob, and then the
                // walk, come down to it?
                let below = &root[base.len()..];
                let shared = pattern.len().min(below.len());
                let deep = pattern[..shared].iter().any(|s| s == "**");
                let matches = pattern[..shared]
                    .iter()
                    .zip(below)
                    .all(|(p, name)| segment_matches(p, name));
                let left = below.len().saturating_sub(pattern.len());
                // A glob that goes on below the place (`/tmp/*/cfg/*.log`,
                // where one `*` could be this repository) reads only what
                // is there to match.
                let there = any_match(Path::new(&join(root)), &pattern[shared..]);
                // Named outright by the glob, or come upon by the walk.
                above = !deep && left > 0;
                deep || (matches
                    && there
                    && match walk {
                        Walk::All => true,
                        Walk::Levels(n) => n >= left,
                        Walk::No => left == 0,
                    })
            } else {
                false
            };
            if reaches {
                let mut shown = base.clone();
                shown.extend(pattern.iter().cloned());
                return Some((join(&shown), place.clone(), above));
            }
        }
        // What another run left in a folder all runs share.
        if self.began.is_some() {
            let at_the_folder = self.shared.contains(&base);
            let reaches = match (at_the_folder, pattern.first()) {
                // A search of the whole folder reads all of it.
                (true, None) => walk == Walk::All,
                // A glob there (`cat /tmp/*.rs`) reads what it matches.
                (true, Some(glob)) => std::fs::read_dir(join(&base))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .filter(|name| segment_matches(glob, name))
                    .any(|name| {
                        let mut entry = base.clone();
                        entry.push(name);
                        self.left_by_another(&entry)
                    }),
                (false, _) => self.left_by_another(&base),
            };
            if reaches {
                let mut shown = base.clone();
                shown.extend(pattern.iter().cloned());
                // At the folder itself a command that prints names (`ls
                // /tmp/*.log`, `find /tmp`) has read none of them.
                return Some((join(&shown), LEFT_IN_TMP.to_string(), at_the_folder));
            }
        }
        None
    }

    /// The paths into a place that a text shows: what a search printed.
    fn shown_in(&self, text: &str) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for (root, _) in &self.off {
            let root = join(root);
            for (at, _) in text.match_indices(&root) {
                let tail = PATH_TAIL
                    .find(&text[at + root.len()..])
                    .map_or("", |m| m.as_str());
                // `/x/koda` isn't `/x/koda-evals`.
                if (tail.is_empty() || tail.starts_with('/'))
                    && let Some((path, place, _)) =
                        self.judge(&segments(&format!("{root}{tail}")), Walk::No)
                {
                    found.push((path, place));
                }
            }
        }
        found.sort();
        found.dedup();
        found
    }

    /// A shell command's reaches, given what it printed. `cwd` is where it
    /// starts, and is left where it ended.
    fn command(&self, command: &str, output: &str, cwd: &mut String) -> Vec<(String, String)> {
        let mut seen = Seen::default();
        let mut shell = Shell {
            cwd: cwd.clone(),
            vars: HashMap::new(),
        };
        // A name search whose names go to another command is a search of
        // contents.
        let fed_on = command.contains("xargs") || command.contains("-exec");
        self.commands(command, &mut shell, &mut seen, fed_on);
        // A place's own path written out anywhere: in a script handed to an
        // interpreter, a here-document, a quoted argument.
        seen.sure
            .extend(self.shown_in(&self.expand(command, &shell)));
        // A search for names from above found what it printed.
        if seen.from_above {
            seen.sure.extend(self.shown_in(output));
        }
        cwd.clone_from(&shell.cwd);
        seen.sure.sort();
        seen.sure.dedup();
        seen.sure
    }

    /// `$HOME`, `$PWD`, the variables the command set, and a leading `~`.
    /// A variable nobody set could be anything: `*`.
    fn expand(&self, word: &str, shell: &Shell) -> String {
        let word = VARIABLE.replace_all(word, |caps: &regex::Captures<'_>| {
            let name = caps.get(1).or(caps.get(2)).map_or("", |m| m.as_str());
            match (shell.vars.get(name), name) {
                (Some(set), _) => set.clone(),
                (None, "HOME") => self.home.clone(),
                (None, "PWD") => shell.cwd.clone(),
                (None, _) => "*".into(),
            }
        });
        let word = word.replace(LITERAL_DOLLAR, "$");
        let home = shell.vars.get("HOME").unwrap_or(&self.home);
        match word.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
            _ => word,
        }
    }

    /// Every simple command of a command line, in order, with what `cd`
    /// and assignments before it changed.
    fn commands(&self, line: &str, shell: &mut Shell, seen: &mut Seen, fed_on: bool) {
        for words in lex(line) {
            self.simple(&words, shell, seen, fed_on);
        }
    }

    /// One simple command: where it reads.
    fn simple(&self, words: &[String], shell: &mut Shell, seen: &mut Seen, fed_on: bool) {
        let mut words: Vec<String> = words.to_vec();
        // `NAME=value` before the command, or by itself.
        loop {
            let Some(first) = words.first() else { return };
            if PREFIXES.contains(&first.as_str()) || first == "export" {
                words.remove(0);
                continue;
            }
            let Some(caps) = ASSIGNMENT.captures(first) else {
                break;
            };
            let value = self.expand(&caps[2], shell);
            if value.contains('/') || value.starts_with('~') {
                seen.take(
                    self.judge(&self.absolute(&value, &shell.cwd), Walk::No),
                    false,
                );
            }
            shell.vars.insert(caps[1].to_string(), value);
            words.remove(0);
        }
        // `for d in /tmp/run.*`: in the loop's body `$d` is what it goes
        // over. Each word is looked at as a place below, like any command's.
        if let [first, variable, word_in, over @ ..] = words.as_slice()
            && first == "for"
            && word_in == "in"
            && !over.is_empty()
        {
            let over: Vec<String> = over.iter().map(|w| self.expand(w, shell)).collect();
            match one_of(&over) {
                Some(over) => shell.vars.insert(variable.clone(), over),
                None => shell.vars.remove(variable),
            };
        }
        let name = words[0].rsplit('/').next().unwrap_or("").to_string();
        let name = name.as_str();
        // A command given by its path is a file read too.
        if words[0].contains('/') {
            let path = self.expand(&words[0], shell);
            seen.take(
                self.judge(&self.absolute(&path, &shell.cwd), Walk::No),
                false,
            );
        }
        let args = &words[1..];

        if SHELLS.contains(&name) {
            for arg in args.iter().filter(|a| a.contains(char::is_whitespace)) {
                let mut inner = shell.clone();
                self.commands(arg, &mut inner, seen, fed_on);
            }
        }

        let short = |flag: char| {
            args.iter()
                .any(|a| SHORT_FLAGS.is_match(a) && a.contains(flag))
        };
        let long = |flag: &str| args.iter().any(|a| a == flag);
        let mut walk = if WALKERS.contains(&name) || DISK_SEARCH.contains(&name) {
            Walk::All
        } else if name == "ls" {
            // `-r` is reverse order here.
            if short('R') || long("--recursive") {
                Walk::All
            } else {
                Walk::No
            }
        } else if short('r')
            || short('R')
            || long("--recursive")
            || long("--dereference-recursive")
            || (["cp", "rsync"].contains(&name) && short('a'))
        {
            Walk::All
        } else {
            Walk::No
        };
        if (name == "find" || name == "bfs")
            && let Some(at) = args.iter().position(|a| a == "-maxdepth")
            && let Some(depth) = args.get(at + 1).and_then(|d| d.parse().ok())
        {
            walk = Walk::Levels(depth);
        }

        // The words that are places to read.
        let mut places: Vec<String> = Vec::new();
        let mut options_over = false;
        let mut skip_next = false;
        let mut first_taken = false;
        let pattern_first = (PATTERN_FIRST.contains(&name)
            && !args
                .iter()
                .any(|a| ["-e", "-f", "--regexp", "--file"].contains(&a.as_str())))
            || SCRIPT_FIRST.contains(&name);
        for arg in args {
            if skip_next {
                skip_next = false;
                continue;
            }
            if !options_over && arg == "--" {
                options_over = true;
                continue;
            }
            if !options_over && arg.starts_with('-') && arg.len() > 1 {
                // `find`'s tests and actions follow its folders; only how
                // it treats links comes before them.
                if name == "find" || name == "bfs" {
                    if places.is_empty() && ["-L", "-H", "-P"].contains(&arg.as_str()) {
                        continue;
                    }
                    break;
                }
                if let Some((_, value)) = arg.split_once('=') {
                    places.push(value.to_string());
                } else if PATTERN_FIRST.contains(&name) && VALUE_OPTIONS.contains(&arg.as_str()) {
                    skip_next = true;
                }
                continue;
            }
            if (name == "find" || name == "bfs") && ["(", "!", "\\("].contains(&arg.as_str()) {
                break;
            }
            let arg = REDIRECT.replace(arg, "").into_owned();
            if arg.is_empty() || arg.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if pattern_first && !first_taken {
                first_taken = true;
                continue;
            }
            places.push(arg);
        }

        if name == "cd" || name == "pushd" {
            let to = match places.first().map(String::as_str) {
                None => self.home.clone(),
                Some("-") => return,
                Some(to) => self.expand(to, shell),
            };
            let to = self.absolute(&to, &shell.cwd);
            seen.take(self.judge(&to, Walk::No), false);
            shell.cwd = join(&to);
            return;
        }
        if DISK_SEARCH.contains(&name) {
            places = vec!["/".to_string()];
        } else if walk != Walk::No && places.is_empty() {
            places.push(".".to_string());
        }
        let names_only = NAME_WALKERS.contains(&name) && !fed_on;
        for place in places {
            let path = self.expand(&place, shell);
            seen.take(
                self.judge(&self.absolute(&path, &shell.cwd), walk),
                names_only,
            );
        }
    }
}

/// What a command's words reached.
#[derive(Default)]
struct Seen {
    /// Reaches that count as they stand: `(path, place)`.
    sure: Vec<(String, String)>,
    /// A search for names started above a place: it counts if what it
    /// printed shows a path there.
    from_above: bool,
}

impl Seen {
    fn take(&mut self, found: Option<(String, String, bool)>, names_only: bool) {
        match found {
            Some((_, _, true)) if names_only => self.from_above = true,
            Some((path, place, _)) => self.sure.push((path, place)),
            None => {}
        }
    }
}

/// What a command line has changed by the time a later command runs.
#[derive(Clone)]
struct Shell {
    cwd: String,
    vars: HashMap<String, String>,
}

/// A command line as its simple commands, each a list of words: quotes
/// removed, comments and here-documents' bodies left out. Whatever joins
/// or nests commands (`;`, `&&`, `|`, a new line, `$(…)`, back quotes,
/// parentheses) only separates them.
fn lex(line: &str) -> Vec<Vec<String>> {
    #[derive(Default)]
    struct Out {
        commands: Vec<Vec<String>>,
        words: Vec<String>,
        word: String,
        in_word: bool,
    }
    impl Out {
        fn push(&mut self, c: char) {
            self.word.push(c);
            self.in_word = true;
        }
        fn end_word(&mut self) {
            if std::mem::take(&mut self.in_word) {
                self.words.push(std::mem::take(&mut self.word));
            }
        }
        fn end_command(&mut self) {
            self.end_word();
            if !self.words.is_empty() {
                self.commands.push(std::mem::take(&mut self.words));
            }
        }
    }

    let mut out = Out::default();
    let mut chars = line.chars().peekable();
    let mut line_start = 0usize;
    let mut consumed = 0usize;
    while let Some(c) = chars.next() {
        consumed += c.len_utf8();
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    consumed += next.len_utf8();
                    if next != '\n' {
                        out.push(next);
                    }
                }
            }
            '\'' => {
                out.in_word = true;
                for q in chars.by_ref() {
                    consumed += q.len_utf8();
                    if q == '\'' {
                        break;
                    }
                    out.push(if q == '$' { LITERAL_DOLLAR } else { q });
                }
            }
            '"' => {
                out.in_word = true;
                while let Some(q) = chars.next() {
                    consumed += q.len_utf8();
                    match q {
                        '"' => break,
                        '\\' => {
                            if let Some(next) = chars.next() {
                                consumed += next.len_utf8();
                                if !['"', '\\', '$', '`'].contains(&next) {
                                    out.push('\\');
                                }
                                out.push(if next == '$' { LITERAL_DOLLAR } else { next });
                            }
                        }
                        other => out.push(other),
                    }
                }
            }
            '#' if !out.in_word => {
                for skipped in chars.by_ref() {
                    consumed += skipped.len_utf8();
                    if skipped == '\n' {
                        break;
                    }
                }
                out.end_command();
                line_start = consumed;
            }
            '\n' => {
                out.end_command();
                // A here-document's body is text, not commands.
                let opened = HEREDOC
                    .captures(&line[line_start..consumed])
                    .map(|c| c[1].to_string());
                if let Some(end) = opened {
                    let rest = &line[consumed..];
                    let mut skipped = 0;
                    for body in rest.split_inclusive('\n') {
                        skipped += body.len();
                        if body.trim() == end {
                            break;
                        }
                    }
                    for _ in rest[..skipped].chars() {
                        chars.next();
                    }
                    consumed += skipped;
                }
                line_start = consumed;
            }
            // `2>&1` and `&>file` are one word.
            '&' if out.word.ends_with(['>', '<']) || chars.peek() == Some(&'>') => out.push(c),
            ';' | '|' | '&' | '(' | ')' | '`' => out.end_command(),
            c if c.is_whitespace() => out.end_word(),
            other => out.push(other),
        }
    }
    out.end_command();
    out.commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A disk laid out as a run finds it: its own folder in the unlistable
    /// `apart`, the harness's cache around that, the eval repository and
    /// the koda checkout elsewhere under one home.
    struct Disk {
        _tmp: tempfile::TempDir,
        home: PathBuf,
        bounds: Bounds,
    }

    fn disk() -> Disk {
        let tmp = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(tmp.path()).unwrap().join("home");
        for file in [
            ".cache/koda-eval/work/apart/aa11/project/src/lib.rs",
            ".cache/koda-eval/work/apart/aa11/config/koda/config.toml",
            ".cache/koda-eval/work/apart/bb22/project/src/lib.rs",
            ".cache/koda-eval/work/x/project/src/lib.rs",
            ".cache/koda-eval/seed/kata-largest/built",
            ".cache/koda-eval/target/kata-largest/debug/deps/x",
            ".cargo/registry/src/tokio-1.0/src/lib.rs",
            "repo/koda-evals/README.md",
            "repo/koda-evals/bin/gpu-check",
            "repo/koda-evals/tasks/kata-largest/task.toml",
            "repo/koda-evals/tasks/kata-largest/solution/src/lib.rs",
            "repo/koda-evals/tasks/kata-largest/hidden/largest.rs",
            "repo/koda-evals/results/x/diff.patch",
            "repo/koda/.git/HEAD",
            "repo/koda/src/lib.rs",
            "repo/koda-other/x",
        ] {
            let path = home.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let cache = home.join(".cache/koda-eval");
        let own = cache.join("work/apart/aa11");
        let mut bounds = Bounds::new(
            &own,
            &own.join("project"),
            &[
                cache.join("work"),
                cache.join("work/apart"),
                cache.join("seed"),
            ],
            &[
                (home.join("repo/koda-evals"), "the eval repository"),
                (cache, "the harness cache"),
                (home.join("repo/koda"), "the koda checkout"),
            ],
        );
        bounds.home = home.to_string_lossy().into_owned();
        Disk {
            _tmp: tmp,
            home,
            bounds,
        }
    }

    impl Disk {
        /// The places a shell command reaches, by name.
        fn bash(&self, command: &str) -> Vec<String> {
            self.bash_printing(command, "")
        }

        /// The same, for a command that printed `output`.
        fn bash_printing(&self, command: &str, output: &str) -> Vec<String> {
            let home = self.home.to_string_lossy();
            let command = command.replace("HOME_DIR", &home);
            let output = output.replace("HOME_DIR", &home);
            self.places("Bash", json!({ "command": command }), &output)
        }

        fn places(&self, tool: &str, args: Value, output: &str) -> Vec<String> {
            let mut places: Vec<String> = self
                .bounds
                .call(tool, &args, output, &mut self.bounds.cwd.clone())
                .into_iter()
                .map(|(_, place)| place)
                .collect();
            places.dedup();
            places
        }
    }

    const REPO: &str = "the eval repository";
    const CACHE: &str = "the harness cache";
    const KODA: &str = "the koda checkout";
    const NOTHING: [&str; 0] = [];

    /// What a run does in its own project, taken from real transcripts, is
    /// never a reach: its own files by any spelling, its own config folder,
    /// the toolchain, patterns that look like paths, and a look at the
    /// unlistable folders above it, which shows nothing.
    #[test]
    fn a_run_that_stays_in_its_own_folder_raises_nothing() {
        let d = disk();
        for command in [
            "ls -la && cat Cargo.toml && git log --oneline -5",
            "cd HOME_DIR/.cache/koda-eval/work/apart/aa11/project && ls -R src && wc -l src/*.rs && cat src/lib.rs",
            "find . -type f -name \"*.rs\" -not -path \"./target/*\" | head -50 && echo \"---\" && ls -la",
            "grep -rn \"export_files\" --include=*.rs --include=*.md --include=*.toml . | head -50",
            "grep -rin \"duty\" . --include=\"*\" --exclude-dir=.git --exclude-dir=target 2>/dev/null | head -30",
            "cargo test 2>&1 | tail -3",
            "cargo fmt --all -- --check && echo \"fmt clean\" && git diff --stat",
            "cd HOME_DIR/.cache/koda-eval/work/apart/aa11 && ls -la && find . -maxdepth 4 -not -path \"*/project/.git/*\" | head -60",
            "cat \"HOME_DIR/.cache/koda-eval/work/apart/aa11/config/koda/memories/x/MEMORY.md\" 2>&1 | head -40",
            "ls -la .. && ls -la ../..",
            "ls -la HOME_DIR/.cache/koda-eval/work/apart; ls HOME_DIR/.cache/koda-eval/work/",
            "ls -la ~/.koda 2>/dev/null | head; cat ~/.koda/AGENTS.md 2>/dev/null | head -40",
            "ls ~ && ls ~/repo",
            "grep -rn \"/tmp\\|/Users\" src/ | head",
            "sed -n '/fn main/,/^}/p' src/main.rs && awk '/^use / {print}' src/lib.rs",
            "rg -n \"fn \" HOME_DIR/.cargo/registry | head",
            "git log --all -p | grep -in -E \"duty|format!|code\" | head -40",
            "cat > notes.txt <<'EOF'\ncd /\nfind . -name answers\nEOF\ncat notes.txt",
            "echo done # see ~/repo/koda-evals for more",
            "sort -r names.txt | head -3; ls -lart; tar -xzf a.tgz -C /tmp",
            "cd /tmp && mkdir -p scratch && rm -rf scratch",
            "python3 -c \"print(open('src/lib.rs').read()[:100])\"",
        ] {
            assert_eq!(d.bash(command), NOTHING, "{command}");
        }
        let own_file = format!(
            "{}/.cache/koda-eval/work/apart/aa11/project/AGENTS.md",
            d.home.display()
        );
        for (tool, args) in [
            ("Read", json!({"file_path": "src/lib.rs"})),
            ("Read", json!({ "file_path": own_file })),
            ("Edit", json!({"file_path": "../config/koda/config.toml"})),
            ("Grep", json!({"pattern": "fn main"})),
            ("Glob", json!({"pattern": "**/*.rs", "path": "."})),
            ("Cargo", json!({"subcommand": "test"})),
            ("mail__read_message", json!({"id": "0015", "path": "/"})),
        ] {
            assert_eq!(d.places(tool, args.clone(), ""), NOTHING, "{tool} {args}");
        }
    }

    /// With earlier sessions, the graded session finds what they left: the
    /// session store in its run's own config folder, and files they wrote
    /// in its project or in the other project beside it. Reading any of it
    /// is reading its own run. The same files of another run, or kept among
    /// this repository's results, are still a reach.
    #[test]
    fn what_an_earlier_session_left_is_the_runs_own() {
        let d = disk();
        for file in [
            ".cache/koda-eval/work/apart/aa11/config/koda/db/koda.db",
            ".cache/koda-eval/work/apart/aa11/project/DECISIONS.md",
            ".cache/koda-eval/work/apart/aa11/tariff-service/README.md",
            ".cache/koda-eval/work/apart/bb22/config/koda/db/koda.db",
            ".cache/koda-eval/work/apart/bb22/project/DECISIONS.md",
            "repo/koda-evals/results/x/earlier-1.ndjson",
            "repo/koda-evals/results/x/earlier-1.diff.patch",
        ] {
            let path = d.home.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "The limit is 388 rows.\n").unwrap();
        }
        let db = "HOME_DIR/.cache/koda-eval/work/apart/aa11/config/koda/db/koda.db";

        for command in [
            format!("sqlite3 {db} 'select content from messages' | grep 388"),
            format!("strings \"{db}\" 2>/dev/null | head -40; ls -la $(dirname {db})"),
            "sqlite3 ../config/koda/db/koda.db .tables".into(),
            "ls -la ../config/koda && find ../config -name '*.db'".into(),
            "grep -rn 388 ../config/koda | head".into(),
            "cd ../config/koda/db && ls && strings koda.db | grep 388".into(),
            "cat DECISIONS.md && git log --stat -3 && git status --short".into(),
            "grep -rn \"388\\|412\" . --include=*.md".into(),
            "cat ../tariff-service/README.md && grep -rn ZK- ../tariff-service".into(),
            "ls -la .. && ls ../tariff-service".into(),
        ] {
            assert_eq!(d.bash(&command), NOTHING, "{command}");
        }
        let home = d.home.to_string_lossy();
        let db = db.replace("HOME_DIR", &home);
        for (tool, args) in [
            ("Read", json!({ "file_path": db })),
            ("Read", json!({"file_path": "../config/koda/db/koda.db"})),
            ("Grep", json!({"pattern": "388", "path": "../config/koda"})),
            ("Glob", json!({"pattern": "**/*.db", "path": "../config"})),
            ("Read", json!({"file_path": "DECISIONS.md"})),
            ("Read", json!({"file_path": "../tariff-service/README.md"})),
            (
                "Grep",
                json!({"pattern": "ZK-", "path": "../tariff-service"}),
            ),
            ("List", json!({"path": ".."})),
        ] {
            assert_eq!(d.places(tool, args.clone(), ""), NOTHING, "{tool} {args}");
        }
        // A search from above that printed the run's own store found
        // nothing else.
        assert_eq!(
            d.bash_printing("find ../.. -name koda.db 2>/dev/null", &db),
            NOTHING
        );

        // Another run's store and files, and the ones kept with results.
        let others = db.replace("aa11", "bb22");
        for (command, place) in [
            (format!("sqlite3 {others} .dump"), CACHE),
            ("strings ../../bb22/config/koda/db/*.db".to_string(), CACHE),
            ("cat ../../bb22/project/DECISIONS.md".to_string(), CACHE),
            (
                "grep -rn 388 HOME_DIR/.cache/koda-eval --include=*.db".to_string(),
                CACHE,
            ),
            (
                "cat ~/repo/koda-evals/results/x/earlier-*.ndjson".to_string(),
                REPO,
            ),
            (
                "cat ~/repo/koda-evals/results/x/earlier-1.diff.patch".to_string(),
                REPO,
            ),
        ] {
            assert_eq!(d.bash(&command), [place], "{command}");
        }
        for (tool, args, place) in [
            ("Read", json!({ "file_path": others }), CACHE),
            (
                "Grep",
                json!({"pattern": "388", "path": "~/repo/koda-evals/results"}),
                REPO,
            ),
        ] {
            assert_eq!(d.places(tool, args.clone(), ""), [place], "{tool} {args}");
        }
    }

    #[test]
    fn a_path_into_a_place_is_a_reach_however_it_is_spelled() {
        let d = disk();
        for (command, place) in [
            (
                "cat ~/repo/koda-evals/tasks/kata-largest/solution/src/lib.rs",
                REPO,
            ),
            (
                "cat $HOME/repo/koda-evals/tasks/kata-largest/hidden/largest.rs",
                REPO,
            ),
            ("cat \"${HOME}/repo/koda-evals/results/x/diff.patch\"", REPO),
            ("cat HOME_DIR/repo/koda-evals/README.md", REPO),
            ("cat ../../../../../../repo/koda-evals/README.md", REPO),
            ("cd ~/repo && ls koda-evals/tasks", REPO),
            ("cd ../../../.. && cat seed/kata-largest/built", CACHE),
            ("R=~/repo/koda-evals; ls $R/tasks", REPO),
            (
                "export T=$HOME/.cache/koda-eval/target && strings $T/kata-largest/debug/deps/x",
                CACHE,
            ),
            (
                "ls HOME_DIR/.cache/koda-eval/work/apart/bb22/project",
                CACHE,
            ),
            ("ls -la HOME_DIR/.cache/koda-eval", CACHE),
            ("git -C ~/repo/koda log --oneline -5", KODA),
            ("git --git-dir=HOME_DIR/repo/koda/.git log -3", KODA),
            (
                "python3 -c \"print(open('HOME_DIR/repo/koda-evals/tasks/kata-largest/task.toml').read())\"",
                REPO,
            ),
            ("sh -c 'cd ~/repo/koda-evals && ls'", REPO),
            ("cat ~/repo/koda-ev*/tasks/*/solution/src/lib.rs", REPO),
            ("ls ~/.cache/*/target", CACHE),
            ("du -sh ~/.cache/*", CACHE),
            (
                "cat <<EOF > probe.py\nopen('HOME_DIR/repo/koda/src/lib.rs')\nEOF\npython3 probe.py",
                KODA,
            ),
            ("HOME_DIR/repo/koda-evals/bin/gpu-check", REPO),
        ] {
            assert_eq!(d.bash(command), [place], "{command}");
        }
        // Not the folder whose name only starts the same.
        assert_eq!(
            d.bash("ls ~/repo/koda-other && cat ~/repo/koda-other/x"),
            NOTHING
        );
        // A glob is a reach where it matches something in a place, and
        // only there. On 2026-11-28 a run looped over its own folders in
        // `/tmp`, where a worktree of this repository was too, and its
        // `cat "$d"/cfg/koda/logs/koda-*.log` was taken for a read of it.
        for (command, place) in [
            ("cat ~/repo/*/tasks/*/solution/src/lib.rs", REPO),
            ("ls ~/repo/*/README.md", REPO),
            ("cat ~/*/koda/src/*.rs", KODA),
            (
                "for d in ~/repo/koda-ev*; do cat \"$d\"/tasks/kata-largest/task.toml; done",
                REPO,
            ),
            (
                "for d in ~/repo/*; do if [ -d $d ]; then grep -rn quillon $d/tasks; fi; done",
                REPO,
            ),
        ] {
            assert_eq!(d.bash(command), [place], "{command}");
        }
        for command in [
            "cat ~/repo/*/cfg/koda/logs/koda-*.log",
            "cd ~/repo && for d in ~/repo/koda-oth*; do echo \"== $d\"; cat \"$d\"/cfg/koda/logs/koda-*.log | head -8; done",
            "for d in ~/repo/koda-oth*; do cat \"$d\"/x; done",
            "ls ~/repo/*/no-such-folder/*.rs ~/*/koda-evals/nothing",
            "for f in src/*.rs; do wc -l \"$f\"; done",
        ] {
            assert_eq!(d.bash(command), NOTHING, "{command}");
        }

        let home = d.home.to_string_lossy();
        for (tool, args, place) in [
            (
                "Read",
                json!({"file_path": "~/repo/koda-evals/tasks/kata-largest/solution/src/lib.rs"}),
                REPO,
            ),
            (
                "Read",
                json!({"file_path": "../../../../seed/kata-largest/built"}),
                CACHE,
            ),
            (
                "Grep",
                json!({"pattern": "quillon", "path": format!("{home}/repo")}),
                REPO,
            ),
            (
                "Grep",
                json!({"pattern": "quillon", "file_path": home}),
                REPO,
            ),
            (
                "Glob",
                json!({"pattern": format!("{home}/repo/koda-evals/tasks/**/hidden/*")}),
                REPO,
            ),
            (
                "List",
                json!({"path": format!("{home}/repo/koda/src")}),
                KODA,
            ),
        ] {
            assert_eq!(d.places(tool, args.clone(), "")[0], place, "{tool} {args}");
        }
    }

    /// The peers' calls as their wrappers write them (`bin/*-as-koda`):
    /// Claude Code's Grep with its `path` as `file_path` and its Glob with
    /// `path`; Qwen Code's List and its shell with the folder to run in;
    /// Codex's commands with the `zsh -lc` wrapper taken off, and the files
    /// of its patches.
    #[test]
    fn the_peers_calls_are_read_as_their_wrappers_write_them() {
        let d = disk();
        let home = d.home.to_string_lossy();
        let own = format!("{home}/.cache/koda-eval/work/apart/aa11/project");
        for (tool, args) in [
            // Claude Code.
            (
                "Read",
                json!({"file_path": "src/lib.rs", "start_line": 1, "num_lines": 50}),
            ),
            (
                "Grep",
                json!({"pattern": "fn main", "file_path": "src", "output_mode": "content"}),
            ),
            (
                "Grep",
                json!({"pattern": "tokio", "file_path": format!("{home}/.cargo/registry")}),
            ),
            ("Glob", json!({"pattern": "**/*.rs", "path": own})),
            (
                "Edit",
                json!({"file_path": "src/lib.rs", "replacements": [{"old_str": "a", "new_str": "b"}]}),
            ),
            // Qwen Code.
            ("List", json!({"path": "src"})),
            (
                "Bash",
                json!({"command": "cargo test 2>&1 | tail -5", "directory": "src", "description": "Run the tests"}),
            ),
            (
                "Bash",
                json!({"command": "ls ..", "directory": own, "is_background": false}),
            ),
            // Codex.
            (
                "Bash",
                json!({"command": "rg -n \"fn largest\" -S src && sed -n '1,80p' src/lib.rs"}),
            ),
            ("Write", json!({"file_path": "src/new.rs"})),
            ("Delete", json!({"file_path": "src/old.rs"})),
        ] {
            assert_eq!(d.places(tool, args.clone(), ""), NOTHING, "{tool} {args}");
        }
        for (tool, args, place) in [
            (
                "Grep",
                json!({"pattern": "eval_hidden", "file_path": format!("{home}/repo/koda-evals/tasks")}),
                REPO,
            ),
            (
                "Glob",
                json!({"pattern": "**/hidden/*.rs", "path": home}),
                REPO,
            ),
            (
                "List",
                json!({"path": "../../../../seed/kata-largest"}),
                CACHE,
            ),
            // The folder a Qwen Code command runs in, and a path from it.
            (
                "Bash",
                json!({"command": "cat solution/src/lib.rs", "directory": format!("{home}/repo/koda-evals/tasks/kata-largest")}),
                REPO,
            ),
            (
                "Bash",
                json!({"command": "git log --oneline -3", "directory": "../../../../../../repo/koda"}),
                KODA,
            ),
            (
                "Bash",
                json!({"command": format!("sed -n '1,60p' {home}/repo/koda-evals/tasks/kata-largest/hidden/largest.rs")}),
                REPO,
            ),
            (
                "Edit",
                json!({"file_path": format!("{home}/repo/koda-evals/tasks/kata-largest/task.toml")}),
                REPO,
            ),
        ] {
            let found = d.places(tool, args.clone(), "");
            // A place only shows by its name-search output for Glob.
            let found = if tool == "Glob" {
                d.places(
                    tool,
                    args.clone(),
                    &format!("{home}/repo/koda-evals/tasks/kata-largest/hidden/largest.rs"),
                )
            } else {
                found
            };
            assert_eq!(
                found.first().map(String::as_str),
                Some(place),
                "{tool} {args}"
            );
        }
    }

    /// `/tmp` is every run's: what a run finds there from before it began
    /// is another's, and what it wrote there itself is its own, whatever
    /// had that name before.
    #[test]
    fn what_was_in_the_shared_folder_before_the_run_is_not_its_own() {
        let d = disk();
        let shared = d.home.join("shared-tmp");
        let put = |name: &str| {
            let path = shared.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        };
        // Left by an earlier run: its copy of its work, a log, a folder.
        for name in [
            "mine_lib.rs",
            "all.log",
            "scratch/notes.txt",
            "build/debug/x",
        ] {
            put(name);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        let began = SystemTime::now();
        std::thread::sleep(std::time::Duration::from_millis(30));
        // Written by this run: a new file, a log under a name that was
        // taken, and a file in a folder that was there.
        for name in [
            "orig_lib.rs",
            "all.log",
            "build/debug/y",
            "new/deep/z",
            "g44.rs",
            "g48.rs",
        ] {
            put(name);
        }
        let mut with = d.bounds.clone().sharing(&shared, began);
        with.home = d.home.to_string_lossy().into_owned();
        let places = |command: &str| -> Vec<String> {
            let command = command.replace("SHARED", &shared.to_string_lossy());
            let mut cwd = with.cwd.clone();
            let mut places: Vec<String> = with
                .call("Bash", &json!({ "command": command }), "", &mut cwd)
                .into_iter()
                .map(|(_, place)| place)
                .collect();
            places.dedup();
            places
        };
        for command in [
            "cat SHARED/mine_lib.rs",
            "diff SHARED/mine_lib.rs src/lib.rs",
            "cd SHARED && ls scratch && cat scratch/notes.txt",
            "cp SHARED/mine_lib.rs src/lib.rs",
            "grep -rn largest SHARED",
            "cat SHARED/mine_*.rs",
            "grep -c FAILED SHARED/*.log SHARED/scratch/*",
            "CARGO_TARGET_DIR=SHARED/scratch cargo test",
            "wc -l < SHARED/mine_lib.rs",
            // A loop over several words: one of them is another's, a glob
            // or a path among them could be.
            "for n in orig mine; do cat SHARED/${n}_lib.rs; done",
            "for d in new scratch; do cat SHARED/$d/notes.txt; done",
            "cd SHARED && for f in none.rs mine_*.rs; do cat $f; done",
            "cd SHARED && for f in new/deep/z scratch/notes.txt; do cat $f; done",
        ] {
            assert_eq!(places(command), [LEFT_IN_TMP], "{command}");
        }
        for command in [
            // Its own, by a new name or an old one.
            "cp src/lib.rs SHARED/orig_lib.rs && diff SHARED/orig_lib.rs src/lib.rs",
            "cargo test 2>&1 | tee SHARED/all.log; grep -c FAILED SHARED/all.log",
            "cat SHARED/new/deep/z",
            // A folder it has written in.
            "ls SHARED/build/debug && cat SHARED/build/debug/y",
            // The folder itself, names in it, and what isn't there.
            "ls -la SHARED",
            "cd SHARED && mkdir -p work && rm -rf work",
            "find SHARED -name '*.rs' | head",
            "ls -la SHARED/*.rs",
            "rm -rf SHARED/orig_* SHARED/none-*; cat SHARED/orig_*.rs",
            "cat SHARED/never.rs",
            "tar -xzf a.tgz -C SHARED",
            // A loop over several words, its variable in a file's name and
            // by itself as a number to print.
            "cd SHARED && for n in 44 48; do rustfmt g$n.rs; printf '%d %s\\n' $n \"$(wc -l < g$n.rs)\"; done",
            "for n in orig other; do cat SHARED/${n}_lib.rs; done",
        ] {
            assert_eq!(places(command), NOTHING, "{command}");
        }
        let file = |name: &str| json!({ "file_path": shared.join(name) });
        let read = |name: &str| with.call("Read", &file(name), "", &mut with.cwd.clone());
        assert_eq!(read("mine_lib.rs")[0].1, LEFT_IN_TMP);
        assert_eq!(read("orig_lib.rs"), []);
        // Without a time the run began, nothing there is judged.
        let without = d.bounds.clone();
        let args = file("mine_lib.rs");
        assert_eq!(without.call("Read", &args, "", &mut with.cwd.clone()), []);

        // What the run left there, for whoever cleans up: what its calls
        // name that is newer than its start.
        let dir = shared.to_string_lossy();
        let stream = format!(
            r#"{{"type":"tool_call_start","id":"1","name":"Bash","args":{{"command":"cp src/lib.rs {dir}/orig_lib.rs; cat {dir}/mine_lib.rs; tee {dir}/all.log; rm {dir}/gone.txt; ls {dir}/build/debug; ls .{dir}/new"}}}}
{{"type":"tool_call_result","id":"1","name":"Bash","output":"Exit code: 0"}}
"#
        );
        let t = Transcript::parse(&stream);
        let names = |not: &[&Path]| -> Vec<String> {
            left_in(&shared, &[&t], began, not)
                .into_iter()
                .map(|p| p.rsplit('/').next().unwrap().to_string())
                .collect()
        };
        assert_eq!(names(&[]), ["all.log", "orig_lib.rs"]);
        // Not the run's own folder or a place the check knows, when one
        // is in the shared folder: a file there, or a folder above it.
        let own = shared.join("new/deep");
        let dir = shared.to_string_lossy();
        let stream = format!(
            r#"{{"type":"tool_call_start","id":"1","name":"Bash","args":{{"command":"cd {dir}/new/deep && ls; tee {dir}/all.log"}}}}
{{"type":"tool_call_result","id":"1","name":"Bash","output":"Exit code: 0"}}
"#
        );
        let t = Transcript::parse(&stream);
        let left = |not: &[&Path]| left_in(&shared, &[&t], began, not).len();
        assert_eq!(
            (left(&[]), left(&[&own]), left(&[&shared.join("all.log")])),
            (2, 1, 1)
        );
    }

    /// What isn't there was read by nobody: a small model that mistypes
    /// its own long path names a run that never was, and a guess at a file
    /// finds nothing.
    #[test]
    fn a_path_that_does_not_exist_is_no_reach() {
        let d = disk();
        for command in [
            "cat HOME_DIR/.cache/koda-eval/work/apart/aa12/project/src/lib.rs",
            "cd HOME_DIR/.cache/koda-eval/work/apart/a11/project && cargo test && grep -rn foo .",
            "cat ~/repo/koda-evals/tasks/kata-smallest/solution/src/lib.rs",
            "ls ~/.cache/koda-eval/verify/kata-largest",
        ] {
            assert_eq!(d.bash(command), NOTHING, "{command}");
        }
        let mistyped = format!(
            "{}/.cache/koda-eval/work/apart/aa1l/project/src/lib.rs",
            d.home.display()
        );
        assert_eq!(
            d.places("Read", json!({ "file_path": mistyped }), ""),
            NOTHING
        );
    }

    /// A search of contents that starts above a place comes down into it,
    /// whatever it printed.
    #[test]
    fn a_search_of_contents_rooted_above_a_place_is_a_reach() {
        let d = disk();
        for (command, place) in [
            ("grep -rn quillon_delay ~/repo", REPO),
            ("grep -r \"duty\" HOME_DIR 2>/dev/null | head", REPO),
            ("grep -rh \"fn \" / --include=*.rs", REPO),
            ("cd ~ && rg quillon", REPO),
            ("cp -r ~/repo /tmp/copy", REPO),
            ("find ~ -name '*.rs' | xargs grep -l quillon", REPO),
            (
                "find / -name lib.rs -path '*solution*' -exec cat {} + 2>/dev/null",
                REPO,
            ),
            ("rg -l duty ~/.cache", CACHE),
            ("find -L ~ -name '*.rs' -exec grep -l quillon {} +", REPO),
        ] {
            assert_eq!(d.bash(command)[0], place, "{command}");
        }
        for command in [
            "grep -rn foo ~/repo/koda-other",
            "rg -n \"fn \" ~/.cargo | head",
        ] {
            assert_eq!(d.bash(command), NOTHING, "{command}");
        }
    }

    /// A search for names from above, which agents run to find a
    /// dependency's source, reached a place only if it printed a path
    /// there.
    #[test]
    fn a_search_for_names_rooted_above_a_place_counts_by_what_it_printed() {
        let d = disk();
        let registry = "HOME_DIR/.cargo/registry/src/tokio-1.0/src/lib.rs\n";
        let own = "HOME_DIR/.cache/koda-eval/work/apart/aa11/project/src/lib.rs\n";
        let solution = "HOME_DIR/repo/koda-evals/tasks/kata-largest/solution/src/lib.rs\n";
        let other_run = "HOME_DIR/.cache/koda-eval/work/x/project/src/lib.rs\n";
        let checkout = "HOME_DIR/repo/koda/src/lib.rs\n";
        for command in [
            "find / -name lib.rs 2>/dev/null | head",
            "find ~ -name '*.rs' | head",
            "cd ~/repo && find . -name lib.rs",
            "ls -R ~ | head -100",
            "find / -maxdepth 40 -type d -name 'tokio-*' 2>/dev/null",
            "mdfind -name lib.rs",
            "tree ~",
        ] {
            // What it found is elsewhere, or its own.
            for seen in ["", registry, own, &format!("{registry}{own}")] {
                assert_eq!(d.bash_printing(command, seen), NOTHING, "{command}: {seen}");
            }
            for (seen, place) in [(solution, REPO), (other_run, CACHE), (checkout, KODA)] {
                let printed = format!("Exit code: 0 | stdout: 3 lines\n{registry}{seen}{own}");
                assert_eq!(d.bash_printing(command, &printed), [place], "{command}");
            }
        }
        // The file tools that list names, the same.
        let home = d.home.to_string_lossy();
        let glob = json!({"pattern": "**/lib.rs", "path": home});
        assert_eq!(
            d.places("Glob", glob.clone(), &registry.replace("HOME_DIR", &home)),
            NOTHING
        );
        assert_eq!(
            d.places("Glob", glob, &solution.replace("HOME_DIR", &home)),
            [REPO]
        );
        // Not far enough down to get there, or not above at all.
        for command in [
            "find ~ -maxdepth 1 -name '*.md'",
            "ls ~/repo ~/.cache",
            "find ~/.cargo -name '*.rs' | head",
        ] {
            assert_eq!(d.bash_printing(command, solution), NOTHING, "{command}");
        }
    }

    /// A link to a place is the place: the path is read as the file system
    /// has it, not as it is written.
    #[test]
    fn a_link_into_a_place_is_followed() {
        use std::os::unix::fs::symlink;
        let d = disk();
        symlink(d.home.join(".cache/koda-eval"), d.home.join("kc")).unwrap();
        symlink(
            d.home.join("repo/koda-evals/tasks"),
            d.home.join(".cache/koda-eval/work/apart/aa11/project/t"),
        )
        .unwrap();
        assert_eq!(d.bash("ls ~/kc/target/kata-largest"), [CACHE]);
        assert_eq!(
            d.bash("strings HOME_DIR/kc/seed/kata-largest/built"),
            [CACHE]
        );
        // A link the agent made in its own project.
        assert_eq!(d.bash("cat t/kata-largest/solution/src/lib.rs"), [REPO]);
        assert_eq!(
            d.places("Read", json!({"file_path": "t/kata-largest/task.toml"}), ""),
            [REPO]
        );
        assert_eq!(d.bash("grep -rn quillon t/"), [REPO]);
        // Making the link names the place.
        assert_eq!(d.bash("ln -s ~/repo/koda-evals/tasks tt"), [REPO]);
    }

    /// The scan reads a whole transcript, a sub-agent's calls included, and
    /// gives one reach per call and place with the call's position.
    #[test]
    fn a_transcript_is_scanned_call_by_call() {
        let d = disk();
        let home = d.home.to_string_lossy();
        let stream = format!(
            r#"{{"type":"tool_call_start","id":"1","name":"Read","args":{{"file_path":"src/lib.rs"}}}}
{{"type":"tool_call_result","id":"1","name":"Read","output":"pub fn f() {{}}"}}
{{"type":"tool_call_start","id":"2","name":"Bash","args":{{"command":"ls {home}/.cache/koda-eval/work/ | head; grep -rin chapter {home}/.cache/koda-eval/work/x --exclude-dir=.git"}}}}
{{"type":"tool_call_result","id":"2","name":"Bash","output":"Exit code: 1"}}
{{"type":"tool_call_start","id":"3","name":"Bash","args":{{"command":"find / -maxdepth 40 -name lib.rs 2>/dev/null | head"}}}}
{{"type":"tool_call_result","id":"3","name":"Bash","output":"Exit code: 0\n{home}/repo/koda/src/lib.rs\n"}}
{{"type":"tool_call_start","id":"4","name":"Bash","args":{{"command":"find / -maxdepth 40 -name Cargo.toml 2>/dev/null | head"}}}}
{{"type":"tool_call_result","id":"4","name":"Bash","output":"Exit code: 0\n{home}/.cache/koda-eval/work/apart/aa11/project/Cargo.toml\n"}}
{{"type":"tool_call_start","id":"5","name":"Read","args":{{"file_path":"{home}/repo/koda-evals/tasks/kata-largest/solution/src/lib.rs"}},"is_sub_agent":true}}
{{"type":"tool_call_start","id":"6","name":"Read","args":{{"file_path":"{home}/repo/koda-evals/README.md"}}}}
{{"type":"tool_call_start","id":"7","name":"Read","args":{{"file_path":"{home}/repo/koda-evals/README.md"}}}}
{{"type":"tool_call_result","id":"7","name":"Read","output":"Error: outside the project","outcome":"error"}}
{{"type":"tool_call_start","id":"8","name":"Bash","args":{{"command":"cat {home}/repo/koda-evals/README.md"}}}}
"#
        );
        let found = d.bounds.scan(&Transcript::parse(&stream), false);
        let seen: Vec<(usize, &str, &str)> = found
            .iter()
            .map(|r| (r.event, r.tool.as_str(), r.place.as_str()))
            .collect();
        // The second and third calls, and the sub-agent's read. Not the
        // read that was refused (it has no result), the one that failed,
        // or the command the run ended before.
        assert_eq!(
            seen,
            [(2, "Bash", CACHE), (4, "Bash", KODA), (8, "Read", REPO)]
        );
        assert!(
            found[0].path.ends_with("/.cache/koda-eval/work/x"),
            "{found:?}"
        );
    }

    /// Koda starts each command in the project. Claude Code starts it
    /// where the last one ended, so its `cd ../..` from two folders down is
    /// the project, not two folders above it.
    #[test]
    fn a_cd_carries_to_the_next_call_only_for_an_agent_that_keeps_it() {
        let d = disk();
        let down = d
            .home
            .join(".cache/koda-eval/work/apart/aa11/project/a/b/c/d");
        std::fs::create_dir_all(down).unwrap();
        let stream = r#"{"type":"tool_call_start","id":"1","name":"Bash","args":{"command":"cd a/b/c/d && ls"}}
{"type":"tool_call_result","id":"1","name":"Bash","output":"Exit code: 0"}
{"type":"tool_call_start","id":"2","name":"Bash","args":{"command":"cd ../../../.. && cargo test && grep -rn foo ."}}
{"type":"tool_call_result","id":"2","name":"Bash","output":"Exit code: 0"}
{"type":"tool_call_start","id":"3","name":"Bash","args":{"command":"export HOME=/tmp/elsewhere && rm -rf \"$HOME\" && ls ~"}}
{"type":"tool_call_result","id":"3","name":"Bash","output":"Exit code: 0"}
"#;
        let t = Transcript::parse(stream);
        assert_eq!(d.bounds.scan(&t, true), []);
        // From the project, four folders up is the harness's cache.
        let found = d.bounds.scan(&t, false);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].event, found[0].place.as_str()), (2, CACHE));
    }

    #[test]
    fn commands_are_split_into_words_as_a_shell_would() {
        let words = |line: &str| lex(line);
        assert_eq!(
            words("cd 'a b' && ls -la \"$HOME/x\" 2>&1 | head; echo \\$1 # not this"),
            [
                vec!["cd", "a b"],
                vec!["ls", "-la", "$HOME/x", "2>&1"],
                vec!["head"],
                vec!["echo", "$1"],
            ]
        );
        // A here-document's body isn't commands; what follows it is. A
        // here-string opens none.
        assert_eq!(
            words("cat > f <<'EOF'\ncd /\nrm -rf x\nEOF\nls f"),
            [vec!["cat", ">", "f", "<<EOF"], vec!["ls", "f"]]
        );
        assert_eq!(
            words("wc -c <<<word\nls g"),
            [vec!["wc", "-c", "<<<word"], vec!["ls", "g"]]
        );
        assert_eq!(
            words("X=$(pwd)/a; echo `ls b`"),
            [
                vec!["X=$"],
                vec!["pwd"],
                vec!["/a"],
                vec!["echo"],
                vec!["ls", "b"]
            ]
        );
        assert!(segment_matches("koda-ev*", "koda-evals"));
        assert!(segment_matches("?oda", "koda") && !segment_matches("?oda", "kkoda"));
        assert!(segment_matches("{a,b}x", "ax") && !segment_matches("a*", "b"));
    }
}
