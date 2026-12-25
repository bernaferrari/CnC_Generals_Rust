//! Fail-closed writable-path admission for the native developer probe only.
//! No Engine, Recorder, Tokio runtime or published asset manager is constructed here.
use super::CnCGameEngine;
use anyhow::{Context, ensure};
use std::path::{Component, Path};

fn private_destination(root: &Path, candidate: &Path) -> anyhow::Result<()> {
    ensure!(
        candidate.is_absolute(),
        "probe destination must be absolute: {}",
        candidate.display()
    );
    ensure!(
        !candidate
            .components()
            .any(|part| matches!(part, Component::ParentDir)),
        "probe destination contains parent traversal: {}",
        candidate.display()
    );
    ensure!(
        candidate.starts_with(root),
        "probe refuses external writable destination: {}",
        candidate.display()
    );
    // Reject every preexisting symlink component, including a dangling leaf.
    let mut prefix = std::path::PathBuf::new();
    for part in candidate.components() {
        prefix.push(part.as_os_str());
        if let Ok(metadata) = std::fs::symlink_metadata(&prefix) {
            ensure!(
                !metadata.file_type().is_symlink(),
                "probe writable path contains symlink: {}",
                prefix.display()
            );
        }
    }
    Ok(())
}

fn admitted_options(
    root: &Path,
    texts: &[String],
    explicit: Option<&Path>,
) -> anyhow::Result<std::path::PathBuf> {
    if let Some(explicit) = explicit {
        let (directory, _) =
            crate::config::GlobalData::startup_options_from_texts(texts, Some(explicit))?;
        private_destination(root, &directory.join("Options.ini"))?;
        return Ok(directory);
    }
    for count in 1..=texts.len() {
        let (directory, _) =
            crate::config::GlobalData::camera_startup_options_from_texts(&texts[..count])?;
        private_destination(root, &directory.join("Options.ini"))?;
    }
    let (directory, _) = crate::config::GlobalData::camera_startup_options_from_texts(texts)?;
    private_destination(root, &directory.join("Options.ini"))?;
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writable_paths_reject_external_and_parent_traversal() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join("probe-admission-unit");
        assert!(private_destination(&root, &root.join("userdata/Options.ini")).is_ok());
        assert!(private_destination(&root, &root.join("../Options.ini")).is_err());
        assert!(private_destination(&root, &root.with_file_name("foreign/Options.ini")).is_err());
        assert!(private_destination(&root, Path::new("Options.ini")).is_err());
    }
    #[test]
    fn authored_external_options_is_rejected_even_when_later_override_is_private() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        let safe = format!(
            "[Paths]\nUserDataPath = {}\n",
            root.join("userdata").display()
        );
        assert_eq!(
            admitted_options(&root, &[safe.clone()], None).unwrap(),
            root.join("userdata")
        );
        let external = format!(
            "[Paths]\nUserDataPath = {}\n",
            root.parent().unwrap().join("foreign").display()
        );
        assert!(admitted_options(&root, &[external, safe], None).is_err());
    }
    #[test]
    fn authored_relative_options_resolves_in_current_private_directory() {
        // The production decoder resolves relative Paths against the driving
        // process CWD before private admission. No process CWD/env mutation.
        let cwd = std::env::current_dir().unwrap();
        let source = "[Paths]\nUserDataPath = UserData\n".to_owned();
        assert_eq!(
            admitted_options(&cwd, &[source], None).unwrap(),
            cwd.join("UserData")
        );
        let traversal = "[Paths]\nUserDataPath = ../Foreign\n".to_owned();
        assert!(admitted_options(&cwd, &[traversal], None).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn writable_paths_reject_symlink_escape_before_any_write() {
        let root = tempfile::tempdir().unwrap();
        let foreign = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(foreign.path(), root.path().join("userdata")).unwrap();
        assert!(
            private_destination(root.path(), &root.path().join("userdata/Options.ini")).is_err()
        );
        assert!(!foreign.path().join("Options.ini").exists());
    }
}
