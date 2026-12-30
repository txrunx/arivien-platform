#!/bin/sh
# The security rubric: ten parts, points for each criterion, checked on the running stack.
# What it means and how to read it: docs/08-security-rubric.md. Takes about a minute and
# changes nothing: the login it makes for itself is gone at the end.
#   ADMIN=name:password make security     when admin has another password than at the start
#   CODE=123456 ADMIN=... make security   when this login has a second factor
#   MIN=75 make security                  fails below this many points of 100
# A "must" that fails is a hole: then the result is NOT SAFE, whatever the points say.
set -u
cd "$(dirname "$0")/.."
# Everything that a customer runs. The pretend cameras and phones for tests are not part of it.
core="docker compose --profile core --profile frigate --profile obs --profile agent --profile cloud-gateway"
host=$(sh scripts/address.sh)
base=https://$host:8443
login=${ADMIN:-admin:$(cat secrets/caddy_admin 2>/dev/null)}
looker=rubric-$$ word=rubric-password-$$
points=0 most=0 part_points=0 part_most=0 part='' holes='' gaps='' parts=''

begin() { finish; part=$1 part_points=0 part_most=0; echo; echo "== $1"; }
finish() {
  [ -n "$part" ] || return 0
  level=$((part_points * 4 / part_most))
  parts="$parts$(printf '%-34s %3s of %-3s level %s' "$part" "$part_points" "$part_most" "$level")
"
  points=$((points + part_points)) most=$((most + part_most))
}
# POINTS must|- "criterion" what-came what-is-right
want() {
  part_most=$((part_most + $1))
  if [ "$4" = "$5" ]; then part_points=$((part_points + $1)); echo "MET      $1  $3"; return; fi
  echo "NOT MET  $1  $3: '$(printf %s "$4" | tr '\n' ' ' | head -c 160)'"
  if [ "$2" = must ]; then holes="$holes  $3
"; else gaps="$gaps  $3
"; fi
}
# A known gap. It costs its points until somebody closes it.
open() { part_most=$((part_most + $1)); echo "OPEN     $1  $2"; gaps="$gaps  $2
"; }
says() { case $1 in *"$2"*) echo yes ;; *) echo "$1" ;; esac; }
get() { curl -sk --max-time 15 "$@"; }
code() { get -o /dev/null -w '%{http_code}' "$@"; }
post() { path=$1 body=$2; shift 2; get "$@" -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "$body" "$base$path"; }
inside() { # METHOD host port path body
  # The line stays open for a second: OPA stops working on a question when the other side hangs up.
  { printf '%s %s HTTP/1.0\r\nContent-Length: %s\r\n\r\n%s' "$1" "$4" "$(printf %s "$5" | wc -c)" "$5"; sleep 1; } | $core exec -T mosquitto nc -w 5 "$2" "$3" 2>/dev/null
}
box() { docker inspect -f "$1" $ids 2>/dev/null; }

ids=$($core ps -q $($core config --services))
[ -n "$ids" ] || { echo "Nothing is running. Start with: make up-core"; exit 1; }
# The way of a browser: a login with a second factor has no other one.
quoted() { printf %s "$1" | sed 's/[\\"]/\\&/g'; }
sign_in() { get -D - -o /dev/null -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "{\"name\":\"$1\",\"password\":\"$(quoted "$2")\",\"code\":\"${3:-}\"}" "$base/login/in" | tr -d '\r' | sed -n 's/^set-cookie: \([^;]*\).*/\1/Ip'; }
admin=$(sign_in "${login%%:*}" "${login#*:}" "${CODE:-}")
case $(get -b "$admin" "$base/settings/api/public") in
  *'"role":"admin"'*) ;;
  *) echo "Not signed in. Is it another password, or does it need a code? Say it: ADMIN=name:password CODE=123456 make security"; exit 1 ;;
esac
done_with_it() { post /settings/api/users "{\"do\":\"remove\",\"name\":\"$looker\"}" -b "$admin" >/dev/null 2>&1; }
trap done_with_it EXIT
post /settings/api/users "{\"name\":\"$looker\",\"password\":\"$word\",\"role\":\"viewer\"}" -b "$admin" >/dev/null

begin "1 Door and login"
wrong=''
for p in /api/waiting /api/report /settings/api/state /settings/api/app /camera/stream/x /camera/live/x /camera/blurred/x /sw.js; do
  c=$(code "$base$p"); [ "$c" = 401 ] || wrong="$wrong $p=$c"
done
want 3 must "Without a login there is nothing: data, video, pictures, settings" "$wrong" ""
for i in 1 2 3 4 5; do code -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "{\"name\":\"$looker-x\",\"password\":\"guess-$i\"}" "$base/login/in" >/dev/null; done
want 3 must "After five wrong passwords the door stays closed for a while" "$(code -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "{\"name\":\"$looker-x\",\"password\":\"guess-6\"}" "$base/login/in")" 429
cookie=$(get -D - -o /dev/null -H 'Content-Type: application/json' -H 'X-Arivien-Action: 1' -d "{\"name\":\"$looker\",\"password\":\"$word\"}" "$base/login/in" | tr -d '\r' | sed -n 's/^set-cookie: //Ip')
want 2 must "The cookie cannot be read by scripts, goes over TLS only and not to other sites" "$(says "$cookie" 'HttpOnly; Secure; SameSite=Lax')" yes
get --tls-max 1.1 -o /dev/null "$base/login"; old=$?
want 1 must "Old TLS (1.1 and before) is refused" "$([ $old -ne 0 ] && echo refused || echo accepted)" refused
want 1 - "http:// leads to https://" "$(curl -s --max-time 10 -o /dev/null -w '%{http_code}' "http://$host:8443/")" 308
word32=$(post /settings/api/factor "{\"do\":\"new\",\"password\":\"$word\"}" -b "$(sign_in "$looker" "$word")" | sed -n 's/.*"secret":"\([A-Z2-7]*\)".*/\1/p')
totp() { sh scripts/totp.sh "$word32" "$1"; }
on=$(post /settings/api/factor "{\"do\":\"on\",\"code\":\"$(totp 0)\"}" -b "$(sign_in "$looker" "$word")")
want 1 must "With a second factor the password alone opens nothing, the code does" "$(says "$on" '"spare"') $([ -z "$(sign_in "$looker" "$word")" ] && echo closed) $(code -u "$looker:$word" "$base/api/waiting") $([ -n "$(sign_in "$looker" "$word" "$(totp 1)")" ] && echo open)" "yes closed 401 open"
post /settings/api/users "{\"do\":\"factor_off\",\"name\":\"$looker\"}" -b "$admin" >/dev/null
want 1 - "Every administrator uses it (page Your account)" "$(get -b "$admin" "$base/settings/api/state" | grep -o '{"factor":[^}]*}' | grep '"role":"admin"' | grep -c '"factor":false' || true) without" "0 without"

begin "2 The page in the browser"
headers=$(get -u "$looker:$word" -D - -o /dev/null "$base/" | tr -d '\r')
csp=$(printf '%s\n' "$headers" | sed -n 's/^content-security-policy: //Ip')
want 2 must "Nothing is allowed that is not listed" "$(says "$csp" "default-src 'none'")" yes
want 3 must "No script inside the page, none from elsewhere" "$(case $csp in *unsafe-inline*\;*script* | *"script-src 'self';"*) case $(printf %s "$csp" | grep -o "script-src[^;]*") in "script-src 'self'") echo yes ;; *) echo "$csp" ;; esac ;; *) echo "$csp" ;; esac)" yes
want 1 - "No other site can show it in a frame" "$(says "$csp" "frame-ancestors")" yes
want 1 - "The browser does not guess file types" "$(says "$headers" nosniff)" yes
want 1 - "Answers with data are not kept by the browser" "$(says "$(get -u "$looker:$word" -D - -o /dev/null "$base/api/waiting")" no-store)" yes

begin "3 Who may do what"
want 3 must "Somebody who only looks sees no settings" "$(code -u "$looker:$word" "$base/settings/api/state")" 403
want 2 must "and cannot answer an alert" "$(says "$(post /api/decide '{"alert_id":"x","verdict":"approved"}' -u "$looker:$word")" 'not answer')" yes
want 3 must "A forged role or name in the request changes nothing" "$(code -u "$looker:$word" -H 'X-Arivien-Role: admin' -H 'X-Arivien-User: admin' "$base/settings/api/state")" 403
want 2 must "Another website cannot use your login" "$(code -b "$admin" -H 'Content-Type: application/json' -d '{}' "$base/settings/api/save")" 403
want 1 must "Nobody sees the passwords of cameras, not even an administrator" "$(get -b "$admin" "$base/settings/api/state" | grep -cE '"(password|token)":"[^"]' || true)" 0
open 1 "Limits for each person: which cameras somebody may see"

begin "4 Messages on phones"
phone() { printf '{"endpoint":"%s","keys":{"p256dh":"BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4","auth":"BTBZMqHH6r4Tts7J_aSIgg"}}' "$1"; }
taken=''
for e in https://opa:8181/ http://fcm.googleapis.com/x https://169.254.169.254/x https://fcm.googleapis.com.evil.example/x https://fcm.googleapis.com@opa/x; do
  case $(post /settings/api/app/on "$(phone $e)" -u "$looker:$word") in *'does not know'*) ;; *) taken="$taken $e" ;; esac
done
want 3 must "Only the push services of browsers can be an address" "$taken" ""
want 2 must "The key of the site is not shown" "$(get -u "$looker:$word" "$base/settings/api/app" | grep -cE '"(auth|p256dh|endpoint|private)"' || true)" 0
want 2 - "Only the settings and the notifier have the list of phones" "$(box '{{index .Config.Labels "com.docker.compose.service"}} {{range .Mounts}}{{.Destination}} {{end}}' | sed -n 's|^\([^ ]*\) .*/phone .*|\1|p' | sort | tr '\n' ' ')" "arivien-notifier arivien-settings "
want 1 - "Names of places leave the building only when an administrator wants it" "$(get -b "$admin" "$base/settings/api/state" | grep -c '"phone":{[^}]*"details":false' || true)" 1

begin "5 Meaning, rules and answers"
event() { printf '{"@id":"https://arivien.local/id/event/%s","@type":"%s","startTime":1,"endTime":20,"durationSeconds":19,"score":0.9,"occurredIn":{"@id":"https://arivien.local/id/zone/%s"}}' "$1" "$2" "$3"; }
rule() { inside POST arivien-semantic-validator 8080 /validate "$1"; }
context='"@context":{"@vocab":"https://arivien.local/ns#"}'
want 3 must "A message cannot change the ontology" "$(says "$(rule '{"@id":"https://arivien.local/ns#New","http://www.w3.org/2000/01/rdf-schema#subClassOf":{"@id":"https://arivien.local/ns#Event"}}')" 'may not change')" yes
want 2 must "A serious alert must wait for a person" "$(says "$(rule "{$context,\"@id\":\"urn:x:1\",\"@type\":\"Alert\",\"requiresHumanApproval\":false,\"about\":$(event a UnauthorizedPresence x)}")" 'must wait for a person')" yes
want 2 must "also when a harmless event stands next to it" "$(says "$(rule "{$context,\"@id\":\"urn:x:1\",\"@type\":\"Alert\",\"requiresHumanApproval\":false,\"about\":[$(event b PersonEntered x),$(event a UnauthorizedPresence x)]}")" 'must wait for a person')" yes
want 2 must "Nobody can change a rule in OPA" "$(says "$(inside PUT opa 8181 /v1/policies/x 'package x')" ' 401 ')" yes
want 1 must "A dangerous tool is denied" "$(says "$(inside POST opa 8181 /v1/data/arivien/tools/verdict '{"input":{"tool":"unlock_door"}}')" '"deny"')" yes
want 2 must "The signature of every answer is right" "$(says "$($core exec -T arivien-console /usr/local/bin/arivien-console --audit 2>&1)" ' 0 changed')" yes

begin "6 Containers"
each() { box "{{index .Config.Labels \"com.docker.compose.service\"}} $1" | grep -vE "$2" | cut -d' ' -f1 | sort | tr '\n' ' '; }
want 2 must "None may do everything (privileged) or has the socket of Docker" "$(each '{{.HostConfig.Privileged}} {{range .Mounts}}{{.Source}} {{end}}' '^[^ ]* false ([^ ]* )*$')$(box '{{range .Mounts}}{{.Source}} {{end}}' | grep -o 'docker\.sock')" ""
want 2 - "Programs cannot change their own files" "$(each '{{.HostConfig.ReadonlyRootfs}}' ' true$')" ""
want 2 - "All special rights are taken away" "$(each '{{.HostConfig.CapDrop}}' 'ALL')" ""
want 2 - "and cannot come back" "$(each '{{.HostConfig.SecurityOpt}}' 'no-new-privileges')" ""
want 1 - "Memory and number of processes have a limit" "$(each '{{.HostConfig.Memory}} {{.HostConfig.PidsLimit}}' ' [1-9][0-9]* [1-9][0-9]*$')" ""
want 1 - "None works as root" "$(each 'user={{.Config.User}}.' 'user=[^.0:]|user=[1-9]')" ""

begin "7 Networks"
project=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project"}}' $(echo $ids | cut -d' ' -f1))
wrong=''
for n in core front obs pictures find; do [ "$(docker network inspect -f '{{.Internal}}' "${project}_arivien-$n" 2>/dev/null)" = true ] || wrong="$wrong $n"; done
want 3 must "The inner networks have no way out" "$wrong" ""
want 2 must "Only the door, the recorder and the broker of the cameras can be reached" "$(box '{{index .Config.Labels "com.docker.compose.service"}} {{range $p, $b := .HostConfig.PortBindings}}{{range $b}}{{.HostPort}} {{end}}{{end}}' | grep ' [0-9]' | cut -d' ' -f1 | grep -vE '^(caddy|frigate|mosquitto)$' | tr '\n' ' ')" ""
allowed='arivien-finder|arivien-home|arivien-notifier|arivien-gateway|arivien-model|caddy|frigate|mosquitto'
want 2 - "Only services that need it have a way out" "$(box '{{index .Config.Labels "com.docker.compose.service"}} {{range $n, $x := .NetworkSettings.Networks}}{{$n}} {{end}}' | grep -E 'cloud-egress|arivien-edge|arivien-lan' | cut -d' ' -f1 | grep -vE "^($allowed)$" | tr '\n' ' ')" ""
want 1 - "None of them has the database" "$(box '{{range .Mounts}}{{.Name}} {{end}}| {{range $n, $x := .NetworkSettings.Networks}}{{$n}} {{end}}' | grep 'arivien-store .*|' | grep -cE 'cloud-egress|arivien-lan' || true)" 0
open 2 "Services inside talk with TLS and passwords to each other"

begin "8 Secrets"
# Git may refuse the folder, when it belongs to somebody else. An empty list is then no proof.
if [ ! -e .git ]; then seen=''   # a copy without Git
elif list=$(git ls-files 2>&1) && [ -n "$list" ]; then seen=$(echo "$list" | grep -E '^(secrets|certs|backup)/|^\.env$|\.(key|pem)$' | tr '\n' ' ')
else seen="not checked, Git says: ${list:-nothing}"; fi
want 3 must "None is in Git" "$seen" ""
seen=''
for f in secrets/*; do
  v=$(head -c 200 "$f" | head -1); [ ${#v} -ge 12 ] || continue
  box '{{.Config.Env}} {{.Config.Cmd}} {{.Config.Entrypoint}}' | grep -qF -- "$v" && seen="$seen $f"
done
want 3 must "None is in the settings of a container" "$seen" ""
want 1 - "The folder is for its owner only" "$(ls -ld secrets | cut -c5-10)" "------"
want 1 - "The keys are long enough" "$(for k in approval_key console_proxy_key frigate_proxy_key; do [ "$(wc -c < secrets/$k)" -ge 32 ] || echo $k; done)" ""
open 1 "Secrets change by themselves after some time"

begin "9 What it is made of"
want 2 - "Images from others are fixed to one exact version" "$(sed -n 's/^ *image: *//p' docker-compose.yml | grep -v '^arivien/' | grep -v '@sha256:' | tr '\n' ' ')$(grep -h '^FROM' crates/*/Dockerfile | grep -v '@sha256:' | grep -vE '^FROM (scratch|build|[a-z]+$)' | tr '\n' ' ')" ""
want 1 - "Libraries are fixed too" "$(grep -c -- '--locked' crates/console/Dockerfile)$([ -s Cargo.lock ] && echo ' and a list')" "1 and a list"
want 2 - "Known holes in libraries stop a new version" "$(grep -c 'cargo audit' .github/workflows/ci.yml)" 1
want 1 - "The steps on GitHub are fixed to one exact version" "$(grep -h 'uses:' .github/workflows/*.yml | grep -vE '@[0-9a-f]{40}( |$)' | tr '\n' ' ')" ""
open 1 "A signed list of everything inside each image"

begin "10 Privacy, records, proof"
want 2 must "Raw camera messages stay with one service and the backup" "$(box '{{index .Config.Labels "com.docker.compose.service"}} {{range .Mounts}}{{.Name}} {{end}}' | grep arivien-raw | cut -d' ' -f1 | sort | tr '\n' ' ')" "arivien-normalizer arivien-store "
want 1 - "They are deleted after some time" "$(box '{{range .Config.Env}}{{println .}}{{end}}' | sed -n 's/^RAW_RETAIN_DAYS=//p' | grep -c '^[1-9]')" 1
want 1 - "The backups are encrypted" "$($core exec -T arivien-store sh -c 'ls -d /backup/2*/* 2>/dev/null' | grep -v '\.sealed$' | head -5 | tr '\n' ' ')" ""
open 1 "Database and pictures are encrypted on the disk by Arivien (until then: encrypt the disk)"
code -u "$looker:$word" "$base/camera/live/rubric-$$" >/dev/null
want 2 - "Who looked at a clear picture or at the video is recorded" "$(says "$(get -b "$admin" "$base/settings/api/views")" "\"person\":\"$looker\",\"what\":\"live\",\"which\":\"rubric-$$\"")" yes
open 3 "Somebody from outside has tested the security"
finish

total=$((points * 100 / most))
echo; printf %s "$parts"
[ -z "$gaps" ] || { echo; echo "Not reached yet:"; printf %s "$gaps"; }
if [ -n "$holes" ]; then
  echo; echo "HOLES, close them first:"; printf %s "$holes"
  echo "SECURITY: NOT SAFE ($points of $most points)"; exit 1
fi
grade=$([ $total -ge 90 ] && echo strong || { [ $total -ge 75 ] && echo good || { [ $total -ge 50 ] && echo basic || echo weak; }; })
echo; echo "SECURITY: $total of 100, $grade. Every must is met."
[ $total -ge "${MIN:-0}" ] || { echo "Below the wanted $MIN."; exit 1; }
