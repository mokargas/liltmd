//! Application state, layout composition, file management and actions.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, FontId, Id, Key, KeyboardShortcut, Modifiers, Pos2, Rect, RichText, Sense, Ui,
    Vec2,
};
use egui_dock::{DockState, TabViewer};
use seemd_core::files::{self, RecoverySnapshot, RecoveryStore};
use seemd_core::search::{self, SearchQuery};
use seemd_core::Transaction;

use crate::automation::Automation;
use crate::config::{self, AppPaths, Config};
use crate::doc::{now_ms, ExternalState, OpenDoc, ParseService, SnapshotService};
use crate::fonts;
use crate::sync::SyncState;
use crate::theme::{ResolvedTheme, Theme, ThemeMode};
use crate::themes::{self, ThemeSpec};
use crate::views;
use crate::widgets::{self, ButtonKind};
use crate::workspace::{self, Pane, PresetChrome};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    Outline,
    Find,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub kind: ToastKind,
    pub message: String,
    pub created_ms: u64,
    pub id: u64,
}

#[derive(Clone)]
pub enum Modal {
    ConfirmCloseDoc { index: usize },
    ConfirmQuit,
    SavePreset { name: String },
    DeletePreset { name: String },
    RenamePreset { from: String, to: String },
    UnsavedOpen { path: PathBuf },
}

/// Find & replace state shared by the sidebar and dock pane.
#[derive(Debug, Clone)]
pub struct SearchUiState {
    pub query: String,
    pub replacement: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub matches: Vec<std::ops::Range<usize>>,
    pub active: usize,
    pub error: Option<String>,
    pub dirty: bool,
    pub last_doc: Option<u64>,
    pub last_rev: u64,
    pub focus_requested: bool,
    pub replace_focus_requested: bool,
    pub show_replace: bool,
}

impl Default for SearchUiState {
    fn default() -> Self {
        Self {
            query: String::new(),
            replacement: String::new(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            matches: Vec::new(),
            active: 0,
            error: None,
            dirty: false,
            last_doc: None,
            last_rev: u64::MAX,
            focus_requested: false,
            replace_focus_requested: false,
            show_replace: true,
        }
    }
}

impl SearchUiState {
    pub fn query(&self) -> SearchQuery {
        SearchQuery {
            pattern: self.query.clone(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
        }
    }
}

/// Tab viewer bridging egui_dock to the application.
pub struct Viewer<'a> {
    pub app: &'a mut SeemdApp,
}

impl TabViewer for Viewer<'_> {
    type Tab = Pane;

    fn id(&mut self, tab: &mut Self::Tab) -> Id {
        Id::new(tab.id())
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        RichText::new(tab.title())
            .font(FontId::new(fonts::fs(12.5), fonts::ui_medium()))
            .into()
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        self.app.show_pane(ui, *tab);
    }

    fn is_closeable(&self, _tab: &Self::Tab) -> bool {
        true
    }

    fn clear_background(&self, _tab: &Self::Tab) -> bool {
        true
    }

    fn scroll_bars(&self, _tab: &Self::Tab) -> [bool; 2] {
        [false, false]
    }

    fn on_add(&mut self, _path: egui_dock::NodePath) {}

    fn allowed_in_windows(&self, _tab: &mut Self::Tab) -> bool {
        true
    }
}

pub struct SeemdApp {
    pub paths: AppPaths,
    pub cfg: Config,
    pub theme: Theme,
    pub custom_themes: Vec<ThemeSpec>,
    pub theme_load_errors: Vec<String>,
    pub docs: Vec<OpenDoc>,
    pub active: usize,
    pub dock: DockState<Pane>,
    pub sync: SyncState,
    pub parse_service: ParseService,
    pub snapshots: SnapshotService,
    pub recovery: RecoveryStore,
    pub sidebar_visible: bool,
    pub sidebar_tab: SidebarTab,
    pub toolbar_visible: bool,
    pub status_bar_visible: bool,
    pub focus_mode: bool,
    pub settings_open: bool,
    pub about_open: bool,
    pub shortcuts_open: bool,
    pub search: SearchUiState,
    pub modal: Option<Modal>,
    pub recovery_prompts: Vec<RecoverySnapshot>,
    pub toasts: VecDeque<Toast>,
    pub next_toast_id: u64,
    pub automation: Option<Automation>,
    pub allow_close: bool,
    pub cfg_dirty: bool,
    pub last_cfg_save_ms: u64,
    pub last_external_poll_ms: u64,
    pub startup_done: bool,
    pub last_theme_resolved: Option<ResolvedTheme>,
    pub last_doc_id: Option<u64>,
    pub pending_sidebar_focus: bool,
    pub bench_edits_started: bool,
    pub bench_parse_samples: Vec<f32>,
    pub bench_latency_samples: Vec<f32>,
    pub bench_edit_rev: u64,
    pub bench_edit_sent_at: Option<Instant>,
    pub bench_edits_done: usize,
    pub bench_report_printed: bool,
    pub frame_count: u64,
    pub last_frame_ms: f32,
    pub recent_frame_ms: VecDeque<f32>,
}

impl SeemdApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: AppPaths,
        mut cfg: Config,
        startup_files: Vec<PathBuf>,
        automation: Option<Automation>,
    ) -> Self {
        fonts::install(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let resolved = resolve_theme(&cc.egui_ctx, cfg.theme);
        let theme = Theme::new(resolved);
        theme.apply_global(&cc.egui_ctx, &cfg.typography);

        let auto = automation;
        if let Some(a) = &auto {
            if let Some(t) = a.theme {
                cfg.theme = t;
            }
            if let Some(preset) = &a.preset {
                cfg.active_preset = workspace::canonical_preset(preset);
            }
            if let Some(family) = &a.theme_family {
                cfg.theme_family = family.clone();
            }
            if let Some(scale) = a.ui_scale {
                cfg.typography.ui_scale = scale;
            }
            if let Some(density) = a.chrome_density {
                cfg.toolbar_density = density.min(2);
            }
        }

        let recovery = RecoveryStore::new(paths.recovery_dir.clone());
        let (custom_themes, theme_load_errors) = themes::load_custom_themes(&paths.themes_dir);
        let parse_service = ParseService::start();
        let snapshots = SnapshotService::start(recovery.clone());

        // Load layout: last session layout when it matches the active preset,
        // otherwise rebuild the preset.
        let (dock, chrome) = build_layout(&cfg);
        let sidebar_find = cfg.sidebar_tab == "find";

        let mut app = Self {
            paths,
            cfg,
            theme,
            custom_themes,
            theme_load_errors,
            docs: Vec::new(),
            active: 0,
            dock,
            sync: SyncState::default(),
            parse_service,
            snapshots,
            recovery,
            sidebar_visible: chrome.sidebar_visible,
            sidebar_tab: if sidebar_find {
                SidebarTab::Find
            } else {
                SidebarTab::Outline
            },
            toolbar_visible: chrome.toolbar_visible,
            status_bar_visible: chrome.status_bar_visible,
            focus_mode: false,
            settings_open: false,
            about_open: false,
            shortcuts_open: false,
            search: SearchUiState::default(),
            modal: None,
            recovery_prompts: Vec::new(),
            toasts: VecDeque::new(),
            next_toast_id: 1,
            automation: None,
            allow_close: false,
            cfg_dirty: false,
            last_cfg_save_ms: 0,
            last_external_poll_ms: 0,
            startup_done: false,
            last_theme_resolved: None,
            last_doc_id: None,
            pending_sidebar_focus: false,
            bench_edits_started: false,
            bench_parse_samples: Vec::new(),
            bench_latency_samples: Vec::new(),
            bench_edit_rev: 0,
            bench_edit_sent_at: None,
            bench_edits_done: 0,
            bench_report_printed: false,
            frame_count: 0,
            last_frame_ms: 0.0,
            recent_frame_ms: VecDeque::new(),
        };

        // Startup files: automation open target, CLI paths, or recovery.
        let mut files_to_open: Vec<PathBuf> = Vec::new();
        if let Some(a) = &auto {
            if let Some(p) = &a.open {
                files_to_open.push(p.clone());
            }
        }
        files_to_open.extend(startup_files);
        for path in files_to_open {
            if let Err(err) = app.open_path(&path, false) {
                app.toast(
                    ToastKind::Error,
                    format!("Could not open {}: {err}", path.display()),
                );
            }
        }

        app.automation = auto;
        // Recovery snapshots needing attention (skipped in automation runs so
        // screenshots and benchmarks are deterministic).
        let is_automation = app.automation.is_some();
        let now = now_ms();
        if !is_automation {
            app.recovery.prune(now, 14 * 24 * 60 * 60 * 1000);
            let snapshots: Vec<RecoverySnapshot> = app
                .recovery
                .list_snapshots()
                .into_iter()
                .filter(files::needs_recovery)
                .collect();
            if !snapshots.is_empty() {
                app.recovery_prompts = snapshots;
            }
        }

        app.startup_done = true;
        app
    }

    // ------------------------------------------------------------------
    // Theme
    // ------------------------------------------------------------------

    pub fn resolved_theme(&self) -> ResolvedTheme {
        self.theme.resolved
    }

    pub(crate) fn refresh_theme(&mut self, ctx: &egui::Context) {
        let resolved = resolve_theme(ctx, self.cfg.theme);
        // The theme is rebuilt whenever the resolved mode changes; family and
        // interface scale changes call `reload_theme` directly.
        if self.last_theme_resolved != Some(resolved) {
            self.reload_theme(ctx, resolved);
        }
    }

    /// Rebuild the theme from the current config (mode, family, custom theme
    /// files, interface scale) and apply it.
    pub fn reload_theme(&mut self, ctx: &egui::Context, resolved: ResolvedTheme) {
        let scale = self.cfg.typography.ui_scale.clamp(0.8, 1.3);
        let mut theme =
            Theme::for_family(resolved, &self.cfg.theme_family, &self.custom_themes, scale);
        // Keep the exact warm-paper defaults for the built-in "seemd" family.
        if self.cfg.theme_family == "seemd" {
            theme = Theme::new(resolved);
            theme.metrics = crate::theme::Metrics::scaled(scale);
        }
        theme.chrome_scale = Theme::density_factor(self.cfg.toolbar_density);
        self.theme = theme;
        self.theme.apply_global(ctx, &self.cfg.typography);
        if self.cfg.reduce_motion {
            ctx.all_styles_mut(|style| style.animation_time = 0.0);
        }
        self.last_theme_resolved = Some(resolved);
    }

    /// Re-read custom theme files from disk.
    pub fn reload_custom_themes(&mut self, ctx: &egui::Context) {
        let (specs, errors) = themes::load_custom_themes(&self.paths.themes_dir);
        self.custom_themes = specs;
        self.theme_load_errors = errors;
        let resolved = resolve_theme(ctx, self.cfg.theme);
        self.reload_theme(ctx, resolved);
    }

    pub fn set_theme_family(&mut self, family: &str, ctx: &egui::Context) {
        self.cfg.theme_family = family.to_string();
        if let Some(spec) = self
            .custom_themes
            .iter()
            .find(|s| themes::custom_theme_id(&s.name) == family)
        {
            // A custom theme file defines one concrete look (light or dark).
            self.cfg.theme = if spec.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            };
        }
        let resolved = resolve_theme(ctx, self.cfg.theme);
        self.reload_theme(ctx, resolved);
        self.cfg_dirty = true;
    }

    pub fn set_ui_scale(&mut self, scale: f32, ctx: &egui::Context) {
        self.cfg.typography.ui_scale = scale.clamp(0.8, 1.3);
        self.last_theme_resolved = None;
        let resolved = resolve_theme(ctx, self.cfg.theme);
        self.reload_theme(ctx, resolved);
        self.cfg_dirty = true;
    }

    pub fn set_toolbar_density(&mut self, density: u8, ctx: &egui::Context) {
        self.cfg.toolbar_density = density.min(2);
        self.last_theme_resolved = None;
        let resolved = resolve_theme(ctx, self.cfg.theme);
        self.reload_theme(ctx, resolved);
        self.cfg_dirty = true;
    }

    pub fn set_theme_mode(&mut self, mode: ThemeMode, ctx: &egui::Context) {
        self.cfg.theme = mode;
        self.last_theme_resolved = None;
        self.refresh_theme(ctx);
        self.cfg_dirty = true;
    }

    // ------------------------------------------------------------------
    // Toasts & config
    // ------------------------------------------------------------------

    pub fn toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        self.toasts.push_back(Toast {
            kind,
            message: message.into(),
            created_ms: now_ms(),
            id,
        });
        while self.toasts.len() > 4 {
            self.toasts.pop_front();
        }
    }

    pub fn save_config(&mut self, ctx: &egui::Context) {
        // Persist window geometry.
        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
            self.cfg.window.width = rect.width();
            self.cfg.window.height = rect.height();
        }
        self.cfg.toolbar_visible = self.toolbar_visible;
        self.cfg.status_bar_visible = self.status_bar_visible;
        self.cfg.sidebar_visible = self.sidebar_visible;
        self.cfg.sidebar_tab = match self.sidebar_tab {
            SidebarTab::Outline => "outline".into(),
            SidebarTab::Find => "find".into(),
        };
        if !self.focus_mode {
            self.cfg.last_layout = serde_json::to_value(&self.dock).ok();
        }
        if let Err(err) = self.cfg.save(&self.paths) {
            log::warn!("failed to save config: {err}");
        }
        self.cfg_dirty = false;
        self.last_cfg_save_ms = now_ms();
    }

    // ------------------------------------------------------------------
    // Documents
    // ------------------------------------------------------------------

    pub fn active_doc(&self) -> Option<&OpenDoc> {
        self.docs.get(self.active)
    }

    pub fn active_doc_mut(&mut self) -> Option<&mut OpenDoc> {
        self.docs.get_mut(self.active)
    }

    pub fn new_document(&mut self) {
        let doc = OpenDoc::new_untitled("");
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.sync.reset(0);
        self.search.dirty = true;
        if !workspace::has_any_document_view(&self.dock) {
            workspace::open_pane(&mut self.dock, Pane::Visual);
        }
        // Start ready to type: open the inline editor on the empty document
        // and request focus in the Source editor too, whichever pane is active.
        if let Some(doc) = self.docs.get_mut(self.active) {
            let rev = doc.doc.revision();
            views::visual::begin_empty_edit(&mut doc.visual.view, rev);
            doc.source.focus_requested = true;
        }
    }

    /// Open a file into a new tab (or focus the existing tab).
    pub fn open_path(&mut self, path: &Path, from_dialog: bool) -> Result<(), String> {
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().unwrap_or_default().join(path)
        };
        if let Some(idx) = self.docs.iter().position(|d| {
            d.doc
                .path
                .as_deref()
                .map(|p| config::same_path(p, &path))
                .unwrap_or(false)
        }) {
            self.active = idx;
            self.sync.reset(0);
            return Ok(());
        }
        let loaded = files::load_file(&path).map_err(|e| e.to_string())?;
        let open = OpenDoc::from_loaded(&path, loaded);
        self.docs.push(open);
        self.active = self.docs.len() - 1;
        self.sync.reset(0);
        self.cfg.touch_recent(&path);
        self.cfg.set_dir(&path);
        self.cfg_dirty = true;
        self.search.dirty = true;
        let doc = &mut self.docs[self.active];
        doc.refresh_parse(&self.parse_service);
        if !workspace::has_any_document_view(&self.dock) {
            workspace::open_pane(&mut self.dock, Pane::Visual);
        }
        if !from_dialog {
            // nothing else
        }
        Ok(())
    }

    pub fn open_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown", "mdown", "mkd", "txt"])
            .add_filter("All files", &["*"]);
        if let Some(dir) = &self.cfg.last_dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            if let Err(err) = self.open_path(&path, true) {
                self.toast(
                    ToastKind::Error,
                    format!("Could not open {}: {err}", path.display()),
                );
            }
        }
    }

    pub fn save_active(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        match doc.doc.path.clone() {
            Some(path) => self.save_active_to(&path),
            None => self.save_active_as_dialog(),
        }
    }

    pub fn save_active_as_dialog(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown", "mdown", "mkd"])
            .set_file_name(if doc.doc.path.is_some() {
                doc.title.clone()
            } else {
                "Untitled.md".to_string()
            });
        if let Some(dir) = &self.cfg.last_dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            self.save_active_to(&path);
        }
    }

    pub fn save_active_to(&mut self, path: &Path) {
        if self.active >= self.docs.len() {
            return;
        }
        let old_key = self.docs[self.active].recovery_key.clone();
        self.snapshots.cancel(&old_key);
        let result = self.docs[self.active].save_to(path, &self.recovery);
        match result {
            Ok(()) => {
                let doc = &mut self.docs[self.active];
                let new_key = seemd_core::files::recovery_key(Some(path), doc.doc.id);
                if new_key != old_key {
                    let _ = self.recovery.remove_snapshot(&old_key);
                    doc.recovery_key = new_key;
                }
                doc.last_snapshot_rev = doc.doc.revision();
                let title = doc.title.clone();
                self.cfg.touch_recent(path);
                self.cfg.set_dir(path);
                self.cfg_dirty = true;
                self.toast(ToastKind::Success, format!("Saved {title}"));
            }
            Err(err) => {
                self.toast(ToastKind::Error, format!("Save failed: {err}"));
            }
        }
    }

    pub fn request_close_doc(&mut self, index: usize) {
        if index >= self.docs.len() {
            return;
        }
        if self.docs[index].is_dirty() {
            self.modal = Some(Modal::ConfirmCloseDoc { index });
        } else {
            self.remove_doc(index);
        }
    }

    pub fn remove_doc(&mut self, index: usize) {
        if index >= self.docs.len() {
            return;
        }
        let doc = self.docs.remove(index);
        self.snapshots.cancel(&doc.recovery_key);
        let _ = self.recovery.remove_snapshot(&doc.recovery_key);
        self.parse_service.forget(doc.doc.id);
        if self.docs.is_empty() {
            self.active = 0;
        } else if self.active > index {
            self.active -= 1;
        } else if self.active >= self.docs.len() {
            self.active = self.docs.len() - 1;
        }
        self.sync.reset(0);
        self.search.dirty = true;
    }

    pub fn close_active_doc(&mut self) {
        if !self.docs.is_empty() {
            self.request_close_doc(self.active);
        }
    }

    pub fn switch_doc(&mut self, index: usize) {
        if index < self.docs.len() {
            self.active = index;
            self.sync.reset(0);
            self.search.dirty = true;
        }
    }

    pub fn cycle_doc(&mut self, forward: bool) {
        let n = self.docs.len();
        if n <= 1 {
            return;
        }
        let next = if forward {
            (self.active + 1) % n
        } else {
            (self.active + n - 1) % n
        };
        self.switch_doc(next);
    }

    /// Apply a transaction to the active document (from menus, toolbars,
    /// visual editor commands, search/replace, etc.).
    pub fn apply_tx(&mut self, tx: Transaction) -> bool {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return false;
        };
        if tx.is_empty() {
            return false;
        }
        let label = tx.label.clone();
        match doc.doc.apply(tx) {
            Ok(_) => {
                doc.refresh_parse(&self.parse_service);
                self.search.dirty = true;
                true
            }
            Err(err) => {
                log::warn!("transaction '{label}' rejected: {err}");
                false
            }
        }
    }

    pub fn undo(&mut self) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            if let Some(label) = doc.doc.undo() {
                doc.refresh_parse(&self.parse_service);
                self.search.dirty = true;
                self.toast(ToastKind::Info, format!("Undo: {label}"));
            }
        }
    }

    pub fn redo(&mut self) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            if let Some(label) = doc.doc.redo() {
                doc.refresh_parse(&self.parse_service);
                self.search.dirty = true;
                self.toast(ToastKind::Info, format!("Redo: {label}"));
            }
        }
    }

    /// Reload the active document from disk.
    pub fn reload_active(&mut self) {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        match doc.reload_from_disk(&self.parse_service) {
            Ok(()) => {
                self.toast(ToastKind::Info, "Reloaded from disk");
                self.sync.reset(0);
                self.search.dirty = true;
            }
            Err(err) => self.toast(ToastKind::Error, format!("Reload failed: {err}")),
        }
    }

    // ------------------------------------------------------------------
    // Workspace presets
    // ------------------------------------------------------------------

    pub fn preset_names(&self) -> Vec<String> {
        let mut names: Vec<String> = workspace::PRESETS
            .iter()
            .map(|(n, _)| n.to_string())
            .collect();
        names.extend(self.cfg.custom_presets.keys().cloned());
        names
    }

    pub fn apply_preset(&mut self, name: &str) {
        let canonical = workspace::canonical_preset(name);
        let name = canonical.as_str();
        let (dock, chrome) = if let Some(layout) = self.cfg.custom_presets.get(name) {
            match serde_json::from_value::<DockState<Pane>>(layout.clone()) {
                Ok(dock) => {
                    let chrome = PresetChrome {
                        sidebar_visible: self.cfg.sidebar_visible,
                        toolbar_visible: self.cfg.toolbar_visible,
                        status_bar_visible: self.cfg.status_bar_visible,
                    };
                    (dock, chrome)
                }
                Err(_) => workspace::build_preset("Default"),
            }
        } else {
            workspace::build_preset(name)
        };
        self.dock = dock;
        self.cfg.active_preset = name.to_string();
        self.cfg.last_layout = serde_json::to_value(&self.dock).ok();
        self.focus_mode = false;
        self.toolbar_visible = chrome.toolbar_visible;
        self.status_bar_visible = chrome.status_bar_visible;
        self.sidebar_visible = chrome.sidebar_visible;
        self.sync.reset(self.sync.anchor_byte);
        self.cfg_dirty = true;
    }

    pub fn reset_layout(&mut self) {
        self.apply_preset("Default");
        self.sidebar_visible = true;
        self.sidebar_tab = SidebarTab::Outline;
        self.toolbar_visible = true;
        self.status_bar_visible = true;
        self.toast(ToastKind::Info, "Workspace reset to default");
    }

    pub fn save_current_preset(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Ok(value) = serde_json::to_value(&self.dock) {
            self.cfg.custom_presets.insert(name.to_string(), value);
            self.cfg.active_preset = name.to_string();
            self.cfg_dirty = true;
            self.toast(
                ToastKind::Success,
                format!("Saved workspace preset “{name}”"),
            );
        }
    }

    pub fn delete_preset(&mut self, name: &str) {
        if self.cfg.custom_presets.remove(name).is_some() {
            if self.cfg.active_preset == name {
                self.cfg.active_preset = "Default".into();
            }
            self.cfg_dirty = true;
            self.toast(ToastKind::Info, format!("Deleted preset “{name}”"));
        }
    }

    pub fn toggle_focus_mode(&mut self) {
        self.focus_mode = !self.focus_mode;
        if self.focus_mode && !workspace::has_any_document_view(&self.dock) {
            workspace::open_pane(&mut self.dock, Pane::Visual);
        }
    }

    // ------------------------------------------------------------------
    // Search
    // ------------------------------------------------------------------

    pub fn open_find(&mut self, replace: bool) {
        self.sidebar_tab = SidebarTab::Find;
        self.sidebar_visible = true;
        self.search.show_replace = replace;
        self.search.focus_requested = true;
        if replace {
            self.search.replace_focus_requested = false;
        }
        if !workspace::has_pane(&self.dock, Pane::Find) {
            // Keep find in the sidebar by default; if the Find pane is docked it
            // shares the same state.
        }
    }

    pub fn refresh_search(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            self.search.matches.clear();
            return;
        };
        let rev = doc.doc.revision();
        if !self.search.dirty
            && self.search.last_doc == Some(doc.doc.id)
            && self.search.last_rev == rev
        {
            return;
        }
        self.search.dirty = false;
        self.search.last_doc = Some(doc.doc.id);
        self.search.last_rev = rev;
        let q = self.search.query();
        if q.is_empty() {
            self.search.matches.clear();
            self.search.error = None;
            self.search.active = 0;
            return;
        }
        let mut text = String::new();
        doc.doc.write_to(&mut text);
        match search::find_matches(&text, &q) {
            Ok(matches) => {
                self.search.matches = matches;
                self.search.error = None;
                if self.search.active >= self.search.matches.len() {
                    self.search.active = 0;
                }
            }
            Err(err) => {
                self.search.matches.clear();
                self.search.error = Some(err);
            }
        }
    }

    pub fn search_step(&mut self, forward: bool) {
        self.refresh_search();
        if self.search.matches.is_empty() {
            return;
        }
        let current = self
            .search
            .matches
            .get(self.search.active)
            .map(|m| m.start)
            .unwrap_or(0);
        let next = if forward {
            search::next_match(&self.search.matches, current)
        } else {
            search::prev_match(&self.search.matches, current)
        };
        if let Some(idx) = next {
            self.search.active = idx;
            let start = self.search.matches[idx].start;
            self.sync.navigate_to(start);
            if let Some(doc) = self.docs.get_mut(self.active) {
                doc.source.cursor = start;
                doc.source.scroll_to_byte = Some(start);
            }
        }
    }

    pub fn replace_current(&mut self) {
        self.refresh_search();
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let Some(range) = self.search.matches.get(self.search.active).cloned() else {
            return;
        };
        let mut text = String::new();
        doc.doc.write_to(&mut text);
        let q = self.search.query();
        let new_text = search::replacement_for(&text, &range, &q, &self.search.replacement);
        if text[range.clone()] != new_text {
            let tx = Transaction::replace("Replace", range.start, range.end, new_text);
            self.apply_tx(tx);
            self.search.dirty = true;
            self.refresh_search();
        }
        if !self.search.matches.is_empty() {
            if self.search.active >= self.search.matches.len() {
                self.search.active = 0;
            }
            let start = self.search.matches[self.search.active].start;
            self.sync.navigate_to(start);
        }
    }

    pub fn replace_all(&mut self) {
        self.refresh_search();
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let mut text = String::new();
        doc.doc.write_to(&mut text);
        let q = self.search.query();
        match search::replace_all(&text, &q, &self.search.replacement) {
            Ok(Some(tx)) => {
                let count = tx.edits.len();
                if self.apply_tx(tx) {
                    self.search.dirty = true;
                    self.refresh_search();
                    self.toast(
                        ToastKind::Success,
                        format!(
                            "Replaced {count} occurrence{}",
                            if count == 1 { "" } else { "s" }
                        ),
                    );
                }
            }
            Ok(None) => {}
            Err(err) => {
                self.search.error = Some(err);
            }
        }
    }

    // ------------------------------------------------------------------
    // Background work: parsing, recovery, external changes
    // ------------------------------------------------------------------

    pub fn poll_background(&mut self, ctx: &egui::Context) {
        // Parse results.
        while let Some(result) = self.parse_service.try_recv() {
            for doc in &mut self.docs {
                if doc.accept_parse(result_clone(&result)) {
                    break;
                }
            }
            if result.revision == self.bench_edit_rev {
                if let Some(sent) = self.bench_edit_sent_at.take() {
                    self.bench_latency_samples
                        .push(sent.elapsed().as_secs_f32() * 1000.0);
                }
            }
        }
        // Ensure pending parses are requested and repaint while waiting.
        let mut any_pending = false;
        for doc in &mut self.docs {
            if doc.parsed_rev != doc.doc.revision() {
                doc.refresh_parse(&self.parse_service);
                if doc.parse_pending {
                    any_pending = true;
                }
            }
        }
        if any_pending {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        // External file change polling (~1 Hz).
        let now = now_ms();
        if now.saturating_sub(self.last_external_poll_ms) >= 900 {
            self.last_external_poll_ms = now;
            for doc in &mut self.docs {
                if let (Some(path), Some(stamp)) = (doc.doc.path.clone(), doc.doc.disk.clone()) {
                    if doc.is_dirty()
                        || matches!(
                            doc.external,
                            ExternalState::ChangedOnDisk { .. }
                                | ExternalState::MissingOnDisk
                                | ExternalState::Conflict { .. }
                        )
                    {
                        let status = files::check_external(&path, &stamp);
                        doc.note_external_change(status);
                    }
                }
            }
        }

        // Crash-recovery snapshots for dirty documents.
        let now = now_ms();
        for doc in &mut self.docs {
            let rev = doc.doc.revision();
            if doc.is_dirty()
                && rev != doc.last_snapshot_rev
                && now.saturating_sub(doc.last_snapshot_ms) >= 1200
            {
                let snap = doc.make_snapshot();
                // Serialized and written on the `seemd-snapshots` worker; the UI
                // thread only builds the snapshot value and queues it.
                self.snapshots.request(snap);
                doc.last_snapshot_ms = now;
                doc.last_snapshot_rev = rev;
            }
        }

        // Debounced config save.
        if self.cfg_dirty && now.saturating_sub(self.last_cfg_save_ms) >= 800 {
            self.save_config(ctx);
        }
    }

    // ------------------------------------------------------------------
    // Global shortcuts
    // ------------------------------------------------------------------

    pub(crate) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let modal_open = self.modal.is_some() || !self.recovery_prompts.is_empty();
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        let cmd_alt = Modifiers::COMMAND.plus(Modifiers::ALT);

        // Always-available window shortcuts.
        if shortcut(ctx, cmd, Key::Comma) {
            self.settings_open = !self.settings_open;
        }
        if shortcut(ctx, cmd, Key::Q) && !cfg!(target_os = "macos") {
            self.request_quit(ctx);
        }
        if self.focus_mode && shortcut(ctx, Modifiers::NONE, Key::Escape) {
            self.focus_mode = false;
        }
        if shortcut(ctx, Modifiers::NONE, Key::F1) {
            self.shortcuts_open = true;
        }
        if modal_open {
            if shortcut(ctx, Modifiers::NONE, Key::Escape) {
                self.modal = None;
            }
            return;
        }

        // File
        if shortcut(ctx, cmd, Key::N) {
            self.new_document();
        }
        if shortcut(ctx, cmd, Key::O) {
            self.open_dialog();
        }
        if shortcut(ctx, cmd, Key::S) {
            self.save_active();
        }
        if shortcut(ctx, cmd_shift, Key::S) {
            self.save_active_as_dialog();
        }
        if shortcut(ctx, cmd, Key::W) {
            self.close_active_doc();
        }
        if shortcut(ctx, cmd, Key::Tab) {
            self.cycle_doc(true);
        }
        if shortcut(ctx, cmd_shift, Key::Tab) {
            self.cycle_doc(false);
        }

        // Edit
        if shortcut(ctx, cmd, Key::Z) {
            self.undo();
        }
        if shortcut(ctx, cmd, Key::Y) || shortcut(ctx, cmd_shift, Key::Z) {
            self.redo();
        }
        if shortcut(ctx, cmd, Key::F) {
            self.open_find(false);
        }
        if shortcut(ctx, cmd, Key::H) {
            self.open_find(true);
        }
        if shortcut(ctx, cmd, Key::A) {
            // Select all is handled by the focused text editor natively; when
            // no editor has focus this is a no-op.
        }

        // Formatting (applied to the active visual editor selection or the
        // block containing the source cursor).
        if shortcut(ctx, cmd, Key::B) {
            self.format_inline("**");
        }
        if shortcut(ctx, cmd, Key::I) {
            self.format_inline("*");
        }
        if shortcut(ctx, cmd, Key::K) {
            self.format_link();
        }
        if shortcut(ctx, cmd, Key::E) {
            self.format_inline("`");
        }
        if shortcut(ctx, cmd_shift, Key::X) {
            self.format_inline("~~");
        }
        for level in 1..=6u8 {
            let key = match level {
                1 => Key::Num1,
                2 => Key::Num2,
                3 => Key::Num3,
                4 => Key::Num4,
                5 => Key::Num5,
                _ => Key::Num6,
            };
            if shortcut(ctx, cmd, key) {
                self.set_active_block_heading(Some(level));
            }
            if shortcut(ctx, cmd_alt, key) {
                self.set_active_block_heading(Some(level));
            }
        }
        if shortcut(ctx, cmd, Key::Num0) {
            self.set_active_block_heading(None);
        }

        // View
        if shortcut(ctx, cmd, Key::Backslash) {
            self.sidebar_visible = !self.sidebar_visible;
            self.cfg_dirty = true;
        }
        if shortcut(ctx, cmd_shift, Key::M) || shortcut(ctx, Modifiers::NONE, Key::F11) {
            self.toggle_focus_mode();
        }
        if shortcut(ctx, Modifiers::ALT, Key::Num1) {
            workspace::open_pane(&mut self.dock, Pane::Source);
            workspace::focus_pane(&mut self.dock, Pane::Source);
        }
        if shortcut(ctx, Modifiers::ALT, Key::Num2) {
            workspace::open_pane(&mut self.dock, Pane::Visual);
            workspace::focus_pane(&mut self.dock, Pane::Visual);
        }
        if shortcut(ctx, Modifiers::ALT, Key::Num3) {
            workspace::open_pane(&mut self.dock, Pane::Preview);
            workspace::focus_pane(&mut self.dock, Pane::Preview);
        }
        if shortcut(ctx, Modifiers::ALT, Key::Num4) {
            workspace::open_pane(&mut self.dock, Pane::Outline);
            workspace::focus_pane(&mut self.dock, Pane::Outline);
        }
    }

    /// Formatting hook filled in by the visual editor integration.
    pub fn format_inline(&mut self, marker: &str) {
        crate::commands::format_inline(self, marker);
    }

    pub fn format_link(&mut self) {
        crate::commands::format_link(self);
    }

    pub fn set_active_block_heading(&mut self, level: Option<u8>) {
        crate::commands::set_active_heading(self, level);
    }

    pub fn request_quit(&mut self, ctx: &egui::Context) {
        if self.docs.iter().any(|d| d.is_dirty()) {
            self.modal = Some(Modal::ConfirmQuit);
        } else {
            self.quit_now(ctx);
        }
    }

    pub fn quit_now(&mut self, ctx: &egui::Context) {
        // Clean up recovery snapshots for clean documents.
        for doc in &self.docs {
            if !doc.is_dirty() {
                self.snapshots.cancel(&doc.recovery_key);
                let _ = self.recovery.remove_snapshot(&doc.recovery_key);
            }
        }
        self.allow_close = true;
        self.save_config(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn save_all(&mut self) {
        let indices: Vec<usize> = self
            .docs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.is_dirty())
            .map(|(i, _)| i)
            .collect();
        for idx in indices {
            if self.docs[idx].doc.path.is_some() {
                let path = self.docs[idx].doc.path.clone().unwrap();
                let old_key = self.docs[idx].recovery_key.clone();
                if let Ok(()) = self.docs[idx].save_to(&path, &self.recovery) {
                    let new_key =
                        seemd_core::files::recovery_key(Some(&path), self.docs[idx].doc.id);
                    if new_key != old_key {
                        let _ = self.recovery.remove_snapshot(&old_key);
                        self.docs[idx].recovery_key = new_key;
                    }
                    self.cfg.touch_recent(&path);
                }
            } else {
                // Untitled documents need a path: switch to them and prompt.
                self.switch_doc(idx);
                self.save_active_as_dialog();
            }
        }
        self.cfg_dirty = true;
    }

    // ------------------------------------------------------------------
    // Panes
    // ------------------------------------------------------------------

    pub fn show_pane(&mut self, ui: &mut Ui, pane: Pane) {
        if self.docs.is_empty() {
            self.show_welcome(ui);
            return;
        }
        match pane {
            Pane::Source => {
                views::source::show(
                    ui,
                    &self.theme,
                    &self.cfg.typography,
                    &mut self.docs[self.active],
                    &mut self.sync,
                    &self.parse_service,
                );
            }
            Pane::Visual => {
                views::visual::show(
                    ui,
                    &self.theme,
                    &self.cfg.typography,
                    &mut self.docs[self.active],
                    &mut self.sync,
                    &self.parse_service,
                );
            }
            Pane::Preview => {
                views::preview::show(
                    ui,
                    &self.theme,
                    &self.cfg.typography,
                    &mut self.docs[self.active],
                    &mut self.sync,
                    &self.parse_service,
                );
            }
            Pane::Outline => {
                if let Some(byte) =
                    views::outline::show(ui, &self.theme, &self.docs[self.active], &self.sync)
                {
                    self.sync.navigate_to(byte);
                    if let Some(doc) = self.docs.get_mut(self.active) {
                        doc.source.scroll_to_byte = Some(byte);
                        doc.source.cursor = byte;
                    }
                }
            }
            Pane::Find => self.show_find_pane(ui),
        }
    }

    pub fn show_find_pane(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_panel);
        egui::ScrollArea::vertical()
            .id_salt("find-pane-scroll")
            .show(ui, |ui| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    widgets::section_label(ui, &self.theme, "Find & Replace");
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 12.0).max(160.0));
                        self.find_replace_controls(ui);
                    });
                });
                ui.add_space(16.0);
            });
    }

    pub fn show_welcome(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_editor);
        let rect = ui.max_rect();
        egui::ScrollArea::vertical()
            .id_salt("welcome-scroll")
            .show(ui, |ui| {
                ui.add_space((rect.height() * 0.12).clamp(24.0, 110.0));
                let width = 520.0f32.min(ui.available_width() - 48.0);
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - width) * 0.5).max(24.0));
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        // Brand mark
                        let (mark_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                        ui.painter()
                            .rect_filled(mark_rect, self.theme.radius(12), p.accent);
                        ui.painter().text(
                            mark_rect.center(),
                            Align2::CENTER_CENTER,
                            "S",
                            FontId::new(28.0, fonts::family(fonts::DOC_SERIF_SEMIBOLD)),
                            p.text_on_accent,
                        );
                        ui.add_space(18.0);
                        ui.label(
                            RichText::new("Seemd")
                                .font(FontId::new(fonts::fs(30.0), fonts::ui_semibold()))
                                .color(p.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("A calm, native place to write Markdown.")
                                .font(FontId::new(15.0, fonts::family(fonts::DOC_SERIF_ITALIC)))
                                .color(p.text_secondary),
                        );
                        ui.add_space(22.0);
                        ui.horizontal(|ui| {
                            if widgets::button(
                                ui,
                                &self.theme,
                                "New document",
                                Some(egui_phosphor::regular::FILE_PLUS),
                                ButtonKind::Primary,
                            )
                            .clicked()
                            {
                                self.new_document();
                            }
                            ui.add_space(4.0);
                            if widgets::button(
                                ui,
                                &self.theme,
                                "Open file…",
                                Some(egui_phosphor::regular::FOLDER_OPEN),
                                ButtonKind::Secondary,
                            )
                            .clicked()
                            {
                                self.open_dialog();
                            }
                        });
                        ui.add_space(26.0);
                        widgets::h_separator(ui, &self.theme);
                        ui.add_space(14.0);
                        widgets::section_label(ui, &self.theme, "Recent files");
                        ui.add_space(6.0);
                        let recent: Vec<PathBuf> =
                            self.cfg.existing_recent().into_iter().cloned().collect();
                        if recent.is_empty() {
                            ui.label(
                                RichText::new("Files you open will show up here.")
                                    .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                                    .color(p.text_tertiary),
                            );
                        } else {
                            let mut open_path: Option<PathBuf> = None;
                            let mut remove_path: Option<PathBuf> = None;
                            for path in recent.iter().take(8) {
                                let name = path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                let parent = path
                                    .parent()
                                    .map(|p| p.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                let (row, resp) =
                                    ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
                                let hovered = resp.hovered();
                                if hovered {
                                    ui.painter().rect_filled(
                                        row,
                                        self.theme.radius(self.theme.metrics.radius_md),
                                        p.bg_subtle,
                                    );
                                }
                                ui.painter().text(
                                    Pos2::new(row.left() + 10.0, row.top() + 12.0),
                                    Align2::LEFT_CENTER,
                                    egui_phosphor::regular::FILE_MD,
                                    widgets::phosphor(15.0),
                                    p.accent_text,
                                );
                                ui.painter().text(
                                    Pos2::new(row.left() + 32.0, row.top() + 12.0),
                                    Align2::LEFT_CENTER,
                                    widgets::truncate(&name, 52),
                                    FontId::new(fonts::fs(13.0), fonts::ui_medium()),
                                    p.text_primary,
                                );
                                ui.painter().text(
                                    Pos2::new(row.left() + 32.0, row.top() + 28.0),
                                    Align2::LEFT_CENTER,
                                    widgets::truncate(&parent, 64),
                                    FontId::new(fonts::fs(11.0), fonts::ui()),
                                    p.text_tertiary,
                                );
                                if resp.clicked() {
                                    open_path = Some(path.clone());
                                }
                                let x_resp = ui.interact(
                                    Rect::from_min_size(
                                        Pos2::new(row.right() - 30.0, row.top() + 8.0),
                                        Vec2::splat(24.0),
                                    ),
                                    ui.id().with(("recent-remove", name.clone())),
                                    Sense::click(),
                                );
                                if x_resp.hovered() {
                                    ui.painter().rect_filled(
                                        x_resp.rect,
                                        self.theme.radius(4),
                                        p.bg_hover,
                                    );
                                    ui.painter().text(
                                        x_resp.rect.center(),
                                        Align2::CENTER_CENTER,
                                        egui_phosphor::regular::X,
                                        widgets::phosphor(12.0),
                                        p.text_secondary,
                                    );
                                }
                                if x_resp.clicked() {
                                    remove_path = Some(path.clone());
                                }
                            }
                            if let Some(path) = open_path {
                                if let Err(err) = self.open_path(&path, true) {
                                    self.toast(ToastKind::Error, format!("Could not open: {err}"));
                                }
                            }
                            if let Some(path) = remove_path {
                                self.cfg.remove_recent(&path);
                                self.cfg_dirty = true;
                            }
                        }
                        ui.add_space(24.0);
                        ui.horizontal(|ui| {
                            widgets::kbd(ui, &self.theme, "Ctrl+N");
                            ui.label(
                                RichText::new("New")
                                    .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                    .color(p.text_tertiary),
                            );
                            ui.add_space(8.0);
                            widgets::kbd(ui, &self.theme, "Ctrl+O");
                            ui.label(
                                RichText::new("Open")
                                    .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                    .color(p.text_tertiary),
                            );
                            ui.add_space(8.0);
                            widgets::kbd(ui, &self.theme, "F1");
                            ui.label(
                                RichText::new("Shortcuts")
                                    .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                    .color(p.text_tertiary),
                            );
                        });
                    });
                });
            });
    }
}

fn cfg_sidebar_find_hint(cfg: &Config) -> bool {
    cfg.sidebar_tab == "find"
}

fn resolve_theme(ctx: &egui::Context, mode: ThemeMode) -> ResolvedTheme {
    match mode {
        ThemeMode::Light => ResolvedTheme::Light,
        ThemeMode::Dark => ResolvedTheme::Dark,
        ThemeMode::System => match ctx.system_theme() {
            Some(egui::Theme::Dark) => ResolvedTheme::Dark,
            Some(egui::Theme::Light) => ResolvedTheme::Light,
            None => ResolvedTheme::Light,
        },
    }
}

fn build_layout(cfg: &Config) -> (DockState<Pane>, PresetChrome) {
    // Prefer the persisted layout when it still matches the active preset.
    if cfg.active_preset != "__none" {
        if let Some(value) = &cfg.last_layout {
            if let Ok(dock) = serde_json::from_value::<DockState<Pane>>(value.clone()) {
                if dock.surfaces_count() > 0 && dock.iter_all_tabs().next().is_some() {
                    let chrome = PresetChrome {
                        sidebar_visible: cfg.sidebar_visible,
                        toolbar_visible: cfg.toolbar_visible,
                        status_bar_visible: cfg.status_bar_visible,
                    };
                    return (dock, chrome);
                }
            }
        }
    }
    if let Some(value) = cfg.custom_presets.get(&cfg.active_preset) {
        if let Ok(dock) = serde_json::from_value::<DockState<Pane>>(value.clone()) {
            if dock.iter_all_tabs().next().is_some() {
                let chrome = PresetChrome {
                    sidebar_visible: cfg.sidebar_visible,
                    toolbar_visible: cfg.toolbar_visible,
                    status_bar_visible: cfg.status_bar_visible,
                };
                return (dock, chrome);
            }
        }
    }
    workspace::build_preset(&cfg.active_preset)
}

/// Check and consume a keyboard shortcut.
pub fn shortcut(ctx: &egui::Context, modifiers: Modifiers, key: Key) -> bool {
    let sc = KeyboardShortcut::new(modifiers, key);
    ctx.input_mut(|i| i.consume_shortcut(&sc))
}

/// ParseResult is not Clone; rebuild a lightweight copy for the matching loop.
fn result_clone(r: &crate::doc::ParseResult) -> crate::doc::ParseResult {
    crate::doc::ParseResult {
        doc_id: r.doc_id,
        revision: r.revision,
        parsed: r.parsed.clone(),
        stats: r.stats,
    }
}
