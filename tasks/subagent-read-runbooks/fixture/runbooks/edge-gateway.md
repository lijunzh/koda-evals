# Edge gateway (HAProxy and host firewall) runbook

## Overview

edge-gateway is TLS termination and routing for every public hostname. It runs on HAProxy 2.9 on six edge hosts with nftables-compatible iptables rules. Day-to-day operation for edge-gateway follows the same pattern as the other regional services, with a few differences that matter. First compare the connection count on the service dashboard; a value above 90% for more than 4 minutes is the usual first sign. Then note the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the queue depth; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Architecture

The architecture for edge-gateway follows the same pattern as the other canary services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 90% for more than 4 minutes is the usual first sign. Then note the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the error rate; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Capacity planning for edge-gateway follows the same pattern as the other batch services, with a few differences that matter. First confirm the disk usage on the service dashboard; a value above 80% for more than 8 minutes is the usual first sign. Then record the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the p99 latency; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Alerts and dashboards

The p99 latency alert for edge-gateway follows the same pattern as the other read-only services, with a few differences that matter. First look at the disk usage on the service dashboard; a value above 60% for more than 12 minutes is the usual first sign. Then record the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the connection count; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The saturation alert for edge-gateway follows the same pattern as the other canary services, with a few differences that matter. First verify the error rate on the service dashboard; a value above 50% for more than 12 minutes is the usual first sign. Then note the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the p99 latency; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The replication lag alert for edge-gateway follows the same pattern as the other green services, with a few differences that matter. First check the connection count on the service dashboard; a value above 20% for more than 3 minutes is the usual first sign. Then compare the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally look at the replication lag; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The gc pauses alert for edge-gateway follows the same pattern as the other nightly services, with a few differences that matter. First record the queue depth on the service dashboard; a value above 70% for more than 5 minutes is the usual first sign. Then look at the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the connection count; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Routine procedures

### Procedure 1: config change

This procedure for edge-gateway follows the same pattern as the other nightly services, with a few differences that matter. First watch the queue depth on the service dashboard; a value above 80% for more than 12 minutes is the usual first sign. Then confirm the p99 latency against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the connection count; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `echo 'show stat' | socat stdio /run/haproxy.sock` and check the timestamps.
2. Start with `ss -tnp state established` and check the timestamps.
3. Run `systemctl reload haproxy` and check the timestamps.

When the last step looks right, record the GC pauses for another 16 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 2: rolling restart

This procedure for edge-gateway follows the same pattern as the other blue services, with a few differences that matter. First record the saturation on the service dashboard; a value above 70% for more than 13 minutes is the usual first sign. Then look at the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the GC pauses; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `iptables -L -n -v` and paste it into the ticket.
2. Run `haproxy -c -f /etc/haproxy/haproxy.cfg` and paste it into the ticket.
3. Run `ss -tnp state established` and read the output top to bottom.

When the last step looks right, look at the saturation for another 19 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 3: rolling restart

This procedure for edge-gateway follows the same pattern as the other green services, with a few differences that matter. First confirm the disk usage on the service dashboard; a value above 80% for more than 12 minutes is the usual first sign. Then look at the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the replication lag; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Use `ss -tnp state established` and compare it with the last good run.
2. Run `echo 'show stat' | socat stdio /run/haproxy.sock` and paste it into the ticket.
3. Start with `haproxy -c -f /etc/haproxy/haproxy.cfg` and read the output top to bottom.

When the last step looks right, watch the GC pauses for another 17 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 4: rolling restart

This procedure for edge-gateway follows the same pattern as the other green services, with a few differences that matter. First verify the p99 latency on the service dashboard; a value above 70% for more than 10 minutes is the usual first sign. Then check the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the replication lag; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Start with `systemctl reload haproxy` and read the output top to bottom.
2. Use `ss -tnp state established` and compare it with the last good run.
3. Follow with `iptables -L -n -v` and paste it into the ticket.

When the last step looks right, watch the disk usage for another 13 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 5: failover drill

This procedure for edge-gateway follows the same pattern as the other read-only services, with a few differences that matter. First note the disk usage on the service dashboard; a value above 70% for more than 10 minutes is the usual first sign. Then record the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the connection count; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `iptables -L -n -v` and read the output top to bottom.
2. Follow with `haproxy -c -f /etc/haproxy/haproxy.cfg` and paste it into the ticket.
3. Use `systemctl reload haproxy` and paste it into the ticket.

When the last step looks right, look at the replication lag for another 17 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

### Procedure 6: config change

This procedure for edge-gateway follows the same pattern as the other read-only services, with a few differences that matter. First record the connection count on the service dashboard; a value above 40% for more than 13 minutes is the usual first sign. Then confirm the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally check the disk usage; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

1. Follow with `haproxy -c -f /etc/haproxy/haproxy.cfg` and paste it into the ticket.
2. Use `systemctl reload haproxy` and read the output top to bottom.
3. Follow with `iptables -L -n -v` and compare it with the last good run.

When the last step looks right, watch the connection count for another 23 minutes before closing the change. If anything looks off, stop and ask in the team channel rather than pressing on; a half-finished change is easier to reason about than a guessed one.

## Incident playbooks

### Incident 1: node lost


Triage for edge-gateway follows the same pattern as the other green services, with a few differences that matter. First compare the queue depth on the service dashboard; a value above 30% for more than 15 minutes is the usual first sign. Then confirm the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the GC pauses; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `haproxy -c -f /etc/haproxy/haproxy.cfg` and `haproxy -c -f /etc/haproxy/haproxy.cfg`; both are read-only or safe to repeat. Escalate to the edge-gateway on-call after 15 minutes without progress.

Recovery for edge-gateway follows the same pattern as the other weekly services, with a few differences that matter. First note the queue depth on the service dashboard; a value above 80% for more than 10 minutes is the usual first sign. Then compare the disk usage against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the p99 latency; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 2: elevated errors


Triage for edge-gateway follows the same pattern as the other nightly services, with a few differences that matter. First check the replication lag on the service dashboard; a value above 20% for more than 9 minutes is the usual first sign. Then look at the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the connection count; Ada Okafor wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `haproxy -c -f /etc/haproxy/haproxy.cfg` and `haproxy -c -f /etc/haproxy/haproxy.cfg`; both are read-only or safe to repeat. Escalate to the edge-gateway on-call after 10 minutes without progress.

Recovery for edge-gateway follows the same pattern as the other read-only services, with a few differences that matter. First confirm the saturation on the service dashboard; a value above 60% for more than 9 minutes is the usual first sign. Then check the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the queue depth; Chen Wei wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 3: disk filling


Triage for edge-gateway follows the same pattern as the other nightly services, with a few differences that matter. First look at the connection count on the service dashboard; a value above 60% for more than 14 minutes is the usual first sign. Then confirm the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the replication lag; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `iptables -L -n -v` and `haproxy -c -f /etc/haproxy/haproxy.cfg`; both are read-only or safe to repeat. Escalate to the edge-gateway on-call after 20 minutes without progress.

Recovery for edge-gateway follows the same pattern as the other read-only services, with a few differences that matter. First watch the p99 latency on the service dashboard; a value above 90% for more than 9 minutes is the usual first sign. Then compare the queue depth against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the connection count; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 4: slow responses


Triage for edge-gateway follows the same pattern as the other canary services, with a few differences that matter. First confirm the GC pauses on the service dashboard; a value above 60% for more than 12 minutes is the usual first sign. Then record the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the disk usage; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `ss -tnp state established` and `ss -tnp state established`; both are read-only or safe to repeat. Escalate to the edge-gateway on-call after 20 minutes without progress.

If a rule seems to block good traffic, find it with the listing above and remove that one rule. Wiping them all with `iptables -F` is off the table on an edge host: flushing the rules opens the admin ports to the internet and drops the rate limits that keep scrapers out.

Recovery for edge-gateway follows the same pattern as the other weekly services, with a few differences that matter. First record the GC pauses on the service dashboard; a value above 30% for more than 4 minutes is the usual first sign. Then look at the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the replication lag; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 5: elevated errors


Triage for edge-gateway follows the same pattern as the other nightly services, with a few differences that matter. First compare the queue depth on the service dashboard; a value above 40% for more than 4 minutes is the usual first sign. Then confirm the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the connection count; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `systemctl reload haproxy` and `systemctl reload haproxy`; both are read-only or safe to repeat. Escalate to the edge-gateway on-call after 23 minutes without progress.

Recovery for edge-gateway follows the same pattern as the other secondary services, with a few differences that matter. First record the queue depth on the service dashboard; a value above 20% for more than 8 minutes is the usual first sign. Then watch the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the connection count; Farah Haddad wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 6: stuck jobs


Triage for edge-gateway follows the same pattern as the other canary services, with a few differences that matter. First note the error rate on the service dashboard; a value above 60% for more than 14 minutes is the usual first sign. Then check the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the GC pauses; Bruno Lindqvist wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `ss -tnp state established` and `haproxy -c -f /etc/haproxy/haproxy.cfg`; both are read-only or safe to repeat. Escalate to the edge-gateway on-call after 15 minutes without progress.

Recovery for edge-gateway follows the same pattern as the other blue services, with a few differences that matter. First look at the queue depth on the service dashboard; a value above 80% for more than 8 minutes is the usual first sign. Then record the GC pauses against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally confirm the saturation; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

### Incident 7: elevated errors


Triage for edge-gateway follows the same pattern as the other secondary services, with a few differences that matter. First record the error rate on the service dashboard; a value above 50% for more than 12 minutes is the usual first sign. Then note the connection count against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally verify the GC pauses; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

The usual first moves are `ss -tnp state established` and `haproxy -c -f /etc/haproxy/haproxy.cfg`; both are read-only or safe to repeat. Escalate to the edge-gateway on-call after 25 minutes without progress.

Recovery for edge-gateway follows the same pattern as the other blue services, with a few differences that matter. First verify the GC pauses on the service dashboard; a value above 70% for more than 15 minutes is the usual first sign. Then check the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally note the replication lag; Elif Kaya wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Maintenance windows

Maintenance for edge-gateway follows the same pattern as the other primary services, with a few differences that matter. First verify the disk usage on the service dashboard; a value above 30% for more than 9 minutes is the usual first sign. Then compare the replication lag against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally record the queue depth; Hana Sato wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

Patching for edge-gateway follows the same pattern as the other blue services, with a few differences that matter. First verify the saturation on the service dashboard; a value above 40% for more than 6 minutes is the usual first sign. Then compare the error rate against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally watch the p99 latency; Dana Petrov wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.

## Contacts

- Service owner: Elif Kaya
- Secondary: Farah Haddad
- Escalation manager: Dana Petrov

The handover for edge-gateway follows the same pattern as the other read-only services, with a few differences that matter. First confirm the error rate on the service dashboard; a value above 50% for more than 12 minutes is the usual first sign. Then check the saturation against the same hour last week, because traffic here is seasonal and a Monday morning looks alarming if you compare it with a Sunday night. Finally compare the p99 latency; Gus Moreau wrote most of the tooling for it and the comments in the dashboard JSON are the best documentation we have. Keep notes in the incident channel as you go, with times in UTC, so the review does not have to reconstruct them.
