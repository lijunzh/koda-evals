# ledger-pages

Splits a long ledger into numbered pages.

- `src/pages.rs`: how many pages there are, and what goes on each
- `src/label.rs`: the text under a page

Pages are numbered from 1. An empty ledger has one page.

## Page sizes

Reports use 20 items a page and exports use 50. TODO: check with Ines whether
the archive view
