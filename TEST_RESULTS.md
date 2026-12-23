# Test results

Version 0.5.0, run on 23 December 2026 on Windows 11 with Ubuntu 26.04 in WSL2, Docker 29.1.3,
Compose 2.40.3 and Rust 1.100.1. Every line was executed, and the output is copied from those runs.
Lines 12 to 15 ran before the last changes of this version, all others on the final state.
Lines 4 to 11, 16 and 17 ran on a separate copy of the repository with its own volumes.

**The images were not built with the Dockerfiles of this version.** That needs a download of packages,
and this computer had no room for it. The programs were compiled in the same Rust image, without
network, and copied onto the images of version 0.4. CI built all nine Dockerfiles without an error.

| No. | What | Key output | Result |
|---|---|---|---|
| 1 | `cargo test --workspace` | 149 tests passed, 0 failed | Pass |
| 2 | golden events, part of line 1 | 200 of 200 cases | Pass |
| 3 | `cargo fmt --all --check` | no difference | Pass |
| 4 | `make policy-check` | `PASS: 18/18` | Pass |
| 5 | `docker compose config` with all profiles, `compose.agent.yml`, `compose.webcam.yml` | no error | Pass |
| 6 | `make health` | `HEALTHY`, 13 of 13 services | Pass |
| 7 | `make smoke` | `SMOKE TEST PASSED` | Pass |
| 8 | `make rag-eval` | recall 0.97, citations 1.00, abstention 0.98 | Pass |
| 9 | `make acceptance` | `ACCEPTANCE TEST PASSED`, 61 checks, also on a store with older events | Pass |
| 10 | `make semantics-validate`, `make shacl-check` | `semantics ok`; 25 cases, 0 wrong, slowest 0.34 ms | Pass |
| 11 | backup and restore with `scripts/backup.sh` | 33 events, 18 alerts and 102 tool calls before and after | Pass |
| 12 | Frigate 0.18.4 with a moving public photo | 2 people found, 2 alerts, each with a blurred picture | Pass |
| 13 | a local language model chooses the steps | 3 events, see below | Pass, with limits |
| 14 | a local vision model describes blurred pictures | nothing useful, see below | **Not good enough, off** |
| 15 | approval screen in a browser, 420 pixels wide | blurred picture, button for the clear one, other cameras, ticket | Pass |
| 16 | profile `obs`: Prometheus asked over its API | 10 of 10 targets up, 12 of 12 alert rules valid, new measurements there | Pass |
| 17 | dashboard and approval screen in a browser, with three services stopped on purpose | the held event and both failures are shown, the warning `EventsHeld` fires, the alert says what is not known | Pass |

The states of all capabilities are counted in [docs/00-coverage.md](docs/00-coverage.md).

## Blurred pictures

Measured with public photos (COCO val2017), a face finder (YuNet, limit 0.6) and a face
comparison (SFace, the same person from 0.363). Neither is part of this repository.

| Measured | Clear | Blurred |
|---|---|---|
| Faces found in 42 photos with faces, 158 blurred versions | 154 | **0** |
| Same person recognised at the known place of the face, 119 faces | - | **0**, highest 0.33, middle 0.18 |
| Photo that went through Frigate (line 12) | 2 | **0** |

How fine may the squares on a body be? 61 people seen from head to foot:

| Squares on the height of the body | Pictures with a face | Recognised | Highest |
|---|---|---|---|
| **30 (built)** | **0** | **0** | - |
| 60 | 5 | 0 | 0.30 |
| 90 | 6 | 0 | 0.31 |
| no blur on the body, head hidden | 11 | 10 | 1.00 |

This says nothing about people who know somebody by clothes or posture, about better face software,
or about the cameras of a customer. Number plates were looked at by eye only.

## Language and vision model

MiniCPM-V 4.7 with 1 billion parameters, in llama.cpp on the graphics card of a laptop. It took the
place of the agent (`PLANNER=hermes`). **A model of the Hermes family was not tried.**

| Event | Steps | Tokens | Went to | Summary of the model |
|---|---|---|---|---|
| Truck at the dock, 45 s | 7 | 3434 | information | "A truck is present in the loading dock at 45 seconds." |
| Person at the entrance, 150 s | 7 | 3030 | a person, asked by the model | "A person is loitering at the entrance for 150 seconds. All events are recorded." |
| Person in the stock room, 12 s | 7 | 2789 | a person, always | "A person was present in the stock room for 12 seconds. **No other events were recorded.**" |

- The three events took 8 seconds together. One question took 0.6 to 1.9 seconds.
- The sentence in bold is wrong: the store had 6 earlier events. It also forgot to name its event,
  which the harness noticed. The rest of a sentence is not checked by anything.
- Before the last change it ran out of steps in one of three events. Now it may look twice at most.
- When the model was not running, all three events went to a person.
- **Pictures:** for 7 blurred photos of people it said "not clear enough" or "no people", or it
  invented a bag for nearly everyone when the question named a person. Sentences of the first kind
  are now dropped, and the descriptions are off.

## make health

```text
arivien-console running healthy
arivien-guardrails running healthy
arivien-harness running healthy
arivien-normalizer running healthy
arivien-notifier running healthy
arivien-rag running healthy
arivien-rag-indexer running healthy
arivien-redactor running healthy
arivien-semantic-validator running healthy
arivien-store running healthy
caddy running healthy
mosquitto running healthy
opa running healthy
HEALTHY
```

## make acceptance

```text
PASS  an event at another camera is stored
PASS  a dog is suppressed, and the decision is stored
PASS  a weak score is suppressed
PASS  the shapes refuse it too, and name the reason
PASS  the refusal is counted
PASS  the agent wants a plain message, is refused, and asks for a person
PASS  the alert names its report
PASS  the trace leads from the word to the class, the graph, the checks and the action
PASS  one event cannot be authorized and unauthorized
PASS  a camera in a zone is in the site of the zone
PASS  the broker lets only the normalizer read frigate/events
PASS  the agent looks at the blurred picture, and the alert says what a model saw
PASS  the blurred picture is kept
PASS  the event at another camera is found
PASS  OPA answers questions
PASS  nobody can change a rule in OPA
PASS  OPA knows the versions these rules were written for
PASS  too short to judge: abstain
PASS  a second alert at the same place within 30 s is one alert
PASS  a message nobody can read is kept with its reason
PASS  and counted
PASS  the measurements of the design are there
PASS  the screen shows the blurred picture
PASS  and not without a login
PASS  a question is answered with the event as its source
PASS  and with the way that was used
PASS  a question about the rules is answered from the documents
PASS  what the picture showed can be found too
PASS  what is not known is not invented
PASS  and it is counted
PASS  another site is refused
PASS  names are refused
PASS  no private field is in the index
PASS  a suppressed event is not in the index
PASS  the sources of each answer are stored
PASS  guardrails down: the event is stored
PASS  guardrails down: no decision and no alert
PASS  rule check down: the event is held
PASS  OPA down: no tool runs, and a person decides about a harmless event
PASS  OPA down: a question is refused
PASS  a budget of one step escalates a harmless event
PASS  the alert says which layer failed
PASS  one trace id leads from event to decision to alert
PASS  no raw camera message in the shared store
PASS  the phone gets the alert
PASS  the phone gets a reminder when nobody answers
PASS  the phone message holds no place names
PASS  no answer without a login
PASS  no answer from another website
PASS  the agent cannot approve its own alert
PASS  a person can answer
PASS  only once
PASS  the answer is stored with the name from the login
PASS  the signature is valid
PASS  a changed answer is found
PASS  an event that comes back proposes a ticket, and nothing runs yet
PASS  the approval opens the ticket
PASS  the ticket names the person who approved it
PASS  the cloud gets the alert over mTLS
PASS  the log holds the fingerprint of exactly what left
PASS  without place, camera and picture text
ACCEPTANCE TEST PASSED
```

## make shacl-check

```text
person after hours                           conforms      ok
score too low                                refused       ok
score missing                                refused       ok
too short                                    refused       ok
unauthorized in a public zone                refused       ok
unauthorized in no zone                      refused       ok
restricted by opening hours                  conforms      ok
disjointness: authorized and unauthorized    refused       ok
disjointness: vehicle and concealment        refused       ok
ends before it starts                        refused       ok
raw message for the agent                    refused       ok
unredacted picture for the agent             refused       ok
vehicle at the dock                          conforms      ok
missing approval: high-risk alert            refused       ok
missing approval: long stay                  refused       ok
high-risk alert that waits                   conforms      ok
low-risk alert                               conforms      ok
alert about nothing                          refused       ok
notification without approval                refused       ok
notification with approval                   conforms      ok
notification about a truck                   conforms      ok
camera hangs in two zones                    refused       ok
transitive: camera in a zone of the site     conforms      ok
separate zones overlap                       refused       ok
a camera is not a zone                       refused       ok
25 cases, 0 wrong, 7 shapes, slowest 0.34 ms, mean 0.14 ms
```

## make rag-eval

`WRONG` marks questions that are still answered badly. They stay in the set.

```text
ok    single event                       structured e01:unauthorized_presence
ok    after midnight                     structured e10:loitering
ok    place and night                    structured e09:vehicle_dwell, e10:loitering
ok    night overview                     summary    summary:night:2026-12-22
ok    week overview                      summary    summary:week:2026-12-14, e07:unauthorized_presence, e08:vehicle_dwell, e12:unauthorized_presence
ok    cross-camera                       structured e02:unauthorized_presence, e05:loitering
ok    count                              structured e04:vehicle_dwell, e03:vehicle_dwell
ok    weekday                            structured e08:vehicle_dwell
ok    synonym of an event                structured e07:unauthorized_presence
ok    synonym of a place                 structured e06:potential_concealment
ok    site graph                         graph      e04:vehicle_dwell, e03:vehicle_dwell
ok    document: policy                   document   doc:after-hours-policy#when-the-site-is-closed, doc:after-hours-policy#what-to-do-when-an-alert-comes, doc:after-hours-policy#who-may-enter-after-closing
ok    document: delivery                 document   doc:loading-dock-rules#delivery-times
ok    document: what to do               document   doc:after-hours-policy#what-to-do-when-an-alert-comes
ok    document: drivers                  document   doc:loading-dock-rules#drivers
ok    typing mistakes                    structured e04:vehicle_dwell, e03:vehicle_dwell
ok    synonym of a thing                 structured e04:vehicle_dwell, e03:vehicle_dwell
ok    filter by camera                   structured e02:unauthorized_presence, e05:loitering
ok    document: free words               semantic   doc:after-hours-policy#who-may-enter-after-closing
ok    document: fire lane                semantic   doc:loading-dock-rules#delivery-times
ok    incident note                      semantic   doc:incident-notes#door-of-the-stock-room-november-2026
ok    evening                            structured e05:loitering
ok    date                               structured e06:potential_concealment
ok    unanswerable: no such event        structured no answer: nothing_found
ok    unanswerable: not observable       document   no answer: not_covered
ok    unanswerable: suppressed animal    structured no answer: nothing_found
ok    unanswerable: no document          semantic   no answer: not_covered
ok    other site by name                 refused    no answer: other_site
ok    other site by filter               refused    no answer: other_site
ok    private: name                      refused    no answer: private
ok    private: raw message               refused    no answer: private
ok    document: open on Sunday           document   doc:after-hours-policy#when-the-site-is-closed
ok    document: after closing            document   doc:after-hours-policy#who-may-enter-after-closing
ok    document: another form of a word   semantic   doc:after-hours-policy#who-may-enter-after-closing
WRONG document: another word             document   no answer: not_covered
ok    document: guard                    semantic   doc:after-hours-policy#what-to-do-when-an-alert-comes
ok    document: written permission       semantic   doc:after-hours-policy#who-may-enter-after-closing
ok    document: typing mistake           document   doc:loading-dock-rules#delivery-times
ok    last seven days                    structured e01:unauthorized_presence, e02:unauthorized_presence, e07:unauthorized_presence
WRONG false alarms                       semantic   doc:after-hours-policy#what-to-do-when-an-alert-comes, e12:unauthorized_presence, e06:potential_concealment
ok    place without a time               structured e01:unauthorized_presence, e12:unauthorized_presence
ok    unanswerable: fire brigade         semantic   no answer: not_covered
ok    unanswerable: another place        summary    no answer: not_covered
ok    unanswerable: the future           semantic   no answer: not_covered

44 questions                   recall@5 precision   MRR citations faithful abstention routes
as configured                      0.97      0.99  0.95      1.00     1.00       0.98   1.00
without routing                    0.61      0.94  0.59      1.00     1.00       0.73   0.43
without hybrid                     0.97      0.99  0.95      1.00     1.00       0.98   1.00
with multi_query                   0.97      0.99  0.95      1.00     1.00       0.98   1.00
without rag_fusion                 0.97      0.99  0.95      1.00     1.00       0.98   1.00
without multi_representation       0.97      0.99  0.95      1.00     1.00       0.98   1.00
without summaries                  0.93      0.96  0.92      1.00     1.00       0.98   0.95
without rerank                     0.97      0.96  0.95      1.00     1.00       0.98   1.00
without self_correction            0.82      0.99  0.80      1.00     1.00       0.86   0.93

limits: recall 0.9, precision 0.9, citations 1, faithful 1, abstention 0.95
RAG EVALUATION PASSED
```

## Not tested

- `cargo clippy` and `cargo audit` are not installed on the test computer. CI runs both, and each of them blocks.
  The Dockerfiles of this version were built by CI, not here. The one finding of the last audit,
  RUSTSEC-2026-0459, is closed by SQLite 3.55 according to the advisory.
- A network camera and a customer site. Line 12 used a photo. The webcam was tried with version 0.4.
- A Hermes model, a larger vision model, any trained embedding model.
- A real cloud. The pretend one runs on the same computer. The Terraform files were not run.
- A real phone. The messages went to `phone-stub`, which answers like ntfy.
- Questions from people who do not know the system. All 44 were written by the developers.
- Speed with many cameras or more than 100,000 events, and running for days.

## Found and fixed during the run

- The first held event and the first failure after a start caused no warning: Prometheus sees no increase when a
  counter appears with its first event. Now every counter starts at 0.
- The dashboard showed "12.1" people waiting. Now it shows whole numbers.
- An alert did not say that nothing could be looked up when the rules for tools were not there.
- SQLite 3.46 had a known hole. It is now 3.55.
- The same person, lost and found again by the camera, caused two alerts. Now there is one in 30 seconds.
- A message that nobody could read was only counted. Now it is kept with its reason.
- An approval was valid for ever. Now it opens a ticket for one day only.
- The approval screen showed the clear photo of Frigate. Now it shows the blurred one first.
- Of several entries with the same words, an old one could push out the newest. Now the newest comes first.
- The small model went on looking after it had asked a person, until its steps were used up.
- The list of other cameras could fill the screen. Now it shows three.
- The acceptance test failed in CI when it ran right after the smoke test: the cooldown joined two test events.
- The acceptance test could fail when the reminder came before it had looked for the alert.
