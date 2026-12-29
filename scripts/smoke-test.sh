#!/bin/sh
# A person stays in a closed area: an alert must wait for a person's decision.
# It uses an area of this site, whatever is drawn there. Areas that are open now do not count.
set -eu
cd "$(dirname "$0")/.."
dev="docker compose --profile core --profile dev run --rm -T --no-deps"
sql() { docker compose --profile core exec -T arivien-store sqlite3 /data/arivien.db "$1"; }
id="$(date +%s).smoke-$$"
out=$(mktemp)
trap 'rm -f "$out"' EXIT

docker compose --profile core exec -T arivien-normalizer true 2>/dev/null || { echo "FAIL: arivien-normalizer does not run. Start with: make up-core"; exit 1; }
area=$(docker compose --profile core exec -T arivien-normalizer /usr/local/bin/arivien-normalizer --test-area | tr -d '\r') || {
  echo "NOT TESTED: no area of this site is closed right now, so nobody can be reported in one."
  echo "Draw an area where nobody may be (Setup, Areas), or try again outside its opening hours."
  exit 2
}
# shellcheck disable=SC2086
set -- $area
zone=$1 seconds=$2 camera=$3 stay=$(($2 + 2))
echo "Area $zone on camera $camera: a person stays $stay seconds, the rule asks for $seconds."

# Two alerts of a kind at one place within cooldown_s become one, so wait after an earlier test.
last=$(sql "SELECT CAST(COALESCE(MAX(started_at),0) AS INT) FROM events JOIN decisions USING(event_key) WHERE decision='pass' AND zone='$zone' AND camera='$camera'")
pause=$((last + 31 - $(date +%s)))
if [ "$pause" -gt 0 ] && [ "$pause" -lt 60 ]; then sleep "$pause"; fi

# At a real site other alerts can come in between, so listen until ours is there.
$dev mosquitto-sub -t arivien/alerts/pending -W $((stay + 25)) > "$out" 2>/dev/null &
listener=$!
sleep 3
$dev mock-camera once "$id" person "$zone" "$stay" 0.91 "$camera" 2>/dev/null
n=0
until grep -q "\"event_id\":\"$id\"" "$out" || [ $n -ge 20 ]; do n=$((n + 1)); sleep 1; done
kill $listener 2>/dev/null || true
if ! grep "\"event_id\":\"$id\"" "$out"; then
  echo "FAIL: no alert on arivien/alerts/pending. What the site knows about this person:"
  sql "SELECT e.event_type, COALESCE(d.decision,'no decision'), COALESCE(json_extract(d.payload,'\$.reason'),''), COALESCE(a.topic,'no alert') FROM events e LEFT JOIN decisions d USING(event_key) LEFT JOIN alerts a USING(event_key) WHERE e.event_id='$id'" | grep . \
    || echo "Nothing: the camera message did not become an event. Look at: make logs S=normalizer"
  exit 1
fi
grep "\"event_id\":\"$id\"" "$out" | grep -q '"requires_human_approval":true' || { echo "FAIL: it does not ask a person"; exit 1; }
sleep 1
sql "SELECT e.event_type, d.decision, a.topic FROM events e JOIN decisions d USING(event_key) JOIN alerts a USING(event_key) WHERE e.event_id='$id'" \
  | grep -x 'unauthorized_presence|pass|arivien/alerts/pending' || { echo "FAIL: event, decision and alert are not all stored"; exit 1; }
echo "SMOKE TEST PASSED"
