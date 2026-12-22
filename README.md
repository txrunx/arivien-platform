# Arivien Platform

Turns what cameras see into few, explained alerts, on the customer's own computer.
Frigate detects. Rust services give events a meaning, check them with fixed rules, and
let a tightly limited agent prepare alerts. A person decides what matters.

```
Frigate ─▶ normalizer ─▶ guardrails ─▶ harness ─▶ approval screen   a person decides
           meaning       pass,         budgets,   phone message     ntfy or Telegram
                         suppress,     tool
                         hold          policy
```

This is a new start, separate from the project `arivien-vision`. Version 0.2 is a working
slice of the pipeline, **not a product for customers yet**.

## Start

You need Docker with Compose, `make` and `openssl`. No camera is needed.

```bash
make up-core     # passwords, images, start
make health      # wait until everything is healthy
make smoke       # a pretend person must lead to an alert
make phone       # optional: alerts on a phone, then make phone-test
```

The approval screen is at https://localhost:8443. The user is `admin`, the password is in
`secrets/caddy_admin`. The browser warns about the self-made certificate.

More: [local setup](docs/04-local-setup.md). Last test run: [TEST_RESULTS.md](TEST_RESULTS.md).

## What is real and what is a stand-in

| Part | v0.2 | Seam |
|---|---|---|
| Frigate messages, tracking, rules, store, broker rights, budgets, tool policy | Real | |
| Approval screen with signed answers, phone alerts, reminders | Real | |
| Metrics, traces, dashboard, backup | Real | |
| Hermes agent | `MockPlanner`: one history lookup, then a fixed sentence | trait `Planner` in `crates/harness/src/lib.rs` |
| MiniCPM-V scene description | Not there. No model is used at all | same trait |
| OPA at run time | Rules in Rust. The Rego files are tested, not running | `crates/harness/src/policy.rs` |
| Redaction | Raw messages are removed. Pictures are not blurred, so none is passed on | field `redacted_snapshot_ref` |
| Cloud gateway | Only the gate, no sending | `crates/event-store/src/cloud_gate.rs` |
| Opening hours of zones | Not there | |

The profiles `agent`, `knowledge` and `cloud-gateway` are reserved names without services.

## Documents

1. [Architecture](docs/01-architecture.md)
2. [Solutions](docs/02-solutions.md)
3. [System design](docs/03-system-design.md)
4. [Local setup](docs/04-local-setup.md)
5. [Cloud setup](docs/05-cloud-setup.md)

## Ideas borrowed

| Source | Used for |
|---|---|
| inbox-zero | Rules by label, zone and time. Alerts that wait for an answer or not |
| docling | One canonical model, everything local |
| rag-zero-hallucinations | Check before the agent, hold when unsure, source in the summary, golden set |
| agentic-whatsapp-ai | Routing rules. Memory per zone |
| agents-towards-production | Policy as code, tool allow-list, bounded loops, traces |
| Harness engineering | Observation, tools, feedback, verification |
| Memory architecture | Five memory tiers, versioned procedures |
| Semantic layer and knowledge graphs | Definitions apart from facts, graph as views |
