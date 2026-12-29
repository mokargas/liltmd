#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
// egui 0.38 deprecates a few APIs that are still functional and widely used.
#![allow(deprecated)]
// The design system exposes a complete token/widget surface beyond what each
// screen currently uses.
#![allow(dead_code)]
// UI code favours explicit, readable pipelines over terse rewrites.
#![allow(
    clippy::too_many_arguments,
    clippy::if_same_then_else,
    clippy::type_complexity,
    clippy::field_reassign_with_default
)]

mod app;
mod app_ui;
mod automation;
mod commands;
mod config;
mod doc;
mod fonts;
mod rich;
mod selection;
mod settings_ui;
mod sync;
mod theme;
mod themes;
mod updates;
mod views;
mod widgets;
mod workspace;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

use crate::app::LiltMdApp;
use crate::automation::Automation;
use crate::config::{AppPaths, Config};

fn load_icon() -> Option<Arc<egui::IconData>> {
    let bytes = include_bytes!("../../../assets/icons/liltmd-256.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(Arc::new(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }))
}

/// Split CLI arguments into positional file paths and automation flags.
fn positional_files(args: &[String]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let takes_value = [
        "--screenshot",
        "--theme",
        "--theme-family",
        "--ui-scale",
        "--chrome-density",
        "--preset",
        "--open",
        "--demo",
        "--width",
        "--height",
        "--frames",
        "--bench-out",
        "--type",
        "--keys",
        "--click",
        "--click-frame",
    ];
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if takes_value.contains(&arg) {
            i += 2;
            continue;
        }
        if arg.starts_with("--") {
            i += 1;
            continue;
        }
        files.push(PathBuf::from(arg));
        i += 1;
    }
    files
}

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(
        env_logger::Env::default()
            .default_filter_or("warn,wgpu_hal=error,wgpu_core=error,naga=error"),
    )
    .init();
    let raw_args: Vec<String> = std::env::args().skip(1).collect();

    if raw_args.iter().any(|a| a == "--version" || a == "-V") {
        println!("liltmd {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if raw_args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "LiltMD {}: a native, GPU-accelerated Markdown editor\n\nUSAGE:\n    liltmd [FILE...]\n\nOPTIONS:\n    --screenshot <PATH>   render the UI and save a PNG, then exit\n    --theme <system|light|dark>\n    --theme-family <liltmd|solarized|gruvbox|nord|catppuccin|tokyo-night|github|custom:name>\n    --preset <NAME>       default, source, split, wysiwyg, writing, reading\n    --ui-scale <0.8-1.3>  interface scale (fonts, icons, control heights)\n    --chrome-density <0|1|2>  compact, regular or roomy toolbar padding\n    --demo <NAME>         default, welcome, table, table_edit, math, slash, select, typing, newdoc, mono, search, settings, shortcuts, about, quit, focus, empty, long\n    --type <TEXT>         inject text into the focused editor after startup\n    --bench               run an automated edit/frame benchmark and print JSON\n    --bench-out <PATH>    write the benchmark JSON to a file\n    --version, --help",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }

    let automation = Automation::from_args(&raw_args);
    let startup_files = positional_files(&raw_args);
    let paths = AppPaths::discover();

    // Screenshot and benchmark runs always start from defaults so results are
    // deterministic and never mutate the user's real preferences.
    let config = if automation.is_some() {
        Config::default()
    } else {
        Config::load(&paths)
    };

    let (width, height) = match &automation {
        Some(a) => (a.width, a.height),
        None => (
            config.window.width.max(720.0),
            config.window.height.max(480.0),
        ),
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LiltMD")
        .with_app_id("dev.liltmd.LiltMD")
        .with_inner_size([width, height])
        .with_min_inner_size([680.0, 460.0]);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    if let Some(a) = &automation {
        viewport = viewport.with_inner_size([a.width, a.height]);
    } else if let Some(x) = config.window.x {
        if let Some(y) = config.window.y {
            viewport = viewport.with_position([x, y]);
        }
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: automation.is_none() && config.window.x.is_none(),
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "LiltMD",
        options,
        Box::new(move |cc| {
            let app = LiltMdApp::new(cc, paths, config, startup_files, automation);
            Ok(Box::new(app))
        }),
    )
}
