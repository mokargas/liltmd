//! Application state, layout composition, file management and actions.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, FontId, Id, Key, KeyboardShortcut, Modifiers, Pos2, Rect, RichText, Sense, Ui,
    Vec2,
};
use egui_dock::{DockState, TabViewer};
use liltmd_core::files::{self, RecoverySnapshot, RecoveryStore};
use liltmd_core::search::{self, SearchQuery};
use liltmd_core::Transaction;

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

mod search_worker;
use search_worker::{SearchService, SearchText, SYNC_SEARCH_LIMIT};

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AfterSave {
    Stay,
    Close,
    Quit,
}

pub enum Modal {
    ConfirmCloseDoc {
        doc_id: u64,
    },
    ConfirmQuit,
    SavePreset {
        name: String,
    },
    DeletePreset {
        name: String,
    },
    RenamePreset {
        from: String,
        to: String,
    },
    ReplacePreset {
        from: Option<String>,
        name: String,
    },
    DiscardRecovery {
        key: Option<String>,
    },
    SaveFailed {
        doc_id: u64,
        path: PathBuf,
        error: String,
        after: AfterSave,
    },
    UnsavedOpen {
        path: PathBuf,
    },
}

#[derive(Debug, Clone)]
struct SearchPending {
    doc_id: u64,
    revision: u64,
    query: SearchQuery,
    generation: u64,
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
    pub searching: bool,
    last_query: Option<SearchQuery>,
    pending: Option<SearchPending>,
    next_generation: u64,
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
            searching: false,
            last_query: None,
            pending: None,
            next_generation: 1,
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

    fn same_query_fields(&self, query: &SearchQuery) -> bool {
        self.query == query.pattern
            && self.case_sensitive == query.case_sensitive
            && self.whole_word == query.whole_word
            && self.regex == query.regex
    }

    fn pending_matches(&self, doc_id: u64, revision: u64) -> bool {
        self.pending.as_ref().is_some_and(|pending| {
            pending.doc_id == doc_id
                && pending.revision == revision
                && self.same_query_fields(&pending.query)
        })
    }
}

/// Tab viewer bridging egui_dock to the application.
pub struct Viewer<'a> {
    pub app: &'a mut LiltMdApp,
}

impl TabViewer for Viewer<'_> {
    type Tab = Pane;

    fn id(&mut self, tab: &mut Self::Tab) -> Id {
        Id::new(tab.id())
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        let title = if *tab == Pane::Find && !self.app.can_edit() {
            "Find"
        } else {
            tab.title()
        };
        let selected = self.app.active_view == Some(*tab);
        RichText::new(title)
            .font(workspace::tab_font(selected))
            .color(workspace::tab_style(&self.app.theme, selected, false).text_color)
            .into()
    }

    fn tab_style_override(
        &self,
        tab: &Pane,
        style: &egui_dock::TabStyle,
    ) -> Option<egui_dock::TabStyle> {
        // A single view can be active before the dock has a focused leaf.
        (self.app.active_view == Some(*tab)).then(|| egui_dock::TabStyle {
            active: style.focused.clone(),
            active_with_kb_focus: style.focused_with_kb_focus.clone(),
            ..style.clone()
        })
    }

    fn on_tab_button(&mut self, tab: &mut Pane, response: &egui::Response) {
        if self.app.active_view == Some(*tab) {
            let painter = response
                .ctx
                .layer_painter(response.layer_id)
                .with_clip_rect(response.interact_rect);
            // egui_dock draws its one-pixel divider inside the tab bounds.
            let bottom = response.rect.bottom() - response.ctx.pixels_per_point().recip();
            workspace::tab_indicator(&painter, &self.app.theme, response.rect.with_max_y(bottom));
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        if tab.is_document_view() {
            ui.interact(
                ui.max_rect(),
                Id::new(("pane-body", *tab)),
                egui::Sense::hover(),
            );
        }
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

pub struct LiltMdApp {
    pub paths: AppPaths,
    pub cfg: Config,
    pub theme: Theme,
    pub custom_themes: Vec<ThemeSpec>,
    pub theme_load_errors: Vec<String>,
    pub docs: Vec<OpenDoc>,
    pub active: usize,
    pending_close: VecDeque<u64>,
    pub dock: DockState<Pane>,
    // DockArea temporarily owns the dock while it renders the panes.
    pub active_view: Option<Pane>,
    pub sync: SyncState,
    pub parse_service: ParseService,
    pub search_service: SearchService,
    pub snapshots: SnapshotService,
    pub recovery: RecoveryStore,
    recovery_scan: Option<crossbeam_channel::Receiver<Vec<RecoverySnapshot>>>,
    pub sidebar_visible: bool,
    pub sidebar_tab: SidebarTab,
    pub toolbar_visible: bool,
    pub status_bar_visible: bool,
    pub focus_mode: bool,
    pub(crate) focus_cue: Option<(Pane, f64)>,
    pub settings_open: bool,
    pub(crate) focus_before_settings: Option<Id>,
    pub about_open: bool,
    pub updates: crate::updates::Updates,
    pub update_open: bool,
    pub update_feedback: Option<String>,
    pub deferred_update: Option<semver::Version>,
    manual_check: bool,
    pub shortcuts_open: bool,
    pub search: SearchUiState,
    pub modal: Option<Modal>,
    pub modal_id: Option<Id>,
    pub focus_before_modal: Option<Id>,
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
    source_atlas_probe: Option<Arc<egui::Galley>>,
    pub last_doc_id: Option<u64>,
    pub pending_sidebar_focus: bool,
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

impl LiltMdApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        paths: AppPaths,
        mut cfg: Config,
        startup_files: Vec<PathBuf>,
        automation: Option<Automation>,
    ) -> Self {
        fonts::install_with_ui_font(&cc.egui_ctx, cfg.ui_font);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        cc.egui_ctx
            .add_plugin(crate::selection::PreviewText::default());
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

        let theme = Theme::new(resolve_theme(&cc.egui_ctx, cfg.theme));
        theme.apply_global(&cc.egui_ctx, &cfg.typography);
        let recovery = RecoveryStore::new(paths.recovery_dir.clone());
        let (custom_themes, theme_load_errors) = themes::load_custom_themes(&paths.themes_dir);
        let parse_service = ParseService::start_with_repaint(&cc.egui_ctx);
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
            pending_close: VecDeque::new(),
            active_view: workspace::document_view(&dock, None),
            dock,
            sync: SyncState::default(),
            parse_service,
            search_service: SearchService::new(),
            snapshots,
            recovery,
            recovery_scan: None,
            sidebar_visible: chrome.sidebar_visible,
            sidebar_tab: if sidebar_find {
                SidebarTab::Find
            } else {
                SidebarTab::Outline
            },
            toolbar_visible: chrome.toolbar_visible,
            status_bar_visible: chrome.status_bar_visible,
            focus_mode: false,
            focus_cue: None,
            settings_open: false,
            focus_before_settings: None,
            about_open: false,
            updates: Default::default(),
            update_open: false,
            update_feedback: None,
            deferred_update: None,
            manual_check: false,
            shortcuts_open: false,
            search: SearchUiState::default(),
            modal: None,
            modal_id: None,
            focus_before_modal: None,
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
            source_atlas_probe: None,
            last_doc_id: None,
            pending_sidebar_focus: false,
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
        // screenshots and benchmarks are deterministic). Discovery and
        // pruning run in one background pass so startup never blocks on
        // reading or deserializing snapshot files.
        let is_automation = app.automation.is_some();
        if !is_automation {
            if app.cfg.updates.due(crate::updates::now()) {
                app.updates.start(&cc.egui_ctx);
            }
            app.start_recovery_scan(&cc.egui_ctx);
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
        // Keep the exact warm-paper defaults for the built-in "liltmd" family.
        if self.cfg.theme_family == "liltmd" {
            theme = Theme::new(resolved);
            theme.metrics = crate::theme::Metrics::scaled(scale);
        }
        theme.chrome_scale = Theme::density_factor(self.cfg.toolbar_density);
        self.theme = theme;
        self.theme.apply_global(ctx, &self.cfg.typography);
        self.source_atlas_probe = None;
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
        if self.automation.is_some() {
            return;
        }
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

    // Only Restore may claim a previous session's snapshot. A clean tab can
    // otherwise delete a deferred draft on close, even without an edit.
    fn protect_existing_draft(store: &files::RecoveryStore, doc: &mut OpenDoc) {
        if store
            .dir()
            .join(format!("{}.json", doc.recovery_key))
            .exists()
        {
            doc.recovery_key = format!("draft-{}-{}", now_ms(), doc.doc.id);
        }
    }

    pub fn new_document(&mut self) {
        let mut doc = OpenDoc::new_untitled("");
        Self::protect_existing_draft(&self.recovery, &mut doc);
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.sync.reset(0);
        self.search.dirty = true;
        if self.active_view.is_none() {
            self.open_pane(Pane::Visual);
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
            self.switch_doc(idx);
            return Ok(());
        }
        let loaded = files::load_file(&path).map_err(|e| e.to_string())?;
        let mut open = OpenDoc::from_loaded(&path, loaded);
        Self::protect_existing_draft(&self.recovery, &mut open);
        self.docs.push(open);
        self.active = self.docs.len() - 1;
        self.sync.reset(0);
        self.cfg.touch_recent(&path);
        self.cfg.set_dir(&path);
        self.cfg_dirty = true;
        self.search.dirty = true;
        let doc = &mut self.docs[self.active];
        doc.refresh_parse(&self.parse_service);
        if self.active_view.is_none() {
            self.open_pane(Pane::Visual);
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
        if let Some(path) = self.save_path(self.active) {
            self.save_document(self.active, &path, AfterSave::Stay);
        }
    }

    pub fn save_active_as_dialog(&mut self) {
        if let Some(path) = self.choose_save_path(self.active) {
            self.save_document(self.active, &path, AfterSave::Stay);
        }
    }

    pub(crate) fn save_path(&self, index: usize) -> Option<PathBuf> {
        self.docs
            .get(index)?
            .doc
            .path
            .clone()
            .or_else(|| self.choose_save_path(index))
    }

    pub(crate) fn choose_save_path(&self, index: usize) -> Option<PathBuf> {
        let doc = self.docs.get(index)?;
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
        dialog.save_file()
    }

    pub(crate) fn save_document(&mut self, index: usize, path: &Path, after: AfterSave) -> bool {
        let doc_id = self.docs[index].doc.id;
        let doc = &mut self.docs[index];
        self.snapshots.cancel(&doc.recovery_key);
        if let Err(err) = doc.save_to(path, &self.recovery) {
            // Requeue any pending recovery write cancelled before the save.
            doc.last_snapshot_rev = u64::MAX;
            self.modal = Some(Modal::SaveFailed {
                doc_id: doc.doc.id,
                path: path.to_owned(),
                error: err.to_string(),
                after,
            });
            return false;
        }
        doc.recovery_key = liltmd_core::files::recovery_key(Some(path), doc.doc.id);
        Self::protect_existing_draft(&self.recovery, doc);
        self.cfg.touch_recent(path);
        self.cfg.set_dir(path);
        self.cfg_dirty = true;
        match after {
            AfterSave::Stay => {
                let title = doc.title.clone();
                self.toast(ToastKind::Success, format!("Saved {title}"));
            }
            AfterSave::Close => self.finish_close_doc(doc_id),
            AfterSave::Quit => {}
        }
        true
    }

    pub(crate) fn save_chosen_document(
        &mut self,
        index: usize,
        path: Option<PathBuf>,
        after: AfterSave,
    ) -> Option<bool> {
        let path = path?;
        Some(self.save_document(index, &path, after))
    }

    pub fn request_close_doc(&mut self, index: usize) {
        if index < self.docs.len() {
            self.request_close_docs(index..index + 1);
        }
    }

    pub fn request_close_docs(&mut self, range: std::ops::Range<usize>) {
        let len = self.docs.len();
        let start = range.start.min(len);
        let end = range.end.min(len);
        if start >= end {
            return;
        }
        self.pending_close = self.docs[start..end].iter().map(|doc| doc.doc.id).collect();
        self.advance_close_docs();
    }

    fn advance_close_docs(&mut self) {
        while let Some(doc_id) = self.pending_close.front().copied() {
            let Some(index) = self.docs.iter().position(|doc| doc.doc.id == doc_id) else {
                self.pending_close.pop_front();
                continue;
            };
            if self.docs[index].is_dirty() {
                self.modal = Some(Modal::ConfirmCloseDoc { doc_id });
                return;
            }
            self.pending_close.pop_front();
            self.remove_doc(index);
        }
    }

    pub(crate) fn finish_close_doc(&mut self, doc_id: u64) {
        self.pending_close.retain(|&id| id != doc_id);
        if let Some(index) = self.docs.iter().position(|doc| doc.doc.id == doc_id) {
            self.remove_doc(index);
        }
        self.advance_close_docs();
    }

    pub(crate) fn cancel_pending_close(&mut self) {
        self.pending_close.clear();
    }

    pub fn remove_doc(&mut self, index: usize) {
        if index >= self.docs.len() {
            return;
        }
        let doc = self.docs.remove(index);
        self.snapshots.cancel(&doc.recovery_key);
        let _ = self.recovery.remove_snapshot(&doc.recovery_key);
        self.parse_service.forget(doc.doc.id);
        self.cancel_search_for_doc(doc.doc.id);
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
        self.can_edit() && self.apply_transaction(tx)
    }

    pub(crate) fn apply_transaction(&mut self, tx: Transaction) -> bool {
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
        if !self.can_edit() {
            return;
        }
        if let Some(doc) = self.docs.get_mut(self.active) {
            if let Some(label) = doc.doc.undo() {
                doc.refresh_parse(&self.parse_service);
                self.search.dirty = true;
                self.toast(ToastKind::Info, format!("Undo: {label}"));
            }
        }
    }

    pub fn redo(&mut self) {
        if !self.can_edit() {
            return;
        }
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
        self.sync_active_view();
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

    pub fn can_edit(&self) -> bool {
        matches!(self.active_view, Some(Pane::Source | Pane::Visual))
    }

    pub fn sync_active_view(&mut self) {
        self.active_view = workspace::document_view(&self.dock, self.active_view);
    }

    pub fn open_pane(&mut self, pane: Pane) {
        workspace::open_pane(&mut self.dock, pane);
        self.sync_active_view();
    }

    pub fn toggle_focus_mode(&mut self) {
        self.focus_mode = !self.focus_mode;
        self.focus_cue = None;
        if self.focus_mode && self.active_view.is_none() {
            self.open_pane(Pane::Visual);
        }
    }

    // ------------------------------------------------------------------
    // Search
    // ------------------------------------------------------------------

    pub fn open_find(&mut self, replace: bool) {
        self.focus_mode = false;
        self.sidebar_tab = SidebarTab::Find;
        self.sidebar_visible = true;
        self.search.show_replace = replace && self.can_edit();
        self.search.focus_requested = true;
        if replace {
            self.search.replace_focus_requested = false;
        }
        if !workspace::has_pane(&self.dock, Pane::Find) {
            // Keep find in the sidebar by default; if the Find pane is docked it
            // shares the same state.
        }
    }

    /// Current document text for search. Reuse the parsed snapshot when it
    /// matches the current revision; only materialize from the rope while a
    /// background parse is still pending.
    fn search_text(doc: &OpenDoc) -> std::borrow::Cow<'_, str> {
        if doc.parsed_is_current() {
            std::borrow::Cow::Borrowed(doc.parsed_text.as_str())
        } else {
            let mut text = String::new();
            doc.doc.write_to(&mut text);
            std::borrow::Cow::Owned(text)
        }
    }

    pub fn refresh_search(&mut self) {
        self.refresh_search_inner(None);
    }

    pub fn refresh_search_in(&mut self, ctx: &egui::Context) {
        self.refresh_search_inner(Some(ctx));
    }

    fn refresh_search_inner(&mut self, ctx: Option<&egui::Context>) {
        let Some(doc) = self.docs.get(self.active) else {
            if let Some(pending) = self.search.pending.take() {
                self.search_service.forget(pending.doc_id);
            }
            self.search.searching = false;
            self.search.dirty = false;
            self.search.matches.clear();
            self.search.error = None;
            self.search.active = 0;
            self.search.last_doc = None;
            self.search.last_rev = u64::MAX;
            self.search.last_query = None;
            return;
        };
        let doc_id = doc.doc.id;
        let rev = doc.doc.revision();
        let current = self.search.last_doc == Some(doc_id)
            && self.search.last_rev == rev
            && self
                .search
                .last_query
                .as_ref()
                .is_some_and(|q| self.search.same_query_fields(q));
        let pending_current = self.search.pending_matches(doc_id, rev);
        if let Some(old_doc) = self
            .search
            .pending
            .as_ref()
            .filter(|p| p.doc_id != doc_id)
            .map(|p| p.doc_id)
        {
            self.search_service.forget(old_doc);
            self.search.pending = None;
            self.search.searching = false;
        }
        if pending_current {
            self.search.dirty = false;
            if let Some(ctx) = ctx {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            return;
        }
        if current && !self.search.dirty {
            return;
        }
        let len = doc.doc.len_bytes();
        let q = self.search.query();
        if let Some(pending) = self.search.pending.take() {
            self.search_service.forget(pending.doc_id);
        }
        self.search.searching = false;
        self.search.dirty = false;
        self.search.matches.clear();
        self.search.error = None;
        self.search.last_doc = None;
        self.search.last_rev = u64::MAX;
        self.search.last_query = None;
        if q.is_empty() {
            self.search.active = 0;
            self.search.last_doc = Some(doc_id);
            self.search.last_rev = rev;
            self.search.last_query = Some(q);
            return;
        }
        if len <= SYNC_SEARCH_LIMIT {
            let found = {
                let text = Self::search_text(doc);
                search::find_matches(&text, &q)
            };
            self.search.last_doc = Some(doc_id);
            self.search.last_rev = rev;
            self.search.last_query = Some(q);
            match found {
                Ok(matches) => {
                    self.search.matches = matches;
                    if self.search.active >= self.search.matches.len() {
                        self.search.active = 0;
                    }
                }
                Err(err) => {
                    self.search.matches.clear();
                    self.search.error = Some(err);
                    self.search.active = 0;
                }
            }
            return;
        }
        let text = if doc.parsed_is_current() {
            SearchText::Shared(Arc::clone(&doc.parsed_text))
        } else {
            SearchText::Snapshot(doc.doc.text_snapshot())
        };
        let generation = self.search.next_generation.max(1);
        self.search.next_generation = generation.wrapping_add(1).max(1);
        self.search.pending = Some(SearchPending {
            doc_id,
            revision: rev,
            query: q.clone(),
            generation,
        });
        self.search.searching = true;
        self.search_service
            .request(doc_id, rev, generation, q, text);
        if let Some(ctx) = ctx {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    pub fn poll_search(&mut self, ctx: &egui::Context) {
        loop {
            let result = match self.search_service.try_recv() {
                Ok(result) => result,
                Err(crossbeam_channel::TryRecvError::Empty) => break,
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    let Some(pending) = &self.search.pending else {
                        break;
                    };
                    search_worker::SearchResult {
                        doc_id: pending.doc_id,
                        revision: pending.revision,
                        generation: pending.generation,
                        result: Err("Search stopped. Change the query to try again.".into()),
                    }
                }
            };
            let Some(pending) = &self.search.pending else {
                continue;
            };
            if result.doc_id != pending.doc_id
                || result.revision != pending.revision
                || result.generation != pending.generation
            {
                continue;
            }
            let valid = self.docs.get(self.active).is_some_and(|doc| {
                doc.doc.id == pending.doc_id
                    && doc.doc.revision() == pending.revision
                    && self.search.same_query_fields(&pending.query)
            });
            if !valid {
                continue;
            }
            let pending = self.search.pending.take().unwrap();
            self.search.searching = false;
            self.search.last_doc = Some(pending.doc_id);
            self.search.last_rev = pending.revision;
            self.search.last_query = Some(pending.query);
            match result.result {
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
                    self.search.active = 0;
                }
            }
            ctx.request_repaint();
        }
        if let Some(pending) = self.search.pending.as_ref() {
            let valid = self.docs.get(self.active).is_some_and(|doc| {
                doc.doc.id == pending.doc_id
                    && doc.doc.revision() == pending.revision
                    && self.search.same_query_fields(&pending.query)
            });
            if !valid {
                if let Some(old) = self.search.pending.take() {
                    self.search_service.forget(old.doc_id);
                }
                self.search.searching = false;
                self.search.dirty = true;
                ctx.request_repaint();
            }
        }
        if self.search.searching {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn cancel_search_for_doc(&mut self, doc_id: u64) {
        if self
            .search
            .pending
            .as_ref()
            .is_some_and(|p| p.doc_id == doc_id)
        {
            self.search.pending = None;
            self.search.searching = false;
            self.search.dirty = true;
        }
        if self.search.last_doc == Some(doc_id) {
            self.search.last_doc = None;
            self.search.last_rev = u64::MAX;
            self.search.last_query = None;
            self.search.matches.clear();
            self.search.error = None;
            self.search.active = 0;
        }
        self.search_service.forget(doc_id);
    }

    fn ensure_search_current_for_edit(&mut self) -> bool {
        let Some(doc) = self.docs.get(self.active) else {
            return false;
        };
        let doc_id = doc.doc.id;
        let rev = doc.doc.revision();
        let current = self.search.last_doc == Some(doc_id)
            && self.search.last_rev == rev
            && self
                .search
                .last_query
                .as_ref()
                .is_some_and(|q| self.search.same_query_fields(q))
            && self.search.pending.is_none()
            && !self.search.dirty;
        if current {
            return true;
        }
        let q = self.search.query();
        let found = if q.is_empty() {
            Ok(Vec::new())
        } else {
            let text = Self::search_text(doc);
            search::find_matches(&text, &q)
        };
        if let Some(pending) = self.search.pending.take() {
            self.search_service.forget(pending.doc_id);
        }
        self.search.searching = false;
        self.search.dirty = false;
        self.search.last_doc = Some(doc_id);
        self.search.last_rev = rev;
        self.search.last_query = Some(q);
        match found {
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
                self.search.active = 0;
            }
        }
        true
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
        if !self.can_edit() {
            return;
        }
        if !self.ensure_search_current_for_edit() {
            return;
        }
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let Some(range) = self.search.matches.get(self.search.active).cloned() else {
            return;
        };
        let original = doc.doc.slice_fast(range.start, range.end);
        let q = self.search.query();
        let new_text = search::replacement_for(
            &original,
            &(0..original.len()),
            &q,
            &self.search.replacement,
        );
        if original != new_text {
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
        if !self.can_edit() {
            return;
        }
        self.refresh_search();
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let q = self.search.query();
        let replaced = {
            let text = Self::search_text(doc);
            search::replace_all(&text, &q, &self.search.replacement)
        };
        match replaced {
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
                let identity = self
                    .docs
                    .get(self.active)
                    .map(|doc| (doc.doc.id, doc.doc.revision()));
                if let Some(pending) = self.search.pending.take() {
                    self.search_service.forget(pending.doc_id);
                }
                self.search.searching = false;
                self.search.matches.clear();
                self.search.error = Some(err);
                self.search.active = 0;
                if let Some((doc_id, rev)) = identity {
                    self.search.last_doc = Some(doc_id);
                    self.search.last_rev = rev;
                    self.search.last_query = Some(q);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Background work: parsing, recovery, external changes
    // ------------------------------------------------------------------

    pub fn check_for_updates(&mut self, ctx: &egui::Context) {
        if self.automation.is_none() && !self.manual_check {
            self.manual_check = true;
            self.update_feedback = None;
            self.updates.start(ctx);
            if !self.settings_open {
                self.toast(ToastKind::Info, CHECKING_UPDATES);
            }
        }
    }

    fn finish_update_check(&mut self, result: Result<(), ()>) {
        self.cfg_dirty = true;
        let manual = std::mem::take(&mut self.manual_check);
        if manual {
            self.toasts.retain(|t| t.message != CHECKING_UPDATES);
        }
        let (kind, message) = match result {
            Ok(()) if self.cfg.updates.available.is_some() => {
                if manual {
                    self.settings_open = false;
                    self.update_open = true;
                }
                return;
            }
            Ok(()) => (ToastKind::Success, "LiltMD is up to date."),
            Err(()) => (
                ToastKind::Error,
                "Could not check GitHub for updates. Try again later.",
            ),
        };
        self.update_feedback = Some(message.to_owned());
        if manual && !self.settings_open {
            self.toast(kind, message);
        }
    }

    const RECOVERY_MAX_AGE_MS: u64 = 14 * 24 * 60 * 60 * 1000;

    fn start_recovery_scan(&mut self, ctx: &egui::Context) {
        let now = now_ms();
        let (tx, rx) = crossbeam_channel::unbounded::<Vec<RecoverySnapshot>>();
        let store = self.recovery.clone();
        let repaint = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("liltmd-recovery".into())
            .spawn(move || {
                let prompts = store.scan_and_prune(now, Self::RECOVERY_MAX_AGE_MS);
                if tx.send(prompts).is_ok() {
                    repaint.request_repaint();
                }
            });
        match spawned {
            Ok(_) => self.recovery_scan = Some(rx),
            Err(err) => {
                log::warn!("recovery scan worker failed to start: {err}");
                let prompts = self.recovery.scan_and_prune(now, Self::RECOVERY_MAX_AGE_MS);
                if !prompts.is_empty() {
                    self.recovery_prompts = prompts;
                }
            }
        }
    }

    fn poll_recovery_scan(&mut self) {
        let result = self.recovery_scan.as_ref().map(|rx| rx.try_recv());
        match result {
            Some(Ok(mut prompts)) => {
                self.recovery_scan = None;
                if self.automation.is_none() {
                    // Snapshots for tabs opened while the scan ran belong to
                    // the live session, not a previous crash.
                    prompts
                        .retain(|snap| !self.docs.iter().any(|doc| doc.recovery_key == snap.key));
                    if !prompts.is_empty() && self.recovery_prompts.is_empty() {
                        self.recovery_prompts = prompts;
                    }
                }
            }
            Some(Err(crossbeam_channel::TryRecvError::Disconnected)) => {
                self.recovery_scan = None;
            }
            Some(Err(crossbeam_channel::TryRecvError::Empty)) | None => {}
        }
    }

    pub fn poll_background(&mut self, ctx: &egui::Context) {
        self.poll_recovery_scan();
        if let Some(result) = self.updates.poll(&mut self.cfg.updates) {
            self.finish_update_check(result);
        }
        // Parse results.
        while let Some(result) = self.parse_service.try_recv() {
            let revision = result.revision;
            let Some(doc) = self.docs.iter_mut().find(|doc| doc.doc.id == result.doc_id) else {
                continue;
            };
            if doc.accept_parse(result) && revision == self.bench_edit_rev {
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

        // Scripted edits must not overwrite a real session's recovery data.
        if self.automation.as_ref().is_some_and(Automation::is_active) {
            return;
        }
        // Crash-recovery snapshots for dirty documents.
        let now = now_ms();
        for doc in &mut self.docs {
            let rev = doc.doc.revision();
            if doc.is_dirty()
                && rev != doc.last_snapshot_rev
                && now.saturating_sub(doc.last_snapshot_ms) >= 1200
            {
                let snap = doc.make_snapshot_request();
                // The UI thread only captures metadata and a cheap text
                // snapshot; materialization, JSON serialization and writing
                // happen on the `liltmd-snapshots` worker.
                self.snapshots.request_pending(snap);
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

        if modal_open {
            if shortcut(ctx, Modifiers::NONE, Key::Escape) {
                self.cancel_modal();
            }
            return;
        }
        if self.about_open {
            return; // The top modal owns Escape, even when opened from Settings.
        }
        if shortcut(ctx, cmd, Key::Comma) {
            self.settings_open = !self.settings_open;
            return;
        }
        // Let Settings and its popups handle Escape and navigation, not the editor.
        if self.settings_open {
            return;
        }
        if (self.shortcuts_open || self.update_open)
            && !egui::Popup::is_any_open(ctx)
            && shortcut(ctx, Modifiers::NONE, Key::Escape)
        {
            if self.update_open {
                self.update_open = false;
            } else {
                self.shortcuts_open = false;
            }
            return;
        }

        // Always-available window shortcuts.
        if shortcut(ctx, cmd, Key::Q) && !cfg!(target_os = "macos") {
            self.request_quit(ctx);
        }
        if self.focus_mode && shortcut(ctx, Modifiers::NONE, Key::Escape) {
            self.focus_mode = false;
        }
        if shortcut(ctx, Modifiers::NONE, Key::F1) {
            self.shortcuts_open = true;
        }

        // Dock clicks arrive on release. Route a selection drag before either
        // editor sees this frame's keys, respecting floating windows and menus.
        if !self.focus_mode && ctx.input(|i| i.pointer.any_pressed()) {
            for pane in [Pane::Source, Pane::Visual, Pane::Preview] {
                if ctx
                    .read_response(Id::new(("pane-body", pane)))
                    .is_some_and(|r| r.contains_pointer())
                {
                    if self.active_view != Some(pane) {
                        ctx.memory_mut(|m| m.stop_text_input());
                        self.open_pane(pane);
                    }
                    break;
                }
            }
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

        for (key, pane) in [
            (Key::Num1, Pane::Source),
            (Key::Num2, Pane::Visual),
            (Key::Num3, Pane::Preview),
            (Key::Num4, Pane::Outline),
            (Key::Num5, Pane::Find),
        ] {
            if shortcut(ctx, Modifiers::ALT, key) {
                ctx.memory_mut(|m| m.stop_text_input());
                self.open_pane(pane);
                if !pane.is_document_view() {
                    self.focus_mode = false;
                }
                if let Some(doc) = self.active_doc_mut() {
                    doc.source.focus_requested = pane == Pane::Source;
                    if let Some(edit) = &mut doc.visual.view.active_edit {
                        edit.focus_requested = pane == Pane::Visual;
                    }
                }
            }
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
            if !doc.is_dirty() && self.automation.is_none() {
                self.snapshots.cancel(&doc.recovery_key);
                let _ = self.recovery.remove_snapshot(&doc.recovery_key);
            }
        }
        self.allow_close = true;
        self.save_config(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub(crate) fn save_all_and_quit(&mut self, ctx: &egui::Context) {
        for index in 0..self.docs.len() {
            if !self.docs[index].is_dirty() {
                continue;
            }
            if self.docs[index].doc.path.is_none() {
                self.switch_doc(index);
            }
            let Some(path) = self.save_path(index) else {
                self.modal = Some(Modal::ConfirmQuit);
                return;
            };
            if !self.save_document(index, &path, AfterSave::Quit) {
                return;
            }
        }
        self.quit_now(ctx);
    }

    // ------------------------------------------------------------------
    // Panes
    // ------------------------------------------------------------------

    pub fn show_pane(&mut self, ui: &mut Ui, pane: Pane) {
        if self.docs.is_empty() {
            self.show_welcome(ui);
            return;
        }
        if !self.search.query.is_empty() {
            self.refresh_search_in(ui.ctx());
        }
        let doc = &self.docs[self.active];
        self.sync.selection.bind(
            self.active_view,
            doc.doc.id,
            doc.doc.revision(),
            self.cfg.sync_selection && doc.parsed_is_current(),
        );
        let search = crate::rich::SearchHighlights::new(
            &self.search.matches,
            self.search.active,
            self.search.last_doc,
            self.search.last_rev,
        );
        match pane {
            Pane::Source => {
                if self.active_view != Some(Pane::Source) {
                    let doc = &mut self.docs[self.active];
                    doc.source.focus_requested = false;
                    ui.memory_mut(|m| m.surrender_focus(Id::new(("source-editor", doc.doc.id))));
                }
                // egui drops its galleys when the atlas is rebuilt, sometimes a
                // pass after a theme switch. Track a tiny layout in that cache
                // rather than rehashing the entire Source job on idle frames.
                let probe = ui.fonts_mut(|f| f.layout_job(Default::default()));
                if self
                    .source_atlas_probe
                    .as_ref()
                    .is_none_or(|old| !Arc::ptr_eq(old, &probe))
                {
                    for doc in &mut self.docs {
                        doc.source.galley_cache = None;
                    }
                    self.source_atlas_probe = Some(probe);
                }
                views::source::show(
                    ui,
                    &self.theme,
                    &self.cfg.typography,
                    &mut self.docs[self.active],
                    &mut self.sync,
                    &self.parse_service,
                    &search,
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
                    self.active_view == Some(Pane::Visual),
                    self.focus_mode,
                );
            }
            Pane::Preview => {
                let link = views::preview::show(
                    ui,
                    &self.theme,
                    &self.cfg.typography,
                    &mut self.docs[self.active],
                    &mut self.sync,
                    &self.parse_service,
                    &search,
                );
                let viewport = self.docs[self.active]
                    .preview
                    .viewport
                    .unwrap_or(ui.max_rect());
                if let Some(query) = self.sync.selection.preview_actions(
                    ui,
                    &self.theme,
                    self.menu_popup_frame(),
                    viewport,
                ) {
                    self.search.query = query;
                    self.search.regex = false;
                    self.search.whole_word = false;
                    self.search.active = 0;
                    self.search.dirty = true;
                    self.open_find(false);
                }
                if let Some((relative, fragment)) = link {
                    let Some(dir) = self.docs[self.active]
                        .doc
                        .path
                        .as_deref()
                        .and_then(Path::parent)
                    else {
                        self.toast(
                            ToastKind::Info,
                            "Save this document before opening relative links.",
                        );
                        return;
                    };
                    let path = dir.join(relative);
                    match self.open_path(&path, false) {
                        Ok(()) => self.sync.pending_fragment = fragment,
                        Err(err) => self.toast(
                            ToastKind::Error,
                            format!("Could not open {}: {err}", path.display()),
                        ),
                    }
                    ui.ctx().request_repaint();
                }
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
        let u = self.theme.unit();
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
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = self.theme.metrics.panel_padding;
                            widgets::brand_mark(ui, 52.0 * u);
                            widgets::wordmark(ui, &self.theme, 36.0);
                        });
                        ui.add_space(10.0 * u);
                        ui.label(
                            RichText::new("A calm, native place to write Markdown.")
                                .font(FontId::new(
                                    fonts::fs(16.0),
                                    fonts::family(fonts::DOC_SERIF_ITALIC),
                                ))
                                .color(p.text_secondary),
                        );
                        ui.add_space(18.0 * u);
                        ui.horizontal_wrapped(|ui| {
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

const CHECKING_UPDATES: &str = "Checking for updates…";

/// Check and consume a keyboard shortcut.
pub fn shortcut(ctx: &egui::Context, modifiers: Modifiers, key: Key) -> bool {
    let sc = KeyboardShortcut::new(modifiers, key);
    ctx.input_mut(|i| i.consume_shortcut(&sc))
}

#[cfg(test)]
mod editor_interactions;

#[cfg(test)]
mod search_tests;

#[cfg(test)]
pub(crate) fn screenshot_app(ctx: &egui::Context, dir: &Path) -> LiltMdApp {
    let paths = AppPaths {
        data_dir: dir.to_owned(),
        config_dir: dir.to_owned(),
        config_file: dir.join("config.json"),
        recovery_dir: dir.join("recovery"),
        themes_dir: dir.join("themes"),
    };
    LiltMdApp::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        paths,
        Config {
            theme: ThemeMode::Light,
            ..Config::default()
        },
        vec![],
        Some(Automation {
            screenshot: Some(dir.join("test.png")),
            ..Default::default()
        }),
    )
}

#[cfg(test)]
pub(crate) fn painted_text(
    output: &egui::FullOutput,
) -> impl Iterator<Item = &egui::epaint::TextShape> {
    output.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) if s.clip_rect.intersects(t.visual_bounding_rect()) => Some(t),
        _ => None,
    })
}

#[test]
fn screenshot_demo_welcome_keeps_the_workspace_empty() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    crate::commands::setup_demo(&mut app, "welcome", &ctx);
    assert!(app.docs.is_empty());
}

#[test]
fn screenshot_demo_slash_keeps_the_menu_open_after_layout() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    crate::commands::setup_demo(&mut app, "slash", &ctx);
    let mut menu_visible = false;
    for _ in 0..3 {
        let mut output = ctx.run_ui(Default::default(), |ui| app.show_central(ui));
        output.textures_delta.clear();
        menu_visible = painted_text(&output).any(|t| t.galley.text() == "Heading 1");
    }
    assert!(menu_visible);
}

#[test]
fn focus_identifies_the_pane_briefly_on_entry_and_switch() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.apply_preset("WYSIWYG");
    app.docs.push(OpenDoc::new_untitled("# Title"));
    app.toggle_focus_mode();
    for (time, pane, expected) in [
        (0.0, Pane::Visual, Some("Visual editor")),
        (1.99, Pane::Visual, Some("Visual editor")),
        (2.0, Pane::Visual, None),
        (3.1, Pane::Preview, Some("Preview · Read-only")),
        (4.0, Pane::Source, Some("Source editor")),
        (5.2, Pane::Source, Some("Source editor")),
        (6.0, Pane::Source, None),
    ] {
        if app.active_view != Some(pane) {
            app.open_pane(pane);
        }
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.show_focus_mode(ui));
        output.textures_delta.clear();
        let cue = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains("Esc") => Some(t.galley.text()),
            _ => None,
        });
        assert_eq!(cue.is_some(), expected.is_some(), "{pane:?} at {time}");
        if let Some(title) = expected {
            assert!(cue.unwrap().contains(title));
        }
    }
}

#[test]
fn visual_focus_hides_block_handles_until_exit() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.apply_preset("Writing");
    app.docs.push(OpenDoc::new_untitled("A paragraph"));
    for focused in [false, true, false] {
        if app.focus_mode != focused {
            app.toggle_focus_mode();
        }
        let input = egui::RawInput {
            events: vec![egui::Event::PointerMoved(egui::pos2(85.0, 38.0))],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_width(500.0);
            app.show_pane(ui, Pane::Visual);
        });
        output.textures_delta.clear();
        let handle = output.shapes.iter().any(|s| {
            matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == egui_phosphor::regular::DOTS_SIX_VERTICAL)
        });
        assert_eq!(handle, !focused, "focus mode: {focused}");
    }
}

#[test]
fn preview_distinguishes_completed_and_open_tasks_from_editor_checkboxes() {
    use egui_phosphor::regular::{CHECK_CIRCLE, CIRCLE};
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.apply_preset("Reading");
    app.docs
        .push(OpenDoc::new_untitled("- [x] Done\n- [ ] Next"));
    let mut output = ctx.run_ui(Default::default(), |ui| app.show_pane(ui, Pane::Preview));
    output.textures_delta.clear();
    for icon in [CHECK_CIRCLE, CIRCLE] {
        assert!(output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == icon)));
    }
}

#[test]
fn preview_toolbar_does_not_present_a_layout_as_an_editing_mode() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.apply_preset("WYSIWYG");
    app.docs.push(OpenDoc::new_untitled("# Title"));
    app.open_pane(Pane::Preview);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        ui.set_width(1360.0);
        ui.set_height(44.0);
        app.show_toolbar(ui);
    });
    output.textures_delta.clear();
    let labels: Vec<_> = painted_text(&output).map(|t| t.galley.text()).collect();
    assert!(labels.contains(&"Select text to copy"), "{labels:?}");
    assert!(labels.contains(&"Preview active"), "{labels:?}");
    assert!(!labels.contains(&"WYSIWYG"), "{labels:?}");
    assert!(labels.contains(&"Layout"));
}

#[test]
fn outline_does_not_paint_over_sidebar_navigation() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(OpenDoc::new_untitled("# Title"));
    let mut output = ctx.run_ui(Default::default(), |ui| {
        ui.set_width(240.0);
        app.show_sidebar_panel(ui);
    });
    output.textures_delta.clear();
    for label in ["Outline", "Find"] {
        let mut shapes = output.shapes.iter();
        let center = shapes
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("missing sidebar tab");
        assert!(
            !shapes.any(|s| s.clip_rect.contains(center)
                && matches!(&s.shape,
                    egui::Shape::Rect(r) if r.fill.a() == 255 && r.rect.contains(center)
                )),
            "{label} is covered"
        );
    }
}

#[test]
fn preview_preserves_history_and_blocks_edits() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(OpenDoc::new_untitled("text"));
    assert!(app.apply_tx(Transaction::replace("type", 4, 4, "!")));
    app.apply_preset("Reading");
    app.undo();
    assert_eq!(app.docs[0].doc.text(), "text!");
    app.set_active_block_heading(Some(2));
    app.open_find(true);
    assert!(!app.search.show_replace);
    app.search.query = "text".into();
    app.search.replacement = "changed".into();
    app.replace_current();
    app.replace_all();
    assert_eq!(app.docs[0].doc.text(), "text!");
    app.apply_preset("Source");
    app.undo();
    assert_eq!(app.docs[0].doc.text(), "text");
    app.apply_preset("Reading");
    app.redo();
    assert_eq!(app.docs[0].doc.text(), "text");
    app.apply_preset("Default");
    app.redo();
    assert_eq!(app.docs[0].doc.text(), "text!");
}

#[test]
fn search_uses_current_text_while_large_parse_is_pending() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    let text = "needle\n\n".repeat(60_000);
    app.docs.push(OpenDoc::new_untitled(&text));
    app.search.query = "needle".into();
    app.search.dirty = true;
    app.refresh_search();
    assert!(app.search.searching);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.search.searching {
        assert!(Instant::now() < deadline, "initial search timed out");
        app.poll_search(&ctx);
        std::thread::yield_now();
    }
    let before = app.search.matches.len();
    assert_eq!(before, 60_000);

    let at = app.docs[0].doc.len_bytes();
    assert!(app.apply_tx(Transaction::insert("Typing", at, " needle")));
    assert!(app.docs[0].parse_pending);
    assert!(!app.docs[0].parsed_is_current());
    app.search.dirty = true;
    app.refresh_search();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.search.searching {
        assert!(Instant::now() < deadline, "updated search timed out");
        app.poll_search(&ctx);
        std::thread::yield_now();
    }
    assert_eq!(app.search.matches.len(), before + 1);
    assert_eq!(app.search.matches.last().unwrap().start, at + 1);
}

#[test]
fn replace_current_handles_regex_captures_on_match_slice() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(OpenDoc::new_untitled("foo123 bar45"));
    app.search.query = r"([a-z]+)(\d+)".into();
    app.search.regex = true;
    app.search.replacement = "$2-$1".into();
    app.search.active = 1;
    app.refresh_search();
    assert_eq!(app.search.matches.len(), 2);
    app.replace_current();
    assert_eq!(app.docs[0].doc.text(), "foo123 45-bar");
}

#[test]
fn preview_drag_copies_rendered_text_without_formatting_or_editing() {
    use egui::{pos2, Event, OutputCommand, PointerButton};
    for (markdown, x, y) in [
        ("**café**", 45., 36.),
        ("# café", 45., 41.),
        ("| café |\n| --- |\n| tea |", 54., 41.),
        ("```\ncafé\n```", 58., 72.),
        ("---\ncafé: tea\n---\n", 54., 70.),
    ] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.apply_preset("Reading");
        app.docs.push(OpenDoc::new_untitled(markdown));
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(500.0);
                    app.show_pane(ui, Pane::Preview);
                },
            );
            output.textures_delta.clear();
            output.platform_output.commands
        };
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(vec![]);
        let start = pos2(x, y);
        let end = pos2(
            if markdown.starts_with("---") {
                86.
            } else {
                175.
            },
            y,
        );
        frame(vec![Event::PointerMoved(start), button(start, true)]);
        frame(vec![Event::PointerMoved(end)]);
        frame(vec![button(end, false)]);
        let commands = frame(vec![Event::Copy]);
        assert!(
            commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(text) if text == "café")),
            "{markdown:?}: {commands:?}"
        );
        assert_eq!(app.docs[0].doc.text(), markdown);
    }
}

#[test]
fn settings_keeps_update_results_without_duplicate_notifications() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.settings_open = true;
    app.manual_check = true;
    app.finish_update_check(Err(()));
    assert!(app
        .update_feedback
        .as_deref()
        .unwrap_or_default()
        .contains("Could not check"));
    app.manual_check = true;
    app.finish_update_check(Ok(()));
    assert_eq!(
        app.update_feedback.as_deref(),
        Some("LiltMD is up to date.")
    );
    assert!(app.toasts.is_empty());
    app.settings_open = false;
    app.manual_check = true;
    app.finish_update_check(Err(()));
    assert_eq!(app.toasts.len(), 1);
    app.cfg_dirty = false;
    app.finish_update_check(Err(()));
    assert!(app.cfg_dirty, "persist the automatic retry delay");
    assert_eq!(app.toasts.len(), 1, "automatic failures stay quiet");
}

#[test]
fn settings_keeps_keys_out_of_the_document_and_returns_focus() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.automation.as_mut().unwrap().frame = 1;
    app.new_document();
    let frame = |app: &mut LiltMdApp, events| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100., 720.),
            )),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        output.textures_delta.clear();
        ctx.memory(|m| m.focused())
    };
    let key = |key, modifiers| {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]
    };
    frame(&mut app, vec![]);
    let before = frame(&mut app, vec![]).expect("new document has keyboard focus");
    let mut open = key(Key::Comma, Modifiers::COMMAND);
    open.push(egui::Event::Text("opening".into()));
    frame(&mut app, open);
    assert!(app.settings_open);
    frame(&mut app, key(Key::N, Modifiers::COMMAND));
    assert_eq!(app.docs.len(), 1);
    frame(&mut app, vec![egui::Event::Text("hidden".into())]);
    assert_eq!(app.docs[0].doc.text(), "");
    for _ in 0..32 {
        if let Some(id) = frame(&mut app, key(Key::Tab, Modifiers::NONE)) {
            let layer = ctx.read_response(id).unwrap().layer_id;
            assert_eq!(Some(layer), ctx.memory(|m| m.top_modal_layer()));
        }
    }
    frame(&mut app, key(Key::Escape, Modifiers::NONE));
    assert!(!app.settings_open);
    assert_eq!(frame(&mut app, vec![]), Some(before));
    frame(&mut app, vec![egui::Event::Text("back".into())]);
    assert_eq!(app.docs[0].doc.text(), "back");
    frame(&mut app, key(Key::Comma, Modifiers::COMMAND));
    assert!(app.settings_open);
    frame(&mut app, key(Key::Comma, Modifiers::COMMAND));
    assert!(!app.settings_open);
    assert_eq!(frame(&mut app, vec![]), Some(before));
    frame(&mut app, key(Key::N, Modifiers::COMMAND));
    assert_eq!(app.docs.len(), 2);
}

#[test]
fn preview_drag_in_split_takes_focus_before_release() {
    use egui::{Event, OutputCommand, PointerButton};
    for preset in ["Split", "WYSIWYG"] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.apply_preset(preset);
        app.docs.push(OpenDoc::new_untitled("**café**"));
        let frame = |app: &mut LiltMdApp, events| {
            let input = egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 600.),
                )),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                app.handle_shortcuts(&ctx);
                app.show_central(ui);
            });
            output.textures_delta.clear();
            output.platform_output.commands
        };
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        let start = app.docs[0].preview.viewport.unwrap().min + egui::vec2(45., 36.);
        let end = start + egui::vec2(110., 0.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        frame(
            &mut app,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        assert!(!app.can_edit(), "{preset} on press");
        frame(&mut app, vec![Event::PointerMoved(end)]);
        frame(&mut app, vec![button(end, false)]);
        let commands = frame(&mut app, vec![Event::Copy]);
        assert!(
            commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(text) if text == "café")),
            "{preset}: {commands:?}"
        );
        app.set_active_block_heading(Some(1));
        assert_eq!(app.docs[0].doc.text(), "**café**");
    }
}

#[test]
fn preview_enter_does_not_run_visual_slash_command() {
    use egui::Event;
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.apply_preset("WYSIWYG");
    app.new_document();
    let frame = |app: &mut LiltMdApp, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                app.handle_shortcuts(&ctx);
                app.show_central(ui);
            },
        );
        output.textures_delta.clear();
    };
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        modifiers,
        pressed: true,
        repeat: false,
    };
    frame(&mut app, vec![]);
    frame(&mut app, vec![]);
    frame(&mut app, vec![Event::Text("/".into())]);
    assert!(app.docs[0].visual.view.slash.is_some());
    frame(&mut app, vec![key(Key::Num3, Modifiers::ALT)]);
    frame(&mut app, vec![key(Key::Enter, Modifiers::NONE)]);
    assert_eq!(app.docs[0].doc.text(), "/");
}

#[test]
fn preview_shortcut_stops_typing_in_the_other_editor() {
    for preset in ["Split", "WYSIWYG"] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.apply_preset(preset);
        app.new_document();
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    app.handle_shortcuts(&ctx);
                    app.show_central(ui);
                },
            );
            output.textures_delta.clear();
            app.docs[0].doc.text()
        };
        frame(vec![]);
        frame(vec![]);
        assert_eq!(frame(vec![egui::Event::Text("a".into())]), "a", "{preset}");
        frame(vec![egui::Event::Key {
            key: Key::Num3,
            physical_key: None,
            modifiers: Modifiers::ALT,
            pressed: true,
            repeat: false,
        }]);
        assert_eq!(
            frame(vec![
                egui::Event::Text("b".into()),
                egui::Event::Paste("c".into())
            ]),
            "a",
            "{preset}"
        );
    }
}

#[test]
fn preview_shortcut_in_split_routes_focus_and_blocks_formatting() {
    for preset in ["Split", "WYSIWYG"] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.docs.push(OpenDoc::new_untitled("text"));
        app.apply_preset(preset);
        for (key, modifiers) in [
            (Key::Num3, Modifiers::ALT),
            (Key::F11, Modifiers::NONE),
            (Key::Num1, Modifiers::COMMAND),
        ] {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    modifiers,
                    pressed: true,
                    repeat: false,
                }],
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                app.handle_shortcuts(&ctx);
                if app.focus_mode {
                    app.show_focus_mode(ui);
                }
            });
            output.textures_delta.clear();
        }
        assert!(app.docs[0].preview.viewport.is_some(), "{preset}");
        assert_eq!(app.docs[0].doc.text(), "text", "{preset}");
    }
}

#[test]
fn pending_parse_keeps_source_styles_and_wrapping() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.cfg.typography.source_wrap = true;
    let text = format!(
        "Edit\n\n# Heading\n\n{}",
        ("word ".repeat(100) + "\n\n").repeat(810)
    );
    app.docs.push(OpenDoc::new_untitled(&text));
    let draw = |app: &mut LiltMdApp, first_line: &str| {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(520.0);
            app.show_pane(ui, Pane::Source);
        });
        output.textures_delta.clear();
        let source = painted_text(&output)
            .find(|t| t.galley.text().starts_with("Edit"))
            .unwrap();
        let job = &source.galley.job;
        assert_eq!(job.text.lines().next(), Some(first_line));
        let color = |word| {
            let at = job.text.find(word).unwrap();
            job.sections
                .iter()
                .find(|s| (s.byte_range.start.0..s.byte_range.end.0).contains(&at))
                .unwrap()
                .format
                .color
        };
        assert_ne!(color("#"), color("word"));
        assert!(
            source.galley.rows.len() > job.text.lines().count() + 1,
            "long lines must wrap"
        );
        color("#")
    };
    let before = draw(&mut app, "Edit");
    let doc = &mut app.docs[0];
    doc.doc
        .apply(Transaction::replace("type", 4, 4, "é"))
        .unwrap();
    doc.refresh_parse(&app.parse_service);
    assert!(doc.parse_pending);
    assert_eq!(draw(&mut app, "Edité"), before);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.docs[0].parse_pending {
        assert!(std::time::Instant::now() < deadline);
        app.poll_background(&ctx);
        std::thread::yield_now();
    }
    assert_eq!(draw(&mut app, "Edité"), before);
}

#[test]
fn source_select_all_replaces_the_entire_document() {
    for lines in [2, 1300] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.apply_preset("Source");
        app.docs.push(OpenDoc::new_untitled(&"old\n".repeat(lines)));
        app.docs[0].source.focus_requested = true;
        let select_all = egui::Event::Key {
            key: Key::A,
            physical_key: None,
            modifiers: Modifiers::COMMAND,
            pressed: true,
            repeat: false,
        };
        for events in [
            vec![],
            vec![select_all],
            vec![egui::Event::Text("new".into())],
        ] {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                app.handle_shortcuts(&ctx);
                app.show_pane(ui, Pane::Source);
            });
            output.textures_delta.clear();
        }
        assert_eq!(app.docs[0].doc.text(), "new", "{lines} lines");
    }
}

#[test]
fn automation_never_scans_or_prunes_recovery_drafts() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let store = RecoveryStore::new(dir.path().join("recovery"));
    let snap = liltmd_core::files::make_snapshot(
        "untitled-1".into(),
        None,
        "Draft".into(),
        "unsaved".into(),
        None,
        true,
    );
    store.write_snapshot(&snap).unwrap();
    let mut clean = snap.clone();
    clean.key = "clean".into();
    clean.dirty = false;
    store.write_snapshot(&clean).unwrap();

    let mut app = screenshot_app(&ctx, dir.path());
    app.poll_background(&ctx);
    assert!(app.recovery_scan.is_none());
    assert!(app.recovery_prompts.is_empty());
    assert_eq!(store.list_snapshots().len(), 2);
    app.quit_now(&ctx);
    assert!(!dir.path().join("config.json").exists());
}

#[test]
fn startup_recovery_scan_runs_in_background_without_restoring_drafts() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        data_dir: dir.path().to_owned(),
        config_dir: dir.path().to_owned(),
        config_file: dir.path().join("config.json"),
        recovery_dir: dir.path().join("recovery"),
        themes_dir: dir.path().join("themes"),
    };
    let snap = liltmd_core::files::make_snapshot(
        "untitled-1".into(),
        None,
        "Draft".into(),
        "unsaved".into(),
        None,
        true,
    );
    RecoveryStore::new(paths.recovery_dir.clone())
        .write_snapshot(&snap)
        .unwrap();
    let mut app = LiltMdApp::new(
        &eframe::CreationContext::_new_kittest(ctx.clone()),
        paths,
        Config {
            theme: ThemeMode::Light,
            updates: crate::updates::Preferences {
                automatic: false,
                ..Default::default()
            },
            ..Config::default()
        },
        vec![],
        None,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.recovery_prompts.is_empty() && Instant::now() < deadline {
        app.poll_background(&ctx);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(app.recovery_prompts, vec![snap.clone()]);
    assert!(app.docs.is_empty(), "drafts are not restored automatically");
    assert!(!dir.path().join("config.json").exists());
    drop(app);
    assert_eq!(
        RecoveryStore::new(dir.path().join("recovery")).list_snapshots(),
        vec![snap]
    );
}

#[test]
fn screenshots_do_not_persist_session_state() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(OpenDoc::new_untitled("Demo"));
    app.docs[0].last_snapshot_ms = 0;
    app.docs[0].last_snapshot_rev = u64::MAX;
    assert!(app.docs[0].is_dirty());
    app.poll_background(&ctx);
    app.quit_now(&ctx);
    let recovery = app.recovery.clone();
    drop(app); // Drain queued writes before inspecting the session directory.
    assert!(!dir.path().join("config.json").exists());
    assert!(recovery.list_snapshots().is_empty());
}

#[test]
fn source_uses_current_atlas_after_theme_change() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(OpenDoc::new_untitled("Source"));
    for frame in 0..3 {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            if frame == 0 {
                app.cfg.theme = ThemeMode::Dark;
            } else {
                ui.label("Allocate other glyphs first");
            }
            app.refresh_theme(&ctx);
            app.show_pane(ui, Pane::Source);
        });
        output.textures_delta.clear();
        let text = painted_text(&output)
            .find(|t| t.galley.text() == "Source")
            .unwrap();
        let fresh = ctx.fonts_mut(|fonts| fonts.layout_job((*text.galley.job).clone()));
        let glyphs = |galley: &egui::Galley| {
            galley
                .rows
                .iter()
                .flat_map(|row| row.visuals.mesh.vertices.iter().map(|v| v.uv))
                .collect::<Vec<_>>()
        };
        let actual = glyphs(&text.galley);
        assert!(!actual.is_empty());
        assert_eq!(
            actual,
            glyphs(&fresh),
            "stale Source glyphs on frame {frame}"
        );
    }
}
