# Arivien Platform: settings and daily use

**Covers:** setting up a site on the screen, the ready setups, phone, Home Assistant, users and
reports. **Does not cover:** installing the computer ([04-local-setup.md](04-local-setup.md)) and how
the parts work inside ([03-system-design.md](03-system-design.md)).

**Contents:** [7.1 First setup](#71-first-setup) · [7.2 Cameras](#72-cameras) · [7.3 Areas](#73-areas) · [7.4 Ready setups](#74-ready-setups) · [7.5 Phone](#75-phone) · [7.6 Home Assistant](#76-home-assistant) · [7.7 Users](#77-users) · [7.8 Alerts and reports](#78-alerts-and-reports) · [7.9 How a change is applied](#79-how-a-change-is-applied) · [7.10 What it cannot do](#710-what-it-cannot-do) · [7.11 Live and recordings](#711-live-and-recordings) · [7.12 When something does not work](#712-when-something-does-not-work)

## 7.1 First setup

`sh scripts/install.sh --network` starts everything and prints the address. Sign in as `admin` with
the first password, which the installer shows at the end. The page **Overview** then leads through five steps:

1. **This place:** kind of place, name, opening hours, holidays.
2. **Camera:** choose the brand, test, see the picture, save.
3. **Areas:** draw on the picture where a rule applies.
4. **Phone:** scan a code.
5. **Password:** choose your own.

No file has to be edited. The browser warns once, because the certificate is self-made. On a
computer that uses Arivien every day, load the certificate of the site from the login page and add it
to the trusted ones: then the warning is gone.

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

**More to look for:** a camera can also watch for things such as a backpack, a suitcase, a bicycle, a
laptop or a bottle. The list holds what the model of Frigate knows. A thing gives an alert only in an
area where you tick it.

## 7.3 Areas

Click corner after corner on the live picture, up to 30. Click the first corner again, or press Enter
or **Done**, to finish. Backspace takes the last corner away. Afterwards a corner can be moved with the
mouse, a finger or the arrow keys, a small point between two corners makes a new one, and a
double-click removes one. **Whole picture** takes everything.

The page also says what the camera sees at this moment and in which area it came. So you can walk
through the area and see at once whether it is drawn well.

**What else counts here?** A rule is about people first. Vehicles, animals and things can be ticked
for each area.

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

An area can be changed or removed while alerts from it still wait. They keep what was true when they
came: they can be answered, and a ticket can be opened. After an answer the screen says what was saved
and where the alert is now, and waits until you go on to the next one.

## 7.4 Ready setups

| Place | Ready areas |
|---|---|
| Shopping mall or shop | Entrance, Staff only, Cash counter, Expensive goods, Reserved parking, Loading bay |
| Pharma plant | Compounding room, Narcotics store, Clean room door, Filling line, Finished goods, Dispatch bay |
| Factory, warehouse, hospital, office, campus, home | See `crates/settings/src/industries.json` |

A ready area brings its rule, its time and its hours. You only draw it. All of it can be changed.

## 7.5 Phone

### The Arivien app

Every person switches it on for their own phone or computer under **App**, also a guard. Nothing has to
be chosen by an administrator, and no store and no other company is needed.

1. **Trust Arivien.** Load the certificate on the login page and trust it on the phone. Without this the
   browser allows no app. With a certificate that phones know already, this step falls away.
2. **Put Arivien on the first screen.** Android: "Install the app". iPhone: in Safari tap Share, "Add to
   Home Screen", and open it from there (iOS 16.4 or newer).
3. **Switch the messages on** and send a test.

A tap on the message opens the alert. For that the phone must be in the same network or use a VPN; the
message itself arrives everywhere. Each message is encrypted for one phone. Google, Apple, Mozilla or
Microsoft carry it and cannot read it. Pictures are never in it.

Signing out switches the phone off. A new password or removing the login switches off all phones of
this person. An app that was deleted leaves the list by itself. One person can have 10 devices.

It is a web app: the same page, installed. It is not in Google Play or the App Store. **It was tested
with a pretend push service and not on a real phone.** The computer must reach the internet, because the
push services are there.

ntfy and Telegram work next to it. When one of them is broken, the others go on.

### ntfy and Telegram

**ntfy:** save, install the app, scan the code. On an iPhone type the channel. Whoever knows the channel
can read the messages. An own ntfy server can be set.

**Telegram:** make a bot with @BotFather, paste its token and save it. Then write any word to the bot
and press **Find my number**: Arivien reads who wrote to the bot, and you choose yourself or the
group. A bot cannot write to somebody who never wrote to it.

A test message goes out after each save, and the page says whether it left, or in plain words why
not. Without "Area, camera and time" the message holds no names of places, because it goes through a
service outside the building. **The blurred picture** can be sent too. It is off at first, and the clear
picture and the video never leave the building this way.

`secrets/phone.json` and `make phone` still work until somebody saves on the screen.

## 7.6 Home Assistant

In Home Assistant: install the app "Mosquitto broker", add the integration "MQTT", make a user for
Arivien. In Arivien: address, user, password, save. When both run on one computer, `localhost` or
`127.0.0.1` is right too, as long as the broker also answers on the other addresses of that computer.
The page says whether the connection stands, and what is wrong when it does not. The device "Arivien (name of the place)" then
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
different wrong passwords the login waits five minutes. A name may be written with small or
capital letters, a password may not. Nobody can sign in any more?
`make user LOGIN=admin ROLE=admin` gives a new password.

**A second step.** Under **Your account** everybody can switch on codes from an app on the phone, such as
Google Authenticator or Aegis (TOTP, RFC 6238). It works without the internet. From then on the password alone
opens nothing. It is off after the installation, and every administrator should switch it on.

- Eight spare codes are shown once. Each one works in place of the phone, one time.
- Phone and spare codes gone? Another administrator: **Users > Phone is gone**. Nobody else there?
  `make user LOGIN=name` on the computer gives a new password and switches the codes off.
- Five wrong codes, then five minutes of waiting, from whatever computer they come.
- Programs that send name and password with every request cannot give a code. Give them a login of their own
  with the role that they need.

**Who looked** lists who saw a picture or video that is not blurred, and when. The same person at the same
camera counts once in ten minutes. The camera program on `:8444` counts as a whole. The test picture while
an administrator sets a camera up is not in the list. It is kept for 180 days. When the disk is full, the
picture is shown all the same, and the log says so.

**From version 0.5:** logins in `secrets/caddy_users` are not taken over. Add these people again.

## 7.8 Alerts and reports

An alert shows a blurred picture, who else saw something, and why it needs you. The clear picture and
the video open on request. **Reports** count visits for each area and hour, show false alarms and how
long an answer takes, and give a file for Excel.

One object counts once for each visit that the camera can follow. Somebody who leaves the picture and
comes back counts again, and somebody who walks through two counted areas counts in one of them. Use
the numbers to compare hours and days, not as an exact count of visitors.

The reports refresh by themselves: "Today" every five seconds, longer spans every 30. "People came in"
counts everybody who stayed at least five seconds in one of your areas, whatever the area is for.
"Last seen" lists the newest visits by name, also those that were too short to count and people
outside every area. "How many alerts?" and "How many people came in today?" on the page Ask use the
same numbers; a new event can be asked for after about ten seconds.

## 7.9 How a change is applied

1. The server checks every field. A wrong one is marked on the page.
2. The rules are written to a new folder and loaded with the code that the services use.
3. Frigate checks its new configuration. If it refuses, nothing has changed.
4. The settings are stored, with person and time, and the folder is switched in one step.
5. Services with new rules start again, in a few seconds. New or moved **areas** count within about a
   second. If a camera changed, Frigate starts again: **no camera watches for about half a minute.**

The page **System** lists the last 30 versions, and each one can be brought back. The backup holds the
settings and the camera passwords. It is encrypted.

Before the first save the site runs with the files in `semantics/` and `configs/frigate/config.yml`.
Afterwards they are only the base: ontology, limits and hardware come from there, while cameras, areas
and hours come from the screen.

## 7.10 What it cannot do

- It does not notice that somebody is **missing**, for example an empty reception.
- It does not check protective clothing, does not recognise faces and does not read number plates.
- It cannot tell whether a machine runs, and does not know a forklift from a truck. Both need a
  detection model of their own.
- It knows about 80 kinds of things. A kind that is not in the list needs a model of its own.
- An object is where its lowest middle point is: for a person, the feet. If a shelf hides the feet,
  draw the area so that it holds the lowest point that the camera sees.
- The brand addresses come from public documentation and were **not tried on real cameras** of these
  brands. The test before saving shows at once whether one fits.
- Home Assistant was tested with an MQTT broker, **not with a real Home Assistant**.

## 7.11 Live and recordings

**Live** shows video, not single pictures. The browser gets the small stream of the camera as it is,
and the big one when you open a camera. If the browser does not know the format (often H.265), this
computer changes it, which costs some processor time. If no video comes at all, the page shows about
one picture a second, and tries video again later. Areas are drawn on the picture. "What the cameras
recognise" shows the frames around people and things instead, as single pictures.

**Recordings** shows one camera and one day: where in the day video is kept, and what was seen when.
Click on the bar or on a sighting, jump to the next one, or download a piece of at most ten minutes.
A sighting plays its own time only, from five seconds before to five seconds after, and never more than
ten minutes. A click on the bar opens up to ten minutes. The length is known at once, and only the
seconds around the shown moment are loaded. Video is kept while something moves, for as many days as the page **System** says. With 0 days nothing
is recorded.

Some browsers read the list of the recording by themselves, Safari on older iPhones is one. **Safari was
not tried.** A camera with single pictures (many webcams) is recorded with at most 4 Mbit/s.

## 7.12 When something does not work

| What you see | Why, and what to do |
|---|---|
| "Not secure" in the browser | The certificate is made by your own computer. Load it from the login page and trust it, or put your own in `certs/` |
| The first password is refused | It counts only until somebody chose another. The installer shows it again while it is valid. Else `make user LOGIN=admin ROLE=admin` |
| The page Dashboards does not open | They are an extra: `sh scripts/install.sh --dashboards` |
| Home Assistant is "Not connected" | The page says which part is wrong: no computer at this address, no broker, or the password |
| Telegram: "chat not found" | Nobody wrote to the bot yet. Write to it, then **Find my number** |
| Somebody stood in the area, but no alert | Ask "What was ignored today?" on the page **Ask**. It says why: too short, not sure enough, or an alert for the same thing a moment before |
| Recognition is late | See the time for one picture on the page **System**. Above 100 ms this computer is too slow: fewer cameras, or a detector such as Coral ([4.1](04-local-setup.md#41-hardware-sizing-by-camera-count)) |
