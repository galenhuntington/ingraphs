set -euo pipefail
dir=$(mktemp -d output/proof.XXXXXX)
echo "Temp dir: $dir"

check_count() {
    LABEL=$1
    FILE=$2
    TARGET=$3
    RESULT=$(wc -l "$dir/$FILE" | cut -f1 -d' ')
    if [ "$RESULT" = "$TARGET" ]; then
        echo "✅ $LABEL: verified"
    else
        echo "❌ $LABEL: failed: expected $TARGET, got $RESULT"
        exit 1
    fi
}

