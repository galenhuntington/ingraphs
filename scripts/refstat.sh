#!/usr/bin/env bash
# Read decimal refuters on stdin; time-limited counts against one candidate file.
# Usage: refstat.sh CANDIDATES [SECONDS=60] [ORDER=19]
# A timeout count is a LOWER BOUND over completed batches, not a completed scan.
set -uo pipefail

src=${1:?Usage: refstat.sh CANDIDATES [SECONDS=60] [ORDER=19]}
budget=${2:-60}
order=${3:-19}
binary=${GRAPHY_BINARY:-./target/release/graphy-u256}
diagnostics=$(mktemp) || exit 1
trap 'rm -f -- "$diagnostics"' EXIT

while read -r refuter || [[ -n "$refuter" ]]; do
    [[ -z "$refuter" || "$refuter" == \#* ]] && continue
    printf '%s %s ' "$refuter" "$(date -uIns)"
    timeout --kill-after=5 "$budget" "$binary" cull "$order" "$src" -l "$refuter" \
        --batch-size 256 2> "$diagnostics" | awk '/,Some\(/ { n++ } END { printf "%d ", n }'
    status=("${PIPESTATUS[@]}")
    if (( status[0] == 0 && status[1] == 0 )); then
        echo complete
    elif (( status[0] == 124 && status[1] == 0 )); then
        echo timeout-partial
    elif (( status[0] == 137 && status[1] == 0 )); then
        echo killed-partial
    else
        echo "error(cull=${status[0]},count=${status[1]})"
        cat "$diagnostics" >&2
        exit 1
    fi
done

date -uIns

