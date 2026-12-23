# Security

## Report a problem

Please do not open a public issue. Use **Security > Report a vulnerability** in this
repository on GitHub. Say what you did, what happened, and which version it was. Do not send
video, pictures or names of persons.

Version 0.5 is a working slice and not in use at customers. Only the newest version gets fixes.

## What we protect, and against whom

| Threat | Protection | Proof |
|---|---|---|
| Somebody on the network opens the screen | Caddy: TLS and a login. Ports open on this computer only | `make acceptance` |
| A broken service or the agent approves its own alert | The console believes only Caddy, through a shared key | `make acceptance` |
| An answer is changed in the database later | HMAC signature over each answer | `make audit` |
| The agent uses a dangerous tool | Arguments, SHACL and OPA must all agree. CRITICAL and unknown tools are denied | `crates/harness/tests/harness.rs` |
| Text in an event or document gives the agent orders | The agent has no tool that can do harm, and rules decide about approval | `crates/harness/tests/harness.rs` |
| A message changes the meaning of a zone or class | The validator refuses facts about known things | test `a_message_cannot_change_the_ontology` |
| A service changes the rules inside OPA | `system_authz.rego` allows questions only | `make acceptance` |
| Names or number plates leave the camera area | Raw messages are removed before the guardrails pass anything on, and kept in another volume | `make acceptance`, `crates/rag/tests/golden.rs` |
| A picture shows who somebody is | Only `arivien-redactor` gets pictures from Frigate. It stores and shows them blurred, and a network without a way out joins the two | `make acceptance`, [TEST_RESULTS.md](TEST_RESULTS.md) |
| Text in a picture or event gives a language model orders | It may choose only from a short list of steps. Each one still passes arguments, SHACL and OPA | `crates/harness/tests/harness.rs` |
| A question gets data of another site | OPA rule and a filter in every query | `make rag-eval`, `make acceptance` |
| Data goes to the internet | Internal networks. Only the phone service and the cloud gateway, which is off by default, have a way out. Neither has a database | `docker-compose.yml` |
| The cloud learns places or people | The gateway sends listed fields only, and only over mTLS | `make acceptance` |

## Known limits

- Volumes and backups are not encrypted. Encrypt the disk.
- Everybody with a login sees all alerts and may ask all questions. There are no roles.
- Services inside `arivien-core` talk without TLS and, except for the broker and the screen,
  without passwords.
- Members of the group `docker` control everything.
- A site document can contain names. The indexer removes only mail addresses and long numbers.
- Clothes, posture and objects stay visible in a blurred picture. Somebody who was there can still
  guess who it is.
- The live view of the screen is not blurred, and "Show clear picture" on an alert shows the photo of
  Frigate. Only people with a login can see them. Who looked is not recorded.
- With the profile `agent` the network `arivien-edge` can reach `arivien-model`, which needs no
  password inside. It passes on questions to the model and nothing else.
- No outside party has tested the security.

## Secrets

They are files in `secrets/` and `certs/`, never in Git, never in `environment:`. If one gets
out: delete the file, `make secrets`, `make down`, `make up-core`.
