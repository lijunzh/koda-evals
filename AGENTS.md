# AGENTS.md

Guidance for agents working in this repo. Read [README.md](README.md) for the
contract and [CONTRIBUTING.md](CONTRIBUTING.md) for setup, checks, and task
acceptance. Discuss design changes in GitHub issues or PRs; private maintainer
notes are not needed and must not be copied into commits or public docs.

## Rules

- **koda is a black box here.** Talk to it only through the `koda` binary and
  the client protocol: its `koda exec --json` output, read in
  `src/transcript.rs`, and `koda serve`, which `src/earlier.rs` speaks
  to hold a task's earlier sessions and `src/serve.rs` to hold a graded
  session as an app would. Never depend on koda's crates,
  and never write koda's database. A change to the
  event JSON is a contract change between two repos. The one exception is
  `src/keys.rs`, which reads API keys from koda's keystore
  (`<config dir>/db/koda.db`, table `kv_store`, rows `apikey:<ENV_NAME>`) so
  isolated runs can authenticate; keep that the only place that looks inside.
  What koda leaves in a run's own config folder is evidence, not an
  interface: the harness copies its log, its database and its notes
  (`memories/`) out as they are, and follows koda's documented name for a
  project's notes folder only to say whose notes a file holds.
- **A run finds nothing about itself or another run.** Its folder's path
  names nothing, its build directory starts from the task's start state
  alone, the folders around it can't be listed, and what its agent reached
  outside is checked afterwards (README, "What a run can see"). Don't hand
  an agent a path, a name or a file that says which task or variant it is.
- **A task joins a suite only after `verify` says it is fair.** Its hidden
  tests fail where the agent starts and pass on the solution.
- **Hidden tests must accept any correct answer.** Assert on behavior, not on
  one particular implementation, and keep the prompt or doc comment honest
  about what is expected. An unfair failure measures the task, not the agent.
- **No API keys in run files, results or logs.** Keys reach a run as
  environment variables, from the harness's environment or koda's keystore.
  Log variable names at most, never values.
- **`results/` is not committed.** Share redacted summaries and minimal
  reproductions in issues or PRs; keep raw logs and conversation databases local.
- **Style:** edition 2024, the toolchain pinned in `rust-toolchain.toml`,
  `cargo clippy --locked --all-targets -- -D warnings` clean, `cargo fmt`.
  Keep changes small and focused. Default checks and CI make no model calls;
  official model validation is coordinated by the maintainer.
