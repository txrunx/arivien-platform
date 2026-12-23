#!/bin/sh
# The acceptance criteria that need the running stack. Takes about a minute and a half.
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

expect() { [ "$2" = "$3" ] && echo "PASS  $1" || { echo "FAIL  $1: got '$2', expected '$3'"; exit 1; }; }
has() { case $2 in *"$3"*) echo "PASS  $1" ;; *) echo "FAIL  $1: no '$3' in: $2"; exit 1 ;; esac; }
# A request from inside arivien-core: METHOD HOST PORT PATH [BODY] [HEADER]
inside() {
  $core exec -T arivien-harness bash -c 'exec 3<>/dev/tcp/$2/$3; printf "%s %s HTTP/1.1\r\nHost: $2\r\n%sContent-Type: application/json\r\nContent-Length: %s\r\nConnection: close\r\n\r\n%s" "$1" "$4" "${6:-}" "${#5}" "$5" >&3; cat <&3' - "$1" "$2" "$3" "$4" "${5:-}" "${6:-}"
}
zone_time=$(sed -n 's/^timezone: *\([^ ]*\).*/\1/p' semantics/zones.yaml)
night=$(TZ=$zone_time date -d 'today 00:25' +%s)
[ "$night" -lt $((run - 200)) ] || night=$((night - 86400))
refused() { inside GET arivien-semantic-validator 9100 /metrics | sed -n 's/^shacl_validations_total{conforms="false"} //p'; }

# ---- rules and shapes ----
before=$(refused)
spy=$(mktemp)
$dev mosquitto-sub -t frigate/events -C 1 -W 8 > "$spy" 2>/dev/null &
$dev mock-camera past 2>/dev/null <<END
$run.dog dog after_hours 7 $((run - 60))
$run.weak person after_hours 9 $((run - 60)) 0.3
$run.night person loading_dock 130 $night
$run.person person stock_room 9 $((run - 60))
END
wait_for "a dog is suppressed, and the decision is stored" "SELECT decision FROM decisions WHERE event_id='$run.dog'" suppress
wait_for "a weak score is suppressed" "SELECT decision FROM decisions WHERE event_id='$run.weak'" suppress
has "the shapes refuse it too, and name the reason" "$(sql "SELECT conforms || report FROM shacl_reports WHERE report_id='$run.weak:unauthorized_presence:event'")" "score of 0.5 or more"
[ "$(refused)" -gt "${before:-0}" ] || { echo "FAIL  the refusal is not counted"; exit 1; }
echo "PASS  the refusal is counted"
wait_for "the agent wants a plain message, is refused, and asks for a person" \
  "SELECT group_concat(tool || ' ' || outcome, ', ') FROM (SELECT * FROM tool_calls WHERE event_key='$run.person:unauthorized_presence' ORDER BY step) WHERE tool NOT LIKE 'z%' AND tool NOT LIKE 'search%'" \
  "send_notification rejected, request_human_review ran"
wait_for "the alert names its report" "SELECT json_extract(payload,'\$.shacl_report_id') FROM alerts WHERE event_id='$run.person'" "$run.person:unauthorized_presence:event"
trace=$($core exec -T arivien-console /usr/local/bin/arivien-console --trace "$run.person")
for part in ns#Person UnauthorizedPresence id/zone/stock_room '"stage": "alert"' request_human_review; do
  case $trace in *"$part"*) ;; *) echo "FAIL  the trace has no $part"; exit 1 ;; esac
done
echo "PASS  the trace leads from the word to the class, the graph, the checks and the action"
ns='{"@vocab":"https://arivien.local/ns#"}' id=https://arivien.local/id
has "one event cannot be authorized and unauthorized" "$(inside POST arivien-semantic-validator 8080 /validate "{\"@context\":$ns,\"@id\":\"$id/event/t\",\"@type\":[\"AuthorizedPresence\",\"UnauthorizedPresence\"]}")" "owl:disjointWith"
has "a camera in a zone is in the site of the zone" "$(inside POST arivien-semantic-validator 8080 /infer "{\"@context\":$ns,\"@id\":\"$id/camera/new\",\"hangsIn\":{\"@id\":\"$id/zone/stock_room\"}}")" "$id/site/main"
wait $! || true
[ ! -s "$spy" ] || { echo "FAIL  another client could read frigate/events"; exit 1; }
rm -f "$spy"; echo "PASS  the broker lets only the normalizer read frigate/events"
has "OPA answers questions" "$(inside POST opa 8181 /v1/data/arivien/tools/verdict '{"input":{"tool":"unlock_door"}}')" '"deny"'
has "nobody can change a rule in OPA" "$(inside PUT opa 8181 /v1/policies/x 'package x')" "401"

# ---- questions ----
login="admin:$(cat secrets/caddy_admin)"
question() { curl -sk --max-time 10 -u "$login" -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "{\"question\":\"$1\"}" https://127.0.0.1:8443/api/ask; }
for _ in $(seq 1 25); do [ "$(inside GET arivien-rag 8080 /health | grep -c '"ok":true')" = 1 ] && case $(question "person in the loading bay after midnight") in *$run.night*) break ;; esac; sleep 1; done
night_answer=$(question "person in the loading bay after midnight")
has "a question is answered with the event as its source" "$night_answer" "$run.night:loitering"
has "and with the way that was used" "$night_answer" '"route":"structured"'
has "a question about the rules is answered from the documents" "$(question "What is the after-hours policy?")" "doc:after-hours-policy#"
has "what is not known is not invented" "$(question "did anyone steal a bike at 3am last Tuesday")" '"abstained":true'
has "and it is counted" "$(inside GET arivien-rag 9100 /metrics)" 'rag_abstain_total{reason="nothing_found"}'
has "another site is refused" "$(question "What happened at site berlin yesterday?")" '"reason":"other_site"'
has "names are refused" "$(question "What is the name of the person in the stock room?")" '"reason":"private"'
rag() { $core exec -T arivien-rag sqlite3 /index/rag.db ".timeout 5000" "$1"; }
expect "no private field is in the index" "$(rag "SELECT COUNT(*) FROM chunks WHERE text || synonyms || ref_id LIKE '%raw_payload%' OR text LIKE '%snapshot%'")" 0
expect "a suppressed event is not in the index" "$(rag "SELECT COUNT(*) FROM chunks WHERE ref_id LIKE '$run.dog%' OR ref_id LIKE '$run.weak%'")" 0
[ "$(rag "SELECT COUNT(*) FROM questions WHERE abstained=0 AND citations LIKE '%$run.night%'")" -gt 0 ] && echo "PASS  the sources of each answer are stored"

# ---- something is down ----
$core stop -t 2 arivien-guardrails arivien-semantic-validator >/dev/null 2>&1
echo "$run.down person after_hours 6 $((run - 30))" | $dev mock-camera past 2>/dev/null
wait_for "guardrails down: the event is stored" "SELECT status FROM events WHERE event_id='$run.down'" emitted
sleep 2
wait_for "guardrails down: no decision and no alert" "SELECT (SELECT COUNT(*) FROM decisions WHERE event_id='$run.down') + (SELECT COUNT(*) FROM alerts WHERE event_id='$run.down')" 0
docker start "$($core ps -aq arivien-guardrails)" >/dev/null
wait_for "rule check down: the event is held" "SELECT decision, json_extract(payload,'\$.reason') FROM decisions WHERE event_id='$run.down'" "hold|semantic_shapes"
$core stop -t 2 opa >/dev/null 2>&1
$core start arivien-semantic-validator >/dev/null 2>&1
until [ "$(docker inspect -f '{{.State.Health.Status}}' "$($core ps -q arivien-semantic-validator)")" = healthy ]; do sleep 1; done
echo "$run.noopa truck loading_dock 40 $((run - 60))" | $dev mock-camera past 2>/dev/null
wait_for "OPA down: no tool runs, and a person decides about a harmless event" \
  "SELECT topic, (SELECT COUNT(*) FROM tool_calls WHERE event_key=a.event_key AND outcome='ran') FROM alerts a WHERE event_id='$run.noopa'" "arivien/alerts/pending|0"
has "OPA down: a question is refused" "$(question "trucks today")" '"reason":"scope_unavailable"'
$core start opa >/dev/null 2>&1
until [ "$(docker inspect -f '{{.State.Health.Status}}' "$($core ps -q opa)")" = healthy ]; do sleep 1; done

HARNESS_MAX_STEPS=1 $core up -d --no-deps arivien-harness >/dev/null 2>&1
echo "$run.truck truck loading_dock 31 $((run - 40))" | $dev mock-camera past 2>/dev/null
wait_for "a budget of one step escalates a harmless event" \
  "SELECT topic, json_extract(payload,'\$.budget_exhausted'), json_extract(payload,'\$.steps_used') FROM alerts WHERE event_id='$run.truck'" "arivien/alerts/pending|1|1"
$core up -d --no-deps arivien-harness >/dev/null 2>&1

wait_for "one trace id leads from event to decision to alert" \
  "SELECT COUNT(DISTINCT t) FROM (SELECT json_extract(payload,'\$.trace_id') t FROM events WHERE event_id='$run.person' UNION ALL SELECT json_extract(payload,'\$.trace_id') FROM decisions WHERE event_id='$run.person' UNION ALL SELECT json_extract(payload,'\$.trace_id') FROM alerts WHERE event_id='$run.person')" 1
wait_for "no raw camera message in the shared store" "SELECT COUNT(*) FROM events WHERE payload LIKE '%raw_payload%'" 0

# ---- phone and approval screen ----
docker compose --profile dev up -d --no-deps phone-stub >/dev/null 2>&1
phone() { docker compose --profile dev logs --no-log-prefix phone-stub 2>/dev/null | grep -F "$1" || true; }
echo '{"ntfy": {"server": "http://phone-stub:8080", "topic": "test-topic", "token": null}}' > secrets/phone.json
REMIND_AFTER_S=3 $core up -d --no-deps arivien-console >/dev/null 2>&1
echo "$run.phone person stock_room 6 $((run - 20))" | $dev mock-camera past 2>/dev/null
for _ in $(seq 1 25); do [ -n "$(phone 'Still waiting')" ] && break; sleep 1; done
[ -n "$(phone '"title":"Person in a closed area"')" ] || { echo "FAIL  no phone message"; exit 1; }
echo "PASS  the phone gets the alert"
[ -n "$(phone 'Still waiting')" ] || { echo "FAIL  no reminder"; exit 1; }
echo "PASS  the phone gets a reminder when nobody answers"
[ -z "$(phone 'stock')" ] || { echo "FAIL  the zone name left the site"; exit 1; }
echo "PASS  the phone message holds no place names"

id="$run.phone:unauthorized_presence" body="{\"alert_id\":\"$run.phone:unauthorized_presence\",\"verdict\":\"approved\",\"note\":\"test\"}"
ask() { curl -sk -o /dev/null -w '%{http_code}' --max-time 10 -H 'Content-Type: application/json' "$@"; }
url=https://127.0.0.1:8443/api/decide
expect "no answer without a login" "$(ask -H 'X-Arivien-Action: 1' -d "$body" $url)" 401
expect "no answer from another website" "$(ask -u "$login" -d "$body" $url)" 403
forged=$(inside POST arivien-console 8080 /api/decide "$body" "$(printf 'X-Arivien-User: admin\r\nX-Arivien-Action: 1\r\n.')" | head -1 | cut -d' ' -f2)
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
