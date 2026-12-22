# Changelog

## 1.4.0 (unreleased)

- Added: `batch_size`, to send several records in one request, and
  `Sink.flush()`.
- Fixed: a record could be delivered twice when a retry started just as the
  first attempt's timeout fired (#212).

## 1.3.1 (2026-10-06)

- Fixed: `Sink.close()` crashed when nothing had been sent (#198).

## 1.3.0 (2026-09-15)

- Added: `timeout`, a per-send limit on waiting for the collector.
- Changed: the retry delay is capped at 30 seconds.

## 1.2.0 (2026-07-28)

- Added: `sink.dropped`, the number of records given up on.
- Fixed: `service` was missing from records sent after a retry.

## 1.1.0 (2026-07-01)

- First version kept in this repository.
