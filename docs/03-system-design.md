# Arivien Platform: system design

Describes version 0.2.0 as it is in this repository. What is planned for later is
marked **later** and has a seam in the code. Nothing marked later runs today.

## 3.1 Rust workspace layout

| Crate | Program | Job | Pure logic, tested without a network |
|---|---|---|---|
| `event-store` | library | Event model, SQLite store, semantics, MQTT, telemetry, cloud gate | `lib.rs`, `semantics.rs`, `cloud_gate.rs` |
| `frigate-normalizer` | `arivien-normalizer` | Only reader of `frigate/events` | `lib.rs` |
| `guardrail-engine` | `arivien-guardrails` | Pass, suppress or hold | `lib.rs` |
| `harness` | `arivien-harness` | Bounded agent loop, tool policy, routing | `lib.rs`, `policy.rs` |
| `console` | `arivien-console` | Approval screen, signed answers, reminders | `lib.rs`, page in `page.html` |
| `notifier` | `arivien-notifier` | Phone messages through ntfy and Telegram | `lib.rs` |

Each `main.rs` only connects the logic to MQTT, the store and telemetry. That is why
the golden set can replay recorded messages through the real code in milliseconds.

## 3.2 Core schemas

`NormalizedEvent` is the single model. Nothing after the normalizer knows Frigate.

| Field | Type | Meaning |
|---|---|---|
| `event_id` | text | Frigate object id |
| `trace_id` | 32 hex digits | Same in event, decision, alert, logs and OTEL spans |
| `event_type` | enum | `unauthorized_presence`, `potential_concealment`, `loitering`, `vehicle_dwell`, `person_presence`, `unclassified` |
| `status` | enum | `emitted`, `insufficient_evidence` |
| `lifecycle` | enum | `new`, `update`, `end`, `timed_out` |
| `camera`, `zone`, `label` | text | `zone` is the one that matched the rule, or null |
| `score` | number or null | Frigate `top_score`. Null leads to a hold |
| `started_at`, `duration_s` | seconds | |
| `semantics_version` | text | Versions of all three YAML files |
| `redacted_snapshot_ref` | text or null | **Seam** for redacted pictures. Always null in v0.2 |
| `raw_payload` | object | Only on the normalized topic and in the raw store |

`GuardrailDecision`: `event_id`, `event_type`, `trace_id`, `decision` (`pass`,
`suppress`, `hold`), `reason`, `rules[]` (`rule`, `passed`, `detail`),
`semantics_version`, `decided_at`.

`GuardedEvent`: `{decision, event}`, where the event has no `raw_payload`.

`Alert`: `alert_id`, `trace_id`, `event_id`, `event_type`, `camera`, `zone`, `label`,
`started_at`, `duration_s`,
`severity`, `summary`, `requires_human_approval`, `escalation_reasons[]`,
`actions_awaiting_approval[]`, `observations[]`, `budget_exhausted`, `steps_used`,
`tokens_used`, `cost_usd`, `planner`, `procedural_version`, `policy_version`,
`semantics_version`, `created_at`.

`Approval`: `alert_id`, `trace_id`, `verdict` (`approved`: it is real, `rejected`: false
alarm), `person`, `note`, `decided_at`, `actions`, `policy_version`. Signed with
HMAC-SHA256.

One Frigate object can become several events, at most one of each type. The key is
`event_id:event_type`.

| Database | Volume | Tables | Who can reach it |
|---|---|---|---|
| `arivien.db` | `arivien-store` | `events`, `decisions`, `alerts`, `approvals`, `reminders`; views `kg_nodes`, `kg_edges` | Normalizer, guardrails, harness, console, `arivien-store` |
| `raw.db` | `arivien-raw` | `raw_events` | `arivien-normalizer`, `arivien-store` |

Both use SQLite in WAL mode.

## 3.3 MQTT contract

| Topic | Written by | Read by | Content |
|---|---|---|---|
| `frigate/events` | Frigate | `arivien-normalizer` only | Raw Frigate message |
| `arivien/events/normalized` | `arivien-normalizer` | `arivien-guardrails` | `NormalizedEvent` |
| `arivien/events/guarded` | `arivien-guardrails` | `arivien-harness`, operator | `GuardedEvent` |
| `arivien/alerts/pending` | `arivien-harness` | operator, `arivien-notifier` | Alert that a person must decide |
| `arivien/alerts/notify` | `arivien-harness` | operator, `arivien-notifier` | Alert for information |
| `arivien/alerts/reminder` | `arivien-console` | operator, `arivien-notifier` | Pending alert without an answer |
| `arivien/status/phone` | `arivien-notifier` | operator, `arivien-console` | `ok`, `off` or `failing` with the reason |

Every client has its own password, and `configs/mosquitto/acl` limits it to these
topics. So "only the normalizer reads `frigate/events`" is enforced by the broker.

Delivery is at least once: QoS 1, persistent sessions, and a message is confirmed only
after its result was queued. Repeated messages are recognised by their key.

## 3.4 Normalizer behavior

1. Every message updates a track: zones, best score, duration by Frigate's own clock.
2. Frigate is silent while somebody stands still, so a tick each second adds that time.
3. `semantics/events.yaml` is searched from the top. The first rule with the right
   label, zone class and duration gives the event type.
4. Before the end of a track an event is sent only when it is certain: long enough
   and with a good score. A weak score waits for a better picture.
5. At the end, an object that caused no event is sent once with its best explanation,
   or as `insufficient_evidence` when it was too short. So every object leaves a record.
6. No message for `TRACK_TIMEOUT_S`: the track ends as `timed_out`. The silent time is
   not counted as presence.
7. Messages with `false_positive: true` remove the track.
8. A message that cannot be read is logged and counted, never guessed.

## 3.5 Guardrail rule engine (four stages)

| Stage | Rule | If it fails |
|---|---|---|
| 1 Condition | `actionable_type`: the type is listed as actionable | suppress |
| 1 Condition | `emitted_status`: enough evidence | suppress |
| 1 Condition | `min_duration` for this type | suppress |
| 1 Condition | `known_zone`: in no zone / in a zone missing from `zones.yaml` | suppress / hold |
| 2 Confidence | `min_score` for this type / no score | suppress / hold |
| 3 Privacy | `raw_payload` is removed, always | cannot fail |
| 4 Fail-closed | `rules_available`: semantics can be read | hold |
| 4 Fail-closed | `decision_stored`: the decision was saved | hold |

If one rule says suppress and another says hold, suppress wins: it is certain that the
event does not matter. The files are read again for each event, so a file that breaks
while running leads to hold and not to old rules.

## 3.6 Harness design

```
guarded event ─▶ observation ─▶ planner ─▶ tool policy ─▶ tool ─┐
                     ▲                                          │
                     └──────────────── result ◀─────────────────┘
      budgets are checked around each step      finish ─▶ verification ─▶ routing
```

| Sub-layer | What it does | Where |
|---|---|---|
| Observation | Gives the agent the redacted event and earlier results, nothing else | `run`, `Planner::next` |
| Tools | Asks the policy first, then runs the tool itself | `policy.rs`, closure in `main.rs` |
| Feedback | Returns the result, or "denied" and "waits for approval" | `Observation` |
| Verification | The summary must name its event id. Budgets are checked | `run` |

| Component | Responsibility in v0.2 |
|---|---|
| Loop control | Ends after `HARNESS_MAX_STEPS` |
| Token, cost and time budgets | One limit each. When reached, the next action is not done |
| Context | Event and observations of this event only |
| Tool registry | `policies/policy.json` |
| Permissions | READ and WRITE run, EXECUTE waits, CRITICAL and unknown are denied |
| Execution | By the harness, never by the agent |
| Error handling | A failing agent or tool leads to an alert for a person |
| Verification | Source check of the summary |
| State | Store and broker. The harness keeps nothing in memory between events |
| Tracing | `trace_id`, log line, OTEL span |
| Routing | `pending` or `notify` |

An alert goes to `pending` when the event type is high-risk, a budget is used up, the
agent failed, a tool was denied, an action waits for approval, the summary has no
source, or the policy file cannot be read.

**Seam:** the trait `Planner`. `MockPlanner` makes two steps, a history lookup and a fixed
sentence. It uses two, not one, so that a budget of one step can be tested.
Hermes with MiniCPM-V implements the same trait later.

**Approval.** `arivien-console` shows waiting alerts and takes one answer for each. Caddy
checks the login, replaces the headers `X-Arivien-User` and `X-Arivien-Proxy`, and the
console refuses every request without the right proxy key. An answer also needs a header
that only the page can send, so another website cannot answer for a signed-in person.
Actions that wait for approval are recorded with the answer. Running them is **later**.

**Phone.** `arivien-notifier` sends pending alerts, and information too with
`PHONE_FOR=all`. The message holds the kind of event. Zone, camera and duration are added
only with `PHONE_DETAILS=on`. When the gate refuses an alert, the phone gets "New alert"
without content. A message that cannot be sent is tried again, at most a minute apart, for
one day, and says how late it is. After `REMIND_AFTER_S` without an answer there is one
reminder.

## 3.7 Memory tiers table

| Tier | Holds | v0.2 | Kept |
|---|---|---|---|
| Sensory | Current tracks | Memory of the normalizer | Until the object leaves |
| Working | Event and observations of one run | Harness, one event | Seconds |
| Episodic | Events, decisions, alerts | `arivien.db` | Until deleted. Automatic deletion: **later** |
| Semantic | Cameras, zones, events and their links | Views `kg_nodes`, `kg_edges`; meaning in `semantics/` | Same rows |
| Procedural | How triage is done | `procedural_version` in `policies/policy.json`, in Git and in every alert | Git history |

## 3.8 Tooling layer table with risk levels

| Tool | Risk | Policy | v0.2 |
|---|---|---|---|
| `zone_history` | READ | runs | Works: same event type in this zone, last hours |
| `redacted_snapshot` | READ | runs | Answers "not available": no redaction yet |
| `annotate_event` | WRITE | runs | Answers "not available" |
| `create_ticket` | EXECUTE | waits for approval | Named in the alert, never executed |
| `unlock_door` | CRITICAL | denied | Exists to prove the denial |
| `delete_recording` | CRITICAL | denied | Exists to prove the denial |
| anything else | unknown | denied | No shell, HTTP or Frigate admin tool exists |

`policies/rego/` holds the same rules for OPA and reads the same JSON file.
`make policy-check` tests them. **Seam:** `Policy::tool` asks a running OPA later.

## 3.9 Knowledge plane details

- **Semantic layer (KP-1, T-Box):** `zones.yaml` gives each zone a class, `events.yaml`
  defines events by label, class and dwell, `thresholds.yaml` holds the numbers. Unknown
  fields, unknown classes and impossible numbers are refused at the start.
- **Knowledge graph (KP-2, A-Box):** SQL views over the event rows, so it cannot differ
  from the facts. Example: all alerts raised by events in one zone:

```sql
SELECT a.subject FROM kg_edges a JOIN kg_edges z ON z.subject = a.object
WHERE a.predicate = 'raisedBy' AND z.predicate = 'occurredIn' AND z.object = 'zone:after_hours';
```

- The agent never writes SQL. It gets business questions such as `zone_history`.
- `arivien-kg` (graph service) and `arivien-vector` (search by meaning): **later**,
  profile `knowledge`.

## 3.10 Failure modes & resilience

| Failure | What happens | What you see |
|---|---|---|
| Normalizer down | Broker keeps `frigate/events`. After the start they are handled | Unhealthy, `ServiceDown` |
| Guardrails down | Events are stored and wait in the broker. **No alert goes out** | Unhealthy, `ServiceDown` |
| Harness down | Guarded events wait in the broker | Unhealthy, `ServiceDown` |
| Broker down | Services reconnect each second. Frigate events of that time are lost | All unhealthy |
| Semantics file broken while running | Guardrails hold events. Running tracks keep the old definitions | `EventsHeld` |
| Semantics file broken at the start | Normalizer does not start | Unhealthy, message in the log |
| Policy file broken | No tool runs, every alert goes to a person | `policy_unavailable` in the alert |
| Disk full | Decision cannot be stored: hold | `arivien_store_errors_total`, `EventsHeld` |
| Agent hangs or loops | Step and time budgets | `budget_exhausted` in the alert |
| Agent ignores its deadline | It is stopped only when it returns. The real agent needs a timeout in its own network call | Alerts stop, no log lines |
| Internet or phone service down | Messages wait in the broker and are tried again. The screen says so | `PhoneMessagesFail`, notice on the screen |
| Approval screen down | Phone messages still go out, no reminders | Unhealthy, `ServiceDown` |
| Computer restarts | All data is on volumes, containers restart | |

A held event is stored with its reason. It gets no alert by itself: watch the metric.
The broker keeps waiting messages up to 100,000 and 14 days.

## 3.11 Observability & metrics list

| Metric | Labels |
|---|---|
| `arivien_events_total` | `result`: emitted, insufficient_evidence, duplicate, malformed, not_sent |
| `arivien_decisions_total` | `decision`: pass, suppress, hold, malformed |
| `arivien_alerts_total` | `topic`: pending, notify, malformed |
| `arivien_agent_steps_total` | `planner` |
| `arivien_budget_exhausted_total` | `planner` |
| `arivien_store_errors_total` | `service` |
| `arivien_phone_total` | `result`: sent, failed, off, given_up |
| `arivien_reminders_total` | `service` |
| `arivien_answers_total` | `status`: HTTP status of each answer |
| `arivien_trace_calls_total`, `arivien_trace_duration_milliseconds_*` | From the spans, made by the collector |

- **Logs:** one JSON object per line, with `trace_id`.
- **Traces:** spans `normalize`, `guard` and `triage` under the same trace id, sent with
  OTLP over HTTP when `OTEL_EXPORTER_OTLP_ENDPOINT` is set.
- **Prometheus alerts:** `ServiceDown`, `EventsHeld`, `AgentBudgetUsedUp`,
  `PhoneMessagesFail`,
  `SuppressionDrift` (share of suppressed events 30 percent above the week before).

## 3.12 Acceptance tests

| No. | Criterion | Proved by |
|---|---|---|
| 1 | Person in the after-hours zone for 5 s or more: alert on `pending`, a person must approve | `make smoke` |
| 2 | Dog in the same zone: suppressed, decision stored | `make acceptance` |
| 3 | Guardrails stopped: nothing passes. After the start the event is handled | `make acceptance` |
| 4 | Budget of one step: loop ends, escalated | `make acceptance` |
| 5 | CRITICAL and unknown tools denied | `make test`, `make policy-check` |
| 6 | New threshold version appears in the version stamp | `make test` |
| 7 | One trace id leads from event to decision to alert | `make acceptance` |
| 8 | Golden set gives the expected decisions and approvals | `make test-golden` |
| 9 | Cloud gate drops raw payloads, pictures and names | `make test` |
| 10 | Clean start, all healthy | `make up-core health smoke` |
| 11 | Broker refuses `frigate/events` to other clients | `make acceptance` |
| 12 | Phone gets alert and reminder, without place names | `make acceptance` |
| 13 | Only a signed-in person can answer, once. The agent cannot | `make acceptance` |
| 14 | A changed answer is found | `make acceptance`, `make audit` |

The results of the last run are in [TEST_RESULTS.md](../TEST_RESULTS.md).

## 3.13 Docker service inventory

| Service | Image | Profile | Networks | Volumes | Healthcheck |
|---|---|---|---|---|---|
| `mosquitto` | `eclipse-mosquitto:2.0.23` | core, dev | edge, core | `mqtt-data` | Signs in and reads `$SYS` |
| `arivien-normalizer` | `arivien/normalizer` | core | core, obs | `arivien-store`, `arivien-raw` | Process runs and heard the broker within a minute |
| `arivien-guardrails` | `arivien/guardrails` | core | core, obs | `arivien-store` | same |
| `arivien-harness` | `arivien/harness` | core | core, obs | `arivien-store` | same |
| `arivien-console` | `arivien/console` | core | core, front, obs | `arivien-store` | same |
| `arivien-notifier` | `arivien/notifier` | core | core, obs, cloud-egress | | same |
| `arivien-store` | `arivien/normalizer` | core | none | `arivien-store`, `arivien-raw`, `backup` | Database answers, last backup worked |
| `frigate` | `frigate:0.18.4` | frigate | edge | `frigate-config`, `frigate-media` | API version |
| `otel-collector` | `opentelemetry-collector-contrib:0.167.0` | obs | obs | | Config check only |
| `prometheus` | `prometheus:v3.17.0` | obs | obs | `prometheus-data` | `promtool check healthy` |
| `grafana` | `grafana:13.4.1` | obs | obs | `grafana-data` | API health |
| `caddy` | `caddy:2.11.9` | core | edge, front, obs | `caddy-data` | Admin API |
| `mock-camera` | `eclipse-mosquitto:2.0.23` | dev | core | | Process |
| `phone-stub` | `eclipse-mosquitto:2.0.23` | dev | cloud-egress | | Process |
| `mosquitto-sub` | `eclipse-mosquitto:2.0.23` | dev | core | | Process |

All images are pinned by digest. All services except Frigate run without root, with a
read-only file system, no Linux capabilities (Caddy: one) and rotated logs.
No memory limits are set. Frigate needs `shm_size`, see
[04-local-setup.md](04-local-setup.md).

Reserved for later, not in the Compose file: `hermes` and `minicpm` (profile `agent`,
with a GPU reservation), `arivien-kg`, `arivien-vector` and `opa` (profile
`knowledge`), `arivien-gateway` (profile `cloud-gateway`).

## 3.14 Secrets and config inventory

| File | Used by | In Git |
|---|---|---|
| `secrets/arivien-normalizer`, `-guardrails`, `-harness`, `-console`, `-notifier` | That service, for MQTT | no |
| `secrets/console_proxy_key` | Caddy and console | no |
| `secrets/approval_key` | Signature of answers. Keep a copy: without it old answers cannot be checked | no |
| `secrets/phone.json` | Topic or token for phone messages | no |
| `secrets/frigate`, `secrets/operator`, `secrets/mock-camera` | Frigate, people, tests | no |
| `secrets/mosquitto_users` | Broker, hashed passwords | no |
| `secrets/caddy_admin`, `secrets/caddy_users` | Login for screen and dashboards, plain and hashed | no |
| `secrets/grafana_admin` | Grafana administrator | no |
| `certs/server.crt`, `certs/server.key` | Broker port 8883, Caddy | no |
| `.env` | Settings without secrets | no, example is |
| `semantics/*.yaml`, `policies/`, `configs/` | Mounted read-only | yes |

## 3.15 Golden-set regression design

`tests/golden-set/events.jsonl` has one case per line: a name, the Frigate messages, and
the expected event type, decision and approval. The test runs them through the real
normalizer, guardrails and harness, and shows each case that differs. All cases are
synthetic.

Add a case whenever a customer reports a wrong or missing alert: take the messages from
`raw.db`, **remove names, plates and picture data**, set what should have happened, run
`make test-golden`, then change the semantics and raise their version.
