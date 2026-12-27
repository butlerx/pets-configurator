use super::{
    ActionError,
    package_manager::{self, PackageManager},
};
use std::{env, fmt, path::PathBuf, process::Command, str};

// A Package represents a distribution package.
#[derive(Debug, PartialEq, Clone, Hash, Eq)]
pub struct Package {
    pub name: String,
    pub package_manager: PackageManager,
}

impl Package {
    pub fn new(name: &str, default_package_manager: PackageManager) -> Self {
        let (name, package_manager) = match name.split_once(':') {
            Some((manager, name)) => {
                let package_manager = manager
                    .parse::<PackageManager>()
                    .unwrap_or(default_package_manager);
                (name.to_owned(), package_manager)
            }
            None => (name.to_owned(), default_package_manager),
        };
        Self {
            name,
            package_manager,
        }
    }
}

impl fmt::Display for Package {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

impl Package {
    fn not_found(&self) -> ActionError {
        ActionError::PackageNotFound(self.name.clone(), self.package_manager)
    }

    pub fn is_valid(&self) -> Result<(), ActionError> {
        log::debug!(
            "Getting package info for {} from {}",
            self.name,
            self.package_manager
        );
        if self.package_manager.is_dsm_manager() {
            return self.dsm_is_valid();
        }
        if matches!(
            self.package_manager,
            PackageManager::Go | PackageManager::Uv
        ) {
            return self.tool_is_valid();
        }

        let cmd_config = match self.package_manager {
            PackageManager::Apt => ("apt-cache", vec!["policy", &self.name]),
            PackageManager::Yum => ("yum", vec!["info", &self.name]),
            PackageManager::Apk => ("apk", vec!["search", "-e", &self.name]),
            PackageManager::Pacman => ("pacman", vec!["-Si", &self.name]),
            PackageManager::Yay => ("yay", vec!["-Si", &self.name]),
            PackageManager::Cargo => ("cargo", vec!["search", "--limit=1", &self.name]),
            PackageManager::Homebrew => ("brew", vec!["info", "-q", &self.name]),
            PackageManager::Pip => {
                let cmd = package_manager::pip_binary();
                (cmd, vec!["show", &self.name])
            }
            PackageManager::Npm => ("npm", vec!["view", &self.name, "name"]),
            PackageManager::Go
            | PackageManager::Uv
            | PackageManager::Opkg
            | PackageManager::Synopkg => unreachable!(),
        };

        let stdout = match Command::new(cmd_config.0).args(cmd_config.1).output() {
            Ok(output) if output.status.success() => str::from_utf8(&output.stdout)
                .unwrap_or_default()
                .to_string(),
            Ok(_) => {
                return Err(self.not_found());
            }
            Err(_) => return Err(ActionError::NoPackageManager),
        };

        match self.package_manager {
            PackageManager::Apt | PackageManager::Apk if stdout.starts_with(&self.name) => {
                log::debug!("{} is a valid package name", self.name);
                Ok(())
            }
            PackageManager::Yum => {
                for line in stdout.lines() {
                    let line = line.trim();
                    if let Some(pkg_name) = line.split_once(": ") {
                        if pkg_name.0.trim() == "Name" && pkg_name.1 == self.name {
                            return Ok(());
                        }
                    }
                }
                Err(self.not_found())
            }
            PackageManager::Pacman | PackageManager::Yay if !stdout.starts_with("error:") => {
                log::debug!("{} is a valid package name", self.name);
                Ok(())
            }
            PackageManager::Cargo if !stdout.is_empty() => match stdout.split_once(" =") {
                Some((name, _)) if name == self.name => {
                    log::debug!("{} is a valid package name", self.name);
                    Ok(())
                }
                _ => Err(self.not_found()),
            },
            PackageManager::Homebrew if !stdout.is_empty() => match stdout.split_once(':') {
                Some((name, _)) if name.ends_with(&self.name) => {
                    log::debug!("{} is a valid package name", self.name);
                    Ok(())
                }
                _ => Err(self.not_found()),
            },
            PackageManager::Pip | PackageManager::Npm if !stdout.trim().is_empty() => {
                log::debug!("{} is a valid package name", self.name);
                Ok(())
            }
            PackageManager::Apt
            | PackageManager::Apk
            | PackageManager::Pacman
            | PackageManager::Yay
            | PackageManager::Cargo
            | PackageManager::Homebrew
            | PackageManager::Pip
            | PackageManager::Npm => Err(self.not_found()),
            PackageManager::Go
            | PackageManager::Uv
            | PackageManager::Opkg
            | PackageManager::Synopkg => unreachable!(),
        }
    }

    fn tool_is_valid(&self) -> Result<(), ActionError> {
        // Neither manager has a read-only lookup accepting all install specs.
        // Let the installer resolve them rather than rejecting valid tools.
        if self.name.is_empty()
            || self.name.starts_with('-')
            || self.name.contains(char::is_whitespace)
        {
            return Err(self.not_found());
        }
        let (command, arg) = if self.package_manager == PackageManager::Go {
            let (path, version) = go_package_spec(&self.name);
            if !path.contains('/') || path.ends_with('/') || version.is_empty() {
                return Err(self.not_found());
            }
            ("go", "version")
        } else {
            ("uv", "--version")
        };
        match Command::new(command).arg(arg).output() {
            Ok(output) if output.status.success() => Ok(()),
            Ok(_) => Err(self.not_found()),
            Err(_) => Err(ActionError::NoPackageManager),
        }
    }

    // returns true if the given Package is installed on the system.
    pub fn is_installed(&self) -> Result<bool, ActionError> {
        match self.package_manager {
            PackageManager::Apt => {
                let stdout = match Command::new("apt-cache")
                    .args(["policy", &self.name])
                    .output()
                {
                    Ok(output) if output.status.success() => str::from_utf8(&output.stdout)
                        .unwrap_or_default()
                        .to_string(),
                    Ok(_) => {
                        return Err(self.not_found());
                    }
                    Err(_) => return Err(ActionError::NoPackageManager),
                };

                for line in stdout.lines() {
                    if let Some(("Installed", version)) = line.trim().split_once(": ") {
                        return Ok(version != "(none)");
                    }
                }

                log::error!("no 'Installed:' line in apt-cache policy {}", self.name);
                Ok(false)
            }
            PackageManager::Yum => match Command::new("rpm").args(["-qa", &self.name]).status() {
                Ok(status) => Ok(status.success()),
                Err(_) => Err(ActionError::NoPackageManager),
            },
            PackageManager::Apk => {
                match Command::new("apk")
                    .args(["info", "-e", &self.name])
                    .output()
                {
                    Ok(output) => {
                        Ok(self.name == str::from_utf8(&output.stdout).unwrap_or_default().trim())
                    }
                    Err(_) => Err(ActionError::NoPackageManager),
                }
            }
            PackageManager::Pacman | PackageManager::Yay => {
                let package_manager = if self.package_manager == PackageManager::Yay {
                    "yay"
                } else {
                    "pacman"
                };
                match Command::new(package_manager)
                    .args(["-Q", &self.name])
                    .status()
                {
                    Ok(status) => Ok(status.success()),
                    Err(_) => Err(ActionError::NoPackageManager),
                }
            }
            PackageManager::Cargo => {
                match Command::new("cargo").args(["install", "--list"]).output() {
                    Ok(output) => {
                        let std_our = str::from_utf8(&output.stdout).unwrap_or_default();
                        let installed = parse_cargo_installed(std_our);
                        Ok(installed.contains(&self.name))
                    }
                    Err(_) => Err(ActionError::NoPackageManager),
                }
            }
            // `brew install <name>` resolves casks as well as formulae, so a
            // cask-only package such as firefox has to be looked for in both
            // lists or it is reported missing and reinstalled on every run.
            PackageManager::Homebrew => {
                for list in ["--formula", "--cask"] {
                    match Command::new("brew")
                        .args(["list", list, "-1", &self.name])
                        .output()
                    {
                        Ok(output) if output.status.success() => return Ok(true),
                        Ok(_) => {}
                        Err(_) => return Err(ActionError::NoPackageManager),
                    }
                }
                Ok(false)
            }
            PackageManager::Pip => match Command::new(package_manager::pip_binary())
                .args(["show", &self.name])
                .output()
            {
                Ok(output) => Ok(output.status.success()),
                Err(_) => Err(ActionError::NoPackageManager),
            },
            PackageManager::Opkg => {
                let output = self.dsm_query(&["status", &self.name])?;
                Ok(opkg_record_matches(&output, &self.name, true))
            }
            PackageManager::Synopkg => {
                // A stopped package is still installed; status exit codes vary
                // between DSM versions, so use the installed-ID listing.
                let output = self.dsm_query(&["list", "--name"])?;
                Ok(output.lines().any(|line| line.trim() == self.name))
            }
            PackageManager::Go => self.go_is_installed(),
            PackageManager::Uv => self.uv_is_installed(),
            PackageManager::Npm => match Command::new("npm")
                .args(["list", "--global", "--depth=0", &self.name])
                .output()
            {
                Ok(output) => Ok(output.status.success()),
                Err(_) => Err(ActionError::NoPackageManager),
            },
        }
    }

    fn dsm_is_valid(&self) -> Result<(), ActionError> {
        if !valid_dsm_package_name(&self.name) {
            return Err(self.not_found());
        }
        // synopkg has no stable read-only remote-catalogue contract.
        // Resolve native IDs through install_from_server when missing.
        if self.package_manager == PackageManager::Synopkg {
            return Ok(());
        }
        let output = self.dsm_query(&["info", &self.name])?;
        if opkg_record_matches(&output, &self.name, false) {
            Ok(())
        } else {
            Err(self.not_found())
        }
    }

    fn dsm_query(&self, args: &[&str]) -> Result<String, ActionError> {
        let binary = self.package_manager.binary();
        let output = Command::new(binary)
            .args(args)
            .output()
            .map_err(|_| ActionError::NoPackageManager)?;
        if !output.status.success() {
            return Err(ActionError::ExecError(
                binary.to_string(),
                output.status.code().unwrap_or(1),
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn uv_is_installed(&self) -> Result<bool, ActionError> {
        match Command::new("uv")
            .args(["tool", "list", "--color", "never"])
            .output()
        {
            Ok(output) if output.status.success() => Ok(uv_tool_is_installed(
                &String::from_utf8_lossy(&output.stdout),
                &self.name,
            )),
            Ok(_) => Err(self.not_found()),
            Err(_) => Err(ActionError::NoPackageManager),
        }
    }

    fn go_is_installed(&self) -> Result<bool, ActionError> {
        let output = Command::new("go")
            .args(["env", "GOBIN", "GOPATH"])
            .output()
            .map_err(|_| ActionError::NoPackageManager)?;
        if !output.status.success() {
            return Err(self.not_found());
        }
        let env_output = String::from_utf8_lossy(&output.stdout);
        let mut lines = env_output.lines();
        let gobin = lines.next().unwrap_or_default();
        let gopath = lines.next().unwrap_or_default();
        let bin_dir = go_bin_dir(gobin, gopath);
        let (path, _) = go_package_spec(&self.name);
        let Some(bin_dir) = bin_dir else {
            return Ok(false);
        };
        let executable = bin_dir.join(go_binary_name(path));
        if !executable.is_file() {
            return Ok(false);
        }
        let output = Command::new("go")
            .args(["version", "-m"])
            .arg(executable)
            .output()
            .map_err(|_| ActionError::NoPackageManager)?;
        Ok(output.status.success()
            && go_build_matches(&String::from_utf8_lossy(&output.stdout), &self.name))
    }
}

fn valid_dsm_package_name(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'+' | b'.'))
}

fn opkg_record_matches(output: &str, name: &str, require_installed: bool) -> bool {
    output.split("\n\n").any(|record| {
        let mut package = None;
        let mut installed = false;
        for line in record.lines() {
            if let Some((key, value)) = line.split_once(':') {
                match key {
                    "Package" => package = Some(value.trim()),
                    "Status" => installed = value.split_whitespace().last() == Some("installed"),
                    _ => {}
                }
            }
        }
        package == Some(name) && (!require_installed || installed)
    })
}

fn go_package_spec(spec: &str) -> (&str, &str) {
    spec.split_once('@').unwrap_or((spec, "latest"))
}

fn go_bin_dir(gobin: &str, gopath: &str) -> Option<PathBuf> {
    if gobin.is_empty() {
        env::split_paths(gopath)
            .next()
            .filter(|path| !path.as_os_str().is_empty())
            .map(|path| path.join("bin"))
    } else {
        Some(PathBuf::from(gobin))
    }
}

fn go_binary_name(path: &str) -> &str {
    let mut components = path.rsplit('/');
    let last = components.next().unwrap_or(path);
    if last
        .strip_prefix('v')
        .is_some_and(|version| !version.is_empty() && version.chars().all(|c| c.is_ascii_digit()))
    {
        components.next().unwrap_or(last)
    } else {
        last
    }
}

fn go_build_matches(output: &str, spec: &str) -> bool {
    let (path, version) = go_package_spec(spec);
    let mut installed_path = None;
    let mut installed_version = None;
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        match fields.next() {
            Some("path") => installed_path = fields.next(),
            Some("mod") => installed_version = fields.nth(1),
            _ => {}
        }
    }
    installed_path == Some(path) && (version == "latest" || installed_version == Some(version))
}

fn normalize_python_name(name: &str) -> String {
    name.split(['-', '_', '.'])
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

fn uv_tool_is_installed(output: &str, spec: &str) -> bool {
    let (name, version) = spec
        .split_once("==")
        .map_or((spec, None), |(name, version)| (name, Some(version)));
    let name = name.split('[').next().unwrap_or(name);
    output.lines().any(|line| {
        let mut fields = line.split_whitespace();
        fields.next().is_some_and(|installed| {
            normalize_python_name(installed) == normalize_python_name(name)
        }) && fields.next().is_some_and(|installed| {
            installed
                .strip_prefix('v')
                .is_some_and(|installed| version.is_none_or(|version| version == installed))
        })
    })
}

fn parse_cargo_installed(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| !line.starts_with('\t') && !line.starts_with(' '))
        .filter_map(|line| line.split_once(" v").map(|(name, _)| name.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::package_manager;

    #[test]
    fn test_pkg_manager_specified() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("cargo:exa", family);
        assert_eq!(pkg.package_manager, PackageManager::Cargo);
    }

    #[test]
    fn test_npm_package_specs_are_preserved() {
        let default = PackageManager::Cargo;

        for spec in ["prettier", "@biomejs/biome", "typescript@5.8.3"] {
            let pkg = Package::new(&format!("npm:{spec}"), default);
            assert_eq!(pkg.name, spec);
            assert_eq!(pkg.package_manager, PackageManager::Npm);
        }
    }

    #[test]
    fn go_and_uv_specs_are_preserved() {
        for (manager, spec) in [
            (PackageManager::Go, "github.com/junegunn/fzf@latest"),
            (
                PackageManager::Go,
                "golang.org/x/tools/cmd/goimports@v0.30.0",
            ),
            (PackageManager::Uv, "ruff"),
            (PackageManager::Uv, "ruff==0.9.10"),
        ] {
            let pkg = Package::new(&format!("{manager}:{spec}"), PackageManager::Apt);
            assert_eq!(pkg.package_manager, manager);
            assert_eq!(pkg.name, spec);
        }
    }

    #[test]
    fn dsm_package_names_are_exact_ids_not_options_or_patterns() {
        for name in [
            "Git",
            "ContainerManager",
            "git",
            "libstdc++",
            "python3.12",
            "my_pkg",
        ] {
            assert!(valid_dsm_package_name(name), "{name}");
        }
        for name in [
            "",
            "-force",
            "git*",
            "git?",
            "git curl",
            "Git;id",
            "/tmp/pkg.spk",
        ] {
            assert!(!valid_dsm_package_name(name), "{name}");
        }
        for manager in [PackageManager::Opkg, PackageManager::Synopkg] {
            let package = Package::new(&format!("{manager}:Git"), PackageManager::Apt);
            assert_eq!(package.name, "Git");
            assert_eq!(package.package_manager, manager);
        }
    }

    #[test]
    fn opkg_requires_exact_package_and_fully_installed_status() {
        let output = "Package: git-http\nStatus: install ok installed\n\nPackage: git\nStatus: install user installed\n\n";
        assert!(opkg_record_matches(output, "git", true));
        assert!(!opkg_record_matches(output, "gi", true));
        assert!(!opkg_record_matches("", "git", false));
        for status in [
            "not-installed",
            "unpacked",
            "config-files",
            "half-installed",
        ] {
            let output = format!("Package: git\nStatus: install ok {status}\n");
            assert!(opkg_record_matches(&output, "git", false));
            assert!(!opkg_record_matches(&output, "git", true));
        }
        assert!(opkg_record_matches(
            "Package: git\nVersion: 1\n",
            "git",
            false
        ));
        assert!(!opkg_record_matches(
            "Package: git\nVersion: 1\n",
            "git",
            true
        ));
    }

    #[test]
    fn go_install_location_and_binary_name() {
        assert_eq!(
            go_bin_dir("/custom/bin", "/go"),
            Some(PathBuf::from("/custom/bin"))
        );
        assert_eq!(go_bin_dir("", "/go:/other"), Some(PathBuf::from("/go/bin")));
        assert_eq!(go_bin_dir("", ""), None);
        assert_eq!(go_binary_name("github.com/junegunn/fzf"), "fzf");
        assert_eq!(go_binary_name("example.org/tool/v2"), "tool");
    }

    #[test]
    fn go_installed_metadata_matches_path_and_version() {
        let output = "/go/bin/fzf: go1.23.0\n\tpath\tgithub.com/junegunn/fzf\n\tmod\tgithub.com/junegunn/fzf\tv0.60.0\th1:hash\n";
        assert!(go_build_matches(output, "github.com/junegunn/fzf"));
        assert!(go_build_matches(output, "github.com/junegunn/fzf@latest"));
        assert!(go_build_matches(output, "github.com/junegunn/fzf@v0.60.0"));
        assert!(!go_build_matches(output, "github.com/junegunn/fzf@v0.53.0"));
        assert!(!go_build_matches(output, "example.org/fzf@latest"));
        assert!(!go_build_matches(
            "not a Go executable",
            "github.com/junegunn/fzf"
        ));
    }

    #[test]
    fn uv_installed_tools_match_names_and_versions() {
        let output = "ruff v0.9.10\n- ruff\nmy-tool v1.2.3\n- my-tool\n";
        assert!(uv_tool_is_installed(output, "ruff"));
        assert!(uv_tool_is_installed(output, "ruff==0.9.10"));
        assert!(uv_tool_is_installed(output, "My_Tool"));
        assert!(uv_tool_is_installed(output, "my.tool[extra]"));
        assert!(!uv_tool_is_installed(output, "ruff==0.8.0"));
        assert!(!uv_tool_is_installed(output, "my"));
        assert!(!uv_tool_is_installed("", "ruff"));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn test_pkg_is_valid() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("coreutils", family);
        assert!(pkg.is_valid().is_ok());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn test_pkg_is_valid() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("wget", family);
        assert!(pkg.is_valid().is_ok());
    }

    #[test]
    fn test_pkg_is_not_valid() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("obviously-this-cannot-be-valid", family);
        assert!(pkg.is_valid().is_err());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn test_is_installed() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("binutils", family);
        assert!(pkg.is_installed().unwrap());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn test_is_installed() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("wget", family);
        assert!(pkg.is_installed().unwrap());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn test_is_not_installed() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("abiword", family);
        assert!(!pkg.is_installed().unwrap());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn test_is_not_installed() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("lynx", family);
        assert!(!pkg.is_installed().unwrap());
    }

    #[test]
    fn test_is_installed_with_non_existent_package() {
        let family = package_manager::which().unwrap();
        let pkg = Package::new("non-existent-package", family);
        assert!(!pkg.is_installed().unwrap());
    }

    #[test]
    fn test_parse_cargo_installed() {
        let output = "
alacritty v0.13.2:
    alacritty
cargo-machete v0.6.2:
    cargo-machete
cargo-workspaces v0.2.44:
    cargo-workspaces
    cargo-ws
exa v0.10.1:
    exa
";
        let installed = parse_cargo_installed(output);
        assert_eq!(
            installed,
            vec!["alacritty", "cargo-machete", "cargo-workspaces", "exa"]
        );
        assert!(installed.contains(&"exa".to_string()));
        assert!(!installed.contains(&"non-existent-package".to_string()));
    }
}
