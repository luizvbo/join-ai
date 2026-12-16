#!/bin/sh
set -eu

REPO_ROOT=$(CDPATH= cd "$(dirname "$0")/.." && pwd)
TMP_ROOT=$(mktemp -d)
trap 'rm -rf "$TMP_ROOT"' EXIT

mkdir -p "$TMP_ROOT/mockbin" "$TMP_ROOT/home/.local/bin"

cat > "$TMP_ROOT/mockbin/curl" <<'MOCK'
#!/bin/sh
fail=0
out=""
url=""
previous=""
for arg in "$@"; do
    if [ "$arg" = "--fail" ]; then
        fail=1
    fi
    if [ "$previous" = "-o" ]; then
        out="$arg"
    fi
    case "$arg" in
        http*) url="$arg" ;;
    esac
    previous="$arg"
done

case "$url" in
    *api.github.com*)
        printf '%s\n' '{"tag_name": "v9.9.9"}'
        exit 0
        ;;
    *releases/download*)
        if [ "${MOCK_CURL_MODE:-missing}" = "ok" ]; then
            cat > "$out" <<'BINARY'
#!/bin/sh
echo 'join-ai 9.9.9'
BINARY
            exit 0
        fi
        if [ "$fail" -eq 1 ]; then
            echo 'curl: (22) The requested URL returned error: 404' >&2
            exit 22
        fi
        printf 'Not Found' > "$out"
        exit 0
        ;;
esac

echo "unexpected curl arguments: $*" >&2
exit 1
MOCK
chmod +x "$TMP_ROOT/mockbin/curl"

cat > "$TMP_ROOT/home/.local/bin/join-ai" <<'OLD_BINARY'
#!/bin/sh
echo 'old join-ai'
OLD_BINARY
chmod +x "$TMP_ROOT/home/.local/bin/join-ai"
cp "$TMP_ROOT/home/.local/bin/join-ai" "$TMP_ROOT/original-binary"

set +e
PATH="$TMP_ROOT/mockbin:$PATH" HOME="$TMP_ROOT/home" MOCK_CURL_MODE=missing \
    sh "$REPO_ROOT/install.sh" >"$TMP_ROOT/failure.log" 2>&1
status=$?
set -e

if [ "$status" -eq 0 ]; then
    echo "installer succeeded despite a missing asset" >&2
    cat "$TMP_ROOT/failure.log" >&2
    exit 1
fi
if ! cmp -s "$TMP_ROOT/original-binary" "$TMP_ROOT/home/.local/bin/join-ai"; then
    echo "installer replaced the existing binary after a failed download" >&2
    cat "$TMP_ROOT/failure.log" >&2
    exit 1
fi

set +e
PATH="$TMP_ROOT/mockbin:$PATH" HOME="$TMP_ROOT/home" MOCK_CURL_MODE=ok \
    sh "$REPO_ROOT/install.sh" >"$TMP_ROOT/success.log" 2>&1
status=$?
set -e

if [ "$status" -ne 0 ]; then
    echo "installer failed for a valid download" >&2
    cat "$TMP_ROOT/success.log" >&2
    exit 1
fi

version_output=$("$TMP_ROOT/home/.local/bin/join-ai" --version)
if [ "$version_output" != "join-ai 9.9.9" ]; then
    echo "installed binary did not run successfully" >&2
    exit 1
fi

echo "installer tests passed"
