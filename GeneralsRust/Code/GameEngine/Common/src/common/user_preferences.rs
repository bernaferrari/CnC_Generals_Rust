// user_preferences.rs - User preferences system (C++-faithful key/value store)

use crate::common::ini::ini_game_data::get_global_data;
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fs::{self, File};
#[cfg(not(target_arch = "wasm32"))]
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// User preference types
#[derive(Debug, Clone)]
pub enum PreferenceValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    String(String),
}

/// User preferences manager
#[derive(Debug, Default, Clone)]
pub struct UserPreferences {
    preferences: BTreeMap<String, String>,
    pub(crate) filename: Option<PathBuf>,
}

/// Exact replay-camera OptionPreferences decoder; independent of broad bool settings.
pub fn replay_camera_preference(raw: Option<&str>) -> bool {
    raw.is_none_or(|raw| raw.eq_ignore_ascii_case("yes"))
}
impl UserPreferences {
    /// OptionsMenu.cpp361-382: missing means true; only "yes" means true.
    pub fn save_camera_in_replays(&self) -> bool {
        replay_camera_preference(self.get_string("SaveCameraInReplays").map(String::as_str))
    }
    pub fn use_camera_in_replays(&self) -> bool {
        replay_camera_preference(self.get_string("UseCameraInReplays").map(String::as_str))
    }
    pub fn configured_path(&self) -> Option<&Path> {
        self.filename.as_deref()
    }

    pub fn new() -> Self {
        Self::default()
    }

    fn resolve_path(filename: &str) -> PathBuf {
        let path = Path::new(filename);
        if path.is_absolute() || (cfg!(target_arch = "wasm32") && path.has_root()) {
            return path.to_owned();
        }
        let base = get_global_data()
            .map(|data| data.read().get_path_user_data().to_string())
            .unwrap_or_default();
        let mut base = if base.is_empty() {
            "UserData/".to_string()
        } else {
            base
        };
        if !base.ends_with('/') && !base.ends_with('\\') {
            base.push('/');
        }
        Path::new(&base).join(filename)
    }

    fn load_entry(&mut self, line: &str) {
        let Some((key, value)) = line.split_once('=') else {
            return;
        };
        let (key, value) = (key.trim(), value.trim());
        if !key.is_empty() && !value.is_empty() {
            self.preferences.insert(key.to_string(), value.to_string());
        }
    }

    pub fn load(&mut self, filename: &str) -> bool {
        let path = Self::resolve_path(filename);
        self.filename = Some(path.clone());
        self.preferences.clear();

        #[cfg(target_arch = "wasm32")]
        {
            self.load_from_browser(&path).unwrap_or(false)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Ok(file) = File::open(path) else {
                return false;
            };
            for line in BufReader::new(file).lines().flatten() {
                self.load_entry(&line);
            }
            true
        }
    }

    pub fn write(&self) -> bool {
        let Some(path) = self.filename.as_ref() else {
            return false;
        };

        #[cfg(target_arch = "wasm32")]
        {
            self.save_to_browser(path).is_ok()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let Ok(mut file) = File::create(path) else {
                return false;
            };
            for (key, value) in &self.preferences {
                let _ = writeln!(file, "{} = {}", key, value);
            }
            true
        }
    }

    pub fn load_from_file(&mut self, file_path: &str) -> Result<(), std::io::Error> {
        let path = Self::resolve_path(file_path);
        self.filename = Some(path.clone());
        self.preferences.clear();

        #[cfg(target_arch = "wasm32")]
        self.load_from_browser(&path)?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let file = match File::open(path) {
                Ok(file) => file,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(err) => return Err(err),
            };
            for line in BufReader::new(file).lines() {
                self.load_entry(&line?);
            }
        }
        Ok(())
    }

    pub fn save_to_file(&self) -> Result<(), std::io::Error> {
        let Some(path) = self.filename.as_ref() else {
            return Err(std::io::Error::other("No filename configured"));
        };

        #[cfg(target_arch = "wasm32")]
        self.save_to_browser(path)?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = File::create(path)?;
            for (key, value) in &self.preferences {
                writeln!(file, "{} = {}", key, value)?;
            }
        }
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    fn load_from_browser(&mut self, path: &Path) -> std::io::Result<bool> {
        let text = browser_storage()?
            .get_item(&browser_preference_key(path))
            .map_err(|_| std::io::Error::other("Browser preference read failed"))?;
        let Some(text) = text else {
            return Ok(false);
        };
        for line in text.lines() {
            self.load_entry(line);
        }
        Ok(true)
    }

    #[cfg(target_arch = "wasm32")]
    fn save_to_browser(&self, path: &Path) -> std::io::Result<()> {
        use std::fmt::Write as _;

        let mut text = String::new();
        for (key, value) in &self.preferences {
            writeln!(text, "{} = {}", key, value)
                .map_err(|_| std::io::Error::other("Browser preference encoding failed"))?;
        }
        browser_storage()?
            .set_item(&browser_preference_key(path), &text)
            .map_err(|_| std::io::Error::other("Browser preference write failed"))
    }

    pub fn set_bool(&mut self, key: &str, value: bool) {
        self.preferences
            .insert(key.to_string(), if value { "1" } else { "0" }.to_string());
    }

    pub fn set_int(&mut self, key: &str, value: i32) {
        self.preferences.insert(key.to_string(), value.to_string());
    }

    pub fn set_float(&mut self, key: &str, value: f32) {
        self.preferences
            .insert(key.to_string(), format!("{}", value));
    }

    pub fn set_string(&mut self, key: &str, value: String) {
        self.preferences.insert(key.to_string(), value);
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        let value = self.get_string(key)?;
        let value = value.to_ascii_lowercase();
        Some(matches!(
            value.as_str(),
            "1" | "t" | "true" | "y" | "yes" | "ok"
        ))
    }

    pub fn get_int(&self, key: &str) -> Option<i32> {
        self.get_string(key)?.parse::<i32>().ok()
    }

    pub fn get_float(&self, key: &str) -> Option<f32> {
        self.get_string(key)?.parse::<f32>().ok()
    }

    pub fn get_string(&self, key: &str) -> Option<&String> {
        self.preferences.get(key)
    }

    pub fn get_string_or(&self, key: &str, default: &str) -> String {
        self.preferences
            .get(key)
            .cloned()
            .unwrap_or_else(|| default.to_string())
    }

    pub fn get_int_or(&self, key: &str, default: i32) -> i32 {
        self.get_int(key).unwrap_or(default)
    }

    pub fn get_bool_or(&self, key: &str, default: bool) -> bool {
        self.get_bool(key).unwrap_or(default)
    }

    pub fn entries(&self) -> impl Iterator<Item = (&String, &String)> {
        self.preferences.iter()
    }

    pub fn remove(&mut self, key: &str) -> Option<String> {
        self.preferences.remove(key)
    }

    pub fn clear(&mut self) {
        self.preferences.clear();
    }
}

/// C++ OptionsMenu.cpp:1708-1732 — exact `"Yes"`, empty/missing falls back to InGameUI.
pub fn scroll_anchor_pref_enabled(value: Option<&str>, fallback: bool) -> bool {
    match value {
        None | Some("") => fallback,
        Some(v) => v == "Yes",
    }
}

#[cfg(target_arch = "wasm32")]
fn browser_storage() -> std::io::Result<web_sys::Storage> {
    let unavailable = || std::io::Error::other("Browser preference storage unavailable");
    web_sys::window()
        .ok_or_else(unavailable)?
        .local_storage()
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)
}

#[cfg(target_arch = "wasm32")]
fn browser_preference_key(path: &Path) -> String {
    format!("generals.preferences:{}", path.display())
}

/// Options.ini Draw/MoveScrollAnchor with InGameUI.ini fallback (ctor FALSE).
pub fn load_rmb_scroll_anchor_preferences() -> (bool, bool) {
    let mut pref = UserPreferences::new();
    let _ = pref.load("Options.ini");
    let (ini_draw, ini_move) = crate::common::ini::ini_in_game_ui::get_in_game_ui_settings()
        .map(|s| (s.draw_rmb_scroll_anchor, s.move_rmb_scroll_anchor))
        .unwrap_or((false, false));
    (
        scroll_anchor_pref_enabled(
            pref.get_string("DrawScrollAnchor").map(String::as_str),
            ini_draw,
        ),
        scroll_anchor_pref_enabled(
            pref.get_string("MoveScrollAnchor").map(String::as_str),
            ini_move,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_set_values() {
        let mut prefs = UserPreferences::new();
        prefs.set_bool("fullscreen", true);
        prefs.set_int("width", 1920);
        prefs.set_string("player", "Nova".to_string());

        assert_eq!(prefs.get_bool("fullscreen"), Some(true));
        assert_eq!(prefs.get_int("width"), Some(1920));
        assert_eq!(
            prefs.get_string("player").cloned(),
            Some("Nova".to_string())
        );
    }

    #[test]
    fn scroll_anchor_pref_yes_or_empty_fallback_matches_cpp() {
        assert!(scroll_anchor_pref_enabled(Some("Yes"), false));
        assert!(!scroll_anchor_pref_enabled(Some("yes"), true));
        assert!(!scroll_anchor_pref_enabled(Some("No"), true));
        assert!(scroll_anchor_pref_enabled(None, true));
        assert!(scroll_anchor_pref_enabled(Some(""), true));
        assert!(!scroll_anchor_pref_enabled(Some(""), false));
    }

    #[test]
    fn write_emits_keys_in_asciistring_map_order() {
        // hq-x1j4u.1.51 — C++ PreferenceMap is std::map; write walks sorted keys.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs_order.ini");
        let mut prefs = UserPreferences::new();
        prefs.set_string("zeta", "z".into());
        prefs.set_string("alpha", "a".into());
        prefs.set_string("Middle", "m".into());
        prefs.filename = Some(path.clone());
        assert!(prefs.write());
        let body = std::fs::read_to_string(&path).unwrap();
        let keys: Vec<&str> = body
            .lines()
            .filter_map(|line| line.split_once('=').map(|(k, _)| k.trim()))
            .collect();
        assert_eq!(keys, vec!["Middle", "alpha", "zeta"]);
    }
}

#[cfg(test)]
mod replay_camera_tests {
    use super::*;
    #[test]
    fn replay_camera_preference_uses_original_yes_only_and_absent_true() {
        assert!(replay_camera_preference(None));
        for text in ["yes", "YES", "Yes"] {
            assert!(replay_camera_preference(Some(text)));
        }
        for text in ["true", "1", "t", "y", "ok", "no", "garbage", "", " yes "] {
            assert!(!replay_camera_preference(Some(text)), "{text}");
        }
        let mut owner = UserPreferences::new();
        let mut peer = UserPreferences::new();
        owner.set_string("UseCameraInReplays", "no".into());
        peer.set_string("SaveCameraInReplays", "no".into());
        assert!(!owner.use_camera_in_replays());
        assert!(owner.save_camera_in_replays());
        assert!(peer.use_camera_in_replays());
        assert!(!peer.save_camera_in_replays());
    }
}
