#!/bin/sh
# Answers tests/rag-golden/queries.jsonl with the real code, in a container of its own with
# its own small index. The events of the site are not used.   --publish: see Makefile
set -eu
cd "$(dirname "$0")/.."
docker compose --profile core run --rm -T --no-deps -e SITE_ROOT=/site \
  -v "$PWD/semantics":/site/semantics:ro -v "$PWD/policies":/site/policies:ro -v "$PWD/site-docs":/site/site-docs:ro -v "$PWD/tests":/site/tests:ro \
  arivien-rag /usr/local/bin/arivien-rag-eval "$@"
