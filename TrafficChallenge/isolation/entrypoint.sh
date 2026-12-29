#!/bin/sh
# Reserve stdout for a single report, including rounds with rejected modules.
set -eu
status=0
python3 -B /opt/traffic/scripts/bench.py judge "$@" \
    --binary /opt/traffic/judge --fixed-binary --out /tmp/results.json >&2 || status=$?
if [ -s /tmp/results.json ]; then
    cat /tmp/results.json
fi
exit "$status"
