# Arivien Platform: local setup

**Covers:** installing, setting up, testing and repairing one site. **Does not cover:** why it is built
this way ([01-architecture.md](01-architecture.md)). The sizes in 4.1 are estimates, not
measurements, and no real camera has been connected yet.

**Contents:** [4.1 Hardware sizing by camera count](#41-hardware-sizing-by-camera-count) · [4.2 OS and base packages](#42-os-and-base-packages) · [4.3 Complete Compose file with profiles](#43-complete-compose-file-with-profiles) · [4.4 Frigate config essentials](#44-frigate-config-essentials) · [4.5 .env.example](#45-envexample) · [4.6 Secrets provisioning](#46-secrets-provisioning) · [4.7 Security hardening checklist](#47-security-hardening-checklist) · [4.8 Semantics and policies](#48-semantics-and-policies) · [4.9 Golden-set and regression](#49-golden-set-and-regression) · [4.10 Smoke tests](#410-smoke-tests) · [4.11 Backup/restore](#411-backuprestore) · [4.12 Troubleshooting table](#412-troubleshooting-table) · [4.13 Make target reference](#413-make-target-reference)

| You are | Read |
|---|---|
| Installer | all, in this order |
| Engineer | 4.3, 4.8 to 4.10, 4.13 |
| Security reviewer | 4.6, 4.7, 4.11 |

## 4.1 Hardware sizing by camera count

Starting points for planning. They were **not measured** with this version: measure on
site with the customer's cameras before you promise anything.

| Cameras (1080p, detection at 5 fps) | Computer | Detection | Memory | Disk for 7 days of motion video | `FRIGATE_SHM` |
|---|---|---|---|---|---|
| 1 to 4 | Intel N100 or similar | Intel graphics (OpenVINO) | 8 GB | 500 GB | 256mb |
| 5 to 10 | Intel Core i5 | Intel graphics or Coral | 16 GB | 1 to 2 TB | 640mb |
| 11 to 20 | Intel Core i7 | GPU or two accelerators | 32 GB | 4 TB | 1280mb |
| Later, with MiniCPM-V | plus NVIDIA GPU, 12 GB or more | | 32 GB | | |

The Arivien services themselves are small. Frigate decides the size.

## 4.2 OS and base packages

- Ubuntu 24.04 or newer, or Windows with WSL2 and Ubuntu.
- Docker with Compose 2.20 or newer, `make`, `openssl`, `git`.

```bash
sudo apt-get install -y docker.io docker-compose-v2 docker-buildx make openssl git
```

Run the `make` commands with `sudo`, or as a user in the group `docker`. Members of that
group have full control of the computer, so choose them with care.

## 4.3 Complete Compose file with profiles

There is one file: [`docker-compose.yml`](../docker-compose.yml) in the root of the
repository. `compose.local.yml` only includes it.

| You want | Command |
|---|---|
| The pipeline only | `make up-core` |
| The full site | `make up-full` |
| The pipeline with a pretend camera | `make up-core`, then `docker compose --profile core --profile dev up -d` |
| See alerts as they come | `docker compose --profile core --profile dev logs -f mosquitto-sub` |

| Profile | Services |
|---|---|
| `core` | `mosquitto`, `arivien-normalizer`, `arivien-guardrails`, `arivien-harness`, `arivien-console`, `arivien-notifier`, `arivien-semantic-validator`, `opa`, `arivien-rag`, `arivien-rag-indexer`, `arivien-store`, `caddy` |
| `frigate` | `frigate` |
| `obs` | `otel-collector`, `prometheus`, `grafana` |
| `dev` | `mock-camera`, `mosquitto-sub`, `phone-stub` |

| Address | Shows | Login |
|---|---|---|
| `https://localhost:8443` | Approval screen, tab "Ask" | `admin` and those made with `make user` |
| `https://localhost:8444` | Frigate | Its own |
| `https://localhost:8445` | Dashboards | Same as the approval screen |

## 4.4 Frigate config essentials

Edit `configs/frigate/config.yml`:

1. Set the camera address and `enabled: true`. Use the camera's second, smaller stream
   for detection. Address with password: see 4.6.
2. Choose a detector. The example uses the processor, which is enough for one camera.
3. Draw zones in Frigate and copy them to the file. **The names must exist in
   `semantics/zones.yaml`**, otherwise the guardrails hold the events.
4. For Intel graphics or a Coral, remove the comment before `devices:` in
   `docker-compose.yml`.

Frigate opens at `https://localhost:8444` with its own login. Its first password is in
`docker compose --profile frigate logs frigate`.

## 4.5 .env.example

`make up-core` copies it to `.env` once.

| Setting | Default | Meaning |
|---|---|---|
| `TZ` | `Asia/Kolkata` | Time zone |
| `ARIVIEN_VERSION` | `0.4.0` | Image version |
| `MIN_DURATION_S` | empty | For tests. Empty means `semantics/thresholds.yaml` |
| `TRACK_TIMEOUT_S` | `300` | Silence after which an object counts as gone |
| `HARNESS_MAX_STEPS`, `_TOKENS`, `_COST_USD`, `_SECONDS` | 8, 4000, 0.05, 20 | Budgets for one event |
| `PHONE_FOR` | `pending` | `all` also sends information |
| `PHONE_DETAILS` | `off` | `on` adds zone, camera and duration to the message |
| `ARIVIEN_URL` | empty | Address that opens when you tap the message |
| `REMIND_AFTER_S` | `300` | One reminder without an answer. `0` = never |
| `RETAIN_DAYS` | `0` | Events, decisions, alerts and answers older than this are deleted. `0` = never |
| `RAW_RETAIN_DAYS` | `30` | The same for raw camera messages |
| `RAG_INDEX_EVERY_S` | `10` | Seconds between two looks for new entries |
| `RAG_KEEP_QUESTIONS_DAYS` | `30` | How long questions are kept |
| `MOCK_PAUSE_S` | `20` | Pretend camera: seconds between two rounds |
| `BACKUP_EVERY_S`, `BACKUP_KEEP` | 86400, 14 | Backup rhythm and number |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | empty | `make up-full` sets it |
| `EDGE_BIND` | `127.0.0.1` | `0.0.0.0` opens the dashboards to the network |
| `FRIGATE_SHM` | `256mb` | About 64 MB per 1080p camera |
| `FRIGATE_MEMORY` | `4g` | Most memory for Frigate |

## 4.6 Secrets provisioning

`make secrets` makes random passwords and a certificate. It never replaces existing
files. `make up-core` runs it for you.

- Approval screen and dashboards: user `admin`, password in `secrets/caddy_admin`.
- Each person who answers alerts gets a login of their own: `make user LOGIN=asha`. The
  name is stored with each answer. To remove one, delete the line in
  `secrets/caddy_users` and restart `caddy`.

**Phone with ntfy:** `make phone`, follow the three steps it prints. Whoever knows the
topic can read the messages. Your own ntfy server: `NTFY_SERVER=https://... make phone`.

**Phone with Telegram:** make a bot with @BotFather, write a message to it, and put this in
`secrets/phone.json`:

```json
{"telegram": {"token": "123456:ABC...", "chat": "987654321"}}
```

The chat number is in `https://api.telegram.org/bot<token>/getUpdates`. Check both ways with
`make phone-test`. No restart is needed.

**Answer on the phone:** the phone must reach the computer. In the same network set
`EDGE_BIND=0.0.0.0` and `ARIVIEN_URL=https://<address of the computer>:8443`, then
`make up-core`. From outside use a VPN. Do not open the port in the router.

Other secrets:

- New passwords: delete the files in `secrets/`, run `make secrets`, then `make down` and
  `make up-core`.
- A camera password does not belong in `configs/frigate/config.yml`, which is in Git. Put
  it in `secrets/frigate_camera`, add a secret with the target
  `FRIGATE_CAMERA_PASSWORD` to the `frigate` service, and write
  `rtsp://user:{FRIGATE_CAMERA_PASSWORD}@address/stream`.
- The certificate is self-signed, so the browser warns. Put your own at
  `certs/server.crt` and `certs/server.key`.

## 4.7 Security hardening checklist

Done by this repository:

- [x] No port is open to the network. Caddy listens on this computer only.
- [x] One broker password per service, each limited to its topics.
- [x] No root, read-only file systems, no capabilities, `no-new-privileges`.
- [x] The networks `arivien-core` and `arivien-obs` have no way to the internet.
- [x] The service with internet has no database. The approval screen has no internet.
- [x] Raw camera messages are on a volume of their own.
- [x] OPA answers questions only. Nobody can change a rule while it runs.
- [x] Each service has a memory limit.

To do on each customer site:

- [ ] Encrypt the disk. Volumes and backups are not encrypted by Arivien.
- [ ] Remove the user `mock-camera` from `configs/mosquitto/acl` and `scripts/init-secrets.sh`.
- [ ] Put cameras in a network of their own without internet.
- [ ] Tell the customer that phone messages pass through ntfy or Telegram, or use an own server.
- [ ] Before `EDGE_BIND=0.0.0.0`: use a trusted certificate and a firewall.
- [ ] Copy backups to another device.
- [ ] Agree how long events are kept, and tell staff about the cameras.

## 4.8 Semantics and policies

1. Change a file in `semantics/`, and **raise its `version`**.
2. A new zone goes into three files: `zones.yaml` (class, hours), `kg.rdf.ttl` (where it is) and
   `glossary.ttl` (other words for it). Then `make kg-infer`.
3. `make semantics-validate shacl-check test-golden rag-eval`. Files that disagree are refused.
4. `docker compose --profile core restart arivien-normalizer arivien-semantic-validator arivien-harness arivien-rag-indexer arivien-rag`

The guardrails read the files for each event, the normalizer only at its start. Until step
4 they can differ. Each alert carries the version that the guardrails used.

`policies/policy.json` lists tools with their risk, and events that always need a person.
Check with `make policy-check`, then `docker compose --profile core restart opa`. When the file and the
running OPA differ, the stricter answer counts.

**Opening hours:** in `zones.yaml`, in the time zone of the site:

```yaml
timezone: Asia/Kolkata
closed_on: ["2027-01-26"]
zones:
  shop_floor: { class: restricted, open: ["mon-sat 09:00-21:00"] }
```

Inside these hours a person there is normal. A `restricted` zone without `open` is always closed.

### Documents for questions

Put `.md` files into `site-docs/<site>/`, see [site-docs/README.md](../site-docs/README.md). The files
in `site-docs/main` are examples: replace them. They are found after ten seconds, or at once with
`make rag-index`.

## 4.9 Golden-set and regression

`make test-golden` shows each case with `ok` or `WRONG`. Run it after every change in
`semantics/` or the code. How to add a case: [03-system-design.md](03-system-design.md),
section 3.15.

`make rag-eval` does the same for questions, `make shacl-check` for the shapes. See
[06-rag.md](06-rag.md#9-evaluation).

## 4.10 Smoke tests

```bash
make up-core      # build and start
make health       # waits until everything is healthy
make smoke        # a pretend person must lead to an alert
make acceptance   # 41 checks: rules, shapes, questions, broken services, phone, answers
```

`make acceptance` stops and restarts services for a moment. Do not run it on a site that
is in use.

## 4.11 Backup/restore

- A backup is made when the last one is older than a day, inside the volume `backup`. It holds
  both databases, `semantics/`, `policies/`, `configs/` and `site-docs/`. Each copy is checked.
- **It holds raw camera messages, which can contain names.** Protect it.
- Not included: the index for questions, which is built again after a restore, video, `secrets/`, `certs/`, `.env`, Prometheus and Grafana data.

```bash
make backup                         # one now
make restore                        # list them
make restore FROM=20261222-230000   # put one back, services stop for a moment
docker cp "$(docker compose --profile core ps -q arivien-store)":/backup ./backup   # copy out
```

`semantics`, `policies` and `configs` are in `site.tar.gz` and are put back by hand.

## 4.12 Troubleshooting table

| You see | Reason | Do |
|---|---|---|
| `permission denied ... docker.sock` | Your user may not use Docker | `sudo make ...` |
| `mosquitto` unhealthy | Passwords and `mosquitto_users` do not match | 4.6, new passwords |
| `not authorised` in a log | A client uses a topic outside its rights | `configs/mosquitto/acl` |
| Normalizer restarts again and again | Mistake in `semantics/` | `docker compose --profile core logs arivien-normalizer` |
| No alert, decision is `suppress` | A rule failed | Query below |
| No alert, decision is `hold` | Zone unknown, no score, broken file, full disk | Query below |
| No event at all | Camera off, or no zone in Frigate | Frigate at port 8444 |
| "Phone messages do not arrive" on the screen | Internet, topic or token | `make phone-test` shows the reason |
| 502 in the browser | `obs` or `frigate` is not running | `make up-full` |
| "... could not be judged" on the screen | Events are held | `make trace EVENT=...` shows the reason |
| `arivien-semantic-validator` restarts | Files in `semantics/` or `policies/` disagree | Its log names both places |
| "The question service does not answer" | `arivien-rag` is down or its index is old | [06-rag.md](06-rag.md#11-failure-modes-and-operations) |
| `arivien-store` unhealthy | The last backup failed | `docker compose --profile core logs arivien-store` |

```bash
docker compose --profile core exec arivien-store sqlite3 -box /data/arivien.db \
  "SELECT event_id, decision, json_extract(payload,'$.reason') AS reason FROM decisions ORDER BY decided_at DESC LIMIT 10"
```

## 4.13 Make target reference

| Target | Does |
|---|---|
| `secrets` | Makes missing passwords, certificate and `.env` |
| `up-core`, `up-full` | Builds and starts |
| `down` | Stops everything. Data stays |
| `logs` | Follows all logs |
| `health` | Waits up to 90 s until all are healthy |
| `smoke`, `acceptance` | Tests on the running stack |
| `test`, `test-golden` | Rust tests. Without `cargo` they run in a container |
| `phone`, `phone-test` | Connects a phone, sends a test |
| `user LOGIN=name` | New login, or new password for it |
| `audit` | Checks the signatures of all answers |
| `backup`, `restore` | See 4.11 |
| `policy-check` | Checks and tests the Rego policies |
| `semantics-validate` | Checks YAML files and glossary |
| `shacl-check` | Checks ontology, graph and shapes with 25 cases, prints the times |
| `kg-infer` | Writes `semantics/kg.inferred.ttl` again |
| `trace EVENT=id` | How one event was understood and handled |
| `rag-index` | Builds the index for questions anew |
| `rag-eval`, `rag-eval-report` | Measures the answers, also for Prometheus |
| `lint`, `dependency-audit` | Need `clippy` and `cargo-audit` |
| `ci` | Everything that needs no running site |
