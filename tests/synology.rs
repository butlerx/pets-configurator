#![cfg(target_os = "linux")]

use std::{
    fmt::Write,
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};
use tempfile::{TempDir, tempdir};

struct Fixture {
    root: TempDir,
}

impl Fixture {
    fn new() -> Self {
        for binary in ["/opt/bin/opkg", "/usr/syno/bin/synopkg"] {
            assert!(
                !Path::new(binary).exists(),
                "refusing to run Synology fixtures: canonical package manager {binary} exists and could bypass fixture PATH"
            );
        }
        let fixture = Self {
            root: tempdir().unwrap(),
        };
        for dir in ["bin", "pets", "home", "opkg", "synopkg"] {
            fs::create_dir(fixture.root.path().join(dir)).unwrap();
        }
        fixture.script(
            "sudo",
            r#"#!/bin/sh
: "${FIXTURE:?FIXTURE must be set}"
executable=$(command -v "$1") || exit 1
if [ "$executable" != "$FIXTURE/bin/${executable##*/}" ] ||
   [ ! -f "$executable" ] || [ ! -x "$executable" ] || [ -L "$executable" ]; then
  echo "fixture sudo refuses non-fixture executable: $1" >&2
  exit 1
fi
shift
# Simulate sudo replacing PATH after resolving the allowed fixture executable.
PATH=/nonexistent
export PATH
exec "$executable" "$@"
"#,
        );
        fixture.script(
            "opkg",
            r#"#!/bin/sh
case "$1" in
  --version) echo 'opkg 0.6'; exit 0 ;;
  info)
    [ "$FAIL_QUERY" != opkg ] || { echo 'permission denied' >&2; exit 1; }
    count=0
    [ ! -f "$FIXTURE/info-count" ] || read -r count < "$FIXTURE/info-count"
    count=$((count + 1))
    echo "$count" > "$FIXTURE/info-count"
    [ "$FAIL_QUERY" != second-info ] || [ "$count" -lt 2 ] || { echo 'second query failed' >&2; exit 1; }
    [ "$2" != unknown ] || exit 0
    printf 'Package: %s\nVersion: 1.0\n\n' "$2"
    ;;
  status)
    [ "$FAIL_QUERY" != status ] || { echo 'cannot read status' >&2; exit 1; }
    if [ -f "$FIXTURE/opkg/$2" ]; then
      printf 'Package: %s\nStatus: install user installed\n\n' "$2"
    else
      printf 'Package: %s-extra\nStatus: install ok installed\n\n' "$2"
    fi
    ;;
  install)
    [ "$FAIL_INSTALL" != opkg ] || exit 3
    echo "opkg $*" >> "$FIXTURE/operations"
    shift
    for package do : > "$FIXTURE/opkg/$package"; done
    ;;
  *) exit 2 ;;
esac
"#,
        );
        fixture.script(
            "synopkg",
            r#"#!/bin/sh
case "$1 $2" in
  'list --name')
    [ "$FAIL_QUERY" != synopkg ] || { echo 'cannot list packages' >&2; exit 1; }
    echo GitServer
    for package in "$FIXTURE/synopkg/"*; do
      [ ! -f "$package" ] || printf '%s\n' "${package##*/}"
    done
    ;;
  'install_from_server '*)
    [ "$#" = 2 ] || exit 2
    [ "$FAIL_INSTALL" != synopkg ] || exit 3
    echo "synopkg $*" >> "$FIXTURE/operations"
    : > "$FIXTURE/synopkg/$2"
    ;;
  'status '*) echo '{"status":"stop"}'; exit 17 ;;
  *) exit 2 ;;
esac
"#,
        );
        fixture
    }

    fn script(&self, name: &str, content: &str) {
        let path = self.root.path().join("bin").join(name);
        fs::write(&path, content).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn config(&self, packages: &[&str]) {
        let mut content = format!(
            "# pets: destfile={}\n",
            self.root.path().join("deployed").display()
        );
        for package in packages {
            writeln!(content, "# pets: package={package}").unwrap();
        }
        content.push_str("managed config\n");
        fs::write(self.root.path().join("pets/config"), content).unwrap();
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pets"));
        command
            .arg("--conf-dir")
            .arg(self.root.path().join("pets"))
            .env("FIXTURE", self.root.path())
            .env("PATH", self.root.path().join("bin"))
            .env("HOME", self.root.path().join("home"))
            .env("PETS_LOCK_FILE", self.root.path().join("pets.lock"))
            .env_remove("FAIL_QUERY")
            .env_remove("FAIL_INSTALL");
        command
    }

    fn operations(&self) -> String {
        fs::read_to_string(self.root.path().join("operations")).unwrap_or_default()
    }

    fn assert_no_changes(&self) {
        assert!(self.operations().is_empty());
        assert!(!self.root.path().join("deployed").exists());
    }
}

fn success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn both_managers_install_once_and_preview_without_installing() {
    let fixture = Fixture::new();
    // An unprefixed package defaults to Entware when both managers exist.
    fixture.config(&[
        "git",
        "opkg:curl",
        "synopkg:Git",
        "synopkg:ContainerManager",
        "synopkg:Git",
    ]);
    success(&fixture.command().arg("--dry-run").output().unwrap());
    fixture.assert_no_changes();
    assert!(
        !fixture
            .command()
            .arg("--check")
            .output()
            .unwrap()
            .status
            .success()
    );
    fixture.assert_no_changes();

    success(&fixture.command().output().unwrap());
    let operations = fixture.operations();
    let opkg = operations
        .lines()
        .find(|line| line.starts_with("opkg install "))
        .unwrap();
    assert!(opkg.contains("git"));
    assert!(opkg.contains("curl"));
    assert_eq!(operations.lines().count(), 3);
    assert!(operations.contains("synopkg install_from_server Git\n"));
    assert!(operations.contains("synopkg install_from_server ContainerManager\n"));
    success(&fixture.command().arg("--check").output().unwrap());
    success(&fixture.command().output().unwrap());
    assert_eq!(fixture.operations(), operations);
}

#[test]
fn stopped_synology_package_is_installed() {
    let fixture = Fixture::new();
    fixture.config(&["synopkg:Git"]);
    fs::write(fixture.root.path().join("synopkg/Git"), "stopped").unwrap();
    success(&fixture.command().output().unwrap());
    assert!(fixture.operations().is_empty());
    success(&fixture.command().arg("--check").output().unwrap());
}

#[test]
fn native_packages_work_without_entware() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.root.path().join("bin/opkg")).unwrap();
    fixture.config(&["Git"]);
    success(&fixture.command().output().unwrap());
    assert_eq!(fixture.operations(), "synopkg install_from_server Git\n");
}

#[test]
fn failed_detection_probe_is_not_selected() {
    let fixture = Fixture::new();
    fixture.script("opkg", "#!/bin/sh\nexit 1\n");
    fixture.config(&["Git"]);
    success(&fixture.command().output().unwrap());
    assert_eq!(fixture.operations(), "synopkg install_from_server Git\n");
}

#[test]
fn homebrew_detection_uses_brew_executable_alias() {
    let fixture = Fixture::new();
    for manager in ["opkg", "synopkg"] {
        fs::remove_file(fixture.root.path().join("bin").join(manager)).unwrap();
    }
    fixture.script(
        "brew",
        r#"#!/bin/sh
case "$1" in
  --version) echo 'Homebrew 4.0' ;;
  info) echo 'Git: stable 1.0' ;;
  list) exit 1 ;;
  install) echo "brew $*" >> "$FIXTURE/operations" ;;
  *) exit 2 ;;
esac
"#,
    );
    fixture.config(&["Git"]);
    success(&fixture.command().output().unwrap());
    assert_eq!(fixture.operations(), "brew install Git\n");
}

#[test]
fn existing_distro_manager_keeps_precedence_over_entware() {
    let fixture = Fixture::new();
    fixture.script("apt", "#!/bin/sh\nexit 0\n");
    fixture.script(
        "apt-cache",
        "#!/bin/sh\nprintf 'git:\\n  Installed: (none)\\n'\n",
    );
    fixture.script(
        "apt-get",
        "#!/bin/sh\necho \"apt-get $*\" >> \"$FIXTURE/operations\"\n",
    );
    fixture.config(&["git"]);
    success(&fixture.command().output().unwrap());
    assert_eq!(fixture.operations(), "apt-get -y install git\n");
}

#[test]
fn path_only_managers_survive_sudo_resetting_path() {
    for package in ["opkg:Git", "synopkg:Git"] {
        let fixture = Fixture::new();
        fixture.config(&[package]);
        success(
            &fixture
                .command()
                .current_dir(fixture.root.path())
                .env("PATH", "bin")
                .output()
                .unwrap(),
        );
        assert!(fixture.operations().contains("Git"));
        assert!(fixture.root.path().join("deployed").exists());
    }
}

#[test]
fn failed_synopkg_query_does_not_fall_through_to_cargo() {
    for mode in [None, Some("--dry-run"), Some("--check")] {
        let fixture = Fixture::new();
        fs::remove_file(fixture.root.path().join("bin/opkg")).unwrap();
        fixture.script("cargo", "#!/bin/sh\nexit 0\n");
        fixture.config(&["Git"]);
        let mut command = fixture.command();
        command.env("FAIL_QUERY", "synopkg");
        if let Some(mode) = mode {
            command.arg(mode);
        }
        let output = command.output().unwrap();
        assert!(!output.status.success(), "{mode:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("cannot list packages"));
        fixture.assert_no_changes();
    }
}

#[test]
fn dsm_package_availability_is_validated_once_per_file() {
    let fixture = Fixture::new();
    fixture.config(&["opkg:git"]);
    success(
        &fixture
            .command()
            .env("FAIL_QUERY", "second-info")
            .output()
            .unwrap(),
    );
    assert!(fixture.root.path().join("deployed").exists());
    assert_eq!(
        fs::read_to_string(fixture.root.path().join("info-count"))
            .unwrap()
            .trim(),
        "1"
    );
}

#[test]
fn package_query_failure_blocks_unrelated_deployments() {
    let fixture = Fixture::new();
    fixture.config(&["opkg:git"]);
    let other = fixture.root.path().join("other");
    fs::write(
        fixture.root.path().join("pets/other"),
        format!("# pets: destfile={}\nbody\n", other.display()),
    )
    .unwrap();
    assert!(
        !fixture
            .command()
            .env("FAIL_QUERY", "opkg")
            .output()
            .unwrap()
            .status
            .success()
    );
    fixture.assert_no_changes();
    assert!(!other.exists());
}

#[test]
fn fixture_sudo_refuses_host_executables() {
    let fixture = Fixture::new();
    let output = Command::new("/bin/sh")
        .arg(fixture.root.path().join("bin/sudo"))
        .args(["/bin/sh", "-c", "exit 0"])
        .env("FIXTURE", fixture.root.path())
        .env("PATH", fixture.root.path().join("bin"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("refuses non-fixture executable"));
}

#[test]
fn query_errors_fail_before_deployment_or_installation() {
    for manager in ["opkg", "status", "synopkg"] {
        for mode in [None, Some("--dry-run"), Some("--check")] {
            let fixture = Fixture::new();
            fixture.config(&["opkg:git", "synopkg:Git"]);
            let mut command = fixture.command();
            command.env("FAIL_QUERY", manager);
            if let Some(mode) = mode {
                command.arg(mode);
            }
            let output = command.output().unwrap();
            assert!(!output.status.success(), "{manager}: {mode:?}");
            fixture.assert_no_changes();
        }
    }
}

#[test]
fn missing_entware_is_an_error_not_a_skipped_dependency() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.root.path().join("bin/opkg")).unwrap();
    fixture.config(&["opkg:git"]);
    assert!(!fixture.command().output().unwrap().status.success());
    fixture.assert_no_changes();
}

#[test]
fn unknown_or_unsafe_package_names_fail_without_changes() {
    for package in [
        "opkg:unknown",
        "opkg:git*",
        "synopkg:-force",
        "synopkg:Git;id",
        "synopkg:/tmp/git.spk",
    ] {
        let fixture = Fixture::new();
        fixture.config(&[package]);
        assert!(
            !fixture.command().output().unwrap().status.success(),
            "{package}"
        );
        fixture.assert_no_changes();
    }
}

#[test]
fn installer_failure_does_not_deploy_dependent_files() {
    for manager in ["opkg", "synopkg"] {
        let fixture = Fixture::new();
        fixture.config(&[&format!("{manager}:Git")]);
        assert!(
            !fixture
                .command()
                .env("FAIL_INSTALL", manager)
                .output()
                .unwrap()
                .status
                .success()
        );
        fixture.assert_no_changes();
    }
}

#[test]
fn synology_condition_skips_files_on_regular_linux() {
    let fixture = Fixture::new();
    fixture.config(&["opkg:git"]);
    let path = fixture.root.path().join("pets/config");
    let mut content = fs::read_to_string(&path).unwrap();
    content.push_str("# pets: when=os:synology\n");
    fs::write(path, content).unwrap();
    success(&fixture.command().output().unwrap());
    fixture.assert_no_changes();
}
