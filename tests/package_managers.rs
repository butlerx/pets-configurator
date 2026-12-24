#![cfg(unix)]

use std::{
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
        let fixture = Self {
            root: tempdir().unwrap(),
        };
        for dir in ["bin", "tools", "pets", "home"] {
            fs::create_dir(fixture.root.path().join(dir)).unwrap();
        }
        fixture.script(
            "bin/apk",
            r#"#!/bin/sh
case "$1" in
  --version) echo apk ;;
  search) echo "$3" ;;
  info) [ -f "$FIXTURE/native-installed" ] && echo "$3" ;;
  add)
    echo "apk $*" >> "$FIXTURE/operations"
    /bin/cp "$FIXTURE/tools/go" "$FIXTURE/bin/go"
    /bin/cp "$FIXTURE/tools/uv" "$FIXTURE/bin/uv"
    : > "$FIXTURE/native-installed"
    ;;
esac
"#,
        );
        fixture.script(
            "tools/go",
            r#"#!/bin/sh
case "$1" in
  version)
    if [ "$2" = -m ]; then /bin/cat "$3.meta"; else echo 'go version go1.23.0'; fi ;;
  env) printf '%s\n%s\n' "$GOBIN" "$FIXTURE/go" ;;
  install)
    [ "$#" = 2 ] || exit 2
    echo "go $*" >> "$FIXTURE/operations"
    spec=$2
    path=${spec%@*}
    name=${path##*/}
    /bin/mkdir -p "$GOBIN"
    printf '#!/bin/sh\nexit 0\n' > "$GOBIN/$name"
    /bin/chmod +x "$GOBIN/$name"
    printf '\tpath\t%s\n\tmod\t%s\tv0.60.0\n' "$path" "$path" > "$GOBIN/$name.meta"
    ;;
esac
"#,
        );
        fixture.script(
            "tools/uv",
            r#"#!/bin/sh
case "$1 $2" in
  '--version ') echo 'uv 0.6.0' ;;
  'tool list') [ ! -f "$FIXTURE/tools-installed" ] || /bin/cat "$FIXTURE/tools-installed" ;;
  'tool install')
    [ "$#" = 3 ] || exit 2
    echo "uv $*" >> "$FIXTURE/operations"
    spec=$3
    name=${spec%%==*}
    version=1.0
    case "$spec" in *==*) version=${spec#*==} ;; esac
    printf '%s v%s\n- %s\n' "$name" "$version" "$name" >> "$FIXTURE/tools-installed"
    ;;
  'python install')
    echo "uv $*" >> "$FIXTURE/operations"
    /bin/mkdir -p "$FIXTURE/python-bin"
    printf '#!/bin/sh\nprintf "Python %s.0\\n"\n' "$3" > "$FIXTURE/python-bin/python"
    /bin/chmod +x "$FIXTURE/python-bin/python"
    /bin/cp "$FIXTURE/python-bin/python" "$FIXTURE/python-bin/python3"
    ;;
  'python dir') echo "$FIXTURE/python-bin" ;;
  'venv --python')
    echo "uv $*" >> "$FIXTURE/operations"
    version=$3
    shift 3
    if [ "$1" = --clear ]; then shift; /bin/rm -rf "$1"; fi
    path=$1
    /bin/mkdir -p "$path/bin"
    : > "$path/pyvenv.cfg"
    printf '#!/bin/sh\nprintf "Python %s.0\\n"\n' "$version" > "$path/bin/python"
    /bin/chmod +x "$path/bin/python"
    ;;
  'pip install')
    echo "uv $*" >> "$FIXTURE/operations"
    [ "$FAIL_INSTALL" != 1 ] || exit 2
    shift 4
    python=$1
    shift
    : > "$python.packages"
    for spec do
      case "$spec" in *==*) echo "$spec" ;; *) echo "$spec==0.5.2" ;; esac >> "$python.packages"
    done
    ;;
  'pip freeze') /bin/cat "$4.packages" ;;
  'pip check') exit 0 ;;
  *) echo "unexpected uv command: $*" >&2; exit 2 ;;
esac
"#,
        );
        fixture.enable_tools();
        fixture
    }

    fn script(&self, path: &str, content: &str) {
        let path = self.root.path().join(path);
        fs::write(&path, content).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn enable_tools(&self) {
        for tool in ["go", "uv"] {
            fs::copy(
                self.root.path().join("tools").join(tool),
                self.root.path().join("bin").join(tool),
            )
            .unwrap();
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pets"));
        command
            .args(["--conf-dir"])
            .arg(self.root.path().join("pets"))
            .env("FIXTURE", self.root.path())
            .env("PATH", self.root.path().join("bin"))
            .env("HOME", self.root.path().join("home"))
            .env("XDG_DATA_HOME", self.root.path().join("data"))
            .env("GOBIN", self.root.path().join("home/.local/bin"))
            .env("PETS_LOCK_FILE", self.root.path().join("pets.lock"))
            .env_remove("FAIL_INSTALL");
        command
    }

    fn provider(&self) -> std::path::PathBuf {
        self.root.path().join("data/nvim/python-provider")
    }

    fn manifest(&self, python: &str) {
        fs::write(self.root.path().join("pets/.pets.toml"), format!("version = 1\n[[python_environments]]\npath = '$XDG_DATA_HOME/nvim/python-provider'\npython = '{python}'\npackages = ['pynvim']\ndefault = true\n")).unwrap();
    }

    fn operations(&self) -> String {
        fs::read_to_string(self.root.path().join("operations")).unwrap_or_default()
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
fn go_and_uv_install_once_and_preserve_specs() {
    let fixture = Fixture::new();
    let dest = fixture.root.path().join("config");
    fs::write(fixture.root.path().join("pets/config"), format!("# pets: destfile={}\n# pets: package=go:github.com/junegunn/fzf@latest\n# pets: package=go:golang.org/x/tools/cmd/goimports\n# pets: package=uv:ruff\n# pets: package=uv:llm==0.23\nbody\n", dest.display())).unwrap();
    success(&fixture.command().output().unwrap());
    let operations = fixture.operations();
    assert!(operations.contains("go install github.com/junegunn/fzf@latest"));
    assert!(operations.contains("go install golang.org/x/tools/cmd/goimports@latest"));
    assert!(operations.contains("uv tool install ruff"));
    assert!(operations.contains("uv tool install llm==0.23"));
    success(&fixture.command().output().unwrap());
    assert_eq!(fixture.operations(), operations);
}

#[test]
fn provider_is_idempotent_and_repairs_package_drift() {
    let fixture = Fixture::new();
    fixture.manifest("3.12");
    let dry_run = fixture.command().arg("--dry-run").output().unwrap();
    success(&dry_run);
    assert!(fixture.operations().is_empty());
    assert!(!fixture.provider().exists());
    success(&fixture.command().output().unwrap());
    assert!(
        fixture
            .provider()
            .join(".pets-python-environment.sha256")
            .is_file()
    );
    let operations = fixture.operations();
    assert!(operations.contains("uv python install 3.12 --default"));
    assert!(operations.contains("uv venv --python 3.12"));
    assert!(operations.contains("uv pip install --upgrade --python"));
    success(&fixture.command().arg("--check").output().unwrap());
    success(&fixture.command().output().unwrap());
    assert_eq!(fixture.operations(), operations);
    fs::write(fixture.provider().join("bin/python.packages"), "").unwrap();
    assert!(
        !fixture
            .command()
            .arg("--check")
            .output()
            .unwrap()
            .status
            .success()
    );
    success(&fixture.command().output().unwrap());
    assert_eq!(fixture.operations().matches("uv venv").count(), 1);
    assert_eq!(fixture.operations().matches("uv pip install").count(), 2);
    success(&fixture.command().arg("--check").output().unwrap());
}

#[test]
fn provider_failure_does_not_stamp_success_and_can_retry() {
    let fixture = Fixture::new();
    fixture.manifest("3.12");
    assert!(
        !fixture
            .command()
            .env("FAIL_INSTALL", "1")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        !fixture
            .provider()
            .join(".pets-python-environment.sha256")
            .exists()
    );
    success(&fixture.command().output().unwrap());
    assert!(
        fixture
            .provider()
            .join(".pets-python-environment.sha256")
            .is_file()
    );
}

#[test]
fn python_version_changes_recreate_only_owned_environments() {
    let fixture = Fixture::new();
    fixture.manifest("3.12");
    success(&fixture.command().output().unwrap());
    fixture.manifest("3.13");
    success(&fixture.command().output().unwrap());
    assert!(
        fixture
            .operations()
            .contains("uv venv --python 3.13 --clear")
    );
    success(&fixture.command().arg("--check").output().unwrap());
    fs::remove_file(fixture.provider().join(".pets-python-environment.sha256")).unwrap();
    fixture.manifest("3.12");
    let output = fixture.command().output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("refusing to clear"));
    assert!(fixture.provider().join("bin/python").is_file());
}

#[test]
fn native_toolchains_precede_tools_and_provider_setup() {
    let fixture = Fixture::new();
    fixture.manifest("3.12");
    for tool in ["uv", "go"] {
        fs::remove_file(fixture.root.path().join("bin").join(tool)).unwrap();
    }
    fs::write(fixture.root.path().join("pets/config"), format!("# pets: destfile={}\n# pets: package=apk:uv\n# pets: package=apk:go\n# pets: package=go:github.com/junegunn/fzf\n# pets: package=uv:ruff\n", fixture.root.path().join("config").display())).unwrap();
    success(&fixture.command().output().unwrap());
    let operations = fixture.operations();
    assert!(operations.starts_with("apk add "));
    assert!(operations.find("go install").unwrap() < operations.find("uv python install").unwrap());
    assert!(
        operations.find("uv tool install").unwrap() < operations.find("uv python install").unwrap()
    );
}

#[test]
fn relative_configuration_roots_do_not_resolve_provider_twice() {
    let fixture = Fixture::new();
    fs::write(fixture.root.path().join("pets/.pets.toml"), "version = 1\n[[python_environments]]\npath = 'provider'\npython = '3.12'\npackages = ['pynvim']\n").unwrap();
    let mut command = fixture.command();
    // Override the original absolute --conf-dir by constructing the same
    // isolated child environment with a fresh command and relative argument.
    let output = Command::new(env!("CARGO_BIN_EXE_pets"))
        .args(["--conf-dir", "pets"])
        .current_dir(fixture.root.path())
        .envs(
            command
                .get_envs()
                .filter_map(|(key, value)| value.map(|value| (key, value))),
        )
        .output()
        .unwrap();
    success(&output);
    assert!(
        fixture
            .root
            .path()
            .join("pets/provider/bin/python")
            .is_file()
    );
    assert!(!fixture.root.path().join("pets/pets/provider").exists());
    command.current_dir(fixture.root.path());
    success(&command.arg("--check").output().unwrap());
}

#[test]
fn default_python_drift_is_restored() {
    let fixture = Fixture::new();
    fixture.manifest("3.12");
    success(&fixture.command().output().unwrap());
    fs::remove_file(fixture.root.path().join("python-bin/python3")).unwrap();
    assert!(
        !fixture
            .command()
            .arg("--check")
            .output()
            .unwrap()
            .status
            .success()
    );
    success(&fixture.command().output().unwrap());
    assert!(fixture.root.path().join("python-bin/python3").is_file());
    assert_eq!(fixture.operations().matches("uv venv").count(), 1);
    success(&fixture.command().arg("--check").output().unwrap());
}

#[test]
fn rejects_nested_environment_paths() {
    let fixture = Fixture::new();
    fs::write(fixture.root.path().join("pets/.pets.toml"), "version = 1\n[[python_environments]]\npath = 'provider'\npython = '3.12'\npackages = ['pynvim']\n[[python_environments]]\npath = './provider/child'\npython = '3.12'\npackages = ['pynvim']\n").unwrap();
    let output = fixture.command().output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("overlapping"));
    assert!(fixture.operations().is_empty());
}

#[test]
fn refuses_to_manage_symlinked_or_non_venv_directories() {
    let fixture = Fixture::new();
    fixture.manifest("3.12");
    fs::create_dir_all(fixture.provider()).unwrap();
    fs::write(fixture.provider().join("important"), "preserve me").unwrap();
    assert!(!fixture.command().output().unwrap().status.success());
    assert_eq!(
        fs::read_to_string(fixture.provider().join("important")).unwrap(),
        "preserve me"
    );
    let target = fixture.root.path().join("another");
    fs::create_dir(&target).unwrap();
    fs::remove_dir_all(fixture.provider()).unwrap();
    std::os::unix::fs::symlink(target, fixture.provider()).unwrap();
    assert!(!fixture.command().output().unwrap().status.success());
    assert!(Path::new(&fixture.provider()).is_symlink());
}
