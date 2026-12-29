#!/bin/sh
# Installs Arivien on this computer and says where to go on. Safe to run again.
#   sh scripts/install.sh             the screen opens on this computer only
#   sh scripts/install.sh --network   phones and other computers in the network can open it too
#   sh scripts/install.sh --dashboards   also Prometheus and Grafana, for technicians (about 1 GB more)
set -eu
cd "$(dirname "$0")/.."
for tool in docker openssl; do command -v $tool >/dev/null || { echo "Missing: $tool. See docs/04-local-setup.md, 4.2."; exit 1; }; done
docker compose version >/dev/null 2>&1 || { echo "Missing: Docker Compose. See docs/04-local-setup.md, 4.2."; exit 1; }
docker info >/dev/null 2>&1 || { echo "Docker does not answer. Is it running, and may you use it (sudo)?"; exit 1; }
host=$(sh scripts/address.sh) network=no profiles="--profile core --profile frigate"
for option in "$@"; do
  case $option in
    --network) network=yes ;;
    --dashboards) profiles="$profiles --profile obs" ;;
    *) echo "Not known: $option"; exit 1 ;;
  esac
done
# Phones could come in before: they still can.
grep -qs '^EDGE_BIND=0.0.0.0' .env && network=yes
if [ $network = yes ]; then
  # The address that this computer has in the network of the site
  host=${SITE_ADDRESS:-$(ip -4 route get 192.0.2.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')}
  [ -n "$host" ] || { echo "No network found. Give the address: SITE_ADDRESS=192.168.1.5 sh scripts/install.sh --network"; exit 1; }
fi
SITE_ADDRESS=$host sh scripts/init-secrets.sh >/dev/null
# After an update the images get the number of the new version.
version=$(sed -n 's/^ARIVIEN_VERSION=//p' .env.example)
sed "s/^ARIVIEN_VERSION=.*/ARIVIEN_VERSION=$version/" .env > .env.new && cat .env.new > .env && rm .env.new
if [ $network = yes ]; then
  sed '/^EDGE_BIND=/d' .env > .env.new && echo "EDGE_BIND=0.0.0.0" >> .env.new && cat .env.new > .env && rm .env.new
fi
ARIVIEN_COMMIT=$(git rev-parse --short HEAD 2>/dev/null || echo unknown) docker compose $profiles up -d ${INSTALL_FLAGS:---build}
sh scripts/health.sh
echo
echo "Arivien runs. Open  https://$host:8443"
echo "The browser warns once, because the certificate is made on this computer. Go on, or see \"No warning\" on the login page."
if [ "$(docker compose --profile core exec -T arivien-settings /usr/local/bin/arivien-settings --first-password 2>/dev/null)" = yes ]; then
  echo
  echo "  Name:      admin"
  echo "  Password:  $(cat secrets/caddy_admin)     (choose your own after signing in)"
else
  echo "Name: admin   Password: the one you chose. Forgotten? sh scripts/add-user.sh admin admin"
fi
echo
echo "The page Overview leads through the rest: place, camera, areas, phone."
