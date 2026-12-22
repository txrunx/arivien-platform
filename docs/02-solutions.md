# Arivien Platform: solutions

## 2.1 Solution statement

Cameras record everything and tell you nothing. Arivien watches the zones that matter,
ignores what does not, and sends a short alert that says what happened, where, for how
long, and why you got it. A person decides everything that matters. Video stays on site.

Version 0.2 covers the way from camera message to a person's answer. It is **not ready for
customers yet**: see 2.4.

## 2.2 Capability matrix with autonomy levels

| Capability | Autonomy | v0.2 |
|---|---|---|
| Ignore animals, short visits and weak detections | Automate | Works |
| Alert for people in restricted zones | Augment: a person decides | Works |
| Long stay at high-value goods | Augment: a person looks | Works, by time only |
| Loitering at an entrance | Automate: information | Works |
| Vehicle waiting at a dock | Automate: information | Works |
| How often did this happen before | Automate | Works |
| Tell a person on the phone, remind when nobody answers | Automate | Works |
| Answer an alert: real or false alarm | Human-Only | Works |
| Describe the scene in words | Augment | **Later**, MiniCPM-V |
| Connect events, answer questions | Augment | **Later**, Hermes |
| Create a ticket | Augment: after approval | **Later** |
| Open doors, delete video, accuse a person | Human-Only | Denied |

## 2.3 Per-vertical use cases

| Sector | Use | Event | Set up by |
|---|---|---|---|
| Retail | Person in the stock room | `unauthorized_presence` | Zone class `restricted` |
| Retail | Long stay at high-value shelf | `potential_concealment` | Zone class `high_value` |
| Warehouse | Truck waits at the dock | `vehicle_dwell` | Zone class `loading` |
| Warehouse | Person in a closed area | `unauthorized_presence` | Zone class `restricted` |
| Healthcare | Person in the medicine store | `unauthorized_presence` | Zone class `restricted`, no cloud |
| Factory | Person in a machine zone | `unauthorized_presence` | Zone class `restricted`. **Not a safety device** |
| Home | Somebody stays at the door | `loitering` | Zone class `public` |

Restricted zones are restricted all day: opening hours are not built yet. The detector
knows people, vehicles and animals. Uniforms, helmets and goods need other models.

## 2.4 Explicit non-goals v1

- No face recognition, and no judgement about a person's intentions.
- No action without a person: no doors, no calls to the police.
- No safety function for machines, no medical use.
- No cloud video.
- No promise of accuracy before a test on site.

Missing in v0.2 before a customer can use it: opening hours, redacted pictures in the
alert, and a test with real cameras.

## 2.5 Operating model for SMB

| Who | Does | How often |
|---|---|---|
| Owner or shift lead | Answers alerts on the screen, "It is real" or "False alarm" | When they come |
| Owner or shift lead | Looks at the dashboard: services, held events | Daily, 1 minute |
| Installer | Cameras, zones, thresholds, one week of trial | Once |
| Installer | Updates, copy of backups, restore test | Every quarter |
| Arivien | New versions, golden set, policies | Per release |

## 2.6 Autonomy/approval model

| Level | Meaning | Rule |
|---|---|---|
| Automate | Happens by itself | READ and WRITE tools, information alerts |
| Augment | Prepared, a person decides | High-risk events, EXECUTE tools, anything unusual |
| Human-Only | Never offered as an action | CRITICAL tools, unknown tools |

High-risk events are listed in `policies/policy.json`. Whenever the agent fails, runs out
of budget or asks for something forbidden, the alert moves up to a person.

The answer is stored with the name from the login, the trace id and a signature. The first
answer counts and cannot be changed. `make audit` finds answers that were changed in the
database. False alarms are the best source for new golden-set cases.

## 2.7 Customer-facing deployment tiers

| Tier | Contains | State |
|---|---|---|
| Local | One site, no cloud, dashboards on site | Pipeline works, see 2.4 |
| Local + overview | Also selected metadata in the cloud | **Later** |
| Several sites | Overview of all sites | **Later** |

Healthcare and strict retail stay on the tier Local.
