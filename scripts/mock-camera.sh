#!/bin/sh
# Pretends to be Frigate. Runs inside the mock-camera container.
#   once ID LABEL ZONE SECONDS [SCORE] [CAMERA]     a visit that happens now
#   past                                   visits that are over, one in each line of the
#                                          input: ID LABEL ZONE SECONDS START [SCORE] [CAMERA]
#   broken                                 a message that nobody can read
#   loop
set -eu
say() { # type seconds-since-start
  end=null
  [ "$1" = end ] && end=$((start + $2))
  mosquitto_pub -h mosquitto -u mock-camera -P "$(cat /run/secrets/mqtt_mock_camera)" -q 1 -t frigate/events -m "{\"type\":\"$1\",\"before\":{},\"after\":{\"id\":\"$id\",\"camera\":\"${camera:-dock}\",\"label\":\"$label\",\"sub_label\":null,\"top_score\":$score,\"false_positive\":false,\"start_time\":$start,\"frame_time\":$((start + $2)),\"end_time\":$end,\"current_zones\":[\"$zone\"],\"entered_zones\":[\"$zone\"],\"has_snapshot\":false}}"
}
visit() {
  id=$1 label=$2 zone=$3 seconds=$4 score=${5:-0.91} camera=${6:-dock} start=$(date +%s)
  say new 0
  sleep "$seconds"
  say end "$seconds"
}
case ${1:-loop} in
  once) shift; visit "$@" ;;
  past) while read -r id label zone seconds start score camera; do
      score=${score:-0.91}
      say new 0 </dev/null
      say end "$seconds" </dev/null
    done ;;
  broken) mosquitto_pub -h mosquitto -u mock-camera -P "$(cat /run/secrets/mqtt_mock_camera)" -q 1 -t frigate/events -m "{\"type\": broken $2" ;;
  loop) n=0; while :; do
      n=$((n + 1))
      visit "$(date +%s).$n-person" person after_hours 8
      visit "$(date +%s).$n-dog" dog after_hours 8
      visit "$(date +%s).$n-truck" truck loading_dock 35
      sleep "${MOCK_PAUSE_S:-20}"
    done ;;
esac
