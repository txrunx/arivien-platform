#!/bin/sh
# Waits up to 90 seconds until every started service is healthy.
cd "$(dirname "$0")/.."
for _ in $(seq 1 45); do
  state=$(docker compose --profile '*' ps -a --format '{{.Service}} {{.State}} {{.Health}}')
  [ -n "$state" ] && ! echo "$state" | grep -qv ' running healthy$' && break
  sleep 2
done
echo "$state"
[ -n "$state" ] || { echo "Nothing is running. Start with: make up-core"; exit 1; }
! echo "$state" | grep -qv ' running healthy$' && echo "HEALTHY"
