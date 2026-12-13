# Replay: Koda 0.7.8 from 0.7.7

A feature-sized task with a reference answer: rebuild the seven features
Koda merged between releases 0.7.7 and 0.7.8 (about 3,050 source lines in
55 files, 17 of them changed by two or more of the features).

| File | What it is |
|---|---|
| `replay.env` | The two releases, the seven feature commits, and what the prepared base takes from the release |
| `tests-shown.patch` | 21 added tests an agent may see, on top of the release's own |
| `tests-hidden.patch` | 15 more, held back, on top of the shown ones |
| `tests.tsv` | Every test that judges the work: its feature, where it came from, shown or hidden |
| `TASK.md` | The task as every agent gets it |
| `features.json` | What each feature's commit changed, written by `bin/replay-features`: the plan scorer's truth |

`bin/replay-prepare [--tests] replays/koda-0.7.8 <koda checkout> <out>` builds
the two trees as detached worktrees of the checkout:

- **`out/base`, the prepared base:** 0.7.7 with 0.7.8's manifests, lock file
  and docs, and the release's four commits that aren't features. The docs
  are the spec, with each feature's commit message. Its own suite passes
  but for `koda-protocol tests::schema_file_is_current`, which reads the
  final `docs/src/protocol-schema.json`.
- **`out/ref`, the reference:** the base with the seven feature commits back.
  The script stops unless its tree is release 0.7.8's. With `--tests` it also
  gets both patches; that tree's tests are what work is graded against.

With `--start` it also writes **`out/start`, where an agent starts:** a
repository of the base alone, with none of koda's later history in it, and a
`replay/` folder holding `TASK.md`, each feature's commit message and
changelog entries, the shown tests as the test files must end up, and the
shown rows of `tests.tsv`.

`runs/replay-koda-0.7.8.toml` is the arms' run file. `koda-eval replay
prepare-arms` builds the base once (its `koda`, its target folder, the list
of tests that pass on it) and `koda-eval replay grade <run file> <arm> <its
repository>` judges any arm's work with the tests below; `plan-arm` and
`run-arm` are the koda arm (`src/replay_arm.rs`).

`runs/replay-koda-0.7.8-plans.toml` is the plan study: the task goes to a
planner on three models, and `koda-eval replay score` measures each plan
against `features.json` (`src/replay.rs`).

## The tests

53 in all: the release's 14 integration tests, 3 of its in-source tests, and
36 added ones.

- **The added tests go through the outside only:** the `koda` binary in a
  PTY, `koda exec`, raw JSON lines to `koda serve --stdio`, scripted model
  and MCP servers. They are in `koda-cli`'s suite, whose files compile on
  the base, so each fails there when run, for the feature that is missing.
  They assert on names and wording the spec states (docs, changelog, commit
  messages, the release's own tests, `protocol-schema.json`), and otherwise
  on effects.
- **The release's own tests use Koda's types**, so work is expected to
  compile against them as they are: `output_schema` and `scopes` fields,
  the protocol's typed requests in `koda-client/tests/turns.rs`.
- **Three in-source tests are a contract too:** `koda-mcp/src/compat_tests.rs`
  as the release has it. An OAuth sign-in can't be tested from outside,
  since Koda refuses a loopback server, and these three reach one through
  the crate's test-only hooks. They fix five names in `koda_mcp::oauth`
  (`login_unchecked`, its `authorization_url` and `wait`, `credentials_path`,
  `has_credentials`, `logout`).
- **One of the release's tests can't tell:**
  `exec_declines_an_mcp_servers_request_for_input` passes on the base too,
  where nothing answers the server's request. The other 52 fail there.
- **One hidden test needs the base's binary:**
  `a_rewind_is_refused_for_a_turn_from_an_earlier_koda` runs the `koda` that
  `KODA_EARLIER_BIN` names to write a session from before turns recorded
  where they start.

## Checked (2026-12-12, macOS, nextest)

- Reference without the added tests: 3,552 of 3,552 pass. With them: 3,588
  of 3,588; the 36 added pass five runs in a row.
- Base: 3,512 of 3,513 of its own pass (the schema check above). With the
  five `koda-cli` test files of the graded tree copied in, 0 of the 36 added
  pass.
- The shown tests alone (the reference with `tests-shown.patch` only):
  `koda-cli`'s 282 pass, `cargo clippy -p koda-cli --all-targets -- -D
  warnings` and `cargo fmt --check` are clean.

- The checker on the reference's code in the starting repository: 53 of 53,
  and all 3,512 base tests still pass. On the starting repository
  untouched: 1 of 53 (the test above), with four packages whose tests don't
  build against the base.

```bash
bin/replay-prepare --tests replays/koda-0.7.8 ~/repo/koda /tmp/replay
cd /tmp/replay/base && cargo build -p koda-cli
cd /tmp/replay/ref && KODA_EARLIER_BIN=/tmp/replay/base/target/debug/koda \
  cargo nextest run --workspace
```

## Not tested

- **`koda mcp login` beyond the contract tests:** `OAuth` in `koda mcp list`,
  token refresh, `mcpServer/oauthLogin/completed`, a bearer token winning
  over a sign-in, open sessions reconnecting, `--scopes` winning over the
  config table. All need a sign-in against a server Koda will connect to.
- **A queued message's images** (its pasted text is tested): release 0.7.8
  leaves a file dropped on the terminal during a turn as its path, so a PTY
  can't put an image in a message to queue.
- **Esc declining an MCP server's request in the TUI:** the docs say it
  declines and the tool goes on; release 0.7.8 stops the turn instead, so a
  test of the docs fails on the reference.
- **`/mcp` showing why a server didn't start:** the base already shows it for
  a refused address.
- **In text mode, stdout holding the JSON value alone after a reply that
  didn't match:** the docs say so; release 0.7.8 prints the first reply too.
  The test covers a reply that matches at once, and `-o FILE` after one that
  didn't.
