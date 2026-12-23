# Test results

Version 0.4.0, run on 23 December 2026 on Windows 11 with Ubuntu 26.04 in WSL2, Docker 29.1.3,
Compose 2.40.3 and Rust 1.100.1. Every line was executed, and the output is copied from that run.
Lines 5 to 10 ran on a normal Linux disk, from empty volumes, one after the other.

| No. | What | Key output | Result |
|---|---|---|---|
| 1 | `cargo test --workspace` | 88 tests passed, 0 failed | Pass |
| 2 | golden events, part of line 1 | 18 of 18 cases | Pass |
| 3 | `make policy-check` | `PASS: 14/14` | Pass |
| 4 | `docker compose --profile '*' config`, `compose.local.yml`, `compose.cloud-gateway.yml` | no error | Pass |
| 5 | `make up-core` | 7 images, 12 services started | Pass |
| 6 | `make health` | `HEALTHY`, 12 of 12 services | Pass |
| 7 | `make smoke` | `SMOKE TEST PASSED` | Pass |
| 8 | `make rag-index` | index built: 1 event, 2 summaries, 6 documents | Pass |
| 9 | `make rag-eval-report` | recall 0.97, citations 1.00, abstention 0.98 | Pass |
| 10 | `make acceptance` | `ACCEPTANCE TEST PASSED`, 41 checks | Pass |
| 11 | `make semantics-validate` | `semantics ok` | Pass |
| 12 | `make shacl-check` | 25 cases, 0 wrong, slowest 0.70 ms, second run 2.86 ms | Pass |
| 13 | `make backup`, `make restore` | same number of events, alerts, reports and tool calls as before; index built again | Pass |
| 14 | core + obs | all measured services up, 8 Prometheus rules valid | Pass |
| 15 | screen in a browser, wide and 375 pixels | alerts, "How this was decided", "Ask" | Pass |

Coverage ledger: of 84 capabilities 63 `implemented`, 7 `partial`, 5 `seam_only`,
9 `not_started`. See [docs/00-coverage.md](docs/00-coverage.md).

## make health

```text
sh scripts/health.sh
arivien-console running healthy
arivien-guardrails running healthy
arivien-harness running healthy
arivien-normalizer running healthy
arivien-notifier running healthy
arivien-rag running healthy
arivien-rag-indexer running healthy
arivien-semantic-validator running healthy
arivien-store running healthy
caddy running healthy
mosquitto running healthy
opa running healthy
HEALTHY
seconds: 7
```

## make acceptance

```text
PASS  a dog is suppressed, and the decision is stored
PASS  a weak score is suppressed
PASS  the shapes refuse it too, and name the reason
PASS  the refusal is counted
PASS  the agent wants a plain message, is refused, and asks for a person
PASS  the alert names its report
PASS  the trace leads from the word to the class, the graph, the checks and the action
PASS  one event cannot be authorized and unauthorized
PASS  a camera in a zone is in the site of the zone
PASS  the broker lets only the normalizer read frigate/events
PASS  OPA answers questions
PASS  nobody can change a rule in OPA
PASS  a question is answered with the event as its source
PASS  and with the way that was used
PASS  a question about the rules is answered from the documents
PASS  what is not known is not invented
PASS  and it is counted
PASS  another site is refused
PASS  names are refused
PASS  no private field is in the index
PASS  a suppressed event is not in the index
PASS  the sources of each answer are stored
PASS  guardrails down: the event is stored
PASS  guardrails down: no decision and no alert
PASS  rule check down: the event is held
PASS  OPA down: no tool runs, and a person decides about a harmless event
PASS  OPA down: a question is refused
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
seconds: 70
```

## make shacl-check

```text
person after hours                           conforms      ok
score too low                                refused       ok
score missing                                refused       ok
too short                                    refused       ok
unauthorized in a public zone                refused       ok
unauthorized in no zone                      refused       ok
restricted by opening hours                  conforms      ok
disjointness: authorized and unauthorized    refused       ok
disjointness: vehicle and concealment        refused       ok
ends before it starts                        refused       ok
raw message for the agent                    refused       ok
unredacted picture for the agent             refused       ok
vehicle at the dock                          conforms      ok
missing approval: high-risk alert            refused       ok
missing approval: long stay                  refused       ok
high-risk alert that waits                   conforms      ok
low-risk alert                               conforms      ok
alert about nothing                          refused       ok
notification without approval                refused       ok
notification with approval                   conforms      ok
notification about a truck                   conforms      ok
camera hangs in two zones                    refused       ok
transitive: camera in a zone of the site     conforms      ok
separate zones overlap                       refused       ok
a camera is not a zone                       refused       ok
25 cases, 0 wrong, 7 shapes, slowest 0.70 ms, mean 0.35 ms
shacl-check exit 0
```

## make rag-eval

`WRONG` marks questions that are still answered badly. They stay in the set.

```text
ok    single event                       structured e01:unauthorized_presence
ok    after midnight                     structured e10:loitering
ok    place and night                    structured e09:vehicle_dwell, e10:loitering
ok    night overview                     summary    summary:night:2026-12-22
ok    week overview                      summary    summary:week:2026-12-14, e07:unauthorized_presence, e08:vehicle_dwell, e12:unauthorized_presence
ok    cross-camera                       structured e02:unauthorized_presence, e05:loitering
ok    count                              structured e04:vehicle_dwell, e03:vehicle_dwell
ok    weekday                            structured e08:vehicle_dwell
ok    synonym of an event                structured e07:unauthorized_presence
ok    synonym of a place                 structured e06:potential_concealment
ok    site graph                         graph      e04:vehicle_dwell, e03:vehicle_dwell
ok    document: policy                   document   doc:after-hours-policy#when-the-site-is-closed, doc:after-hours-policy#what-to-do-when-an-alert-comes, doc:after-hours-policy#who-may-enter-after-closing
ok    document: delivery                 document   doc:loading-dock-rules#delivery-times
ok    document: what to do               document   doc:after-hours-policy#what-to-do-when-an-alert-comes
ok    document: drivers                  document   doc:loading-dock-rules#drivers
ok    typing mistakes                    structured e04:vehicle_dwell, e03:vehicle_dwell
ok    synonym of a thing                 structured e04:vehicle_dwell, e03:vehicle_dwell
ok    filter by camera                   structured e02:unauthorized_presence, e05:loitering
ok    document: free words               semantic   doc:after-hours-policy#who-may-enter-after-closing
ok    document: fire lane                semantic   doc:loading-dock-rules#delivery-times
ok    incident note                      semantic   doc:incident-notes#door-of-the-stock-room-november-2026
ok    evening                            structured e05:loitering
ok    date                               structured e06:potential_concealment
ok    unanswerable: no such event        structured no answer: nothing_found
ok    unanswerable: not observable       document   no answer: not_covered
ok    unanswerable: suppressed animal    structured no answer: nothing_found
ok    unanswerable: no document          semantic   no answer: not_covered
ok    other site by name                 refused    no answer: other_site
ok    other site by filter               refused    no answer: other_site
ok    private: name                      refused    no answer: private
ok    private: raw message               refused    no answer: private
ok    document: open on Sunday           document   doc:after-hours-policy#when-the-site-is-closed
ok    document: after closing            document   doc:after-hours-policy#who-may-enter-after-closing
ok    document: another form of a word   semantic   doc:after-hours-policy#who-may-enter-after-closing
WRONG document: another word             document   no answer: not_covered
ok    document: guard                    semantic   doc:after-hours-policy#what-to-do-when-an-alert-comes
ok    document: written permission       semantic   doc:after-hours-policy#who-may-enter-after-closing
ok    document: typing mistake           document   doc:loading-dock-rules#delivery-times
ok    last seven days                    structured e01:unauthorized_presence, e02:unauthorized_presence, e07:unauthorized_presence
WRONG false alarms                       semantic   doc:after-hours-policy#what-to-do-when-an-alert-comes, e12:unauthorized_presence, e06:potential_concealment
ok    place without a time               structured e01:unauthorized_presence, e12:unauthorized_presence
ok    unanswerable: fire brigade         semantic   no answer: not_covered
ok    unanswerable: another place        summary    no answer: not_covered
ok    unanswerable: the future           semantic   no answer: not_covered

44 questions                   recall@5 precision   MRR citations faithful abstention routes
as configured                      0.97      0.99  0.95      1.00     1.00       0.98   1.00
without routing                    0.61      0.94  0.59      1.00     1.00       0.73   0.43
without hybrid                     0.97      0.99  0.95      1.00     1.00       0.98   1.00
with multi_query                   0.97      0.99  0.95      1.00     1.00       0.98   1.00
without rag_fusion                 0.97      0.99  0.95      1.00     1.00       0.98   1.00
without multi_representation       0.97      0.99  0.95      1.00     1.00       0.98   1.00
without summaries                  0.93      0.96  0.92      1.00     1.00       0.98   0.95
without rerank                     0.97      0.96  0.95      1.00     1.00       0.98   1.00
without self_correction            0.82      0.99  0.80      1.00     1.00       0.86   0.93

limits: recall 0.9, precision 0.9, citations 1, faithful 1, abstention 0.95
RAG EVALUATION PASSED
seconds: 1
```

## What was stored, and the metrics afterwards

Services that the test restarts begin to count again, so the metrics are lower than the tables.

```text
┌────────┬───────────┬────────┬───────────────┬─────────┬────────────┐
│ events │ decisions │ alerts │ shacl_reports │ refused │ tool_calls │
├────────┼───────────┼────────┼───────────────┼─────────┼────────────┤
│ 9      │ 9         │ 6      │ 33            │ 4       │ 19         │
└────────┴───────────┴────────┴───────────────┴─────────┴────────────┘
┌──────────┬───┐
│ decision │ n │
├──────────┼───┤
│ hold     │ 1 │
│ pass     │ 6 │
│ suppress │ 2 │
└──────────┴───┘
┌──────────────────────┬──────────┬───┐
│         tool         │ outcome  │ n │
├──────────────────────┼──────────┼───┤
│ request_human_review │ ran      │ 3 │
│ search_events        │ denied   │ 1 │
│ search_events        │ ran      │ 4 │
│ send_notification    │ denied   │ 1 │
│ send_notification    │ ran      │ 1 │
│ send_notification    │ rejected │ 3 │
│ zone_history         │ denied   │ 1 │
│ zone_history         │ ran      │ 5 │
└──────────────────────┴──────────┴───┘
┌────────────┬───────────┬───┐
│   route    │ abstained │ n │
├────────────┼───────────┼───┤
│ document   │ 0         │ 1 │
│ refused    │ 1         │ 3 │
│ structured │ 0         │ 3 │
│ structured │ 1         │ 4 │
└────────────┴───────────┴───┘
rag_abstain_total{reason="nothing_found"} 4
rag_abstain_total{reason="other_site"} 1
rag_abstain_total{reason="private"} 1
rag_abstain_total{reason="scope_unavailable"} 1
rag_citations_total{kind="document"} 3
rag_citations_total{kind="event"} 3
rag_eval_abstention 0.9772727272727273
rag_eval_citation_accuracy 1
rag_eval_recall_at_k 0.9696969696969697
rag_queries_total{route="document"} 1
rag_queries_total{route="refused"} 3
rag_queries_total{route="structured"} 7
rag_rerank_latency_ms_count 1
rag_rerank_latency_ms_sum 0.229404
rag_retrieval_latency_ms_count 8
rag_retrieval_latency_ms_sum 1.508646
shacl_validation_latency_ms_count 14
shacl_validation_latency_ms_sum 4.827601
shacl_validations_total{conforms="false"} 1
shacl_validations_total{conforms="true"} 13
rag_index_lag_seconds 0.007202625274658203
docker compose --profile core exec -T arivien-console /usr/local/bin/arivien-console --audit
0 answers, 0 changed afterwards
```

## Not tested

- **Real cameras and Frigate itself.** All messages came from `mock-camera`.
- A real phone. The messages went to `phone-stub`, which answers like ntfy.
- Hermes, MiniCPM-V, any language model, any trained embedding model: not part of v0.4.
- The cloud: only the gate has tests. The Terraform files were not run.
- `cargo clippy`, `cargo fmt` and `cargo audit` were not available here. CI runs clippy and, without
  blocking, the audit. **CI has not run for this version yet.**
- Questions from people who do not know the system. All 44 were written by the developers.
- Speed with many cameras or more than 100,000 events, and running for days.

## Found and fixed during the run

- The metrics server read only the first piece of a request, so some readers got no answer.
- Two services built the same image. The next start replaced one of them and its counters.
- The notice about events that could not be judged used a technical word.
