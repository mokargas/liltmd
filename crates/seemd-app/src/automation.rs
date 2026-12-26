//! Automation hooks used by the screenshot and benchmark command line modes.

use std::path::PathBuf;
use std::time::Instant;

use crate::theme::ThemeMode;

#[derive(Debug, Clone)]
pub struct Automation {
    /// Save a screenshot to this path once the UI has settled, then exit.
    pub screenshot: Option<PathBuf>,
    pub theme: Option<ThemeMode>,
    pub theme_family: Option<String>,
    pub ui_scale: Option<f32>,
    pub chrome_density: Option<u8>,
    pub preset: Option<String>,
    pub open: Option<PathBuf>,
    /// Named UI state to show for the screenshot (e.g. "slash", "table", "settings", "search").
    pub demo: Option<String>,
    pub width: f32,
    pub height: f32,
    /// Exit after the screenshot.
    pub exit_after: bool,
    pub frame: u32,
    pub frames_before_capture: u32,
    pub capture_requested: bool,
    pub capture_done: bool,
    pub started: Instant,
    pub first_frame_ms: Option<f32>,
    pub frame_times_ms: Vec<f32>,
    pub last_frame_at: Option<Instant>,
    /// Benchmark mode: simulate edits and print a JSON report.
    pub bench: bool,
    pub bench_frames: u32,
    pub bench_out: Option<PathBuf>,
    pub bench_edits_done: usize,
    pub bench_parse_ms: Vec<f32>,
    pub bench_edit_latency_ms: Vec<f32>,
    pub bench_report_printed: bool,
    /// Optional scripted input events for smoke tests (e.g. typing text).
    pub type_text: Option<String>,
    pub type_done: bool,
    /// Frame on which `type_text` is injected (advanced past scripted clicks).
    pub type_frame: u32,
    /// Scripted key presses / text events, one per frame after `type_text`.
    /// Tokens: `Enter`, `Escape`, `Tab`, `Backspace`, `Delete`, `ArrowUp`,
    /// `ArrowDown`, `ArrowLeft`, `ArrowRight`, `Space`, `Ctrl+B`, `Ctrl+I`,
    /// `Ctrl+Z`, `Ctrl+Y`, `Ctrl+S`, `Ctrl+A`, or `text:<literal>`.
    pub keys: Vec<String>,
    pub keys_next: usize,
    pub keys_frame: u32,
    /// Scripted pointer clicks `(x, y)` in window coordinates, each one
    /// press + release two frames apart, executed after `--type`/`--keys`
    /// settle (starting at `clicks_frame`).
    pub clicks: Vec<(f32, f32)>,
    pub clicks_next: usize,
    pub clicks_frame: u32,
    pub click_release_pending: Option<(f32, f32)>,
}

impl Default for Automation {
    fn default() -> Self {
        Self {
            screenshot: None,
            theme: None,
            theme_family: None,
            ui_scale: None,
            chrome_density: None,
            preset: None,
            open: None,
            demo: None,
            width: 1360.0,
            height: 860.0,
            exit_after: true,
            frame: 0,
            frames_before_capture: 12,
            capture_requested: false,
            capture_done: false,
            started: Instant::now(),
            first_frame_ms: None,
            frame_times_ms: Vec::new(),
            last_frame_at: None,
            bench: false,
            bench_frames: 240,
            bench_out: None,
            bench_edits_done: 0,
            bench_parse_ms: Vec::new(),
            bench_edit_latency_ms: Vec::new(),
            bench_report_printed: false,
            type_text: None,
            type_done: false,
            type_frame: 8,
            keys: Vec::new(),
            keys_next: 0,
            keys_frame: 12,
            clicks: Vec::new(),
            clicks_next: 0,
            clicks_frame: 30,
            click_release_pending: None,
        }
    }
}

impl Automation {
    pub fn is_active(&self) -> bool {
        self.screenshot.is_some() || self.bench
    }

    pub fn from_args(args: &[String]) -> Option<Self> {
        let mut auto = Automation {
            width: 1360.0,
            height: 860.0,
            frames_before_capture: 12,
            started: Instant::now(),
            ..Default::default()
        };
        let mut any = false;
        // Environment fallbacks avoid shell quoting pitfalls for long scripted
        // input in tests and CI.
        if let Ok(t) = std::env::var("SEEMD_TYPE") {
            auto.type_text = Some(t);
            any = true;
        }
        if let Ok(k) = std::env::var("SEEMD_KEYS") {
            auto.keys = k
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            any = true;
        }
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--screenshot" => {
                    if let Some(p) = args.get(i + 1) {
                        auto.screenshot = Some(PathBuf::from(p));
                        any = true;
                        i += 1;
                    }
                }
                "--theme" => {
                    if let Some(t) = args.get(i + 1) {
                        auto.theme = match t.as_str() {
                            "dark" => Some(ThemeMode::Dark),
                            "light" => Some(ThemeMode::Light),
                            "system" => Some(ThemeMode::System),
                            _ => None,
                        };
                        i += 1;
                    }
                }
                "--theme-family" => {
                    if let Some(p) = args.get(i + 1) {
                        auto.theme_family = Some(p.clone());
                        i += 1;
                    }
                }
                "--ui-scale" => {
                    if let Some(v) = args.get(i + 1).and_then(|s| s.parse::<f32>().ok()) {
                        auto.ui_scale = Some(v);
                        i += 1;
                    }
                }
                "--chrome-density" => {
                    if let Some(v) = args.get(i + 1).and_then(|s| s.parse::<u8>().ok()) {
                        auto.chrome_density = Some(v.min(2));
                        i += 1;
                    }
                }
                "--preset" => {
                    if let Some(p) = args.get(i + 1) {
                        auto.preset = Some(p.clone());
                        i += 1;
                    }
                }
                "--open" => {
                    if let Some(p) = args.get(i + 1) {
                        auto.open = Some(PathBuf::from(p));
                        i += 1;
                    }
                }
                "--demo" => {
                    if let Some(d) = args.get(i + 1) {
                        auto.demo = Some(d.clone());
                        i += 1;
                    }
                }
                "--width" => {
                    if let Some(w) = args.get(i + 1).and_then(|s| s.parse().ok()) {
                        auto.width = w;
                        i += 1;
                    }
                }
                "--height" => {
                    if let Some(h) = args.get(i + 1).and_then(|s| s.parse().ok()) {
                        auto.height = h;
                        i += 1;
                    }
                }
                "--frames" => {
                    if let Some(n) = args.get(i + 1).and_then(|s| s.parse().ok()) {
                        auto.frames_before_capture = n;
                        i += 1;
                    }
                }
                "--keep-open" => {
                    auto.exit_after = false;
                    any = true;
                }
                "--type" => {
                    if let Some(t) = args.get(i + 1) {
                        auto.type_text = Some(t.clone());
                        i += 1;
                    }
                }
                "--keys" => {
                    if let Some(t) = args.get(i + 1) {
                        auto.keys = t
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        any = true;
                        i += 1;
                    }
                }
                "--click" => {
                    if let Some(spec) = args.get(i + 1) {
                        auto.clicks = parse_clicks(spec);
                        if !auto.clicks.is_empty() {
                            any = true;
                        }
                        i += 1;
                    }
                }
                "--click-frame" => {
                    if let Some(n) = args.get(i + 1).and_then(|s| s.parse::<u32>().ok()) {
                        auto.clicks_frame = n;
                        i += 1;
                    }
                }
                "--bench" => {
                    auto.bench = true;
                    any = true;
                    auto.exit_after = true;
                    auto.bench_frames = 240;
                }
                "--bench-out" => {
                    if let Some(p) = args.get(i + 1) {
                        auto.bench_out = Some(PathBuf::from(p));
                        i += 1;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        if any {
            if auto.screenshot.is_some() {
                auto.exit_after = true;
            }
            // When clicks are scripted, keys/typing run after the clicks settle
            // so a scenario can click a block and then type into it.
            if !auto.clicks.is_empty() {
                let after_clicks = auto.clicks_frame + (auto.clicks.len() as u32) * 4 + 4;
                auto.keys_frame = auto.keys_frame.max(after_clicks);
                auto.type_frame = auto.type_frame.max(after_clicks);
            }
            Some(auto)
        } else {
            None
        }
    }
}

/// Parse "x,y;x2,y2" into a list of click coordinates.
fn parse_clicks(spec: &str) -> Vec<(f32, f32)> {
    spec.split(';')
        .filter_map(|pair| {
            let mut it = pair.split(',');
            let x = it.next()?.trim().parse::<f32>().ok()?;
            let y = it.next()?.trim().parse::<f32>().ok()?;
            Some((x, y))
        })
        .collect()
}
