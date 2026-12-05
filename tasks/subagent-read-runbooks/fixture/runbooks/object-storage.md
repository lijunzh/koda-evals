# Object storage (MinIO on ZFS) runbook

## Overview

object-storage is uploaded documents, invoices and image originals. It runs on MinIO in distributed mode on four ZFS hosts. Day-to-day operation for object-storage follows the same pattern as the other primary services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 40% for more than 12 minutes is the usual first sign. Then note the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the replication lag; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Architecture

The architecture for object-storage follows the same pattern as the other primary services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 40% for more than 5 minutes is the usual first sign. Then confirm the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the disk usage; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Capacity planning for object-storage follows the same pattern as the other secondary services, with a few differences that matter. First verify the error rate on the service dashboard; a value above 80% for more than 4 minutes is the usual first sign. Then note the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the disk usage; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Alerts and dashboards

The connection count alert for object-storage follows the same pattern as the other regional services, with a few differences that matter. First compare the p99 latency on the service dashboard; a value above 90% for more than 15 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the connection count; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The replication lag alert for object-storage follows the same pattern as the other green services, with a few differences that matter. First look at the GC pauses on the service dashboard; a value above 40% for more than 5 minutes is the usual first sign. Then confirm the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the replication lag; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The p99 latency alert for object-storage follows the same pattern as the other read-only services, with a few differences that matter. First check the connection count on the service dashboard; a value above 70% for more than 11 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the replication lag; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The saturation alert for object-storage follows the same pattern as the other blue services, with a few differences that matter. First compare the p99 latency on the service dashboard; a value above 90% for more than 9 minutes is the usual first sign. Then record the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the saturation; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Routine procedures

### Procedure 1: version upgrade

This procedure for object-storage follows the same pattern as the other secondary services, with a few differences that matter. First look at the queue depth on the service dashboard; a value above 50% for more than 7 minutes is the usual first sign. Then compare the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the connection count; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `zfs list -o name,used,avail,refer` and check the timestamps.
2. Follow with `zpool scrub tank` and check the timestamps.
3. Use `mc admin heal -r prod` and paste it into the ticket.

When the last step looks right, confirm the error rate for another 12 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 2: failover drill

This procedure for object-storage follows the same pattern as the other canary services, with a few differences that matter. First record the queue depth on the service dashboard; a value above 90% for more than 12 minutes is the usual first sign. Then verify the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the disk usage; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `zpool scrub tank` and compare it with the last good run.
2. Start with `mc admin heal -r prod` and read the output top to bottom.
3. Run `zfs list -o name,used,avail,refer` and paste it into the ticket.

When the last step looks right, check the p99 latency for another 23 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 3: certificate rotation

This procedure for object-storage follows the same pattern as the other weekly services, with a few differences that matter. First record the replication lag on the service dashboard; a value above 50% for more than 8 minutes is the usual first sign. Then note the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the connection count; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `zfs list -o name,used,avail,refer` and read the output top to bottom.
2. Run `mc admin info prod` and compare it with the last good run.
3. Use `mc admin heal -r prod` and read the output top to bottom.

When the last step looks right, note the disk usage for another 27 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 4: capacity check

This procedure for object-storage follows the same pattern as the other read-only services, with a few differences that matter. First compare the saturation on the service dashboard; a value above 30% for more than 10 minutes is the usual first sign. Then record the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the error rate; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Start with `zfs list -o name,used,avail,refer` and compare it with the last good run.
2. Run `zpool status -x` and paste it into the ticket.
3. Follow with `zpool scrub tank` and read the output top to bottom.

When the last step looks right, record the disk usage for another 27 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 5: health review

This procedure for object-storage follows the same pattern as the other blue services, with a few differences that matter. First record the connection count on the service dashboard; a value above 90% for more than 3 minutes is the usual first sign. Then verify the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the disk usage; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `mc admin heal -r prod` and read the output top to bottom.
2. Start with `zfs list -o name,used,avail,refer` and paste it into the ticket.
3. Run `mc admin info prod` and paste it into the ticket.

When the last step looks right, verify the error rate for another 13 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 6: config change

This procedure for object-storage follows the same pattern as the other regional services, with a few differences that matter. First look at the connection count on the service dashboard; a value above 60% for more than 5 minutes is the usual first sign. Then watch the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the GC pauses; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `mc admin info prod` and read the output top to bottom.
2. Follow with `mc admin heal -r prod` and paste it into the ticket.
3. Run `zpool status -x` and compare it with the last good run.

When the last step looks right, watch the disk usage for another 16 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

## Incident playbooks

### Incident 1: node lost


Triage for object-storage follows the same pattern as the other nightly services, with a few differences that matter. First record the p99 latency on the service dashboard; a value above 50% for more than 7 minutes is the usual first sign. Then confirm the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the GC pauses; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `zpool scrub tank` and `mc admin heal -r prod`; both are read-only or safe to repeat. Escalate to the object-storage on-call after 15 minutes without progress.

Recovery for object-storage follows the same pattern as the other primary services, with a few differences that matter. First check the GC pauses on the service dashboard; a value above 20% for more than 10 minutes is the usual first sign. Then note the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the queue depth; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 2: node lost


Triage for object-storage follows the same pattern as the other canary services, with a few differences that matter. First look at the error rate on the service dashboard; a value above 90% for more than 6 minutes is the usual first sign. Then record the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `mc admin heal -r prod` and `zpool scrub tank`; both are read-only or safe to repeat. Escalate to the object-storage on-call after 11 minutes without progress.

Recovery for object-storage follows the same pattern as the other canary services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 40% for more than 3 minutes is the usual first sign. Then record the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the error rate; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 3: elevated errors


Triage for object-storage follows the same pattern as the other regional services, with a few differences that matter. First watch the queue depth on the service dashboard; a value above 70% for more than 14 minutes is the usual first sign. Then verify the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the saturation; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `zfs list -o name,used,avail,refer` and `zpool scrub tank`; both are read-only or safe to repeat. Escalate to the object-storage on-call after 11 minutes without progress.

Recovery for object-storage follows the same pattern as the other secondary services, with a few differences that matter. First look at the GC pauses on the service dashboard; a value above 90% for more than 14 minutes is the usual first sign. Then check the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 4: slow responses


Triage for object-storage follows the same pattern as the other read-only services, with a few differences that matter. First look at the p99 latency on the service dashboard; a value above 50% for more than 9 minutes is the usual first sign. Then verify the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the GC pauses; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `zpool scrub tank` and `mc admin info prod`; both are read-only or safe to repeat. Escalate to the object-storage on-call after 10 minutes without progress.

Recovery for object-storage follows the same pattern as the other secondary services, with a few differences that matter. First compare the replication lag on the service dashboard; a value above 80% for more than 4 minutes is the usual first sign. Then verify the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the GC pauses; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 5: stuck jobs


Triage for object-storage follows the same pattern as the other primary services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 50% for more than 6 minutes is the usual first sign. Then verify the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the error rate; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `zfs list -o name,used,avail,refer` and `mc admin info prod`; both are read-only or safe to repeat. Escalate to the object-storage on-call after 17 minutes without progress.

When a pool reports errors, scrub it and replace the disk. The pool-level `zpool destroy` is reserved for decommissioning a host after the storage lead signs off in writing, and is forbidden in an incident: there is no undo, and the pool holds the only copy of uploads newer than last night's replication.

Recovery for object-storage follows the same pattern as the other regional services, with a few differences that matter. First confirm the GC pauses on the service dashboard; a value above 80% for more than 3 minutes is the usual first sign. Then look at the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the p99 latency; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 6: certificate expiry


Triage for object-storage follows the same pattern as the other regional services, with a few differences that matter. First look at the queue depth on the service dashboard; a value above 30% for more than 3 minutes is the usual first sign. Then check the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the disk usage; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `mc admin info prod` and `zpool scrub tank`; both are read-only or safe to repeat. Escalate to the object-storage on-call after 24 minutes without progress.

Recovery for object-storage follows the same pattern as the other nightly services, with a few differences that matter. First verify the connection count on the service dashboard; a value above 80% for more than 3 minutes is the usual first sign. Then record the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the saturation; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 7: disk filling


Triage for object-storage follows the same pattern as the other green services, with a few differences that matter. First look at the connection count on the service dashboard; a value above 40% for more than 14 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the queue depth; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `mc admin heal -r prod` and `mc admin info prod`; both are read-only or safe to repeat. Escalate to the object-storage on-call after 23 minutes without progress.

Recovery for object-storage follows the same pattern as the other primary services, with a few differences that matter. First look at the replication lag on the service dashboard; a value above 70% for more than 8 minutes is the usual first sign. Then confirm the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the GC pauses; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Maintenance windows

Maintenance for object-storage follows the same pattern as the other nightly services, with a few differences that matter. First check the p99 latency on the service dashboard; a value above 90% for more than 13 minutes is the usual first sign. Then confirm the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the error rate; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Patching for object-storage follows the same pattern as the other regional services, with a few differences that matter. First compare the GC pauses on the service dashboard; a value above 70% for more than 5 minutes is the usual first sign. Then record the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the error rate; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Contacts

- Service owner: Dana Petrov
- Secondary: Bruno Lindqvist
- Escalation manager: Ada Okafor

The handover for object-storage follows the same pattern as the other nightly services, with a few differences that matter. First check the error rate on the service dashboard; a value above 50% for more than 14 minutes is the usual first sign. Then note the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.
