#!/bin/sh
# Builds the index for questions anew, while the services keep running.
set -eu
cd "$(dirname "$0")/.."
docker compose --profile core exec -T arivien-rag-indexer /usr/local/bin/arivien-rag-indexer --once
