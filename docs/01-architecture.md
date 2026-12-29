# Arivien Platform: architecture

**Covers:** the parts, how data flows, who may talk to whom, and why. Version 0.7.0.
**Does not cover:** details of each part ([03-system-design.md](03-system-design.md)) and what is
missing ([00-coverage.md](00-coverage.md)). **Later** means planned and not running today.

**Contents:** [1.1 Purpose & constraints](#11-purpose--constraints) · [1.2 Layer map](#12-layer-map) · [1.3 Canonical data flow](#13-canonical-data-flow) · [1.4 Knowledge plane](#14-knowledge-plane) · [1.5 Deployment topologies](#15-deployment-topologies) · [1.6 ADR table](#16-adr-table) · [1.7 Network and trust boundaries](#17-network-and-trust-boundaries)

| You are | Read |
|---|---|
| Installer | 1.2, 1.5 |
| Engineer | all, then [03](03-system-design.md) |
| Security reviewer | 1.1, 1.6, 1.7, then [SECURITY.md](../SECURITY.md) |

## 1.1 Purpose & constraints

Arivien turns what cameras see into few, explained alerts for small and medium
businesses. It runs on the customer's own computer.

1. Frigate is the only detection pipeline.
2. Only the normalizer reads `frigate/events`.
3. Fixed rules decide pass, suppress, hold or abstain. No AI model does.
4. The agent works inside hard budgets for steps, tokens, cost and time.
5. When something is missing, events are held and tools are denied.
6. Personal data is removed before an agent sees an event.
7. Business meaning is versioned configuration, not code.
8. The agent proposes, the policy decides, the harness executes.
9. The cloud is optional and gets selected metadata only. Phone messages pass the same gate.
10. Everything runs in containers.
11. Formal rules (SHACL) and permissions (OPA) are separate, and both must agree.
12. An answer to a question names its sources, or says "I do not know".

## 1.2 Layer map

```mermaid
flowchart TB
  cam([Cameras])
  subgraph site["Site computer, Docker Compose"]
    subgraph edge["network arivien-edge"]
      frigate["frigate"]
    end
    mqtt[("mosquitto")]
    subgraph core["network arivien-core, no internet"]
      norm["arivien-normalizer<br/>L1 normalization"]
      guard["arivien-guardrails<br/>L2 fixed rules, redaction"]
      red["arivien-redactor<br/>L2 blurred pictures"]
      harness["arivien-harness<br/>L3 agent loop, XC-2 tools"]
      valid["arivien-semantic-validator<br/>SHACL, ontology"]
      opa["opa<br/>L0 permissions"]
      ix["arivien-rag-indexer"]
      rag["arivien-rag<br/>XC-3 questions with sources"]
      store[("arivien-store<br/>XC-1 memory, KP-2 graph views")]
      sem[/"semantics/<br/>KP-1 meaning, KP-2 ontology"/]
      pol[/"policies/<br/>L0 policy"/]
    end
    subgraph obs["network arivien-obs, no internet"]
      watch["otel-collector, prometheus, grafana<br/>L4 observability"]
    end
    console["arivien-console<br/>approval screen"]
    settings["arivien-settings<br/>login, users, settings"]
    home["arivien-home"]
    notifier["arivien-notifier<br/>gate, phone messages"]
    caddy["caddy<br/>TLS and login"]
  end
  person([Person])
  phone([Phone, over the Arivien app, ntfy or Telegram])
  ha([Home Assistant])
  cam --> frigate --> mqtt
  mqtt -->|frigate/events| norm -->|normalized| guard -->|guarded| harness
  sem --> norm & guard
  pol --> opa & valid
  guard & harness -->|"does it make sense?"| valid
  harness & rag -->|"is it allowed?"| opa
  frigate -->|picture| red -->|blurred| harness & console
  harness -.->|"next step?"| model["arivien-model<br/>way to a local model, optional"]
  mqtt -.->|alerts| gw["arivien-gateway<br/>gate, mTLS, optional"] -.-> cloud([Cloud, later])
  store --> ix --> rag
  harness -->|"what happened before?"| rag
  norm & guard & harness --> store
  harness -->|pending, notify| notifier --> phone --> person
  store --> console -->|reminder| notifier
  caddy --> console -->|"Ask"| rag
  caddy -->|"who is it?"| settings -->|cameras, areas| frigate
  settings -->|rules, hours| sem
  harness -->|pending, notify| home --> ha
  norm & guard & harness -.-> watch
  person --> caddy --> watch
```

Events and alerts go through `mosquitto`. Only questions with a direct answer (to
`arivien-semantic-validator`, `opa` and `arivien-rag`) go over HTTP inside `arivien-core`.

| ID | Layer | Built as |
|---|---|---|
| L3 | Approval by a person | `arivien-console`, signed answers |
| L0 | Scope and policy | `opa` with `policies/rego`, list in `policies/policy.json` |
| L1 | Normalization and ontology | `arivien-normalizer` |
| KP-1 | Semantic layer | `semantics/*.yaml`, glossary `glossary.ttl` (SKOS) |
| KP-2 | Knowledge graph | Ontology (OWL), site graph (RDF), SQL views `kg_nodes`, `kg_edges` |
| L2 | Guardrails | `arivien-guardrails`, `arivien-redactor` |
| L3 | Agent and harness | `arivien-harness` with fixed steps, or a local language model (`PLANNER=hermes`) |
| XC-1 | Memory | Five tiers, see 3.7 |
| XC-2 | Tooling | Risk classes, argument schemas, check before each tool |
| XC-3 | Questions with sources | `arivien-rag`, `arivien-rag-indexer`, see [06-rag.md](06-rag.md) |
| Shell | Formal checks | `arivien-semantic-validator` with `policies/shacl` |
| L4 | Data, security, observability | SQLite, broker rights, metrics, traces |
| PS | Production system | Budgets, queues in the broker, drift alert, golden set |

## 1.3 Canonical data flow

```mermaid
sequenceDiagram
  participant F as frigate
  participant N as normalizer
  participant G as guardrails
  participant H as harness
  participant P as person
  F->>N: frigate/events (new, update, end)
  Note over N: follow the object, count time, find its meaning
  N->>G: NormalizedEvent with trace_id and raw_payload
  Note over G: rules, remove raw_payload,<br/>then the shapes (SHACL)
  G->>H: decision and redacted event
  Note over H: only pass goes on.<br/>Each tool: arguments, shapes, OPA
  H->>P: alert, on the phone and on the screen
  P->>H: answer, signed and stored
```

A question takes another way: screen, `arivien-rag`, OPA, index, answer with sources. It
reads and never changes anything.

Each stage stores its result first or holds the event, and uses the same `trace_id`.

## 1.4 Knowledge plane

The semantic layer says what things mean: which zones are restricted, how long loitering
takes. The graph says what happened: event X occurred in zone Y, alert Z was raised by it.
The rules use the first. The agent asks both through narrow tools, never with SQL.

From word to action: `lorry` is the concept `Truck` (SKOS), a truck is a vehicle (OWL), the loading
dock is in the site `main` (RDF), and a notification about a high-risk event needs an approval
(SHACL). `make trace EVENT=...` prints this way for one event.

## 1.5 Deployment topologies

| Topology | Profiles | State |
|---|---|---|
| Local, one site | `core`, `frigate`, `obs` | Works |
| Local plus metadata in the cloud | also `cloud-gateway` | Gateway works, tested against a pretend cloud. **There is no cloud yet** |
| Several sites | Each site as above, one cloud overview | **Later** |

Each site works alone. Losing the internet does not stop alerts on site.

## 1.6 ADR table

Numbers 1 to 15 are from version 0.2, the others from 0.4 and later.

| No. | Decision | Why | Price |
|---|---|---|---|
| 1 | Frigate is the only detector | Mature and open source, one truth | We depend on its message format, in one crate only |
| 2 | One normalizer, enforced by broker rights | A rule nobody can break by accident | One more service |
| 3 | Fixed rules before the agent | Repeatable and explainable, works without AI | Rules must be tuned per site |
| 4 | Fail-closed: hold, do not pass | No alert without a checked basis | Somebody must watch held events |
| 5 | SQLite in WAL mode | No database server to look after | One computer only |
| 6 | Raw messages in a separate volume | The harness cannot read names by mistake | Two files to back up |
| 7 | Everything in Docker Compose, pinned by digest | Same result on every site, easy return to an old version | Updates are a deliberate step |
| 8 | At-least-once delivery, confirmed after the work | Nothing is lost while a service is down | Repeats must be recognised |
| 9 | Policy list as JSON, read by Rust and by OPA | The stricter answer counts, so one broken reader cannot allow anything | The logic exists twice |
| 10 | Knowledge graph as SQL views | Cannot differ from the facts | No graph search language |
| 11 | Budgets used up means a person decides | A stopped agent never hides an alert | More work for people when budgets are too small |
| 12 | Traces sent with a few lines of own code | No large library | Only simple spans |
| 13 | Phone service apart from the approval screen | The part with internet has no database, the part with the database has no internet | Two small services |
| 14 | Caddy proves itself to the console with a key | No service inside, and no agent, can approve an alert | One more secret |
| 15 | Approval only on the site's own screen, not in the chat app | Nobody outside can answer through ntfy or Telegram | The phone must reach the site |
| 16 | ADR-11 of the plan: formal shell (SKOS, OWL, RDF, SHACL) beside OPA | OPA says who may do what. SHACL says whether the data makes sense. Neither can do the other's work | One more service, two languages for rules |
| 17 | Validator in Rust, with the part of SHACL and OWL-RL that our files use | Under 1 ms for a check, 3 MB of memory, no Python | Not a full SHACL engine. An unknown constraint stops the service instead of being ignored |
| 18 | RAG store: SQLite with FTS5, vectors compared one by one | One file, nothing to look after, exact results | Slower from about 100,000 entries, not measured |
| 19 | Vectors from words and letters, no trained model | Nothing to download, same result everywhere | No knowledge of meaning. The glossary must have the words |
| 20 | RAG belongs to the profile `core` | The agent uses it, and people need it every day | Two more services, about 5 MB of memory together |
| 21 | One crate and one image for index, answers and evaluation | They must use the same words and vectors | - |
| 22 | Caddy belongs to `core` | Without a login nobody may answer an alert | - |
| 23 | A camera hangs in one zone but may see several | One picture often shows two areas, and that is correct | The plan asked for one zone per camera |
| 24 | One alert of a kind for each camera and zone in 30 seconds | A camera often loses a person and finds "somebody new" a moment later | A second person in that time causes no second alert. `cooldown_s: 0` switches it off |
| 25 | A policy names the main versions of the definitions it was written for | A zone with a new meaning must not keep old permissions | Somebody has to change a number after each main version |
| 26 | JSON Schema files are written by hand and compared with real records in tests | They can be read without Rust, and cannot become wrong unnoticed | Two places to change |
| 27 | A text about a picture can add a person, never remove one | The model is wrong too often to calm anybody | Some alerts wait for a person without need |
| 28 | Settings are made on the screen, and every other file is made from them | A customer cannot edit YAML in four places, and one source cannot disagree with itself | A change of cameras starts Frigate again, about half a minute without detection |
| 29 | Own login service in front of everything, asked by Caddy | Roles, sign-out and one login for screen, recorder and dashboards | When it does not answer, nobody comes in |
| 30 | Home Assistant only hears about alerts | An answer needs a person with a login. A home network proves nothing | Answering from Home Assistant is not possible |
| 31 | The camera search runs alone, without secrets | It is the only part of the settings that reaches the network of the customer | One more small service |
| 32 | Live video goes straight from Frigate through Caddy to the browser, after the login check | No service of ours has to copy video, and the camera is asked only while somebody looks | A connection ends after ten minutes, so that a login that has ended is noticed. The page connects again |
| 33 | New areas are given to the running Frigate | A technician draws, walks through the area and sees the result at once | It depends on a function of Frigate 0.18. When it refuses, Frigate starts again as before |

## 1.7 Network and trust boundaries

| Network | Members | Internet |
|---|---|---|
| `arivien-edge` | `frigate`, `mosquitto`, `caddy`, `arivien-model` | Yes, Frigate must reach cameras |
| `arivien-pictures` | `frigate`, `arivien-redactor`, `arivien-settings` | No |
| `arivien-core` | `mosquitto`, five pipeline services, `arivien-redactor`, `arivien-gateway`, `arivien-model`, `arivien-semantic-validator`, `opa`, `arivien-rag`, test services | No |
| `arivien-front` | `caddy`, `arivien-console`, `arivien-settings` | No |
| `arivien-find` | `arivien-settings`, `arivien-finder` | No |
| `arivien-lan` | `arivien-finder`, `arivien-home`; `home-stub` in tests | Yes, they must reach the network of the customer |
| `arivien-obs` | all Rust services, `otel-collector`, `prometheus`, `grafana`, `caddy` | No |
| `arivien-cloud-egress` | `arivien-notifier`, `arivien-gateway`; `phone-stub`, `site-stub` in tests | Yes |

`arivien-store` has no network at all. Caddy is on `arivien-edge` because a published port
needs a network that is not internal.

| Boundary | Protection |
|---|---|
| Camera to site | Own camera network, to be set up on site |
| Raw to redacted | Guardrails remove `raw_payload`. Broker rights and volumes keep it away from the harness |
| Picture to agent, screen and model | `arivien-redactor` gives out blurred pictures only |
| Decision to action | Shapes, OPA and an approval by a person |
| Question to data | OPA scope rule. `arivien-rag` sees the index, not the event store |
| Site to people | Caddy with TLS, `arivien-settings` with login and roles |
| Site to Home Assistant | One direction. Names of areas and cameras and the blurred picture, with a password and without TLS |
| Site to phone service | `cloud_gate`: an allow-list. Zone and camera only with `PHONE_DETAILS=on` |
| Site to cloud | The same gate, then mTLS. Off by default |
