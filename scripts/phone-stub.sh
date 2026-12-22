#!/bin/sh
# One request after the other: print it, answer 200.
while :; do
  printf 'HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n' | nc -l -p 8080
  echo
done
