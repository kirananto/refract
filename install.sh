#!/bin/sh
# Installs a prebuilt refract binary on Linux or macOS.
#
#   curl -fsSL https://raw.githubusercontent.com/kirananto/refract/main/install.sh | sh
#
# Environment:
#   REFRACT_VERSION      release tag to install, e.g. v0.1.0 (default: the latest release)
#   REFRACT_INSTALL_DIR  where the binary goes (default: $HOME/.local/bin)
#   REFRACT_TARGET       target triple to install instead of the detected one
#   REFRACT_BASE_URL     download from this URL instead of GitHub releases (mirrors, tests)
#
# The download is checked against the release's SHA256SUMS before anything is installed.
set -eu

repo="kirananto/refract"
version="${REFRACT_VERSION:-latest}"
dir="${REFRACT_INSTALL_DIR:-$HOME/.local/bin}"

fail() {
  echo "refract install: $1" >&2
  exit 1
}

target="${REFRACT_TARGET:-}"
if [ -z "$target" ]; then
  case "$(uname -m)" in
    x86_64 | amd64) arch="x86_64" ;;
    arm64 | aarch64) arch="aarch64" ;;
    *) fail "no prebuilt binary for $(uname -m). Build it: cargo install --locked --git https://github.com/$repo" ;;
  esac
  case "$(uname -s)" in
    Linux) target="$arch-unknown-linux-musl" ;;
    Darwin) target="$arch-apple-darwin" ;;
    *) fail "no prebuilt binary for $(uname -s). On Windows use install.ps1; elsewhere: cargo install --locked --git https://github.com/$repo" ;;
  esac
fi

if [ -n "${REFRACT_BASE_URL:-}" ]; then
  base="$REFRACT_BASE_URL"
elif [ "$version" = "latest" ]; then
  base="https://github.com/$repo/releases/latest/download"
else
  base="https://github.com/$repo/releases/download/$version"
fi

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then
    wget -q "$1" -O "$2"
  else
    fail "curl or wget is required"
  fi
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d ' ' -f 1
  else
    fail "sha256sum or shasum is required to verify the download"
  fi
}

asset="refract-$target.tar.gz"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch "$base/$asset" "$work/$asset" || fail "could not download $base/$asset
  The release may not have a build for $target: see https://github.com/$repo/releases
  To build it instead: cargo install --locked --git https://github.com/$repo"
fetch "$base/SHA256SUMS" "$work/SHA256SUMS" || fail "could not download $base/SHA256SUMS"

want=$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1 }' "$work/SHA256SUMS")
[ -n "$want" ] || fail "$asset is not listed in SHA256SUMS"
got=$(sha256 "$work/$asset")
[ "$want" = "$got" ] || fail "checksum mismatch for $asset (expected $want, got $got)"

tar -xzf "$work/$asset" -C "$work"
mkdir -p "$dir"
cp "$work/refract" "$dir/refract"
chmod 755 "$dir/refract"

echo "installed $("$dir/refract" --version) to $dir/refract"
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "add $dir to your PATH to run it as \`refract\`" ;;
esac
