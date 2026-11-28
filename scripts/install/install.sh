#!/bin/sh

set -eu

REPO="${LH_GITHUB_REPO:-Junxiao-Liao/lh}"
API_BASE="${LH_RELEASE_API_URL:-https://api.github.com/repos/$REPO/releases}"
DOWNLOAD_BASE="${LH_RELEASE_DOWNLOAD_URL:-https://github.com/$REPO/releases/download}"
VERSION="${LH_VERSION:-latest}"
VARIANT="${LH_VARIANT:-}"
INSTALL_DIR="${LH_INSTALL_DIR:-$HOME/.local/bin}"
MODIFY_PATH=0
NON_INTERACTIVE="${LH_NON_INTERACTIVE:-0}"
TMP_DIR=""

usage() {
  cat <<'EOF'
lh installer (Linux and macOS, no toolchain required)

Usage:
  install.sh [options]

Options:
  --variant <bundled|slim>  Select release variant (Linux supports bundled and slim; macOS is slim only)
  --version <tag>           Install a specific release tag (for example v0.0.1-rc1); defaults to latest
  --dir <path>              Destination directory for the lh binary (default: ~/.local/bin)
  --modify-path             Append the install directory to your shell profile if missing
  -y, --yes                 Do not prompt interactively; choose default variant automatically
  -h, --help                Show this help message

Environment:
  LH_VARIANT                Same as --variant
  LH_VERSION                Same as --version
  LH_INSTALL_DIR            Same as --dir
  LH_NON_INTERACTIVE        Set to 1 to skip interactive prompts

Manage an installed binary with `lh update` and `lh uninstall`.
EOF
}

cleanup() {
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}

trap cleanup EXIT INT TERM

fail() {
  printf 'lh install: %s\n' "$1" >&2
  exit 1
}

parse_args() {
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --variant)
        [ "$#" -ge 2 ] || fail "--variant requires a value (bundled or slim)"
        VARIANT="$2"
        shift 2
        ;;
      --variant=*)
        VARIANT="${1#--variant=}"
        shift
        ;;
      --version)
        [ "$#" -ge 2 ] || fail "--version requires a tag value"
        VERSION="$2"
        shift 2
        ;;
      --version=*)
        VERSION="${1#--version=}"
        shift
        ;;
      --dir)
        [ "$#" -ge 2 ] || fail "--dir requires a directory path"
        INSTALL_DIR="$2"
        shift 2
        ;;
      --dir=*)
        INSTALL_DIR="${1#--dir=}"
        shift
        ;;
      --modify-path)
        MODIFY_PATH=1
        shift
        ;;
      -y|--yes|--non-interactive)
        NON_INTERACTIVE=1
        shift
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        fail "unknown option: $1 (run with --help for usage)"
        ;;
    esac
  done
}

download_text() {
  url="$1"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL -H "Accept: application/vnd.github+json" -H "User-Agent: lh-installer" "$url"
    return
  fi
  if command -v wget >/dev/null 2>&1; then
    wget -qO - --header="Accept: application/vnd.github+json" --header="User-Agent: lh-installer" "$url"
    return
  fi
  fail "curl or wget is required to download lh"
}

download_file() {
  url="$1"
  output="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL -H "User-Agent: lh-installer" "$url" -o "$output"
    return
  fi
  if command -v wget >/dev/null 2>&1; then
    wget -qO "$output" --header="User-Agent: lh-installer" "$url"
    return
  fi
  fail "curl or wget is required to download lh"
}

detect_platform() {
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os:$arch" in
    Linux:x86_64|Linux:amd64)
      PLATFORM_OS="linux"
      TARGET="x86_64-unknown-linux-gnu"
      ;;
    Darwin:arm64|Darwin:aarch64)
      PLATFORM_OS="macos"
      TARGET="aarch64-apple-darwin"
      ;;
    *)
      fail "unsupported platform $os/$arch (supported: Linux x86_64, macOS arm64)"
      ;;
  esac
}

choose_variant() {
  if [ "$PLATFORM_OS" = "macos" ]; then
    if [ -n "$VARIANT" ] && [ "$VARIANT" != "slim" ]; then
      fail "macOS supports only the slim variant (got $VARIANT)"
    fi
    VARIANT="slim"
    return
  fi

  if [ -n "$VARIANT" ]; then
    case "$VARIANT" in
      bundled|slim) return ;;
      *) fail "invalid variant '$VARIANT' (expected bundled or slim)" ;;
    esac
  fi

  if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
    default_variant="bundled"
    kvm_note="/dev/kvm detected"
  else
    default_variant="slim"
    kvm_note="/dev/kvm not accessible"
  fi

  if [ "$NON_INTERACTIVE" != "1" ] && [ -r /dev/tty ] && [ -w /dev/tty ]; then
    printf 'Choose lh variant for Linux (%s):\n' "$kvm_note" >/dev/tty
    printf '  1) bundled  - Linux microVM sandbox (requires /dev/kvm)\n' >/dev/tty
    printf '  2) slim     - host execution without microVM\n' >/dev/tty
    printf 'Variant [%s] (1/2/bundled/slim): ' "$default_variant" >/dev/tty
    if IFS= read -r choice </dev/tty; then
      case "$choice" in
        "") VARIANT="$default_variant" ;;
        1|bundled|BUNDLED) VARIANT="bundled" ;;
        2|slim|SLIM) VARIANT="slim" ;;
        *) fail "invalid selection '$choice' (expected 1, 2, bundled, or slim)" ;;
      esac
      return
    fi
  fi

  VARIANT="$default_variant"
}

resolve_tag() {
  if [ "$VERSION" != "latest" ] && [ -n "$VERSION" ]; then
    case "$VERSION" in
      v*) TAG="$VERSION" ;;
      *) TAG="v$VERSION" ;;
    esac
    return
  fi

  metadata="$(download_text "$API_BASE/latest")" || fail "failed to fetch latest release metadata from $API_BASE/latest"
  TAG="$(printf '%s' "$metadata" | tr '\n' ' ' | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')"
  [ -n "$TAG" ] || fail "could not determine latest release tag from $API_BASE/latest"
}

sha256_file() {
  path="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$path" | awk '{print $1}'
    return
  fi
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$path" | awk '{print $1}'
    return
  fi
  fail "sha256sum or shasum is required to verify checksums"
}

verify_checksum() {
  sums_file="$1"
  asset_name="$2"
  archive_path="$3"

  expected="$(awk -v target="$asset_name" '
    {
      name = $2
      sub(/^\*/, "", name)
      sub(/^\.\//, "", name)
      if (name == target) {
        print tolower($1)
        exit
      }
    }
  ' "$sums_file")"

  [ -n "$expected" ] || fail "checksum entry for $asset_name not found in SHA256SUMS.txt"
  actual="$(sha256_file "$archive_path" | tr '[:upper:]' '[:lower:]')"
  if [ "$actual" != "$expected" ]; then
    fail "checksum mismatch for $asset_name (expected $expected, got $actual)"
  fi
}

append_path_profile() {
  install_dir="$1"
  shell_name="$(basename "${SHELL:-sh}")"
  case "$shell_name" in
    zsh) profile="$HOME/.zshrc" ;;
    bash)
      if [ -f "$HOME/.bashrc" ]; then
        profile="$HOME/.bashrc"
      else
        profile="$HOME/.bash_profile"
      fi
      ;;
    *) profile="$HOME/.profile" ;;
  esac

  marker_begin="# >>> lh path >>>"
  marker_end="# <<< lh path <<<"
  if [ -f "$profile" ] && grep -F "$marker_begin" "$profile" >/dev/null 2>&1; then
    printf 'PATH profile already configured: %s\n' "$profile"
    return
  fi

  {
    printf '\n%s\n' "$marker_begin"
    printf 'export PATH="%s:$PATH"\n' "$install_dir"
    printf '%s\n' "$marker_end"
  } >>"$profile"
  printf 'Updated shell profile: %s\n' "$profile"
}

main() {
  parse_args "$@"
  command -v tar >/dev/null 2>&1 || fail "tar is required to extract the release archive"
  detect_platform
  choose_variant
  resolve_tag

  asset="lh-${VARIANT}-${TARGET}.tar.gz"
  sums_url="$DOWNLOAD_BASE/$TAG/SHA256SUMS.txt"
  asset_url="$DOWNLOAD_BASE/$TAG/$asset"

  TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/lh-install.XXXXXX")"
  sums_path="$TMP_DIR/SHA256SUMS.txt"
  archive_path="$TMP_DIR/$asset"
  extract_dir="$TMP_DIR/extract"
  mkdir -p "$extract_dir"

  printf 'Downloading lh %s (%s, %s)...\n' "$TAG" "$VARIANT" "$TARGET"
  download_file "$sums_url" "$sums_path" || fail "failed to download $sums_url"
  download_file "$asset_url" "$archive_path" || fail "failed to download $asset_url"
  verify_checksum "$sums_path" "$asset" "$archive_path"

  tar -xzf "$archive_path" -C "$extract_dir" || fail "failed to extract $asset"
  [ -f "$extract_dir/lh" ] && [ ! -L "$extract_dir/lh" ] || fail "archive $asset did not contain a regular lh binary"

  mkdir -p "$INSTALL_DIR"
  staged="$INSTALL_DIR/.lh.new.$$"
  dest="$INSTALL_DIR/lh"
  cp "$extract_dir/lh" "$staged"
  chmod 755 "$staged"
  mv -f "$staged" "$dest"

  printf 'Installed binary: %s\n' "$dest"
  printf 'Release: %s (%s)\n' "$TAG" "$VARIANT"
  printf 'Preserved user state: %s\n' "$HOME/.local/share/lh"
  "$dest" install official >/dev/null 2>&1 || true

  case ":${PATH:-}:" in
    *":$INSTALL_DIR:"*) ;;
    *)
      if [ "$MODIFY_PATH" = "1" ]; then
        append_path_profile "$INSTALL_DIR"
      else
        printf 'Add %s to PATH to run lh directly:\n' "$INSTALL_DIR"
        printf '  export PATH="%s:$PATH"\n' "$INSTALL_DIR"
      fi
      ;;
  esac

  printf 'Update later with `lh update`; remove binary with `lh uninstall`.\n'
}

main "$@"
