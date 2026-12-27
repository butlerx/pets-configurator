use crate::{actions, manifest::Manifest, pet_files, planner};
use std::{path::Path, process::ExitCode};

pub fn load_and_plan(conf_dir: &str) -> Result<Vec<actions::Action>, ExitCode> {
    let root = Path::new(conf_dir);
    let files = pet_files::load(root).map_err(|err| {
        log::error!("{err}");
        ExitCode::FAILURE
    })?;
    let manifest_actions = Manifest::load(root)
        .and_then(|manifest| {
            manifest.map_or_else(|| Ok(Vec::new()), |manifest| manifest.plan_actions(root))
        })
        .map_err(|err| {
            log::error!("{err}");
            ExitCode::FAILURE
        })?;

    log::info!("Found {} pets configuration files", files.len());
    if files.is_empty() && manifest_actions.is_empty() {
        log::info!("No pets configuration files or manifest actions found, exiting");
        return Ok(vec![]);
    }

    planner::check_global_constraints(&files).map_err(|err| {
        log::error!("{err}");
        ExitCode::FAILURE
    })?;

    // Native/toolchain packages must be installed before manifest resources
    // invoke tools such as uv, and all resources precede file post-hooks.
    let (packages, files): (Vec<_>, Vec<_>) = planner::plan_actions(files)
        .map_err(|err| {
            log::error!("{err}");
            ExitCode::FAILURE
        })?
        .into_iter()
        .partition(|action| action.cause() == actions::Cause::Pkg);
    Ok(packages
        .into_iter()
        .chain(manifest_actions)
        .chain(files)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};
    use tempfile::tempdir;

    #[test]
    fn load_and_plan_empty_dir_returns_empty() {
        let dir = tempdir().unwrap();
        let actions = load_and_plan(dir.path().to_str().unwrap()).unwrap();
        assert_eq!(actions.len(), 0);
    }

    #[test]
    fn load_and_plan_nonexistent_dir_returns_empty() {
        let result = load_and_plan("/tmp/pets-definitely-does-not-exist-xyz");
        assert!(result.is_ok());
        assert_eq!(result.unwrap().len(), 0);
    }

    #[test]
    fn load_and_plan_ignores_unmatched_duplicate_destinations() {
        let dir = tempdir().unwrap();
        let destination = dir.path().join("shared.conf");
        let current_os = if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        let unmatched_os = if cfg!(target_os = "macos") {
            "linux"
        } else {
            "macos"
        };
        fs::write(
            dir.path().join("matching.conf"),
            format!(
                "# pets: destfile={}\n# pets: when=os:{current_os}\n",
                destination.display()
            ),
        )
        .unwrap();
        fs::write(
            dir.path().join("ignored.conf"),
            format!(
                "# pets: destfile={}\n# pets: when=os:{unmatched_os}\n",
                destination.display()
            ),
        )
        .unwrap();

        assert!(load_and_plan(dir.path().to_str().unwrap()).is_ok());
    }

    #[test]
    fn load_and_plan_with_manifest_resource() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join(crate::manifest::FILE_NAME),
            "version = 1\n[[generated]]\nkind = \"completion\"\nshell = \"zsh\"\ntarget = \"completions/_pets\"\n",
        )
        .unwrap();

        let actions = load_and_plan(dir.path().to_str().unwrap()).unwrap();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].cause(), crate::actions::Cause::Generate);
    }

    #[test]
    fn load_and_plan_with_pets_file() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("test.conf");
        let mut f = fs::File::create(&file).unwrap();
        writeln!(f, "# pets: destfile=/tmp/pets-test-load-plan-output").unwrap();

        let actions = load_and_plan(dir.path().to_str().unwrap()).unwrap();
        assert_ne!(actions.len(), 0);

        let _ = fs::remove_file("/tmp/pets-test-load-plan-output");
    }
}
