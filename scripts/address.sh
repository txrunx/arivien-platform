#!/bin/sh
# The address where this installation answers. Two can run on one computer, each with its own EDGE_BIND.
set -eu
cd "$(dirname "$0")/.."
address=${EDGE_BIND:-$(sed -n 's/^EDGE_BIND=\([^ #]*\).*/\1/p' .env 2>/dev/null | tail -1)}
case $address in ''|127.0.0.1|0.0.0.0|::|'[::]') echo localhost ;; *) echo "$address" ;; esac
