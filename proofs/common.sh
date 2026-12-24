# Source from a shell with pipefail (e.g. Bash, or a sufficiently recent Dash).
# Fail explicitly before creating output if the selected shell lacks it.
if ! (set -o pipefail) 2>/dev/null; then
    echo 'Proofs require a shell supporting pipefail; use bash.' >&2
    exit 2
fi
set -eu
set -o pipefail
mkdir -p output
dir=$(mktemp -d output/proof.XXXXXX)
echo "Temp dir: $dir"

check_count() {
    LABEL=$1
    FILE=$2
    TARGET=$3
    # Redirection avoids a filename in wc output. Numeric comparison accepts
    # the leading spaces printed by some wc implementations.
    RESULT=$(wc -l < "$dir/$FILE")
    if [ "$RESULT" -eq "$TARGET" ]; then
        echo "✅ $LABEL: verified"
    else
        echo "❌ $LABEL: failed: expected $TARGET, got $RESULT"
        exit 1
    fi
}

