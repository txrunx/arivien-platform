#!/bin/sh
# Makes random passwords and a certificate in ./secrets and ./certs. Safe to run
# again: what exists is kept. Needs Docker and openssl.
set -eu
users="arivien-normalizer arivien-guardrails arivien-harness arivien-console arivien-notifier arivien-gateway frigate operator mock-camera"
cd "$(dirname "$0")/.."
mosquitto=$(sed -n 's/^ *image: \(eclipse-mosquitto:.*\)/\1/p' docker-compose.yml | head -1)
caddy=$(sed -n 's/^ *image: \(caddy:.*\)/\1/p' docker-compose.yml | head -1)
mkdir -p secrets certs
chmod 700 secrets certs    # the files must be readable for other users inside the containers

new=0
for user in $users; do
  [ -s "secrets/$user" ] || { openssl rand -hex 24 > "secrets/$user"; new=1; }
done
for name in grafana_admin caddy_admin; do
  [ -s "secrets/$name" ] || openssl rand -hex 12 > "secrets/$name"
done
for name in console_proxy_key approval_key model_key; do
  [ -s "secrets/$name" ] || openssl rand -hex 32 > "secrets/$name"
done
[ -s secrets/phone.json ] || echo "{}" > secrets/phone.json    # no phone yet: make phone
if [ $new = 1 ] || [ ! -s secrets/mosquitto_users ]; then
  for user in $users; do
    echo "$user:$(cat "secrets/$user")"
  done > secrets/mosquitto_users.new
  docker run --rm -i --network none --entrypoint sh "$mosquitto" -c \
    'cat > /tmp/u && mosquitto_passwd -U /tmp/u >&2 && cat /tmp/u' < secrets/mosquitto_users.new > secrets/mosquitto_users
  rm secrets/mosquitto_users.new
fi
if [ ! -s secrets/caddy_users ]; then
  hash=$(docker run --rm -i --network none "$caddy" sh -c 'caddy hash-password --plaintext "$(cat)"' < secrets/caddy_admin)
  echo "admin $hash" > secrets/caddy_users
fi
if [ ! -s certs/server.crt ]; then
  openssl req -x509 -newkey rsa:2048 -nodes -days 825 -subj "/CN=arivien" \
    -addext "subjectAltName=DNS:localhost,DNS:mosquitto,IP:127.0.0.1" -keyout certs/server.key -out certs/server.crt 2>/dev/null
fi
chmod 644 secrets/* certs/*
[ -e .env ] || cp .env.example .env
echo "Secrets are ready. Sign in at https://localhost:8443 as admin with the password in secrets/caddy_admin."
