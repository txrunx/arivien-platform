# Arivien Platform: local setup

**Covers:** installing, setting up, testing and repairing one site. **Does not cover:** why it is built
this way ([01-architecture.md](01-architecture.md)). The sizes in 4.1 are estimates, not
measurements, and no network camera has been connected yet. Everything after the installation is done
on the screen: [07-settings.md](07-settings.md).

**Contents:** [4.1 Hardware sizing by camera count](#41-hardware-sizing-by-camera-count) · [4.2 OS and base packages](#42-os-and-base-packages) · [4.3 Complete Compose file with profiles](#43-complete-compose-file-with-profiles) · [4.4 Frigate config essentials](#44-frigate-config-essentials) · [4.5 .env.example](#45-envexample) · [4.6 Secrets provisioning](#46-secrets-provisioning) · [4.7 Security hardening checklist](#47-security-hardening-checklist) · [4.8 Semantics and policies](#48-semantics-and-policies) · [4.9 Golden-set and regression](#49-golden-set-and-regression) · [4.10 Smoke tests](#410-smoke-tests) · [4.11 Backup/restore](#411-backuprestore) · [4.12 Troubleshooting table](#412-troubleshooting-table) · [4.13 Make target reference](#413-make-target-reference) · [4.14 A local language model](#414-a-local-language-model)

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
| With a language model, see 4.14 | plus NVIDIA GPU, 12 GB or more | | 32 GB | | |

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
| A site for a customer | `sh scripts/install.sh --network` |
| The pipeline only | `make up-core` |
| Dashboards too | `sh scripts/install.sh --dashboards` |
| The full site | `make up-full` |
| The pipeline with a pretend camera | `make up-core`, then `docker compose --profile core --profile dev up -d` |
| See alerts as they come | `docker compose --profile core --profile dev logs -f mosquitto-sub` |

| Profile | Services |
|---|---|
| `core` | `mosquitto`, `arivien-normalizer`, `arivien-guardrails`, `arivien-harness`, `arivien-redactor`, `arivien-console`, `arivien-settings`, `arivien-finder`, `arivien-home`, `arivien-notifier`, `arivien-semantic-validator`, `opa`, `arivien-rag`, `arivien-rag-indexer`, `arivien-store`, `caddy` |
| `frigate` | `frigate` |
| `obs` | `otel-collector`, `prometheus`, `grafana` |
| `agent` | `arivien-model`, the way to a local language model. See 4.14 |
| `cloud-gateway` | `arivien-gateway`. See [05-cloud-setup.md](05-cloud-setup.md) |
| `dev` | `mock-camera`, `mosquitto-sub`, `phone-stub`, `home-stub`, `site-stub` |

| Address | Shows | Login |
|---|---|---|
| `https://localhost:8443` | The screen | `admin` and the people under Users |
| `https://localhost:8444` | Recordings (Frigate). People may look, cameras are changed on the settings page | The same |
| `https://localhost:8445` | Dashboards, only after `--dashboards` | The same |

**`install.sh` and the network.** Without `--network` only this computer can open the screen. With it,
phones and other computers in the same network can, over TLS and with a login. Do not open the port in
the router: from outside use a VPN. Use Ubuntu for a customer. With Docker in WSL the address belongs to
Windows inside, and other computers do not reach it without more settings in Windows.

## 4.4 Frigate config essentials

Cameras and areas are set on the screen. `configs/frigate/config.yml` holds the rest, above all the
hardware:

1. Choose a detector. The example uses the processor, which is enough for one camera.
2. For Intel graphics or a Coral, remove the comment before `devices:` in
   `docker-compose.yml`.
3. `docker compose --profile core restart arivien-settings`, then the same for `frigate`.

The cameras in this file count only until somebody saves on the settings page.

### Test with the webcam of this computer

For a first look without a network camera. It works on Linux, and on Windows with Docker in WSL. It
needs Python with `pip install opencv-python` (Debian and Ubuntu: `apt install python3-opencv`).

```bash
python scripts/webcam.py --check      # does the camera work? Nothing is stored
python scripts/webcam.py              # leave this window open
```

On Windows run both with the Python of Windows, not in WSL. Another camera: `--camera 1` or
`--camera /dev/video2`. On Linux with a firewall, let containers reach this computer on port 8090:
`sudo ufw allow in on docker0 to any port 8090` (a bridge of Compose has another name, see `ip link`).

Then write these two lines into `.env` (they are in `.env.example`) and start as always. Without them
the next plain `docker compose up -d` starts Frigate again without the webcam.

```bash
COMPOSE_FILE=docker-compose.yml:compose.webcam.yml
COMPOSE_PROFILES=core,frigate
```

```bash
docker compose up -d
```

The whole picture is the zone `after_hours`: a person who stays 5 seconds leads to an alert. Dogs,
cats and birds are recognised and suppressed. Video is not recorded, pictures of detections are kept
for one day in Frigate. The camera is on only while Frigate runs.
The screen shows it live with boxes, and a blurred picture on each alert. Frigate needs about 7 GB of
disk space and 1 GB of memory. Settings: [`configs/frigate/webcam.yml`](../configs/frigate/webcam.yml).

## 4.5 .env.example

`make up-core` copies it to `.env` once.

| Setting | Default | Meaning |
|---|---|---|
| `TZ` | `Asia/Kolkata` | Time zone |
| `PUSH_CONTACT` | `mailto:admin@example.com` | Whom the push services may write to about the app |
| `ARIVIEN_VERSION` | `0.7.0` | Image version. **Raise it in your own `.env` after an update** |
| `MIN_DURATION_S` | empty | For tests. Empty means `semantics/thresholds.yaml` |
| `TRACK_TIMEOUT_S` | `300` | Silence after which an object counts as gone |
| `HARNESS_MAX_STEPS`, `_TOKENS`, `_COST_USD`, `_SECONDS` | 8, 4000, 0.05, 20 | Budgets for one event |
| `PLANNER` | `mock` | Who chooses the steps. `compose.agent.yml` sets `hermes` |
| `MODEL_HOST`, `MODEL_PORT` | `host-gateway`, `9931` | Where the language model listens. `host-gateway` = this computer |
| `PICTURES_KEEP_DAYS` | `7` | Blurred pictures older than this are deleted |
| `CLOUD_URL`, `CLOUD_DIR` | empty, `./secrets/cloud` | Cloud address, and the folder with its certificates |
| `PHONE_FOR`, `PHONE_DETAILS`, `ARIVIEN_URL` | `pending`, `off`, empty | For a phone connected with `make phone`. The settings page replaces them |
| `REMIND_AFTER_S` | `300` | One reminder without an answer. `0` = never |
| `RETAIN_DAYS` | `0` | Events, decisions, alerts and answers older than this are deleted. `0` = never |
| `RAW_RETAIN_DAYS` | `30` | The same for raw camera messages |
| `RAG_INDEX_EVERY_S` | `10` | Seconds between two looks for new entries |
| `RAG_KEEP_QUESTIONS_DAYS` | `30` | How long questions are kept |
| `MOCK_PAUSE_S` | `20` | Pretend camera: seconds between two rounds |
| `BACKUP_EVERY_S`, `BACKUP_KEEP` | 86400, 14 | Backup rhythm and number |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | empty | `make up-full` sets it |
| `EDGE_BIND` | `127.0.0.1` | `0.0.0.0` opens the dashboards to the network. For a second installation on the same computer: another address such as `127.0.0.7`, then `make secrets` once for its certificate |
| `FRIGATE_SHM` | `256mb` | About 64 MB per 1080p camera |
| `FRIGATE_MEMORY` | `4g` | Most memory for Frigate |

## 4.6 Secrets provisioning

`make secrets` makes random passwords and a certificate. It never replaces existing
files. `make up-core` runs it for you.

- The screen: user `admin`, first password in `secrets/caddy_admin`. The installer
  shows it. Choose another one after the first login, then the first does not count any more.
- Each person who answers alerts gets a login of their own under Users. The name is stored with each
  answer. `make user LOGIN=asha ROLE=guard` does the same on the computer, and helps when nobody can
  sign in any more.

The next three paragraphs are for sites without the settings page. The screen does the same: see
[7.5](07-settings.md#75-phone).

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
- A camera password does not belong in `configs/frigate/config.yml`, which is in Git. Type it on the
  settings page. It is kept in the volume `arivien-settings` and in the configuration of Frigate.
- The certificate is signed by an authority that is made for this site and whose key is thrown away
  at once, so it can sign nothing else. The browser warns until `certs/ca.crt` is trusted; the login
  page offers it as a file. When the address of the computer changes, run `install.sh` again: it makes
  a new certificate and a new `ca.crt`. Your own certificate at `certs/server.crt` and
  `certs/server.key` is never replaced.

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

- [ ] Encrypt the disk. The backups are encrypted by Arivien, the database, pictures and video are not.
- [ ] Keep a copy of `secrets/backup_key` away from this computer. Without it no backup can be opened.
- [ ] Switch the codes on for every administrator: **Your account**.
- [ ] Remove the user `mock-camera` from `configs/mosquitto/acl` and `scripts/init-secrets.sh`.
- [ ] Put cameras in a network of their own without internet.
- [ ] Set `PUSH_CONTACT` in `.env` to a real mail address of the operator.
- [ ] Tell the customer that messages of the app pass, encrypted, through the push service of the phone,
  and that ntfy and Telegram can read theirs. An own ntfy server is possible.
- [ ] Before `EDGE_BIND=0.0.0.0`: use a trusted certificate and a firewall.
- [ ] Copy backups to another device.
- [ ] Agree how long events are kept, and tell staff about the cameras.

## 4.8 Semantics and policies

Cameras, areas, hours and times come from the settings page. The files here are the base below them:
ontology, classes, limits and words. They hold all zones only until somebody saves on the screen.

1. Change a file in `semantics/`, and **raise its `version`**.
2. A new zone goes into three files: `zones.yaml` (class, hours), `kg.rdf.ttl` (where it is) and
   `glossary.ttl` (other words for it). Then `make kg-infer`.
3. `make semantics-validate shacl-check test-golden rag-eval`. Files that disagree are refused.
4. Nothing else: `arivien-settings` notices the change within five seconds, checks it, and the services
   take it. Files with a mistake are not used, and the page System says so.

Each alert carries the version that the guardrails used. `+s7` in it means: with version 7 of the
settings from the screen.

`policies/policy.json` lists tools with their risk, and events that always need a person.
Check with `make policy-check`, then `docker compose --profile core restart opa`. When the file and the
running OPA differ, the stricter answer counts.

| In `policy.json` | Meaning |
|---|---|
| `semantics` | The main version of each file in `semantics/` that these rules were written for. When `zones-2.0.0` comes and this says 1, a person decides about every alert until somebody has read the rules again and changed the number |
| `picture_words` | A person looks when the text about the picture has one of these words |

`cooldown_s` in `thresholds.yaml` joins alerts of the same kind at the same camera and zone. 0 switches it off.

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
make acceptance   # rules, shapes, questions, pictures, broken services, phone, answers, tickets, cloud
```

`make acceptance` stops and restarts services for a moment. Do not run it on a site that
is in use.

## 4.11 Backup/restore

- A backup is made when the last one is older than a day, inside the volume `backup`. It holds
  both databases, the settings with users and camera passwords, `semantics/`, `policies/`, `configs/` and `site-docs/`. Each copy is checked.
- **It holds camera passwords, and raw camera messages, which can contain names.** So it is encrypted
  (AES-256-GCM) with `secrets/backup_key`. Backups of older versions are encrypted at the first start.
- **Keep a copy of `secrets/backup_key` in another place.** A disk that breaks takes the key along, and
  then the copies of the backups are worthless.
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
| No event at all | Camera off, or no area drawn | Pages Cameras and Areas |
| Nobody can sign in | Password forgotten | `make user LOGIN=admin ROLE=admin` |
| `no such service: notifier`, or no output | Our services are called `arivien-...` | `make logs S=notifier` |
| Sign-in fails after `secrets/` was made anew | The users live in a volume | Until admin chooses a password, `secrets/caddy_admin` counts again after `docker compose --profile core restart arivien-settings`. Later: `sh scripts/add-user.sh admin admin` |
| 502 everywhere | `arivien-settings` is down, so nobody is let in | `docker compose --profile core logs arivien-settings` |
| "Phone messages do not arrive" on the screen | Internet, topic or token | Page Phone alerts, "Send a test" |
| 502 in the browser | `obs` or `frigate` is not running | `make up-full` |
| Alert `MessagesQuarantined` | Frigate sends something that nobody can read, often after an update | `make quarantine` shows message and reason |
| A second person caused no alert | The cooldown of 30 seconds at the same place | Page System, "Pause between equal alerts" |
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
| `logs` | Follows all logs. `make logs S=notifier` shows one service, the short name is enough |
| `health` | Waits up to 90 s until all are healthy |
| `smoke`, `acceptance` | Tests on the running stack |
| `security` | Points for the security of the running stack: [rubric](08-security-rubric.md) |
| `test`, `test-golden` | Rust tests. Without `cargo` they run in a container |
| `install`, `install NETWORK=1` | Installs a site, also for other computers in the network |
| `settings-test` | Settings, users, second step at the sign-in, who looked, and Home Assistant on the running stack |
| `backup-test` | A backup is sealed, a damaged one or a wrong key is refused, a restore brings all back |
| `phone`, `phone-test` | Connects a phone, sends a test |
| `user LOGIN=name ROLE=guard` | New login, or new password for it. `admin`, `guard` or `viewer` |
| `audit` | Checks the signatures of all answers |
| `backup`, `restore` | See 4.11 |
| `policy-check` | Checks and tests the Rego policies |
| `semantics-validate` | Checks YAML files and glossary |
| `shacl-check` | Checks ontology, graph and shapes with 36 cases, prints the times |
| `kg-infer` | Writes `semantics/kg.inferred.ttl` again |
| `trace EVENT=id` | How one event was understood and handled |
| `rag-index` | Builds the index for questions anew |
| `rag-eval`, `rag-eval-report` | Measures the answers, also for Prometheus |
| `fmt` | Formats the Rust code |
| `lint`, `dependency-audit` | Format check and clippy, `cargo-audit` |
| `ci` | Everything that needs no running site |

## 4.14 A local language model

Optional. The model chooses the steps and writes the summary. It decides nothing: the rules, the
shapes and OPA stay in charge, and a serious event always goes to a person.

You need a model server that speaks the OpenAI chat format and can force an answer into a JSON
schema: llama.cpp, vLLM or Ollama. The model stays on your site.

```bash
# Linux: start your model server on port 9931 with the key in secrets/model_key, then
docker compose -f docker-compose.yml -f compose.agent.yml --profile core --profile agent up -d
```

On Windows with Docker in WSL, llama.cpp runs on Windows to reach the graphics card. This script starts
it and connects both sides without opening a port to the network:

```bash
python scripts/model.py --server llama-server.exe --model model.gguf
```

| Setting | Default | Meaning |
|---|---|---|
| `AGENT_MODEL` | `local` | Name of the model, when the server has more than one |
| `AGENT_MAX_TOKENS`, `AGENT_MAX_SECONDS` | 16000, 60 | Budgets for one event with a model |
| `VISION_URL` | empty | `http://arivien-model:8080` also asks for a description of the blurred picture |
| `VISION_SECONDS` | 12 | Longest wait for that description |

What to expect: a model with 1 billion parameters needed 2 to 5 seconds for an event. It chose
sensible steps, and it wrote one wrong half-sentence in three summaries. Use a larger one for a customer.
Its descriptions of blurred pictures were useless, so they are off. Details:
[TEST_RESULTS.md](../TEST_RESULTS.md). When the model does not answer, a person gets the alert.
