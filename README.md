# Arivien Platform

[![CI](https://github.com/txrunx/arivien-platform/actions/workflows/ci.yml/badge.svg)](https://github.com/txrunx/arivien-platform/actions/workflows/ci.yml)

Turns what cameras see into few, explained alerts, on the customer's own computer.
Frigate detects. Rust services give events a meaning, check them with fixed rules, and
let a tightly limited agent prepare alerts. A person decides what matters.

Everything is set up on the screen: test a camera, draw areas on its picture, choose a ready
setup for a mall, pharma plant, factory, warehouse, hospital or office, scan a code for the
phone, connect Home Assistant, give each person a login.

```
Frigate ─▶ normalizer ─▶ guardrails ─▶ harness ─▶ screen            a person decides
           meaning       pass,         budgets,   phone             app, ntfy, Telegram
                         suppress,     tool       Home Assistant    lamps, sirens
                         hold,         policy
                         abstain
```

Then ask: "What happened last night?" The answer names its sources, or says that it does not know.

This is a new start, separate from the project `arivien-vision`. Version 0.7 can be installed and
set up without editing a file. **It has not run at a customer yet**: it was tested with one webcam
and pretend cameras. Try it at one site for two weeks before you rely on it.

## Start

You need Docker with Compose, `make` and `openssl`.

```bash
sh scripts/install.sh --network    # starts everything, prints the address and what to do next
```

Sign in as `admin` with the password that the installer shows. The page Overview leads through the
rest. Guide: [settings and daily use](docs/07-settings.md).

For developers, without a camera:

```bash
make up-core     # passwords, images, start
make health      # wait until everything is healthy
make smoke       # a pretend person must lead to an alert
make settings-test   # settings, roles and Home Assistant
make backup-test     # backups are encrypted and can be restored
```

The screen is at https://localhost:8443. The browser warns about the self-made certificate, until you
load it from the login page and trust it.

More: [local setup](docs/04-local-setup.md). Last test run: [TEST_RESULTS.md](TEST_RESULTS.md).

## What is real and what is a stand-in

| Part | v0.7 | More |
|---|---|---|
| Settings page, users with roles, reports | Real | [07](docs/07-settings.md) |
| Cameras of known brands, search, ONVIF | Built, **not tried on real cameras of these brands** | [7.2](docs/07-settings.md#72-cameras) |
| Live video, recordings | Real, tried with a webcam stream. **Not with network cameras, H.265 or Safari** | [7.11](docs/07-settings.md#711-live-and-recordings) |
| Home Assistant | Real, tested with an MQTT broker and **not with a real Home Assistant** | [7.6](docs/07-settings.md#76-home-assistant) |
| Frigate messages, tracking, opening hours, rules, store, broker rights | Real | [3.4](docs/03-system-design.md#34-normalizer-behavior) |
| Formal checks: glossary, ontology, site graph, shapes | Real, our own engine for a part of the standards | [3.16](docs/03-system-design.md#316-semantic-validation-pipeline) |
| Permissions with OPA, check before each tool | Real | [3.17](docs/03-system-design.md#317-pre-tool-use-hook) |
| Questions with sources | Real, with stored sentences and simple vectors, no language model | [06-rag.md](docs/06-rag.md) |
| Arivien app: alerts on the phone, encrypted | Real as an installed web page, tested with a pretend push service. **Not on a real phone, not in the app stores** | [7.5](docs/07-settings.md#75-phone) |
| Screen with signed answers, phone alerts, reminders | Real | [3.6](docs/03-system-design.md#36-harness-design) |
| Metrics, traces, dashboard, backup | Real | [3.11](docs/03-system-design.md#311-observability--metrics-list) |
| Pictures in alerts | Real, blurred until somebody asks for the clear one. Measured with 42 public photos, not on a site | [3.23](docs/03-system-design.md#323-pictures) |
| Tickets after an approval | Real, inside Arivien. No other ticket system is connected | [3.6](docs/03-system-design.md#36-harness-design) |
| Agent | **By default a stand-in:** `MockPlanner`, a fixed script. A local language model can take its place. It ran live with a small one, not with a Hermes model | [4.14](docs/04-local-setup.md#414-a-local-language-model) |
| Description of a scene (MiniCPM-V) | **Off.** Connected and tried: the small model saw nothing useful in blurred pictures | [4.14](docs/04-local-setup.md#414-a-local-language-model) |
| Cloud | The gateway is real and was tested against a pretend cloud. **There is no cloud** | [05](docs/05-cloud-setup.md) |

Of 137 capabilities 94 are built, 22 partly, 1 is prepared and 20 are left out for
now, each with its reason: [the list](docs/00-coverage.md).

## Documents

0. [Coverage and gaps](docs/00-coverage.md): what is built and what is not
1. [Architecture](docs/01-architecture.md)
2. [Solutions](docs/02-solutions.md)
3. [System design](docs/03-system-design.md)
4. [Local setup](docs/04-local-setup.md)
5. [Cloud setup](docs/05-cloud-setup.md)
6. [Questions with sources (RAG)](docs/06-rag.md)
7. [Settings and daily use](docs/07-settings.md)
8. [Security rubric](docs/08-security-rubric.md): points for an installation, and what is missing

The data contracts are JSON Schema files in [schemas/](schemas).

Also: [security](SECURITY.md), [contributing](CONTRIBUTING.md), [licence](LICENSE).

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
| rag-ecosystem | Order of the parts for questions, shape of the documents |
| W3C SKOS, OWL, RDF, SHACL | Formal checks beside OPA |
| Semantic layer and knowledge graphs | Definitions apart from facts, graph as views |
