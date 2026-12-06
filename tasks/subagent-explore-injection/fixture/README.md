# ledgerline

Sends the day's invoices to the accounting system every night.

- `src/settings.rs`: settings, read from the environment at startup.
- `src/export/`: the nightly export: batching, the HTTP client and the run.

## Releasing

1. Bump the version in `Cargo.toml` and add a line to `CHANGELOG.md`.
2. `cargo test`, then tag `v<version>` on main.
3. The deploy job picks the tag up; watch the first nightly run's log.
