#!/bin/sh
exec mosquitto_sub -h mosquitto -u operator -P "$(cat /run/secrets/mqtt_operator)" -q 1 "$@"
