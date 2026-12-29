use super::*;

impl LiltMdApp {
    /// Inject scripted text input at the start of a frame so it is processed
    /// by the focused editor exactly like a user keystroke.
    pub(super) fn inject_automation_input(&mut self, ctx: &egui::Context) {
        let Some(auto) = &mut self.automation else {
            return;
        };
        if let Some(text) = auto.type_text.clone() {
            if !auto.type_done && auto.frame >= auto.type_frame {
                auto.type_done = true;
                ctx.input_mut(|i| {
                    i.events.push(egui::Event::Text(text));
                });
                ctx.request_repaint();
            }
        }
    }

    pub(super) fn setup_automation_state(&mut self, ctx: &egui::Context) {
        let (demo, preset, open) = match &self.automation {
            Some(a) if a.frame == 0 => (a.demo.clone(), a.preset.clone(), a.open.clone()),
            _ => return,
        };
        if let Some(preset) = preset {
            if self.cfg.active_preset != preset {
                self.apply_preset(&preset);
            }
        }
        if let Some(demo) = demo {
            crate::commands::setup_demo(self, &demo, ctx);
        }
        if let Some(path) = open {
            if self.docs.is_empty() {
                let _ = self.open_path(&path, true);
            }
        }
        if self.docs.is_empty() {
            if let Some(a) = &self.automation {
                if a.bench {
                    self.new_document();
                }
            }
        }
    }

    pub(super) fn handle_automation(&mut self, ctx: &egui::Context) {
        let Some(mut auto) = self.automation.take() else {
            return;
        };
        auto.frame += 1;
        // Keep the capture and its exit deadline after the last scripted input.
        if auto.screenshot.is_some()
            && (auto.keys_next < auto.keys.len()
                || auto.clicks_next < auto.clicks.len()
                || auto.click_release_pending.is_some()
                || (auto.type_text.is_some() && !auto.type_done))
        {
            auto.frames_before_capture = auto.frames_before_capture.max(auto.frame + 2);
        }
        if auto.exit_after {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if auto.exit_after
            && auto.screenshot.is_some()
            && auto.frame > auto.frames_before_capture + 60
        {
            std::process::exit(0);
        }
        if auto.bench && auto.frame > 400 {
            std::process::exit(0);
        }

        // Benchmark: simulate typing edits at the end of the document and
        // measure the time until the new revision is parsed.
        if auto.bench {
            if self.bench_edits_done < 40 && auto.frame >= 6 {
                if self.bench_edit_sent_at.is_none()
                    && !self.active_doc().is_some_and(|doc| doc.parse_pending)
                {
                    if let Some(doc) = self.docs.get_mut(self.active) {
                        let at = doc.doc.len_bytes();
                        let tx =
                            liltmd_core::Transaction::insert("Typing", at, "x").merge_key("typing");
                        let started = Instant::now();
                        if doc.doc.apply(tx).is_ok() {
                            doc.refresh_parse(&self.parse_service);
                            self.bench_edit_rev = doc.doc.revision();
                            self.bench_edits_done += 1;
                            if doc.parse_pending {
                                self.bench_edit_sent_at = Some(started);
                            } else {
                                self.bench_latency_samples
                                    .push(started.elapsed().as_secs_f32() * 1000.0);
                            }
                            // Any documents waiting on a background parse get
                            // their result recorded in poll_background.
                        }
                    }
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(4));
                }
            } else if self.bench_edits_done >= 40
                && self.bench_edit_sent_at.is_none()
                && auto.frame >= 6 + 80
                && !self.bench_report_printed
            {
                self.bench_report_printed = true;
                self.print_bench_report(&mut auto);
                if auto.exit_after {
                    self.automation = Some(auto);
                    self.quit_now(ctx);
                    return;
                }
            }
            if !self.bench_report_printed {
                ctx.request_repaint_after(Duration::from_millis(8));
            }
        }

        // Screenshot capture.
        if let Some(path) = auto.screenshot.clone() {
            if !auto.capture_requested && auto.frame >= auto.frames_before_capture {
                auto.capture_requested = true;
                let frames = auto.frame_times_ms.len();
                let avg = if frames > 0 {
                    auto.frame_times_ms.iter().sum::<f32>() / frames as f32
                } else {
                    0.0
                };
                let path_for_cb = path.clone();
                ctx.request_screenshot(move |img| {
                    let (w, h) = (img.size()[0], img.size()[1]);
                    let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                    match std::fs::File::create(&path_for_cb) {
                        Ok(file) => {
                            let enc = image::codecs::png::PngEncoder::new(file);
                            use image::ImageEncoder;
                            let _ = enc.write_image(
                                &raw,
                                w as u32,
                                h as u32,
                                image::ExtendedColorType::Rgba8,
                            );
                            println!(
                                "SCREENSHOT_SAVED {} {}x{} frames={} avg_frame_ms={:.2}",
                                path_for_cb.display(),
                                w,
                                h,
                                frames,
                                avg
                            );
                        }
                        Err(err) => eprintln!("SCREENSHOT_FAILED {}: {err}", path_for_cb.display()),
                    }
                });
                ctx.request_repaint();
            }
            if auto.capture_requested && auto.frame <= auto.frames_before_capture + 8 {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            if auto.capture_requested
                && auto.frame > auto.frames_before_capture + 8
                && auto.exit_after
            {
                auto.capture_done = true;
                self.automation = Some(auto);
                self.quit_now(ctx);
                return;
            }
            if auto.capture_requested
                && auto.exit_after
                && auto.frame > auto.frames_before_capture + 24
            {
                // Hard exit fallback for headless automation runs.
                std::process::exit(0);
            }
        }
        self.automation = Some(auto);
    }

    fn print_bench_report(&mut self, auto: &mut crate::automation::Automation) {
        let startup = auto.first_frame_ms.unwrap_or(0.0);
        let mut times: Vec<f32> = auto.frame_times_ms.clone();
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let pct = |p: f32| -> f32 {
            if times.is_empty() {
                0.0
            } else {
                times[((times.len() - 1) as f32 * p) as usize]
            }
        };
        let mut lat = self.bench_latency_samples.clone();
        lat.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let lat_pct = |p: f32| -> f32 {
            if lat.is_empty() {
                0.0
            } else {
                lat[((lat.len() - 1) as f32 * p) as usize]
            }
        };
        let doc = self.active_doc();
        let (bytes, lines, blocks) = doc
            .map(|d| (d.doc.len_bytes(), d.doc.line_count(), d.parsed.blocks.len()))
            .unwrap_or((0, 0, 0));
        let mem = process_memory_mb();
        let (max_idx, max_val) = auto
            .frame_times_ms
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, v)| (i, *v))
            .unwrap_or((0, 0.0));
        let report = format!(
            "{{\n  \"startup_ms\": {:.2},\n  \"document_bytes\": {},\n  \"document_lines\": {},\n  \"document_blocks\": {},\n  \"frames\": {},\n  \"frame_ms_p50\": {:.2},\n  \"frame_ms_p90\": {:.2},\n  \"frame_ms_p99\": {:.2},\n  \"frame_ms_max\": {:.2},\n  \"frame_max_index\": {},\n  \"edit_to_parse_ms_p50\": {:.2},\n  \"edit_to_parse_ms_p95\": {:.2},\n  \"edit_samples\": {},\n  \"memory_mb\": {:.1}\n}}\n",
            startup, bytes, lines, blocks, times.len(), pct(0.5), pct(0.9), pct(0.99), max_val, max_idx, lat_pct(0.5), lat_pct(0.95), lat.len(), mem
        );
        print!("BENCH_REPORT {report}");
        if let Some(out) = &auto.bench_out {
            let _ = std::fs::write(out, &report);
        }
    }
}

/// Current process resident memory in MiB (best effort, no extra crates).
pub fn process_memory_mb() -> f32 {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
        }
        #[link(name = "psapi")]
        extern "system" {
            fn GetProcessMemoryInfo(
                process: *mut core::ffi::c_void,
                counters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }
        unsafe {
            let mut counters: ProcessMemoryCounters = std::mem::zeroed();
            counters.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
            if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
                return counters.working_set_size as f32 / (1024.0 * 1024.0);
            }
        }
        0.0
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    if let Some(kb) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<f32>().ok())
                    {
                        return kb / 1024.0;
                    }
                }
            }
        }
        0.0
    }
    #[cfg(target_os = "macos")]
    {
        // Best effort: use `ps` would spawn a process; report 0 when unknown.
        0.0
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        0.0
    }
}

/// Translate a `--keys` token into an egui input event like a real key press.
pub(super) fn inject_key_token(input: &mut egui::RawInput, token: &str) {
    if let Some(text) = token.strip_prefix("text:") {
        input.events.push(egui::Event::Text(text.to_string()));
        return;
    }
    let (modifiers, name) = if let Some(rest) = token.strip_prefix("Ctrl+") {
        (egui::Modifiers::COMMAND, rest)
    } else if let Some(rest) = token.strip_prefix("Shift+") {
        (egui::Modifiers::SHIFT, rest)
    } else {
        (egui::Modifiers::NONE, token)
    };
    let key = match name {
        "Esc" => egui::Key::Escape,
        "Up" => egui::Key::ArrowUp,
        "Down" => egui::Key::ArrowDown,
        "Left" => egui::Key::ArrowLeft,
        "Right" => egui::Key::ArrowRight,
        _ => match egui::Key::from_name(name)
            .or_else(|| egui::Key::from_name(&name.to_ascii_uppercase()))
        {
            Some(key) => key,
            None => return,
        },
    };
    for pressed in [true, false] {
        input.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        });
        if pressed && modifiers == egui::Modifiers::NONE {
            match key {
                egui::Key::Enter => input.events.push(egui::Event::Text("\n".into())),
                egui::Key::Space => input.events.push(egui::Event::Text(" ".into())),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    #[test]
    fn scripted_tabs_move_focus_between_search_chips() {
        use eframe::App;
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.automation = crate::automation::Automation::from_args(&[
            "--screenshot".into(),
            dir.path().join("tabs.png").to_string_lossy().into_owned(),
            "--keys".into(),
            "Tab,Tab".into(),
        ]);
        let mut saw_first = false;
        for _ in 0..40 {
            let mut focused = None;
            let mut input = egui::RawInput::default();
            app.raw_input_hook(&ctx, &mut input);
            let mut output = ctx.run_ui(input, |ui| {
                app.inject_automation_input(&ctx);
                focused = None;
                for label in ["Aa", "Word"] {
                    if crate::widgets::chip(ui, &app.theme, label, false, None).has_focus() {
                        focused = Some(label);
                    }
                }
                app.handle_automation(&ctx);
            });
            output.textures_delta.clear();
            saw_first |= focused == Some("Aa");
            if app.automation.as_ref().unwrap().capture_requested {
                assert_eq!(focused, Some("Word"));
                assert!(saw_first);
                return;
            }
        }
        panic!("screenshot was never requested");
    }

    #[test]
    fn benchmark_waits_for_initial_parse_before_editing() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.new_document();
        app.automation = Some(crate::automation::Automation {
            bench: true,
            frame: 3,
            ..Default::default()
        });
        app.docs[app.active].parse_pending = true;
        for _ in 0..5 {
            app.handle_automation(&ctx);
        }
        assert_eq!(app.active_doc().unwrap().doc.len_bytes(), 0);
        app.docs[app.active].parse_pending = false;
        app.handle_automation(&ctx);
        assert_eq!(app.active_doc().unwrap().doc.len_bytes(), 1);
    }

    #[test]
    fn benchmark_waits_for_the_last_parse() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        let report = dir.path().join("bench.json");
        app.automation = Some(crate::automation::Automation {
            bench: true,
            bench_out: Some(report.clone()),
            frame: 100,
            exit_after: false,
            frame_times_ms: vec![1.0],
            ..Default::default()
        });
        app.bench_edits_done = 40;
        app.bench_latency_samples = vec![1.0; 39];
        app.bench_edit_sent_at = Some(std::time::Instant::now());
        app.handle_automation(&ctx);
        assert!(!report.exists());
        app.bench_edit_sent_at = None;
        app.bench_latency_samples.push(2.0);
        app.handle_automation(&ctx);
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
        assert_eq!(json["edit_samples"], 40);
    }
}
