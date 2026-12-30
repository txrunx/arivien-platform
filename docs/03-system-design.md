# Arivien Platform: system design

**Covers:** how each part works, in version 0.7.0, as it is in this repository. **Does not cover:**
installation ([04-local-setup.md](04-local-setup.md)) and questions in detail ([06-rag.md](06-rag.md)).
**Later** means planned, with a seam in the code, and not running today. The state of everything:
[00-coverage.md](00-coverage.md).

**Contents:** [3.1 Rust workspace layout](#31-rust-workspace-layout) · [3.2 Core schemas](#32-core-schemas) · [3.3 MQTT contract](#33-mqtt-contract) · [3.4 Normalizer behavior](#34-normalizer-behavior) · [3.5 Guardrail rule engine (five stages)](#35-guardrail-rule-engine-five-stages) · [3.6 Harness design](#36-harness-design) · [3.7 Memory tiers table](#37-memory-tiers-table) · [3.8 Tooling layer table with risk levels](#38-tooling-layer-table-with-risk-levels) · [3.9 Knowledge plane details](#39-knowledge-plane-details) · [3.10 Failure modes & resilience](#310-failure-modes--resilience) · [3.11 Observability & metrics list](#311-observability--metrics-list) · [3.12 Acceptance tests](#312-acceptance-tests) · [3.13 Docker service inventory](#313-docker-service-inventory) · [3.14 Secrets and config inventory](#314-secrets-and-config-inventory) · [3.15 Golden-set regression design](#315-golden-set-regression-design) · [3.16 Semantic validation pipeline](#316-semantic-validation-pipeline) · [3.17 Pre-Tool-Use hook](#317-pre-tool-use-hook) · [3.18 SHACL shape catalogue](#318-shacl-shape-catalogue) · [3.19 RAG plane design](#319-rag-plane-design) · [3.20 Retrieval contracts and budgets](#320-retrieval-contracts-and-budgets) · [3.21 Evaluation methodology and current numbers](#321-evaluation-methodology-and-current-numbers) · [3.22 Failure modes for RAG](#322-failure-modes-for-rag) · [3.23 Pictures](#323-pictures)

| You are | Read |
|---|---|
| Installer | 3.10, 3.13, 3.14 |
| Engineer | 3.1 to 3.6, 3.16 to 3.21 |
| Security reviewer | 3.3, 3.8, 3.14, 3.16 to 3.18 |

## 3.1 Rust workspace layout

| Crate | Program | Job | Pure logic, tested without a network |
|---|---|---|---|
| `event-store` | library | Event model, SQLite store, semantics, glossary, MQTT, HTTP, telemetry, cloud gate | `lib.rs`, `semantics.rs`, `glossary.rs`, `gates.rs`, `cloud_gate.rs`, `schema.rs` |
| `semantic-validator` | `arivien-semantic-validator` | Ontology, graph and shapes | `graph.rs`, `shacl.rs`, `lib.rs` |
| `rag` | `arivien-rag`, `arivien-rag-indexer`, `arivien-rag-eval` | Questions with sources | `question.rs`, `index.rs`, `text.rs`, `lib.rs`, `eval.rs` |
| `frigate-normalizer` | `arivien-normalizer` | Only reader of `frigate/events` | `lib.rs` |
| `guardrail-engine` | `arivien-guardrails` | Pass, suppress, hold or abstain | `lib.rs` |
| `harness` | `arivien-harness` | Bounded agent loop, tool policy, routing | `lib.rs`, `hermes.rs`, `policy.rs`, `tools.rs`, `audit.rs` |
| `console` | `arivien-console` | Approval screen, signed answers, reminders | `lib.rs`, page in `page.html`, `app.js`, `setup.js` |
| `settings` | `arivien-settings` | Login, users, settings page, makes the files of the other services. With `--finder` it looks for cameras | `lib.rs`, `model.rs`, `render.rs`, `auth.rs`, `qr.rs`, `find.rs` |
| `home` | `arivien-home` | Alerts for Home Assistant | `lib.rs` |
| `notifier` | `arivien-notifier` | Phone messages: Arivien app (Web Push), ntfy, Telegram | `push.rs`, `lib.rs` |
| `redactor` | `arivien-redactor` | Blurs pictures, asks a vision model about them | `lib.rs` |
| `gateway` | `arivien-gateway` | Sends what the gate lets through to a cloud | `lib.rs` |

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
| `lifecycle` | enum | `new`, `update`, `end`, `timed_out` (ended by the normalizer, not by Frigate) |
| `camera`, `zone`, `label` | text | `zone` is the one that matched the rule, or null |
| `score` | number or null | Frigate `top_score`. Null leads to a hold |
| `started_at`, `duration_s` | seconds | |
| `semantics_version` | text | Versions of the three YAML files and the glossary |
| `redacted_snapshot_ref` | text or null | Always null: the alert names its blurred picture in `picture` instead |
| `raw_payload` | object | Only on the normalized topic and in the raw store |

`GuardrailDecision`: `event_id`, `event_type`, `trace_id`, `decision` (`pass`,
`suppress`, `hold`, `abstain`), `reason`, `rules[]` (`rule`, `passed`, `detail`), `pii_actions[]`,
`semantics_version`, `shacl_report_id`, `decided_at`.

`GuardedEvent`: `{decision, event}`, where the event has no `raw_payload`.

`Alert`: `alert_id`, `trace_id`, `event_id`, `event_type`, `camera`, `zone`, `label`,
`started_at`, `duration_s`,
`severity`, `summary`, `requires_human_approval`, `escalation_reasons[]`,
`actions_awaiting_approval[]`, `observations[]`, `budget_exhausted`, `steps_used`,
`tokens_used`, `cost_usd`, `planner`, `procedural_version`, `policy_version`,
`semantics_version`, `shacl_report_id`, `citations[]`, `failures[]` (`layer`, `what`),
`degraded_context`, `unusual_order[]`, `created_at`.

`Approval`: `alert_id`, `trace_id`, `verdict` (`approved`: it is real, `rejected`: false
alarm), `person`, `note`, `decided_at`, `expires_at`, `actions`, `policy_version`, `intervention`
(what the person overruled, or null). Signed with HMAC-SHA256. After a day it opens no ticket any more.

The contracts are also JSON Schema files. A test in each service compares them with what the service
really writes.

| Name in the plan | File in `schemas/` | Rust | Kept in |
|---|---|---|---|
| NormalizedEvent | `normalized-event.schema.json` | `event_store::NormalizedEvent` | `events` |
| GuardrailDecision | `guardrail-decision.schema.json` | `event_store::GuardrailDecision` | `decisions` |
| AgentRequest | `agent-request.schema.json` | `event_store::GuardedEvent` | topic `arivien/events/guarded` |
| ToolInvocation | `tool-invocation.schema.json` | `harness::Observation` | `tool_calls` |
| ApprovalArtifact | `approval-artifact.schema.json` | `console::decide` | `approvals` |
| MemoryRecord | `memory-record.schema.json` | `rag::index::Chunk` | `chunks` |
| TraceSpan | `trace-span.schema.json` | `event_store::telemetry` | OpenTelemetry collector |

One Frigate object can become several events, at most one of each type in each area. The key is
`event_id:event_type`, and `event_id:event_type@zone` when the same person goes on into another area.

| Database | Volume | Tables | Who can reach it |
|---|---|---|---|
| `arivien.db` | `arivien-store` | `events`, `decisions`, `alerts`, `approvals`, `reminders`, `shacl_reports`, `tool_calls`; views `kg_nodes`, `kg_edges` | Normalizer, guardrails, harness, console, indexer, `arivien-store` |
| `raw.db` | `arivien-raw` | `raw_events`, `quarantine` | `arivien-normalizer`, `arivien-store` |
| `rag.db` | `rag-index` | `chunks`, `words`, `questions`, `meta` | `arivien-rag`, `arivien-rag-indexer`, `arivien-store` (to reset it) |

All use SQLite in WAL mode.

## 3.3 MQTT contract

| Topic | Written by | Read by | Content |
|---|---|---|---|
| `frigate/events` | Frigate | `arivien-normalizer` only | Raw Frigate message |
| `arivien/events/normalized` | `arivien-normalizer` | `arivien-guardrails` | `NormalizedEvent` |
| `arivien/events/guarded` | `arivien-guardrails` | `arivien-harness`, operator | `GuardedEvent` |
| `arivien/alerts/pending` | `arivien-harness` | operator, `arivien-notifier` | Alert that a person must decide |
| `arivien/alerts/notify` | `arivien-harness` | operator, `arivien-notifier` | Alert for information |
| `arivien/alerts/reminder` | `arivien-console` | operator, `arivien-notifier` | Pending alert without an answer |
| `arivien/status/phone` | `arivien-notifier` | operator, `arivien-console`, `arivien-settings` | `ok`, `off` or `failing` with the reason |
| `arivien/status/home` | `arivien-home` | `arivien-settings` | The same for Home Assistant |
| `arivien/status/waiting` | `arivien-console` | `arivien-home` | How many alerts wait |
| `arivien/settings/test` | `arivien-settings` | `arivien-notifier`, `arivien-home` | Send a test |

Every client has its own password, and `configs/mosquitto/acl` limits it to these
topics. So "only the normalizer reads `frigate/events`" is enforced by the broker.

| HTTP inside `arivien-core` | Asked by | Answer |
|---|---|---|
| `POST arivien-semantic-validator:8080/validate`, `/infer`, `/glossary/resolve` | Guardrails, harness | Report, facts, concept |
| `POST opa:8181/v1/data/arivien/...` | Harness, `arivien-rag` | Verdict |
| `POST arivien-rag:8080/query`, `/search` | Console, harness | Answer with sources |

Delivery is at least once: QoS 1, persistent sessions, and a message is confirmed only
after its result was queued. Repeated messages are recognised by their key.

## 3.4 Normalizer behavior

1. Every message updates a track: zones, best score, duration by Frigate's own clock.
2. Frigate is silent while somebody stands still, so a tick each second adds that time.
3. `semantics/events.yaml` is searched from the top. The first rule with the right
   label, zone class and duration gives the event type. Labels are resolved with the glossary, so
   `lorry` counts as `truck`. A zone inside its opening hours is not restricted.
4. Before the end of a track an event is sent only when it is certain: long enough
   and with a good score. A weak score waits for a better picture.
5. At the end, an object that caused no event is sent once with its best explanation,
   or as `insufficient_evidence` when it was too short. So every object leaves a record.
6. No message for `TRACK_TIMEOUT_S`: the track ends as `timed_out`. The silent time is
   not counted as presence.
7. Messages with `false_positive: true` remove the track.
8. A message that cannot be read is never guessed. It is counted and goes into the table
   `quarantine` with the reason, the newest 1000 of them. `make quarantine` shows the last 20.

## 3.5 Guardrail rule engine (five stages)

| Stage | Rule | If it fails |
|---|---|---|
| 1 Condition | `actionable_type`: the type is listed as actionable | suppress |
| 1 Condition | `emitted_status`: enough evidence | abstain |
| 1 Condition | `min_duration` for this type | suppress, or abstain when there was too little evidence |
| 1 Condition | `cooldown`: an alert of the same kind, camera and zone within `cooldown_s` | suppress |
| 1 Condition | `known_zone`: in no zone / in a zone missing from `zones.yaml` | suppress / hold |
| 2 Confidence | `min_score` for this type / no score | suppress / hold |
| 3 Privacy | `raw_payload` is removed, always | cannot fail |
| 4 Fail-closed | `rules_available`: semantics can be read | hold |
| 5 Shapes | `semantic_shapes`: the event fits ontology and shapes / validator does not answer after 3 tries | hold |
| 4 Fail-closed | `decision_stored`: the decision was saved | hold |

The order is suppress, abstain, hold: if one rule is certain that the event does not matter, the
others do not count. `abstain` means that too little was seen to judge at all.

| Tier | When | What happens |
|---|---|---|
| Record | suppress, hold, abstain | Stored with the reason. Held events are shown as a number on the screen |
| Warn | pass, and nothing asks for a person | `arivien/alerts/notify` |
| Restrict | pass, and the type is high-risk or something is unclear | `arivien/alerts/pending`: a person decides |

One detection alone never raises an alert: the shortest time is 5 seconds. **The cooldown has a
price:** when a second person enters by the same camera and zone within 30 seconds, there is one
alert and not two. Set `cooldown_s: 0` when each person must be reported. The files are read again for each event, so a file that breaks
while running leads to hold and not to old rules.

## 3.6 Harness design

```
guarded event ─▶ observation ─▶ planner ─▶ tool policy ─▶ tool ─┐
                     ▲                                          │
                     └──────────────── result ◀─────────────────┘
      budgets are checked around each step      finish ─▶ verification ─▶ routing
```

The plan names four sub-layers:

| Sub-layer of the plan | Here |
|---|---|
| Execution & Orchestration | `run`: loop, four budgets, a checkpoint in `tool_calls` after each step |
| Context & Trajectory Management | The planner gets one event and the results so far. Long results are cut in `tools::limit` |
| Interaction Surface & Execution Environment | Twelve named tools, run by the harness. No shell, no HTTP tool. Container without root and without internet |
| Constraints & Guardrails | `hook`: arguments, SHACL, OPA. Texts from documents are data and change no rule |

| Step | What it does | Where |
|---|---|---|
| Observation | Gives the agent the redacted event and earlier results, nothing else | `run`, `Planner::next` |
| Tools | Checks arguments, shapes and policy first, then runs the tool itself | `tools.rs`, `policy.rs`, `hook` in `lib.rs` |
| Feedback | Returns the result, or "denied" and "waits for approval" | `Observation` |
| Verification | The summary must name its event id. Budgets are checked | `run` |

| Component | Responsibility |
|---|---|
| Loop control | Ends after `HARNESS_MAX_STEPS` |
| Token, cost and time budgets | One limit each. When reached, the next action is not done |
| Context | Event and observations of this event only |
| Tool registry | `policies/policy.json`, arguments in `tools.rs` |
| Permissions | READ and WRITE run, EXECUTE waits, CRITICAL and unknown are denied |
| Execution | By the harness, never by the agent |
| Error handling | A failing agent or tool leads to an alert for a person |
| Verification | Source check of the summary |
| State | Store and broker. The harness keeps nothing in memory between events |
| Tracing | `trace_id`, log line, OTEL span, a row in `tool_calls` for each call |
| Routing | `pending` or `notify` |
| Failure attribution | `failures` names the layer: policy, semantics, agent, budget or tool |
| Entropy auditing | `unusual_order`: asked twice, looked after telling, told before looking, asked for a forbidden tool. For people who check the agent. It changes nothing in the alert |
| Intervention recording | "False alarm" is stored in the signed answer with what was overruled |
| Missing knowledge | `degraded_context` when a source did not answer |

A crash in the middle leaves the steps that were done. The broker sends the event again, and the run
starts from the beginning.

An alert goes to `pending` when the event type is high-risk, a budget is used up, the
agent failed, a tool was denied, an action waits for approval, the summary has no
source, OPA or the validator does not answer, tool calls were rejected too often, the policy was
written for another main version of the definitions (`semantic_version.rego`), or the text about the
picture has a word from `picture_words`. That text can add a person, never remove one.

**Planner.** The trait `Planner` has two forms. `PLANNER=mock`, the default, is a script and not an
intelligence: it looks up the history, other cameras and the picture, tries a plain notification, asks
for a person when that is rejected, and proposes a ticket for a serious event that came three times
before. `PLANNER=hermes` asks a local language model for each step:

- The three looks at the start are fixed. They cost no question to the model.
- The answer must fit a JSON schema that lists only the steps that are possible now: at most two
  extra looks, then tell somebody once, then finish. Nothing is offered twice.
- Each step still passes arguments, shapes and OPA. A serious event always waits for a person,
  whatever the model says.
- No answer, a wrong answer or a used-up budget leads to a person.
- The summary must name its event. **Nothing checks whether the rest of the sentence is true.** In
  the live run a small model wrote one wrong half-sentence, see [TEST_RESULTS.md](../TEST_RESULTS.md).

**Approval.** `arivien-console` shows waiting alerts and takes one answer for each. Caddy
checks the login, replaces the headers `X-Arivien-User` and `X-Arivien-Proxy`, and the
console refuses every request without the right proxy key. An answer also needs a header
that only the page can send, so another website cannot answer for a signed-in person.
**Tickets.** When the alert proposes one, the button "It is real, open ticket" appears. The console
checks the signed answer, the shapes and OPA, then stores the ticket with the name of the person.
A person who is in an area but breaks no rule is stored as `person_presence` after `min_duration_s`
(5 s), not only at the end. It never becomes an alert. If the visit turns into something with a name
of its own, such as `loitering`, the reports show that one instead. The stored duration is the one at
that moment, as for every event.

The kind of the area counts as it was when the event came in: the stored report of that check decides
when somebody has changed or removed the area since. Every other objection still stops the ticket
(`shapes_agree` in `crates/console/src/lib.rs`).
Tickets stay inside Arivien, and the same screen closes them.

**Phone.** `arivien-notifier` sends pending alerts, and information too with
`PHONE_FOR=all`. The message holds the kind of event. Zone, camera and duration are added
only with `PHONE_DETAILS=on`. When the gate refuses an alert, the phone gets "New alert"
without content. A message that cannot be sent is tried again, at most a minute apart, for
one day, and says how late it is. After `REMIND_AFTER_S` without an answer there is one
reminder.

## 3.7 Memory tiers table

| Tier | Holds | Where | Kept |
|---|---|---|---|
| Sensory | Current tracks | Memory of the normalizer | Until the object leaves |
| Working | Event and observations of one run | Harness, one event | Seconds |
| Episodic | Events, decisions, alerts | `arivien.db` | `RETAIN_DAYS`, 0 = for ever. Raw messages `RAW_RETAIN_DAYS`, 30 |
| Semantic | Cameras, zones, events and their links | `kg.rdf.ttl`, views `kg_nodes`, `kg_edges`; index for questions | Same rows. Index is built again |
| Procedural | How triage is done | `procedural_version` in `policies/policy.json`, in Git and in every alert | Git history |

## 3.8 Tooling layer table with risk levels

| Tool | Risk | Policy | State |
|---|---|---|---|
| `zone_history` | READ | runs | Works: same event type in this zone, last hours |
| `search_events` | READ | runs | Works: a question to `arivien-rag` |
| `search_history_summary` | READ | runs | Works: summary of days and weeks |
| `ask_site_docs` | READ | runs | Works: site documents |
| `send_notification` | WRITE | runs, but SHACL refuses it for high-risk events | Works: the alert becomes information |
| `request_human_review` | WRITE | runs | Works: the alert waits for a person |
| `related_events` | READ | runs | Works: what other cameras of the site saw at about the same time |
| `redacted_snapshot` | READ | runs | Works: makes the blurred picture, and a sentence when a vision model is connected |
| `annotate_event` | WRITE | runs | Works: a note of at most 240 characters in the audit row |
| `create_ticket` | EXECUTE | waits for approval | Works: the screen opens it after a person agreed |
| `unlock_door` | CRITICAL | denied | Exists to prove the denial |
| `delete_recording` | CRITICAL | denied | Exists to prove the denial |
| anything else | unknown | denied | No shell, HTTP or Frigate admin tool exists |

`policies/rego/` holds the same rules for OPA and reads the same JSON file.
`make policy-check` tests them. The service `opa` answers for every tool call, and the harness also
reads the file itself. The stricter answer counts.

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
- `glossary.ttl` (SKOS) joins words, `ontology.owl.ttl` (OWL) says what kinds exist and what cannot be
  true together, `kg.rdf.ttl` (RDF) says where each camera and zone is. See 3.16.
- `arivien-kg` (graph service) and `arivien-vector` (vector database): **later**, profile
  `knowledge`. Reasons: [ledger](00-coverage.md#kp-2-ontology-and-graph).

## 3.10 Failure modes & resilience

| Failure | What happens | What you see |
|---|---|---|
| Normalizer down | Broker keeps `frigate/events`. After the start they are handled | Unhealthy, `ServiceDown` |
| Guardrails down | Events are stored and wait in the broker. **No alert goes out** | Unhealthy, `ServiceDown` |
| Harness down | Guarded events wait in the broker | Unhealthy, `ServiceDown` |
| Broker down | Services reconnect each second. Frigate events of that time are lost | All unhealthy |
| Semantics file broken while running | Guardrails hold events. Running tracks keep the old definitions | `EventsHeld` |
| Semantics file broken at the start | Normalizer does not start | Unhealthy, message in the log |
| Validator down | Guardrails hold new events after 3 tries. No tool runs | `EventsHeld`, notice on the screen |
| OPA down | No tool runs, every alert goes to a person, questions are refused | `policy_unavailable` in the alert |
| `arivien-rag` or indexer down | Alerts work, without earlier events as sources. No questions | Unhealthy, `RagIndexOld` |
| Policy file broken | No tool runs, every alert goes to a person | `policy_unavailable` in the alert |
| Disk full | Decision cannot be stored: hold | `arivien_store_errors_total`, `EventsHeld` |
| Agent hangs or loops | Step and time budgets | `budget_exhausted` in the alert |
| Language model away or slow | Its call ends with the time budget, and a person gets the alert | `agent_failed` or `budget_exhausted` in the alert |
| Redactor or Frigate gives no picture | The alert goes out without one. A picture that was not blurred is never shown | "No picture" on the screen |
| Cloud away | Alerts wait in the broker and are sent later. The site works on | `arivien_cloud_total{result="failed"}` |
| Internet or phone service down | Messages wait in the broker and are tried again. The screen says so | `PhoneMessagesFail`, notice on the screen |
| Approval screen down | Phone messages still go out, no reminders | Unhealthy, `ServiceDown` |
| Computer restarts | All data is on volumes, containers restart | |

A held event is stored with its reason. It gets no alert by itself. The screen says how many there are.
The broker keeps waiting messages up to 100,000 and 14 days.

## 3.11 Observability & metrics list

Every counter is there with 0 from the start of its service. Without that, Prometheus would see no increase
for the first event, and the first failure would cause no warning.

The names of the plan:

| Metric | Service | Counts |
|---|---|---|
| `events_received_total`, `events_normalized_total`, `events_quarantined_total` | normalizer | Messages of Frigate, events, unreadable messages |
| `guardrail_passed_total`, `guardrail_suppressed_total`, `guardrail_held_total`, `guardrail_abstain_total` | guardrails | Decisions |
| `agent_invocations_total`, `agent_budget_exhausted_total` | harness | Runs, runs that reached a limit |
| `agent_tokens_total`, `agent_cost_usd_total` | harness | Use of a model |
| `agent_failures_total{layer}`, `agent_unusual_order_total` | harness | See 3.6 |
| `tool_invocations_total{risk_level}`, `policy_denials_total` | harness | Tool calls, forbidden ones |
| `vlm_latency_ms` | redactor | Histogram. Only when a vision model is connected |
| `human_approval_pending` | console | Alerts that wait now |
| `human_approval_timeout_total`, `human_interventions_total` | console | Reminders after `REMIND_AFTER_S`, false alarms |

More of our own:

| Metric | Labels |
|---|---|
| `arivien_events_total` | `result`: emitted, insufficient_evidence, duplicate, malformed, not_sent |
| `arivien_decisions_total` | `decision`: pass, suppress, hold, abstain, malformed |
| `arivien_alerts_total` | `topic`: pending, notify, malformed |
| `arivien_agent_steps_total` | `planner` |
| `arivien_budget_exhausted_total` | `planner` |
| `arivien_store_errors_total` | `service` |
| `arivien_phone_total` | `result`: sent, failed, off, given_up |
| `arivien_reminders_total` | `service` |
| `arivien_tool_calls_total` | `outcome`: ran, rejected, denied, failed, waits_for_approval |
| `shacl_validations_total` | `conforms`: true, false, error |
| `shacl_validation_latency_ms` | histogram |
| `rag_*` | see [06-rag.md](06-rag.md#11-failure-modes-and-operations) |
| `arivien_answers_total` | `status`: HTTP status of each answer |
| `arivien_trace_calls_total`, `arivien_trace_duration_milliseconds_*` | From the spans, made by the collector |

- **Logs:** one JSON object per line, with `trace_id`.
- **Traces:** spans `normalize`, `guard` and `triage` under the same trace id, sent with
  OTLP over HTTP when `OTEL_EXPORTER_OTLP_ENDPOINT` is set.
- **Prometheus alerts:** `ServiceDown`, `EventsHeld`, `HeldAndNothingSuppressed`,
  `MessagesQuarantined`, `AgentLayerFails`, `ApprovalsNotAnswered`, `AgentBudgetUsedUp`,
  `PhoneMessagesFail`, `ShapesRefuseAlerts`, `ValidatorSlow`, `RagIndexOld`,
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
| 15 | A weak score is refused by the shapes, stored and counted | `make acceptance` |
| 16 | A rejected tool call is corrected by the agent, and both calls are stored | `make acceptance` |
| 17 | An event cannot be authorized and unauthorized. A camera in a zone is in its site | `make acceptance`, `make shacl-check` |
| 18 | One command shows the way from word to action | `make trace`, `make acceptance` |
| 19 | "person in the loading bay after midnight" gives the event as source, and the way | `make acceptance` |
| 20 | "did anyone steal a bike at 3am last Tuesday" gives no invented answer | `make acceptance`, `make rag-eval` |
| 21 | Another site, names and raw data are refused and are not in the index | `make acceptance`, `make test` |
| 22 | OPA or validator down: nothing is allowed | `make acceptance` |
| 23 | Recall, citations and abstention above their limits | `make rag-eval` |
| 24 | The picture of an alert is blurred, and number plates are removed from its description | `make acceptance` |
| 25 | An alert shows what another camera saw at the same time | `make acceptance` |
| 26 | A ticket is opened only after a person agreed, and names that person | `make acceptance` |
| 27 | The cloud gets the alert over mTLS, without place, camera and description | `make acceptance` |
| 28 | A language model cannot approve, invent a tool or run on for ever | `make test` |
| 29 | A message nobody can read is kept with its reason and counted | `make acceptance` |
| 30 | Too short to judge: abstain. A second alert at the same place within 30 s: one alert | `make acceptance`, `make test-golden` |
| 31 | The alert says which layer failed. OPA knows the versions its rules were written for | `make acceptance`, `make policy-check` |
| 32 | The fingerprint in the log is the one of exactly what left the site | `make acceptance` |
| 33 | What each service writes fits its JSON schema | `make test` |

The results of the last run are in [TEST_RESULTS.md](../TEST_RESULTS.md).

## 3.13 Docker service inventory

| Service | Image | Profile | Networks | Volumes | Healthcheck | Memory limit |
|---|---|---|---|---|---|---|
| `mosquitto` | `eclipse-mosquitto:2.0.23` | core, dev | edge, core | `mqtt-data` | Signs in and reads `$SYS` | 128 MB |
| `arivien-normalizer` | `arivien/normalizer` | core | core, obs | `arivien-store`, `arivien-raw` | Process runs and heard the broker within a minute | 128 MB |
| `arivien-semantic-validator` | `arivien/semantic-validator` | core | core, obs | | Answers `/health` | 128 MB |
| `opa` | `openpolicyagent/opa:1.23.3-static` | core | core | | Answers `/health` | 128 MB |
| `arivien-rag` | `arivien/rag` | core | core, obs | `rag-index` | Index younger than 3 minutes | 512 MB |
| `arivien-rag-indexer` | `arivien/rag` | core | obs | `arivien-store`, `rag-index` | Process runs and finished a round | 512 MB |
| `arivien-guardrails` | `arivien/guardrails` | core | core, obs | `arivien-store` | same | 128 MB |
| `arivien-harness` | `arivien/harness` | core | core, obs | `arivien-store` | same | 128 MB |
| `arivien-console` | `arivien/console` | core | core, front, obs | `arivien-store` | same | 128 MB |
| `arivien-settings` | `arivien/settings` | core | core, front, pictures, find, obs | `arivien-settings`, `arivien-semantics`, `arivien-frigate`, `arivien-phone`, `arivien-home` | Answers `/health` | 128 MB |
| `arivien-finder` | `arivien/settings` | core | find, lan | | Answers `/health` | 64 MB |
| `arivien-home` | `arivien/home` | core | core, obs, lan | `arivien-home`, read-only | Process runs and heard the broker within a minute | 64 MB |
| `arivien-notifier` | `arivien/notifier` | core | core, obs, cloud-egress | `arivien-phone`, read-only | same | 128 MB |
| `arivien-redactor` | `arivien/redactor` | core | core, pictures, obs | `arivien-pictures` | Answers `/health` | 256 MB |
| `arivien-model` | `caddy:2.11.9` | agent | core, edge | | Answers `/health` | 128 MB |
| `arivien-gateway` | `arivien/gateway` | cloud-gateway | core, obs, cloud-egress | | Process runs and heard the broker within a minute | 128 MB |
| `arivien-store` | `arivien/normalizer` | core | none | `arivien-store`, `arivien-raw`, `rag-index`, `backup` | Database answers, last backup worked | 128 MB |
| `frigate` | `frigate:0.18.4` | frigate | edge, pictures | `frigate-config`, `frigate-media`, `arivien-frigate` | API version | `FRIGATE_MEMORY`, 4 GB |
| `otel-collector` | `opentelemetry-collector-contrib:0.167.0` | obs | obs | | Config check only | 256 MB |
| `prometheus` | `prometheus:v3.17.0` | obs | obs | `prometheus-data` | `promtool check healthy` | 1 GB |
| `grafana` | `grafana:13.4.1` | obs | obs | `grafana-data` | API health | 768 MB |
| `caddy` | `caddy:2.11.9` | core | edge, front, obs | | Admin API | 128 MB |
| `mock-camera` | `eclipse-mosquitto:2.0.23` | dev | core | | Process | 128 MB |
| `home-stub` | `eclipse-mosquitto:2.0.23` | dev | lan | | Process | 128 MB |
| `phone-stub` | `eclipse-mosquitto:2.0.23` | dev | cloud-egress | | Process | 128 MB |
| `site-stub` | `caddy:2.11.9` | dev | core, pictures, cloud-egress | | Answers `/api/version` | 128 MB |
| `mosquitto-sub` | `eclipse-mosquitto:2.0.23` | dev | core | | Process | 128 MB |

All images are pinned by digest. All services except Frigate run without root, with a
read-only file system, no Linux capabilities (Caddy: one) and rotated logs.
Measured with no load: all Arivien services together use less than 40 MB. Frigate needs `shm_size`, see
[04-local-setup.md](04-local-setup.md).

A language model is not in the Compose file: it runs in its own server, and `arivien-model` is the only
way to it. Left out for now: `arivien-kg` and `arivien-vector` (profile `knowledge`), and a profile `edge`.
The plan also names the volumes `opa-bundle`, `semantics-data` and `shacl-data`. Here `policies` is
mounted read-only. The services read their meaning from the volume `arivien-semantics`, which
`arivien-settings` makes from the folder `semantics` and the settings of the customer. See
[7.9](07-settings.md#79-how-a-change-is-applied).

## 3.14 Secrets and config inventory

| File | Used by | In Git |
|---|---|---|
| `secrets/arivien-normalizer`, `-guardrails`, `-harness`, `-console`, `-notifier`, `-settings`, `-home`, `-gateway` | That service, for MQTT | no |
| `secrets/console_proxy_key` | Caddy, console and settings | no |
| `secrets/approval_key` | Signature of answers. Keep a copy: without it old answers cannot be checked | no |
| `secrets/model_key` | `arivien-model` and the model server | no |
| `ca.crt`, `site.crt`, `site.key` in `CLOUD_DIR` | `arivien-gateway`, for mTLS | no |
| `secrets/phone.json` | Topic or token for phone messages | no |
| `secrets/frigate`, `secrets/operator`, `secrets/mock-camera` | Frigate, people, tests | no |
| `secrets/mosquitto_users` | Broker, hashed passwords | no |
| `certs/ca.crt` | Lets a browser trust this site. Not secret, offered on the login page | no |
| `secrets/caddy_admin` | First password of `admin`. Does not count any more after somebody chose another | no |
| `secrets/frigate_proxy_key` | Caddy and Frigate | no |
| Volume `arivien-settings` | Users (PBKDF2), cameras with passwords, history of settings | no |
| `secrets/grafana_admin` | Grafana administrator | no |
| `certs/server.crt`, `certs/server.key` | Broker port 8883, Caddy | no |
| `.env` | Settings without secrets | no, example is |
| `semantics/`, `policies/`, `configs/`, `site-docs/` | Mounted read-only | yes |

## 3.15 Golden-set regression design

`tests/golden-set/events.jsonl` (18 cases by hand) and `generated.jsonl` (182 cases, written by
`generate.py`) have one case per line: a name, the Frigate messages, and
the expected event type, decision and approval. The test runs them through the real
normalizer, guardrails and harness, and shows each case that differs. All cases are
synthetic.

Add a case whenever a customer reports a wrong or missing alert: take the messages from
`raw.db`, **remove names, plates and picture data**, set what should have happened, run
`make test-golden`, then change the semantics and raise their version.

## 3.16 Semantic validation pipeline

**What it is.** Before the agent sees an event, and before a tool runs, a service checks that the
data makes sense: the words are known, the kinds fit together, and the shapes are kept.

```mermaid
flowchart LR
  w["label: lorry"] -->|"SKOS glossary"| c["concept Truck"]
  c -->|"OWL ontology"| k["kind: Vehicle"]
  k -->|"RDF site graph"| g["event in loading_dock,<br/>in site main"]
  g -->|"SHACL shapes"| r{"report"}
  r -->|"conforms"| n["goes on"]
  r -->|"does not conform,<br/>or no answer"| h["hold"]
```

| Step | File | Standard |
|---|---|---|
| Words | `semantics/glossary.ttl` | SKOS |
| Kinds and what excludes what | `semantics/ontology.owl.ttl` | OWL 2, part of the RL rules |
| Cameras, zones, site | `semantics/kg.rdf.ttl`, with conclusions in `kg.inferred.ttl` | RDF |
| Rules for data | `policies/shacl/guardrails.shacl.ttl` | SHACL Core, a part |

**Minimal example.** `make shacl-check` checks 25 small messages and prints what was refused and why.

**Production variant.** One validator per site. A new zone needs a line in three files, see
[04-local-setup.md](04-local-setup.md#48-semantics-and-policies). At the start the validator compares
them and stops when they disagree.

**Pitfalls.**

- Our own engine knows only a part of SHACL. A shape with an unknown constraint stops the service.
- A message may not add facts about known zones or kinds. It would be refused.
- **Failure is closed:** three tries, then the event is held. The screen shows how many.

**Speed.** The limit is 5 ms for each check. Measured on the development computer with 25
cases: 0.35 to 0.38 ms on average, 2.9 ms at most. Alert `ValidatorSlow` watches it.

**How to test it.** `make shacl-check`, `make acceptance`.
**Code:** `crates/semantic-validator/`, `crates/event-store/src/gates.rs`.

## 3.17 Pre-Tool-Use hook

**What it is.** A check before every tool call of the agent. The agent gets the reason of a
rejection and may correct itself, a limited number of times.

```mermaid
sequenceDiagram
  participant A as agent
  participant H as hook
  participant V as validator (SHACL)
  participant O as OPA
  A->>H: send_notification
  H->>H: arguments right?
  H->>V: does it make sense?
  V-->>H: no: high-risk event needs an approval
  H-->>A: rejected, with the reason
  A->>H: request_human_review
  H->>V: does it make sense?
  V-->>H: yes
  H->>O: is it allowed?
  O-->>H: allow
  H-->>A: done
```

| Result | When | Then |
|---|---|---|
| `ran` | All three agree | The agent gets the result, at most 4000 characters |
| `rejected` | Wrong arguments, or the shapes say no | The agent may try something else. After 2 rejections a person decides |
| `denied` | CRITICAL or unknown | A person decides |
| `waits_for_approval` | EXECUTE | Named in the alert, not done |
| `failed` | The tool itself failed | A person decides |

**Minimal example.** `make smoke` prints an alert. Its `observations` hold a rejected
`send_notification` and the `request_human_review` after it.
**Production variant:** the same. A real model will be rejected more often: watch
`arivien_tool_calls_total{outcome="rejected"}`.
**Pitfall:** when validator or OPA is down, no tool runs and more alerts wait for a person.
**Test:** `crates/harness/tests/harness.rs`, `make acceptance`. **Code:** `hook` in
`crates/harness/src/lib.rs`.

## 3.18 SHACL shape catalogue

| Shape | Says | Strengthens |
|---|---|---|
| `UnauthorizedPresenceShape` | Such an event has a zone and a score of 0.5 or more | `known_zone`, `min_score` in 3.5 |
| `HighRiskApprovalShape` | An alert about a high-risk event asks for a person | Routing in 3.6 |
| `LifecycleShape` | The state of an event is one of the known ones | Type in Rust |
| `PiiRedactionShape` | What the agent gets has no raw message | Stage 3 in 3.5 |
| `CameraZoneShape` | A camera hangs in one zone at most | New |
| `ZoneOverlapShape` | Zones that are separate do not overlap | New |
| `NotificationGateShape` | No plain notification about a high-risk event | Hook in 3.17 |

The rules in Rust stay. The shapes are a second, independent check in a language that a customer's
auditor can read.

## 3.19 RAG plane design

Two services and one index: `arivien-rag-indexer` reads events and documents, `arivien-rag` answers.
`arivien-rag` cannot open the event store, so a mistake in it cannot show more than the index holds.
Everything else is in [06-rag.md](06-rag.md).

## 3.20 Retrieval contracts and budgets

```rust
RagQuery    { text, filters: { camera, zone, time_range, label, site }, budget? }
RagAnswer   { answer, citations: [RagCitation], route, abstained, reason, budget_used }
RagCitation { kind: event | clip | document | summary, ref_id, snippet, score }
RagBudget   { top_k: 5, max_rerank: 30, max_context_tokens: 1200, max_loops: 2 }
```

The numbers are in `semantics/rag/retrievers.yaml`. A request can only make them smaller. A question
has at most 300 characters. `clip` is the description of a blurred
picture, when a vision model wrote one.

## 3.21 Evaluation methodology and current numbers

| Part | Set | Command | Current |
|---|---|---|---|
| Guardrails and routing | 200 cases | `make test-golden` | 200 right |
| Blurring | 42 public photos with 154 faces | by hand, see [TEST_RESULTS.md](../TEST_RESULTS.md) | 0 faces found afterwards |
| Shapes | 36 cases | `make shacl-check` | 36 right |
| Shapes, compared with pyshacl and owlrl | 300 random cases | `cargo test -p semantic-validator` | 300 right |
| Policies | 14 tests | `make policy-check` | 14 pass |
| Harness: budgets, hook, tools | in Rust | `make test` | pass |
| Questions | 55 questions | `make rag-eval` | recall 1.00, precision 1.00, citations 1.00, abstention 1.00. We wrote these questions ourselves |

All sets are invented by the developers. They find mistakes after a change, and say nothing about
accuracy on a real site. Method for questions: [06-rag.md](06-rag.md#9-evaluation).

## 3.22 Failure modes for RAG

See [06-rag.md, chapter 11](06-rag.md#11-failure-modes-and-operations). In short: without index, OPA or
service there is no answer, never a guess, and alerts keep working.

## 3.23 Pictures

`arivien-redactor` is the only service that gets pictures from Frigate. For each alert it fetches one,
blurs it and keeps the blurred copy for `PICTURES_KEEP_DAYS`. The original is never stored.

1. The whole picture becomes large squares, 24 across. No face detector is asked, because a detector
   can miss a face.
2. Inside the box that Frigate found, the squares are smaller: a person's body 30 from head to
   foot, a vehicle 16. The upper part of a person keeps the large squares. Without a box
   everything keeps them.
3. A vision model gets the blurred picture only. From its sentence digits are removed, it is cut
   at 200 characters, and it is dropped when it only says that the picture is not clear.

The squares are a compromise. With twice as many on the body, a face detector found a face again in
5 of 61 pictures, so the coarse form stays, although a small vision model cannot read it.

On the screen an alert shows its blurred picture. The button "Show clear picture" and the live view
show the pictures of Frigate, which are **not blurred**. Both need a login. Who looked is not recorded.
