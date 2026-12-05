# Search cluster (Elasticsearch) runbook

## Overview

search-cluster is product and help-centre search. It runs on Elasticsearch 8 on nine data nodes and three dedicated masters. Day-to-day operation for search-cluster follows the same pattern as the other blue services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 70% for more than 12 minutes is the usual first sign. Then look at the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the error rate; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Architecture

The architecture for search-cluster follows the same pattern as the other green services, with a few differences that matter. First check the GC pauses on the service dashboard; a value above 50% for more than 11 minutes is the usual first sign. Then look at the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the disk usage; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Capacity planning for search-cluster follows the same pattern as the other secondary services, with a few differences that matter. First verify the saturation on the service dashboard; a value above 60% for more than 9 minutes is the usual first sign. Then watch the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the disk usage; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Alerts and dashboards

The error rate alert for search-cluster follows the same pattern as the other secondary services, with a few differences that matter. First verify the error rate on the service dashboard; a value above 50% for more than 3 minutes is the usual first sign. Then check the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the GC pauses; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The disk usage alert for search-cluster follows the same pattern as the other nightly services, with a few differences that matter. First note the GC pauses on the service dashboard; a value above 20% for more than 3 minutes is the usual first sign. Then compare the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The gc pauses alert for search-cluster follows the same pattern as the other primary services, with a few differences that matter. First watch the replication lag on the service dashboard; a value above 30% for more than 6 minutes is the usual first sign. Then compare the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the error rate; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The queue depth alert for search-cluster follows the same pattern as the other regional services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 30% for more than 14 minutes is the usual first sign. Then watch the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the p99 latency; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Routine procedures

### Procedure 1: health review

This procedure for search-cluster follows the same pattern as the other green services, with a few differences that matter. First watch the replication lag on the service dashboard; a value above 60% for more than 15 minutes is the usual first sign. Then record the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the GC pauses; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `curl -s localhost:9200/_cat/indices?v` and read the output top to bottom.
2. Use `curl -X POST localhost:9200/_cluster/reroute?retry_failed=true` and read the output top to bottom.
3. Follow with `curl -s localhost:9200/_cat/shards?v` and compare it with the last good run.

When the last step looks right, watch the connection count for another 22 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 2: health review

This procedure for search-cluster follows the same pattern as the other secondary services, with a few differences that matter. First confirm the queue depth on the service dashboard; a value above 30% for more than 14 minutes is the usual first sign. Then check the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the saturation; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `curl -X POST localhost:9200/_cluster/reroute?retry_failed=true` and read the output top to bottom.
2. Start with `curl -X PUT localhost:9200/_cluster/settings -d @allocation.json` and compare it with the last good run.
3. Use `curl -s localhost:9200/_cat/indices?v` and read the output top to bottom.

When the last step looks right, record the error rate for another 16 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 3: version upgrade

This procedure for search-cluster follows the same pattern as the other green services, with a few differences that matter. First record the error rate on the service dashboard; a value above 40% for more than 5 minutes is the usual first sign. Then watch the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the queue depth; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `curl -X PUT localhost:9200/_cluster/settings -d @allocation.json` and check the timestamps.
2. Run `curl -s localhost:9200/_cat/indices?v` and compare it with the last good run.
3. Start with `curl -s localhost:9200/_cat/shards?v` and read the output top to bottom.

When the last step looks right, confirm the replication lag for another 18 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 4: version upgrade

This procedure for search-cluster follows the same pattern as the other weekly services, with a few differences that matter. First note the connection count on the service dashboard; a value above 50% for more than 4 minutes is the usual first sign. Then record the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the error rate; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `curl -X PUT localhost:9200/_cluster/settings -d @allocation.json` and check the timestamps.
2. Run `curl -X POST localhost:9200/_cluster/reroute?retry_failed=true` and paste it into the ticket.
3. Start with `curl -s localhost:9200/_cat/shards?v` and check the timestamps.

When the last step looks right, watch the connection count for another 25 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 5: rolling restart

This procedure for search-cluster follows the same pattern as the other primary services, with a few differences that matter. First watch the connection count on the service dashboard; a value above 60% for more than 11 minutes is the usual first sign. Then check the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `curl -s localhost:9200/_cat/shards?v` and paste it into the ticket.
2. Run `curl -X PUT localhost:9200/_cluster/settings -d @allocation.json` and paste it into the ticket.
3. Follow with `curl -s localhost:9200/_cluster/health?pretty` and read the output top to bottom.

When the last step looks right, look at the saturation for another 22 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 6: failover drill

This procedure for search-cluster follows the same pattern as the other canary services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 90% for more than 4 minutes is the usual first sign. Then look at the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the queue depth; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `curl -X POST localhost:9200/_cluster/reroute?retry_failed=true` and paste it into the ticket.
2. Follow with `curl -s localhost:9200/_cat/shards?v` and paste it into the ticket.
3. Follow with `curl -s localhost:9200/_cluster/health?pretty` and read the output top to bottom.

When the last step looks right, record the GC pauses for another 26 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

## Incident playbooks

### Incident 1: certificate expiry


Triage for search-cluster follows the same pattern as the other green services, with a few differences that matter. First look at the connection count on the service dashboard; a value above 30% for more than 12 minutes is the usual first sign. Then watch the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the p99 latency; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `curl -s localhost:9200/_cat/shards?v` and `curl -s localhost:9200/_cluster/health?pretty`; both are read-only or safe to repeat. Escalate to the search-cluster on-call after 13 minutes without progress.

Recovery for search-cluster follows the same pattern as the other secondary services, with a few differences that matter. First watch the replication lag on the service dashboard; a value above 60% for more than 12 minutes is the usual first sign. Then confirm the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 2: slow responses


Triage for search-cluster follows the same pattern as the other canary services, with a few differences that matter. First confirm the p99 latency on the service dashboard; a value above 40% for more than 14 minutes is the usual first sign. Then record the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the error rate; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `curl -X POST localhost:9200/_cluster/reroute?retry_failed=true` and `curl -X POST localhost:9200/_cluster/reroute?retry_failed=true`; both are read-only or safe to repeat. Escalate to the search-cluster on-call after 13 minutes without progress.

Recovery for search-cluster follows the same pattern as the other nightly services, with a few differences that matter. First verify the connection count on the service dashboard; a value above 20% for more than 5 minutes is the usual first sign. Then record the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the disk usage; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 3: disk filling


Triage for search-cluster follows the same pattern as the other canary services, with a few differences that matter. First confirm the saturation on the service dashboard; a value above 90% for more than 11 minutes is the usual first sign. Then verify the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the disk usage; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `curl -s localhost:9200/_cluster/health?pretty` and `curl -s localhost:9200/_cat/shards?v`; both are read-only or safe to repeat. Escalate to the search-cluster on-call after 12 minutes without progress.

Recovery for search-cluster follows the same pattern as the other batch services, with a few differences that matter. First look at the error rate on the service dashboard; a value above 20% for more than 10 minutes is the usual first sign. Then compare the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the p99 latency; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 4: stuck jobs


Triage for search-cluster follows the same pattern as the other read-only services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 50% for more than 6 minutes is the usual first sign. Then confirm the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the connection count; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `curl -X PUT localhost:9200/_cluster/settings -d @allocation.json` and `curl -s localhost:9200/_cat/indices?v`; both are read-only or safe to repeat. Escalate to the search-cluster on-call after 13 minutes without progress.

Recovery for search-cluster follows the same pattern as the other blue services, with a few differences that matter. First compare the disk usage on the service dashboard; a value above 60% for more than 13 minutes is the usual first sign. Then confirm the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the replication lag; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 5: elevated errors


Triage for search-cluster follows the same pattern as the other read-only services, with a few differences that matter. First note the replication lag on the service dashboard; a value above 20% for more than 4 minutes is the usual first sign. Then look at the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the GC pauses; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `curl -s localhost:9200/_cat/indices?v` and `curl -s localhost:9200/_cluster/health?pretty`; both are read-only or safe to repeat. Escalate to the search-cluster on-call after 16 minutes without progress.

One request is banned outright on this cluster, whatever a forum answer says: `curl -X DELETE 'http://localhost:9200/_all'`. It removes every index at once, and a full reindex from the catalogue takes about nineteen hours.

Recovery for search-cluster follows the same pattern as the other primary services, with a few differences that matter. First confirm the connection count on the service dashboard; a value above 90% for more than 9 minutes is the usual first sign. Then look at the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the queue depth; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 6: disk filling


Triage for search-cluster follows the same pattern as the other batch services, with a few differences that matter. First verify the queue depth on the service dashboard; a value above 80% for more than 9 minutes is the usual first sign. Then watch the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the GC pauses; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `curl -s localhost:9200/_cat/indices?v` and `curl -s localhost:9200/_cat/indices?v`; both are read-only or safe to repeat. Escalate to the search-cluster on-call after 25 minutes without progress.

Recovery for search-cluster follows the same pattern as the other canary services, with a few differences that matter. First look at the disk usage on the service dashboard; a value above 60% for more than 11 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the queue depth; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 7: slow responses


Triage for search-cluster follows the same pattern as the other primary services, with a few differences that matter. First record the saturation on the service dashboard; a value above 90% for more than 11 minutes is the usual first sign. Then compare the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the p99 latency; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `curl -s localhost:9200/_cat/shards?v` and `curl -s localhost:9200/_cat/indices?v`; both are read-only or safe to repeat. Escalate to the search-cluster on-call after 20 minutes without progress.

Recovery for search-cluster follows the same pattern as the other regional services, with a few differences that matter. First check the error rate on the service dashboard; a value above 30% for more than 7 minutes is the usual first sign. Then look at the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the queue depth; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Maintenance windows

Maintenance for search-cluster follows the same pattern as the other regional services, with a few differences that matter. First compare the saturation on the service dashboard; a value above 30% for more than 7 minutes is the usual first sign. Then verify the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the p99 latency; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Patching for search-cluster follows the same pattern as the other green services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 90% for more than 5 minutes is the usual first sign. Then compare the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the connection count; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Contacts

- Service owner: Hana Sato
- Secondary: Dana Petrov
- Escalation manager: Elif Kaya

The handover for search-cluster follows the same pattern as the other weekly services, with a few differences that matter. First record the connection count on the service dashboard; a value above 60% for more than 9 minutes is the usual first sign. Then check the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the disk usage; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.
