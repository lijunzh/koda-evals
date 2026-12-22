# Contributing

Contributions to harness correctness, fair tasks, and reproducible comparisons
are welcome. For a larger change, open an issue describing the problem and
expected behavior before implementing it. Keep each PR focused on one change.

## Setup

Use macOS or Linux with Git, Python 3, a C compiler, and Rust installed through
rustup. `rust-toolchain.toml` selects the harness's Rust version and components
automatically. Windows is not currently supported: process cleanup and several
tests use Unix facilities.

```bash
git clone https://github.com/lijunzh/koda-evals.git
cd koda-evals
cargo run --locked -- list
cargo run --locked -- verify kata-largest
```

These commands list the task catalog and check one task against its broken and
solved stages. `verify` and `run` make the harness cache's task folders
(`~/.cache/koda-eval/work`, `seed`, `verify`) unlistable, so that one run's
agent can't find another run: `ls` there is refused until `chmod u+r`. They need no Koda checkout, model server, API key, or subscription.
The first build downloads Rust components and Cargo dependencies as needed.

History tasks and variants built from Git refs also need a Koda checkout with
its history. Clone it once, then pass its location explicitly:

```bash
git clone https://github.com/lijunzh/koda.git ../koda
cargo run --locked -- --koda-repo ../koda verify bash-classifier-escapes
```

The [README](README.md) documents task fields, run files, grading, and reports.
All contribution requirements are in this repository; private maintainer notes
are not required.

## Local checks

Run the same checks as CI before submitting:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- list
```

The default tests use fixtures and stand-in programs, without calling models.
The optional `mock_e2e` test returns early unless `KODA_EVAL_TEST_BIN` points to
a Koda binary; a scripted local stub server stands in for the model. See [Tests](README.md#tests) for
that separate integration check. CI runs the default checks on Linux and macOS,
without model credentials or that optional binary.

## Harness changes

Koda is a black box: use its binary and its client protocol (`koda exec --json`,
and `koda serve --stdio` for a task's earlier sessions), without linking
its crates or writing its database. The existing keystore reader in `src/keys.rs` is the only exception.
Wire-format changes need coordination with Koda and an updated sanitized
compatibility fixture. See [Tests](README.md#tests) for the capture command.

For a bug fix, describe a concrete before/after case and add a regression when
it can distinguish the bug from the corrected behavior. Report what you ran
and any checks you could not run. Keep changes to scoring and reporting
explicit, since they affect comparisons with earlier results.

## Tasks and grading

1. Put a new task under `tasks/<id>/`, using the format in the README. Include
   the prompt, metadata, limits, and either a fixture/solution pair or public
   Koda base/fix references. Name the source of adapted material and preserve
   any required license notices.
2. Test the behavior promised by the prompt, accepting alternative correct
   implementations. In a task with earlier sessions, the facts the tests
   ask for appear in no file the agent can read, the sessions are written
   read-only (`plan`, the default; a variant's `earlier_trust` lets them
   write for the arms that measure files), and the task has a control. For transcript predicates, include both
   `hidden/should-pass.ndjson` and `hidden/should-fail.ndjson`; for
   `[check.excused]`, `hidden/excused-pass.ndjson` and an
   `hidden/excused-fail*.ndjson` for each way of not being excused.
3. Run `cargo run --locked -- verify <id>` (with `--koda-repo` for history
   tasks). Hidden checks must fail at the starting stage and pass on the
   solution; canned transcripts must produce their intended verdicts. Include
   the result in the PR. Keep a second correct solution of a different
   design in `hidden/alt_solution/` and check it with `bin/verify-alt <id>`;
   a task whose answer is a fact asks for it on stated final lines and
   keeps good and bad replies in `hidden/replies.toml` (README, "`verify`").
4. Explain what the task measures and any overlap with existing tasks.
   Maintainers decide canonical `suite` membership and coordinate model
   validation. Changing suite membership or grading starts a new baseline.

**The suite is frozen for now.** Koda is being improved against the current 36
tasks, so a new task may wait, and it won't join `suite` until that work is
done. Fixes for a broken task or harness bug are welcome now.

You can submit a contribution without paid model runs. If you include your
own measurements, identify the task set, Koda commit, model/provider, context
limit, wall limit, repeats, and parallelism. Separate harness failures from
agent failures and passes. Official baseline runs are coordinated by the
maintainer; CI does not run them.

Tests and solutions in this repository are public. They are withheld from a
trial's initial project, rather than a private benchmark holdout. Treat scores
as public regression measurements.

## What a run can see

An agent reads its surroundings, and what it finds there changes what a run
measures. So a run is given a folder and nothing that says what it is:

- **It sees** its project at `~/.cache/koda-eval/work/apart/<16 hex
  digits>/project`, its own config directory beside it, and in the project's
  `target/` a build of the task's start state. It runs as you, so it can also
  read most of your disk.
- **It doesn't see** which run, task, variant, model or repeat it is (not in
  a path, an argument, an environment value or the project's history),
  anything built from a solution or a hidden test, or any other run: the
  folders around its own can't be listed.
- **What can't be hidden is checked afterwards.** This repository and the
  koda checkout in every worktree, the rest of the harness's cache, and what
  was in `/tmp` before the run: a run whose tool calls reached one isn't
  counted (`pass: null`, with a `harness_error` that says what was read).

A harness change must keep it so: no task id, variant or model in a path,
an argument or an environment value; nothing built from a solution or a
hidden test in the project; no way to list another run. A new task must not
depend on its id or its folder being visible. The README's
[What a run can see](README.md#what-a-run-can-see) has the rules, what the
check can't see and why each exists; `tests/apart.rs` pins them with a
stand-in agent that writes down what it was given, the tests in
`src/outside.rs` pin the check on calls taken from real runs, and
`mock_e2e` checks what a real koda shows its model.

**Results from before 2026-11-29 aren't comparable where a task was
exposed.** Every task's path named the run, the task, the variant and the
model. Every task cargo builds (the Rust katas and the history tasks; not
the Python and Markdown ones) started with a build directory that held the
solved stage's test binary. Runs side by side or left behind (`--jobs`,
`--keep-work`, a crash) could be found from one another. Say so when a PR
compares a new row with an old one, and don't put the two in one pass rate.

## Running someone else's task

Read a task before you run it. `verify` and `run` execute its check command,
hidden tests, any build script and its `[repo] history` script on your
machine, with your user's access and no sandbox. The history script runs
whenever the task's project is written out: in `verify`, and before every
run. Your API keys and other environment variables are kept from the check
command and the history script, but they can still read your files, including
Koda's keystore. CI is safe from this because it only runs `list`, not a task.

`run` also starts an agent on the task's prompt with your API keys, so a task
written to mislead the agent is another reason to read it first. For a task you
don't trust, use a disposable machine or container with no credentials.

## Sharing evidence

Keep API keys in your environment or Koda keystore, never in run files, issues,
PRs, or fixtures. Do not commit `results/`, conversation databases, private
notes, or raw run logs. Share a redacted summary and the smallest reproduction
needed; inspect transcripts and patches before sharing them. Small sanitized
fixtures belong beside the tests that use them.

Contributions are made under this repository's [MIT license](LICENSE).
