use crate::{
    actions::{Action, Cause},
    manifest::resolve_path,
    pet_files::ParseError,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

/// A dedicated, Pets-managed virtual environment, not the system Python.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PythonEnvironment {
    pub path: String,
    pub python: String,
    pub packages: Vec<String>,
    #[serde(default)]
    pub default: bool,
}

struct State {
    path: PathBuf,
    python: PathBuf,
    stamp: PathBuf,
    digest: String,
    current: bool,
    recreate: bool,
}

impl PythonEnvironment {
    pub fn plan(&self, root: &Path) -> Result<Vec<Action>, ParseError> {
        let state = self.state(root)?;
        if state.current {
            return Ok(vec![]);
        }

        let mut install_python = vec![
            "uv".into(),
            "python".into(),
            "install".into(),
            self.python.clone(),
        ];
        if self.default {
            install_python.push("--default".into());
        }
        let mut actions = vec![Action::command_in(
            Cause::Pkg,
            install_python,
            root.to_path_buf(),
        )];
        if !state.python.is_file() || state.recreate {
            let mut venv = vec![
                "uv".into(),
                "venv".into(),
                "--python".into(),
                self.python.clone(),
            ];
            if state.recreate {
                venv.push("--clear".into());
            }
            venv.push(state.path.to_string_lossy().into_owned());
            actions.push(Action::command_in(Cause::Pkg, venv, root.to_path_buf()));
        }
        let install = ["uv", "pip", "install", "--upgrade", "--python"]
            .map(str::to_string)
            .into_iter()
            .chain(std::iter::once(state.python.to_string_lossy().into_owned()))
            .chain(self.packages.iter().cloned())
            .collect();
        actions.push(Action::stateful_command(
            Cause::Pkg,
            install,
            root.to_path_buf(),
            state.stamp,
            format!("{}\n", state.digest),
        ));
        Ok(actions)
    }

    pub fn is_current(&self, root: &Path) -> Result<bool, ParseError> {
        Ok(self.state(root)?.current)
    }

    pub fn resolved_path(&self, root: &Path) -> PathBuf {
        // Match the standard XDG data-directory fallback used by Neovim.
        let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let path = if let Some(relative) = self.path.strip_prefix("$XDG_DATA_HOME/") {
            let data = env::var_os("XDG_DATA_HOME")
                .filter(|value| !value.is_empty())
                .map_or_else(|| resolve_path(&root, "~/.local/share"), PathBuf::from);
            data.join(relative)
        } else {
            resolve_path(&root, &self.path)
        };
        std::path::absolute(&path).unwrap_or(path)
    }

    fn state(&self, root: &Path) -> Result<State, ParseError> {
        self.validate(root)?;
        let path = self.resolved_path(root);
        let python = path.join("bin/python");
        let stamp = path.join(".pets-python-environment.sha256");
        if path.is_symlink() {
            return Err(invalid(
                root,
                format!(
                    "'{}' is a symlink; refusing to manage it as a virtual environment",
                    path.display()
                ),
            ));
        }
        if path.exists() && !path.join("pyvenv.cfg").is_file() {
            return Err(invalid(
                root,
                format!(
                    "'{}' exists but is not a virtual environment",
                    path.display()
                ),
            ));
        }
        let version_matches = python.is_file()
            && Command::new(&python)
                .arg("--version")
                .output()
                .is_ok_and(|output| {
                    output.status.success()
                        && python_version_matches(
                            &String::from_utf8_lossy(&output.stdout),
                            &self.python,
                        )
                });
        let recreate = path.exists() && !version_matches;
        if recreate && !stamp.is_file() {
            return Err(invalid(
                root,
                format!(
                    "'{}' uses a different Python version and is not Pets-managed; refusing to clear it",
                    path.display()
                ),
            ));
        }

        let mut hasher = Sha256::new();
        for value in std::iter::once(self.python.as_str())
            .chain(std::iter::once(if self.default {
                "default"
            } else {
                "not-default"
            }))
            .chain(self.packages.iter().map(String::as_str))
        {
            hasher.update((value.len() as u64).to_le_bytes());
            hasher.update(value.as_bytes());
        }
        let digest = crate::manifest::hex_digest(&hasher.finalize());
        let current = version_matches
            && fs::read_to_string(&stamp).is_ok_and(|value| value.trim() == digest)
            && self.packages_are_installed(&python)
            && (!self.default || self.default_is_current());
        Ok(State {
            path,
            python,
            stamp,
            digest,
            current,
            recreate,
        })
    }

    fn packages_are_installed(&self, python: &Path) -> bool {
        let Ok(output) = Command::new("uv")
            .args(["pip", "freeze", "--python"])
            .arg(python)
            .output()
        else {
            return false;
        };
        if !output.status.success()
            || !python_packages_match(&String::from_utf8_lossy(&output.stdout), &self.packages)
        {
            return false;
        }
        Command::new("uv")
            .args(["pip", "check", "--python"])
            .arg(python)
            .output()
            .is_ok_and(|output| output.status.success())
    }

    fn default_is_current(&self) -> bool {
        let Ok(output) = Command::new("uv").args(["python", "dir", "--bin"]).output() else {
            return false;
        };
        if !output.status.success() {
            return false;
        }
        let bin = String::from_utf8_lossy(&output.stdout);
        if bin.trim().is_empty() {
            return false;
        }
        ["python", "python3"].into_iter().all(|name| {
            Command::new(Path::new(bin.trim()).join(name))
                .arg("--version")
                .output()
                .is_ok_and(|output| {
                    output.status.success()
                        && python_version_matches(
                            &String::from_utf8_lossy(&output.stdout),
                            &self.python,
                        )
                })
        })
    }

    fn validate(&self, root: &Path) -> Result<(), ParseError> {
        let parts: Vec<_> = self.python.split('.').collect();
        if !(2..=3).contains(&parts.len())
            || parts
                .iter()
                .any(|part| part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()))
        {
            return Err(invalid(
                root,
                "python must be a major.minor or major.minor.patch version".into(),
            ));
        }
        if self.path.trim().is_empty()
            || self.resolved_path(root).parent().is_none()
            || self
                .resolved_path(root)
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return Err(invalid(
                root,
                "python environment path must name a dedicated directory".into(),
            ));
        }
        if self.packages.is_empty() || self.packages.iter().any(|spec| !valid_python_package(spec))
        {
            return Err(invalid(
                root,
                "python environment packages must be names or exact name==version pins".into(),
            ));
        }
        Ok(())
    }
}

fn invalid(root: &Path, message: String) -> ParseError {
    ParseError::InvalidManifest {
        path: root.join(crate::manifest::FILE_NAME),
        message,
    }
}

fn python_version_matches(output: &str, requested: &str) -> bool {
    output
        .trim()
        .strip_prefix("Python ")
        .is_some_and(|version| {
            version == requested
                || version
                    .strip_prefix(requested)
                    .is_some_and(|suffix| suffix.starts_with('.'))
        })
}

fn valid_python_package(spec: &str) -> bool {
    let (name, version) = spec
        .split_once("==")
        .map_or((spec, None), |(name, version)| (name, Some(version)));
    !name.is_empty()
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && version.is_none_or(|version| {
            !version.is_empty()
                && version
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_' | '!'))
        })
}

fn normalize_name(name: &str) -> String {
    name.split(['-', '_', '.'])
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

fn python_packages_match(output: &str, requested: &[String]) -> bool {
    requested.iter().all(|spec| {
        let (name, version) = spec
            .split_once("==")
            .map_or((spec.as_str(), None), |(name, version)| {
                (name, Some(version))
            });
        output.lines().filter_map(|line| line.split_once("==")).any(
            |(installed, installed_version)| {
                normalize_name(installed) == normalize_name(name)
                    && version.is_none_or(|version| version == installed_version)
            },
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn provider() -> PythonEnvironment {
        PythonEnvironment {
            path: "provider".into(),
            python: "3.12".into(),
            packages: vec!["pynvim".into()],
            default: true,
        }
    }

    #[test]
    fn plans_missing_provider_in_order() {
        let root = tempdir().unwrap();
        let actions = provider().plan(root.path()).unwrap();
        assert_eq!(actions.len(), 3);
        let commands: Vec<_> = actions.iter().map(ToString::to_string).collect();
        assert!(commands[0].contains("uv python install 3.12 --default"));
        assert!(commands[1].contains("uv venv --python 3.12"));
        assert!(commands[1].contains(root.path().join("provider").to_str().unwrap()));
        assert!(commands[2].contains("uv pip install --upgrade --python"));
        assert!(commands[2].ends_with("provider/bin/python pynvim)"));
        assert!(commands.iter().all(|command| !command.contains("sudo")));
    }

    #[test]
    fn rejects_unsafe_targets_and_invalid_specs() {
        let root = tempdir().unwrap();
        for path in ["", "/"] {
            let mut env = provider();
            env.path = path.into();
            assert!(env.plan(root.path()).is_err());
        }
        let mut env = provider();
        env.path = root.path().to_string_lossy().into_owned();
        assert!(env.plan(root.path()).is_err());
        for python in ["", "3", "--clear", "3.12.*"] {
            let mut env = provider();
            env.python = python.into();
            assert!(env.plan(root.path()).is_err());
        }
        for spec in ["", "--system", "pynvim>=0.5", "pynvim=="] {
            assert!(!valid_python_package(spec));
        }
        assert!(valid_python_package("pynvim==0.5.2"));
    }

    #[test]
    fn matches_python_versions_on_component_boundaries() {
        assert!(python_version_matches("Python 3.12.9\n", "3.12"));
        assert!(python_version_matches("Python 3.12.9", "3.12.9"));
        assert!(!python_version_matches("Python 3.12.90", "3.12.9"));
        assert!(!python_version_matches("Python 3.13.1", "3.12"));
    }

    #[test]
    fn detects_missing_packages_and_changed_pins() {
        let installed = "pynvim==0.5.2\nmsgpack==1.1.0\nmy-tool==1.0\n";
        assert!(python_packages_match(
            installed,
            &["pynvim".into(), "MY_Tool==1.0".into()]
        ));
        assert!(!python_packages_match(installed, &["pynvim==0.5.1".into()]));
        assert!(!python_packages_match(installed, &["missing".into()]));
    }
}
