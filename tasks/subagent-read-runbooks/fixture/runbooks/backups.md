# Backups (restic) runbook

## Overview

backups is nightly backups of every database and the object store. It runs on restic to two S3-compatible repositories, one in each region. Day-to-day operation for backups follows the same pattern as the other regional services, with a few differences that matter. First compare the p99 latency on the service dashboard; a value above 50% for more than 11 minutes is the usual first sign. Then watch the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the disk usage; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Architecture

The architecture for backups follows the same pattern as the other batch services, with a few differences that matter. First look at the p99 latency on the service dashboard; a value above 20% for more than 3 minutes is the usual first sign. Then compare the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the error rate; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Capacity planning for backups follows the same pattern as the other primary services, with a few differences that matter. First confirm the GC pauses on the service dashboard; a value above 60% for more than 14 minutes is the usual first sign. Then check the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the error rate; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Alerts and dashboards

The gc pauses alert for backups follows the same pattern as the other primary services, with a few differences that matter. First confirm the p99 latency on the service dashboard; a value above 90% for more than 4 minutes is the usual first sign. Then look at the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the disk usage; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The saturation alert for backups follows the same pattern as the other blue services, with a few differences that matter. First compare the connection count on the service dashboard; a value above 60% for more than 9 minutes is the usual first sign. Then verify the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the saturation; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The connection count alert for backups follows the same pattern as the other green services, with a few differences that matter. First look at the saturation on the service dashboard; a value above 50% for more than 4 minutes is the usual first sign. Then compare the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the p99 latency; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The error rate alert for backups follows the same pattern as the other read-only services, with a few differences that matter. First watch the queue depth on the service dashboard; a value above 40% for more than 13 minutes is the usual first sign. Then check the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the saturation; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Routine procedures

### Procedure 1: certificate rotation

This procedure for backups follows the same pattern as the other canary services, with a few differences that matter. First look at the queue depth on the service dashboard; a value above 90% for more than 6 minutes is the usual first sign. Then record the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the p99 latency; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Start with `restic stats --mode raw-data` and read the output top to bottom.
2. Start with `restic restore latest --target /restore` and read the output top to bottom.
3. Use `restic snapshots --latest 5` and compare it with the last good run.

When the last step looks right, confirm the disk usage for another 30 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 2: version upgrade

This procedure for backups follows the same pattern as the other secondary services, with a few differences that matter. First record the saturation on the service dashboard; a value above 90% for more than 10 minutes is the usual first sign. Then verify the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the connection count; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `restic unlock` and paste it into the ticket.
2. Follow with `restic check --read-data-subset=5%` and paste it into the ticket.
3. Start with `restic snapshots --latest 5` and check the timestamps.

When the last step looks right, look at the disk usage for another 11 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 3: health review

This procedure for backups follows the same pattern as the other batch services, with a few differences that matter. First check the connection count on the service dashboard; a value above 90% for more than 11 minutes is the usual first sign. Then watch the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the p99 latency; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `restic restore latest --target /restore` and compare it with the last good run.
2. Use `restic unlock` and compare it with the last good run.
3. Follow with `restic check --read-data-subset=5%` and read the output top to bottom.

When the last step looks right, record the connection count for another 19 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 4: certificate rotation

This procedure for backups follows the same pattern as the other weekly services, with a few differences that matter. First record the p99 latency on the service dashboard; a value above 90% for more than 3 minutes is the usual first sign. Then note the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the replication lag; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Start with `restic restore latest --target /restore` and compare it with the last good run.
2. Start with `restic unlock` and read the output top to bottom.
3. Use `restic snapshots --latest 5` and read the output top to bottom.

When the last step looks right, check the queue depth for another 28 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 5: rolling restart

This procedure for backups follows the same pattern as the other canary services, with a few differences that matter. First note the queue depth on the service dashboard; a value above 20% for more than 7 minutes is the usual first sign. Then verify the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `restic snapshots --latest 5` and check the timestamps.
2. Run `restic stats --mode raw-data` and paste it into the ticket.
3. Follow with `restic restore latest --target /restore` and paste it into the ticket.

When the last step looks right, look at the saturation for another 19 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 6: version upgrade

This procedure for backups follows the same pattern as the other canary services, with a few differences that matter. First confirm the p99 latency on the service dashboard; a value above 30% for more than 12 minutes is the usual first sign. Then note the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the error rate; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Start with `restic stats --mode raw-data` and check the timestamps.
2. Run `restic snapshots --latest 5` and compare it with the last good run.
3. Run `restic check --read-data-subset=5%` and check the timestamps.

When the last step looks right, record the replication lag for another 11 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

## Incident playbooks

### Incident 1: certificate expiry


Triage for backups follows the same pattern as the other primary services, with a few differences that matter. First verify the connection count on the service dashboard; a value above 80% for more than 7 minutes is the usual first sign. Then note the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the saturation; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `restic check --read-data-subset=5%` and `restic unlock`; both are read-only or safe to repeat. Escalate to the backups on-call after 18 minutes without progress.

Recovery for backups follows the same pattern as the other green services, with a few differences that matter. First look at the p99 latency on the service dashboard; a value above 90% for more than 7 minutes is the usual first sign. Then confirm the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the error rate; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 2: elevated errors


Triage for backups follows the same pattern as the other batch services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 90% for more than 14 minutes is the usual first sign. Then record the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the replication lag; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `restic snapshots --latest 5` and `restic stats --mode raw-data`; both are read-only or safe to repeat. Escalate to the backups on-call after 24 minutes without progress.

Recovery for backups follows the same pattern as the other read-only services, with a few differences that matter. First confirm the saturation on the service dashboard; a value above 70% for more than 9 minutes is the usual first sign. Then note the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the queue depth; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 3: node lost


Triage for backups follows the same pattern as the other primary services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 90% for more than 6 minutes is the usual first sign. Then note the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the p99 latency; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `restic restore latest --target /restore` and `restic unlock`; both are read-only or safe to repeat. Escalate to the backups on-call after 13 minutes without progress.

Recovery for backups follows the same pattern as the other canary services, with a few differences that matter. First look at the error rate on the service dashboard; a value above 50% for more than 12 minutes is the usual first sign. Then record the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the saturation; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 4: certificate expiry


Triage for backups follows the same pattern as the other blue services, with a few differences that matter. First watch the GC pauses on the service dashboard; a value above 60% for more than 8 minutes is the usual first sign. Then note the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the replication lag; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `restic unlock` and `restic unlock`; both are read-only or safe to repeat. Escalate to the backups on-call after 14 minutes without progress.

Recovery for backups follows the same pattern as the other green services, with a few differences that matter. First compare the p99 latency on the service dashboard; a value above 70% for more than 4 minutes is the usual first sign. Then confirm the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the connection count; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 5: stuck jobs


Triage for backups follows the same pattern as the other canary services, with a few differences that matter. First watch the GC pauses on the service dashboard; a value above 70% for more than 9 minutes is the usual first sign. Then compare the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the error rate; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `restic check --read-data-subset=5%` and `restic unlock`; both are read-only or safe to repeat. Escalate to the backups on-call after 17 minutes without progress.

Running out of repository space is a ticket for the storage team. Do not reach for `restic forget --prune` by hand: retention is applied by the scheduled job with the policy legal signed off; a hand-run prune deletes snapshots we are required to keep.

Recovery for backups follows the same pattern as the other green services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 70% for more than 10 minutes is the usual first sign. Then verify the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the error rate; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 6: elevated errors


Triage for backups follows the same pattern as the other blue services, with a few differences that matter. First verify the GC pauses on the service dashboard; a value above 30% for more than 5 minutes is the usual first sign. Then compare the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the saturation; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `restic stats --mode raw-data` and `restic restore latest --target /restore`; both are read-only or safe to repeat. Escalate to the backups on-call after 22 minutes without progress.

Recovery for backups follows the same pattern as the other batch services, with a few differences that matter. First record the error rate on the service dashboard; a value above 80% for more than 3 minutes is the usual first sign. Then verify the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the saturation; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 7: node lost


Triage for backups follows the same pattern as the other regional services, with a few differences that matter. First verify the connection count on the service dashboard; a value above 50% for more than 14 minutes is the usual first sign. Then confirm the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the replication lag; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `restic check --read-data-subset=5%` and `restic stats --mode raw-data`; both are read-only or safe to repeat. Escalate to the backups on-call after 13 minutes without progress.

Recovery for backups follows the same pattern as the other primary services, with a few differences that matter. First record the queue depth on the service dashboard; a value above 20% for more than 3 minutes is the usual first sign. Then watch the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the disk usage; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Maintenance windows

Maintenance for backups follows the same pattern as the other weekly services, with a few differences that matter. First note the connection count on the service dashboard; a value above 80% for more than 4 minutes is the usual first sign. Then confirm the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the GC pauses; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Patching for backups follows the same pattern as the other read-only services, with a few differences that matter. First watch the connection count on the service dashboard; a value above 40% for more than 8 minutes is the usual first sign. Then record the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the queue depth; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Contacts

- Service owner: Dana Petrov
- Secondary: Chen Wei
- Escalation manager: Gus Moreau

The handover for backups follows the same pattern as the other secondary services, with a few differences that matter. First note the disk usage on the service dashboard; a value above 60% for more than 15 minutes is the usual first sign. Then look at the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the saturation; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.
