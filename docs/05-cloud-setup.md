# Arivien Platform: cloud setup

**Covers:** the design of a later, optional cloud, and the part on the site that exists. **There is no
Arivien cloud to connect to yet.** What exists is `arivien-gateway`, which sends alerts through the
classification gate in `crates/event-store/src/cloud_gate.rs`. It was tested against a pretend cloud
on the same computer, and it is off by default. The only other service that sends anything out is
`arivien-notifier`, for phone messages, after somebody connected a phone. It uses the same gate. Status: [ledger](00-coverage.md#ps-production-system).

**Contents:** [5.1 Principles](#51-principles) · [5.2 Hybrid topology](#52-hybrid-topology) · [5.3 Site gateway responsibilities and classification gate](#53-site-gateway-responsibilities-and-classification-gate) · [5.4 Cloud component table](#54-cloud-component-table) · [5.5 IaC layout and resources](#55-iac-layout-and-resources) · [5.6 Cloud security](#56-cloud-security) · [5.7 Cost and operations controls](#57-cost-and-operations-controls) · [5.8 Setup steps](#58-setup-steps) · [5.9 Explicit cloud non-goals](#59-explicit-cloud-non-goals) · [5.10 Compliance checks](#510-compliance-checks)

| You are | Read |
|---|---|
| Installer | 5.1, nothing else to do today |
| Engineer | 5.2 to 5.5 |
| Security reviewer | 5.1, 5.3, 5.6, 5.10 |

## 5.1 Principles

1. Off by default. Each customer switches it on in writing.
2. Metadata only: no video, pictures, names, camera names or free text.
3. One way out for the cloud: `arivien-gateway`. Only it and `arivien-notifier` are on that
   network.
4. The cloud cannot start anything on site. It can propose a configuration, and the site
   accepts it. High-risk changes need a person.
5. The site works fully without it.
6. Healthcare and strict retail: no cloud.
7. Questions, answers, site documents, the index and its vectors never leave the site. The cloud
   may get three numbers only: how many questions, how many without an answer, age of the index.

## 5.2 Hybrid topology

```mermaid
flowchart LR
  subgraph site["Site"]
    alerts[("arivien/alerts/#")] --> gate{"arivien-gateway<br/>classification gate"}
    gate -->|dropped and logged| log[("log")]
    inbox["proposals inbox"] --> person([Person accepts])
  end
  subgraph cloud["Cloud control plane, per tenant"]
    ingest["Telemetry ingest"] --> db[("Metadata")] --> dash["Fleet dashboard"]
    reg["Model and config registry"]
  end
  gate -->|mTLS, metadata| ingest
  gate -.->|site asks for proposals| reg
  reg -.->|signed proposal| inbox
```

All connections start on the site. No port is opened for the cloud.

## 5.3 Site gateway responsibilities and classification gate

`arivien-gateway` (profile `cloud-gateway`, networks `arivien-core` and
`arivien-cloud-egress`) reads `arivien/alerts/#`, calls `cloud_gate::classify` and sends the
result as JSON with `POST` to `CLOUD_URL`:

- Only `https`, only with the certificate of the site (mTLS), only to a server that `ca.crt` signed.
  It follows no redirects.
- An alert counts as sent when the cloud answers with a 2xx status. Until then it waits in the
  broker, and is tried again with longer pauses, for one day (`CLOUD_GIVE_UP_S`).
- The SHA-256 of exactly what left is in the log line and in the span, so an audit can compare it
  with what the cloud received.
- The queue is the one of the broker: 100,000 messages and 14 days. When it is full, the **newest**
  message is refused. The plan wanted the oldest to go.
- **Not built:** collecting signed proposals, sampling of traces.

```bash
# .env: CLOUD_URL=https://..., CLOUD_DIR=./secrets/cloud with ca.crt, site.crt and site.key
docker compose --profile core --profile cloud-gateway up -d
```

The gate works in two steps:

1. **Drop everything** when a forbidden field is present at any depth (`raw_payload`,
   `snapshot`, `thumbnail`, `image`, `sub_label`, `plate`, `face`, `name` and others), or a
   text is longer than 256 characters, because it could be a picture.
2. **Keep only the allow-list:** `alert_id`, `trace_id`, `event_type`, `severity`,
   `requires_human_approval`, `budget_exhausted`, `steps_used`, `created_at`,
   `planner` and the three version fields.

Camera, zone and summary do not leave, because customers put names in them. `alert_id`
contains the Frigate id with its time, which is the same information as `created_at`.

## 5.4 Cloud component table

| Component | Job | Holds personal data |
|---|---|---|
| Telemetry ingest | Checks certificate and format, runs the gate a second time | No |
| Metadata store | Alerts and health per tenant and site | No |
| Fleet dashboard | Sites online, alerts per type, versions | User accounts |
| Model and config registry | Signed models (ONNX), semantics, policies | No |
| Identity | Users, roles, tenants | User accounts |
| Keys | One key per tenant | No |
| Audit log | Who looked, who proposed | User accounts |

## 5.5 IaC layout and resources

A skeleton is in [`infra/`](../infra/README.md). It creates nothing: `terraform plan` stops with a
message. It was not run, because Terraform is not installed here.

```text
infra/
├── modules/{network,ingest,metadata,dashboard,registry,identity,kms}/
└── environments/{staging,production}/
```

| Module | Resources |
|---|---|
| `network` | Private network, load balancer with mTLS |
| `ingest` | Container service with 2 or more instances, queue |
| `metadata` | PostgreSQL with row-level security, backups |
| `dashboard` | Container service, web firewall |
| `registry` | Object storage with versions, signing key |
| `identity` | User pool with MFA, roles per tenant |
| `kms` | One key per tenant, rotation each year |

## 5.6 Cloud security

- **mTLS:** one certificate per site, 90 days, can be withdrawn at once.
- **Tenant isolation:** the tenant comes from the certificate, never from the message.
  Row-level security in the database, and a test that tries to read another tenant.
- **Keys:** one per tenant. Deleting the key makes the tenant's data unreadable.
- **Residency:** one region per tenant, for India an Indian region. No copies elsewhere.
- **People:** MFA for all, short access for support, everything in the audit log.

## 5.7 Cost and operations controls

- Budget with alerts at 50, 80 and 100 percent, per environment.
- Limit of messages per site, then the gateway waits.
- Metadata is deleted after 90 days unless the contract says otherwise.
- Alarm when a site is silent for 15 minutes.
- Prices are not given here: they depend on provider, region and number of sites.

## 5.8 Setup steps

To be followed when the parts exist. Each step has a check.

1. Get written permission from the customer. Check: signed document for this site.
2. Create the environment with `terraform apply`. Check: `terraform plan` shows no change.
3. Create the tenant and its key. Check: the isolation test fails to read it from another
   tenant.
4. Issue the site certificate. Check: a connection without it is refused.
5. Put the certificate into `certs/` on the site. Check: file rights.
6. Start the profile `cloud-gateway`. Check: `make health`.
7. Run the compliance checks in 5.10. Check: all pass.
8. Trigger a test alert. Check: it appears in the dashboard without camera or zone.
9. Disconnect the internet. Check: `make smoke` still passes on site.
10. Withdraw the certificate. Check: nothing arrives any more. Then issue a new one.

## 5.9 Explicit cloud non-goals

- No video or pictures, not even for support or training.
- No live view from outside.
- No remote control of doors, cameras or tools.
- No agent in the cloud that acts on a site.
- No shared data between customers.

## 5.10 Compliance checks

| No. | Check | Expected | Today |
|---|---|---|---|
| 1 | Give the gate a payload with `raw_payload` | Dropped | Tested: `private_data_drops_the_whole_payload` |
| 2 | With a picture field at any depth | Dropped | Tested, same test |
| 3 | With a person's name in `sub_label` | Dropped | Tested, same test |
| 4 | With a long text that could be a picture | Dropped | Tested, same test |
| 5 | With camera and summary | Both removed | Tested: `only_listed_fields_leave` |
| 6 | Try the internet from `arivien-core` | No connection | The network is `internal` |
| 7 | Record what the gateway sends | Only allow-listed fields | Tested with a pretend cloud: `make acceptance`. For a day: when the cloud exists |
| 8 | Search the cloud store for forbidden fields | Nothing | When the cloud exists |
