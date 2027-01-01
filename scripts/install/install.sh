#!/bin/sh

set -eu

REPO="${LH_GITHUB_REPO:-Junxiao-Liao/lh}"
API_BASE="${LH_RELEASE_API_URL:-https://api.github.com/repos/$REPO/releases}"
DOWNLOAD_BASE="${LH_RELEASE_DOWNLOAD_URL:-https://github.com/$REPO/releases/download}"
VERSION="${LH_VERSION:-latest}"
VARIANT="${LH_VARIANT:-}"
INSTALL_DIR="${LH_INSTALL_DIR:-$HOME/.local/bin}"
MODIFY_PATH="ask"
NON_INTERACTIVE="${LH_NON_INTERACTIVE:-0}"
SKIP_SANDBOX_SETUP="${LH_SKIP_SANDBOX_SETUP:-0}"
TMP_DIR=""
STAGED_BIN=""

usage() {
  cat <<'EOF'
lh installer (Linux and macOS, no toolchain required)

Usage:
  install.sh [options]

Options:
  --variant <bundled|slim>  bundled runs commands in a Linux microVM, slim directly on
                            this computer (macOS and ARM: slim only)
  --version <tag>           Release to install, for example 0.0.1-rc1 [default: latest]
  --dir <path>              Where to put lh [default: ~/.local/bin]
  --modify-path             Add that directory to PATH in your shell profile
  --no-modify-path          Leave your shell profile as it is
  --skip-sandbox-setup      Do not set up the sandbox of bundled now
  -y, --yes                 Ask nothing; pick the variant that works here and leave PATH
  -h, --help                Show this help

Environment:
  LH_VARIANT                Same as --variant
  LH_VERSION                Same as --version
  LH_INSTALL_DIR            Same as --dir
  LH_NON_INTERACTIVE=1      Same as --yes
  LH_SKIP_SANDBOX_SETUP=1   Same as --skip-sandbox-setup

Update later with `lh update`; remove with `lh uninstall`.
EOF
}

cleanup() {
  if [ -n "$STAGED_BIN" ] && [ -e "$STAGED_BIN" ]; then
    rm -f "$STAGED_BIN"
  fi
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}

trap cleanup EXIT
trap 'printf "\n" >&2; exit 130' INT
trap 'exit 143' TERM

fail() {
  printf 'lh install: %s\n' "$1" >&2
  exit 1
}

validate_install_dir() {
  dir="$1"
  [ -n "$dir" ] || fail "install directory must not be empty"
  nl="$(printf '\n_')"
  nl="${nl%_}"
  cr="$(printf '\r')"
  case "$dir" in
    *"$nl"*|*"$cr"*) fail "install directory must not contain newline or carriage return characters" ;;
  esac
}

validate_tag() {
  tag="$1"
  [ -n "$tag" ] || fail "release tag must not be empty"
  case "$tag" in
    -*|.*|*..*|*[!A-Za-z0-9._-]*) fail "invalid release tag: $tag" ;;
  esac
}

validate_url() {
  url="$1"
  case "$url" in
    https://?*)
      URL_SCHEME="https"
      ;;
    http://127.0.0.1:*|http://127.0.0.1/*|http://127.0.0.1|\
    http://localhost:*|http://localhost/*|http://localhost|\
    'http://[::1]:'*|'http://[::1]/'*|'http://[::1]')
      URL_SCHEME="http-local"
      ;;
    *)
      fail "refusing insecure or unsupported URL: $url (HTTPS is required)"
      ;;
  esac
}

escape_single_quotes() {
  rest="$1"
  out=""
  while :; do
    case "$rest" in
      *"'"*)
        out="${out}${rest%%"'"*}'\\''"
        rest="${rest#*"'"}"
        ;;
      *)
        out="${out}${rest}"
        break
        ;;
    esac
  done
  printf '%s' "$out"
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
        MODIFY_PATH="yes"
        shift
        ;;
      --no-modify-path)
        MODIFY_PATH="no"
        shift
        ;;
      --skip-sandbox-setup)
        SKIP_SANDBOX_SETUP=1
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
  validate_url "$url"
  if command -v curl >/dev/null 2>&1; then
    if [ "$URL_SCHEME" = "https" ]; then
      curl -fsSL --proto '=https' --tlsv1.2 -H "Accept: application/vnd.github+json" -H "User-Agent: lh-installer" "$url"
    else
      curl -fsSL -H "Accept: application/vnd.github+json" -H "User-Agent: lh-installer" "$url"
    fi
    return
  fi
  if command -v wget >/dev/null 2>&1; then
    if [ "$URL_SCHEME" = "https" ]; then
      wget -qO - --https-only --secure-protocol=TLSv1_2 --header="Accept: application/vnd.github+json" --header="User-Agent: lh-installer" "$url"
    else
      wget -qO - --header="Accept: application/vnd.github+json" --header="User-Agent: lh-installer" "$url"
    fi
    return
  fi
  fail "curl or wget is required to download lh"
}

probe_content_length() {
  url="$1"
  validate_url "$url"
  headers=""
  if command -v curl >/dev/null 2>&1; then
    if [ "$URL_SCHEME" = "https" ]; then
      headers="$(curl -fsSLI --proto '=https' --tlsv1.2 -H "User-Agent: lh-installer" "$url" 2>/dev/null || true)"
    else
      headers="$(curl -fsSLI -H "User-Agent: lh-installer" "$url" 2>/dev/null || true)"
    fi
  elif command -v wget >/dev/null 2>&1; then
    if [ "$URL_SCHEME" = "https" ]; then
      headers="$(wget --spider -S --https-only --secure-protocol=TLSv1_2 --header="User-Agent: lh-installer" "$url" 2>&1 || true)"
    else
      headers="$(wget --spider -S --header="User-Agent: lh-installer" "$url" 2>&1 || true)"
    fi
  fi
  [ -n "$headers" ] || return 0
  printf '%s\n' "$headers" | awk '
    {
      line = tolower($0)
      sub(/^[ \t]+/, "", line)
      if (line ~ /^content-length:[ \t]*[0-9]+/) {
        sub(/^content-length:[ \t]*/, "", line)
        sub(/[^0-9].*$/, "", line)
        val = line
      }
    }
    END {
      if (val != "") print val
    }
  '
}

format_bytes() {
  bytes="$1"
  case "$bytes" in
    ""|*[!0-9]*) return 0 ;;
  esac
  awk -v b="$bytes" 'BEGIN {
    if (b >= 1048576) {
      printf "%.1f MB", b / 1048576
    } else if (b >= 1024) {
      printf "%.0f KB", b / 1024
    } else {
      printf "%d B", b
    }
  }'
}

progress_enabled() {
  [ -t 2 ] && [ "$NON_INTERACTIVE" != "1" ] && [ -z "${NO_COLOR:-}" ]
}

stage_line() {
  step="$1"
  total="$2"
  label="$3"
  if progress_enabled; then
    printf '\033[1;36m[%s/%s]\033[0m %s\n' "$step" "$total" "$label" >&2
  else
    printf '[%s/%s] %s\n' "$step" "$total" "$label" >&2
  fi
}

download_file() {
  url="$1"
  output="$2"
  use_progress="${3:-0}"
  validate_url "$url"
  if command -v curl >/dev/null 2>&1; then
    if [ "$use_progress" = "1" ] && progress_enabled; then
      if [ "$URL_SCHEME" = "https" ]; then
        curl -fSL --progress-bar --proto '=https' --tlsv1.2 -H "User-Agent: lh-installer" "$url" -o "$output"
      else
        curl -fSL --progress-bar -H "User-Agent: lh-installer" "$url" -o "$output"
      fi
    else
      if [ "$URL_SCHEME" = "https" ]; then
        curl -fsSL --proto '=https' --tlsv1.2 -H "User-Agent: lh-installer" "$url" -o "$output"
      else
        curl -fsSL -H "User-Agent: lh-installer" "$url" -o "$output"
      fi
    fi
    return
  fi
  if command -v wget >/dev/null 2>&1; then
    if [ "$use_progress" = "1" ] && progress_enabled && wget --help 2>&1 | grep -F -- '--show-progress' >/dev/null 2>&1; then
      if [ "$URL_SCHEME" = "https" ]; then
        wget --show-progress -qO "$output" --https-only --secure-protocol=TLSv1_2 --header="User-Agent: lh-installer" "$url"
      else
        wget --show-progress -qO "$output" --header="User-Agent: lh-installer" "$url"
      fi
    else
      if [ "$URL_SCHEME" = "https" ]; then
        wget -qO "$output" --https-only --secure-protocol=TLSv1_2 --header="User-Agent: lh-installer" "$url"
      else
        wget -qO "$output" --header="User-Agent: lh-installer" "$url"
      fi
    fi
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
    Linux:aarch64|Linux:arm64)
      PLATFORM_OS="linux"
      TARGET="aarch64-unknown-linux-gnu"
      ;;
    Darwin:arm64|Darwin:aarch64)
      PLATFORM_OS="macos"
      TARGET="aarch64-apple-darwin"
      ;;
    *)
      fail "unsupported platform $os/$arch (supported: Linux x86_64 and arm64, macOS arm64)"
      ;;
  esac
}

user_state_dir() {
  if [ -n "${LH_DATA_DIR:-}" ]; then
    printf '%s' "$LH_DATA_DIR"
    return
  fi
  if [ "$PLATFORM_OS" = "macos" ]; then
    printf '%s' "$HOME/Library/Application Support/lh"
    return
  fi
  case "${XDG_DATA_HOME:-}" in
    /*) printf '%s' "$XDG_DATA_HOME/lh" ;;
    *) printf '%s' "$HOME/.local/share/lh" ;;
  esac
}

sanitize_tty_input() {
  cleaned="$(printf '%s' "$1" | tr -d '\000-\037\177' | tr '[:upper:]' '[:lower:]')"
  cleaned="${cleaned#"${cleaned%%[! ]*}"}"
  cleaned="${cleaned%"${cleaned##*[! ]}"}"
  printf '%s' "$cleaned"
}

has_glibc_for_bundled() {
  getconf GNU_LIBC_VERSION 2>/dev/null | awk '
    $1 == "glibc" {
      split($2, part, ".")
      found = part[1] > 2 || (part[1] == 2 && part[2] >= 28)
    }
    END { exit !found }
  '
}

choose_variant() {
  if [ "$TARGET" != "x86_64-unknown-linux-gnu" ]; then
    if [ -n "$VARIANT" ] && [ "$VARIANT" != "slim" ]; then
      fail "$os/$arch supports only the slim variant (got $VARIANT)"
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

  if ! has_glibc_for_bundled; then
    default_variant="slim"
    default_choice="2"
    bundled_note="needs glibc 2.28, which is missing here"
  elif [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
    default_variant="bundled"
    default_choice="1"
    bundled_note="needs /dev/kvm"
  else
    default_variant="slim"
    default_choice="2"
    bundled_note="needs /dev/kvm, which cannot be used here"
  fi

  if [ "$NON_INTERACTIVE" != "1" ] && [ -r /dev/tty ] && [ -w /dev/tty ]; then
    printf '  1) bundled  runs commands in a Linux microVM (%s)\n' "$bundled_note" >/dev/tty
    printf '  2) slim     runs commands directly on this computer\n' >/dev/tty
    while :; do
      printf 'Choose [1/2] (default %s): ' "$default_choice" >/dev/tty
      if ! IFS= read -r choice </dev/tty; then
        break
      fi
      choice="$(sanitize_tty_input "$choice")"
      case "$choice" in
        "")
          VARIANT="$default_variant"
          return
          ;;
        1|bundled)
          VARIANT="bundled"
          return
          ;;
        2|slim)
          VARIANT="slim"
          return
          ;;
        *)
          printf 'Enter 1 or 2.\n' >/dev/tty
          ;;
      esac
    done
  fi

  VARIANT="$default_variant"
}

resolve_tag() {
  if [ "$VERSION" != "latest" ] && [ -n "$VERSION" ]; then
    TAG="$VERSION"
    validate_tag "$TAG"
    return
  fi

  metadata="$(download_text "$API_BASE/latest")" || fail "failed to fetch latest release metadata from $API_BASE/latest"
  TAG="$(printf '%s' "$metadata" | tr '\n\r' '  ' | awk '
    {
      if (match($0, /"tag_name"[ \t]*:[ \t]*"[^"]*"/)) {
        s = substr($0, RSTART, RLENGTH)
        sub(/^"tag_name"[ \t]*:[ \t]*"/, "", s)
        sub(/"$/, "", s)
        print s
        exit
      }
    }
  ')"
  [ -n "$TAG" ] || fail "could not determine latest release tag from $API_BASE/latest"
  validate_tag "$TAG"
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

detect_shell_profile() {
  shell_name="$(basename "${SHELL:-sh}")"
  case "$shell_name" in
    zsh) printf '%s\n' "$HOME/.zshrc" ;;
    bash)
      if [ -f "$HOME/.bashrc" ]; then
        printf '%s\n' "$HOME/.bashrc"
      else
        printf '%s\n' "$HOME/.bash_profile"
      fi
      ;;
    *) printf '%s\n' "$HOME/.profile" ;;
  esac
}

print_manual_path_hint() {
  install_dir="$1"
  escaped_dir="$(escape_single_quotes "$install_dir")"
  printf 'Add %s to PATH to run lh directly:\n' "$install_dir"
  printf "  export PATH='%s':\"\$PATH\"\n" "$escaped_dir"
}

append_path_profile() {
  install_dir="$1"
  profile="$2"
  escaped_dir="$(escape_single_quotes "$install_dir")"

  marker_begin="# >>> lh path >>>"
  marker_end="# <<< lh path <<<"
  if [ -f "$profile" ] && grep -F "$marker_begin" "$profile" >/dev/null 2>&1; then
    printf 'lh is already added to PATH in %s; open a new terminal to use it\n' "$profile"
    return
  fi

  {
    printf '\n%s\n' "$marker_begin"
    printf "export PATH='%s':\"\$PATH\"\n" "$escaped_dir"
    printf '%s\n' "$marker_end"
  } >>"$profile"
  printf 'Added lh to PATH in %s; open a new terminal to use it\n' "$profile"
}

configure_path() {
  install_dir="$1"
  case ":${PATH:-}:" in
    *":$install_dir:"*) return 0 ;;
  esac

  profile="$(detect_shell_profile)"
  case "$MODIFY_PATH" in
    yes)
      append_path_profile "$install_dir" "$profile"
      ;;
    no)
      print_manual_path_hint "$install_dir"
      ;;
    ask)
      if [ "$NON_INTERACTIVE" != "1" ] && [ -r /dev/tty ] && [ -w /dev/tty ]; then
        printf 'Add %s to your PATH in %s? [Y/n] ' "$install_dir" "$profile" >/dev/tty
        if IFS= read -r path_choice </dev/tty; then
          path_choice="$(sanitize_tty_input "$path_choice")"
          case "$path_choice" in
            ""|y|yes)
              append_path_profile "$install_dir" "$profile"
              ;;
            *)
              print_manual_path_hint "$install_dir"
              ;;
          esac
          return 0
        fi
      fi
      print_manual_path_hint "$install_dir"
      ;;
  esac
}

main() {
  parse_args "$@"
  validate_install_dir "$INSTALL_DIR"
  command -v tar >/dev/null 2>&1 || fail "tar is required to extract the release archive"
  detect_platform
  choose_variant

  total_stages=4
  if [ "$VARIANT" = "bundled" ] && [ "$SKIP_SANDBOX_SETUP" != "1" ]; then
    total_stages=5
  fi

  stage_line 1 "$total_stages" "Finding the release..."
  resolve_tag

  asset="lh-${VARIANT}-${TARGET}.tar.gz"
  sums_url="$DOWNLOAD_BASE/$TAG/SHA256SUMS.txt"
  asset_url="$DOWNLOAD_BASE/$TAG/$asset"

  TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/lh-install.XXXXXX")"
  sums_path="$TMP_DIR/SHA256SUMS.txt"
  archive_path="$TMP_DIR/$asset"
  extract_dir="$TMP_DIR/extract"
  mkdir -p "$extract_dir"

  size_bytes="$(probe_content_length "$asset_url")"
  size_label="$(format_bytes "$size_bytes")"
  if [ -n "$size_label" ]; then
    stage_line 2 "$total_stages" "Downloading lh $TAG ($VARIANT, $size_label)..."
  else
    stage_line 2 "$total_stages" "Downloading lh $TAG ($VARIANT)..."
  fi
  download_file "$sums_url" "$sums_path" 0 || fail "failed to download $sums_url"
  download_file "$asset_url" "$archive_path" 1 || fail "failed to download $asset_url"

  stage_line 3 "$total_stages" "Checking the download..."
  verify_checksum "$sums_path" "$asset" "$archive_path"

  stage_line 4 "$total_stages" "Installing lh and the official extensions..."
  tar -xzf "$archive_path" -C "$extract_dir" || fail "failed to extract $asset"
  [ -f "$extract_dir/lh" ] && [ ! -L "$extract_dir/lh" ] || fail "archive $asset did not contain a regular lh binary"

  mkdir -p "$INSTALL_DIR"
  STAGED_BIN="$(mktemp "$INSTALL_DIR/.lh.new.XXXXXX")"
  dest="$INSTALL_DIR/lh"
  cp "$extract_dir/lh" "$STAGED_BIN"
  chmod 755 "$STAGED_BIN"
  mv -f "$STAGED_BIN" "$dest"
  STAGED_BIN=""

  printf 'Installed lh %s (%s): %s\n' "$TAG" "$VARIANT" "$dest"
  printf 'Data directory: %s\n' "$(user_state_dir)"
  if ! official_out="$("$dest" install official 2>&1)"; then
    printf 'lh install: the official extensions are not installed; run `lh install official` later\n' >&2
    if [ -n "$official_out" ]; then
      printf '%s\n' "$official_out" >&2
    fi
  elif [ -n "$official_out" ]; then
    printf '%s\n' "$official_out"
  fi

  if [ "$VARIANT" = "bundled" ] && [ "$SKIP_SANDBOX_SETUP" != "1" ]; then
    stage_line 5 "$total_stages" "Setting up the sandbox..."
    if ! "$dest" sandbox setup; then
      printf 'lh install: the sandbox is not ready; run `lh sandbox setup` later\n' >&2
    fi
  fi

  configure_path "$INSTALL_DIR"

  printf 'Update later with `lh update`; remove with `lh uninstall`.\n'
}

main "$@"
