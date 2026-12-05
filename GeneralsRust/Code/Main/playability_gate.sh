#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
PROFILE="${1:-full}"

if [[ "$PROFILE" != "quick" && "$PROFILE" != "headless" && "$PROFILE" != "full" ]]; then
  echo "usage: $0 [quick|headless|full]" >&2
  exit 2
fi

echo "=== Checking tracked provenance and preparing the dashboard manifest ==="
generated=$(mktemp -d "${TMPDIR:-/tmp}/generals-provenance.XXXXXX")
trap 'rm -rf "$generated"' EXIT
python3 "$SCRIPT_DIR/scripts/generate_port_provenance.py" \
  --repo-root "$REPO_ROOT" --output-root "$generated"
for summary in PORT_STATE.txt PORT_SUBSYSTEM_STATUS.json; do
  diff -u "$REPO_ROOT/$summary" "$generated/$summary"
done
mv "$generated/PORT_PROVENANCE_MANIFEST.json" "$REPO_ROOT/PORT_PROVENANCE_MANIFEST.json"
python3 "$SCRIPT_DIR/scripts/generate_port_review_queue.py" --repo-root "$REPO_ROOT"

echo "=== Enforcing shrinking Rust LOC ratchet ==="
python3 "$SCRIPT_DIR/scripts/check_rust_loc.py"

echo "=== Enforcing unsafe-code safety contract ratchet ==="
python3 "$SCRIPT_DIR/scripts/check_unsafe_contracts.py"

echo "=== Running evidence-backed non-network $PROFILE gates ==="
python3 "$SCRIPT_DIR/scripts/port_dashboard.py" \
  --repo-root "$REPO_ROOT" --run-gates "$PROFILE"
