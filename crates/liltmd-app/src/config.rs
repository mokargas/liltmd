//! Persistent application configuration, recent files and workspace presets.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::{ThemeMode, TypographySettings};

pub const MAX_RECENT_FILES: usize = 12;

/// Filesystem locations used by the application.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub recovery_dir: PathBuf,
    pub themes_dir: PathBuf,
    pub data_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Self {
        let data_dir = ["LILTMD_DATA_DIR", "SEEMD_DATA_DIR"]
            .into_iter()
            .filter_map(std::env::var_os)
            .find(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::config_dir()
                    .or_else(dirs::data_dir)
                    .map(|root| profile_dir(&root))
                    .unwrap_or_else(|| std::env::temp_dir().join("liltmd"))
            });
        Self::from_dir(data_dir)
    }

    fn from_dir(data_dir: PathBuf) -> Self {
        let config_dir = data_dir.clone();
        Self {
            config_file: config_dir.join("config.json"),
            recovery_dir: data_dir.join("recovery"),
            themes_dir: data_dir.join("themes"),
            config_dir,
            data_dir,
        }
    }
}

fn profile_dir(root: &Path) -> PathBuf {
    // Reuse v0.1.0 profiles in place so recovery snapshots aren't duplicated.
    let current = root.join("liltmd");
    let legacy = root.join("seemd");
    if current.exists() || !legacy.is_dir() {
        return current;
    }
    let config = legacy.join("config.json");
    let recognized = if config.is_file() {
        fs::read(config)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|v| v["theme_family"].is_string() && v["recent_files"].is_array())
    } else {
        legacy.join("recovery").is_dir() || legacy.join("themes").is_dir()
    };
    if recognized {
        legacy
    } else {
        current
    }
}

/// Which groups are visible in the main toolbar.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ToolbarGroups {
    pub file: bool,
    pub edit: bool,
    pub format: bool,
    pub block: bool,
    pub insert: bool,
    pub workspace: bool,
}

impl Default for ToolbarGroups {
    fn default() -> Self {
        Self {
            file: true,
            edit: true,
            format: true,
            block: true,
            insert: true,
            workspace: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WindowConfig {
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub maximized: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 820.0,
            x: None,
            y: None,
            maximized: false,
        }
    }
}

/// Consume the whole field before validating it so a bad value cannot disrupt its siblings.
pub(crate) fn default_if_invalid<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Persisted user preferences.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub theme: ThemeMode,
    /// Theme family id: `liltmd`, `solarized`, `gruvbox`, … or `custom:<name>`.
    pub theme_family: String,
    pub typography: TypographySettings,
    #[serde(deserialize_with = "default_if_invalid")]
    pub ui_font: crate::fonts::UiFont,
    pub recent_files: Vec<PathBuf>,
    pub window: WindowConfig,
    /// Name of the workspace preset active at exit.
    pub active_preset: String,
    /// User-defined workspace presets: name → serialized dock layout.
    pub custom_presets: BTreeMap<String, serde_json::Value>,
    /// Serialized dock layout of the last session.
    pub last_layout: Option<serde_json::Value>,
    pub toolbar_visible: bool,
    /// Place the toolbar below the document instead of above it.
    pub toolbar_bottom: bool,
    /// Chrome density: 0 = compact, 1 = regular (default), 2 = roomy.
    pub toolbar_density: u8,
    pub toolbar_groups: ToolbarGroups,
    pub status_bar_visible: bool,
    pub sidebar_visible: bool,
    pub sidebar_tab: String,
    pub restore_session: bool,
    /// Disable UI animations (switch knob, drag overlays).
    pub reduce_motion: bool,
    pub sync_selection: bool,
    pub last_dir: Option<PathBuf>,
    pub show_welcome_on_start: bool,
    pub updates: crate::updates::Preferences,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            theme_family: "liltmd".into(),
            typography: TypographySettings::default(),
            ui_font: crate::fonts::UiFont::default(),
            recent_files: Vec::new(),
            window: WindowConfig::default(),
            active_preset: "Default".into(),
            custom_presets: BTreeMap::new(),
            last_layout: None,
            toolbar_visible: true,
            toolbar_bottom: false,
            toolbar_density: 1,
            toolbar_groups: ToolbarGroups::default(),
            status_bar_visible: true,
            sidebar_visible: true,
            sidebar_tab: "outline".into(),
            restore_session: true,
            reduce_motion: false,
            sync_selection: true,
            last_dir: None,
            show_welcome_on_start: true,
            updates: crate::updates::Preferences::default(),
        }
    }
}

impl Config {
    pub fn load(paths: &AppPaths) -> Self {
        let mut config: Self = match fs::read_to_string(&paths.config_file) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        if config.theme_family == "seemd" {
            config.theme_family = "liltmd".into();
        }
        config
    }

    /// Persist the configuration atomically. Failures are returned so the
    /// caller can surface a toast; the app never panics on config errors.
    pub fn save(&self, paths: &AppPaths) -> std::io::Result<()> {
        fs::create_dir_all(&paths.config_dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let tmp = paths.config_file.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &paths.config_file)?;
        Ok(())
    }

    pub fn touch_recent(&mut self, path: &Path) {
        let canonical = path.to_path_buf();
        self.recent_files.retain(|p| !same_path(p, &canonical));
        self.recent_files.insert(0, canonical);
        self.recent_files.truncate(MAX_RECENT_FILES);
    }

    pub fn remove_recent(&mut self, path: &Path) {
        self.recent_files.retain(|p| !same_path(p, path));
    }

    /// Recent files that still exist on disk.
    pub fn existing_recent(&self) -> Vec<&PathBuf> {
        self.recent_files.iter().filter(|p| p.exists()).collect()
    }

    pub fn set_dir(&mut self, path: &Path) {
        if let Some(parent) = path.parent() {
            self.last_dir = Some(parent.to_path_buf());
        }
    }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let norm = |p: &Path| p.to_string_lossy().replace('\\', "/").to_lowercase();
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_keeps_recovery_and_preferences_together() {
        let root = tempfile::tempdir().unwrap();
        let legacy = root.path().join("seemd");
        let current = root.path().join("liltmd");
        assert_eq!(profile_dir(root.path()), current);
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join("config.json"), "{}").unwrap();
        assert_eq!(profile_dir(root.path()), current);
        fs::write(
            legacy.join("config.json"),
            r#"{"theme_family":"seemd","recent_files":["notes.md"]}"#,
        )
        .unwrap();
        assert_eq!(profile_dir(root.path()), legacy);
        fs::create_dir_all(legacy.join("recovery")).unwrap();
        fs::write(legacy.join("recovery/draft.json"), "draft").unwrap();
        let paths = AppPaths::from_dir(profile_dir(root.path()));
        assert_eq!(paths.recovery_dir, legacy.join("recovery"));
        let cfg = Config::load(&paths);
        assert_eq!(cfg.theme_family, "liltmd");
        assert!(cfg.sync_selection);
        assert_eq!(cfg.recent_files, [PathBuf::from("notes.md")]);
        assert_eq!(cfg.updates, crate::updates::Preferences::default());
        cfg.save(&paths).unwrap();
        assert_eq!(Config::load(&paths), cfg);
        fs::create_dir(&current).unwrap();
        assert_eq!(profile_dir(root.path()), current);
    }

    #[test]
    fn interface_font_defaults_to_geist_unless_saved() {
        let older: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(older.ui_font, Config::default().ui_font);
        assert_eq!(older.ui_font, crate::fonts::UiFont::Geist);
        let saved: Config = serde_json::from_str(r#"{"ui_font":"SourceSans3"}"#).unwrap();
        assert_eq!(saved.ui_font, crate::fonts::UiFont::SourceSans3);
    }

    #[test]
    fn invalid_ui_font_keeps_recent_files_and_update_opt_out() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_dir(dir.path().into());
        fs::write(
            &paths.config_file,
            r#"{"ui_font":"UnknownFont","recent_files":["notes.md"],"updates":{"automatic":false}}"#,
        )
        .unwrap();
        let cfg = Config::load(&paths);
        assert_eq!(cfg.recent_files, [PathBuf::from("notes.md")]);
        assert!(!cfg.updates.automatic);
        assert_eq!(cfg.ui_font, crate::fonts::UiFont::Geist);
    }

    #[test]
    fn invalid_cached_release_keeps_update_preferences_and_layout() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_dir(dir.path().into());
        fs::write(
            &paths.config_file,
            r#"{"updates":{"automatic":false,"skipped":"0.5.0","last_checked":42,
                "available":{"version":"broken","notes":"cached"}},
                "ui_font":"FiraSans","active_preset":"Reading"}"#,
        )
        .unwrap();
        let cfg = Config::load(&paths);
        assert!(!cfg.updates.automatic);
        assert_eq!(cfg.updates.skipped.as_deref(), Some("0.5.0"));
        assert_eq!(cfg.updates.last_checked, Some(42));
        assert!(cfg.updates.available.is_none());
        assert_eq!(cfg.ui_font, crate::fonts::UiFont::FiraSans);
        assert_eq!(cfg.active_preset, "Reading");
        cfg.save(&paths).unwrap();
        assert_eq!(Config::load(&paths), cfg);
    }

    #[test]
    fn config_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            config_dir: dir.path().to_path_buf(),
            config_file: dir.path().join("config.json"),
            recovery_dir: dir.path().join("recovery"),
            themes_dir: dir.path().join("themes"),
            data_dir: dir.path().to_path_buf(),
        };
        let mut cfg = Config::default();
        cfg.theme = ThemeMode::Dark;
        cfg.sync_selection = false;
        assert_eq!(cfg.typography.doc_font_size, 16.0);
        cfg.typography.doc_font_size = 17.0;
        cfg.ui_font = crate::fonts::UiFont::FiraSans;
        cfg.updates.available = Some(crate::updates::Release {
            version: semver::Version::new(0, 5, 0),
            notes: "Cached release notes".into(),
        });
        cfg.touch_recent(Path::new("/tmp/a.md"));
        cfg.touch_recent(Path::new("/tmp/b.md"));
        cfg.save(&paths).unwrap();
        let loaded = Config::load(&paths);
        assert_eq!(loaded, cfg);
        assert_eq!(loaded.recent_files[0], PathBuf::from("/tmp/b.md"));
    }

    #[test]
    fn recent_files_deduplicate_and_cap() {
        let mut cfg = Config::default();
        for i in 0..20 {
            cfg.touch_recent(Path::new(&format!("/tmp/{i}.md")));
        }
        assert_eq!(cfg.recent_files.len(), MAX_RECENT_FILES);
        assert!(!cfg.recent_files.contains(&PathBuf::from("/tmp/0.md")));
        let mut expected = cfg.recent_files.clone();
        expected.swap(0, 1);
        cfg.touch_recent(Path::new("/tmp/18.md"));
        assert_eq!(cfg.recent_files, expected);
    }

    #[test]
    fn corrupt_config_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths {
            config_dir: dir.path().to_path_buf(),
            config_file: dir.path().join("config.json"),
            recovery_dir: dir.path().join("recovery"),
            themes_dir: dir.path().join("themes"),
            data_dir: dir.path().to_path_buf(),
        };
        fs::write(&paths.config_file, "{ not json").unwrap();
        assert_eq!(Config::load(&paths), Config::default());
    }
}
