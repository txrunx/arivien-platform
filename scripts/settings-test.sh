#!/bin/sh
# Settings, users and Home Assistant on the running stack, through the same door as a
# browser. The settings from before come back at the end. Takes about a minute.
set -eu
cd "$(dirname "$0")/.."
core="docker compose --profile core"
host=$(sh scripts/address.sh)
base=https://$host:8443
now=$(date +%s)
run=$now.$$
dir=$(mktemp -d)
sql() { $core exec -T arivien-store sqlite3 /data/arivien.db ".timeout 5000" "$1"; }
in_settings() { $core exec -T arivien-settings "$@"; }
expect() { [ "$2" = "$3" ] && echo "PASS  $1" || { echo "FAIL  $1: got '$2', expected '$3'"; exit 1; }; }
has() { case $2 in *"$3"*) echo "PASS  $1" ;; *) echo "FAIL  $1: no '$3' in: $(printf %s "$2" | head -c 400)"; exit 1 ;; esac; }
# LOGIN METHOD-OR-BODY PATH: the login is name:password, or - for none
as() {
  who=$1 body=$2 path=$3
  [ "$who" = - ] || set -- -u "$who"
  [ "$who" != - ] || set --
  [ "$body" = GET ] || set -- "$@" -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "$body"
  curl -sk --max-time 30 "$@" "$base$path"
}
value() { sed -n "s/.*\"$1\":\([^,}]*\).*/\1/p" | head -1; }
wait_text() { # what, command, text
  for _ in $(seq 1 30); do case $(eval "$2") in *"$3"*) echo "PASS  $1"; return ;; esac; sleep 1; done
  echo "FAIL  $1: no '$3' in: $(eval "$2" | head -c 400)"; exit 1
}

in_settings tar -C /settings -cf - . > "$dir/before.tar"
restore() {
  $core stop -t 3 arivien-settings >/dev/null 2>&1 || true
  $core run --rm -T --no-deps --entrypoint sh arivien-settings -c 'find /settings -mindepth 1 -delete; tar -C /settings -xf -' < "$dir/before.tar" 2>/dev/null
  $core run --rm -T --no-deps --entrypoint sh arivien-settings -c '[ -e /settings/settings.json ] || rm -f /phone/phone.json /home-assistant/home.json' </dev/null 2>/dev/null
  unset PUSH_ALSO
  $core up -d --no-deps arivien-settings arivien-notifier >/dev/null 2>&1
  docker compose --profile dev rm -sfv home-stub phone-stub >/dev/null 2>&1
  rm -rf "$dir"
}
trap restore EXIT

# A login of its own, so that this works on a site where admin has another password.
out=$(in_settings /usr/local/bin/arivien-settings --add-user tester admin)
admin="tester:$(printf %s "$out" | sed -n 's/.*password \([^ ]*\).*/\1/p')"
# For this test a pretend push service counts too.
export PUSH_ALSO=http://phone-stub:8080/
$core up -d --no-deps arivien-settings arivien-notifier >/dev/null 2>&1
wait_text "a login made at the computer works" 'as "$admin" GET /settings/api/public' '"person":"tester"'
docker compose --profile dev up -d --wait --no-deps home-stub phone-stub >/dev/null 2>&1

# ---- the door ----
expect "http:// goes on to https://" "$(curl -s --max-time 10 -o /dev/null -w '%{http_code} %{redirect_url}' "http://$host:8443/live")" "308 $base/live"
has "everybody can load the certificate of the site" "$(as - GET /login/certificate.crt)" "BEGIN CERTIFICATE"
expect "with it the browser has nothing to warn about" "$(curl -s --max-time 10 --cacert certs/ca.crt -o /dev/null -w '%{http_code}' "$base/login")" 200
day=$((now / 86400 * 86400))
for p in stream/gate live/gate "film/gate/$day/$((day + 60))" "hls/gate/$day/$((day + 60))/master.m3u8"; do
  code=$(curl -sk --http1.1 --max-time 10 -o /dev/null -w '%{http_code}' -H 'Connection: Upgrade' -H 'Upgrade: websocket' -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' "$base/camera/$p")
  expect "no login, no video: ${p%%/*}" "$code" 401
done

# ---- who may do what ----
has "no settings without a login" "$(as - GET /settings/api/state)" "Sign in first"
as "$admin" '{"name":"looker","password":"looker-test-1","role":"viewer"}' /settings/api/users >/dev/null
has "somebody who only looks sees no settings" "$(as looker:looker-test-1 GET /settings/api/state)" "Only an administrator"
has "and cannot answer an alert" "$(as looker:looker-test-1 '{"alert_id":"x","verdict":"approved"}' /api/decide)" "not answer"
forged=$(curl -sk --max-time 10 -u looker:looker-test-1 -H 'X-Arivien-Role: admin' -H 'X-Arivien-User: admin' $base/settings/api/state)
has "a forged header changes nothing" "$forged" "Only an administrator"
as "$admin" '{"do":"remove","name":"looker"}' /settings/api/users >/dev/null
has "a removed user is out" "$(as looker:looker-test-1 GET /settings/api/public)" "Sign in first"

# ---- a second step at the sign-in, and who looked ----
enter() { as - "{\"name\":\"looker\",\"password\":\"looker-test-1\",\"code\":\"$1\"}" /login/in; }
as "$admin" '{"name":"looker","password":"looker-test-1","role":"guard"}' /settings/api/users >/dev/null
key=$(as looker:looker-test-1 '{"do":"new","password":"looker-test-1"}' /settings/api/factor | sed -n 's/.*"secret":"\([A-Z2-7]*\)".*/\1/p')
totp() { sh scripts/totp.sh "$key" "$1"; }
has "a wrong code does not switch it on" "$(as looker:looker-test-1 '{"do":"on","code":"x"}' /settings/api/factor)" "not right"
has "the code of the phone switches it on" "$(as looker:looker-test-1 "{\"do\":\"on\",\"code\":\"$(totp 0)\"}" /settings/api/factor)" '"spare"'
has "then the password alone opens nothing" "$(enter '')" '"code":true'
has "also not for a program" "$(as looker:looker-test-1 GET /settings/api/public)" "Sign in first"
code=$(totp 1)
expect "with the code it does" "$(enter "$code")" '{"ok":true}'
has "a code counts once" "$(enter "$code")" "not right"
has "an administrator helps when the phone is gone" "$(as "$admin" '{"do":"factor_off","name":"looker"}' /settings/api/users)" '"users"'
expect "then the password is enough again" "$(enter '')" '{"ok":true}'
as looker:looker-test-1 GET "/camera/live/look-$$" >/dev/null
as looker:looker-test-1 GET "/camera/%6cive/hidden-$$" >/dev/null
looked=$(as "$admin" GET /settings/api/views)
has "it is recorded who looked at a camera" "$looked" "\"person\":\"looker\",\"what\":\"live\",\"which\":\"look-$$\""
has "also with a disguised address" "$looked" "hidden-$$"
has "a guard does not see this list" "$(as looker:looker-test-1 GET /settings/api/views)" "Only an administrator"
as "$admin" '{"do":"remove","name":"looker"}' /settings/api/users >/dev/null

# ---- the app ----
has "a phone can load the app without a login" "$(as - GET /login/app.webmanifest)" '"display": "standalone"'
expect "and its picture" "$(curl -sk --max-time 10 "$base/login/icon-192.png" | head -c 4 | od -An -tx1 | tr -d ' ')" 89504e47
phone() { # endpoint
  printf '{"endpoint":"%s","name":"Test phone","keys":{"p256dh":"BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4","auth":"BTBZMqHH6r4Tts7J_aSIgg"}}' "$1"
}
has "nobody without a login gets alerts" "$(as - "$(phone http://phone-stub:8080/push/1)" /settings/api/app/on)" "Sign in first"
has "an address inside is not a push service" "$(as "$admin" "$(phone https://opa:8181/v1/data)" /settings/api/app/on)" "does not know"
has "somebody switches the app on" "$(as "$admin" "$(phone http://phone-stub:8080/push/1)" /settings/api/app/on)" '"id":'
case $(as "$admin" GET /settings/api/app) in *phone-stub*) echo "FAIL  the address of a phone is shown"; exit 1 ;; esac
echo "PASS  the address of a phone is never shown again"
pushed() { docker compose --profile dev logs --no-log-prefix phone-stub 2>/dev/null | tr -d '\0' | grep -aciE '^(content-encoding: aes128gcm|authorization: vapid t=)' || true; }
sleep 2
has "a test message goes out" "$(as "$admin" '{}' /settings/api/app/test)" '"ok":true'
wait_text "encrypted and signed" pushed 2

# ---- settings ----
revision=$(as "$admin" GET /settings/api/state | value revision)
settings() { # seconds of the area
  printf '{"revision":%s,"what":"test","settings":{"site":{"name":"Test plant","industry":"pharma","timezone":"Asia/Kolkata","hours":[]},"cameras":[{"name":"Test camera","address":"rtsp://192.0.2.1/a","user":"u","password":"pw-of-the-camera","areas":[{"name":"Test store","kind":"closed","points":[[0,0],[1,0],[1,1]],"seconds":%s},{"name":"Test door","kind":"counted","points":[[0,0],[0.5,0],[0.5,1]],"seconds":5}]}],"home":{"on":true,"host":"home-stub","port":1883}}}' "$revision" "$1"
}
has "a wrong value is refused with its field" "$(as "$admin" "$(settings 1)" /settings/api/save)" "cameras.0.areas.0.seconds"
has "good settings are saved" "$(as "$admin" "$(settings 8)" /settings/api/save)" '"revision":'
has "not when somebody else was faster" "$(as "$admin" "$(settings 9)" /settings/api/save)" "Somebody else"
case $(as "$admin" GET /settings/api/state) in *pw-of-the-camera*) echo "FAIL  the password of a camera is shown"; exit 1 ;; esac
echo "PASS  the password of a camera is never shown again"
has "Frigate gets the camera with its area" "$(in_settings cat /frigate/config.yml)" '"test_store"'
wait_text "the services take the new rules by themselves" '$core logs --no-log-prefix --tail 5 arivien-normalizer' "+s$((revision + 1))"
for s in arivien-normalizer arivien-guardrails arivien-semantic-validator; do
  until [ "$(docker inspect -f '{{.State.Health.Status}}' "$($core ps -q $s)")" = healthy ]; do sleep 1; done
done

# ---- an alert in the new area, and what Home Assistant gets ----
heard() { docker compose --profile dev exec -T home-stub mosquitto_sub -v -t '#' -W 2 2>/dev/null || true; }
wait_text "Arivien says that Home Assistant is connected" 'as "$admin" GET /settings/api/status' '"home":{"state":"ok"'
docker compose --profile dev exec -T home-stub mosquitto_sub -v -t 'arivien/#' -W 25 > "$dir/heard" 2>/dev/null &
listener=$!
sleep 1
printf '%s\n' "$run-old1 person test_store 9 $((now - 9000)) 0.9 test_camera" "$run-old2 person test_store 9 $((now - 6000)) 0.9 test_camera" "$run-seven person test_store 7 $((now - 30)) 0.9 test_camera" "$run-nine person test_store 9 $((now - 90)) 0.9 test_camera" "$run-door person test_door 9 $((now - 200)) 0.9 test_camera" "$run-again person test_store 9 $((now - 25)) 0.9 test_camera" |
  docker compose --profile core --profile dev run --rm -T --no-deps mock-camera past 2>/dev/null
decision() { sql "SELECT decision FROM decisions WHERE event_id='$run-$1'"; }
wait_text "9 seconds in an area with 8 are an alert" 'decision nine' pass
wait_text "7 seconds are none" 'decision seven' suppress
wait_text "an area that only counts gives no alert" 'decision door' suppress
wait_text "the report counts the visit" 'as "$admin" GET "/api/report?from=$((now - 3600))&to=$((now + 3600))"' '"area":"test_door"'
wait_text "what gave no alert can be asked for" 'as "$admin" "{\"question\":\"What was ignored in the test store?\"}" /api/ask' "too short"
wait_text "the area goes on in Home Assistant" 'cat "$dir/heard"' "/area/test_store ON"
found=$(heard)
has "Home Assistant finds the area by itself" "$found" "/area_test_store/config"
wait_text "the app gets the alert" '[ "$(pushed)" -ge 4 ] && echo yes' yes
case $(docker compose --profile dev logs --no-log-prefix phone-stub 2>/dev/null | tr -d '\0') in *"closed area"*) echo "FAIL  the push service can read the alert"; exit 1 ;; esac
echo "PASS  the push service cannot read it"
has "and gets the last alert" "$found" "Person in a closed area: Test store"
kill $listener 2>/dev/null || true

alert() { sql "SELECT payload FROM alerts WHERE event_key='$run-again:unauthorized_presence'"; }
wait_text "what keeps coming back gets the offer of a ticket" alert '"actions_awaiting_approval":["create_ticket"]'
has "a change can be taken back" "$(as "$admin" "{\"revision\":$((revision + 1))}" /settings/api/back)" "\"revision\":$((revision + 2))"

# ---- a ticket for an alert whose area is gone ----
wait_text "the area is gone from the rules" '$core logs --no-log-prefix --tail 5 arivien-semantic-validator' "+s$((revision + 2))"
until [ "$(docker inspect -f '{{.State.Health.Status}}' "$($core ps -q arivien-semantic-validator)")" = healthy ]; do sleep 1; done
answered=$(as "$admin" "{\"alert_id\":\"$run-again:unauthorized_presence\",\"verdict\":\"approved\",\"note\":\"\"}" /api/decide)
has "it is real, open ticket: also when the area was removed meanwhile" "$answered" '"ticket":'
case $answered in *ticket_error*) echo "FAIL  $answered"; exit 1 ;; esac
sql "DELETE FROM tickets WHERE event_key LIKE '$run%'; DELETE FROM approvals WHERE event_key LIKE '$run%'"
sql "DELETE FROM alerts WHERE event_key LIKE '$run%'; DELETE FROM decisions WHERE event_key LIKE '$run%'; DELETE FROM events WHERE event_key LIKE '$run%'"
echo "SETTINGS TEST PASSED"
