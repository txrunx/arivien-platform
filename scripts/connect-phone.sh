#!/bin/sh
# Phone alerts through ntfy. Whoever knows the topic can read the messages, so it is
# long and random. NTFY_SERVER=https://ntfy.example.org uses your own server.
set -eu
cd "$(dirname "$0")/.."
server=${NTFY_SERVER:-https://ntfy.sh}
if [ "$(tr -d ' \n' < secrets/phone.json)" != "{}" ]; then
  echo "A phone is connected already (secrets/phone.json). To start again: echo '{}' > secrets/phone.json"
  exit 1
fi
topic="arivien-$(openssl rand -hex 12)"
printf '{"ntfy": {"server": "%s", "topic": "%s", "token": null}}\n' "$server" "$topic" > secrets/phone.json
echo "1. Install the app 'ntfy' on the phone."
echo "2. In the app: +, topic  $topic   (server $server)"
echo "3. make phone-test"
