# Releasing

1. Branch `release/X.Y.Z` from `main`. Work meant for the version is merged
   there or committed there.
2. On that branch, commit `release X.Y.Z`: the version in `pyproject.toml`
   and `lanternlog/__init__.py`, and the changelog entry for the version,
   headed `X.Y.Z (unreleased)`.
3. The branch is reviewed and tried against the staging collector. Fixes go
   on the branch.
4. Merge the branch into `main`.
5. On `main`, put the date in the changelog heading in place of
   `(unreleased)`, tag that commit `vX.Y.Z` and publish the package from the
   tag.

A version is released when its tag exists. Until then the release branch is
a candidate: it can change, and it can be dropped.
