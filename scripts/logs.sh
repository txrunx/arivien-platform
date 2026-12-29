#!/bin/sh
# Logs of all services, or of one by its short name: sh scripts/logs.sh notifier
# Our own services are called arivien-..., the others mosquitto, opa, caddy, frigate.
cd "$(dirname "$0")/.."
all=$(docker compose --profile '*' config --services | sort)
[ $# -gt 0 ] || exec docker compose --profile '*' logs -f --tail 100
name=$1 && shift
for s in "$name" "arivien-$name"; do
  echo "$all" | grep -qx -- "$s" && exec docker compose --profile '*' logs --tail 100 "$@" "$s"
done
echo "There is no service \"$name\". These are there:"
echo "$all" | sed 's/^/  /'
exit 1
