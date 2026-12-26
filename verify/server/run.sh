#!/bin/bash
# run.sh <mem, e.g. 32G> <timeout, e.g. 2h> <command...>
# One job with a hard memory limit and a timeout. All jobs together stay in one slice
# of at most $CORES cores (16) and 48 GB, and at the lowest priority.
set -euo pipefail
. "$(dirname "$(realpath "$0")")/env.sh"
mem=$1 limit=$2; shift 2
free=$(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo)
load=$(awk '{print int($1)}' /proc/loadavg)
if [ "$free" -lt 55 ] || [ "$load" -gt 85 ]; then
  echo "server is busy: ${free} GB free, load ${load}" >&2; exit 75
fi
systemctl --user set-property --runtime verify.slice MemoryMax=48G MemorySwapMax=0 CPUQuota=${CORES:-16}00% IOWeight=10
exec systemd-run --user --scope --quiet --collect --slice=verify.slice \
  -p MemoryMax="$mem" -p MemorySwapMax=0 \
  nice -n 19 ionice -c 3 timeout --kill-after=30 "$limit" "$@"
