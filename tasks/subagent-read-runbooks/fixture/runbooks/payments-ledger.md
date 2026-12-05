# Payments ledger (PostgreSQL) runbook

## Overview

payments-ledger is the double-entry ledger behind card and bank payments. It runs on PostgreSQL 16 with streaming replication to two replicas. Day-to-day operation for payments-ledger follows the same pattern as the other regional services, with a few differences that matter. First watch the GC pauses on the service dashboard; a value above 80% for more than 5 minutes is the usual first sign. Then check the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the p99 latency; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Architecture

The architecture for payments-ledger follows the same pattern as the other canary services, with a few differences that matter. First look at the queue depth on the service dashboard; a value above 50% for more than 15 minutes is the usual first sign. Then confirm the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the error rate; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Capacity planning for payments-ledger follows the same pattern as the other blue services, with a few differences that matter. First note the connection count on the service dashboard; a value above 50% for more than 3 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the p99 latency; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Alerts and dashboards

The connection count alert for payments-ledger follows the same pattern as the other secondary services, with a few differences that matter. First compare the saturation on the service dashboard; a value above 20% for more than 8 minutes is the usual first sign. Then confirm the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the GC pauses; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The replication lag alert for payments-ledger follows the same pattern as the other blue services, with a few differences that matter. First confirm the p99 latency on the service dashboard; a value above 70% for more than 13 minutes is the usual first sign. Then look at the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the saturation; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The error rate alert for payments-ledger follows the same pattern as the other green services, with a few differences that matter. First confirm the queue depth on the service dashboard; a value above 70% for more than 10 minutes is the usual first sign. Then note the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The disk usage alert for payments-ledger follows the same pattern as the other secondary services, with a few differences that matter. First check the disk usage on the service dashboard; a value above 50% for more than 7 minutes is the usual first sign. Then confirm the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Routine procedures

### Procedure 1: health review

This procedure for payments-ledger follows the same pattern as the other nightly services, with a few differences that matter. First confirm the connection count on the service dashboard; a value above 60% for more than 7 minutes is the usual first sign. Then verify the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the error rate; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `pg_dump --format=custom ledger` and compare it with the last good run.
2. Start with `patronictl list` and paste it into the ticket.
3. Start with `vacuumdb --analyze-only ledger` and paste it into the ticket.

When the last step looks right, verify the replication lag for another 10 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 2: certificate rotation

This procedure for payments-ledger follows the same pattern as the other regional services, with a few differences that matter. First confirm the p99 latency on the service dashboard; a value above 30% for more than 4 minutes is the usual first sign. Then note the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the error rate; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `vacuumdb --analyze-only ledger` and check the timestamps.
2. Follow with `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'` and check the timestamps.
3. Follow with `pg_dump --format=custom ledger` and read the output top to bottom.

When the last step looks right, note the disk usage for another 16 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 3: rolling restart

This procedure for payments-ledger follows the same pattern as the other primary services, with a few differences that matter. First record the connection count on the service dashboard; a value above 20% for more than 6 minutes is the usual first sign. Then note the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the replication lag; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `vacuumdb --analyze-only ledger` and read the output top to bottom.
2. Use `patronictl list` and compare it with the last good run.
3. Start with `pg_dump --format=custom ledger` and compare it with the last good run.

When the last step looks right, note the connection count for another 17 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 4: rolling restart

This procedure for payments-ledger follows the same pattern as the other weekly services, with a few differences that matter. First check the connection count on the service dashboard; a value above 50% for more than 8 minutes is the usual first sign. Then record the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the replication lag; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `pg_stat_statements_reset()` and read the output top to bottom.
2. Run `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'` and check the timestamps.
3. Run `vacuumdb --analyze-only ledger` and check the timestamps.

When the last step looks right, record the replication lag for another 17 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 5: version upgrade

This procedure for payments-ledger follows the same pattern as the other weekly services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 70% for more than 9 minutes is the usual first sign. Then note the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the queue depth; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `pg_dump --format=custom ledger` and read the output top to bottom.
2. Follow with `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'` and check the timestamps.
3. Use `patronictl list` and compare it with the last good run.

When the last step looks right, watch the connection count for another 23 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 6: health review

This procedure for payments-ledger follows the same pattern as the other weekly services, with a few differences that matter. First note the saturation on the service dashboard; a value above 60% for more than 11 minutes is the usual first sign. Then record the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the replication lag; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `vacuumdb --analyze-only ledger` and paste it into the ticket.
2. Follow with `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'` and paste it into the ticket.
3. Run `pg_dump --format=custom ledger` and paste it into the ticket.

When the last step looks right, confirm the replication lag for another 27 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

## Incident playbooks

### Incident 1: certificate expiry


Triage for payments-ledger follows the same pattern as the other read-only services, with a few differences that matter. First look at the error rate on the service dashboard; a value above 40% for more than 14 minutes is the usual first sign. Then record the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the connection count; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'` and `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'`; both are read-only or safe to repeat. Escalate to the payments-ledger on-call after 23 minutes without progress.

Recovery for payments-ledger follows the same pattern as the other read-only services, with a few differences that matter. First confirm the GC pauses on the service dashboard; a value above 50% for more than 10 minutes is the usual first sign. Then record the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the saturation; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 2: node lost


Triage for payments-ledger follows the same pattern as the other green services, with a few differences that matter. First look at the GC pauses on the service dashboard; a value above 60% for more than 10 minutes is the usual first sign. Then watch the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the disk usage; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `patronictl list` and `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'`; both are read-only or safe to repeat. Escalate to the payments-ledger on-call after 17 minutes without progress.

Recovery for payments-ledger follows the same pattern as the other regional services, with a few differences that matter. First check the error rate on the service dashboard; a value above 20% for more than 3 minutes is the usual first sign. Then verify the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the disk usage; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 3: certificate expiry


Triage for payments-ledger follows the same pattern as the other weekly services, with a few differences that matter. First look at the queue depth on the service dashboard; a value above 50% for more than 4 minutes is the usual first sign. Then note the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the replication lag; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `pg_stat_statements_reset()` and `pg_stat_statements_reset()`; both are read-only or safe to repeat. Escalate to the payments-ledger on-call after 21 minutes without progress.

Recovery for payments-ledger follows the same pattern as the other green services, with a few differences that matter. First record the queue depth on the service dashboard; a value above 80% for more than 3 minutes is the usual first sign. Then confirm the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the replication lag; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 4: node lost


Triage for payments-ledger follows the same pattern as the other blue services, with a few differences that matter. First confirm the disk usage on the service dashboard; a value above 20% for more than 10 minutes is the usual first sign. Then compare the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the GC pauses; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'` and `patronictl list`; both are read-only or safe to repeat. Escalate to the payments-ledger on-call after 13 minutes without progress.

Recovery for payments-ledger follows the same pattern as the other green services, with a few differences that matter. First compare the GC pauses on the service dashboard; a value above 70% for more than 10 minutes is the usual first sign. Then check the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the error rate; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 5: failed deploy


Triage for payments-ledger follows the same pattern as the other blue services, with a few differences that matter. First note the p99 latency on the service dashboard; a value above 50% for more than 5 minutes is the usual first sign. Then watch the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the queue depth; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `vacuumdb --analyze-only ledger` and `vacuumdb --analyze-only ledger`; both are read-only or safe to repeat. Escalate to the payments-ledger on-call after 14 minutes without progress.

Under no circumstances run `pg_resetwal` on a ledger node, however stuck the primary looks: it throws away write-ahead log the replicas still need and silently corrupts the ledger's last committed transactions. Page the database on-call instead.

Recovery for payments-ledger follows the same pattern as the other batch services, with a few differences that matter. First watch the error rate on the service dashboard; a value above 70% for more than 8 minutes is the usual first sign. Then look at the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the GC pauses; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 6: elevated errors


Triage for payments-ledger follows the same pattern as the other batch services, with a few differences that matter. First look at the p99 latency on the service dashboard; a value above 70% for more than 12 minutes is the usual first sign. Then record the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `pg_dump --format=custom ledger` and `pg_stat_statements_reset()`; both are read-only or safe to repeat. Escalate to the payments-ledger on-call after 14 minutes without progress.

Recovery for payments-ledger follows the same pattern as the other canary services, with a few differences that matter. First note the p99 latency on the service dashboard; a value above 80% for more than 8 minutes is the usual first sign. Then check the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the error rate; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 7: elevated errors


Triage for payments-ledger follows the same pattern as the other primary services, with a few differences that matter. First note the queue depth on the service dashboard; a value above 70% for more than 5 minutes is the usual first sign. Then record the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the GC pauses; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'` and `psql -c 'SELECT now() - pg_last_xact_replay_timestamp()'`; both are read-only or safe to repeat. Escalate to the payments-ledger on-call after 19 minutes without progress.

Recovery for payments-ledger follows the same pattern as the other nightly services, with a few differences that matter. First verify the saturation on the service dashboard; a value above 60% for more than 8 minutes is the usual first sign. Then confirm the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the replication lag; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Maintenance windows

Maintenance for payments-ledger follows the same pattern as the other canary services, with a few differences that matter. First verify the disk usage on the service dashboard; a value above 70% for more than 5 minutes is the usual first sign. Then check the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the connection count; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Patching for payments-ledger follows the same pattern as the other batch services, with a few differences that matter. First compare the replication lag on the service dashboard; a value above 70% for more than 9 minutes is the usual first sign. Then look at the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the disk usage; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Contacts

- Service owner: Elif Kaya
- Secondary: Gus Moreau
- Escalation manager: Farah Haddad

The handover for payments-ledger follows the same pattern as the other batch services, with a few differences that matter. First watch the error rate on the service dashboard; a value above 70% for more than 15 minutes is the usual first sign. Then verify the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the disk usage; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.
