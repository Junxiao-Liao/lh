#!/bin/sh

set -eu

image="quay.io/pypa/manylinux_2_28_x86_64@sha256:8b07e7e2192a5b19e30453e93b3e7298989f8f8170a1b067a4c997d94a721851"
target="x86_64-unknown-linux-gnu"
workspace="$(cd "$(dirname "$0")/../.." && pwd)"
container_target_directory="$workspace/target/glibc-2.28"
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
rustup_home="${RUSTUP_HOME:-$HOME/.rustup}"
container_tool="${CONTAINER_TOOL:-docker}"

if [ "$container_tool" = podman ]; then
  set -- --userns keep-id "$@"
fi

"$container_tool" run --rm --user "$(id -u):$(id -g)" \
  -v "$workspace:$workspace" -w "$workspace" \
  -v "$cargo_home:$cargo_home" -e CARGO_HOME="$cargo_home" \
  -v "$rustup_home:$rustup_home:ro" -e RUSTUP_HOME="$rustup_home" \
  -e CARGO_INCREMENTAL -e CARGO_TERM_COLOR -e CARGO_BUILD_JOBS \
  -e CARGO_TARGET_DIR="$container_target_directory" \
  "$@" "$image" \
  sh -c "PATH=\"\$CARGO_HOME/bin:\$PATH\" exec cargo build --locked --release -p lh-cli --no-default-features --features bundled --target $target"

mkdir -p "$workspace/target/$target/release"
cp "$container_target_directory/$target/release/lh" "$workspace/target/$target/release/lh"
