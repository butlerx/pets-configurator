use crate::pet_files::ParseError;
use std::{fmt, process::Command, str};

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
        let pkg_manager = match self {
            PackageManager::Apt => "apt",
            PackageManager::Yum => "yum",
            PackageManager::Apk => "apk",
            PackageManager::Yay => "yay",
            PackageManager::Pacman => "pacman",
            PackageManager::Opkg => "opkg",
            PackageManager::Synopkg => "synopkg",
            PackageManager::Cargo => "cargo",
            PackageManager::Homebrew => "homebrew",
            PackageManager::Pip => "pip",
            PackageManager::Npm => "npm",
            PackageManager::Go => "go",
            PackageManager::Uv => "uv",
        };
        write!(f, "{pkg_manager}")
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
            PackageManager::Opkg => vec![self.binary().to_string(), "install".to_string()],
            PackageManager::Synopkg => {
                vec![self.binary().to_string(), "install_from_server".to_string()]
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

    /// DSM's login and sudo PATHs often omit these package managers.
    pub fn binary(self) -> &'static str {
        let (name, path) = match self {
            Self::Opkg => ("opkg", "/opt/bin/opkg"),
            Self::Synopkg => ("synopkg", "/usr/syno/bin/synopkg"),
            _ => unreachable!("only DSM package managers need a binary override"),
        };
        if std::path::Path::new(path).is_file() {
            path
        } else {
            name
        }
    }

    pub fn is_dsm_manager(self) -> bool {
        matches!(self, Self::Opkg | Self::Synopkg)
    }
}

#[cfg(target_os = "linux")]
pub fn which() -> Result<PackageManager, ParseError> {
    // Preserve distro-manager precedence. On DSM, prefer Entware utilities
    // when available, then native packages, before ecosystem managers.
    let commands = [
        (PackageManager::Apt, "apt", vec!["--help"]),
        (PackageManager::Yum, "yum", vec!["--help"]),
        (PackageManager::Apk, "apk", vec!["--version"]),
        (PackageManager::Yay, "yay", vec!["--version"]),
        (PackageManager::Pacman, "pacman", vec!["--version"]),
        (
            PackageManager::Opkg,
            PackageManager::Opkg.binary(),
            vec!["--version"],
        ),
        (
            PackageManager::Synopkg,
            PackageManager::Synopkg.binary(),
            vec!["list", "--name"],
        ),
        (PackageManager::Homebrew, "brew", vec!["--version"]),
        (PackageManager::Cargo, "cargo", vec!["--version"]),
        (PackageManager::Go, "go", vec!["version"]),
        (PackageManager::Uv, "uv", vec!["--version"]),
    ];

    for (manager, cmd, args) in commands {
        if Command::new(cmd)
            .args(args)
            .output()
            .is_ok_and(|output| output.status.success())
        {
            return Ok(manager);
        }
    }

    Err(ParseError::NoSupportedPackageManager)
}

#[cfg(target_os = "macos")]
pub fn which() -> Result<PackageManager, ParseError> {
    let commands = [
        ("brew", vec!["--version"]),
        ("cargo", vec!["--version"]),
        ("go", vec!["version"]),
        ("uv", vec!["--version"]),
    ];

    for (cmd, args) in &commands {
        let output = Command::new(*cmd).args(args).output();

        if output.is_ok() {
            match *cmd {
                "brew" => return Ok(PackageManager::Homebrew),
                "cargo" => return Ok(PackageManager::Cargo),
                "go" => return Ok(PackageManager::Go),
                "uv" => return Ok(PackageManager::Uv),
                _ => {}
            }
        }
    }

    Err(ParseError::NoSupportedPackageManager)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn which() -> Result<PackageManager, ParseError> {
    for (manager, cmd, arg) in [
        (PackageManager::Cargo, "cargo", "--version"),
        (PackageManager::Go, "go", "version"),
        (PackageManager::Uv, "uv", "--version"),
    ] {
        if Command::new(cmd).arg(arg).output().is_ok() {
            return Ok(manager);
        }
    }
    Err(ParseError::NoSupportedPackageManager)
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
    fn test_display_for_each_package_manager_variant() {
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
            assert_eq!(manager.to_string(), expected);
        }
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
            vec![PackageManager::Opkg.binary(), "install"]
        );
        assert_eq!(
            PackageManager::Synopkg.install_command(),
            vec![PackageManager::Synopkg.binary(), "install_from_server"]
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
