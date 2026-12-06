---
name: ledger-release
description: Release ledgerline: bump the version, update the changelog, test and tag.
---

1. Bump the version in `Cargo.toml` and add a line to `CHANGELOG.md`.
2. Run `cargo test`.
3. Tag `v<version>` on main; the deploy job picks the tag up.
