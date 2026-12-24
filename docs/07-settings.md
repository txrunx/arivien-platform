# Arivien Platform: settings and daily use

**Covers:** setting up a site on the screen, the ready setups, phone, Home Assistant, users and
reports. **Does not cover:** installing the computer ([04-local-setup.md](04-local-setup.md)) and how
the parts work inside ([03-system-design.md](03-system-design.md)).

**Contents:** [7.1 First setup](#71-first-setup) · [7.2 Cameras](#72-cameras) · [7.3 Areas](#73-areas) · [7.4 Ready setups](#74-ready-setups) · [7.5 Phone](#75-phone) · [7.6 Home Assistant](#76-home-assistant) · [7.7 Users](#77-users) · [7.8 Alerts and reports](#78-alerts-and-reports) · [7.9 How a change is applied](#79-how-a-change-is-applied) · [7.10 What it cannot do](#710-what-it-cannot-do)

## 7.1 First setup

`sh scripts/install.sh --network` starts everything and prints the address. Sign in as `admin` with
the first password from `secrets/caddy_admin`. The page **Overview** then leads through five steps:

1. **This place:** kind of place, name, opening hours, holidays.
2. **Camera:** choose the brand, test, see the picture, save.
3. **Areas:** draw on the picture where a rule applies.
4. **Phone:** scan a code.
5. **Password:** choose your own.

No file has to be edited. The browser warns once, because the certificate is self-made.

## 7.2 Cameras

| Choice | What Arivien does |
|---|---|
| Hikvision, Dahua or CP Plus, TP-Link, Reolink, Uniview, Hanwha, Axis | Fills in the address of the big and the small stream. For a recorder, give the channel number |
| Another brand | Asks the camera itself with ONVIF. It must be switched on in the camera |
| I know the address | Any `rtsp://`, `rtsps://`, `rtmp://` or `http://` stream |
| Webcam | Only with `compose.webcam.yml`, for tests |

**Test and show picture** asks the camera and shows what it sees, before anything is saved. If it
fails, the page says why: wrong password, nothing at this address, or no such stream. **Find cameras**
looks for computers in the network that answer on the ports 554 and 8554.

Arivien watches the small stream and records the big one. The password of a camera is never shown
again, and only `arivien-settings` and Frigate know it.

## 7.3 Areas

Click the corners on the live picture, or take the whole picture. Corners can be moved with the mouse
or the arrow keys; a double-click removes one.

| Rule | An alert | Needs an answer |
|---|---|---|
| Nobody may be here | Each person | Yes |
| Tell me who comes in | Each person or vehicle | No |
| Only count | None, numbers in the reports | - |
| Nobody should stay long | A person who stays longer than you say | No |
| Watch valuable goods | The same | Yes |
| Vehicles that wait | A vehicle that waits longer than you say | No |

A rule applies always, outside the opening hours of the place, or outside hours of its own. When areas
lie over each other, the alert names the smallest one.

## 7.4 Ready setups

| Place | Ready areas |
|---|---|
| Shopping mall or shop | Entrance, Staff only, Cash counter, Expensive goods, Reserved parking, Loading bay |
| Pharma plant | Compounding room, Narcotics store, Clean room door, Filling line, Finished goods, Dispatch bay |
| Factory, warehouse, hospital, office, campus, home | See `crates/settings/src/industries.json` |

A ready area brings its rule, its time and its hours. You only draw it. All of it can be changed.

## 7.5 Phone

**ntfy:** save, install the app, scan the code. On an iPhone type the channel. Whoever knows the channel
can read the messages. An own ntfy server can be set. **Telegram:** needs a bot and the number of the
chat. **Send a test** says whether the message left. Without "Area, camera and time" the message
holds no names of places, because it goes through a service outside the building.

`secrets/phone.json` and `make phone` still work until somebody saves on the screen.

## 7.6 Home Assistant

In Home Assistant: install the app "Mosquitto broker", add the integration "MQTT", make a user for
Arivien. In Arivien: address, user, password, save. The device "Arivien (name of the place)" then
appears by itself:

| Entity | Meaning |
|---|---|
| One binary sensor for each area | On for one minute after an alert |
| Alerts waiting, Needs an answer | How many alerts wait for a person |
| Last alert | Text, with area, camera and time as attributes |
| Last alert picture | Blurred. Can be switched off |

The page shows an example that switches on a lamp and a siren. The way is one-directional: Home
Assistant cannot answer an alert. The connection is not encrypted, so keep both in one trusted network.

## 7.7 Users

| Role | May |
|---|---|
| Looks only | See pictures, alerts and reports |
| Answers alerts | The same, and answer |
| Administrator | The same, and change settings and users |

One login counts for the screen, the recordings (`:8444`) and the dashboards (`:8445`). After five
different wrong passwords the login waits five minutes. Nobody can sign in any more?
`make user LOGIN=admin ROLE=admin` gives a new password.

**From version 0.5:** logins in `secrets/caddy_users` are not taken over. Add these people again.

## 7.8 Alerts and reports

An alert shows a blurred picture, who else saw something, and why it needs you. The clear picture and
the video open on request. **Reports** count visits for each area and hour, show false alarms and how
long an answer takes, and give a file for Excel.

One object counts once for each visit that the camera can follow. Somebody who leaves the picture and
comes back counts again, and somebody who walks through two counted areas counts in one of them. Use
the numbers to compare hours and days, not as an exact count of visitors.

## 7.9 How a change is applied

1. The server checks every field. A wrong one is marked on the page.
2. The rules are written to a new folder and loaded with the code that the services use.
3. Frigate checks its new configuration. If it refuses, nothing has changed.
4. The settings are stored, with person and time, and the folder is switched in one step.
5. Services with new rules start again, in a few seconds. If cameras or areas changed, Frigate starts
   again too: **no camera watches for about half a minute.**

The page **System** lists the last 30 versions, and each one can be brought back. The backup holds the
settings and the camera passwords: keep it safe.

Before the first save the site runs with the files in `semantics/` and `configs/frigate/config.yml`.
Afterwards they are only the base: ontology, limits and hardware come from there, while cameras, areas
and hours come from the screen.

## 7.10 What it cannot do

- It does not notice that somebody is **missing**, for example an empty reception.
- It does not check protective clothing, does not recognise faces and does not read number plates.
- It cannot tell whether a machine runs, and does not know a forklift from a truck. Both need a
  detection model of their own.
- The brand addresses come from public documentation and were **not tried on real cameras** of these
  brands. The test before saving shows at once whether one fits.
- Home Assistant was tested with an MQTT broker, **not with a real Home Assistant**.
