#!/bin/sh
# The code that an app on a phone would show, for the tests: sh scripts/totp.sh KEY [HALF-MINUTES-FROM-NOW]
# TOTP, RFC 6238: HMAC-SHA1 over the number of the half minute. NOW is another time, for a check.
set -eu
hex=$(printf %s "$1" | base32 -d | od -An -v -tx1 | tr -d ' \n')
step=$((${NOW:-$(date +%s)} / 30 + ${2:-0}))
mac=$(for b in $(printf '%016x' "$step" | sed 's/../& /g'); do printf "\\$(printf %03o "0x$b")"; done | openssl dgst -sha1 -mac HMAC -macopt "hexkey:$hex" | sed 's/.* //')
at=$((0x$(printf %s "$mac" | cut -c40) * 2 + 1))
printf '%06d\n' $(((0x$(printf %s "$mac" | cut -c"$at-$((at + 7))") & 0x7fffffff) % 1000000))
