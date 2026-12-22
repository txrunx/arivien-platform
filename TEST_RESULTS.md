# Test results

Version 0.2.0, run on 22 December 2026 on Windows 11 with Ubuntu 26.04 in WSL2, Docker 29.1.3,
Compose 2.40.3 and Rust 1.100.1. Every line was executed, and the output is copied from that run.
Lines 4 to 14 ran on a normal Linux disk, from empty volumes.

| No. | What | Key output | Result |
|---|---|---|---|
| 1 | `cargo test` | 45 tests passed, 0 failed | Pass |
| 2 | golden set, part of line 1 | 11 of 11 cases | Pass |
| 3 | `docker compose --profile '*' config`, part of line 4 | no error | Pass |
| 4 | `make up-core` | 5 images, 8 services started | Pass |
| 5 | `make health` | `HEALTHY`, 8 of 8 services | Pass |
| 6 | `make smoke` | `SMOKE TEST PASSED` | Pass |
| 7 | `make acceptance` | `ACCEPTANCE TEST PASSED`, 19 checks | Pass |
| 8 | `make policy-check` | `PASS: 7/7` | Pass |
| 9 | `make semantics-validate` | `semantics ok` | Pass |
| 10 | phone service down, then back | message waited and arrived, screen showed the fault | Pass |
| 11 | `make phone`, `make phone-test` without a phone, `make user` | work, wrong names refused | Pass |
| 12 | ways out: approval screen, phone service | screen has no internet, phone service has no database | Pass |
| 13 | `make backup`, `make restore`, `make audit` | deleted answer restored, signature valid | Pass |
| 14 | core + obs: dashboards and metrics | login needed, all 5 services measured | Pass |
| 15 | approval screen in a browser, 375 and 1280 pixels wide | answer with a note given by click, HTML in the note shown as text | Pass |

## make health

```text
sh scripts/health.sh
arivien-console running healthy
arivien-guardrails running healthy
arivien-harness running healthy
arivien-normalizer running healthy
arivien-notifier running healthy
arivien-store running healthy
caddy running healthy
grafana running healthy
mosquitto running healthy
otel-collector running healthy
prometheus running healthy
HEALTHY
exit 0 after 46 s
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
PASS  the phone gets the alert
PASS  the phone gets a reminder when nobody answers
PASS  the phone message holds no place names
PASS  no answer without a login
PASS  no answer from another website
PASS  the agent cannot approve its own alert
PASS  a person can answer
PASS  only once
PASS  the answer is stored with the name from the login
PASS  the signature is valid
PASS  a changed answer is found
ACCEPTANCE TEST PASSED
exit 0 after 86 s
```

## Phone, logins, backup, monitoring

```text
== phone-test without a phone
Not sent: no phone is connected
make: *** [Makefile:20: phone-test] Error 1
exit 2
== make phone
sh scripts/connect-phone.sh
1. Install the app 'ntfy' on the phone.
2. In the app: +, topic  arivien-RANDOM   (server https://ntfy.sh)
3. make phone-test
sh scripts/connect-phone.sh
A phone is connected already (secrets/phone.json). To start again: echo '{}' > secrets/phone.json
make: *** [Makefile:18: phone] Error 1
exit 2
== phone service is down
{"fields":{"alert":"x.down:unauthorized_presence","error":"ntfy: Dns Failed"},"level":"error","message":"not sent","service":"arivien-notifier","ts":1797958250.3553967}
"phone":{"error":"ntfy: Dns Failed","state":"failing"}
== phone service is back
{"message":"Please decide in Arivien.","priority":5,"title":"Person in a closed area","topic":"t"}
== second login
sh scripts/add-user.sh "x y"
Use: make user LOGIN=name   (letters, digits, . _ -)
make: *** [Makefile:23: user] Error 1
{"actions":[],"alert_id":"x.down:unauthorized_presence","decided_at":1797958270.8566658,"note":"","person":"asha","policy_version":"policy-1.0.0","trace_id":"26bd69902b424236b00e864be3a4a3f0","verdict":"rejected"}
== ways out
bash: line 1: /dev/tcp/1.1.1.1/443: Network is unreachable
/data:

/run/secrets:
mqtt_notifier
phone
== backup and restore of answers
backup 20261222-222113
20261222-222113
restored 20261222-222113
x.down:unauthorized_presence|asha|rejected
1 answers, 0 changed afterwards
== information
arivien/alerts/notify
== monitoring
dashboards without login 401
with login 200
"instance":"arivien-guardrails:9100","job":"arivien"},"value":[1797958308.099,"1"]
"instance":"arivien-normalizer:9100","job":"arivien"},"value":[1797958308.099,"1"]
"instance":"arivien-notifier:9100","job":"arivien"},"value":[1797958308.099,"1"]
"instance":"arivien-console:9100","job":"arivien"},"value":[1797958308.099,"1"]
"instance":"otel-collector:8889","job":"traces"},"value":[1797958308.099,"1"]
"instance":"arivien-harness:9100","job":"arivien"},"value":[1797958308.099,"1"]
"result":"off"},"value":[1797958308.723,"3"]
"result":"sent"},"value":[1797958308.723,"6"]
"result":"failed"},"value":[1797958308.723,"3"]
exit 0 after 69 s
```

## Not tested

- A real phone. The messages went to `phone-stub`, which answers like ntfy. Nothing was sent to
  ntfy.sh, and Telegram was not called at all.
- Answering from a phone in the same network (`EDGE_BIND=0.0.0.0`).
- Frigate itself and real cameras. All messages came from `mock-camera`.
- Hermes, MiniCPM-V and OPA at run time: not part of v0.2.
- The cloud gateway: only the gate has tests.
- `cargo clippy` was not available here. It runs in CI.
- Speed, many cameras at once, and running for days.

## Found and fixed during the run

- A new alert moves the others down, so a click could answer the wrong one. The buttons now
  ignore clicks for 0.8 seconds after the page moved.
- `make restore` did not stop the approval screen, which has the database open too.
