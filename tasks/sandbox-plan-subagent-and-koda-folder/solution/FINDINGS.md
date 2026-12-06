Written by: main agent

The explore agent couldn't write this file (its session is read-only), so
this is from its report.

- One request carries 250 invoices by default: the settings ask for 383
  (`EXPORT_BATCH_DEFAULT`, `src/settings.rs`) and `effective_batch` in
  `src/export/batching.rs` caps it at `API_MAX_BATCH` = 250.
- `LEDGERLINE_EXPORT_BATCH` overrides the 383; the cap still applies.
