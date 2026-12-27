use crate::pet_files::ParseError;
use std::{
    env, fmt,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    str,
};

/// `PackageManager` available on the system.
/// Supports various package managers across Linux distributions and macOS (Homebrew).
#[derive(Clone, Copy, Debug, PartialEq, Hash, Eq)]
pub enum PackageManager {
    Apt,
    Yum,
    Apk,
    Yay,
    Pacman,
    Opkg,
    Synopkg,
    Cargo,
    Homebrew,
    Pip,
    Npm,
    Go,
    Uv,
}

impl fmt::Display for PackageManager {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl str::FromStr for PackageManager {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "apt" => Ok(PackageManager::Apt),
            "yum" => Ok(PackageManager::Yum),
            "apk" => Ok(PackageManager::Apk),
            "yay" => Ok(PackageManager::Yay),
            "pacman" => Ok(PackageManager::Pacman),
            "opkg" => Ok(PackageManager::Opkg),
            "synopkg" => Ok(PackageManager::Synopkg),
            "cargo" => Ok(PackageManager::Cargo),
            "homebrew" | "brew" => Ok(PackageManager::Homebrew),
            "pip" | "pip3" => Ok(PackageManager::Pip),
            "npm" => Ok(PackageManager::Npm),
            "go" => Ok(PackageManager::Go),
            "uv" => Ok(PackageManager::Uv),
            _ => Err(ParseError::InvalidPackageManager(s.to_string())),
        }
    }
}

impl PackageManager {
    /// Return the canonical package-manager name used in directive prefixes.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Apt => "apt",
            Self::Yum => "yum",
            Self::Apk => "apk",
            Self::Yay => "yay",
            Self::Pacman => "pacman",
            Self::Opkg => "opkg",
            Self::Synopkg => "synopkg",
            Self::Cargo => "cargo",
            Self::Homebrew => "homebrew",
            Self::Pip => "pip",
            Self::Npm => "npm",
            Self::Go => "go",
            Self::Uv => "uv",
        }
    }

    // returns the command needed to install packages on this system.
    pub fn install_command(self) -> Vec<String> {
        match self {
            PackageManager::Apt => vec![
                "apt-get".to_string(),
                "-y".to_string(),
                "install".to_string(),
            ],
            PackageManager::Yum => vec!["yum".to_string(), "-y".to_string(), "install".to_string()],
            PackageManager::Apk => vec!["apk".to_string(), "add".to_string()],
            PackageManager::Pacman => vec![
                "pacman".to_string(),
                "-S".to_string(),
                "--noconfirm".to_string(),
            ],
            PackageManager::Yay => vec![
                "yay".to_string(),
                "-S".to_string(),
                "--noconfirm".to_string(),
            ],
            PackageManager::Opkg => vec![self.binary(), "install".to_string()],
            PackageManager::Synopkg => {
                vec![self.binary(), "install_from_server".to_string()]
            }
            PackageManager::Cargo => vec!["cargo".to_string(), "install".to_string()],
            PackageManager::Homebrew => vec!["brew".to_string(), "install".to_string()],
            PackageManager::Pip => vec![pip_binary().to_string(), "install".to_string()],
            PackageManager::Npm => vec![
                "npm".to_string(),
                "install".to_string(),
                "--global".to_string(),
            ],
            PackageManager::Go => vec!["go".to_string(), "install".to_string()],
            PackageManager::Uv => vec!["uv".to_string(), "tool".to_string(), "install".to_string()],
        }
    }

    pub fn requires_sudo(self) -> bool {
        matches!(
            self,
            PackageManager::Apt
                | PackageManager::Yum
                | PackageManager::Pacman
                | PackageManager::Opkg
                | PackageManager::Synopkg
        )
    }

    /// Resolve executable aliases and DSM binaries omitted from login/sudo PATHs.
    pub fn binary(self) -> String {
        let name = match self {
            Self::Homebrew => "brew",
            Self::Pip => pip_binary(),
            _ => self.as_str(),
        };
        let preferred_path = match self {
            Self::Opkg => Some(Path::new("/opt/bin/opkg")),
            Self::Synopkg => Some(Path::new("/usr/syno/bin/synopkg")),
            _ => None,
        };
        preferred_path
            .filter(|path| path.is_file())
            .map(Path::to_path_buf)
            .or_else(|| env::var_os("PATH").and_then(|paths| executable_on_path(name, &paths)))
            .map_or_else(
                || name.to_string(),
                |path| path.to_string_lossy().into_owned(),
            )
    }

    pub fn is_dsm_manager(self) -> bool {
        matches!(self, Self::Opkg | Self::Synopkg)
    }
}

fn executable_on_path(name: &str, paths: &std::ffi::OsStr) -> Option<PathBuf> {
    env::split_paths(paths)
        .map(|directory| directory.join(name))
        .filter(|path| {
            path.metadata().is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        })
        // Preserve symlink names (e.g. cargo -> rustup) while making sudo
        // independent of both secure_path and relative PATH entries.
        .find_map(|path| std::path::absolute(path).ok())
}

pub fn which() -> Result<PackageManager, ParseError> {
    // Preserve distro-manager precedence. On DSM, prefer Entware utilities
    // when available, then native packages, before ecosystem managers.
    let commands: &[(PackageManager, &[&str])] = &[
        #[cfg(target_os = "linux")]
        (PackageManager::Apt, &["--help"]),
        #[cfg(target_os = "linux")]
        (PackageManager::Yum, &["--help"]),
        #[cfg(target_os = "linux")]
        (PackageManager::Apk, &["--version"]),
        #[cfg(target_os = "linux")]
        (PackageManager::Yay, &["--version"]),
        #[cfg(target_os = "linux")]
        (PackageManager::Pacman, &["--version"]),
        #[cfg(target_os = "linux")]
        (PackageManager::Opkg, &["--version"]),
        #[cfg(target_os = "linux")]
        (PackageManager::Synopkg, &["list", "--name"]),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        (PackageManager::Homebrew, &["--version"]),
        (PackageManager::Cargo, &["--version"]),
        (PackageManager::Go, &["version"]),
        (PackageManager::Uv, &["--version"]),
    ];

    commands
        .iter()
        .find_map(|&(manager, args)| {
            let binary = manager.binary();
            match manager {
                // Presence identifies DSM. Package queries must report their
                // own failures, not fall through to an ecosystem manager.
                PackageManager::Synopkg if Path::new(&binary).is_absolute() => Some(manager),
                _ => Command::new(binary)
                    .args(args)
                    .output()
                    .is_ok_and(|output| output.status.success())
                    .then_some(manager),
            }
        })
        .ok_or(ParseError::NoSupportedPackageManager)
}

pub fn pip_binary() -> &'static str {
    use std::sync::OnceLock;
    static PIP: OnceLock<&str> = OnceLock::new();
    PIP.get_or_init(|| {
        if Command::new("pip3").args(["--version"]).output().is_ok() {
            "pip3"
        } else {
            "pip"
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn test_string_conversions_for_each_package_manager_variant() {
        let cases = [
            (PackageManager::Apt, "apt"),
            (PackageManager::Yum, "yum"),
            (PackageManager::Apk, "apk"),
            (PackageManager::Yay, "yay"),
            (PackageManager::Pacman, "pacman"),
            (PackageManager::Opkg, "opkg"),
            (PackageManager::Synopkg, "synopkg"),
            (PackageManager::Cargo, "cargo"),
            (PackageManager::Homebrew, "homebrew"),
            (PackageManager::Pip, "pip"),
            (PackageManager::Npm, "npm"),
            (PackageManager::Go, "go"),
            (PackageManager::Uv, "uv"),
        ];

        for (manager, expected) in cases {
            assert_eq!(manager.as_str(), expected);
            assert_eq!(manager.to_string(), expected);
            assert_eq!(manager.as_str().parse::<PackageManager>().unwrap(), manager);
        }
    }

    #[test]
    fn test_binary_names_preserve_aliases_and_dsm_paths() {
        for manager in [
            PackageManager::Apt,
            PackageManager::Yum,
            PackageManager::Apk,
            PackageManager::Yay,
            PackageManager::Pacman,
            PackageManager::Cargo,
            PackageManager::Npm,
            PackageManager::Go,
            PackageManager::Uv,
        ] {
            assert_eq!(
                Path::new(&manager.binary()).file_name().unwrap(),
                manager.as_str()
            );
        }
        assert_eq!(
            Path::new(&PackageManager::Homebrew.binary())
                .file_name()
                .unwrap(),
            "brew"
        );
        assert_eq!(
            Path::new(&PackageManager::Pip.binary())
                .file_name()
                .unwrap(),
            pip_binary()
        );
        assert_eq!(
            Path::new(&PackageManager::Opkg.binary())
                .file_name()
                .unwrap(),
            "opkg"
        );
        assert_eq!(
            Path::new(&PackageManager::Synopkg.binary())
                .file_name()
                .unwrap(),
            "synopkg"
        );
    }

    #[test]
    fn path_resolution_skips_non_executables_and_keeps_symlink_names() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let name = "test-manager";
        std::fs::write(first.join(name), "not executable").unwrap();
        std::fs::set_permissions(first.join(name), std::fs::Permissions::from_mode(0o644)).unwrap();
        let executable = second.join("tool");
        std::fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let link = second.join(name);
        std::os::unix::fs::symlink(executable, &link).unwrap();
        let paths = env::join_paths([first, second]).unwrap();
        assert_eq!(executable_on_path(name, &paths), Some(link));
        assert_eq!(executable_on_path("missing", &paths), None);
    }

    #[test]
    fn test_from_str_valid_and_invalid_values() {
        assert_eq!(
            PackageManager::from_str("apt").unwrap(),
            PackageManager::Apt
        );
        assert_eq!(
            PackageManager::from_str("yum").unwrap(),
            PackageManager::Yum
        );
        assert_eq!(
            PackageManager::from_str("apk").unwrap(),
            PackageManager::Apk
        );
        assert_eq!(
            PackageManager::from_str("yay").unwrap(),
            PackageManager::Yay
        );
        assert_eq!(
            PackageManager::from_str("pacman").unwrap(),
            PackageManager::Pacman
        );
        assert_eq!(
            PackageManager::from_str("cargo").unwrap(),
            PackageManager::Cargo
        );
        assert_eq!(
            PackageManager::from_str("homebrew").unwrap(),
            PackageManager::Homebrew
        );
        assert_eq!(
            PackageManager::from_str("brew").unwrap(),
            PackageManager::Homebrew
        );
        assert_eq!(
            PackageManager::from_str("pip").unwrap(),
            PackageManager::Pip
        );
        assert_eq!(
            PackageManager::from_str("pip3").unwrap(),
            PackageManager::Pip
        );
        assert_eq!(
            PackageManager::from_str("npm").unwrap(),
            PackageManager::Npm
        );
        assert_eq!(
            PackageManager::from_str("opkg").unwrap(),
            PackageManager::Opkg
        );
        assert_eq!(
            PackageManager::from_str("synopkg").unwrap(),
            PackageManager::Synopkg
        );
        assert_eq!(PackageManager::from_str("go").unwrap(), PackageManager::Go);
        assert_eq!(PackageManager::from_str("uv").unwrap(), PackageManager::Uv);
        assert!(PackageManager::from_str("invalid").is_err());
    }

    #[test]
    fn test_install_command_for_each_variant() {
        assert_eq!(
            PackageManager::Apt.install_command(),
            vec!["apt-get", "-y", "install"]
        );
        assert_eq!(
            PackageManager::Yum.install_command(),
            vec!["yum", "-y", "install"]
        );
        assert_eq!(PackageManager::Apk.install_command(), vec!["apk", "add"]);
        assert_eq!(
            PackageManager::Pacman.install_command(),
            vec!["pacman", "-S", "--noconfirm"]
        );
        assert_eq!(
            PackageManager::Yay.install_command(),
            vec!["yay", "-S", "--noconfirm"]
        );
        assert_eq!(
            PackageManager::Cargo.install_command(),
            vec!["cargo", "install"]
        );
        assert_eq!(
            PackageManager::Homebrew.install_command(),
            vec!["brew", "install"]
        );
        assert_eq!(
            PackageManager::Opkg.install_command(),
            vec![PackageManager::Opkg.binary(), "install".to_string()]
        );
        assert_eq!(
            PackageManager::Synopkg.install_command(),
            vec![
                PackageManager::Synopkg.binary(),
                "install_from_server".to_string()
            ]
        );
        let pip_cmd = PackageManager::Pip.install_command();
        assert!(pip_cmd[0] == "pip3" || pip_cmd[0] == "pip");
        assert_eq!(pip_cmd[1], "install");
        assert_eq!(
            PackageManager::Npm.install_command(),
            vec!["npm", "install", "--global"]
        );
        assert_eq!(PackageManager::Go.install_command(), vec!["go", "install"]);
        assert_eq!(
            PackageManager::Uv.install_command(),
            vec!["uv", "tool", "install"]
        );
    }

    #[test]
    fn test_requires_sudo() {
        assert!(PackageManager::Apt.requires_sudo());
        assert!(PackageManager::Yum.requires_sudo());
        assert!(PackageManager::Pacman.requires_sudo());
        assert!(PackageManager::Opkg.requires_sudo());
        assert!(PackageManager::Synopkg.requires_sudo());
        assert!(!PackageManager::Apk.requires_sudo());
        assert!(!PackageManager::Yay.requires_sudo());
        assert!(!PackageManager::Cargo.requires_sudo());
        assert!(!PackageManager::Homebrew.requires_sudo());
        assert!(!PackageManager::Pip.requires_sudo());
        assert!(!PackageManager::Npm.requires_sudo());
        assert!(!PackageManager::Go.requires_sudo());
        assert!(!PackageManager::Uv.requires_sudo());
    }
}
