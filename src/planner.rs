// Pets configuration file validator and planner. Given a list of in-memory PetsFile(s),
// see if our sanity constraints are met. For example, we do not want multiple
// files to be installed to the same destination path. Also, all validation
// commands must succeed.

use crate::{
    actions::{self, Package, package_manager::PackageManager},
    pet_files::PetsFile,
};
use std::collections::{HashMap, HashSet};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("duplicate definition for '{dest}': '{src}' and '{other}'")]
pub struct DuplicateDefinitionError {
    dest: String,
    src: String,
    other: String,
}

impl DuplicateDefinitionError {
    pub fn new(dest: String, src: String, other: String) -> Self {
        Self { dest, src, other }
    }
}

/// validates assumptions that must hold across all configuration files.
pub fn check_global_constraints(files: &[PetsFile]) -> Result<(), DuplicateDefinitionError> {
    let mut seen: HashMap<String, &PetsFile> = HashMap::new();

    for pf in files {
        let dest = pf.destination();
        match seen.entry(dest) {
            std::collections::hash_map::Entry::Occupied(entry) => {
                return Err(DuplicateDefinitionError::new(
                    entry.key().clone(),
                    pf.source().to_owned(),
                    entry.get().source().to_owned(),
                ));
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(pf);
            }
        }
    }

    Ok(())
}

pub fn plan_actions(files: Vec<PetsFile>) -> Result<Vec<actions::Action>, actions::ActionError> {
    // Check validation errors in individual files. At this stage, the
    // command in the "pre" validation directive may not be installed yet.
    // An error in one file means we're gonna skip it but proceed with the rest.
    // DSM queries can fail because of permissions or missing Entware. Do not
    // silently skip those files and report success, or assume a query failure
    // means a package needs reinstalling.
    for pkg in files.iter().flat_map(PetsFile::packages) {
        if pkg.package_manager.is_dsm_manager() {
            pkg.is_valid()?;
        }
    }
    let good_pets = files
        .into_iter()
        .filter(PetsFile::is_valid)
        .collect::<Vec<_>>();

    // Determines a list of packages that need to be installed.
    let mut pkgs = HashSet::new();
    for pkg in good_pets.iter().flat_map(PetsFile::packages) {
        let needs_install = match pkg.is_installed() {
            Ok(installed) => !installed,
            Err(error) if pkg.package_manager.is_dsm_manager() => return Err(error),
            Err(error) => {
                matches!(pkg.package_manager, PackageManager::Go | PackageManager::Uv)
                    || !matches!(error, actions::ActionError::NoPackageManager)
            }
        };
        if needs_install {
            pkgs.insert(pkg.clone());
        }
    }

    // Generate the list of actions to perform.
    let trigger_actions = good_pets
        .iter()
        .flat_map(Into::<Vec<actions::Action>>::into);
    Ok(plan_package_installations(pkgs)
        .into_iter()
        .chain(trigger_actions)
        .collect())
}

fn plan_package_installations(pkgs: HashSet<Package>) -> Vec<actions::Action> {
    let mut packages: HashMap<PackageManager, Vec<String>> = HashMap::new();
    for pkg in pkgs {
        let name = if pkg.package_manager == PackageManager::Go && !pkg.name.contains('@') {
            format!("{}@latest", pkg.name)
        } else {
            pkg.name
        };
        packages.entry(pkg.package_manager).or_default().push(name);
    }

    let mut packages: Vec<_> = packages.into_iter().collect();
    packages.sort_by_key(|(manager, _)| matches!(manager, PackageManager::Go | PackageManager::Uv));
    packages
        .into_iter()
        .flat_map(|(manager, packages)| {
            // synopkg and uv accept one package per install; versioned Go
            // commands cannot batch packages from different modules or versions.
            let batches = if matches!(
                manager,
                PackageManager::Go | PackageManager::Uv | PackageManager::Synopkg
            ) {
                packages.into_iter().map(|package| vec![package]).collect()
            } else {
                vec![packages]
            };
            batches.into_iter().map(move |packages| {
                let args = manager
                    .install_command()
                    .into_iter()
                    .chain(packages)
                    .collect();
                if manager.requires_sudo() {
                    actions::Action::command_with_sudo(actions::Cause::Pkg, args)
                } else {
                    actions::Action::command(actions::Cause::Pkg, args)
                }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, io::Write};
    use tempfile::tempdir;

    fn make_pets_file(
        dir: &std::path::Path,
        name: &str,
        destfile: &str,
    ) -> Result<PetsFile, crate::pet_files::ParseError> {
        let path = dir.join(name);
        let mut file = File::create(&path)?;
        writeln!(file, "# pets: destfile={destfile}")?;
        writeln!(file, "body")?;
        PetsFile::from_path(&path, PackageManager::Cargo)
    }

    #[test]
    fn installs_go_and_uv_tools_individually() {
        let packages = [
            "go:github.com/junegunn/fzf",
            "go:golang.org/x/tools/cmd/goimports@v0.30.0",
            "uv:ruff",
            "uv:llm==0.23",
            "uv:ruff",
        ]
        .into_iter()
        .map(|spec| Package::new(spec, PackageManager::Apt))
        .collect();
        let actions = plan_package_installations(packages);
        let commands: HashSet<_> = actions
            .into_iter()
            .map(|action| action.to_string())
            .collect();
        assert_eq!(commands.len(), 4);
        for command in [
            "go install github.com/junegunn/fzf@latest",
            "go install golang.org/x/tools/cmd/goimports@v0.30.0",
            "uv tool install ruff",
            "uv tool install llm==0.23",
        ] {
            assert!(
                commands.iter().any(|planned| planned.ends_with(command)),
                "missing {command}: {commands:?}"
            );
        }
        assert!(commands.iter().all(|command| !command.contains("sudo")));
    }

    #[test]
    fn synopkg_installs_one_id_at_a_time_with_sudo() {
        let packages = ["synopkg:Git", "synopkg:ContainerManager", "synopkg:Git"]
            .into_iter()
            .map(|spec| Package::new(spec, PackageManager::Opkg))
            .collect();
        let actions = plan_package_installations(packages);
        assert_eq!(actions.len(), 2);
        for name in ["Git", "ContainerManager"] {
            let command = format!(
                "sudo {} install_from_server {name}",
                PackageManager::Synopkg.binary()
            );
            assert!(
                actions
                    .iter()
                    .any(|action| action.to_string().ends_with(&command))
            );
        }
    }

    #[test]
    fn opkg_batches_packages_with_sudo() {
        let packages = ["opkg:git", "opkg:curl"]
            .into_iter()
            .map(|spec| Package::new(spec, PackageManager::Synopkg))
            .collect();
        let actions = plan_package_installations(packages);
        assert_eq!(actions.len(), 1);
        let command = actions[0].to_string();
        assert!(command.contains(&format!("sudo {} install", PackageManager::Opkg.binary())));
        assert!(command.contains("git"));
        assert!(command.contains("curl"));
    }

    #[test]
    fn still_batches_native_packages() {
        let packages = ["git", "curl"]
            .into_iter()
            .map(|spec| Package::new(spec, PackageManager::Apt))
            .collect();
        let actions = plan_package_installations(packages);
        assert_eq!(actions.len(), 1);
        let command = actions[0].to_string();
        assert!(command.contains("sudo apt-get -y install"));
        assert!(command.contains("git"));
        assert!(command.contains("curl"));
    }

    #[test]
    fn test_check_global_constraints_ok_when_no_duplicate_destfiles() {
        let tmp = tempdir().unwrap();
        let file1 = make_pets_file(tmp.path(), "a.conf", "/tmp/pets-test-a").unwrap();
        let file2 = make_pets_file(tmp.path(), "b.conf", "/tmp/pets-test-b").unwrap();

        let result = check_global_constraints(&[file1, file2]);
        assert!(result.is_ok());
    }

    #[test]
    fn test_check_global_constraints_err_on_duplicate_destfiles() {
        let tmp = tempdir().unwrap();
        let file1 = make_pets_file(tmp.path(), "a.conf", "/tmp/pets-test-dup").unwrap();
        let file2 = make_pets_file(tmp.path(), "b.conf", "/tmp/pets-test-dup").unwrap();

        let err = check_global_constraints(&[file1, file2]).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("duplicate definition for '/tmp/pets-test-dup'"));
        assert!(msg.contains("a.conf") || msg.contains("b.conf"));
    }

    #[test]
    fn test_duplicate_definition_error_display() {
        let err = DuplicateDefinitionError::new(
            "/etc/example".to_string(),
            "/pets/a".to_string(),
            "/pets/b".to_string(),
        );

        assert_eq!(
            err.to_string(),
            "duplicate definition for '/etc/example': '/pets/a' and '/pets/b'"
        );
    }
}
