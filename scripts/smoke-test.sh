#!/bin/sh
# A person stays in the after_hours zone: an alert must wait for a person's decision.
set -eu
cd "$(dirname "$0")/.."
dev="docker compose --profile core --profile dev run --rm -T --no-deps"
id="$(date +%s).smoke-$$"
out=$(mktemp)
trap 'rm -f "$out"' EXIT
# Two alerts of a kind at one place within cooldown_s become one, so wait after an earlier test.
last=$(docker compose exec -T arivien-store sqlite3 /data/arivien.db \
  "SELECT CAST(COALESCE(MAX(started_at),0) AS INT) FROM events JOIN decisions USING(event_key) WHERE decision='pass' AND zone='after_hours' AND camera='dock'")
pause=$((last + 31 - $(date +%s)))
if [ "$pause" -gt 0 ] && [ "$pause" -lt 60 ]; then sleep "$pause"; fi
$dev mosquitto-sub -t arivien/alerts/pending -C 1 -W 25 > "$out" 2>/dev/null &
listener=$!
sleep 3
$dev mock-camera once "$id" person after_hours 7 2>/dev/null
wait $listener || { echo "FAIL: no alert on arivien/alerts/pending"; exit 1; }
cat "$out"
grep -q "\"event_id\":\"$id\"" "$out" || { echo "FAIL: the alert is about another event"; exit 1; }
grep -q '"requires_human_approval":true' "$out" || { echo "FAIL: it does not ask a person"; exit 1; }
sleep 1
docker compose exec -T arivien-store sqlite3 /data/arivien.db \
  "SELECT e.event_type, d.decision, a.topic FROM events e JOIN decisions d USING(event_key) JOIN alerts a USING(event_key) WHERE e.event_id='$id'" \
  | grep -x 'unauthorized_presence|pass|arivien/alerts/pending' || { echo "FAIL: event, decision and alert are not all stored"; exit 1; }
echo "SMOKE TEST PASSED"
