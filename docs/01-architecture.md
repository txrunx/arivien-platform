# Arivien Platform: architecture

Version 0.2.0. **Later** means planned, with a seam in the code, and not running today.

## 1.1 Purpose & constraints

Arivien turns what cameras see into few, explained alerts for small and medium
businesses. It runs on the customer's own computer.

1. Frigate is the only detection pipeline.
2. Only the normalizer reads `frigate/events`.
3. Fixed rules decide pass, suppress or hold. No AI model does.
4. The agent works inside hard budgets for steps, tokens, cost and time.
5. When something is missing, events are held and tools are denied.
6. Personal data is removed before an agent sees an event.
7. Business meaning is versioned configuration, not code.
8. The agent proposes, the policy decides, the harness executes.
9. The cloud is optional and gets selected metadata only. Phone messages pass the same gate.
10. Everything runs in containers.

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
      harness["arivien-harness<br/>L3 agent loop, XC-2 tools"]
      store[("arivien-store<br/>XC-1 memory, KP-2 graph views")]
      sem[/"semantics/*.yaml<br/>KP-1 meaning"/]
      pol[/"policies/<br/>L0 policy"/]
    end
    subgraph obs["network arivien-obs, no internet"]
      watch["otel-collector, prometheus, grafana<br/>L4 observability"]
    end
    console["arivien-console<br/>approval screen"]
    notifier["arivien-notifier<br/>gate, phone messages"]
    caddy["caddy<br/>TLS and login"]
  end
  person([Person])
  phone([Phone, over ntfy or Telegram])
  cam --> frigate --> mqtt
  mqtt -->|frigate/events| norm -->|normalized| guard -->|guarded| harness
  sem --> norm & guard
  pol --> harness
  norm & guard & harness --> store
  harness -->|pending, notify| notifier --> phone --> person
  store --> console -->|reminder| notifier
  caddy --> console
  norm & guard & harness -.-> watch
  person --> caddy --> watch
```

The arrows between the Rust services all go through `mosquitto`.

| ID | Layer | In v0.2 |
|---|---|---|
| L3 | Approval by a person | `arivien-console`, signed answers |
| L0 | Scope and policy | `policies/policy.json`, Rego twins with tests |
| L1 | Normalization and ontology | `arivien-normalizer` |
| KP-1 | Semantic layer | `semantics/*.yaml` |
| KP-2 | Knowledge graph | SQL views `kg_nodes`, `kg_edges` |
| L2 | Guardrails | `arivien-guardrails` |
| L3 | Agent and harness | `arivien-harness` with a mock planner |
| XC-1 | Memory | Five tiers, see 3.7 |
| XC-2 | Tooling | Risk classes and policy in the harness |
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
  Note over G: rules, then remove raw_payload
  G->>H: decision and redacted event
  Note over H: only pass goes on
  H->>P: alert, on the phone and on the screen
  P->>H: answer, signed and stored
```

Each stage stores its result first or holds the event, and uses the same `trace_id`.

## 1.4 Knowledge plane

The semantic layer says what things mean: which zones are restricted, how long loitering
takes. The graph says what happened: event X occurred in zone Y, alert Z was raised by it.
The rules use the first. The agent asks both through narrow tools, never with SQL.

## 1.5 Deployment topologies

| Topology | Profiles | State |
|---|---|---|
| Local, one site | `core`, `frigate`, `obs` | v0.2 |
| Local plus metadata in the cloud | also `cloud-gateway` | **Later.** The gate exists and is tested |
| Several sites | Each site as above, one cloud overview | **Later** |

Each site works alone. Losing the internet does not stop alerts on site.

## 1.6 ADR table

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
| 9 | Policy list as JSON, read by Rust and by Rego | One list, two readers | Logic exists twice until OPA runs |
| 10 | Knowledge graph as SQL views | Cannot differ from the facts | No graph search language |
| 11 | Budgets used up means a person decides | A stopped agent never hides an alert | More work for people when budgets are too small |
| 12 | Traces sent with a few lines of own code | No large library | Only simple spans |
| 13 | Phone service apart from the approval screen | The part with internet has no database, the part with the database has no internet | Two small services |
| 14 | Caddy proves itself to the console with a key | No service inside, and no agent, can approve an alert | One more secret |
| 15 | Approval only on the site's own screen, not in the chat app | Nobody outside can answer through ntfy or Telegram | The phone must reach the site |

## 1.7 Network and trust boundaries

| Network | Members | Internet |
|---|---|---|
| `arivien-edge` | `frigate`, `mosquitto`, `caddy` | Yes, Frigate must reach cameras |
| `arivien-core` | `mosquitto`, five Rust services, `mock-camera`, `mosquitto-sub` | No |
| `arivien-front` | `caddy`, `arivien-console` | No |
| `arivien-obs` | five Rust services, `otel-collector`, `prometheus`, `grafana`, `caddy` | No |
| `arivien-cloud-egress` | `arivien-notifier`, later `arivien-gateway`; `phone-stub` in tests | Yes |

`arivien-store` has no network at all. Caddy is on `arivien-edge` because a published port
needs a network that is not internal.

| Boundary | Protection |
|---|---|
| Camera to site | Own camera network, to be set up on site |
| Raw to redacted | Guardrails remove `raw_payload`. Broker rights and volumes keep it away from the harness |
| Decision to action | Tool policy, approval by a person |
| Site to people | Caddy with TLS and a login |
| Site to phone service | `cloud_gate`: an allow-list. Zone and camera only with `PHONE_DETAILS=on` |
| Site to cloud | The same gate. Later |
