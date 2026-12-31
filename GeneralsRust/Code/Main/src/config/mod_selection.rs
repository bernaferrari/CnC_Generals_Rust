//! Optional per-profile selection. Explicit -mod always wins. Save just the
//! installed entry name, then resolve it again at the next launch.
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const SELECTION: &str = "SelectedMod.txt";
/// Saved in place of a name when every installed mod plays together.
const ALL: &str = "*";

/// The mods a selection stands for, lowest priority first. The `Mods` folder
/// itself is everything in it, in name order, so later names win.
pub(crate) fn layers(path: &Path) -> Vec<PathBuf> {
    if !path.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Mods")) {
        return vec![path.to_owned()];
    }
    let mut found: Vec<_> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().is_some_and(|name| !name.to_string_lossy().starts_with('.'))
                && matches!(kind(path), Ok(Some(_)))
        })
        .collect();
    found.sort_by_cached_key(|path| path.to_string_lossy().to_lowercase());
    found
}

#[derive(Default)]
pub(crate) struct ModSelection {
    root: PathBuf,
    entries: Vec<(String, String)>,
    issues: Vec<String>,
    saved: Option<String>,
    pub(crate) selected: usize,
}

// Keep the Options scan cheap. Only parse the full index for the chosen
// archive, using the same Common reader as ArchiveFileSystem::mount_user_mod.
fn archive_header(path: &Path) -> Result<(u32, u32, u64), String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let mut header = [0u8; 16];
    file.read_exact(&mut header)
        .map_err(|_| "Incomplete BIG header. Download the archive again.")?;
    match &header[..4] {
        b"BIGF" => (),
        b"BIG4" => return Err("BIG4 is unsupported. Use a Zero Hour BIGF archive.".into()),
        _ if header.starts_with(b"PK") => {
            return Err("Extract the ZIP first, then choose its BIG or folder.".into());
        }
        _ => return Err("Expected a Zero Hour BIGF archive. Check the file format.".into()),
    }
    let count = u32::from_be_bytes([header[8], header[9], header[10], header[11]]);
    let first = u32::from_be_bytes([header[12], header[13], header[14], header[15]]);
    // Each entry needs two u32s and at least a terminating NUL.
    if count == 0 || u64::from(first) < 16 + 9 * u64::from(count) || u64::from(first) > len {
        return Err("Empty or incomplete BIG directory. Check the download.".into());
    }
    Ok((count, first, len))
}

pub(crate) fn check_archive(path: &Path) -> Result<(), String> {
    let (_, first, len) = archive_header(path)?;
    let mut archive = game_engine::common::system::big_file_system::BigFile::new();
    archive
        .open(path)
        .map_err(|e| format!("Cannot read the BIG directory. {e}"))?;
    if let Some(entry) = archive.entries().iter().find(|entry| {
        entry.filename.is_empty()
            || entry.offset < first
            || u64::from(entry.offset) + u64::from(entry.size) > len
    }) {
        return Err(format!(
            "Invalid BIG entry {:?}. Check the download.",
            entry.filename
        ));
    }
    Ok(())
}

fn kind(path: &Path) -> Result<Option<String>, String> {
    let metadata = path.symlink_metadata().map_err(|e| e.to_string())?;
    if metadata.is_dir() {
        let loose = path.join("Data").is_dir() || path.join("Art").is_dir();
        let mut packs = 0;
        let mut invalid = None;
        for entry in fs::read_dir(path).map_err(|e| e.to_string())?.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_file())
                && entry
                    .path()
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("big"))
            {
                match archive_header(&entry.path()) {
                    Ok(_) => packs += 1,
                    Err(error) => {
                        invalid.get_or_insert_with(|| {
                            format!("{} · {error}", entry.file_name().to_string_lossy())
                        });
                    }
                }
            }
        }
        return match (loose, packs, invalid) {
            (false, 0, Some(error)) => Err(error),
            (false, 0, None) => Err("Choose a folder containing Data, Art or BIG files.".into()),
            (_, _, Some(_)) => Ok(Some("folder · check BIG files".into())),
            (true, 0, _) => Ok(Some("folder".into())),
            (true, _, _) => Ok(Some(format!("folder + {packs} BIG"))),
            (false, _, _) => Ok(Some(format!("{packs} BIG"))),
        };
    }
    if !metadata.is_file() {
        return Ok(None);
    }
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    match ext.to_ascii_lowercase().as_str() {
        "big" => archive_header(path).map(|(count, _, _)| {
            Some(format!(
                "BIG · {count} {}",
                if count == 1 { "file" } else { "files" }
            ))
        }),
        "zip" | "rar" | "7z" => {
            Err("Extract the package first, then choose its BIG or folder.".into())
        }
        _ => Ok(None),
    }
}

impl ModSelection {
    #[cfg(any(test, gpui_menu_native))]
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
        let issue = if self.selected == 0
            && self.saved.as_deref() != Some(ALL)
            && self.saved.is_some()
            && self
                .entries
                .iter()
                .all(|(name, _)| Some(name) != self.saved.as_ref())
        {
            "Saved mod unavailable. Zero Hour will start instead. "
        } else {
            ""
        };
        let detail = self.issues.first().map_or_else(
            || "Add a BIG or folder and reopen Options.".to_owned(),
            |first| {
                if self.issues.len() == 1 {
                    first.clone()
                } else {
                    format!("{first} (+{} more)", self.issues.len() - 1)
                }
            },
        );
        format!(
            "{issue}{detail} Restart to apply. Edited unit and weapon files load with the next match. -mod takes priority. {}",
            path.display()
        )
    }

    fn discover(root: &Path) -> Self {
        let saved = fs::read_to_string(root.join(SELECTION))
            .ok()
            .filter(|s| !s.is_empty());
        let mut issues = Vec::new();
        let mut entries: Vec<_> = fs::read_dir(root.join("Mods"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                if name.starts_with('.') || name.chars().any(char::is_control) {
                    return None;
                }
                match kind(&entry.path()) {
                    Ok(kind) => Some((name, kind?)),
                    Err(error) => {
                        issues.push(format!("{name} · {error}"));
                        None
                    }
                }
            })
            .collect();
        issues.sort();
        entries.sort_by_cached_key(|(name, _)| name.to_lowercase());
        let selected = entries
            .iter()
            .position(|(name, _)| Some(name) == saved.as_ref())
            .map_or(0, |i| i + 1);
        let selected = match saved.as_deref() {
            Some(ALL) if entries.len() > 1 => entries.len() + 1,
            _ => selected,
        };
        Self {
            root: root.into(),
            entries,
            issues,
            saved,
            selected,
        }
    }

    #[cfg(any(test, gpui_menu_native))]
    pub(crate) fn labels(&self) -> Vec<String> {
        std::iter::once("Zero Hour".to_owned())
            .chain(
                self.entries
                    .iter()
                    .map(|(name, kind)| format!("{name} · {kind}")),
            )
            .chain((self.entries.len() > 1).then(|| "All mods together · later names win".to_owned()))
            .collect()
    }

    #[cfg(any(test, gpui_menu_native))]
    pub(crate) fn choose(&mut self, index: usize) {
        if index < self.labels().len() {
            self.selected = index;
        }
    }

    fn name(&self) -> Option<&str> {
        if self.selected > self.entries.len() {
            return Some(ALL);
        }
        self.entries
            .get(self.selected.checked_sub(1)?)
            .map(|entry| entry.0.as_str())
    }

    #[cfg(any(test, gpui_menu_native))]
    pub(crate) fn save(&self) -> Result<(), String> {
        if self.saved.as_deref() == self.name() {
            return Ok(());
        }
        if let Some(name) = self.name().filter(|&name| name != ALL) {
            let path = self.root.join("Mods").join(name);
            match kind(&path) {
                Ok(Some(_)) if path.is_file() => {
                    check_archive(&path).map_err(|e| format!("{name} · {e}"))?
                }
                Ok(Some(_)) => (),
                Ok(None) => {
                    return Err("The selected mod has moved. Reopen Options to refresh.".into());
                }
                Err(e) => return Err(format!("{name} · {e}")),
            }
        }
        let mut file = tempfile::NamedTempFile::new_in(&self.root).map_err(|e| e.to_string())?;
        use std::io::Write;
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
            let mods = root.join("Mods");
            let path = if name == ALL { mods } else { mods.join(name) };
            if path.is_file()
                && let Err(error) = check_archive(&path)
            {
                log::warn!("Cannot load {name}. {error} Starting Zero Hour.");
                return;
            }
            if let Ok(path) = path.canonicalize()
                && let Some(path) = path.to_str()
            {
                args.use_profile_mod(path);
            }
        } else if catalog.saved.is_some() {
            log::warn!("{}", catalog.hint());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_member() -> Vec<u8> {
        let mut bytes = b"BIGF".to_vec();
        bytes.extend(27u32.to_le_bytes());
        bytes.extend(1u32.to_be_bytes());
        bytes.extend(26u32.to_be_bytes());
        bytes.extend(26u32.to_be_bytes());
        bytes.extend(1u32.to_be_bytes());
        bytes.extend(b"a\0x");
        bytes
    }

    #[test]
    fn chosen_archive_rechecks_content_before_save_and_launch() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("Mods/Pack.BIG");
        fs::create_dir(path.parent().unwrap()).unwrap();
        let mut bytes = single_member();
        fs::write(&path, &bytes).unwrap();
        let mut mods = ModSelection::open(root.path());
        assert!(mods.labels()[1].contains("1 file"));
        mods.choose(1);
        bytes.pop();
        fs::write(&path, &bytes).unwrap();
        assert!(mods.save().unwrap_err().contains("Invalid BIG entry"));
        assert!(!root.path().join(SELECTION).exists());
        fs::write(&path, single_member()).unwrap();
        mods.save().unwrap();
        fs::write(&path, bytes).unwrap();
        let mut args = crate::command_line::CommandLineArgs::default();
        ModSelection::apply(root.path(), &mut args);
        assert!(args.mod_name.is_none());
        fs::remove_file(path).unwrap();
        assert!(
            ModSelection::open(root.path())
                .hint()
                .contains("Saved mod unavailable")
        );
    }

    #[test]
    fn common_loader_format_and_unpacked_mod_guidance_match_options() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Mods");
        fs::create_dir(&dir).unwrap();
        let mut bytes = single_member();
        bytes[..4].copy_from_slice(b"BIG4");
        fs::write(dir.join("A.big"), bytes).unwrap();
        fs::write(dir.join("B.zip"), b"zip").unwrap();
        let mods = ModSelection::open(root.path());
        assert_eq!(mods.labels(), ["Zero Hour"]);
        assert!(mods.hint().contains("BIG4"));
        assert!(mods.hint().contains("+1 more"));
        fs::remove_file(dir.join("A.big")).unwrap();
        assert!(ModSelection::open(root.path()).hint().contains("Extract"));
    }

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
