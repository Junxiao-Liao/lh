#!/bin/sh

set -eu

[ "$#" -ge 3 ] || {
  printf 'Usage: %s <lh binary> <variant> <image>...\n' "$0" >&2
  exit 2
}

binary="$(realpath "$1")"
variant="$2"
shift 2
container_tool="${CONTAINER_TOOL:-docker}"

run_lh() {
  image="$1"
  shift
  "$container_tool" run --rm --tmpfs /etc/ssl --tmpfs /etc/pki \
    -e LH_RELEASE_API_URL=https://github.com/404 \
    -v "$binary:/lh:ro" "$image" "$@" 2>&1
}

expect() {
  description="$1"
  expected="$2"
  actual="$3"
  case "$actual" in
    *"$expected"*) printf 'ok: %s: %s\n' "$image" "$description" ;;
    *)
      printf 'failed: %s: %s: expected "%s", got:\n%s\n' "$image" "$description" "$expected" "$actual" >&2
      exit 1
      ;;
  esac
}

for image in "$@"; do
  expect "version" "($variant)" "$(run_lh "$image" /lh --version || true)"
  expect "session database" "exit 0" "$(run_lh "$image" sh -c '/lh storage status; echo "exit $?"' || true)"
  expect "HTTPS with built-in certificates" "HTTP 404" \
    "$(run_lh "$image" /lh update --check --version 0.0.0 || true)"
  expect "HTTPS with a chosen but missing certificate file" "certificate" \
    "$(run_lh "$image" env SSL_CERT_FILE=/missing /lh update --check --version 0.0.0 || true)"
done
