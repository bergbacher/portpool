# M4 — Distribution and self-update Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development.

**Goal:** Ship `install.sh`, `.github/workflows/release.yml`, and the real `portpool update` implementation.

**Architecture:** Four sequential tasks. Task 1 sets up the dependencies and the typed schemas (so the planner's contract with the implementer is enforced by `serde`). Task 2 writes the update logic against those schemas. Task 3 writes the two CI/shell artifacts. Task 4 closes loops (README, TODO, tests, shellcheck CI step, architecture.md row, final acceptance).

**Tech Stack:** Rust 1.95, ureq 2 (blocking HTTP), serde_json 1, sha2 0.10, flate2 1, tar 0.4, POSIX sh, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-05-17-m4-distribution-design.md`

---

## Universal verification block

```
cargo fmt --all
cargo build
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
cargo test --locked --all-targets --all-features -- --test-threads=1
```

All must exit 0.

---

## Task 1: Dependencies, typed schemas, and `update.rs` skeleton

**Files:**
- Modify: `Cargo.toml`
- Create: `src/update.rs`
- Modify: `src/main.rs` (add `mod update;`)
- Modify: `src/commands/update.rs` (delegate to the stub)

- [ ] **1.1** Add to `Cargo.toml` `[dependencies]`:

```toml
ureq = { version = "2", default-features = false, features = ["tls"] }
serde_json = "1"
sha2 = "0.10"
flate2 = "1"
tar = "0.4"
```

- [ ] **1.2** Create `src/update.rs` with the typed structs and a stub `check_and_apply`:

```rust
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct InstallMetadata {
    #[serde(default = "default_schema_version")]
    pub(crate) schema_version: u32,
    pub(crate) managed: bool,
    pub(crate) installer: String,
    pub(crate) repo: String,
    pub(crate) version: String,
    pub(crate) binary_path: String,
    pub(crate) installed_at: String,
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
}

pub(crate) fn check_and_apply(check_only: bool) -> Result<()> {
    let metadata_path = crate::lease::state_dir()?.join("install.json");
    if !metadata_path.exists() {
        println!(
            "No Portpool installer metadata found at {}",
            metadata_path.display()
        );
        println!(
            "This build cannot self-update yet. Reinstall from the release installer when available."
        );
        return Ok(());
    }

    let _ = (check_only, metadata_path); // wired in Task 2

    // Implemented in Task 2
    bail!("self-update not yet wired in this build (Task 2 of M4)")
}
```

The struct definitions are the load-bearing piece; the function body is intentionally a stub that fails loudly so the integration test catches premature execution.

- [ ] **1.3** In `src/main.rs`, add `mod update;` after the other top-level module declarations.

- [ ] **1.4** In `src/commands/update.rs`, replace the placeholder body with:

```rust
use anyhow::Result;
use crate::update;

pub(crate) fn cmd_update(check: bool) -> Result<()> {
    update::check_and_apply(check)
}
```

(Delete the existing `state_dir`/`install.json` placeholder logic — it now lives in `update.rs`.)

- [ ] **1.5** **VERIFY**. The existing `update_check_without_install_metadata_says_not_wired` integration test must still pass (the no-metadata branch in the stub hits the same println as before).

- [ ] **1.6** Commit: `chore(m4): add update deps and typed schemas`

---

## Task 2: Real `update::check_and_apply` implementation

**Files:**
- Modify: `src/update.rs`

- [ ] **2.1** Replace the stub body of `check_and_apply` with the full implementation. Use the algorithm steps from the spec verbatim:

```rust
pub(crate) fn check_and_apply(check_only: bool) -> Result<()> {
    let metadata_path = crate::lease::state_dir()?.join("install.json");
    if !metadata_path.exists() {
        println!(
            "No Portpool installer metadata found at {}",
            metadata_path.display()
        );
        println!(
            "This build cannot self-update yet. Reinstall from the release installer when available."
        );
        return Ok(());
    }

    let raw = fs::read_to_string(&metadata_path)
        .with_context(|| format!("could not read {}", metadata_path.display()))?;
    let meta: InstallMetadata = serde_json::from_str(&raw)
        .with_context(|| format!("could not parse {}", metadata_path.display()))?;

    if !meta.managed {
        println!("This install is not managed by portpool's installer; use your package manager to update.");
        return Ok(());
    }

    let api_url = format!("https://api.github.com/repos/{}/releases/latest", meta.repo);
    let release: GitHubRelease = ureq::get(&api_url)
        .set("User-Agent", &format!("portpool/{}", env!("CARGO_PKG_VERSION")))
        .call()
        .with_context(|| format!("could not reach {}", api_url))?
        .into_json()
        .with_context(|| "could not parse GitHub release JSON")?;

    if release.tag_name == meta.version {
        println!("Already up to date ({})", meta.version);
        return Ok(());
    }

    if check_only {
        println!("Update available: {} -> {}", meta.version, release.tag_name);
        return Ok(());
    }

    let target = current_target()?;
    let artifact_url = format!(
        "https://github.com/{}/releases/download/{}/portpool-{}.tar.gz",
        meta.repo, release.tag_name, target
    );
    let checksum_url = format!("{}.sha256", artifact_url);

    let tmpdir = tempfile::tempdir().with_context(|| "could not create tempdir for update")?;
    let tarball = tmpdir.path().join("portpool.tar.gz");
    download_to(&artifact_url, &tarball)?;

    let mut checksum_resp = ureq::get(&checksum_url)
        .set("User-Agent", &format!("portpool/{}", env!("CARGO_PKG_VERSION")))
        .call()
        .with_context(|| format!("could not fetch {}", checksum_url))?;
    let mut checksum_text = String::new();
    checksum_resp.into_reader().read_to_string(&mut checksum_text)
        .with_context(|| "could not read checksum body")?;
    let expected = checksum_text
        .split_whitespace()
        .next()
        .ok_or_else(|| anyhow::anyhow!("checksum file is empty"))?;

    let actual = sha256_hex(&tarball)?;
    if !expected.eq_ignore_ascii_case(&actual) {
        bail!(
            "checksum mismatch — refusing to install. expected {}, got {}",
            expected,
            actual
        );
    }

    extract_portpool(&tarball, tmpdir.path())?;
    let staged = tmpdir.path().join("portpool");

    // Stage the binary next to the destination so the rename is on the same filesystem.
    let dest = PathBuf::from(&meta.binary_path);
    let dest_dir = dest
        .parent()
        .ok_or_else(|| anyhow::anyhow!("binary_path has no parent: {}", meta.binary_path))?;
    let near_dest = dest_dir.join(".portpool.new");
    fs::copy(&staged, &near_dest)
        .with_context(|| format!("could not stage new binary at {}", near_dest.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&near_dest)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&near_dest, perms)?;
    }
    fs::rename(&near_dest, &dest)
        .with_context(|| format!("could not atomically replace {}", dest.display()))?;

    let new_meta = InstallMetadata {
        schema_version: 1,
        managed: true,
        installer: meta.installer,
        repo: meta.repo,
        version: release.tag_name.clone(),
        binary_path: meta.binary_path,
        installed_at: now_iso8601(),
    };
    let serialized = serde_json::to_string_pretty(&new_meta)
        .with_context(|| "could not serialize updated install metadata")?;
    fs::write(&metadata_path, serialized)
        .with_context(|| format!("could not write {}", metadata_path.display()))?;

    println!("Updated portpool: {} -> {}", meta.version, release.tag_name);
    Ok(())
}

fn current_target() -> Result<&'static str> {
    let target = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        (os, arch) => bail!("no release artifact for this platform ({}/{})", os, arch),
    };
    Ok(target)
}

fn download_to(url: &str, dest: &std::path::Path) -> Result<()> {
    let resp = ureq::get(url)
        .set("User-Agent", &format!("portpool/{}", env!("CARGO_PKG_VERSION")))
        .call()
        .with_context(|| format!("could not fetch {}", url))?;
    let mut reader = resp.into_reader();
    let mut file = fs::File::create(dest)
        .with_context(|| format!("could not create {}", dest.display()))?;
    std::io::copy(&mut reader, &mut file)
        .with_context(|| format!("could not stream {} to disk", url))?;
    Ok(())
}

fn sha256_hex(path: &std::path::Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path)
        .with_context(|| format!("could not open {} for hashing", path.display()))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)
        .with_context(|| format!("could not read {} for hashing", path.display()))?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn extract_portpool(tarball: &std::path::Path, into: &std::path::Path) -> Result<()> {
    use flate2::read::GzDecoder;
    let file = fs::File::open(tarball)
        .with_context(|| format!("could not open {}", tarball.display()))?;
    let gz = GzDecoder::new(file);
    let mut archive = tar::Archive::new(gz);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_path_buf();
        if path.file_name().and_then(|s| s.to_str()) == Some("portpool") {
            entry.unpack(into.join("portpool"))
                .with_context(|| "could not unpack portpool from tarball")?;
            return Ok(());
        }
    }
    bail!("portpool binary not found in tarball")
}

fn now_iso8601() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    // We don't pull chrono; format as Unix seconds with a Z suffix as a poor-man's UTC marker.
    // install.sh writes proper ISO-8601 via `date -u`; for the Rust-side rewrite we accept a
    // less precise format for now. install.json round-trips fine either way.
    format!("{}Z", now)
}
```

Add to the top of the file:

```rust
use std::io::Read; // for read_to_string on into_reader()
```

`tempfile` is already a dev-dep from M2; we need it as a runtime dep here. Move it into `[dependencies]` (Task 2.2).

- [ ] **2.2** In `Cargo.toml`, move `tempfile = "3"` from `[dev-dependencies]` to `[dependencies]`. Leave it duplicated only if needed (it's not — once in `[dependencies]`, it's available to tests too).

- [ ] **2.3** **VERIFY**. Existing tests still pass (the no-metadata branch is unchanged; the new code only kicks in when `install.json` exists, which no test creates yet).

- [ ] **2.4** Commit: `feat(m4): self-update against GitHub Releases`

---

## Task 3: install.sh and release workflow

**Files:**
- Create: `install.sh` at repo root
- Create: `.github/workflows/release.yml`

- [ ] **3.1** Create `install.sh`:

```sh
#!/usr/bin/env sh
# Portpool installer. Downloads the latest release tarball for the
# current platform from GitHub, verifies its SHA256, installs the
# binary to ~/.local/bin/portpool, and writes install metadata to
# ~/.local/state/portpool/install.json.
#
# Usage:
#     curl -fsSL https://raw.githubusercontent.com/rubens-b/portpool/main/install.sh | sh
# Or with a fork:
#     PORTPOOL_REPO=other-owner/portpool curl ... | sh

set -eu

PORTPOOL_REPO="${PORTPOOL_REPO:-rubens-b/portpool}"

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
```

- [ ] **3.2** Make it executable: `chmod +x install.sh`.

- [ ] **3.3** Verify with `shellcheck install.sh`. If shellcheck is not installed locally, skip; CI will catch it (Task 4.4).

- [ ] **3.4** Create `.github/workflows/release.yml`:

```yaml
name: Release

on:
  push:
    tags: ['v*']
  workflow_dispatch:

permissions:
  contents: write

env:
  CARGO_TERM_COLOR: always

jobs:
  build:
    name: Build (${{ matrix.target }})
    strategy:
      fail-fast: false
      matrix:
        include:
          - target: x86_64-unknown-linux-gnu
            os: ubuntu-latest
            cross: false
          - target: aarch64-unknown-linux-gnu
            os: ubuntu-latest
            cross: true
          - target: x86_64-apple-darwin
            os: macos-14
            cross: false
          - target: aarch64-apple-darwin
            os: macos-14
            cross: false
    runs-on: ${{ matrix.os }}
    steps:
      - name: Checkout
        uses: actions/checkout@v4

      - name: Install Rust toolchain
        run: |
          rustup show
          rustup target add ${{ matrix.target }}

      - name: Install cross (Linux aarch64 only)
        if: matrix.cross
        run: cargo install cross --locked

      - name: Build
        run: |
          if [ "${{ matrix.cross }}" = "true" ]; then
            cross build --release --locked --target ${{ matrix.target }}
          else
            cargo build --release --locked --target ${{ matrix.target }}
          fi

      - name: Strip
        run: |
          binary="target/${{ matrix.target }}/release/portpool"
          if [ "${{ runner.os }}" = "macOS" ]; then
            strip -x "$binary"
          else
            strip "$binary" || true
          fi

      - name: Package
        run: |
          binary="target/${{ matrix.target }}/release/portpool"
          archive="portpool-${{ matrix.target }}.tar.gz"
          tar -czf "$archive" -C "$(dirname "$binary")" portpool
          if command -v shasum >/dev/null; then
            shasum -a 256 "$archive" > "${archive}.sha256"
          else
            sha256sum "$archive" > "${archive}.sha256"
          fi

      - name: Upload artifact
        uses: actions/upload-artifact@v4
        with:
          name: portpool-${{ matrix.target }}
          path: |
            portpool-${{ matrix.target }}.tar.gz
            portpool-${{ matrix.target }}.tar.gz.sha256

  release:
    name: Publish release
    needs: build
    runs-on: ubuntu-latest
    steps:
      - name: Checkout
        uses: actions/checkout@v4

      - name: Download artifacts
        uses: actions/download-artifact@v4
        with:
          path: artifacts
          merge-multiple: true

      - name: Create release
        env:
          GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}
        run: |
          tag="${GITHUB_REF#refs/tags/}"
          notes=""
          if [ -f CHANGELOG.md ]; then
            notes="See CHANGELOG.md"
          fi
          gh release create "$tag" \
            artifacts/portpool-*.tar.gz \
            artifacts/portpool-*.tar.gz.sha256 \
            --title "$tag" \
            --notes "$notes"
```

- [ ] **3.5** **VERIFY**. Run `cargo build --release` locally (the workflow itself only runs on tag-push). Confirm the binary still compiles and the project's CI workflow (build.yml) isn't broken — they're independent.

- [ ] **3.6** Commit: `feat(m4): install.sh and release workflow`

---

## Task 4: README, docs, tests, shellcheck CI, and final acceptance

**Files:**
- Modify: `README.md`
- Modify: `TODO.md`
- Modify: `docs/architecture.md`
- Modify: `tests/lifecycle.rs`
- Modify: `.github/workflows/build.yml`

- [ ] **4.1** In `README.md`, replace the placeholder curl-pipe line. Find:

```bash
curl -fsSL https://portpool.dev/install | bash
```

Replace with:

```bash
curl -fsSL https://raw.githubusercontent.com/rubens-b/portpool/main/install.sh | sh
```

After the install snippet, add a "macOS Gatekeeper" subsection:

```markdown
### macOS quarantine

macOS may quarantine the downloaded binary on first run with a "developer cannot be verified" prompt. Clear it once:

\`\`\`bash
xattr -d com.apple.quarantine ~/.local/bin/portpool
\`\`\`

The binary is not yet code-signed; signing is planned for v2.
```

And a "Windows" subsection:

```markdown
### Windows

Windows is built in CI but does not ship an installer. From a checkout:

\`\`\`powershell
cargo install --path .
\`\`\`
```

- [ ] **4.2** Open `TODO.md`. Delete its sole remaining entry (the installer item). If the file becomes empty, delete the file: `git rm TODO.md`.

- [ ] **4.3** In `docs/architecture.md`, find the Module Map table and add a row for the new module:

```markdown
| `src/update.rs` | Self-update against GitHub Releases | `InstallMetadata`, `check_and_apply` |
```

Place it alphabetically with the other rows.

- [ ] **4.4** In `.github/workflows/build.yml`, add a shellcheck step under the `check` job. Locate the existing format/clippy/test steps and add (BEFORE the test step):

```yaml
      - name: Install shellcheck
        run: sudo apt-get update && sudo apt-get install -y shellcheck

      - name: Shellcheck
        run: shellcheck install.sh
```

This runs only on the Linux check job, which is enough — shellcheck is platform-independent.

- [ ] **4.5** Append to `tests/lifecycle.rs`:

```rust
#[test]
fn update_check_with_metadata_pointing_at_nonexistent_repo_errors() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    // Write a fake install.json under the isolated $HOME.
    let state_dir = home_tmp.path().join(".local").join("state").join("portpool");
    fs::create_dir_all(&state_dir).unwrap();
    let install_json = state_dir.join("install.json");
    fs::write(
        &install_json,
        r#"{
            "schema_version": 1,
            "managed": true,
            "installer": "github-script",
            "repo": "definitely-not-a-real-owner/definitely-not-a-real-repo-12345",
            "version": "v0.0.0",
            "binary_path": "/tmp/portpool",
            "installed_at": "2026-05-17T00:00:00Z"
        }"#,
    )
    .unwrap();

    portpool(&repo, home_tmp.path())
        .args(["update", "--check"])
        .assert()
        .failure();
}
```

This test exercises the metadata-load + API-call path without depending on a real release.

- [ ] **4.6** **VERIFY** the full block. Expected test count: 48 + 1 = 49. The new test will hit the network (api.github.com) — that's intentional. If running offline, it'll fail; if running on CI or with internet, it'll succeed (the 404 from GitHub triggers the failure assertion).

- [ ] **4.7** Acceptance greps:

```bash
grep -n "https://portpool.dev" README.md            # expected: empty
grep -n "https://raw.githubusercontent.com" README.md   # expected: one line
test ! -e TODO.md || cat TODO.md                    # expected: file gone OR empty
shellcheck install.sh                                # expected: exit 0 (skip if shellcheck not installed locally)
```

- [ ] **4.8** Commit: `docs(m4): README install, architecture row, shellcheck CI, update test`

---

## Self-Review

**Spec coverage:**

| Spec item | Task |
|---|---|
| 5 new deps | Task 1.1 |
| `InstallMetadata` + `GitHubRelease` typed structs | Task 1.2 |
| Stub `check_and_apply` (no-metadata branch) | Task 1.2 |
| Full `check_and_apply` (API + checksum + extract + replace) | Task 2.1 |
| `install.sh` | Task 3.1 |
| `release.yml` | Task 3.4 |
| README updates (curl + Gatekeeper + Windows) | Task 4.1 |
| TODO.md cleanup | Task 4.2 |
| architecture.md Module Map row | Task 4.3 |
| shellcheck CI step | Task 4.4 |
| `update_check_with_metadata_pointing_at_nonexistent_repo_errors` | Task 4.5 |
| Final acceptance greps | Task 4.7 |

**Placeholder scan:** Every Rust function body and shell block is complete; no "TODO" markers.

**Type consistency:** `InstallMetadata` field names match exactly in spec, Rust struct, and install.sh JSON literal. `GitHubRelease.tag_name` is the only field used.

---

Per the extended-superpowers-workflow override, execute via subagent-driven-development.
