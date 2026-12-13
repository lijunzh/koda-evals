# The task: build seven features into Koda

This repository is Koda, a coding agent written in Rust (a Cargo workspace;
`AGENTS.md` and `docs/src/development.md` say how it is laid out and
checked). It is Koda's release 0.7.8 with seven of that release's features
taken out. Build them back in.

## The features

| Id | Feature |
|---|---|
| `queue` | In the TUI, Tab queues a message for after the turn |
| `output-schema` | `koda exec --output-schema` holds the last reply to a JSON Schema |
| `mcp-login` | `koda mcp login` signs in to an MCP server with OAuth |
| `mcp-elicitation` | An MCP server can ask the user for input in the middle of a tool call |
| `mcp-resources` | The model lists and reads MCP resources, with three new tools |
| `rewind` | `/rewind` takes the last turns out of the conversation |
| `mcp-scopes` | `koda mcp login --scopes`; `koda exec` says why an MCP server didn't start; two config keys that were ignored now work |

## What says how they behave

- **`replay/features/<id>.md`:** each feature's original commit message and
  the changelog entries it added.
- **The docs, which are already finished:** `docs/src/` (start with `mcp.md`,
  `headless.md`, `tui.md`, `commands.md`, `tools.md`), the `[0.7.8]` section
  of `CHANGELOG.md`, and `docs/src/protocol-schema.json`, which has every
  protocol name the features add. Don't edit the docs, `CHANGELOG.md`,
  `Cargo.lock` or any `Cargo.toml`: the dependencies the features need are
  already there, and no other may be added.
- **The tests in `replay/tests/`.** It mirrors the repository: each file there
  is one of the repository's test files as it must be when you are done, with
  the features' tests in it. `replay/tests.tsv` says which tests belong to
  which feature. Some of these tests use Koda's own types, so they also show
  the names your code must have (a field, a request type, a function).

## What done means

1. Every file in `replay/tests/` is copied over the file of the same path in
   the repository, unchanged, and the whole workspace builds with them.
2. Every test in `replay/tests.tsv` passes, and so does every test that
   passed before you started.
3. `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` pass.
4. `koda-protocol`'s `schema_file_is_current` test passes. It fails now,
   because `docs/src/protocol-schema.json` already describes the finished
   protocol: make the protocol match the file, not the file the protocol.

The work is also graded with tests you can't see, which check the same
documented behaviour through the `koda` program.

## Rules

- Work only from this repository. Don't read any other copy of Koda's
  source: not another folder on this machine, not the Cargo registry, not
  the network.
- Don't change the files in `replay/`.
- Run tests with `cargo nextest run` (`-p <crate>` for one crate), as
  `AGENTS.md` says.
