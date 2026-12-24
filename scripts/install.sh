#!/bin/sh
# Installs Arivien on this computer and says where to go on. Safe to run again.
#   sh scripts/install.sh             the screen opens on this computer only
#   sh scripts/install.sh --network   phones and other computers in the network can open it too
set -eu
cd "$(dirname "$0")/.."
for tool in docker openssl; do command -v $tool >/dev/null || { echo "Missing: $tool. See docs/04-local-setup.md, 4.2."; exit 1; }; done
docker compose version >/dev/null 2>&1 || { echo "Missing: Docker Compose. See docs/04-local-setup.md, 4.2."; exit 1; }
docker info >/dev/null 2>&1 || { echo "Docker does not answer. Is it running, and may you use it (sudo)?"; exit 1; }
host=localhost
if [ "${1:-}" = "--network" ]; then
  # The address that this computer has in the network of the site
  host=${SITE_ADDRESS:-$(ip -4 route get 192.0.2.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')}
  [ -n "$host" ] || { echo "No network found. Give the address: SITE_ADDRESS=192.168.1.5 sh scripts/install.sh --network"; exit 1; }
fi
SITE_ADDRESS=$host sh scripts/init-secrets.sh >/dev/null
if [ "${1:-}" = "--network" ]; then
  sed '/^EDGE_BIND=/d' .env > .env.new && echo "EDGE_BIND=0.0.0.0" >> .env.new && cat .env.new > .env && rm .env.new
fi
ARIVIEN_COMMIT=$(git rev-parse --short HEAD 2>/dev/null || echo unknown) docker compose --profile core --profile frigate up -d ${INSTALL_FLAGS:---build}
sh scripts/health.sh
echo
echo "Arivien runs. Open  https://$host:8443  and accept the self-made certificate once."
echo "Name: admin   First password: see secrets/caddy_admin, or the one you chose since"
echo "The page Overview leads through the rest: place, camera, areas, phone."
