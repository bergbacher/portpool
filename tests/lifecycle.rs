use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use tempfile::tempdir;

fn portpool(repo: &std::path::Path, home: &std::path::Path) -> Command {
    let mut cmd = Command::cargo_bin("portpool").expect("binary should build");
    cmd.current_dir(repo)
        .env("HOME", home)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null");
    cmd
}

fn init_repo(repo: &std::path::Path) {
    std::process::Command::new("git")
        .arg("init")
        .arg("-q")
        .current_dir(repo)
        .status()
        .unwrap();
    std::process::Command::new("git")
        .args(["config", "user.email", "t@example.invalid"])
        .current_dir(repo)
        .status()
        .unwrap();
    std::process::Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(repo)
        .status()
        .unwrap();
    std::process::Command::new("git")
        .args([
            "remote",
            "add",
            "origin",
            "https://example.invalid/test.git",
        ])
        .current_dir(repo)
        .status()
        .unwrap();
}

#[test]
fn lifecycle_init_setup_release_clean() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .arg("init")
        .assert()
        .success();
    assert!(repo.join(".ports.yml").exists());

    fs::write(
        repo.join(".ports.yml"),
        include_str!("fixtures/three-services.yml"),
    )
    .unwrap();

    portpool(&repo, home_tmp.path())
        .arg("setup")
        .assert()
        .success();
    let env_text = fs::read_to_string(repo.join(".portpool.env")).unwrap();
    assert!(env_text.contains("PORT="));
    assert!(env_text.contains("API_PORT="));
    assert!(env_text.contains("POSTGRES_PORT="));
    assert!(env_text.contains("COMPOSE_PROJECT_NAME="));

    portpool(&repo, home_tmp.path())
        .arg("status")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("web")
                .and(predicate::str::contains("api"))
                .and(predicate::str::contains("postgres")),
        );

    portpool(&repo, home_tmp.path())
        .arg("release")
        .assert()
        .success()
        .stdout(predicate::str::contains("Released 3 lease(s)"));

    portpool(&repo, home_tmp.path())
        .arg("clean")
        .assert()
        .success();
}

#[test]
fn init_twice_errors_second_time() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .arg("init")
        .assert()
        .success();
    portpool(&repo, home_tmp.path())
        .arg("init")
        .assert()
        .failure()
        .stderr(predicate::str::contains("already exists"));
}

#[test]
fn update_check_without_install_metadata_says_not_wired() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .args(["update", "--check"])
        .assert()
        .success()
        .stdout(predicate::str::contains("No Portpool installer metadata"));
}

#[test]
fn setup_after_service_rename_creates_lease_for_new_name() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .arg("init")
        .assert()
        .success();
    fs::write(
        repo.join(".ports.yml"),
        include_str!("fixtures/three-services.yml"),
    )
    .unwrap();
    portpool(&repo, home_tmp.path())
        .arg("setup")
        .assert()
        .success();

    // Rename `api` to `gateway` in .ports.yml
    let original = fs::read_to_string(repo.join(".ports.yml")).unwrap();
    let renamed = original
        .replace("  api:", "  gateway:")
        .replace("API_PORT", "GATEWAY_PORT");
    fs::write(repo.join(".ports.yml"), renamed).unwrap();

    portpool(&repo, home_tmp.path())
        .arg("setup")
        .assert()
        .success();
    let env_text = fs::read_to_string(repo.join(".portpool.env")).unwrap();
    assert!(
        env_text.contains("GATEWAY_PORT="),
        "expected GATEWAY_PORT in env:\n{env_text}"
    );
}

#[test]
fn forget_explicit_name_yes_removes_leases() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .arg("init")
        .assert()
        .success();
    fs::write(
        repo.join(".ports.yml"),
        include_str!("fixtures/three-services.yml"),
    )
    .unwrap();
    portpool(&repo, home_tmp.path())
        .arg("setup")
        .assert()
        .success();

    portpool(&repo, home_tmp.path())
        .args(["forget", "portpool-test", "--yes"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Forgot 3 lease(s) for portpool-test",
        ));

    portpool(&repo, home_tmp.path())
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("No leases found"));
}

#[test]
fn forget_unknown_name_errors() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .arg("init")
        .assert()
        .success();
    fs::write(
        repo.join(".ports.yml"),
        include_str!("fixtures/three-services.yml"),
    )
    .unwrap();
    portpool(&repo, home_tmp.path())
        .arg("setup")
        .assert()
        .success();

    portpool(&repo, home_tmp.path())
        .args(["forget", "does-not-exist", "--yes"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "no worktree found with name 'does-not-exist'",
        ));
}

#[test]
fn kill_yes_with_no_targets_exits_clean() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    portpool(&repo, home_tmp.path())
        .arg("init")
        .assert()
        .success();

    portpool(&repo, home_tmp.path())
        .args(["kill", "--yes"])
        .assert()
        .success();
}

#[test]
fn update_check_with_metadata_pointing_at_nonexistent_repo_errors() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    // Write a fake install.json under the isolated $HOME.
    let state_dir = home_tmp
        .path()
        .join(".local")
        .join("state")
        .join("portpool");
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

#[test]
fn uninstall_yes_with_no_metadata_removes_only_state_dir() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    // Seed a state dir (no install.json — simulating an unmanaged install).
    fs::write(
        repo.join(".ports.yml"),
        include_str!("fixtures/three-services.yml"),
    )
    .unwrap();
    portpool(&repo, home_tmp.path())
        .arg("setup")
        .assert()
        .success();
    let state_dir = home_tmp
        .path()
        .join(".local")
        .join("state")
        .join("portpool");
    assert!(state_dir.exists());

    portpool(&repo, home_tmp.path())
        .args(["uninstall", "--yes"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Removed"));
    assert!(!state_dir.exists(), "state dir should be gone");
}

#[test]
fn uninstall_yes_with_managed_metadata_removes_binary_too() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    // Pretend a managed install put the binary in a known place under $HOME.
    let fake_bin_dir = home_tmp.path().join(".local").join("bin");
    fs::create_dir_all(&fake_bin_dir).unwrap();
    let fake_bin = fake_bin_dir.join("portpool");
    fs::write(
        &fake_bin,
        b"#!/bin/sh
echo fake
",
    )
    .unwrap();
    assert!(fake_bin.exists());

    let state_dir = home_tmp
        .path()
        .join(".local")
        .join("state")
        .join("portpool");
    fs::create_dir_all(&state_dir).unwrap();
    let install_json = state_dir.join("install.json");
    let metadata = format!(
        r#"{{
            "schema_version": 1,
            "managed": true,
            "installer": "github-script",
            "repo": "bergbacher/portpool",
            "version": "v1.0.0",
            "binary_path": "{}",
            "installed_at": "2026-05-17T00:00:00Z"
        }}"#,
        fake_bin.display()
    );
    fs::write(&install_json, metadata).unwrap();

    portpool(&repo, home_tmp.path())
        .args(["uninstall", "--yes"])
        .assert()
        .success();
    assert!(!fake_bin.exists(), "fake binary should be removed");
    assert!(!state_dir.exists(), "state dir should be gone");
}

#[test]
fn uninstall_yes_unmanaged_leaves_binary_alone() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    let fake_bin_dir = home_tmp.path().join(".local").join("bin");
    fs::create_dir_all(&fake_bin_dir).unwrap();
    let fake_bin = fake_bin_dir.join("portpool");
    fs::write(
        &fake_bin,
        b"#!/bin/sh
echo fake
",
    )
    .unwrap();

    let state_dir = home_tmp
        .path()
        .join(".local")
        .join("state")
        .join("portpool");
    fs::create_dir_all(&state_dir).unwrap();
    let install_json = state_dir.join("install.json");
    let metadata = format!(
        r#"{{
            "schema_version": 1,
            "managed": false,
            "installer": "homebrew",
            "repo": "bergbacher/portpool",
            "version": "v1.0.0",
            "binary_path": "{}",
            "installed_at": "2026-05-17T00:00:00Z"
        }}"#,
        fake_bin.display()
    );
    fs::write(&install_json, metadata).unwrap();

    portpool(&repo, home_tmp.path())
        .args(["uninstall", "--yes"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("managed=false")
                .or(predicate::str::contains("Use your package manager")),
        );
    assert!(
        fake_bin.exists(),
        "binary should NOT be removed (unmanaged install)"
    );
    assert!(!state_dir.exists(), "state dir should still be cleaned");
}

#[test]
fn lifecycle_setup_with_computed_env_writes_resolved_values() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    fs::write(
        repo.join(".ports.yml"),
        include_str!("fixtures/computed-env.yml"),
    )
    .unwrap();

    portpool(&repo, home_tmp.path())
        .arg("setup")
        .assert()
        .success();

    let env_text = fs::read_to_string(repo.join(".portpool.env")).unwrap();

    // Port vars and CPN present (positions not asserted).
    assert!(env_text.contains("PORT="), "missing PORT=:\n{env_text}");
    assert!(
        env_text.contains("POSTGRES_PORT="),
        "missing POSTGRES_PORT=:\n{env_text}"
    );
    assert!(
        env_text.contains("COMPOSE_PROJECT_NAME="),
        "missing CPN=:\n{env_text}"
    );

    // Computed vars present and resolved.
    let lines: Vec<&str> = env_text.lines().collect();
    let app_url_line = lines
        .iter()
        .find(|l| l.starts_with("APP_URL="))
        .expect("APP_URL missing");
    let port_line = lines
        .iter()
        .find(|l| l.starts_with("PORT="))
        .expect("PORT missing");
    let port_value = port_line.trim_start_matches("PORT=");
    assert_eq!(
        *app_url_line,
        format!("APP_URL=http://localhost:{port_value}")
    );

    let db_url_line = lines
        .iter()
        .find(|l| l.starts_with("DATABASE_URL="))
        .expect("DATABASE_URL missing");
    let pg_line = lines
        .iter()
        .find(|l| l.starts_with("POSTGRES_PORT="))
        .expect("POSTGRES_PORT missing");
    let pg_value = pg_line.trim_start_matches("POSTGRES_PORT=");
    assert_eq!(
        *db_url_line,
        format!("DATABASE_URL=postgresql://localhost:{pg_value}/dev")
    );

    let project_line = lines
        .iter()
        .find(|l| l.starts_with("PROJECT="))
        .expect("PROJECT missing");
    let cpn_line = lines
        .iter()
        .find(|l| l.starts_with("COMPOSE_PROJECT_NAME="))
        .expect("CPN missing");
    let cpn_value = cpn_line.trim_start_matches("COMPOSE_PROJECT_NAME=");
    assert_eq!(*project_line, format!("PROJECT={cpn_value}"));

    // Ordering invariant: every computed var comes after CPN.
    let cpn_idx = lines
        .iter()
        .position(|l| l.starts_with("COMPOSE_PROJECT_NAME="))
        .unwrap();
    for name in ["APP_URL=", "DATABASE_URL=", "PROJECT="] {
        let idx = lines.iter().position(|l| l.starts_with(name)).unwrap();
        assert!(
            idx > cpn_idx,
            "{name} should come after COMPOSE_PROJECT_NAME=:\n{env_text}"
        );
    }

    // Computed vars among themselves are alphabetical by key.
    let comp_positions: Vec<usize> = ["APP_URL=", "DATABASE_URL=", "PROJECT="]
        .iter()
        .map(|n| lines.iter().position(|l| l.starts_with(n)).unwrap())
        .collect();
    assert_eq!(
        comp_positions,
        {
            let mut sorted = comp_positions.clone();
            sorted.sort();
            sorted
        },
        "computed vars not in alphabetical order:\n{env_text}"
    );
}

#[test]
fn changelog_without_install_metadata_and_no_env_bails() {
    let repo_tmp = tempdir().unwrap();
    let home_tmp = tempdir().unwrap();
    let repo = repo_tmp.path().join("portpool-test");
    fs::create_dir(&repo).unwrap();
    init_repo(&repo);

    // Run with $HOME pointed at an empty temp dir (no install.json) and an
    // empty PORTPOOL_REPO that explicitly cancels the default fallback.
    portpool(&repo, home_tmp.path())
        .env("PORTPOOL_REPO", "")
        .arg("changelog")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "could not determine installed version",
        ));
}
