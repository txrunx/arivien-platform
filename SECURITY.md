# Security

## Report a problem

Please do not open a public issue. Use **Security > Report a vulnerability** in this
repository on GitHub. Say what you did, what happened, and which version it was. Do not send
video, pictures or names of persons.

Version 0.7 is not in use at customers yet. Only the newest version gets fixes.

**How safe is an installation?** `make security` asks the running system, gives points and names what
is missing: [the rubric](docs/08-security-rubric.md).

## What we protect, and against whom

| Threat | Protection | Proof |
|---|---|---|
| Somebody on the network opens the screen | TLS and a login, asked by Caddy for every request. Five different wrong passwords, then five minutes of waiting. Ports open on this computer only, until `EDGE_BIND` or `--network` says otherwise | `make acceptance` |
| Somebody who may only look changes settings or answers | Roles, checked by the server | `make settings-test` |
| Another website sends requests with your login | A header that only our page can send, and a cookie with `SameSite=Lax` | `make settings-test`, `make acceptance` |
| A harmless event in an alert hides a serious one next to it | The shapes look at every event of an alert, and a yes and a no at once is no | `tests/golden-set/semantics.jsonl` |
| The push service of a phone reads the alerts | Each message is encrypted for one phone (RFC 8291) and has always the same size. By default it names no place | `crates/notifier/src/push.rs` |
| Somebody uses the app to make the server call other machines | Only the push services of Google, Apple, Mozilla and Microsoft are called, and a redirect is not followed | `crates/event-store/src/app.rs`, `make security` |
| A lost phone or a person who left goes on getting alerts | Signing out, another password and removing the login take the phones away | test `whoever_leaves_gets_no_alerts_any_more` |
| The password of an administrator is known to others | Codes from an app on the phone, five tries, each code once. The person switches it on | `make settings-test`, `make security` |
| Somebody looks at people without a reason | A list of who saw clear pictures and video, for administrators | `make settings-test` |
| A copy of a backup gets lost | AES-256-GCM, each file with a key of its own. A changed or shortened file is refused | `make backup-test`, `crates/event-store/src/seal.rs` |
| Passwords are stolen from the disk | PBKDF2 with 600,000 rounds. The passwords of cameras are stored readable, because the cameras need them | `crates/settings/src/auth.rs` |
| A camera address makes the server open files or programs | Only stream addresses are accepted | `crates/settings/src/model.rs` |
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

- Database, pictures and video are not encrypted by Arivien. Encrypt the disk. The key of the backups is in
  `secrets/` on the same computer: it protects copies in another place, not this disk.
- An administrator with only a password is as safe as the password. The second step is not forced.
- Everybody with a login sees all cameras and alerts and may ask all questions. Roles limit only who
  answers and who changes settings.
- The push service of a phone knows when a message came and to which phone, but not what it says. A phone
  that is lost shows its last messages until somebody removes it under "App" or changes the password.
- An administrator can make the server connect to addresses in the network, because it has to test
  cameras there. Give this role to few people.
- The connection to Home Assistant has a password and no encryption.
- Services inside `arivien-core` talk without TLS and, except for the broker and the screen,
  without passwords.
- Members of the group `docker` control everything.
- A site document can contain names. The indexer removes only mail addresses and long numbers.
- Clothes, posture and objects stay visible in a blurred picture. Somebody who was there can still
  guess who it is.
- The live view of the screen is not blurred, and "Show clear picture" on an alert shows the photo of
  Frigate. Only people with a login can see them. The list **Who looked**
  names them. An administrator can delete nothing from it on the screen, but whoever controls the computer can.
- With the profile `agent` the network `arivien-edge` can reach `arivien-model`, which needs no
  password inside. It passes on questions to the model and nothing else.
- No outside party has tested the security.

## Secrets

They are files in `secrets/` and `certs/`, never in Git, never in `environment:`. If one gets
out: delete the file, `make secrets`, `make down`, `make up-core`.
