#!/bin/sh
# Adds a login, or gives an existing one a new password. The same is on the page Users; this
# way helps when nobody can sign in any more. It switches the codes from the phone off for this
# login: whoever sits at this computer may do that, nobody else.
set -eu
cd "$(dirname "$0")/.."
name=${1:-}
echo "$name" | grep -qE '^[A-Za-z0-9._-]{2,40}$' || { echo "Use: make user LOGIN=name   (letters, digits, . _ -)"; exit 1; }
docker compose --profile core exec -T arivien-settings /usr/local/bin/arivien-settings --add-user "$name" "${2:-}"
docker compose --profile core restart arivien-settings >/dev/null 2>&1    # it reads the users when it starts
