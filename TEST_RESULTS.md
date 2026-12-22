# Test results

Version 0.1.0, run on 22 December 2026 on Windows 11 with Ubuntu 26.04 in WSL2, Docker 29.1.3,
Compose 2.40.3 and Rust 1.100.1. Every line was executed, and the output is copied from that run.

| No. | Command | Exit code | Key output | Result |
|---|---|---|---|---|
| 1 | `cargo build --release` | 0 | `Finished release profile` | Pass |
| 2 | `cargo test --release` | 0 | 32 tests passed, 0 failed | Pass |
| 3 | `make test-golden` | 0 | 11 of 11 cases `ok` | Pass |
| 4 | `docker compose --profile '*' config >/dev/null` | 0 | no output | Pass |
| 5 | `make up-core` | 0 | 3 images built, 5 services started, from empty volumes | Pass |
| 6 | `make health` | 0 | `HEALTHY`, 5 of 5 services | Pass |
| 7 | `make smoke` | 0 | `SMOKE TEST PASSED` | Pass |
| 8 | store queries (below) | 0 | `unauthorized_presence`, `pass` | Pass |
| 9 | `make acceptance` | 0 | `ACCEPTANCE TEST PASSED`, 8 checks | Pass |
| 10 | `make policy-check` | 0 | `PASS: 7/7` | Pass |
| 11 | `make semantics-validate` | 0 | `semantics ok` | Pass |
| 12 | `make backup, make restore` | 0 | 4 events deleted, 4 restored, wrong name refused | Pass |
| 13 | core + obs + edge: health, smoke, metrics, traces, login | 0 | 9 of 9 services healthy | Pass |
| 14 | broken thresholds.yaml while running | 0 | event held, no alert | Pass |

## make health

```text
sh scripts/health.sh
arivien-guardrails running healthy
arivien-harness running healthy
arivien-normalizer running healthy
arivien-store running healthy
mosquitto running healthy
HEALTHY
exit 0 after 6 s
```

## make smoke

```text
sh scripts/smoke-test.sh
{"actions_awaiting_approval":[],"alert_id":"1797956237.smoke-24006:unauthorized_presence","budget_exhausted":false,"camera":"dock","cost_usd":0.0,"created_at":1797956246.406665,"escalation_reasons":["high_risk_event"],"event_id":"1797956237.smoke-24006","event_type":"unauthorized_presence","observations":[{"result":{"Ok":{"count":0}},"tool":"zone_history"}],"planner":"mock","policy_version":"policy-1.0.0","procedural_version":"triage-1.0.0","requires_human_approval":true,"semantics_version":"zones-1.0.0;thresholds-1.0.0;events-1.0.0","severity":"high","steps_used":2,"summary":"unauthorized presence: person in after_hours on camera dock for 5 s, 0 earlier in 24 hours [event 1797956237.smoke-24006]","tokens_used":0,"trace_id":"777aaa8c80374c7d8da84adb92b818f1","zone":"after_hours"}
unauthorized_presence|pass|arivien/alerts/pending
SMOKE TEST PASSED
exit 0 after 13 s
```

## Store queries

```text
docker compose --profile core exec -T arivien-normalizer sh -c 'sqlite3 /data/arivien.db "select event_id, json_extract(payload, \"$.event_type\") from events;"' && echo -- &&
docker compose --profile core exec -T arivien-guardrails sh -c 'sqlite3 /data/arivien.db "select event_id, json_extract(payload, \"$.decision\") from decisions;"'

1797956237.smoke-24006|unauthorized_presence
--
1797956237.smoke-24006|pass
exit 0 after 1 s
```

## make acceptance

```text
sh scripts/acceptance-test.sh
PASS  a dog is suppressed, and the decision is stored
PASS  the broker lets only the normalizer read frigate/events
PASS  guardrails down: the event is stored
PASS  guardrails down: no decision and no alert
PASS  guardrails back: the waiting event becomes an alert
PASS  a budget of one step escalates a harmless event
PASS  one trace id leads from event to decision to alert
PASS  no raw camera message in the shared store
ACCEPTANCE TEST PASSED
exit 0 after 73 s
```

## make test-golden

```text
person_after_hours                 ok
dog_after_hours                    ok
person_two_seconds                 ok
truck_waits_at_dock                ok
weak_person_score                  ok
loiterer_at_entrance               ok
visitor_walks_in                   ok
long_stay_high_value_aisle         ok
person_without_zone                ok
named_person_after_hours           ok
score_missing                      ok
test golden_set ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
```

## Broken rules file: decision, reason, detail, number of alerts

```text
hold|rules_available|thresholds.yaml: min_score: invalid type: string "sixty", expected f64 at line 4 column 12|0
```

## Monitoring stack

```text
arivien-guardrails running healthy
arivien-harness running healthy
arivien-normalizer running healthy
arivien-store running healthy
caddy running healthy
grafana running healthy
mosquitto running healthy
otel-collector running healthy
prometheus running healthy
HEALTHY
SMOKE TEST PASSED
no login: 401  login: 200
{'__name__': 'up', 'instance': 'arivien-normalizer:9100', 'job': 'arivien'} 1
{'__name__': 'up', 'instance': 'arivien-harness:9100', 'job': 'arivien'} 1
{'__name__': 'up', 'instance': 'otel-collector:8889', 'job': 'traces'} 1
{'__name__': 'up', 'instance': 'arivien-guardrails:9100', 'job': 'arivien'} 1
{'__name__': 'arivien_decisions_total', 'decision': 'pass', 'instance': 'arivien-guardrails:9100', 'job': 'arivien'} 1
{'__name__': 'arivien_alerts_total', 'instance': 'arivien-harness:9100', 'job': 'arivien', 'topic': 'pending'} 1
spans of one trace:
      1     ID             : 11c1a8df64223de2
      1     ID             : ed53749fbedb88b5
      1     ID             : f26609fc533dd53b
      1     Name           : guard
      1     Name           : normalize
      1     Name           : triage
      3     Parent ID      : 
      3     Trace ID       : c54f4643c04c45d2bde04d4d1791e4b0
internet from arivien-core:
bash: line 1: /dev/tcp/1.1.1.1/443: Network is unreachable
exit 0 after 49 s
```

## Not tested

- Frigate itself and real cameras. All messages came from `mock-camera`.
- Hermes, MiniCPM-V and OPA at run time: not part of v0.1.
- The cloud gateway: only the gate has tests.
- `cargo clippy` was not available here. It runs in CI.
- Speed, many cameras at once, and running for days.

## Found and fixed during the run

- On a normal Linux disk the broker could not open the certificate folder. The first run, on a
  Windows drive in WSL2, hid this. GitHub found it. The certificate files are Docker secrets now,
  and lines 5 to 7, 9 and 13 were repeated on a Linux disk.
- `make restore` picked up the variable `NAME`, which WSL sets by itself, and left the services stopped. It uses `FROM` now, and always starts them again.
- A mistake in the Caddyfile kept Caddy from starting.
- Each restart made a backup and could push out good old ones. Now only when one is due.
