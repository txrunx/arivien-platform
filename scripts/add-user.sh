#!/bin/sh
# Adds a login, or gives an existing one a new password.
set -eu
cd "$(dirname "$0")/.."
name=${1:-}
echo "$name" | grep -qE '^[A-Za-z0-9._-]{2,40}$' || { echo "Use: make user LOGIN=name   (letters, digits, . _ -)"; exit 1; }
caddy=$(sed -n 's/^ *image: \(caddy:.*\)/\1/p' docker-compose.yml | head -1)
password=$(openssl rand -hex 8)
hash=$(printf %s "$password" | docker run --rm -i --network none "$caddy" sh -c 'caddy hash-password --plaintext "$(cat)"')
{ awk -v n="$name" '$1 != n' secrets/caddy_users; echo "$name $hash"; } > secrets/caddy_users.new
cat secrets/caddy_users.new > secrets/caddy_users && rm secrets/caddy_users.new    # same file, so Caddy sees it
docker compose --profile core restart caddy
echo "Login $name, password $password   (shown only now)"
