#!/bin/sh
# The acceptance criteria that need the running stack. Takes about two minutes.
set -eu
cd "$(dirname "$0")/.."
core="docker compose --profile core"
dev="docker compose --profile core --profile dev run --rm -T --no-deps"
run=$(date +%s)
sql() { $core exec -T arivien-store sqlite3 /data/arivien.db ".timeout 5000" "$1"; }
wait_for() { # what, sql, expected
  for _ in $(seq 1 25); do
    got=$(sql "$2")
    [ "$got" = "$3" ] && { echo "PASS  $1"; return; }
    sleep 1
  done
  echo "FAIL  $1: got '$got', expected '$3'"; exit 1
}
cp secrets/phone.json secrets/phone.before
restore() {
  cat secrets/phone.before > secrets/phone.json && rm secrets/phone.before
  docker compose --profile dev rm -sfv phone-stub >/dev/null 2>&1
  $core up -d >/dev/null 2>&1
}
trap restore EXIT

spy=$(mktemp)
$dev mosquitto-sub -t frigate/events -C 1 -W 12 > "$spy" 2>/dev/null &
$dev mock-camera once "$run.dog" dog after_hours 7 2>/dev/null
wait_for "a dog is suppressed, and the decision is stored" "SELECT decision FROM decisions WHERE event_id='$run.dog'" suppress
wait $! || true
[ ! -s "$spy" ] || { echo "FAIL  another client could read frigate/events"; exit 1; }
rm -f "$spy"; echo "PASS  the broker lets only the normalizer read frigate/events"

$core stop arivien-guardrails >/dev/null 2>&1
$dev mock-camera once "$run.down" person after_hours 6 2>/dev/null
wait_for "guardrails down: the event is stored" "SELECT status FROM events WHERE event_id='$run.down'" emitted
sleep 3
wait_for "guardrails down: no decision and no alert" "SELECT (SELECT COUNT(*) FROM decisions WHERE event_id='$run.down') + (SELECT COUNT(*) FROM alerts WHERE event_id='$run.down')" 0
$core start arivien-guardrails >/dev/null 2>&1
wait_for "guardrails back: the waiting event becomes an alert" "SELECT topic FROM alerts WHERE event_id='$run.down'" arivien/alerts/pending

HARNESS_MAX_STEPS=1 $core up -d arivien-harness >/dev/null 2>&1
$dev mock-camera once "$run.truck" truck loading_dock 31 2>/dev/null
wait_for "a budget of one step escalates a harmless event" \
  "SELECT topic, json_extract(payload,'\$.budget_exhausted'), json_extract(payload,'\$.steps_used') FROM alerts WHERE event_id='$run.truck'" "arivien/alerts/pending|1|1"

wait_for "one trace id leads from event to decision to alert" \
  "SELECT COUNT(DISTINCT t) FROM (SELECT json_extract(payload,'\$.trace_id') t FROM events WHERE event_id='$run.down' UNION ALL SELECT json_extract(payload,'\$.trace_id') FROM decisions WHERE event_id='$run.down' UNION ALL SELECT json_extract(payload,'\$.trace_id') FROM alerts WHERE event_id='$run.down')" 1
wait_for "no raw camera message in the shared store" "SELECT COUNT(*) FROM events WHERE payload LIKE '%raw_payload%'" 0

# ---- phone and approval screen ----
docker compose --profile dev up -d --no-deps phone-stub >/dev/null 2>&1
phone() { docker compose --profile dev logs --no-log-prefix phone-stub 2>/dev/null | grep -F "$1" || true; }
echo '{"ntfy": {"server": "http://phone-stub:8080", "topic": "test-topic", "token": null}}' > secrets/phone.json
REMIND_AFTER_S=3 $core up -d arivien-console >/dev/null 2>&1
$dev mock-camera once "$run.phone" person stock_room 6 2>/dev/null
for _ in $(seq 1 25); do [ -n "$(phone 'Still waiting')" ] && break; sleep 1; done
[ -n "$(phone '"title":"Person in a closed area"')" ] || { echo "FAIL  no phone message"; exit 1; }
echo "PASS  the phone gets the alert"
[ -n "$(phone 'Still waiting')" ] || { echo "FAIL  no reminder"; exit 1; }
echo "PASS  the phone gets a reminder when nobody answers"
[ -z "$(phone 'stock')" ] || { echo "FAIL  the zone name left the site"; exit 1; }
echo "PASS  the phone message holds no place names"

id="$run.phone:unauthorized_presence" body="{\"alert_id\":\"$run.phone:unauthorized_presence\",\"verdict\":\"approved\",\"note\":\"test\"}"
ask() { curl -sk -o /dev/null -w '%{http_code}' --max-time 10 -H 'Content-Type: application/json' "$@"; }
login="admin:$(cat secrets/caddy_admin)" url=https://localhost:8443/api/decide
expect() { [ "$2" = "$3" ] && echo "PASS  $1" || { echo "FAIL  $1: got $2, expected $3"; exit 1; }; }
expect "no answer without a login" "$(ask -H 'X-Arivien-Action: 1' -d "$body" $url)" 401
expect "no answer from another website" "$(ask -u "$login" -d "$body" $url)" 403
forged=$($core exec -T arivien-harness bash -c "exec 3<>/dev/tcp/arivien-console/8080; printf 'POST /api/decide HTTP/1.1\r\nHost: c\r\nX-Arivien-User: admin\r\nX-Arivien-Action: 1\r\nContent-Length: ${#body}\r\nConnection: close\r\n\r\n%s' '$body' >&3; head -1 <&3" | cut -d' ' -f2)
expect "the agent cannot approve its own alert" "$forged" 401
expect "a person can answer" "$(ask -u "$login" -H 'X-Arivien-User: somebody-else' -H 'X-Arivien-Action: 1' -d "$body" $url)" 200
expect "only once" "$(ask -u "$login" -H 'X-Arivien-Action: 1' -d "$body" $url)" 409
wait_for "the answer is stored with the name from the login" "SELECT person, verdict FROM approvals WHERE event_key='$id'" "admin|approved"
$core exec -T arivien-console /usr/local/bin/arivien-console --audit | grep -q ' 0 changed' && echo "PASS  the signature is valid"
sql "UPDATE approvals SET verdict='rejected' WHERE event_key='$id'"
$core exec -T arivien-console /usr/local/bin/arivien-console --audit >/dev/null && { echo "FAIL  a changed answer was not found"; exit 1; }
echo "PASS  a changed answer is found"
sql "DELETE FROM approvals WHERE event_key='$id'"
echo "ACCEPTANCE TEST PASSED"
