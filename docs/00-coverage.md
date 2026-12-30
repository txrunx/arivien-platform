# Coverage & Gap Ledger

**This file covers** every capability that the plan for Arivien asks for, and says honestly what
is built. **It does not cover** how things work: see [03-system-design.md](03-system-design.md)
and [06-rag.md](06-rag.md).

Contents: [How to read](#how-to-read-this-file) · [Counts](#summary-counts-by-layer) · [L0 Scope and policy](#l0-scope-and-policy) · [L1 Normalization](#l1-normalization) · [KP-1 Semantic layer](#kp-1-semantic-layer) · [KP-2 Ontology and graph](#kp-2-ontology-and-graph) · [L2 Guardrails](#l2-guardrails) · [L3 Agent and harness](#l3-agent-and-harness) · [XC-1 Memory](#xc-1-memory) · [XC-2 Tooling](#xc-2-tooling) · [XC-3 RAG plane](#xc-3-rag-plane) · [Semantic shell](#semantic-shell) · [L4 Data, security, observability](#l4-data-security-observability) · [PS Production system](#ps-production-system) · [UI Settings and daily use](#ui-settings-and-daily-use) · [Deferred](#known-deferred-items) · [Changes](#change-log-of-ledger-updates)

## How to read this file

| Status | Meaning |
|---|---|
| `implemented` | Works, and the test or command under Evidence shows it |
| `partial` | Works in a smaller form than asked. The row says what is missing |
| `seam_only` | The place in the code is there, the function is not |
| `not_started` | Nothing is there, and it is still wanted |
| `deferred` | Left out on purpose for now. The row says why, and what would change that |

**Update rule:** who changes a capability changes its row in the same commit. A row may say
`implemented` only when a test or command shows it.

## Summary counts by layer

| Layer | implemented | partial | seam_only | not_started | deferred |
|---|---|---|---|---|---|
| [L0 Scope and policy](#l0-scope-and-policy) | 3 | 0 | 0 | 0 | 0 |
| [L1 Normalization](#l1-normalization) | 7 | 2 | 0 | 0 | 1 |
| [KP-1 Semantic layer](#kp-1-semantic-layer) | 4 | 0 | 0 | 0 | 1 |
| [KP-2 Ontology and graph](#kp-2-ontology-and-graph) | 4 | 1 | 0 | 0 | 1 |
| [L2 Guardrails](#l2-guardrails) | 9 | 0 | 0 | 0 | 1 |
| [L3 Agent and harness](#l3-agent-and-harness) | 10 | 6 | 0 | 0 | 3 |
| [XC-1 Memory](#xc-1-memory) | 4 | 1 | 0 | 0 | 0 |
| [XC-2 Tooling](#xc-2-tooling) | 5 | 0 | 0 | 0 | 0 |
| [XC-3 RAG plane](#xc-3-rag-plane) | 14 | 4 | 0 | 0 | 5 |
| [Semantic shell](#semantic-shell) | 7 | 0 | 0 | 0 | 0 |
| [L4 Data, security, observability](#l4-data-security-observability) | 7 | 0 | 0 | 0 | 3 |
| [PS Production system](#ps-production-system) | 11 | 2 | 1 | 0 | 5 |
| [UI Settings and daily use](#ui-settings-and-daily-use) | 12 | 6 | 0 | 0 | 2 |
| **All 142** | **97** | **22** | **1** | **0** | **22** |

## L0 Scope and policy

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Policy as code with risk classes | L0 | implemented | `policies/policy.json`, `make policy-check` | - | - | - |
| OPA decides at request time | L0 | implemented | service `opa`, `crates/event-store/src/gates.rs`, `make acceptance` | - | - | - |
| Automate / Augment / Human-Only model | L0 | implemented | `docs/02-solutions.md` 2.6, `crates/harness/tests/harness.rs` | - | - | - |

## L1 Normalization

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Only the normalizer reads `frigate/events` | L1 | implemented | `configs/mosquitto/acl`, `make acceptance` | - | - | - |
| Track lifecycle, duration, timeout, dedupe | L1 | implemented | `crates/frigate-normalizer/src/lib.rs` | - | - | - |
| Insufficient evidence instead of guessing | L1 | implemented | test `a_short_visit_is_insufficient_evidence` | - | - | - |
| Unreadable messages are quarantined | L1 | implemented | `Store::quarantine`, `make quarantine`, metric `events_quarantined_total`, `make acceptance` | - | - | - |
| Forced end of a track that went silent | L1 | implemented | `lifecycle: timed_out` in place of a field `forced_end`, `crates/frigate-normalizer/src/lib.rs` | - | - | - |
| Raw payload kept apart | L1 | implemented | `Store::open_raw`, volume `arivien-raw` | - | - | - |
| Labels resolved through the SKOS glossary | L1 | implemented | `semantics/glossary.ttl`, `crates/event-store/src/glossary.rs` | - | - | - |
| Snapshot and clip references | L1 | partial | alert fields `picture` and `caption`, `make acceptance` | Only a blurred picture is named. Clips have no reference, because a clip is not blurred | Blur clips, picture by picture | `crates/redactor`, `NormalizedEvent::redacted_snapshot_ref` |
| A real camera through Frigate | L1 | partial | `compose.webcam.yml`, `scripts/webcam.py`, tried by hand with Frigate 0.18.4, line 24 in `TEST_RESULTS.md` | One webcam for a short time, and a photo in place of a camera. No network camera, no customer site | A trial of two weeks with one camera on site | `configs/frigate/config.yml` |
| Reading files that people attach | L1 | deferred | - | Site documents are read. Pictures and mail that people send are not, because nobody could blur or check them first | When a customer needs it | `site-docs/` |

## KP-1 Semantic layer

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Versioned zones, thresholds, events | KP-1 | implemented | `semantics/*.yaml`, test `a_new_version_stamp_is_reported` | - | - | - |
| SKOS glossary | KP-1 | implemented | `semantics/glossary.ttl`, `make semantics-validate` | - | - | - |
| Policy checked against the version of the definitions | KP-1 | implemented | `policies/rego/semantic_version.rego`, `make policy-check`, `make acceptance` | - | - | - |
| Patterns such as `dock_*` in rules | KP-1 | deferred | unknown names are refused at the start | A pattern can match a zone that nobody thought of. Zone classes do the same with a name for each zone | When a site has more than about fifty zones | `Rule` in `crates/event-store/src/semantics.rs` |
| Opening hours of zones | KP-1 | implemented | `semantics/zones.yaml`, `make test-golden` | - | - | - |

## KP-2 Ontology and graph

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Graph views over the store | KP-2 | implemented | views `kg_nodes`, `kg_edges` | - | - | - |
| OWL ontology (T-Box) | KP-2 | implemented | `semantics/ontology.owl.ttl`, `make shacl-check` | - | - | - |
| RDF site graph (A-Box) | KP-2 | implemented | `semantics/kg.rdf.ttl`, `make shacl-check` | - | - | - |
| OWL-RL inference | KP-2 | partial | `crates/semantic-validator/src/graph.rs`, test `the_inferred_file_is_up_to_date` | Only the rules our files use: subclass, transitive, symmetric, inverse, domain, range, disjoint | Add rules when the ontology needs them. Unknown ones are not reported by the graph | `graph.rs` |
| Engine compared with the reference engines | KP-2 | implemented | `tests/golden-set/semantics-random.jsonl`, test `random_cases_are_judged_like_the_reference_engines` | - | - | - |
| Graph as a service of its own (`arivien-kg`) | KP-2 | deferred | - | The graph of one site is a small file. A server would add memory and work, and no answer | When one site has thousands of cameras, or when sites are joined | `semantic_validator::Validator::graph` |

## L2 Guardrails

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Condition, confidence, fail-closed rules | L2 | implemented | `crates/guardrail-engine/src/lib.rs` | - | - | - |
| Too little evidence is no judgement (`abstain`) | L2 | implemented | test `too_little_evidence_is_no_judgement`, `make test-golden`, `make acceptance` | - | - | - |
| One alert for each place in the cooldown | L2 | implemented | `cooldown_s` in `semantics/thresholds.yaml`, `apply_cooldown`, `make acceptance` | A second person at the same camera and zone within 30 seconds causes no second alert. The event is stored with the name of the first one | - | - |
| Tiers record, warn, restrict | L2 | implemented | stored only, `alerts/notify`, `alerts/pending`: `docs/03-system-design.md` 3.5 | - | - | - |
| What a model saw is advice only | L2 | implemented | `picture_words` in `policies/policy.json`, test `a_word_in_the_picture_text_can_only_add_a_person` | It can add a person, never remove one | - | - |
| Personal data removed from messages | L2 | implemented | test `a_good_event_passes_without_its_raw_payload` | - | - | - |
| Faces and plates blurred in pictures | L2 | implemented | `crates/redactor/src/lib.rs`, `make acceptance`, measured in `TEST_RESULTS.md` | It does not search for faces: the whole picture is turned into large squares, and the detected object into smaller ones. The numbers come from 42 public photos, not from a site | Measure with pictures of the first site | `redact` in `crates/redactor/src/lib.rs` |
| Clearly harmless events never cost an agent run (cold path) | L2 | implemented | `make test-golden`, `make acceptance` | - | - | - |
| Rules in plain language, and rules learned from answers | L2 | deferred | - | A rule that nobody has read must not decide about people. Rules are YAML and need a review | Suggest a rule from ten equal answers, and let a person accept it | `semantics/thresholds.yaml` |
| SHACL shapes checked before the agent | L2 | implemented | `policies/shacl/guardrails.shacl.ttl`, `make shacl-check`, `make acceptance` | - | - | - |

## L3 Agent and harness

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Bounded loop: steps, tokens, cost, time | L3 | implemented | test `every_budget_stops_the_agent` | - | - | - |
| Source check of the summary | L3 | implemented | test `a_summary_must_name_its_event` | - | - | - |
| Hermes agent | L3 | partial | `crates/harness/src/hermes.rs`, `compose.agent.yml`, tests `a_model_…` in `crates/harness/tests/harness.rs`, live run in `TEST_RESULTS.md` | The planner talks to any model with the interface of llama.cpp, vLLM or Ollama. It ran live with two small models (MiniCPM-V 1B on 3 events, Qwen 3.5 4B on 14), **not with a Hermes model**. A summary with a wrong claim, number, date, duration or language is not shown; the facts are. Off by default | Try a Hermes model of 8B or more on a computer with enough memory, with the golden set | trait `Planner`, `PLANNER=hermes` |
| MiniCPM-V scene description | L3 | partial | `crates/redactor/src/lib.rs`, `make acceptance` with a pretend model, live run in `TEST_RESULTS.md` | It works, but the small model saw nothing useful in a blurred picture. Such sentences are dropped, and it is off by default | Try a larger vision model with the same pictures | `VISION_URL`, `policies/prompts/scene.txt` |
| Pre-Tool-Use hook with self-correction | L3 | implemented | `hook` in `crates/harness/src/lib.rs`, `make acceptance` | - | - | - |
| Approval by a person, signed | L3 | implemented | `crates/console/src/lib.rs` | - | - | - |
| Reply Zero: waiting, answered, reminder | L3 | implemented | `crates/console/src/main.rs` | - | - | - |
| Burst batching of update messages | L3 | implemented | one event per object and type: test `each_event_is_sent_once` | - | - | - |
| Events of other cameras at the same time | L3 | partial | tool `related_events`, "other cameras" on the screen, `make acceptance` | It compares time and site. It does not say that it was the same person, and must not | Use the distance between zones | `Store::related_events` |
| Approved actions are carried out | L3 | partial | `POST /api/ticket` in `crates/console/src/lib.rs`, `make acceptance` | Tickets only, inside Arivien. No other ticket system is connected | Connect the system of the first customer | `Store::open_ticket` |
| Commands over chat | L3 | deferred | - | A chat account is no proof of who answers. The phone gets messages, the answer is given on the screen after a login | After single sign-on | `crates/notifier` |
| Unusual orders of tool calls are noticed (entropy audit) | L3 | partial | `unusual_order` in `crates/harness/src/audit.rs`, metric `agent_unusual_order_total`, `make test` | Four fixed signs: the same question twice, looking after telling, telling before looking, a forbidden tool. It does not know what is usual for a kind of event | Compare the order per event type after a trial | `audit::unusual_order` |
| Failure attribution: which layer failed | L3 | implemented | `failures` in every alert, metric `agent_failures_total{layer}`, `make acceptance` | - | - | - |
| Intervention recording: a person overrules the system | L3 | implemented | `intervention` in the signed answer, metric `human_interventions_total`, test `a_false_alarm_is_recorded_as_an_intervention` | - | - | - |
| Checkpoint after each step, partial trace | L3 | partial | `Gate::done`, test `each_step_is_saved_before_the_next_one` | After a crash the steps are there, but the run starts again from the beginning. It has no side effects until the end, so that is safe | Only when runs take minutes | `Gate::done` |
| Missing knowledge is flagged (`degraded_context`) | L3 | implemented | test `a_source_that_fails_is_named`, "Not known" on the screen | - | - | - |
| Approvals expire | L3 | implemented | `expires_at`, one day, test `an_old_approval_opens_nothing` | - | - | - |
| Tools over MCP | L3 | deferred | - | The tools are functions of the harness, each behind the same hook. MCP would open them to other programs, which nobody asked for yet | When a second program needs these tools | closure `tool` of `harness::run` |
| Tools in a sandbox of their own | L3 | deferred | the harness runs without root, without capabilities and without internet: `docker-compose.yml` | No tool runs foreign code or a shell | Before the first tool that does | `docker-compose.yml` |

## XC-1 Memory

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Sensory, working, episodic tiers | XC-1 | implemented | `docs/03-system-design.md` 3.7 | - | - | - |
| Procedural memory versioned | XC-1 | implemented | `procedural_version` in every alert | - | - | - |
| Retention: old rows deleted after a set time | XC-1 | implemented | `RETAIN_DAYS`, `RAW_RETAIN_DAYS`, `Store::forget_before`, `make test` | - | - | - |
| Semantic graph tier | XC-1 | implemented | `semantics/kg.rdf.ttl`, views `kg_nodes`, `kg_edges` | - | - | - |
| Memory apart for each camera and zone | XC-1 | partial | filters in `Store::related_events` and in `crates/rag/src/question.rs` | Every question is limited to a zone or a site, but all cameras share one database and one group of people | Together with roles for people | `policies/rego/retrieval_scope.rego` |

## XC-2 Tooling

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Narrow tools, no shell or HTTP tool | XC-2 | implemented | test `critical_and_unknown_tools_never_run` | - | - | - |
| Input schema and output limit for each tool | XC-2 | implemented | `crates/harness/src/tools.rs`, `make test` | - | - | - |
| Contracts as JSON Schema | XC-2 | implemented | `schemas/`: seven files. Each service compares what it really writes with its file: `make test` | - | - | - |
| Audit row for each tool call | XC-2 | implemented | table `tool_calls`, `make trace`, `make acceptance` | - | - | - |
| Both OPA and SHACL must agree | XC-2 | implemented | `crates/harness/tests/harness.rs`, `make acceptance` | - | - | - |

## XC-3 RAG plane

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Basic retrieval with citations | XC-3 | implemented | `crates/rag/src/lib.rs`, `make rag-eval` | - | - | - |
| Metadata filters and time phrases | XC-3 | implemented | `crates/rag/src/question.rs`, `make rag-eval` | - | - | - |
| Site documents as a corpus | XC-3 | implemented | `site-docs/`, `Indexer::documents`, `make rag-eval` | - | - | - |
| Clip captions as a corpus | XC-3 | partial | corpus `clip` in `crates/rag/src/index.rs`, `make acceptance` | Built and tested with a pretend model. Without a useful vision model it stays empty | After a better vision model | `CitationKind::Clip` |
| Multi-query and RAG-Fusion | XC-3 | partial | `crates/rag/src/lib.rs`, table of `make rag-eval` | Both are built. Multi-query is off, because it brought no gain on our questions | Measure again with questions of a customer | flags in `semantics/rag/retrievers.yaml` |
| Decomposition | XC-3 | deferred | flag refused at the start: test `a_part_that_is_not_built_cannot_be_switched_on` | The small model that ran here is not good enough to split a question | After a larger model | flag `decomposition` |
| Step-back prompting | XC-3 | deferred | same test | Same reason | After a larger model | flag `step_back` |
| HyDE | XC-3 | deferred | same test | Needs a language model, and it searches with an invented answer | Probably never: it works against "do not invent" | flag `hyde` |
| Routing: logical, semantic, document | XC-3 | implemented | `crates/rag/src/question.rs`, `make rag-eval` | - | - | - |
| Multi-representation index | XC-3 | implemented | `crates/rag/src/index.rs` | - | - | - |
| Daily and weekly summaries | XC-3 | implemented | `crates/rag/src/index.rs`, `make rag-eval` | - | - | - |
| Token-level index (ColBERT) | XC-3 | deferred | same test as decomposition | Needs a model, and 30 candidates of one sentence are compared word by word already | Only if `make rag-eval` shows a need | flag `token_level` |
| Hybrid keyword and vector search | XC-3 | implemented | `crates/rag/src/index.rs`, FTS5 and vectors | - | - | - |
| Local embedding model | XC-3 | partial | `HashEmbedder` in `crates/rag/src/text.rs` | The vectors come from letters and words, not from a trained model: they do not know that two different words mean the same. The glossary does that part | Load a small trained model (about 130 MB) and compare with `make rag-eval` | trait `Embedder` |
| Reranking | XC-3 | partial | `crates/rag/src/lib.rs`, table of `make rag-eval` | A fixed formula, not a cross-encoder model | Together with the embedding model | `Engine`, flag `rerank` |
| Self-correction and abstaining | XC-3 | implemented | `crates/rag/src/lib.rs`, `make rag-eval`, `make acceptance` | - | - | - |
| Context budget | XC-3 | implemented | `budget` in `semantics/rag/retrievers.yaml`, test `a_question_can_only_make_the_budget_smaller` | - | - | - |
| Answer written by a language model | XC-3 | deferred | answers are the stored sentences themselves | An answer made of quotes cannot invent anything | After a larger model, only with a check of each sentence | `Engine::ask` |
| Scope: no other site, checked by OPA | XC-3 | implemented | `policies/rego/retrieval_scope.rego`, `make rag-eval`, `make acceptance` | - | - | - |
| Private data never indexed | XC-3 | implemented | test `nothing_private_is_in_the_index`, `make acceptance` | - | - | - |
| Golden questions and `make rag-eval` | XC-3 | implemented | `tests/rag-golden/queries.jsonl`, 55 questions, CI | - | - | - |
| Agent tools `search_events`, `search_history_summary`, `ask_site_docs` | XC-3 | implemented | `crates/harness/src/tools.rs`, `make smoke` | - | - | - |
| Questions on the screen | XC-3 | implemented | tab "Ask" in `crates/console/src/app.js`, `make acceptance` | - | - | - |

## Semantic shell

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Validator service | Semantic shell | implemented | `crates/semantic-validator`, `make health` | - | - | - |
| Six shapes of the prompt | Semantic shell | implemented | `policies/shacl/guardrails.shacl.ttl`: seven shapes, `make shacl-check` | - | - | - |
| Disjoint classes refused | Semantic shell | implemented | `make acceptance` | - | - | - |
| Transitive `locatedIn` | Semantic shell | implemented | test `a_camera_in_a_zone_is_in_the_site`, `make acceptance` | - | - | - |
| Report stored for each check | Semantic shell | implemented | table `shacl_reports`, `make acceptance` | - | - | - |
| Trace from term to action | Semantic shell | implemented | `Store::trace`, `make trace`, "How this was decided" on the screen | - | - | - |
| Less than 5 ms for each check | Semantic shell | implemented | `make shacl-check` prints the times, alert `ValidatorSlow` | - | - | - |

## L4 Data, security, observability

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Security rubric with points, asked on the running stack | L4 | implemented | `scripts/security-rubric.sh`, `make security`, `docs/08-security-rubric.md` | - | - | - |
| Metrics, traces, dashboard | L4 | implemented | `configs/`, profile `obs`, all names of design 3.11: `make acceptance` | - | - | - |
| Alert when events are held and none is suppressed | L4 | implemented | `HeldAndNothingSuppressed` in `configs/prometheus/alerts.yml` | - | - | - |
| Warning when a model or Frigate gets another version | L4 | deferred | images and models are pinned, so a version changes only in a commit | A commit can be tested: `make test-golden`, `make rag-eval` | When versions come from a registry | `configs/prometheus/alerts.yml` |
| Traces sampled, camera names hashed in metrics | L4 | deferred | no metric has a camera or zone as label | Everything stays on the site. Sampling saves money only in a cloud | Together with the cloud | `configs/otel/config.yaml` |
| Broker rights, secrets as files, TLS, login | L4 | implemented | `docker-compose.yml`, `make acceptance` | - | - | - |
| Backup and restore, encrypted | L4 | implemented | `scripts/backup.sh`, `crates/event-store/src/seal.rs`, `make backup-test` | - | - | - |
| Record of who looked at clear pictures and video | L4 | implemented | `crates/settings/src/views.rs`, `make settings-test` | - | - | - |
| Database and pictures encrypted by Arivien | L4 | deferred | - | SQLite and Frigate write readable files | Encrypt the disk of the computer | `docs/04-local-setup.md` 4.7 |
| Threat model and security policy | L4 | implemented | `SECURITY.md` | - | - | - |

## PS Production system

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Containers pinned, without root, with health checks | PS Production system | implemented | `docker-compose.yml` | - | - | - |
| Memory limits | PS Production system | implemented | `mem_limit` in `docker-compose.yml` | - | - | - |
| Queues between services | PS Production system | implemented | persistent broker sessions, `crates/event-store/src/bus.rs` | - | - | - |
| Drift alert | PS Production system | partial | `SuppressionDrift`, `RagIndexOld` in `configs/prometheus/alerts.yml` | It compares numbers, not the contents of events | Compare the kinds of events per zone | `configs/prometheus/alerts.yml` |
| Golden set of events | PS Production system | implemented | `tests/golden-set/events.jsonl` and `generated.jsonl`: 200 cases, `make test-golden` | All are invented: 18 by hand, 182 by `generate.py`. They guard against changes and say nothing about a real site | Add false alarms from a trial, without names | `tests/golden-set/` |
| Made-up week from the settings to the answers | PS Production system | implemented | `crates/settings/tests/week.rs`, `tests/synthetic-week` | - | - | - |
| Format check and dependency audit in CI | PS Production system | implemented | `cargo fmt --check`, `cargo clippy` and `cargo audit` block: `.github/workflows/ci.yml` | RUSTSEC-2026-0459 is closed: SQLite 3.55 through `rusqlite` 0.44 | - | - |
| ONNX model portability | PS Production system | deferred | - | The models that can be connected run in their own server, in the format of that server | Together with a trained embedding model | trait `Embedder` |
| Phone messages | PS Production system | implemented | `crates/notifier/src/lib.rs` | - | - | - |
| Cloud gate | PS Production system | implemented | `crates/event-store/src/cloud_gate.rs` | - | - | - |
| SHA-256 of all that leaves the site | PS Production system | implemented | log line and span of `arivien-gateway`, `make acceptance` | It is in the log of the container, 30 MB at most, not in the database | - | - |
| Cloud gateway that sends | PS Production system | partial | `crates/gateway`, profile `cloud-gateway`, `make acceptance` against a pretend cloud with mTLS | It sends alerts. It does not fetch proposals, and no real cloud has received anything | After a cloud exists | `crates/gateway/src/lib.rs` |
| Policies as a signed bundle | PS Production system | deferred | - | OPA reads the files of this computer, mounted read-only. A signature helps when policies come from outside | Together with the registry in the cloud | service `opa` |
| TLS between the services | PS Production system | deferred | port 8883 of the broker has TLS | The network `arivien-core` stays inside one computer and has no way out | When services run on more than one computer | `configs/mosquitto/mosquitto.conf` |
| Cloud side: infra, registry, fleet view | PS Production system | seam_only | `infra/`: folders that stop with a message | No provider is chosen | Choose provider and region | `infra/modules/*` |
| LICENSE, SECURITY, CONTRIBUTING, Compose wrappers | PS Production system | implemented | files in the root of the repository | - | - | - |
| Services `arivien-vector`, profiles `knowledge` and `edge` | PS Production system | deferred | `docs/03-system-design.md` 3.13 | The index is a file in `arivien-rag`, and the graph a file in the validator. A profile without a service would be empty | When one of them becomes a service | `docker-compose.yml` |
| Volumes `opa-bundle`, `semantics-data`, `shacl-data` | PS Production system | deferred | `./policies` and `./semantics` are mounted read-only | A copy in a volume could differ from what is in Git | Together with signed bundles | `docker-compose.yml` |
| Documents with one shape per chapter | PS Production system | implemented | `docs/` | - | - | - |

## UI Settings and daily use

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Arivien app with encrypted messages | UI | implemented | `crates/notifier/src/push.rs`, `crates/console/src/phone.js`, `make settings-test`. Not tried on a real phone | - | - | - |
| Whole setup on the screen, no file to edit | UI | implemented | `crates/settings/src/lib.rs`, `make settings-test`, `docs/07-settings.md` | - | - | - |
| Add a camera with a test picture before saving | UI | partial | test `a_camera_is_tried_before_it_is_saved`, tried by hand with one webcam | Addresses of brands and ONVIF were not tried on real cameras | Try each brand at the first site | `makers` in `crates/console/src/setup.js` |
| Find cameras in the network | UI | partial | `crates/settings/src/find.rs`, service `arivien-finder` | Looks for the streaming ports only. Never tried in a network with cameras | Try it at the first site | `crates/settings/src/find.rs` |
| Draw areas on the picture | UI | implemented | `crates/console/src/setup.js`, `make settings-test` | - | - | - |
| Ready setups for industries | UI | implemented | `crates/settings/src/industries.json`, test `every_ready_setup_can_be_saved` | - | - | - |
| History of settings and a way back | UI | implemented | `make settings-test` | - | - | - |
| Second step at the sign-in, codes from an app | UI | implemented | `crates/settings/src/factor.rs`, `make settings-test`, `make security` | - | - | - |
| Cameras for each person | UI | deferred | - | Everybody with a login sees every camera, alert and answer. A limit must hold in the pictures, alerts, reports, questions and messages at once, or it protects nothing | When a customer needs it | `crates/settings/src/auth.rs` |
| Users with roles, one login for everything | UI | implemented | `crates/settings/src/auth.rs`, `make settings-test` | - | - | - |
| Phone connected with a code | UI | implemented | `crates/settings/src/qr.rs`, read back with the QR reader of OpenCV, line 20 in `TEST_RESULTS.md` | - | - | - |
| Home Assistant | UI | partial | `crates/home`, `make settings-test` against a pretend broker | Not tried with a real Home Assistant. The connection is not encrypted | Connect a real one | `crates/home/src/lib.rs` |
| Reports and a file for Excel | UI | implemented | `Store::report`, tests `the_report_counts_and_the_spreadsheet_runs_no_formula`, `who_came_in_is_counted_whatever_the_area_is_for`, `tests/screen` | - | - | - |
| Live video in the browser | UI | partial | `crates/console/src/app.js`, `configs/caddy/Caddyfile`, tried by hand with a webcam stream | No network camera and no camera with H.265 was here | Try both at the first site | `crates/settings/src/render.rs` |
| Recordings by day and time | UI | partial | `crates/console/src/play.js`, `node --test tests/screen/*.mjs`, tried by hand with the recorder of Frigate | The form for Safari was not tried | Open the page on an iPhone | `crates/console/src/film.js` |
| Animals and things as a rule of an area | UI | implemented | test `animals_and_things_count_only_where_somebody_asked_for_them` | - | - | - |
| Questions about what gave no alert | UI | implemented | test `what_led_to_no_alert_is_found_only_when_somebody_asks_for_it`, `make settings-test` | - | - | - |
| Blurred picture on the phone, number of a Telegram chat found | UI | partial | tests in `crates/notifier/src/lib.rs` against a pretend service | Never sent to a real phone or to Telegram | Connect a real phone | `crates/notifier/src/lib.rs` |
| Certificate of the site to trust, `http://` leads to `https://` | UI | implemented | `scripts/init-secrets.sh`, `make settings-test` | - | - | - |
| Absence, protective clothing, machine state | UI | deferred | `docs/07-settings.md` 7.10 | Frigate reports what is there, not what is missing, and its model does not know clothing or machines | When a customer needs it, with a model of its own | `configs/frigate/config.yml` |

## Known deferred items

The largest gaps, in the order in which they help most:

1. **A real site.** Only a webcam was tried. Next: a trial with one network camera.
2. **A better model.** The connection works, but the small model that fits on the test computer
   writes short summaries at most. Next: a computer with a graphics card of 12 GB or more.
3. **Blurring on real pictures.** Next: measure it at the first site before pictures are shown there.
4. **A trained embedding model.** Next: measure with `make rag-eval` whether it helps.
5. **The cloud.** Next: agree on the design in [05-cloud-setup.md](05-cloud-setup.md).

## Change log of ledger updates

| Date | Version | implemented | partial | seam_only | not_started | deferred | What changed |
|---|---|---|---|---|---|---|---|
| 2026-12-23 | 0.2.0 | 25 | 6 | 3 | 50 | - | First list, before any change |
| 2026-12-23 | 0.4.0 | 63 | 7 | 5 | 9 | - | Semantic shell, OPA as a service, questions with sources, opening hours, retention, limits, repository files |
| 2026-12-23 | 0.5.0 | 81 | 16 | 1 | 0 | 19 | Blurred pictures, planner for a local model, tickets, other cameras, cloud gateway, 200 golden cases, format check. JSON schemas, quarantine, abstain, cooldown, policy version check, failure attribution, tool order audit, interventions. Status `deferred`, and rows for wishes that had none |
| 2026-12-24 | 0.6.0 | 88 | 19 | 1 | 0 | 20 | New layer UI: settings page, roles, areas drawn on the picture, ready setups, reports, Home Assistant |
| 2026-12-27 | 0.7.0 | 91 | 22 | 1 | 0 | 20 | After the first reports of testers: live video, recordings, areas with up to 30 corners that count at once, animals and things, pictures on the phone, questions about ignored events, clear messages when something is not connected |
| 2026-12-29 | 0.7.0 | 94 | 22 | 1 | 0 | 20 | Arivien app for phones, security rubric, ontology engine compared with pyshacl and owlrl: a harmless event could hide a serious one in the shapes, closed |
| 2026-12-30 | 0.7.0 | 97 | 22 | 1 | 0 | 22 | Second step at the sign-in, who looked, sealed backups, made-up week. After the second report: recordings with a known length, tickets for areas that were changed, clothes and rules in questions, a clear end of each answer. After the third: reports refresh by themselves and count everybody who came in, questions count alerts |
