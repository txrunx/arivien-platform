#!/bin/sh
# The acceptance criteria that need the running stack. Takes about a minute and a half.
set -eu
cd "$(dirname "$0")/.."
core="docker compose --profile core"
dev="docker compose --profile core --profile dev run --rm -T --no-deps"
now=$(date +%s)
run=$now.$$    # event ids look like those of Frigate: 1766400000.123-name
sql() { $core exec -T arivien-store sqlite3 /data/arivien.db ".timeout 5000" "$1"; }
wait_for() { # what, sql, expected
  for _ in $(seq 1 25); do
    got=$(sql "$2")
    [ "$got" = "$3" ] && { echo "PASS  $1"; return; }
    sleep 1
  done
  echo "FAIL  $1: got '$got', expected '$3'"; exit 1
}
# The pretend cloud has certificates of its own. A gateway that runs already is left alone.
sh scripts/cloud-test-certs.sh
gateway=arivien-gateway
[ -z "$($core --profile cloud-gateway ps -q arivien-gateway 2>/dev/null)" ] || gateway=
stub() { docker compose --profile dev logs --no-log-prefix site-stub 2>/dev/null; }
cp secrets/phone.json secrets/phone.before
restore() {
  cat secrets/phone.before > secrets/phone.json && rm secrets/phone.before
  $core --profile dev --profile cloud-gateway rm -sfv phone-stub site-stub $gateway >/dev/null 2>&1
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
# Another minute for each run: two visits at the same time and place would be one alert.
night=$(($(TZ=$zone_time date -d 'today 00:25' +%s) + now / 60 % 60 * 60))
[ "$night" -lt $((now - 200)) ] || night=$((night - 86400))
refused() { inside GET arivien-semantic-validator 9100 /metrics | sed -n 's/^shacl_validations_total{conforms="false"} //p'; }

# ---- pictures: a pretend Frigate and a pretend model ----
docker compose --profile dev up -d --wait --no-deps site-stub >/dev/null 2>&1
FRIGATE_URL=http://site-stub:5000 VISION_URL=http://site-stub:8080 $core up -d --wait --no-deps arivien-redactor >/dev/null 2>&1
for _ in $(seq 1 15); do case $(inside GET arivien-redactor 8080 /health) in *'"frigate":true'*) break ;; esac; sleep 1; done

# ---- rules and shapes ----
before=$(refused)
spy=$(mktemp)
$dev mosquitto-sub -t frigate/events -C 1 -W 8 > "$spy" 2>/dev/null &
echo "$run-gate person after_hours 9 $((now - 90)) 0.9 gate" | $dev mock-camera past 2>/dev/null
wait_for "an event at another camera is stored" "SELECT decision FROM decisions WHERE event_id='$run-gate'" pass
$dev mock-camera past 2>/dev/null <<END
$run-dog dog after_hours 7 $((now - 60))
$run-weak person after_hours 9 $((now - 60)) 0.3
$run-night person loading_dock 130 $night
$run-person person stock_room 9 $((now - 60))
END
wait_for "a dog is suppressed, and the decision is stored" "SELECT decision FROM decisions WHERE event_id='$run-dog'" suppress
wait_for "a weak score is suppressed" "SELECT decision FROM decisions WHERE event_id='$run-weak'" suppress
has "the shapes refuse it too, and name the reason" "$(sql "SELECT conforms || report FROM shacl_reports WHERE report_id='$run-weak:unauthorized_presence:event'")" "score of 0.5 or more"
[ "$(refused)" -gt "${before:-0}" ] || { echo "FAIL  the refusal is not counted"; exit 1; }
echo "PASS  the refusal is counted"
wait_for "the agent wants a plain message, is refused, and asks for a person" \
  "SELECT group_concat(tool || ' ' || outcome, ', ') FROM (SELECT * FROM tool_calls WHERE event_key='$run-person:unauthorized_presence' ORDER BY step) WHERE tool IN ('send_notification','request_human_review')" \
  "send_notification rejected, request_human_review ran"
wait_for "the alert names its report" "SELECT json_extract(payload,'\$.shacl_report_id') FROM alerts WHERE event_id='$run-person'" "$run-person:unauthorized_presence:event"
trace=$($core exec -T arivien-console /usr/local/bin/arivien-console --trace "$run-person")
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
wait_for "the agent looks at the blurred picture, and the alert says what a model saw" \
  "SELECT json_extract(payload,'\$.picture'), json_extract(payload,'\$.caption') FROM alerts WHERE event_id='$run-person'" "$run-person|One person carries a large box, plate KA##."
$core exec -T arivien-redactor sh -c "head -c 3 /pictures/$run-person.jpg | od -An -tx1" | grep -q 'ff d8 ff' && echo "PASS  the blurred picture is kept"
clear=$(wc -c < tests/pictures/person.jpg) blurred=$($core exec -T arivien-redactor sh -c "wc -c < /pictures/$run-person.jpg")
[ "$blurred" -ne "$clear" ] || { echo "FAIL  the clear picture was kept"; exit 1; }
wait_for "the event at another camera is found" \
  "SELECT COUNT(*) FROM alerts, json_each(payload,'\$.citations') WHERE event_id='$run-person' AND json_extract(value,'\$.ref_id')='$run-gate:unauthorized_presence'" 1
has "OPA answers questions" "$(inside POST opa 8181 /v1/data/arivien/tools/verdict '{"input":{"tool":"unlock_door"}}')" '"deny"'
has "nobody can change a rule in OPA" "$(inside PUT opa 8181 /v1/policies/x 'package x')" "401"

metric() { inside GET "$1" 9100 /metrics | sed -n "s/^$2 //p" | tr -d '\r'; }
has "OPA knows the versions these rules were written for" "$(inside POST opa 8181 /v1/data/arivien/semantics/fits "{\"input\":{\"semantics_version\":\"$(sql "SELECT json_extract(payload,'\$.semantics_version') FROM decisions WHERE event_id='$run-person'")\"}}")" '"result":true'

# ---- what is broken, short or repeated ----
$dev mock-camera broken "$run" 2>/dev/null
$dev mock-camera past 2>/dev/null <<END
$run-short person after_hours 3 $((now - 60))
$run-twice person stock_room 9 $((now - 45))
END
wait_for "too short to judge: abstain" "SELECT decision FROM decisions WHERE event_id='$run-short'" abstain
wait_for "a second alert at the same place within 30 s is one alert" "SELECT decision || ' ' || json_extract(payload,'\$.reason') FROM decisions WHERE event_id='$run-twice'" "suppress cooldown"
has "a message nobody can read is kept with its reason" "$($core exec -T arivien-normalizer /usr/local/bin/arivien-normalizer --quarantine)" "broken $run"
[ "$(metric arivien-normalizer events_quarantined_total)" -gt 0 ] && echo "PASS  and counted"
for m in "arivien-normalizer events_received_total" "arivien-guardrails guardrail_abstain_total" "arivien-harness agent_invocations_total" \
  'arivien-harness tool_invocations_total{risk_level="READ"}' "arivien-redactor vlm_latency_ms_count" "arivien-console human_approval_pending" \
  'arivien-guardrails arivien_decisions_total{decision="hold"}' 'arivien-harness agent_failures_total{layer="policy"}'; do
  [ -n "$(metric ${m%% *} "${m#* }")" ] || { echo "FAIL  $m is not measured"; exit 1; }
done
echo "PASS  the measurements of the design are there"

# ---- questions ----
login="admin:$(cat secrets/caddy_admin)"
picture() { curl -sk --max-time 10 "$@" "https://127.0.0.1:8443/camera/blurred/$run-person" | wc -c | tr -d ' '; }
expect "the screen shows the blurred picture" "$(picture -u "$login")" "$blurred"
expect "and not without a login" "$(curl -sk --max-time 10 -o /dev/null -w '%{http_code}' "https://127.0.0.1:8443/camera/blurred/$run-person")" 401
question() { curl -sk --max-time 10 -u "$login" -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "{\"question\":\"$1\"}" https://127.0.0.1:8443/api/ask; }
for _ in $(seq 1 25); do [ "$(inside GET arivien-rag 8080 /health | grep -c '"ok":true')" = 1 ] && case $(question "person in the loading bay after midnight") in *$run-night*) break ;; esac; sleep 1; done
night_answer=$(question "person in the loading bay after midnight")
has "a question is answered with the event as its source" "$night_answer" "$run-night:loitering"
has "and with the way that was used" "$night_answer" '"route":"structured"'
has "a question about the rules is answered from the documents" "$(question "What is the after-hours policy?")" "doc:after-hours-policy#"
has "what the picture showed can be found too" "$(question "who carries a large box")" "clip:$run-person:unauthorized_presence"
has "what is not known is not invented" "$(question "did anyone steal a bike at 3am last Tuesday")" '"abstained":true'
has "and it is counted" "$(inside GET arivien-rag 9100 /metrics)" 'rag_abstain_total{reason="nothing_found"}'
has "another site is refused" "$(question "What happened at site berlin yesterday?")" '"reason":"other_site"'
has "names are refused" "$(question "What is the name of the person in the stock room?")" '"reason":"private"'
rag() { $core exec -T arivien-rag sqlite3 /index/rag.db ".timeout 5000" "$1"; }
expect "no private field is in the index" "$(rag "SELECT COUNT(*) FROM chunks WHERE text || synonyms || ref_id LIKE '%raw_payload%' OR text LIKE '%snapshot%'")" 0
expect "a suppressed event is not in the index" "$(rag "SELECT COUNT(*) FROM chunks WHERE ref_id LIKE '$run-dog%' OR ref_id LIKE '$run-weak%'")" 0
[ "$(rag "SELECT COUNT(*) FROM questions WHERE abstained=0 AND citations LIKE '%$run-night%'")" -gt 0 ] && echo "PASS  the sources of each answer are stored"

# ---- something is down ----
$core stop -t 2 arivien-guardrails arivien-semantic-validator >/dev/null 2>&1
echo "$run-down person after_hours 6 $((now - 30)) 0.9 gate" | $dev mock-camera past 2>/dev/null
wait_for "guardrails down: the event is stored" "SELECT status FROM events WHERE event_id='$run-down'" emitted
sleep 2
wait_for "guardrails down: no decision and no alert" "SELECT (SELECT COUNT(*) FROM decisions WHERE event_id='$run-down') + (SELECT COUNT(*) FROM alerts WHERE event_id='$run-down')" 0
docker start "$($core ps -aq arivien-guardrails)" >/dev/null
wait_for "rule check down: the event is held" "SELECT decision, json_extract(payload,'\$.reason') FROM decisions WHERE event_id='$run-down'" "hold|semantic_shapes"
$core stop -t 2 opa >/dev/null 2>&1
$core start arivien-semantic-validator >/dev/null 2>&1
until [ "$(docker inspect -f '{{.State.Health.Status}}' "$($core ps -q arivien-semantic-validator)")" = healthy ]; do sleep 1; done
echo "$run-noopa truck loading_dock 40 $((now - 60))" | $dev mock-camera past 2>/dev/null
wait_for "OPA down: no tool runs, and a person decides about a harmless event" \
  "SELECT topic, (SELECT COUNT(*) FROM tool_calls WHERE event_key=a.event_key AND outcome='ran') FROM alerts a WHERE event_id='$run-noopa'" "arivien/alerts/pending|0"
has "OPA down: a question is refused" "$(question "trucks today")" '"reason":"scope_unavailable"'
$core start opa >/dev/null 2>&1
until [ "$(docker inspect -f '{{.State.Health.Status}}' "$($core ps -q opa)")" = healthy ]; do sleep 1; done

HARNESS_MAX_STEPS=1 $core up -d --no-deps arivien-harness >/dev/null 2>&1
echo "$run-truck truck loading_dock 31 $((now - 25))" | $dev mock-camera past 2>/dev/null
wait_for "a budget of one step escalates a harmless event" \
  "SELECT topic, json_extract(payload,'\$.budget_exhausted'), json_extract(payload,'\$.steps_used') FROM alerts WHERE event_id='$run-truck'" "arivien/alerts/pending|1|1"
$core up -d --no-deps arivien-harness >/dev/null 2>&1
wait_for "the alert says which layer failed" "SELECT json_extract(payload,'\$.failures[0].layer') FROM alerts WHERE event_id='$run-truck'" budget

wait_for "one trace id leads from event to decision to alert" \
  "SELECT COUNT(DISTINCT t) FROM (SELECT json_extract(payload,'\$.trace_id') t FROM events WHERE event_id='$run-person' UNION ALL SELECT json_extract(payload,'\$.trace_id') FROM decisions WHERE event_id='$run-person' UNION ALL SELECT json_extract(payload,'\$.trace_id') FROM alerts WHERE event_id='$run-person')" 1
wait_for "no raw camera message in the shared store" "SELECT COUNT(*) FROM events WHERE payload LIKE '%raw_payload%'" 0

# ---- phone and approval screen ----
docker compose --profile dev up -d --no-deps phone-stub >/dev/null 2>&1
phone() { docker compose --profile dev logs --no-log-prefix phone-stub 2>/dev/null | grep -F "$1" || true; }
echo '{"ntfy": {"server": "http://phone-stub:8080", "topic": "test-topic", "token": null}}' > secrets/phone.json
REMIND_AFTER_S=3 $core up -d --no-deps arivien-console >/dev/null 2>&1
echo "$run-phone person stock_room 6 $((now - 20))" | $dev mock-camera past 2>/dev/null
for _ in $(seq 1 25); do [ -n "$(phone 'Still waiting')" ] && [ -n "$(phone '"title":"Person in a closed area"')" ] && break; sleep 1; done
[ -n "$(phone '"title":"Person in a closed area"')" ] || { echo "FAIL  no phone message"; exit 1; }
echo "PASS  the phone gets the alert"
[ -n "$(phone 'Still waiting')" ] || { echo "FAIL  no reminder"; exit 1; }
echo "PASS  the phone gets a reminder when nobody answers"
[ -z "$(phone 'stock')" ] || { echo "FAIL  the zone name left the site"; exit 1; }
echo "PASS  the phone message holds no place names"

id="$run-phone:unauthorized_presence" body="{\"alert_id\":\"$run-phone:unauthorized_presence\",\"verdict\":\"approved\",\"note\":\"test\"}"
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

# ---- an approved action ----
for n in 1 2 3 4; do echo "$run-again$n person high_value_aisle 50 $((now - 400 + n * 60))"; done | $dev mock-camera past 2>/dev/null
wait_for "an event that comes back proposes a ticket, and nothing runs yet" \
  "SELECT json_extract(payload,'\$.actions_awaiting_approval'), (SELECT COUNT(*) FROM tickets) FROM alerts WHERE event_id='$run-again4'" '["create_ticket"]|'"$(sql 'SELECT COUNT(*) FROM tickets')"
body="{\"alert_id\":\"$run-again4:potential_concealment\",\"verdict\":\"approved\",\"note\":\"test\"}"
has "the approval opens the ticket" "$(curl -sk --max-time 10 -u "$login" -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "$body" $url)" '"ticket":'
wait_for "the ticket names the person who approved it" "SELECT opened_by, title FROM tickets WHERE event_key='$run-again4:potential_concealment'" "admin|Long stay at valuable goods: high value aisle"
sql "DELETE FROM tickets WHERE event_key LIKE '$run%'; DELETE FROM approvals WHERE event_key LIKE '$run%'"

# ---- cloud ----
if [ -n "$gateway" ]; then
  CLOUD_DIR=./certs/cloud-test CLOUD_URL=https://site-stub:8443/alerts docker compose --profile core --profile cloud-gateway up -d --wait --no-deps arivien-gateway >/dev/null 2>&1
  # Not within 30 s of another alert at this place, such as the one of a smoke test just before.
  free=$(($(sql "SELECT CAST(COALESCE(MAX(started_at),0) AS INT) FROM events JOIN decisions USING(event_key) WHERE decision='pass' AND zone='after_hours' AND camera='dock'") + 31))
  [ "$free" -gt "$now" ] || free=$now
  echo "$run-cloud person after_hours 6 $free" | $dev mock-camera past 2>/dev/null
  for _ in $(seq 1 25); do case $(stub) in *"$run-cloud"*) break ;; esac; sleep 1; done
  sent=$(stub | grep "$run-cloud" | head -1)
  has "the cloud gets the alert over mTLS" "$sent" 'unauthorized_presence'
  # With the profile core, because the gateway depends on the broker.
  for _ in $(seq 1 10); do
    all=$($core --profile cloud-gateway logs --no-log-prefix arivien-gateway 2>&1 || true)
    log=$(printf '%s\n' "$all" | grep "$run-cloud" | grep '"sha256":"' || true)
    [ -n "$log" ] && break
    sleep 1
  done
  [ -n "$log" ] || { echo "FAIL  the gateway did not log what it sent. Its log:"; printf '%s\n' "$all" | tail -5; exit 1; }
  hash=$(printf '%s' "$log" | sed -n 's/.*"sha256":"\([0-9a-f]*\)".*/\1/p' | head -1)
  body=$(printf '%s\n' "$sent" | sed -n 's/.*"body":"\(.*}\)".*/\1/p' | sed 's/\\"/"/g')
  expect "the log holds the fingerprint of exactly what left" "$hash" "$(printf '%s' "$body" | sha256sum | cut -d' ' -f1)"
  case $sent in *after_hours*|*dock*|*carries*) echo "FAIL  a place or a picture text left the site"; exit 1 ;; esac
  echo "PASS  without place, camera and picture text"
fi
echo "ACCEPTANCE TEST PASSED"
