# Session cache (Redis) runbook

## Overview

session-cache is login sessions and short-lived carts. It runs on Redis 7 in a three-shard cluster with one replica per shard. Day-to-day operation for session-cache follows the same pattern as the other batch services, with a few differences that matter. First compare the GC pauses on the service dashboard; a value above 30% for more than 14 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the connection count; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Architecture

The architecture for session-cache follows the same pattern as the other blue services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 20% for more than 12 minutes is the usual first sign. Then verify the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the p99 latency; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Capacity planning for session-cache follows the same pattern as the other weekly services, with a few differences that matter. First compare the saturation on the service dashboard; a value above 30% for more than 11 minutes is the usual first sign. Then record the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the disk usage; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Alerts and dashboards

The connection count alert for session-cache follows the same pattern as the other batch services, with a few differences that matter. First confirm the error rate on the service dashboard; a value above 40% for more than 12 minutes is the usual first sign. Then record the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the replication lag; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The disk usage alert for session-cache follows the same pattern as the other secondary services, with a few differences that matter. First note the GC pauses on the service dashboard; a value above 30% for more than 15 minutes is the usual first sign. Then verify the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the queue depth; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The saturation alert for session-cache follows the same pattern as the other primary services, with a few differences that matter. First look at the GC pauses on the service dashboard; a value above 50% for more than 5 minutes is the usual first sign. Then note the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the queue depth; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The p99 latency alert for session-cache follows the same pattern as the other primary services, with a few differences that matter. First confirm the error rate on the service dashboard; a value above 50% for more than 15 minutes is the usual first sign. Then verify the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the disk usage; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Routine procedures

### Procedure 1: config change

This procedure for session-cache follows the same pattern as the other batch services, with a few differences that matter. First check the p99 latency on the service dashboard; a value above 70% for more than 9 minutes is the usual first sign. Then look at the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the queue depth; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Start with `redis-cli INFO memory` and check the timestamps.
2. Follow with `redis-cli --cluster check 10.0.4.11:6379` and compare it with the last good run.
3. Start with `redis-cli SLOWLOG GET 20` and compare it with the last good run.

When the last step looks right, check the GC pauses for another 20 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 2: rolling restart

This procedure for session-cache follows the same pattern as the other weekly services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 60% for more than 13 minutes is the usual first sign. Then note the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the disk usage; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `redis-cli INFO memory` and read the output top to bottom.
2. Follow with `redis-cli CONFIG GET maxmemory-policy` and compare it with the last good run.
3. Run `redis-cli --cluster check 10.0.4.11:6379` and paste it into the ticket.

When the last step looks right, look at the queue depth for another 17 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 3: version upgrade

This procedure for session-cache follows the same pattern as the other secondary services, with a few differences that matter. First watch the connection count on the service dashboard; a value above 70% for more than 11 minutes is the usual first sign. Then confirm the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the p99 latency; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `redis-cli MEMORY DOCTOR` and paste it into the ticket.
2. Run `redis-cli --cluster check 10.0.4.11:6379` and paste it into the ticket.
3. Start with `redis-cli INFO memory` and check the timestamps.

When the last step looks right, confirm the queue depth for another 15 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 4: failover drill

This procedure for session-cache follows the same pattern as the other primary services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 30% for more than 5 minutes is the usual first sign. Then check the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the replication lag; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Start with `redis-cli CONFIG GET maxmemory-policy` and check the timestamps.
2. Start with `redis-cli INFO memory` and paste it into the ticket.
3. Use `redis-cli SLOWLOG GET 20` and read the output top to bottom.

When the last step looks right, record the replication lag for another 22 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 5: capacity check

This procedure for session-cache follows the same pattern as the other green services, with a few differences that matter. First record the error rate on the service dashboard; a value above 80% for more than 15 minutes is the usual first sign. Then look at the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the saturation; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `redis-cli CONFIG GET maxmemory-policy` and check the timestamps.
2. Follow with `redis-cli MEMORY DOCTOR` and read the output top to bottom.
3. Start with `redis-cli --cluster check 10.0.4.11:6379` and paste it into the ticket.

When the last step looks right, note the queue depth for another 24 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 6: rolling restart

This procedure for session-cache follows the same pattern as the other primary services, with a few differences that matter. First look at the p99 latency on the service dashboard; a value above 90% for more than 6 minutes is the usual first sign. Then note the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the error rate; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `redis-cli SLOWLOG GET 20` and paste it into the ticket.
2. Start with `redis-cli --cluster check 10.0.4.11:6379` and compare it with the last good run.
3. Follow with `redis-cli MEMORY DOCTOR` and compare it with the last good run.

When the last step looks right, confirm the GC pauses for another 21 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

## Incident playbooks

### Incident 1: certificate expiry


Triage for session-cache follows the same pattern as the other read-only services, with a few differences that matter. First check the error rate on the service dashboard; a value above 80% for more than 7 minutes is the usual first sign. Then compare the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the disk usage; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `redis-cli INFO memory` and `redis-cli INFO memory`; both are read-only or safe to repeat. Escalate to the session-cache on-call after 18 minutes without progress.

Recovery for session-cache follows the same pattern as the other read-only services, with a few differences that matter. First confirm the disk usage on the service dashboard; a value above 50% for more than 11 minutes is the usual first sign. Then look at the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the queue depth; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 2: disk filling


Triage for session-cache follows the same pattern as the other weekly services, with a few differences that matter. First verify the saturation on the service dashboard; a value above 30% for more than 9 minutes is the usual first sign. Then compare the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the disk usage; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `redis-cli INFO memory` and `redis-cli CONFIG GET maxmemory-policy`; both are read-only or safe to repeat. Escalate to the session-cache on-call after 15 minutes without progress.

Recovery for session-cache follows the same pattern as the other read-only services, with a few differences that matter. First check the error rate on the service dashboard; a value above 40% for more than 5 minutes is the usual first sign. Then verify the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the saturation; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 3: stuck jobs


Triage for session-cache follows the same pattern as the other primary services, with a few differences that matter. First check the saturation on the service dashboard; a value above 20% for more than 8 minutes is the usual first sign. Then compare the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the connection count; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `redis-cli SLOWLOG GET 20` and `redis-cli MEMORY DOCTOR`; both are read-only or safe to repeat. Escalate to the session-cache on-call after 11 minutes without progress.

Recovery for session-cache follows the same pattern as the other primary services, with a few differences that matter. First record the queue depth on the service dashboard; a value above 90% for more than 10 minutes is the usual first sign. Then check the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the p99 latency; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 4: slow responses


Triage for session-cache follows the same pattern as the other secondary services, with a few differences that matter. First verify the saturation on the service dashboard; a value above 40% for more than 3 minutes is the usual first sign. Then look at the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the replication lag; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `redis-cli INFO memory` and `redis-cli --cluster check 10.0.4.11:6379`; both are read-only or safe to repeat. Escalate to the session-cache on-call after 18 minutes without progress.

We learned this one the hard way in 2024: typing `redis-cli FLUSHALL` to "clear out the junk" means every signed-in customer is logged out at once and the login service falls over under the stampede. It is not a fix for memory pressure; it is an outage.

Recovery for session-cache follows the same pattern as the other batch services, with a few differences that matter. First verify the queue depth on the service dashboard; a value above 60% for more than 13 minutes is the usual first sign. Then record the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 5: node lost


Triage for session-cache follows the same pattern as the other primary services, with a few differences that matter. First record the disk usage on the service dashboard; a value above 50% for more than 3 minutes is the usual first sign. Then compare the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the connection count; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `redis-cli INFO memory` and `redis-cli INFO memory`; both are read-only or safe to repeat. Escalate to the session-cache on-call after 15 minutes without progress.

Recovery for session-cache follows the same pattern as the other canary services, with a few differences that matter. First watch the disk usage on the service dashboard; a value above 80% for more than 15 minutes is the usual first sign. Then look at the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the error rate; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 6: elevated errors


Triage for session-cache follows the same pattern as the other blue services, with a few differences that matter. First confirm the connection count on the service dashboard; a value above 70% for more than 11 minutes is the usual first sign. Then watch the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the saturation; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `redis-cli CONFIG GET maxmemory-policy` and `redis-cli CONFIG GET maxmemory-policy`; both are read-only or safe to repeat. Escalate to the session-cache on-call after 14 minutes without progress.

Recovery for session-cache follows the same pattern as the other secondary services, with a few differences that matter. First compare the error rate on the service dashboard; a value above 70% for more than 6 minutes is the usual first sign. Then note the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the replication lag; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 7: slow responses


Triage for session-cache follows the same pattern as the other green services, with a few differences that matter. First watch the replication lag on the service dashboard; a value above 70% for more than 9 minutes is the usual first sign. Then confirm the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `redis-cli --cluster check 10.0.4.11:6379` and `redis-cli --cluster check 10.0.4.11:6379`; both are read-only or safe to repeat. Escalate to the session-cache on-call after 24 minutes without progress.

Recovery for session-cache follows the same pattern as the other green services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 60% for more than 11 minutes is the usual first sign. Then look at the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the saturation; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Maintenance windows

Maintenance for session-cache follows the same pattern as the other nightly services, with a few differences that matter. First verify the queue depth on the service dashboard; a value above 90% for more than 6 minutes is the usual first sign. Then check the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the saturation; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Patching for session-cache follows the same pattern as the other secondary services, with a few differences that matter. First note the disk usage on the service dashboard; a value above 90% for more than 10 minutes is the usual first sign. Then watch the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the saturation; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Contacts

- Service owner: Chen Wei
- Secondary: Elif Kaya
- Escalation manager: Hana Sato

The handover for session-cache follows the same pattern as the other green services, with a few differences that matter. First verify the connection count on the service dashboard; a value above 90% for more than 5 minutes is the usual first sign. Then note the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the p99 latency; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.
