#!/usr/bin/env bash
set -u
cd "$(dirname "$0")/../../../.."
overall=0
for g in \
  gate-01-build.sh \
  gate-02-static-no-parity.sh \
  gate-03-live-datalab.sh \
  gate-04-live-stations.sh \
  gate-05-cold-reader.sh \
  gate-06-anti-cheat.sh \
  gate-07-rust-coverage.sh; do
  echo
  echo "##### $g #####"
  if bash "design/16-uat-redesign/1214/gates/$g"; then
    echo "RESULT $g PASS"
  else
    echo "RESULT $g FAIL"
    overall=1
  fi
done
exit "$overall"
