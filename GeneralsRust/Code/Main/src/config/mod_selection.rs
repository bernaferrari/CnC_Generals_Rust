//! Optional per-profile selection. Explicit -mod always wins. Save just the
//! installed entry name, then resolve it again at the next launch.
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const SELECTION: &str = "SelectedMod.txt";

#[derive(Default)]
pub(crate) struct ModSelection {
    root: PathBuf,
    entries: Vec<(String, &'static str)>,
    saved: Option<String>,
    pub(crate) selected: usize,
}

fn kind(path: &Path) -> Option<&'static str> {
    let metadata = path.symlink_metadata().ok()?;
    if metadata.is_dir() {
        if path.join("Data").is_dir() || path.join("Art").is_dir() {
            return Some("folder");
        }
        return fs::read_dir(path)
            .ok()?
            .flatten()
            .any(|f| f.file_type().is_ok_and(|t| t.is_file()) && kind(&f.path()).is_some())
            .then_some("archive pack");
    }
    if !metadata.is_file() || !path.extension()?.eq_ignore_ascii_case("big") {
        return None;
    }
    let mut header = [0u8; 16];
    fs::File::open(path).ok()?.read_exact(&mut header).ok()?;
    let entries = u32::from_be_bytes(header[8..12].try_into().ok()?);
    let end = u32::from_be_bytes(header[12..16].try_into().ok()?);
    (matches!(&header[..4], b"BIGF" | b"BIG4")
        && entries > 0
        && end >= 16
        && u64::from(end) <= metadata.len())
    .then_some("BIG")
}

impl ModSelection {
    pub(crate) fn open(root: &Path) -> Self {
        // A read-only profile can still list and use existing mods.
        let _ = fs::create_dir_all(root.join("Mods"));
        Self::discover(root)
    }

    pub(crate) fn hint(&self) -> String {
        let path = self.root.join("Mods");
        if !path.is_dir() {
            return format!(
                "Could not open {}. Check profile permissions.",
                path.display()
            );
        }
        format!(
            "Add a BIG archive or mod folder to {} and reopen Options. Restart to apply. An explicit -mod takes priority.",
            path.display()
        )
    }

    fn discover(root: &Path) -> Self {
        let saved = fs::read_to_string(root.join(SELECTION))
            .ok()
            .filter(|s| !s.is_empty());
        let mut entries: Vec<_> = fs::read_dir(root.join("Mods"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                if name.starts_with('.') || name.chars().any(char::is_control) {
                    return None;
                }
                Some((name, kind(&entry.path())?))
            })
            .collect();
        entries.sort_by_cached_key(|(name, _)| name.to_lowercase());
        let selected = entries
            .iter()
            .position(|(name, _)| Some(name) == saved.as_ref())
            .map_or(0, |i| i + 1);
        Self {
            root: root.into(),
            entries,
            saved,
            selected,
        }
    }

    pub(crate) fn labels(&self) -> Vec<String> {
        std::iter::once("Zero Hour".to_owned())
            .chain(
                self.entries
                    .iter()
                    .map(|(name, kind)| format!("{name} · {kind}")),
            )
            .collect()
    }

    pub(crate) fn choose(&mut self, index: usize) {
        if index <= self.entries.len() {
            self.selected = index;
        }
    }

    fn name(&self) -> Option<&str> {
        self.entries
            .get(self.selected.checked_sub(1)?)
            .map(|entry| entry.0.as_str())
    }

    pub(crate) fn save(&self) -> Result<(), String> {
        if self.saved.as_deref() == self.name() {
            return Ok(());
        }
        if let Some(name) = self.name()
            && kind(&self.root.join("Mods").join(name)).is_none()
        {
            return Err("The selected mod has moved. Reopen Options to refresh.".into());
        }
        let mut file = tempfile::NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
        file.write_all(self.name().unwrap_or_default().as_bytes())
            .map_err(|e| e.to_string())?;
        file.persist(self.root.join(SELECTION))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn apply(root: &Path, args: &mut crate::command_line::CommandLineArgs) {
        if args.has_option("mod") || !root.join(SELECTION).is_file() {
            return;
        }
        let catalog = Self::discover(root);
        if let Some(name) = catalog.name() {
            let path = root.join("Mods").join(name);
            if let Ok(path) = path.canonicalize()
                && let Some(path) = path.to_str()
            {
                args.use_profile_mod(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_mod_is_explicit_reversible_and_bounded_to_installed_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let folder = root.join("Mods/Example/Data");
        fs::create_dir_all(&folder).unwrap();
        fs::write(root.join("Mods/broken.big"), "not a mod").unwrap();
        let mut mods = ModSelection::open(root);
        assert!(
            mods.hint()
                .contains(&root.join("Mods").display().to_string())
        );
        assert_eq!(mods.labels().len(), 2);
        mods.choose(1);
        mods.save().unwrap();
        let mut args = crate::command_line::CommandLineArgs::default();
        ModSelection::apply(root, &mut args);
        assert!(args.has_option("mod"));
        assert_eq!(
            Path::new(args.mod_dir.as_ref().unwrap()),
            folder.parent().unwrap().canonicalize().unwrap()
        );
        let mut explicit = crate::command_line::CommandLineArgs::default();
        explicit
            .options
            .insert("mod".into(), Some("override".into()));
        ModSelection::apply(root, &mut explicit);
        assert!(explicit.mod_dir.is_none());
        let mut next = ModSelection::discover(root);
        next.choose(0);
        next.save().unwrap();
        assert_eq!(ModSelection::discover(root).selected, 0);
        fs::write(root.join(SELECTION), "../outside").unwrap();
        assert_eq!(ModSelection::discover(root).selected, 0);
    }
}
