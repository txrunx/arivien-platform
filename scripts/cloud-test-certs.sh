#!/bin/sh
# Certificates for the pretend cloud of the acceptance test, in ./certs/cloud-test. A real
# cloud gives you ca.crt, and signs the certificate of your site.
set -eu
cd "$(dirname "$0")/.."
mkdir -p certs/cloud-test && cd certs/cloud-test
[ -s site.crt ] && openssl x509 -checkend 86400 -noout -in site.crt >/dev/null && exit 0
new() { name=$1; shift; openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 30 -subj "/CN=$name" -keyout "$name.key" -out "$name.crt" "$@" 2>/dev/null; }
new ca
for name in server site; do
  new "$name" -CA ca.crt -CAkey ca.key -addext "subjectAltName=DNS:site-stub" -addext "basicConstraints=critical,CA:FALSE"
done
chmod 644 ./*
