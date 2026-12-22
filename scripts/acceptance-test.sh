#!/bin/sh
# The acceptance criteria that need the running stack. Takes about a minute.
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
restore() { $core up -d >/dev/null 2>&1; }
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
echo "ACCEPTANCE TEST PASSED"
