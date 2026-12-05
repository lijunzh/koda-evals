# Event stream (Kafka) runbook

## Overview

event-stream is order, payment and shipping events between services. It runs on Kafka 3.7 with KRaft, six brokers, replication factor three. Day-to-day operation for event-stream follows the same pattern as the other green services, with a few differences that matter. First look at the connection count on the service dashboard; a value above 80% for more than 3 minutes is the usual first sign. Then record the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the saturation; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Architecture

The architecture for event-stream follows the same pattern as the other batch services, with a few differences that matter. First confirm the replication lag on the service dashboard; a value above 20% for more than 13 minutes is the usual first sign. Then note the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the queue depth; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Capacity planning for event-stream follows the same pattern as the other read-only services, with a few differences that matter. First watch the queue depth on the service dashboard; a value above 20% for more than 5 minutes is the usual first sign. Then confirm the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the disk usage; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Alerts and dashboards

The gc pauses alert for event-stream follows the same pattern as the other weekly services, with a few differences that matter. First compare the queue depth on the service dashboard; a value above 80% for more than 9 minutes is the usual first sign. Then record the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the connection count; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The saturation alert for event-stream follows the same pattern as the other regional services, with a few differences that matter. First record the queue depth on the service dashboard; a value above 40% for more than 12 minutes is the usual first sign. Then verify the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the saturation; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The p99 latency alert for event-stream follows the same pattern as the other green services, with a few differences that matter. First record the disk usage on the service dashboard; a value above 70% for more than 5 minutes is the usual first sign. Then watch the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the p99 latency; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The disk usage alert for event-stream follows the same pattern as the other regional services, with a few differences that matter. First check the GC pauses on the service dashboard; a value above 60% for more than 11 minutes is the usual first sign. Then watch the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the p99 latency; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Routine procedures

### Procedure 1: version upgrade

This procedure for event-stream follows the same pattern as the other read-only services, with a few differences that matter. First note the connection count on the service dashboard; a value above 80% for more than 15 minutes is the usual first sign. Then confirm the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the GC pauses; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `kafka-topics --bootstrap-server localhost:9092 --describe` and check the timestamps.
2. Start with `kafka-consumer-groups --bootstrap-server localhost:9092 --describe --all-groups` and check the timestamps.
3. Use `kafka-configs --describe --entity-type brokers` and read the output top to bottom.

When the last step looks right, look at the p99 latency for another 16 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 2: health review

This procedure for event-stream follows the same pattern as the other green services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 20% for more than 4 minutes is the usual first sign. Then note the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the saturation; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `kafka-log-dirs --describe` and check the timestamps.
2. Follow with `kafka-reassign-partitions --verify` and compare it with the last good run.
3. Start with `kafka-configs --describe --entity-type brokers` and read the output top to bottom.

When the last step looks right, note the saturation for another 22 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 3: version upgrade

This procedure for event-stream follows the same pattern as the other nightly services, with a few differences that matter. First note the error rate on the service dashboard; a value above 80% for more than 7 minutes is the usual first sign. Then verify the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `kafka-configs --describe --entity-type brokers` and check the timestamps.
2. Start with `kafka-consumer-groups --bootstrap-server localhost:9092 --describe --all-groups` and paste it into the ticket.
3. Start with `kafka-topics --bootstrap-server localhost:9092 --describe` and read the output top to bottom.

When the last step looks right, confirm the saturation for another 25 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 4: capacity check

This procedure for event-stream follows the same pattern as the other regional services, with a few differences that matter. First note the connection count on the service dashboard; a value above 60% for more than 4 minutes is the usual first sign. Then watch the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the saturation; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Start with `kafka-consumer-groups --bootstrap-server localhost:9092 --describe --all-groups` and paste it into the ticket.
2. Use `kafka-log-dirs --describe` and paste it into the ticket.
3. Run `kafka-configs --describe --entity-type brokers` and read the output top to bottom.

When the last step looks right, record the queue depth for another 17 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 5: certificate rotation

This procedure for event-stream follows the same pattern as the other read-only services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 50% for more than 14 minutes is the usual first sign. Then confirm the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the connection count; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `kafka-consumer-groups --bootstrap-server localhost:9092 --describe --all-groups` and read the output top to bottom.
2. Use `kafka-reassign-partitions --verify` and read the output top to bottom.
3. Run `kafka-log-dirs --describe` and check the timestamps.

When the last step looks right, watch the GC pauses for another 23 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 6: version upgrade

This procedure for event-stream follows the same pattern as the other nightly services, with a few differences that matter. First record the p99 latency on the service dashboard; a value above 40% for more than 4 minutes is the usual first sign. Then note the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the saturation; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `kafka-reassign-partitions --verify` and read the output top to bottom.
2. Use `kafka-topics --bootstrap-server localhost:9092 --describe` and read the output top to bottom.
3. Follow with `kafka-consumer-groups --bootstrap-server localhost:9092 --describe --all-groups` and check the timestamps.

When the last step looks right, note the saturation for another 10 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

## Incident playbooks

### Incident 1: certificate expiry


Triage for event-stream follows the same pattern as the other canary services, with a few differences that matter. First note the GC pauses on the service dashboard; a value above 60% for more than 15 minutes is the usual first sign. Then watch the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the queue depth; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kafka-reassign-partitions --verify` and `kafka-configs --describe --entity-type brokers`; both are read-only or safe to repeat. Escalate to the event-stream on-call after 19 minutes without progress.

Recovery for event-stream follows the same pattern as the other canary services, with a few differences that matter. First confirm the connection count on the service dashboard; a value above 30% for more than 12 minutes is the usual first sign. Then compare the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the queue depth; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 2: failed deploy


Triage for event-stream follows the same pattern as the other green services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 80% for more than 4 minutes is the usual first sign. Then watch the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kafka-log-dirs --describe` and `kafka-configs --describe --entity-type brokers`; both are read-only or safe to repeat. Escalate to the event-stream on-call after 22 minutes without progress.

Recovery for event-stream follows the same pattern as the other batch services, with a few differences that matter. First check the connection count on the service dashboard; a value above 30% for more than 11 minutes is the usual first sign. Then record the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the replication lag; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 3: elevated errors


Triage for event-stream follows the same pattern as the other primary services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 60% for more than 5 minutes is the usual first sign. Then look at the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the disk usage; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kafka-reassign-partitions --verify` and `kafka-configs --describe --entity-type brokers`; both are read-only or safe to repeat. Escalate to the event-stream on-call after 22 minutes without progress.

Recovery for event-stream follows the same pattern as the other batch services, with a few differences that matter. First compare the replication lag on the service dashboard; a value above 30% for more than 4 minutes is the usual first sign. Then look at the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the GC pauses; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 4: stuck jobs


Triage for event-stream follows the same pattern as the other primary services, with a few differences that matter. First watch the connection count on the service dashboard; a value above 80% for more than 14 minutes is the usual first sign. Then verify the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the saturation; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kafka-configs --describe --entity-type brokers` and `kafka-consumer-groups --bootstrap-server localhost:9092 --describe --all-groups`; both are read-only or safe to repeat. Escalate to the event-stream on-call after 25 minutes without progress.

Recovery for event-stream follows the same pattern as the other weekly services, with a few differences that matter. First record the connection count on the service dashboard; a value above 70% for more than 9 minutes is the usual first sign. Then compare the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the queue depth; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 5: node lost


Triage for event-stream follows the same pattern as the other weekly services, with a few differences that matter. First check the error rate on the service dashboard; a value above 20% for more than 12 minutes is the usual first sign. Then verify the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the queue depth; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kafka-reassign-partitions --verify` and `kafka-topics --bootstrap-server localhost:9092 --describe`; both are read-only or safe to repeat. Escalate to the event-stream on-call after 19 minutes without progress.

Skipping past a poison message is done by moving the consumer group's offset, as above. `kafka-delete-records` has cost us data twice: downstream consumers lose events they have not read yet, and the warehouse silently stops matching the order system. Nobody on the team runs it.

Recovery for event-stream follows the same pattern as the other weekly services, with a few differences that matter. First note the GC pauses on the service dashboard; a value above 50% for more than 15 minutes is the usual first sign. Then confirm the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the saturation; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 6: elevated errors


Triage for event-stream follows the same pattern as the other regional services, with a few differences that matter. First compare the p99 latency on the service dashboard; a value above 50% for more than 9 minutes is the usual first sign. Then look at the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kafka-reassign-partitions --verify` and `kafka-topics --bootstrap-server localhost:9092 --describe`; both are read-only or safe to repeat. Escalate to the event-stream on-call after 23 minutes without progress.

Recovery for event-stream follows the same pattern as the other batch services, with a few differences that matter. First check the error rate on the service dashboard; a value above 50% for more than 6 minutes is the usual first sign. Then watch the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the queue depth; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 7: elevated errors


Triage for event-stream follows the same pattern as the other read-only services, with a few differences that matter. First look at the GC pauses on the service dashboard; a value above 90% for more than 9 minutes is the usual first sign. Then verify the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kafka-topics --bootstrap-server localhost:9092 --describe` and `kafka-topics --bootstrap-server localhost:9092 --describe`; both are read-only or safe to repeat. Escalate to the event-stream on-call after 10 minutes without progress.

Recovery for event-stream follows the same pattern as the other read-only services, with a few differences that matter. First record the p99 latency on the service dashboard; a value above 40% for more than 3 minutes is the usual first sign. Then check the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the saturation; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Maintenance windows

Maintenance for event-stream follows the same pattern as the other green services, with a few differences that matter. First confirm the disk usage on the service dashboard; a value above 70% for more than 8 minutes is the usual first sign. Then watch the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the connection count; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Patching for event-stream follows the same pattern as the other read-only services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 80% for more than 12 minutes is the usual first sign. Then compare the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the connection count; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Contacts

- Service owner: Ada Okafor
- Secondary: Chen Wei
- Escalation manager: Farah Haddad

The handover for event-stream follows the same pattern as the other weekly services, with a few differences that matter. First compare the p99 latency on the service dashboard; a value above 80% for more than 13 minutes is the usual first sign. Then note the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the disk usage; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.
