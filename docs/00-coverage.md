# Coverage & Gap Ledger

**This file covers** every capability that the plan for Arivien asks for, and says honestly what
is built. **It does not cover** how things work: see [03-system-design.md](03-system-design.md)
and [06-rag.md](06-rag.md).

Contents: [How to read](#how-to-read-this-file) · [Counts](#summary-counts-by-layer) · [L0 Scope and policy](#l0-scope-and-policy) · [L1 Normalization](#l1-normalization) · [KP-1 Semantic layer](#kp-1-semantic-layer) · [KP-2 Ontology and graph](#kp-2-ontology-and-graph) · [L2 Guardrails](#l2-guardrails) · [L3 Agent and harness](#l3-agent-and-harness) · [XC-1 Memory](#xc-1-memory) · [XC-2 Tooling](#xc-2-tooling) · [XC-3 RAG plane](#xc-3-rag-plane) · [Semantic shell](#semantic-shell) · [L4 Data, security, observability](#l4-data-security-observability) · [PS Production system](#ps-production-system) · [Deferred](#known-deferred-items) · [Changes](#change-log-of-ledger-updates)

## How to read this file

| Status | Meaning |
|---|---|
| `implemented` | Works, and the test or command under Evidence shows it |
| `partial` | Works in a smaller form than asked. The row says what is missing |
| `seam_only` | The place in the code is there, the function is not |
| `not_started` | Nothing is there |

**Update rule:** who changes a capability changes its row in the same commit. A row may say
`implemented` only when a test or command shows it.

## Summary counts by layer

| Layer | implemented | partial | seam_only | not_started |
|---|---|---|---|---|
| [L0 Scope and policy](#l0-scope-and-policy) | 3 | 0 | 0 | 0 |
| [L1 Normalization](#l1-normalization) | 5 | 0 | 1 | 0 |
| [KP-1 Semantic layer](#kp-1-semantic-layer) | 3 | 0 | 0 | 0 |
| [KP-2 Ontology and graph](#kp-2-ontology-and-graph) | 3 | 1 | 0 | 1 |
| [L2 Guardrails](#l2-guardrails) | 3 | 0 | 1 | 0 |
| [L3 Agent and harness](#l3-agent-and-harness) | 6 | 0 | 1 | 1 |
| [XC-1 Memory](#xc-1-memory) | 4 | 0 | 0 | 0 |
| [XC-2 Tooling](#xc-2-tooling) | 4 | 0 | 0 | 0 |
| [XC-3 RAG plane](#xc-3-rag-plane) | 14 | 3 | 0 | 6 |
| [Semantic shell](#semantic-shell) | 7 | 0 | 0 | 0 |
| [L4 Data, security, observability](#l4-data-security-observability) | 4 | 0 | 0 | 0 |
| [PS Production system](#ps-production-system) | 7 | 3 | 2 | 1 |
| **All 84** | **63** | **7** | **5** | **9** |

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
| Raw payload kept apart | L1 | implemented | `Store::open_raw`, volume `arivien-raw` | - | - | - |
| Labels resolved through the SKOS glossary | L1 | implemented | `semantics/glossary.ttl`, `crates/event-store/src/glossary.rs` | - | - | - |
| Snapshot and clip references | L1 | seam_only | field `redacted_snapshot_ref` | A picture may only be named after it was blurred, and blurring is not built | Build redaction first | `NormalizedEvent::redacted_snapshot_ref` |

## KP-1 Semantic layer

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Versioned zones, thresholds, events | KP-1 | implemented | `semantics/*.yaml`, test `a_new_version_stamp_is_reported` | - | - | - |
| SKOS glossary | KP-1 | implemented | `semantics/glossary.ttl`, `make semantics-validate` | - | - | - |
| Opening hours of zones | KP-1 | implemented | `semantics/zones.yaml`, `make test-golden` | - | - | - |

## KP-2 Ontology and graph

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Graph views over the store | KP-2 | implemented | views `kg_nodes`, `kg_edges` | - | - | - |
| OWL ontology (T-Box) | KP-2 | implemented | `semantics/ontology.owl.ttl`, `make shacl-check` | - | - | - |
| RDF site graph (A-Box) | KP-2 | implemented | `semantics/kg.rdf.ttl`, `make shacl-check` | - | - | - |
| OWL-RL inference | KP-2 | partial | `crates/semantic-validator/src/graph.rs`, test `the_inferred_file_is_up_to_date` | Only the rules our files use: subclass, transitive, symmetric, inverse, domain, range, disjoint | Add rules when the ontology needs them. Unknown ones are not reported by the graph | `graph.rs` |
| Graph as a service of its own (`arivien-kg`) | KP-2 | not_started | - | The graph of one site is a small file. A server would add memory and work, and no answer | When one site has thousands of cameras, or when sites are joined | `semantic_validator::Validator::graph` |

## L2 Guardrails

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Condition, confidence, fail-closed rules | L2 | implemented | `crates/guardrail-engine/src/lib.rs` | - | - | - |
| Personal data removed from messages | L2 | implemented | test `a_good_event_passes_without_its_raw_payload` | - | - | - |
| Faces and plates blurred in pictures | L2 | seam_only | field `redacted_snapshot_ref`, tool `redacted_snapshot` answers "not available" | Needs a face and plate model and tests with real pictures | Choose a model, measure missed faces | `NormalizedEvent::redacted_snapshot_ref` |
| SHACL shapes checked before the agent | L2 | implemented | `policies/shacl/guardrails.shacl.ttl`, `make shacl-check`, `make acceptance` | - | - | - |

## L3 Agent and harness

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Bounded loop: steps, tokens, cost, time | L3 | implemented | test `every_budget_stops_the_agent` | - | - | - |
| Source check of the summary | L3 | implemented | test `a_summary_must_name_its_event` | - | - | - |
| Hermes agent | L3 | seam_only | `MockPlanner` in `crates/harness/src/lib.rs` | Needs a language model of several GB and enough memory | Write a planner that calls a local model, with its own timeout | trait `Planner` |
| MiniCPM-V scene description | L3 | not_started | - | Needs a graphics card and blurred pictures | After redaction | trait `Planner`, tool `redacted_snapshot` |
| Pre-Tool-Use hook with self-correction | L3 | implemented | `hook` in `crates/harness/src/lib.rs`, `make acceptance` | - | - | - |
| Approval by a person, signed | L3 | implemented | `crates/console/src/lib.rs` | - | - | - |
| Reply Zero: waiting, answered, reminder | L3 | implemented | `crates/console/src/main.rs` | - | - | - |
| Burst batching of update messages | L3 | implemented | one event per object and type: test `each_event_is_sent_once` | - | - | - |

## XC-1 Memory

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Sensory, working, episodic tiers | XC-1 | implemented | `docs/03-system-design.md` 3.7 | - | - | - |
| Procedural memory versioned | XC-1 | implemented | `procedural_version` in every alert | - | - | - |
| Retention: old rows deleted after a set time | XC-1 | implemented | `RETAIN_DAYS`, `RAW_RETAIN_DAYS`, `Store::forget_before`, `make test` | - | - | - |
| Semantic graph tier | XC-1 | implemented | `semantics/kg.rdf.ttl`, views `kg_nodes`, `kg_edges` | - | - | - |

## XC-2 Tooling

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Narrow tools, no shell or HTTP tool | XC-2 | implemented | test `critical_and_unknown_tools_never_run` | - | - | - |
| Input schema and output limit for each tool | XC-2 | implemented | `crates/harness/src/tools.rs`, `make test` | - | - | - |
| Audit row for each tool call | XC-2 | implemented | table `tool_calls`, `make trace`, `make acceptance` | - | - | - |
| Both OPA and SHACL must agree | XC-2 | implemented | `crates/harness/tests/harness.rs`, `make acceptance` | - | - | - |

## XC-3 RAG plane

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Basic retrieval with citations | XC-3 | implemented | `crates/rag/src/lib.rs`, `make rag-eval` | - | - | - |
| Metadata filters and time phrases | XC-3 | implemented | `crates/rag/src/question.rs`, `make rag-eval` | - | - | - |
| Site documents as a corpus | XC-3 | implemented | `site-docs/`, `Indexer::documents`, `make rag-eval` | - | - | - |
| Clip captions as a corpus | XC-3 | not_started | - | There is no model that writes captions | After MiniCPM-V | `CitationKind::Clip` |
| Multi-query and RAG-Fusion | XC-3 | partial | `crates/rag/src/lib.rs`, table of `make rag-eval` | Both are built. Multi-query is off, because it brought no gain on our questions | Measure again with questions of a customer | flags in `semantics/rag/retrievers.yaml` |
| Decomposition | XC-3 | not_started | flag refused at the start: test `a_part_that_is_not_built_cannot_be_switched_on` | Needs a language model to split a question | After Hermes | flag `decomposition` |
| Step-back prompting | XC-3 | not_started | same test | Needs a language model | After Hermes | flag `step_back` |
| HyDE | XC-3 | not_started | same test | Needs a language model, and it searches with an invented answer | Probably never: it works against "do not invent" | flag `hyde` |
| Routing: logical, semantic, document | XC-3 | implemented | `crates/rag/src/question.rs`, `make rag-eval` | - | - | - |
| Multi-representation index | XC-3 | implemented | `crates/rag/src/index.rs` | - | - | - |
| Daily and weekly summaries | XC-3 | implemented | `crates/rag/src/index.rs`, `make rag-eval` | - | - | - |
| Token-level index (ColBERT) | XC-3 | not_started | same test as decomposition | Needs a model, and 30 candidates of one sentence are compared word by word already | Only if `make rag-eval` shows a need | flag `token_level` |
| Hybrid keyword and vector search | XC-3 | implemented | `crates/rag/src/index.rs`, FTS5 and vectors | - | - | - |
| Local embedding model | XC-3 | partial | `HashEmbedder` in `crates/rag/src/text.rs` | The vectors come from letters and words, not from a trained model: they do not know that two different words mean the same. The glossary does that part | Load a small trained model (about 130 MB) and compare with `make rag-eval` | trait `Embedder` |
| Reranking | XC-3 | partial | `crates/rag/src/lib.rs`, table of `make rag-eval` | A fixed formula, not a cross-encoder model | Together with the embedding model | `Engine`, flag `rerank` |
| Self-correction and abstaining | XC-3 | implemented | `crates/rag/src/lib.rs`, `make rag-eval`, `make acceptance` | - | - | - |
| Context budget | XC-3 | implemented | `budget` in `semantics/rag/retrievers.yaml`, test `a_question_can_only_make_the_budget_smaller` | - | - | - |
| Answer written by a language model | XC-3 | not_started | answers are the stored sentences themselves | No model runs. An answer made of quotes cannot invent anything | After Hermes, only with a check of each sentence | `Engine::ask` |
| Scope: no other site, checked by OPA | XC-3 | implemented | `policies/rego/retrieval_scope.rego`, `make rag-eval`, `make acceptance` | - | - | - |
| Private data never indexed | XC-3 | implemented | test `nothing_private_is_in_the_index`, `make acceptance` | - | - | - |
| Golden questions and `make rag-eval` | XC-3 | implemented | `tests/rag-golden/queries.jsonl`, 44 questions, CI | - | - | - |
| Agent tools `search_events`, `search_history_summary`, `ask_site_docs` | XC-3 | implemented | `crates/harness/src/tools.rs`, `make smoke` | - | - | - |
| Questions on the screen | XC-3 | implemented | tab "Ask" in `crates/console/src/page.html`, `make acceptance` | - | - | - |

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
| Metrics, traces, dashboard | L4 | implemented | `configs/`, profile `obs` | - | - | - |
| Broker rights, secrets as files, TLS, login | L4 | implemented | `docker-compose.yml`, `make acceptance` | - | - | - |
| Backup and restore | L4 | implemented | `scripts/backup.sh` | - | - | - |
| Threat model and security policy | L4 | implemented | `SECURITY.md` | - | - | - |

## PS Production system

| Capability | Layer | Status | Evidence | Why not covered (if not) | Next step | Seam / plug-in point |
|---|---|---|---|---|---|---|
| Containers pinned, without root, with health checks | PS Production system | implemented | `docker-compose.yml` | - | - | - |
| Memory limits | PS Production system | implemented | `mem_limit` in `docker-compose.yml` | - | - | - |
| Queues between services | PS Production system | implemented | persistent broker sessions, `crates/event-store/src/bus.rs` | - | - | - |
| Drift alert | PS Production system | partial | `SuppressionDrift`, `RagIndexOld` in `configs/prometheus/alerts.yml` | It compares numbers, not the contents of events | Compare the kinds of events per zone | `configs/prometheus/alerts.yml` |
| Golden set of events | PS Production system | partial | `tests/golden-set/events.jsonl`: 18 of 200 cases | More invented cases would only repeat the same rules. Good ones come from real sites | Collect false alarms during a trial, without names | `tests/golden-set/events.jsonl` |
| Format check and dependency audit in CI | PS Production system | partial | `cargo audit` in `.github/workflows/ci.yml`, does not block | `rustfmt` was not available here, so a format check could not be tried | Install `rustfmt`, format once, add the check | `.github/workflows/ci.yml` |
| ONNX model portability | PS Production system | not_started | - | No model is part of this version | Together with the first model | trait `Embedder` |
| Phone messages | PS Production system | implemented | `crates/notifier/src/lib.rs` | - | - | - |
| Cloud gate | PS Production system | implemented | `crates/event-store/src/cloud_gate.rs` | - | - | - |
| Cloud gateway that sends | PS Production system | seam_only | `cloud_gate::classify`, `compose.cloud-gateway.yml` is a marked placeholder | There is no cloud to send to | After the design in `docs/05-cloud-setup.md` is agreed | `crates/event-store/src/cloud_gate.rs` |
| Cloud side: infra, registry, fleet view | PS Production system | seam_only | `infra/`: folders that stop with a message | No provider is chosen | Choose provider and region | `infra/modules/*` |
| LICENSE, SECURITY, CONTRIBUTING, Compose wrappers | PS Production system | implemented | files in the root of the repository | - | - | - |
| Documents with one shape per chapter | PS Production system | implemented | `docs/` | - | - | - |

## Known deferred items

The largest gaps, in the order in which they help most:

1. **Real cameras.** Everything was tested with a pretend camera. Next: a trial with one camera.
2. **Blurred pictures.** Until then no picture is shown in an alert or given to a model.
3. **A language model** (Hermes) and a **vision model** (MiniCPM-V). Next: choose the computer,
   because both need several GB of memory.
4. **A trained embedding model.** Next: measure with `make rag-eval` whether it helps.
5. **The cloud.** Next: agree on the design in [05-cloud-setup.md](05-cloud-setup.md).

## Change log of ledger updates

| Date | Version | implemented | partial | seam_only | not_started | What changed |
|---|---|---|---|---|---|---|
| 2026-12-23 | 0.2.0 | 25 | 6 | 3 | 50 | First list, before any change |
| 2026-12-23 | 0.4.0 | 63 | 7 | 5 | 9 | Semantic shell, OPA as a service, questions with sources, opening hours, retention, limits, repository files |
