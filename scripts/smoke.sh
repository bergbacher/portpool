#!/usr/bin/env bash
# Portpool M1 regression harness. Runs a full lifecycle in two
# isolated tempdirs (one for the fake repo, one for HOME so
# state_dir() lands there), masks dynamic values (host ports,
# the 8-char project-name hash, and tempdir paths), and diffs
# the transcript against scripts/smoke.baseline.txt.
#
# Exits 0 if transcript matches baseline.
# Exits 1 if anything diverges.

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${PORTPOOL_BIN:-$REPO_ROOT/target/release/portpool}"

if [[ ! -x "$BIN" ]]; then
    echo "smoke: binary not found at $BIN — run 'cargo build --release' first" >&2
    exit 1
fi

# `pwd -P` resolves symlinks so $WORKTREE_DIR matches what portpool's
# canonicalize() will produce — otherwise on macOS the canonical form
# becomes "/private/var/folders/..." and the mask leaves a "/private"
# prefix in the transcript.
REPO_TMP="$(cd "$(mktemp -d)" && pwd -P)"
HOME_TMP="$(cd "$(mktemp -d)" && pwd -P)"
# Fixed-name subdirectory so worktree_name (basename of repo_root) is
# deterministic across runs. mktemp -d produces random basenames that
# would otherwise leak into the worktree-name column and the compose
# project name slug.
WORKTREE_DIR="$REPO_TMP/portpool-smoke"
mkdir "$WORKTREE_DIR"
TRANSCRIPT="$(mktemp)"
MASKED="$(mktemp)"
trap 'rm -rf "$REPO_TMP" "$HOME_TMP" "$TRANSCRIPT" "$MASKED"' EXIT

# Isolated git config so user-level config does not leak in.
export GIT_CONFIG_GLOBAL=/dev/null
export GIT_CONFIG_SYSTEM=/dev/null
export HOME="$HOME_TMP"

cd "$WORKTREE_DIR"
git init -q
git config user.email smoke@example.invalid
git config user.name "Smoke Test"
git remote add origin https://example.invalid/smoke/smoke-repo.git

run_step() {
    local label="$1"; shift
    {
        echo "===== $label ====="
        "$@" 2>&1
        echo "exit: $?"
        echo
    } >>"$TRANSCRIPT"
}

run_step "init (fresh)" "$BIN" init
run_step "init (already exists)" "$BIN" init

cat >.ports.yml <<'YAML'
services:
  web:
    target: 3000
    env: PORT

  api:
    target: 8080
    env: API_PORT

  postgres:
    target: 5432
    env: POSTGRES_PORT
YAML

run_step "setup" "$BIN" setup
run_step "env"   "$BIN" env
run_step "status" "$BIN" status
run_step "ps"    "$BIN" ps
run_step "release" "$BIN" release
run_step "status (empty)" "$BIN" status
run_step "clean (empty)"  "$BIN" clean
run_step "update --check" "$BIN" update --check

# Mask dynamic values. Order matters:
#   1. tempdir paths first — they would otherwise get partially
#      eaten by the numeric/hex masks below.
#   2. hex masks before the decimal-port mask, most specific first —
#      an 8-char hex hash can contain 4-5 consecutive decimal digits
#      (≈30% of the time for an 8-hex slice), and if the decimal mask
#      runs first, it eats part of the hash and HASH8 no longer
#      matches.
#
#   - $WORKTREE_DIR -> WORKTREE_DIR
#   - $REPO_TMP     -> REPO_TMP
#   - $HOME_TMP     -> HOME_TMP
#   - 16-hex lowercase chunks (stable_hash output) -> HASH16
#   - 8-hex lowercase boundary (compose project-name hash slice) -> HASH8
#   - 4-5 digit numbers (host ports) -> PORT
sed -E \
    -e "s|$WORKTREE_DIR|WORKTREE_DIR|g" \
    -e "s|$REPO_TMP|REPO_TMP|g" \
    -e "s|$HOME_TMP|HOME_TMP|g" \
    -e 's/[0-9a-f]{16}/HASH16/g' \
    -e 's/-[0-9a-f]{8}([^0-9a-f]|$)/-HASH8\1/g' \
    -e 's/[0-9]{4,5}/PORT/g' \
    "$TRANSCRIPT" >"$MASKED"

BASELINE="$REPO_ROOT/scripts/smoke.baseline.txt"
if [[ ! -f "$BASELINE" ]]; then
    cp "$MASKED" "$BASELINE"
    echo "smoke: wrote new baseline at $BASELINE"
    exit 0
fi

if diff -u "$BASELINE" "$MASKED"; then
    echo "smoke: transcript matches baseline"
    exit 0
else
    echo "smoke: transcript diverges from baseline" >&2
    exit 1
fi
