---
status: Approved
autonomy: hands-off
milestone: M4
---

# M4 — Distribution and self-update

## Goal

Ship a tag-triggered GitHub release pipeline (multi-arch binaries + checksums), a curl-pipe `install.sh` that uses only github.com, and a working `portpool update` that does atomic-replace updates against GitHub Releases.

## Scope

**In scope:**

- `.github/workflows/release.yml`: tag-triggered, matrix-builds for `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`, `aarch64-apple-darwin`; uploads checksummed tarballs to the GitHub Release
- `install.sh` at the repo root: detects host OS+arch, queries the GitHub Releases API for the latest release, downloads the matching artifact, verifies SHA256, installs to `~/.local/bin/portpool`, writes `~/.local/state/portpool/install.json`
- `portpool update` real implementation: reads `install.json`, queries GH Releases API, downloads matching artifact, verifies SHA256, atomic rename-over
- `Cargo.toml`: add `ureq = { version = "2", default-features = false, features = ["tls"] }`, `serde_json = "1"`, `sha2 = "0.10"` to `[dependencies]`
- `src/update.rs`: new module that owns the self-update flow
- `src/commands/update.rs`: dispatches to the real implementation in `src/update.rs`
- README: replace the placeholder `https://portpool.dev/install` curl line with `https://raw.githubusercontent.com/<OWNER>/portpool/main/install.sh` (placeholder `<OWNER>` documented inline)
- Delete the second entry from `TODO.md`
- Integration tests: `update --check` smoke (mocked vs. unmocked), install.sh shellcheck
- Update `docs/architecture.md` "Module Map" with the new `update` module

**Out of scope:**

- Code signing / notarization on macOS (deferred to v2; for v1 the binary will trigger Gatekeeper warnings on first run, which we document in README)
- Windows installer (CI keeps building Windows but ships no installer; cargo install --path . is the supported path, documented in README)
- Homebrew tap (deferred)
- crates.io publish (deferred — the binary is the artifact, not the library)
- Background update checks / nag screens
- Delta updates / partial downloads (just download the whole binary)

## Module Map

| File | Change |
|---|---|
| `Cargo.toml` | Add `ureq`, `serde_json`, `sha2` to `[dependencies]` |
| `.github/workflows/release.yml` | New: tag-triggered matrix build + GH Release upload |
| `install.sh` | New: curl-pipe installer |
| `src/update.rs` | New module: self-update orchestration (HTTP fetch, checksum verify, atomic replace) |
| `src/commands/update.rs` | Replace the placeholder body with calls into `update::check_and_apply(...)` |
| `src/main.rs` | Add `mod update;` (top-level module declaration) |
| `src/lease.rs` | `state_dir()` already exists and is reused; no change needed |
| `README.md` | Replace the placeholder curl install line; document the macOS Gatekeeper caveat; document the Windows fallback |
| `TODO.md` | Delete entry #2 |
| `docs/architecture.md` | Add a row for the new `update` module in the Module Map |
| `tests/lifecycle.rs` | Keep the existing `update_check_without_install_metadata_says_not_wired` test (still valid: with no install.json, update bails cleanly) — verify it still passes after the real impl lands |

## Release pipeline (`.github/workflows/release.yml`)

Triggers on tag push matching `v*`. One matrix job per target:

| Target | Runner | Cross-compile? |
|---|---|---|
| `x86_64-unknown-linux-gnu` | `ubuntu-latest` | No |
| `aarch64-unknown-linux-gnu` | `ubuntu-latest` | Yes (via `cross`) |
| `x86_64-apple-darwin` | `macos-14` | No |
| `aarch64-apple-darwin` | `macos-14` | No (native on Apple Silicon runner) |

Steps per matrix entry:
1. Checkout
2. Install Rust toolchain pinned by `rust-toolchain.toml`
3. Install target (`rustup target add <target>`)
4. For `aarch64-unknown-linux-gnu`: install `cross` (`cargo install cross --locked`), then `cross build --release --locked --target <target>`. Other targets: `cargo build --release --locked --target <target>`.
5. Strip the binary (Linux: `strip target/<target>/release/portpool`; macOS: `strip -x ...`).
6. Pack into a tarball named `portpool-<target>.tar.gz` containing just the binary at top level.
7. Generate `portpool-<target>.tar.gz.sha256`.
8. Upload both files as workflow artifacts.

After matrix completes, a single `release` job:
1. Downloads all artifacts.
2. Creates a GitHub Release for the tag using `gh release create $TAG portpool-*.tar.gz portpool-*.tar.gz.sha256 --notes "..."` — the `--notes` comes from a generated notes file (use the `CHANGELOG.md` heading for that version once M5 adds the changelog; until then, default to `"See CHANGELOG.md"`).

Permissions: workflow needs `contents: write` to create releases.

## `install.sh`

POSIX-sh-compatible curl-pipe installer. Lives at repo root.

### Detection logic

```sh
os="$(uname -s)"
arch="$(uname -m)"
case "$os/$arch" in
    Linux/x86_64)   target="x86_64-unknown-linux-gnu"  ;;
    Linux/aarch64)  target="aarch64-unknown-linux-gnu" ;;
    Linux/arm64)    target="aarch64-unknown-linux-gnu" ;;
    Darwin/x86_64)  target="x86_64-apple-darwin"       ;;
    Darwin/arm64)   target="aarch64-apple-darwin"      ;;
    *)              echo "unsupported platform $os/$arch"; exit 1 ;;
esac
```

### Repo identifier

Hardcoded in the script:

```sh
PORTPOOL_REPO="${PORTPOOL_REPO:-rubens-b/portpool}"
```

The env var override lets users install from a fork.

### Resolution

```sh
api="https://api.github.com/repos/${PORTPOOL_REPO}/releases/latest"
tag="$(curl -fsSL "$api" | sed -nE 's/.*"tag_name": *"([^"]+)".*/\1/p' | head -1)"
artifact_url="https://github.com/${PORTPOOL_REPO}/releases/download/${tag}/portpool-${target}.tar.gz"
checksum_url="${artifact_url}.sha256"
```

The script does NOT depend on `jq`. The `sed` extraction works because GitHub's `/releases/latest` response puts the top-level `tag_name` first in the JSON body — `head -1` is **load-bearing correctness**, not a stylistic choice. If a future maintainer rewrites this without `head -1`, the extraction may match `tag_name` fields inside nested `assets[]` or `author{}` objects. Keep the `head -1` and this comment together.

### Download + verify + install

```sh
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL "$artifact_url" -o "$tmp/portpool.tar.gz"
curl -fsSL "$checksum_url" -o "$tmp/portpool.tar.gz.sha256"
# checksum file format: "<hash>  portpool-<target>.tar.gz"
expected="$(awk '{print $1}' "$tmp/portpool.tar.gz.sha256")"
actual="$(shasum -a 256 "$tmp/portpool.tar.gz" | awk '{print $1}')"
[ "$expected" = "$actual" ] || { echo "checksum mismatch"; exit 1; }
tar -xzf "$tmp/portpool.tar.gz" -C "$tmp"
mkdir -p "$HOME/.local/bin"
mv "$tmp/portpool" "$HOME/.local/bin/portpool"
chmod +x "$HOME/.local/bin/portpool"
```

`shasum -a 256` is available on both macOS and Linux. On Linux distros where `shasum` isn't installed, fall back to `sha256sum`:

```sh
if command -v shasum >/dev/null; then
    actual="$(shasum -a 256 ... | awk '{print $1}')"
else
    actual="$(sha256sum ... | awk '{print $1}')"
fi
```

### Install metadata

After successful install, write `~/.local/state/portpool/install.json`:

```sh
mkdir -p "$HOME/.local/state/portpool"
cat > "$HOME/.local/state/portpool/install.json" <<EOF
{
  "schema_version": 1,
  "managed": true,
  "installer": "github-script",
  "repo": "${PORTPOOL_REPO}",
  "version": "${tag}",
  "binary_path": "${HOME}/.local/bin/portpool",
  "installed_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
}
EOF
```

### PATH check

If `$HOME/.local/bin` is not on `PATH`, print a one-line warning telling the user to add it.

### Success output

```
Installed portpool ${tag} to $HOME/.local/bin/portpool
Run 'portpool init' inside a Git repo to get started.
```

## `portpool update` (in `src/update.rs`)

### Public surface

```rust
pub(crate) fn check_and_apply(check_only: bool) -> Result<()>;
```

### Typed schemas (mandatory — NOT `serde_json::Value` indexing)

`src/update.rs` defines two typed structs that serve as the single source of truth for both JSON shapes the module touches:

```rust
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct InstallMetadata {
    /// Schema version (currently 1). Bump when fields change.
    #[serde(default = "default_schema_version")]
    pub(crate) schema_version: u32,
    /// True when this install was produced by the GH installer script.
    pub(crate) managed: bool,
    /// Installer identifier ("github-script" today; reserved for future tap/cargo entries).
    pub(crate) installer: String,
    /// "owner/repo" — used to query the GH Releases API.
    pub(crate) repo: String,
    /// Currently installed release tag (e.g., "v1.0.0").
    pub(crate) version: String,
    /// Absolute path to the binary on disk.
    pub(crate) binary_path: String,
    /// ISO-8601 UTC timestamp.
    pub(crate) installed_at: String,
}

fn default_schema_version() -> u32 { 1 }

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    // `assets` and `body` intentionally omitted — we know asset URLs by convention,
    // and release notes aren't consumed by self-update.
}
```

`InstallMetadata` carries a `schema_version: u32` field so v2 can detect and reject (or migrate) older shapes without ambiguity. `install.sh` writes `"schema_version": 1` explicitly; older receipts written by pre-v1 scripts would be missing the field and default to `1` via `serde`'s `default` attribute.

`GitHubRelease` is the bare-minimum typed deserialization of the `/releases/latest` API response. Unknown fields are silently ignored (default serde behavior). This forces compile-time field-name correctness.

### Algorithm

1. **Load metadata.** Open `~/.local/state/portpool/install.json`. If absent, print the existing "no installer metadata" message and exit 0 (same as today).
2. **Parse metadata.** Extract `repo` and `version` (current). If `managed != true`, print "this install is not managed by portpool's installer" and exit 0.
3. **Query GH API.** GET `https://api.github.com/repos/{repo}/releases/latest`. User-Agent header `portpool/{env!("CARGO_PKG_VERSION")}`. Parse JSON via `serde_json`. Extract `tag_name`.
4. **Compare versions.** If `tag_name == current_version`: print `Already up to date ({version})` and exit 0.
5. **Check-only mode.** If `check_only`: print `Update available: {current} -> {new}` and exit 0.
6. **Resolve target.** Determine the current platform target (build-time constant `TARGET` via `env!("TARGET")` won't work because Cargo doesn't set it; we use `std::env::consts::OS` + `std::env::consts::ARCH` and map to the same target strings used in the release matrix).
7. **Download.** GET `https://github.com/{repo}/releases/download/{tag}/portpool-{target}.tar.gz` to a temp file using `ureq`. Stream to disk; don't buffer in memory.
8. **Verify checksum.** GET the `.sha256` URL. Compute SHA256 of the downloaded tarball using `sha2::Sha256`. Compare. If mismatch: bail.
9. **Extract.** Decompress with `flate2::read::GzDecoder` and `tar::Archive`. Pull the `portpool` entry out to a temp path next to the install destination (same directory, so the atomic rename is on the same filesystem).
10. **Atomic replace.** `std::fs::rename(new_tmp_path, install_dest)`. On Unix this is atomic. Print `Updated portpool: {current} -> {new}`.
11. **Update install.json.** Rewrite the metadata with the new version and current timestamp.

### Dependencies added

| Crate | Purpose | Why this choice |
|---|---|---|
| `ureq = { version = "2", default-features = false, features = ["tls"] }` | Blocking HTTP client | Smallest reasonable; no async runtime needed for a CLI |
| `serde_json = "1"` | Parse GH API response | Standard |
| `sha2 = "0.10"` | SHA256 verification | Standard |
| `flate2 = "1"` | Gzip decompress | Standard |
| `tar = "0.4"` | Tar extract | Standard |

Five new deps. All are small, well-maintained, and pin-stable.

### Error paths

- Network failure → user-friendly `bail!("could not reach api.github.com: {underlying}")`
- 404 / no release → `bail!("no release found for {repo}")`
- Checksum mismatch → `bail!("checksum mismatch — refusing to install. Reported: {expected}, actual: {actual}")`
- Unsupported platform → `bail!("no release artifact for this platform ({os}/{arch})")`
- File-system permission errors on the install destination → propagate via `.with_context`

### `portpool update --check`

Same algorithm, stops after step 5. No side effects.

**Exit codes — note for future scripting:** `update --check` always exits 0 in v1 (whether up-to-date or update-available). A future enhancement could expose machine-readable status via a `--json` flag or a distinct exit code; deferred until a real consumer asks for it.

### Concurrency posture

Two simultaneous `portpool update` invocations are not guarded against in v1. The atomic `fs::rename` makes the binary-replace race-free, but the `install.json` rewrite is not file-locked, so two concurrent successful updates could produce a metadata file that reflects whichever writer finished last. This is an acceptable v1 tradeoff (no realistic user runs two updates in parallel); v2 may add an exclusive file lock on `install.json`.

## README updates

Replace:

```bash
curl -fsSL https://portpool.dev/install | bash
```

with:

```bash
curl -fsSL https://raw.githubusercontent.com/rubens-b/portpool/main/install.sh | bash
```

Add a "macOS Gatekeeper" subsection after the install snippet:

> macOS may quarantine the downloaded binary on first run with a "developer cannot be verified" prompt. To clear it, run `xattr -d com.apple.quarantine ~/.local/bin/portpool` once. The binary is not yet code-signed; signing is planned for v2.

Add a "Windows" subsection:

> Windows is built in CI but does not yet ship an installer. Use `cargo install --path .` from a checkout to build locally.

## Test plan

- **Existing test stays valid:** `update_check_without_install_metadata_says_not_wired` still passes because `update::check_and_apply` early-returns when `install.json` is missing.
- **New test:** `update_check_with_metadata_pointing_at_nonexistent_repo_errors` — write a fake `install.json` pointing at `nonexistent-user/nonexistent-repo`, run `portpool update --check`, assert exit code != 0 with a clear error. This verifies the API-error path without hitting a real release.
- **install.sh shellcheck** — add a `shellcheck install.sh` step to the existing CI workflow `.github/workflows/build.yml` to catch syntax issues.
- **No integration test that actually downloads from GitHub** — that would require live network and a real release tag, which we don't have yet.

## Acceptance Criteria

- `cargo build` passes with the 5 new deps
- `cargo clippy --locked --all-targets --all-features -- -D warnings` passes
- `cargo fmt --all -- --check` passes
- `cargo test --locked --all-targets --all-features -- --test-threads=1` passes (49 tests: existing 48 + 1 new)
- `shellcheck install.sh` passes
- `.github/workflows/release.yml` validates as YAML and references the four target strings exactly
- `portpool update --check` (with no install.json) prints the existing "no installer metadata" message
- `portpool update --check` (with a fake install.json pointing at a nonexistent repo) exits with a clear error
- README.md curl line points at `raw.githubusercontent.com/rubens-b/portpool/main/install.sh`
- `TODO.md` is empty (or contains only entries unrelated to v1 — currently both entries are M3+M4 scoped, so after M3 closed entry #1 and M4 closes entry #2, the file should be empty or removed)

## Validator Findings (deferred)

| Severity | Lens | Location | Recommendation | Why deferred |
|---|---|---|---|---|
| P2-structural | SoC | `update.rs` | If self-update grows (rollback, multi-channel, signing), split into `update/{api,download,apply}.rs`. | Not needed for the v1 surface; revisit if M5+ needs grow it. |
| P3 | Security | binary distribution | Code-signing (notarization on macOS, Authenticode on Windows). | Deferred to v2 — requires Apple Developer + DigiCert accounts. |
| P3 | Reliability | self-update | Backup the current binary before rename-over, restore on failure. | The atomic rename is itself the rollback boundary on Unix; cross-filesystem rename failures already short-circuit before destroying the old binary. Worth revisiting if reports come in. |
