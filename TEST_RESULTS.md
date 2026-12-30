# Test results

Version 0.7.0, run on 27 December 2026 on Windows 11 with Ubuntu 26.04 in WSL2, Docker 29.1.3,
Compose 2.40.3 and Rust 1.100.1. Every line was executed, on a separate copy of the repository with
its own volumes. Lines 15 to 20 and 24 are from the versions 0.5.0 and 0.6.0 and were not repeated.

**The images were not built with the Dockerfiles of this version.** That needs a download of packages.
The programs were compiled in the same Rust image, without network, and copied onto the images of
version 0.5. CI has to show that the Dockerfiles work. Clippy and `cargo audit` run only in CI.

**The camera was a public test photo that moves**, sent the way a webcam sends its pictures. No real
network camera, phone, Telegram, Home Assistant or iPhone was here.

## 30 December 2026, third report

Three points about the screen, found in d8a5360. Images made like those below, **not with the Dockerfiles**.

| Point | Cause | Test |
|---|---|---|
| Reports show late | The page loaded once. A person who broke no rule was stored only after leaving | `tests/screen/screen.test.mjs`, `who_stands_where_no_rule_asks_is_told_at_once_and_only_once`. On a running copy: 4 of 4 people in the report 7 s after they came, still standing there |
| "Person came in" does not show | Only one kind of area counted | `who_came_in_is_counted_whatever_the_area_is_for` |
| "how many alerts" finds nothing | The word was not known | `how_many_alerts_is_answered_with_a_number`, `make rag-eval` |

| What | Result |
|---|---|
| `cargo test --workspace`, `node --test tests/screen/*.mjs` | 311 and 10 passed, 0 failed |
| `make acceptance`, `make settings-test`, `make backup-test`, `make smoke` | 61, 53, 8 and all passed |
| `make policy-check`, `make shacl-check`, `make security` | 18 of 18; 36 cases, 0 wrong; 89 of 100, every must met |
| `make rag-eval` | 57 of 57 |
| Made-up plant on a running copy | All 193 visits, 29 answers and 104 questions right. Four people who stand in four kinds of areas: right in the report and in the answers |

The 200 recorded cases give the same alerts as before. Those with a long stay now have one quiet
`person_presence` record in front. **Not tried:** a real person in front of a real camera.

## 30 December 2026, second report

After a test report with five bugs, found in the commit 991ece3. Each one has tests of its own now. The
images were made like those of 27 December: **not with the Dockerfiles**; CI builds those.

| Bug | Cause | Test |
|---|---|---|
| 1. A recording grew while it played, and sightings looked alike | Ten minutes were asked for as one file, and such a file does not say how long it is | `tests/screen/screen.test.mjs`; in the browser against Frigate 0.18.4: 5 of 5 sightings start after 0.3 s with a fixed length of 15 to 19 s, a jump loads only the pieces near it |
| 2. No ticket after the area was changed or removed | The check asked what kind of area it is today | `crates/console/tests/tickets.rs`, `make settings-test` |
| 3. "wears" was read as "bear" | Repair of typing mistakes (gone since 29 December). Now it also says that clothes are not stored | `crates/rag/tests/site.rs`, `make rag-eval` |
| 4. "may enter after closing?" found nothing | "After closing" was read as a thing that was seen | the same |
| 5. After an answer the next alert came without a word | The page went on by itself | `tests/screen/screen.test.mjs`, tried in the browser |

| What | Result |
|---|---|
| `cargo test --workspace`, `node --test tests/screen/*.mjs`, format | 306 and 7 passed, 0 failed |
| `make acceptance`, `make settings-test`, `make backup-test`, `make smoke` | 61, 53, 8 and all passed |
| `make policy-check`, `make shacl-check`, `make rag-eval` | 18 of 18; 36 cases, 0 wrong; 55 of 55 |
| `make security` | 89 of 100, every must met |
| Made-up plant on a running copy: its week of visits | 193 of 193 as expected |
| The same: tickets after one area was changed and one removed with its camera | 29 of 29 answers right, a ticket for each of the 23 real ones |
| The same: questions about clothes, rules, private things, events and nonsense | 104 of 104 |

**Not tried:** a camera with H.265 and Safari. The recordings were a test picture, not a real camera.

## 30 December 2026

After the test report of this day. On Windows 11 with Ubuntu in WSL2, on new throwaway copies. The images
were made like those of 27 December: **not with the Dockerfiles**. Clippy and `cargo audit` were not run.
**No real phone, network camera, Telegram or Home Assistant was here.**

| What | Result |
|---|---|
| `cargo test --workspace`, format | 298 passed, 0 failed |
| `make acceptance`, `make settings-test`, `make backup-test`, `make smoke` | 61, 50, 8 and all passed |
| `make policy-check`, `make shacl-check`, `make rag-eval` | 18 of 18; 36 cases, 0 wrong; 52 of 52 |
| `make security` | 89 of 100, every must met |
| Made-up week of a pharmaceutical plant, sent to the running copy | 193 of 193 events as expected |
| Questions about that week with twelve ways to name a time | 36 of 36 numbers right |
| Update of a copy with 210 events and 88 alerts | all still there, the old backup is sealed now |
| Second step in the browser: QR code, wrong code, right code, spare codes | works. The codes came from a script, **not from a phone** |
| Hermes with a real model of 4 billion parameters (Qwen 3.5, in Ollama), 14 events, three rounds | see below |

**Hermes.** Each round found something, and each finding is a test now:

| Round | Handled | What was wrong in the summaries |
|---|---|---|
| 1 | 14 of 14, 6 went to a person | dates of other events, a text without its end, an inner name |
| 2 | 14 of 14, 4 went to a person | "three minutes" for 15 minutes |
| 3 | 14 of 14, 6 went to a person | no wrong fact. One said "harmless, needs no further action", which only a person may say |

In round 3 the check refused 11 of 14 texts of the model, and Arivien wrote the plain facts instead. So a
model of this size gives safe summaries, not better ones. When the model was away, 12 of 12 events went
to a person. The 4 events of a closed area or hidden goods went to a person every time.

The first run found two mistakes in the tests themselves, not in Arivien: they worked out the code of the
phone wrongly. `scripts/totp.sh` does it now, checked with the examples of RFC 6238.

## 29 December 2026

After the reports of the testers, the Arivien app, the security rubric and the comparison of the
ontology engine. On Linux in the cloud, with pretend cameras, phones, push service and Home Assistant.
**No real phone, camera or Frigate was here.**

| What | Result |
|---|---|
| `cargo test --workspace`, clippy, format | 234 passed, 0 failed |
| `make acceptance`, `make settings-test`, `make smoke` on a clean installation | 61, 39 and all passed |
| `make policy-check`, `make shacl-check`, `make rag-eval` | 18 of 18; 36 cases, 0 wrong; 44 of 44 |
| Random messages, our ontology engine against pyshacl 0.40.2 and owlrl 7.6.2 | 4,675 cases, 0 different |
| Damaged ontology, graph, shape and policy files | 14 of 14 refused with a reason |
| Arivien app from the event to the notification, messages opened with another library | 42 of 42 |
| `make security` | 83 of 100, every must met; six holes made on purpose were all found |

## 27 December 2026

| No. | What | Key output | Result |
|---|---|---|---|
| 1 | `cargo test --workspace` | 192 tests passed, 0 failed | Pass |
| 2 | golden events, part of line 1 | 200 of 200 cases | Pass |
| 3 | `cargo fmt --all --check` | no difference | Pass |
| 4 | `make policy-check` | `PASS: 18/18` | Pass |
| 5 | `scripts/install.sh --network` on an empty system, then once more | healthy after 42 s, the page opens over the network address and the certificate is checked | Pass |
| 6 | `make smoke` | `SMOKE TEST PASSED` | Pass |
| 7 | `make acceptance` | `ACCEPTANCE TEST PASSED`, 61 checks. Run shortly before the last small changes: words of one answer, place of a name, installer | Pass |
| 8 | `make settings-test`: door, certificate, no video without a login, roles, saving, a new area leads to an alert, Home Assistant hears it, question about what gave no alert, undo | `SETTINGS TEST PASSED`, 29 checks | Pass |
| 9 | `make rag-eval`, `make semantics-validate`, `make shacl-check` | passed; `semantics ok`; 25 cases, 0 wrong | Pass |
| 10 | live video in the browser | 10 s of video in 10 s, 0.1 s waiting in the browser. The way from the camera is not in this number | Pass |
| 11 | area with 8 corners drawn by mouse, corner added and moved, saved | saved in 0.4 s, counts 1.1 s later, no camera starts again | Pass |
| 12 | recordings: day, sightings, play | a piece plays from the chosen moment | Pass, **not in Safari** |
| 13 | alert and blurred picture to a pretend phone service; address `127.0.0.1` for a broker on the same computer | both arrive; connected after 4.6 s; a wrong port is explained on the page | Pass, **no real phone, Telegram or Home Assistant** |
| 14 | update of an installation of version 0.6.0, on a copy of its data | 55 events and 40 alerts are still there, a new certificate, line 8 passes on it | Pass |
| 15 | an old password sent 12 times, then the right one | 12 times refused, then let in | Pass |
| 16 | a local language model chooses the steps | 3 events, see below | Pass, with limits |
| 17 | a local vision model describes blurred pictures | nothing useful, see below | **Not good enough, off** |
| 18 | profile `obs`: Prometheus asked over its API | 10 of 10 targets up, 12 of 12 alert rules valid | Pass |
| 19 | screen, with three services stopped on purpose | the held event and both failures are shown | Pass |
| 20 | codes for the phone, 11 lengths | all read back by the QR reader of OpenCV | Pass |
| 21 | `:8445` without and with `install.sh --dashboards` | a page that says how to switch them on; then Grafana | Pass |
| 22 | backup and restore, with a password changed in between | 20 events and 13 alerts before and after, the old password counts again and the newer one is refused | Pass |
| 23 | network cameras, H.265, ONVIF, search for cameras | - | **Not tested: no such camera here** |
| 24 | by hand with a real webcam and Frigate 0.18.4: setup guide, ready setup, area drawn on the picture, alerts, reports, users | alerts of real people in the drawn area | Pass |

What these runs found, and unit tests had not: the login check waited for ever when a browser opened live
video; recordings of simple webcams could not be played; Frigate refused new areas because of the
first character of its file, and started again each time; an update kept the old version number and a
certificate that no browser can trust. All are fixed.

The states of all capabilities are counted in [docs/00-coverage.md](docs/00-coverage.md).

## Blurred pictures

Measured with public photos (COCO val2017), a face finder (YuNet, limit 0.6) and a face
comparison (SFace, the same person from 0.363). Neither is part of this repository.

| Measured | Clear | Blurred |
|---|---|---|
| Faces found in 42 photos with faces, 158 blurred versions | 154 | **0** |
| Same person recognised at the known place of the face, 119 faces | - | **0**, highest 0.33, middle 0.18 |
| Photo that went through Frigate, version 0.5.0 | 2 | **0** |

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
  which the harness noticed. At that time nothing checked the rest of a sentence. Since 30 December
  claims, numbers, dates and durations are checked. A wrong adjective would still pass.
- Before the last change it ran out of steps in one of three events. Now it may look twice at most.
- When the model was not running, all three events went to a person.
- **Pictures:** for 7 blurred photos of people it said "not clear enough" or "no people", or it
  invented a bag for nearly everyone when the question named a person. Sentences of the first kind
  are now dropped, and the descriptions are off.

## make health

```text
arivien-console running healthy
arivien-finder running healthy
arivien-guardrails running healthy
arivien-harness running healthy
arivien-home running healthy
arivien-normalizer running healthy
arivien-notifier running healthy
arivien-rag running healthy
arivien-rag-indexer running healthy
arivien-redactor running healthy
arivien-semantic-validator running healthy
arivien-settings running healthy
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
