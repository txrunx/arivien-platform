#!/bin/sh
# Makes random passwords and a certificate in ./secrets and ./certs. Safe to run
# again: what exists is kept. Needs Docker and openssl.
set -eu
users="arivien-normalizer arivien-guardrails arivien-harness arivien-console arivien-notifier arivien-gateway arivien-settings arivien-home frigate operator mock-camera"
cd "$(dirname "$0")/.."
mosquitto=$(sed -n 's/^ *image: \(eclipse-mosquitto:.*\)/\1/p' docker-compose.yml | head -1)
mkdir -p secrets certs/cloud-test    # Docker would make a missing folder, and then it belongs to root
chmod 700 secrets certs    # the files must be readable for other users inside the containers

new=0
for user in $users; do
  [ -s "secrets/$user" ] || { openssl rand -hex 24 > "secrets/$user"; new=1; }
done
for name in grafana_admin caddy_admin; do
  [ -s "secrets/$name" ] || openssl rand -hex 12 > "secrets/$name"
done
for name in console_proxy_key frigate_proxy_key approval_key model_key backup_key; do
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
# The certificate names every address of this computer. One that Arivien made is made again when
# an address is missing; one that you put here yourself is never touched.
address=${SITE_ADDRESS:-$(sh scripts/address.sh)} renewed=0
case $address in *[!0-9.]*) names="DNS:$address" ;; *) names="IP:$address" ;; esac
[ "$address" = localhost ] && names="DNS:localhost"
text=$(openssl x509 -in certs/server.crt -noout -text 2>/dev/null || true)
ours=no; case $text in *"Issuer: CN = arivien"*|*"Issuer: CN=arivien"*|*"Issuer: CN = Arivien site"*|*"Issuer: CN=Arivien site"*) ours=yes ;; esac
old=no
if [ $ours = yes ]; then
  openssl x509 -in certs/server.crt -noout -checkend 2592000 >/dev/null || old=yes
  # Until version 0.6 it had signed itself. No browser can be told to trust such a one.
  case $text in *"Arivien site"*) ;; *) old=yes ;; esac
  case $address in
    localhost) ;;
    *[!0-9.]*) case "$text" in *"DNS:$address"*) ;; *) old=yes ;; esac ;;
    *) case "$(echo "$text" | tr ',' '\n' | sed 's/^ *//;s/ *$//')" in *"IP Address:$address"*) ;; *) old=yes ;; esac ;;
  esac
fi
if [ ! -s certs/server.crt ] || [ $old = yes ]; then
  [ ! -s certs/server.crt ] || renewed=1
  work=$(mktemp -d)
  # Browsers and phones can be told to trust this site. Its key is thrown away at once, so
  # that nobody can ever make a certificate for another site with it.
  openssl req -x509 -newkey rsa:2048 -nodes -days 825 -subj "/CN=Arivien site" -addext "basicConstraints=critical,CA:TRUE,pathlen:0" \
    -addext "keyUsage=critical,keyCertSign" -keyout "$work/ca.key" -out "$work/ca.crt" 2>/dev/null
  openssl req -newkey rsa:2048 -nodes -subj "/CN=arivien" -keyout "$work/server.key" -out "$work/server.csr" 2>/dev/null
  printf 'subjectAltName=DNS:localhost,DNS:mosquitto,IP:127.0.0.1,%s\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' "$names" > "$work/ext"
  openssl x509 -req -in "$work/server.csr" -CA "$work/ca.crt" -CAkey "$work/ca.key" -set_serial "0x$(openssl rand -hex 16)" -days 825 -extfile "$work/ext" -out "$work/server.crt" 2>/dev/null
  # Written into the old files: a running container sees only those.
  cat "$work/server.crt" "$work/ca.crt" > certs/server.crt; cat "$work/server.key" > certs/server.key; cat "$work/ca.crt" > certs/ca.crt
  rm -rf "$work"
fi
[ -s certs/ca.crt ] || cat certs/server.crt > certs/ca.crt
chmod -R u=rwX,go=rX secrets/* certs/*
# A broker that runs already must read the new users.
if [ $new = 1 ] && [ -n "$(docker compose --profile core ps -q mosquitto 2>/dev/null)" ]; then docker compose --profile core restart mosquitto; fi
if [ $renewed = 1 ] && [ -n "$(docker compose --profile core ps -q caddy 2>/dev/null)" ]; then docker compose --profile core restart caddy mosquitto; fi
[ -e .env ] || cp .env.example .env
echo "Secrets are ready. Sign in at https://$address:8443 as admin. The first password is in secrets/caddy_admin."
echo "It counts until admin chooses another one. Forgotten? sh scripts/add-user.sh admin admin"
