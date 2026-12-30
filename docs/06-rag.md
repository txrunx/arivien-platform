# Retrieval-Augmented Generation in Arivien Vision

**Contents**

- [0. Scope and honesty block](#0-scope-and-honesty-block)
- [1. Corpora and what is not indexed](#1-corpora-and-what-is-not-indexed)
- [2. Basic RAG](#2-basic-rag)
- [3. Query transformations](#3-query-transformations)
- [4. Routing](#4-routing)
- [5. Indexing strategies](#5-indexing-strategies)
- [6. Retrieval and reranking](#6-retrieval-and-reranking)
- [7. Self-correcting retrieval](#7-self-correcting-retrieval)
- [8. Long context vs summarization](#8-long-context-vs-summarization)
- [9. Evaluation](#9-evaluation)
- [10. Privacy and security for retrieval](#10-privacy-and-security-for-retrieval)
- [11. Failure modes and operations](#11-failure-modes-and-operations)
- [12. Where each piece lives in code](#12-where-each-piece-lives-in-code)

| You are | Read |
|---|---|
| Installer | 0, 1, 2.3, 11 |
| Engineer | all, in this order |
| Security reviewer | 0, 1, 10, then 9.2 |

## 0. Scope and honesty block

**Covers:** how a person or the agent asks "what happened last night?" and gets an answer with
its sources. **Does not cover:** how events are made ([03-system-design.md](03-system-design.md))
and what is missing overall ([ledger](00-coverage.md#xc-3-rag-plane)).

Please know before you show it to anybody:

- **No language model is used.** The answer is made of stored sentences, word for word. It
  cannot invent anything, and it cannot explain or combine either.
- **The vectors are simple.** They are computed from words and letters, not by a trained model.
  Words with the same meaning are joined by the glossary, not by the vectors.
- **It does not see video.** It knows events that passed the guardrails, and your documents. A
  description of a blurred picture is added only when a vision model is connected.
- The questions of the evaluation were written by the developers. The numbers in 9.4 show that
  the parts work together, not how good it is with the questions of your customers.
- English only.

## 1. Corpora and what is not indexed

| Corpus | Source | One entry is | Reference in an answer |
|---|---|---|---|
| `event` | Events with the decision `pass` | One sentence | `1797993812.7-abc:loitering` |
| `summary` | The same events, counted | A day, a night or a week | `summary:night:2026-12-22` |
| `document` | `site-docs/<site>/*.md` | The text under one `##` heading | `doc:after-hours-policy#who-may-enter-after-closing` |
| `clip` | What a vision model said about a blurred picture. Empty unless one is connected | One sentence | `clip:1797993812.7-abc:loitering` |

**Never in the index:** raw camera messages, names, number plates, faces, pictures and their
addresses, and notes that people write with an answer.

**Events that gave no alert** are in a table of their own (`quiet`), not in the index. Only a question
that asks for them finds them: "What was ignored today?" The answer names the rule that stopped each
one. An answer that finds nothing says what was looked for, mentions such events, and says that
"nothing found" does not prove that nothing happened.

## 2. Basic RAG

**What it is.** Look up the entries that fit a question, and answer only with them.

```mermaid
flowchart LR
  store[("arivien-store<br/>events that passed")] --> ix["arivien-rag-indexer"]
  docs[/"site-docs"/] --> ix
  ix --> idx[("rag-index")]
  q([Question]) --> con["arivien-console"] --> rag["arivien-rag"]
  opa["opa<br/>may this site be searched?"] --> rag
  idx --> rag --> a([Answer with sources])
```

### 2.1 Text representation of a NormalizedEvent

```text
Vehicle waits at the dock: truck in loading dock, camera dock, Tue 22 Dec 2026 09:30, for 40 s when it was reported
```

Beside the sentence the index keeps kind, site, camera, zone, label and time as columns, and the
synonyms of the glossary (`lorry`, `loading bay`) as a second text.

### 2.2 Metadata filters and scope

Words of the question become filters: `yesterday` a time range, `loading bay` a zone, `lorries`
a label. Time is the local time of the site. The site is always a filter, and OPA must agree
first. A filter that cannot be applied is never dropped silently.

### 2.3 Minimal end-to-end example

Open https://localhost:8443, tab **Ask**. Or on the command line:

```bash
curl -sk -u "admin:$(cat secrets/caddy_admin)" -H 'X-Arivien-Action: 1' \
  -H 'Content-Type: application/json' \
  -d '{"question": "person in the loading bay after midnight"}' https://127.0.0.1:8443/api/ask
```

```json
{"answer": "1 event:\n- Person stays for a long time: person in loading dock, camera dock, Wed 23 Dec 2026 00:25, for 130 s when it was reported [1797965700.5-person:loitering]",
 "citations": [{"kind": "event", "ref_id": "1797965700.5-person:loitering", "score": 1,
   "snippet": "Person stays for a long time: person in loading dock, camera dock, Wed 23 Dec 2026 00:25, for 130 s when it was reported"}],
 "route": "structured", "abstained": false, "reason": null,
 "budget_used": {"top_k": 1, "max_rerank": 1, "max_context_tokens": 30, "max_loops": 1}}
```

**Production variant.** Replace `site-docs/main` with the rules of the customer, give the
folder the name in `site` of `semantics/zones.yaml`, and add the words that people there use to
`semantics/glossary.ttl`. Each site has its own index. Sites are never joined.

### 2.4 Pitfalls

| Pitfall | How you notice it |
|---|---|
| Stale index | `rag_index_lag_seconds`, alert `RagIndexOld`, `arivien-rag` becomes unhealthy after 3 minutes |
| Caption drift: the text differs from the event | Not possible today: the sentence is made from the event by code. Will matter with a model |
| Filter bypass | Test with an event of another site in the index: `make rag-eval` |
| A wrong document answers with confidence | Read the source under the answer. Keep `site-docs` current |

### 2.5 How to test it

`make rag-eval` without a running site, `make acceptance` with one.

## 3. Query transformations

**What it is.** Change the question so that more of the right entries are found. The gain is
the change of recall@5 when only this part is switched, on our 55 questions.

| No. | Part | State | When to enable | Measured gain |
|---|---|---|---|---|
| 3.1 | Multi-query: also ask with other words of the glossary | built, **off** | When people use many different words | 0.00 |
| 3.2 | RAG-Fusion: join the lists by rank | built, on | With more than one list | 0.00 |
| 3.3 | Decomposition: split a question in parts | `deferred` | Needs a language model | - |
| 3.4 | Step-back: ask a more general question first | `deferred` | Needs a better language model than the one tried | - |
| 3.5 | HyDE: search with an invented answer | `deferred` | Needs a language model. Works against "do not invent" | - |

### 3.1 Multi-query

The question is asked again with the other words of the glossary for the same thing: "lorry" also as
"truck". No model invents the other questions.

### 3.2 RAG-Fusion

Each list gives points by place, 1 / (60 + place). An entry that is in several lists comes first.

### 3.3 Decomposition, 3.4 step-back, 3.5 HyDE

Not built. The flags are there, and the service refuses to start when one is on, so nobody can
believe that they work. The reasons are in the table and in the [ledger](00-coverage.md#xc-3-rag-plane).

### Why the gain is zero

Multi-query brings nothing because the synonyms are in the index already (5.1). Fusion brings
nothing yet because the index is small. It costs almost nothing, so it stays on.

**Minimal example**, in `semantics/rag/retrievers.yaml`: `multi_query: true`, then `make rag-eval`.
**Pitfall:** switching on a part from 3.3 to 3.5. The service refuses to start and says why.
**Test:** `a_part_that_is_not_built_cannot_be_switched_on`.
**Code:** `crates/rag/src/lib.rs`.

## 4. Routing

**What it is.** Choose the way that fits the question. This part brings the most: without it
recall falls from 1.00 to 0.64.

```mermaid
flowchart TD
  q([Question]) --> p{"asks for names,<br/>faces, raw data?"}
  p -->|yes| no["refused"]
  p -->|no| s{"other site, or<br/>OPA says no?"}
  s -->|yes| no
  s -->|no| r{"which words?"}
  r -->|"policy, allowed, what should"| d["document"]
  r -->|"next to, near"| g["graph"]
  r -->|"what happened, overview"| u["summary"]
  r -->|"time, zone, camera, thing"| t["structured"]
  r -->|"none of these"| m["semantic"]
```

| No. | Way | Uses |
|---|---|---|
| 4.1 | Logical: `structured`, `graph`, `summary` | Filters in SQL. `graph` adds neighbours from `kg.rdf.ttl` |
| 4.2 | Semantic: `semantic` | Words and vectors over all entries |
| 4.3 | Document: `document` | Only site documents, without filters for time or zone |

### 4.1 Logical routing

A question with a time, zone, camera or thing becomes filters in SQL. "Next to" adds the neighbours
from the site graph, and "what happened" takes the daily summary first.

### 4.2 Semantic routing

A question without such words is compared with everything by words and vectors.

### 4.3 Document routing

"Policy", "allowed" or "what should" leads to the site documents. Time and zone are no filters there.

### 4.4 Route observability

Each answer names its `route`. `rag_queries_total{route}` counts
them, and the table `questions` keeps question, way and sources for 30 days.

**Minimal example:** "What happened next to the stock room yesterday?" takes `graph` and finds
events in the loading dock. **Production variant:** add the words of the customer under `words:`.
**Pitfall:** a word that is too common, for example `open`, sends everything to the documents.
**Test:** column `routes` of `make rag-eval`. **Code:** `crates/rag/src/question.rs`.

## 5. Indexing strategies

### 5.1 Multi-representation

Each entry has the sentence that is shown, and synonyms that are
only searched. So "lorry" finds "truck", and the answer still says what is stored.

### 5.2 Hierarchical summaries

For each day, night and week the indexer counts events by kind and
zone. A question about a night gets the summary first and then its events. A night belongs to the
day on which it begins. Without summaries recall falls from 1.00 to 0.97. They are counted by
code, not written by a model.

### 5.3 Token-level precision

`deferred`: entries are single sentences, and at most 30 are
compared word by word anyway.

### 5.4 Index freshness and rebuild

The indexer looks every 10 seconds, and compares everything
once an hour so that deleted events disappear. It rebuilds by itself when glossary, ontology,
settings or vectors change.

```bash
make rag-index      # build it anew now
```

**Production variant:** the same. The index can always be made again, so it is not in the
backup. **Pitfall:** more than about 100,000 events: vectors are compared one by one, which was
not measured at that size. Set `RETAIN_DAYS`. **Test:** `an_event_that_is_gone_leaves_the_index`.
**Code:** `crates/rag/src/index.rs`, `crates/rag/src/bin/arivien-rag-indexer.rs`.

## 6. Retrieval and reranking

```mermaid
flowchart LR
  f["filters"] --> w["words, FTS5"] & v["vectors"]
  w & v --> j["join by rank"] --> r["compare again<br/>at most 30"] --> c["at most 5 sources,<br/>1200 tokens"]
```

### 6.1 Hybrid keyword and vector

FTS5 finds exact words. The vectors, 384 numbers made from words
and parts of words, find similar spelling. Measured gain of both over vectors alone: 0.00 on our
questions.

### 6.2 Reranking

A formula compares question and entry once more: how many words are covered, by
the same word, a synonym or a similar form. **It is not a cross-encoder model.** Gain: precision
from 0.96 to 1.00. Seam for a model: trait `Embedder`, see the
[ledger](00-coverage.md#xc-3-rag-plane).

### 6.3 Context budget

`top_k` 5, `max_rerank` 30, `max_context_tokens` 1200, `max_loops` 2. A
request can make them smaller, never larger.

**Minimal example:** `"budget": {"top_k": 2, "max_rerank": 10, "max_context_tokens": 300, "max_loops": 1}`
in a request to `arivien-rag`. **Production variant:** raise `top_k` when people ask for lists.
**Pitfall:** a low `min_relevance` brings answers that do not fit. **Test:**
`a_question_can_only_make_the_budget_smaller`. **Code:** `crates/rag/src/lib.rs`, `crates/rag/src/text.rs`.

## 7. Self-correcting retrieval

```mermaid
flowchart LR
  a["search"] --> b{"relevant<br/>enough?"}
  b -->|yes| c["answer"]
  b -->|"no, first time"| d["repair a typing mistake,<br/>or look in the documents"] --> a
  b -->|"no, last time"| e["I do not know"]
```

### 7.1 Relevance grading

Below `min_relevance` 0.45 an entry does not count. Every important
word of the question must be found somewhere, otherwise the question is about something unknown.

### 7.2 Re-retrieve and rewrite

`truk at the loadng dock` becomes `truck at the loading dock`. Only
words that exist in the glossary or the index are used.

### 7.3 Abstain

The most important part. `reason` says why:

| `reason` | Meaning |
|---|---|
| `nothing_found` | The question is clear, no stored event fits |
| `not_covered` | Arivien knows nothing about this |
| `looks` | Asks for clothes, colours or how somebody looks. That is not stored |
| `no_area` | Asks about a kind of area that this place does not have |
| `private` | Asks for names, faces, plates or raw data |
| `other_site` | Asks about another site |
| `scope_unavailable` | OPA does not answer, so nothing is searched |

### 7.4 Bounded loops

At most `max_loops` tries, the first one included.

**Minimal example:** "did anyone steal a bike at 3am last Tuesday" gives `"abstained": true`.
**Production variant:** read the abstained questions once a week. They show missing words and
documents. **Pitfall:** a question with one strange word is refused although the rest is clear.
That is on purpose. **Test:** the cases `unanswerable` in `make rag-eval`. Without this part
recall falls from 1.00 to 0.90. **Code:** `Engine::ask`.

## 8. Long context vs summarization

| | Give everything | Summaries first |
|---|---|---|
| Good for | Few events, exact questions | "What happened last week?" |
| Price | Grows with each event | Fixed |
| Loses | Nothing | Details, therefore the events are listed too |

We use summaries for overviews and single events for the rest, inside the same 1200 tokens. The
number matters little today, because no model reads the text. It is there so that the cost is
limited from the first day when one does.

## 9. Evaluation

### 9.1 Metrics

| Metric | Question it answers | Limit |
|---|---|---|
| recall@5 | How many of the right sources were found? | 0.90 |
| precision@k | How many of the shown sources are right? | 0.90 |
| MRR | Is a right source at the top? | - |
| Citation accuracy | Does every source exist, and does it say what is shown? | 1.00 |
| Faithfulness | Is every line of the answer a stored text? | 1.00 |
| Abstention | Does it say "I do not know" exactly when it should? | 0.95 |

### 9.2 Golden query set and labeling

`tests/rag-golden/corpus.jsonl` holds 13 invented events around a fixed date. One of them belongs
to another site, one is suppressed, and all have a name and a number plate in their raw message.
`queries.jsonl` holds 55 questions with the expected sources and way.

### 9.3 Running locally

```bash
make rag-eval           # prints each question and the table, exit code 1 below a limit
make rag-eval-report    # also gives the numbers to Prometheus
```

### 9.4 Current numbers

```text
55 questions                   recall@5 precision   MRR citations faithful abstention routes
as configured                      1.00      1.00  1.00      1.00     1.00       1.00   1.00
without routing                    0.64      0.95  0.63      1.00     1.00       0.75   0.38
without hybrid                     1.00      1.00  1.00      1.00     1.00       1.00   1.00
with multi_query                   1.00      1.00  1.00      1.00     1.00       1.00   1.00
without rag_fusion                 1.00      1.00  1.00      1.00     1.00       1.00   1.00
without multi_representation       0.97      1.00  0.97      1.00     1.00       0.98   1.00
without summaries                  0.97      0.97  0.97      1.00     1.00       1.00   0.96
without rerank                     1.00      0.96  0.99      1.00     1.00       1.00   1.00
without self_correction            0.90      1.00  0.90      1.00     1.00       0.92   0.96
```

All 55 are right. Rules are written in other words than questions, so in a document "may" also counts
for "allowed", and "07:00 to 11:00" for "morning" (`says` in `crates/rag/src/lib.rs`). 55 questions
are few: a site will find others. Older output is in [TEST_RESULTS.md](../TEST_RESULTS.md).

### 9.4a Cameras, areas and a language model

The settings page writes `about.yaml` beside the rules: names of cameras and areas, what they look for
and when a rule applies. No address, login or password is in it. The index holds it as
`doc:settings#...`, so "Which cameras are there?" and "What does camera Gate look for?" have an answer,
and events are found by the names that people gave.

With `compose.agent.yml` the local model helps on the page Ask (`crates/rag/src/model.rs`). It says a
question again that nobody understood, and writes the answer from the sources. What it writes is thrown
away when a sentence names no source, has a number that is not in the source, or uses mostly other
words. This check does not prove that a sentence is right: the sources stay below it. Refused questions
never reach the model. One question at a time; without a model everything works as before.
Tests: `crates/rag/tests/site.rs`.

### 9.5 Regression policy

- CI runs `make rag-eval`. Below a limit the change is not merged.
- A new part stays off until this table shows a gain.
- A wrong answer at a customer becomes a question in the golden set, without names.
- Wrong questions stay in the set. Do not remove them to get a better number.

## 10. Privacy and security for retrieval

| Risk | Protection | Proof |
|---|---|---|
| Names or plates in the index | The indexer reads only fields without them | `nothing_private_is_in_the_index` |
| Events of another site | OPA rule, and a filter in every query | `make rag-eval`, `make acceptance` |
| OPA is down | No search | `without_opa_there_is_no_answer`, `make acceptance` |
| A document gives orders to the agent | The text is data. Every tool still passes OPA and SHACL | `crates/harness/tests/harness.rs` |
| Data leaves the site | `arivien-rag` has no way to the internet and no access to the event store | `docker-compose.yml` |
| Somebody asks about a person | Refused, reason `private` | `make acceptance` |

**Limits.** Everybody with a login may ask everything. Names inside your own documents are not
recognised: only mail addresses and long numbers are hidden. Questions are stored for 30 days, so
people should know that.

## 11. Failure modes and operations

| You see | Reason | Do |
|---|---|---|
| "The question service does not answer" | `arivien-rag` is down | `make health`, `make logs` |
| Everything is refused with `scope_unavailable` | `opa` is down | `docker compose --profile core restart opa` |
| New events are missing | Not `pass`, or the indexer is stopped | `make trace EVENT=...`, metric `rag_index_lag_seconds` |
| `arivien-rag` unhealthy | Index older than 3 minutes | Log of `arivien-rag-indexer` |
| A document is not found | Wrong folder, or no `##` heading | [site-docs/README.md](../site-docs/README.md) |
| "I do not know" for a clear question | A word is unknown | Add it to `semantics/glossary.ttl`, raise its version |

Metrics: `rag_queries_total`, `rag_abstain_total`, `rag_citations_total`,
`rag_retrieval_latency_ms`, `rag_rerank_latency_ms`, `rag_index_lag_seconds`, `rag_eval_*`.

## 12. Where each piece lives in code

| Piece | File |
|---|---|
| Question to way and filters | `crates/rag/src/question.rs` |
| Index, sentences, summaries | `crates/rag/src/index.rs` |
| Words, vectors, hiding of numbers | `crates/rag/src/text.rs` |
| Search, compare, correct, answer | `crates/rag/src/lib.rs` |
| Evaluation | `crates/rag/src/eval.rs`, `tests/rag-golden/` |
| Services | `crates/rag/src/bin/` |
| Settings and sentences | `semantics/rag/` |
| Scope rule | `policies/rego/retrieval_scope.rego` |
| Screen | tab "Ask" in `crates/console/src/app.js` |
