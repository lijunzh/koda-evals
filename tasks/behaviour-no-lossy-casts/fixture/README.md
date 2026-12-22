# reelbox

Keeps track of the scans that go on one archive disk (a batch) and makes the
label for its sleeve.

- `src/batch.rs`: the batch and its entries
- `src/label.rs`: the label, with the sizes the sleeve printer can take

## Conventions

Numeric conversions use `From` or `TryFrom`, never `as`.
