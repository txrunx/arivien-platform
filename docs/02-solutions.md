# Arivien Platform: solutions

**Covers:** what Arivien does for a business, and what it must not do. **Does not cover:** how it is
built. Everything called "works" was tested with a pretend camera, not on a customer site.

**Contents:** [2.1 Solution statement](#21-solution-statement) · [2.2 Capability matrix with autonomy levels](#22-capability-matrix-with-autonomy-levels) · [2.3 Per-vertical use cases](#23-per-vertical-use-cases) · [2.4 Explicit non-goals v1](#24-explicit-non-goals-v1) · [2.5 Operating model for SMB](#25-operating-model-for-smb) · [2.6 Autonomy/approval model](#26-autonomyapproval-model) · [2.7 Customer-facing deployment tiers](#27-customer-facing-deployment-tiers)

| You are | Read |
|---|---|
| Owner or seller | 2.1 to 2.4 |
| Installer | 2.3, 2.5 |
| Security reviewer | 2.4, 2.6 |

## 2.1 Solution statement

Cameras record everything and tell you nothing. Arivien watches the zones that matter,
ignores what does not, and sends a short alert that says what happened, where, for how
long, and why you got it. A person decides everything that matters. Video stays on site.

You can also ask: "What happened last night?" The answer names its sources.

Version 0.6 covers the way from camera message to a person's answer, and is installed and set up on
the screen. **No customer has used it yet**: start with a trial at one site, see 2.4.

## 2.2 Capability matrix with autonomy levels

| Capability | Autonomy | v0.6 |
|---|---|---|
| Ignore animals, short visits and weak detections | Automate | Works |
| Alert for people in restricted zones | Augment: a person decides | Works |
| Long stay at high-value goods | Augment: a person looks | Works, by time only |
| Loitering at an entrance | Automate: information | Works |
| Vehicle waiting at a dock | Automate: information | Works |
| How often did this happen before | Automate | Works |
| Tell a person on the phone, remind when nobody answers | Automate | Works |
| Answer an alert: real or false alarm | Human-Only | Works |
| See a blurred picture of the event | Automate | Works |
| Describe the scene in words | Augment | **Tried, off:** the small model saw nothing useful in blurred pictures |
| Answer questions about events and site rules, with sources | Automate | Works, with stored sentences |
| Know the opening hours of a zone | Automate | Works |
| Explain why an alert came | Automate | Works, "How this was decided" |
| Show what other cameras saw at the same time | Automate | Works, by time only |
| Choose the steps, write a short summary | Augment | Works with a small local model, off by default |
| Create a ticket | Augment: after approval | Works, inside Arivien |
| Count visits for each area and hour, file for Excel | Automate | Works, to compare hours and days |
| Switch on lamps and sirens through Home Assistant | Automate, in Home Assistant | Works with an MQTT broker, not tried with a real Home Assistant |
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
| Pharma | Person in the narcotics store or the compounding room | `unauthorized_presence` | Ready setup "Pharma plant". **Not validated for GMP or 21 CFR Part 11** |
| Mall | Person behind the shops after closing, visitors at the entrance | `unauthorized_presence`, counted visits | Ready setup "Shopping mall or shop" |
| Home | Somebody stays at the door | `loitering` | Zone class `public` |

All of this is chosen on the screen, see [7.4](07-settings.md#74-ready-setups).
A zone can have opening hours: people inside them are normal, outside them they are an alert.
The detector knows people, vehicles and animals. Uniforms, helmets and goods need other models.

### Ask your cameras

| Sector | Question | Source of the answer | Privacy |
|---|---|---|---|
| Retail | "Any intruder this week?" | Events | No names, no faces |
| Retail | "Who can enter after closing?" | Your document | Do not write names or codes into it |
| Warehouse | "How many trucks waited at the dock yesterday?" | Events | No number plates |
| Warehouse | "What happened next to the stock room?" | Events and the site plan | - |
| Healthcare | "Was somebody in the medicine store last night?" | Events | Nothing leaves the site |
| Factory | "What should I do when an alert comes?" | Your document | - |
| Home | "Was somebody at the entrance yesterday evening?" | Events | - |

Each answer shows where it comes from. When nothing fits, it says "I do not know". Dogs, short
visits and other ignored events cannot be asked for. How it works and how good it is:
[06-rag.md](06-rag.md).

## 2.4 Explicit non-goals v1

- No face recognition, and no judgement about a person's intentions.
- No action without a person: no doors, no calls to the police.
- No safety function for machines, no medical use.
- No cloud video.
- No promise of accuracy before a test on site.

Missing before a customer can rely on it: a test with real cameras on a site, also of the blurred
pictures. The whole list: [00-coverage.md](00-coverage.md).

## 2.5 Operating model for SMB

| Who | Does | How often |
|---|---|---|
| Owner or shift lead | Answers alerts on the screen, "It is real" or "False alarm" | When they come |
| Owner or shift lead | Looks at the dashboard: services, held events | Daily, 1 minute |
| Installer | `scripts/install.sh`, then cameras, areas, hours, phone and users on the screen, two weeks of trial | Once |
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
| Local | One site, no cloud, dashboards on site | Ready for a trial, see 2.4 |
| Local + overview | Also selected metadata in the cloud | **Later** |
| Several sites | Overview of all sites | **Later** |

Healthcare and strict retail stay on the tier Local.
