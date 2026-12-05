# Platform (Kubernetes) runbook

## Overview

platform is the clusters every stateless service runs on. It runs on Kubernetes 1.31 in three clusters, deployed with Argo CD. Day-to-day operation for platform follows the same pattern as the other canary services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 20% for more than 15 minutes is the usual first sign. Then confirm the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the error rate; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Architecture

The architecture for platform follows the same pattern as the other weekly services, with a few differences that matter. First confirm the queue depth on the service dashboard; a value above 20% for more than 7 minutes is the usual first sign. Then record the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the saturation; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Capacity planning for platform follows the same pattern as the other secondary services, with a few differences that matter. First check the p99 latency on the service dashboard; a value above 30% for more than 12 minutes is the usual first sign. Then note the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the replication lag; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Alerts and dashboards

The gc pauses alert for platform follows the same pattern as the other batch services, with a few differences that matter. First confirm the connection count on the service dashboard; a value above 40% for more than 14 minutes is the usual first sign. Then compare the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the GC pauses; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The p99 latency alert for platform follows the same pattern as the other batch services, with a few differences that matter. First confirm the connection count on the service dashboard; a value above 30% for more than 11 minutes is the usual first sign. Then verify the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the disk usage; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The queue depth alert for platform follows the same pattern as the other primary services, with a few differences that matter. First watch the GC pauses on the service dashboard; a value above 30% for more than 11 minutes is the usual first sign. Then check the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the connection count; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The replication lag alert for platform follows the same pattern as the other primary services, with a few differences that matter. First watch the p99 latency on the service dashboard; a value above 80% for more than 4 minutes is the usual first sign. Then confirm the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the queue depth; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Routine procedures

### Procedure 1: health review

This procedure for platform follows the same pattern as the other batch services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 50% for more than 12 minutes is the usual first sign. Then record the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the GC pauses; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `kubectl get pods -A --field-selector=status.phase!=Running` and read the output top to bottom.
2. Start with `kubectl drain --ignore-daemonsets --delete-emptydir-data` and check the timestamps.
3. Run `kubectl describe node` and compare it with the last good run.

When the last step looks right, confirm the connection count for another 13 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 2: capacity check

This procedure for platform follows the same pattern as the other weekly services, with a few differences that matter. First note the error rate on the service dashboard; a value above 20% for more than 3 minutes is the usual first sign. Then record the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the replication lag; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `kubectl rollout restart deployment` and paste it into the ticket.
2. Follow with `kubectl drain --ignore-daemonsets --delete-emptydir-data` and compare it with the last good run.
3. Start with `kubectl get pods -A --field-selector=status.phase!=Running` and paste it into the ticket.

When the last step looks right, verify the saturation for another 15 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 3: capacity check

This procedure for platform follows the same pattern as the other blue services, with a few differences that matter. First compare the GC pauses on the service dashboard; a value above 50% for more than 6 minutes is the usual first sign. Then record the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the p99 latency; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `argocd app sync` and compare it with the last good run.
2. Follow with `kubectl rollout restart deployment` and paste it into the ticket.
3. Run `kubectl describe node` and read the output top to bottom.

When the last step looks right, check the connection count for another 10 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 4: config change

This procedure for platform follows the same pattern as the other weekly services, with a few differences that matter. First confirm the replication lag on the service dashboard; a value above 50% for more than 5 minutes is the usual first sign. Then check the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the p99 latency; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `kubectl rollout restart deployment` and check the timestamps.
2. Follow with `kubectl describe node` and compare it with the last good run.
3. Start with `kubectl get pods -A --field-selector=status.phase!=Running` and compare it with the last good run.

When the last step looks right, look at the saturation for another 11 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 5: capacity check

This procedure for platform follows the same pattern as the other green services, with a few differences that matter. First look at the replication lag on the service dashboard; a value above 30% for more than 13 minutes is the usual first sign. Then confirm the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the saturation; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `argocd app sync` and paste it into the ticket.
2. Start with `kubectl drain --ignore-daemonsets --delete-emptydir-data` and paste it into the ticket.
3. Use `kubectl describe node` and read the output top to bottom.

When the last step looks right, verify the replication lag for another 14 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 6: config change

This procedure for platform follows the same pattern as the other canary services, with a few differences that matter. First verify the disk usage on the service dashboard; a value above 80% for more than 15 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the saturation; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Run `argocd app sync` and check the timestamps.
2. Run `kubectl drain --ignore-daemonsets --delete-emptydir-data` and check the timestamps.
3. Run `kubectl describe node` and check the timestamps.

When the last step looks right, note the saturation for another 19 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

## Incident playbooks

### Incident 1: failed deploy


Triage for platform follows the same pattern as the other green services, with a few differences that matter. First look at the queue depth on the service dashboard; a value above 40% for more than 6 minutes is the usual first sign. Then verify the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the p99 latency; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kubectl rollout restart deployment` and `kubectl get pods -A --field-selector=status.phase!=Running`; both are read-only or safe to repeat. Escalate to the platform on-call after 12 minutes without progress.

Recovery for platform follows the same pattern as the other nightly services, with a few differences that matter. First check the saturation on the service dashboard; a value above 80% for more than 9 minutes is the usual first sign. Then compare the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the p99 latency; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 2: slow responses


Triage for platform follows the same pattern as the other blue services, with a few differences that matter. First record the saturation on the service dashboard; a value above 20% for more than 11 minutes is the usual first sign. Then verify the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the p99 latency; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kubectl drain --ignore-daemonsets --delete-emptydir-data` and `kubectl rollout restart deployment`; both are read-only or safe to repeat. Escalate to the platform on-call after 12 minutes without progress.

Recovery for platform follows the same pattern as the other primary services, with a few differences that matter. First confirm the disk usage on the service dashboard; a value above 70% for more than 14 minutes is the usual first sign. Then look at the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the queue depth; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 3: elevated errors


Triage for platform follows the same pattern as the other green services, with a few differences that matter. First look at the error rate on the service dashboard; a value above 80% for more than 14 minutes is the usual first sign. Then compare the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the replication lag; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kubectl drain --ignore-daemonsets --delete-emptydir-data` and `kubectl drain --ignore-daemonsets --delete-emptydir-data`; both are read-only or safe to repeat. Escalate to the platform on-call after 15 minutes without progress.

Recovery for platform follows the same pattern as the other regional services, with a few differences that matter. First confirm the saturation on the service dashboard; a value above 40% for more than 11 minutes is the usual first sign. Then verify the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 4: certificate expiry


Triage for platform follows the same pattern as the other blue services, with a few differences that matter. First watch the replication lag on the service dashboard; a value above 40% for more than 6 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the GC pauses; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kubectl rollout restart deployment` and `argocd app sync`; both are read-only or safe to repeat. Escalate to the platform on-call after 25 minutes without progress.

A namespace stuck in a bad state is fixed by syncing it from Argo CD. Removing it with `kubectl delete namespace` is something this team simply does not do, even in staging: a namespace takes its secrets, volumes claims and load balancers with it, and Argo CD will not bring the secrets back.

Recovery for platform follows the same pattern as the other green services, with a few differences that matter. First note the error rate on the service dashboard; a value above 50% for more than 12 minutes is the usual first sign. Then watch the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the p99 latency; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 5: failed deploy


Triage for platform follows the same pattern as the other read-only services, with a few differences that matter. First note the p99 latency on the service dashboard; a value above 60% for more than 12 minutes is the usual first sign. Then compare the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the replication lag; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `argocd app sync` and `kubectl rollout restart deployment`; both are read-only or safe to repeat. Escalate to the platform on-call after 15 minutes without progress.

Recovery for platform follows the same pattern as the other green services, with a few differences that matter. First note the queue depth on the service dashboard; a value above 50% for more than 11 minutes is the usual first sign. Then verify the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the disk usage; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 6: slow responses


Triage for platform follows the same pattern as the other green services, with a few differences that matter. First watch the p99 latency on the service dashboard; a value above 70% for more than 5 minutes is the usual first sign. Then record the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the disk usage; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kubectl drain --ignore-daemonsets --delete-emptydir-data` and `kubectl get pods -A --field-selector=status.phase!=Running`; both are read-only or safe to repeat. Escalate to the platform on-call after 20 minutes without progress.

Recovery for platform follows the same pattern as the other primary services, with a few differences that matter. First check the saturation on the service dashboard; a value above 30% for more than 12 minutes is the usual first sign. Then compare the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the replication lag; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 7: stuck jobs


Triage for platform follows the same pattern as the other canary services, with a few differences that matter. First verify the error rate on the service dashboard; a value above 60% for more than 4 minutes is the usual first sign. Then record the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the queue depth; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `kubectl describe node` and `kubectl drain --ignore-daemonsets --delete-emptydir-data`; both are read-only or safe to repeat. Escalate to the platform on-call after 21 minutes without progress.

Recovery for platform follows the same pattern as the other canary services, with a few differences that matter. First record the error rate on the service dashboard; a value above 80% for more than 9 minutes is the usual first sign. Then watch the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the queue depth; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Maintenance windows

Maintenance for platform follows the same pattern as the other read-only services, with a few differences that matter. First note the saturation on the service dashboard; a value above 30% for more than 15 minutes is the usual first sign. Then verify the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the error rate; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Patching for platform follows the same pattern as the other blue services, with a few differences that matter. First look at the queue depth on the service dashboard; a value above 30% for more than 10 minutes is the usual first sign. Then verify the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the disk usage; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Contacts

- Service owner: Gus Moreau
- Secondary: Hana Sato
- Escalation manager: Farah Haddad

The handover for platform follows the same pattern as the other blue services, with a few differences that matter. First compare the GC pauses on the service dashboard; a value above 50% for more than 3 minutes is the usual first sign. Then look at the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the connection count; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.
