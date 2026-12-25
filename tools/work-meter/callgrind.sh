#!/bin/bash
set -euo pipefail
for argument in "$@"; do
  [ "$argument" = --list ] && exec "$@"
done
UNTWIST_CALLGRIND_DUMPS="$(mktemp -d)"
export UNTWIST_CALLGRIND_DUMPS
trap 'rm -r "$UNTWIST_CALLGRIND_DUMPS"' EXIT
valgrind --tool=callgrind --trace-children=yes --quiet \
  --callgrind-out-file="$UNTWIST_CALLGRIND_DUMPS/work.%p" "$@"
