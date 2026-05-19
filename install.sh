#!/usr/bin/env sh
# Portpool installer. Downloads the latest release tarball for the
# current platform from GitHub, verifies its SHA256, installs the
# binary to ~/.local/bin/portpool, and writes install metadata to
# ~/.local/state/portpool/install.json.
#
# Usage:
#     curl -fsSL https://raw.githubusercontent.com/bergbacher/portpool/main/install.sh | sh
# Or with a fork:
#     PORTPOOL_REPO=other-owner/portpool curl ... | sh

set -eu

PORTPOOL_REPO="${PORTPOOL_REPO:-bergbacher/portpool}"

os="$(uname -s)"
arch="$(uname -m)"
case "$os/$arch" in
    Linux/x86_64)   target="x86_64-unknown-linux-gnu"  ;;
    Linux/aarch64)  target="aarch64-unknown-linux-gnu" ;;
    Linux/arm64)    target="aarch64-unknown-linux-gnu" ;;
    Darwin/x86_64)  target="x86_64-apple-darwin"       ;;
    Darwin/arm64)   target="aarch64-apple-darwin"      ;;
    *)              echo "unsupported platform $os/$arch" >&2; exit 1 ;;
esac

# `head -1` is load-bearing: GitHub's /releases/latest response contains
# multiple "tag_name" keys (nested in assets[]/author{}). The top-level
# tag_name appears first; head -1 selects that one. Do not remove.
api="https://api.github.com/repos/${PORTPOOL_REPO}/releases/latest"
tag="$(curl -fsSL "$api" | sed -nE 's/.*"tag_name": *"([^"]+)".*/\1/p' | head -1)"

if [ -z "$tag" ]; then
    echo "could not resolve latest release tag from $api" >&2
    exit 1
fi

artifact_url="https://github.com/${PORTPOOL_REPO}/releases/download/${tag}/portpool-${target}.tar.gz"
checksum_url="${artifact_url}.sha256"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

curl -fsSL "$artifact_url" -o "$tmp/portpool.tar.gz"
curl -fsSL "$checksum_url" -o "$tmp/portpool.tar.gz.sha256"

expected="$(awk '{print $1}' "$tmp/portpool.tar.gz.sha256")"
if command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "$tmp/portpool.tar.gz" | awk '{print $1}')"
else
    actual="$(sha256sum "$tmp/portpool.tar.gz" | awk '{print $1}')"
fi

if [ "$expected" != "$actual" ]; then
    echo "checksum mismatch — refusing to install" >&2
    echo "  expected: $expected" >&2
    echo "  actual:   $actual" >&2
    exit 1
fi

tar -xzf "$tmp/portpool.tar.gz" -C "$tmp"

bindir="$HOME/.local/bin"
mkdir -p "$bindir"
mv "$tmp/portpool" "$bindir/portpool"
chmod +x "$bindir/portpool"

statedir="$HOME/.local/state/portpool"
mkdir -p "$statedir"
installed_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
cat > "$statedir/install.json" <<EOF
{
  "schema_version": 1,
  "managed": true,
  "installer": "github-script",
  "repo": "${PORTPOOL_REPO}",
  "version": "${tag}",
  "binary_path": "${bindir}/portpool",
  "installed_at": "${installed_at}"
}
EOF

case ":$PATH:" in
    *":$bindir:"*) : ;;
    *)
        echo
        echo "Note: $bindir is not on your PATH. Add it to your shell rc:"
        echo "    export PATH=\"\$HOME/.local/bin:\$PATH\""
        ;;
esac

echo "Installed portpool ${tag} to $bindir/portpool"
echo "Run 'portpool init' inside a Git repo to get started."

# Show release notes for the just-installed version. Silent on failure
# so a network blip cannot retroactively fail a successful install.
"$bindir/portpool" changelog 2>/dev/null || true
