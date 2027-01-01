use super::*;
use std::path::PathBuf;
mod accessibility;
mod browser_integration;
mod torrent_downloads;
mod row_interactions;

#[test]
fn language_changes_live_and_survives_restart() {
    let dir = std::env::temp_dir().join(format!("rdm-language-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Harness::new();
    h.app.config_dir_str = dir.display().to_string();
    h.app.open_settings();
    h.settle();
    h.click(("language", true));
    assert!(painted_text(&h.frame(vec![])).contains("RDM settings"));
    h.key(egui::Key::Escape);
    h.settle();
    assert!(painted_text(&h.frame(vec![])).contains("Add download"));
    crate::language::load(&dir.join("missing"));
    assert!(!crate::language::english());
    crate::language::load(&dir);
    assert!(crate::language::english());
    h.click("browser");
    assert!(painted_text(&h.frame(vec![])).contains("Browser integration"));
    h.app.open_settings();
    h.settle();
    h.click(("language", false));
    assert!(painted_text(&h.frame(vec![])).contains("Pengaturan RDM"));
    assert_eq!(std::fs::read_to_string(dir.join("ui-language.txt")).unwrap(), "id");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn video_probe_discards_stale_results_and_can_retry() {
    let mut state = VideoProbeState::default();
    let first = state.begin();
    state.invalidate();
    let second = state.begin();
    state.finish(first, Err("stale".into()));
    assert_eq!(state.pending, Some(second));
    assert!(state.result.is_none());
    state.finish(second, Err("failed".into()));
    assert_eq!(state.result.as_ref().unwrap().as_ref().unwrap_err(), "failed");
    let third = state.begin();
    assert_ne!(third, second);
    assert!(state.result.is_none());
}

#[test]
fn video_dialog_checks_url_and_discards_results_after_edit_and_close() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.app.open_add();
        h.settle();
        h.click("add-tab-video");
        h.settle();
        h.click("video-probe");
        h.settle();
        assert!(h.app.video.result.as_ref().unwrap().is_err());
        assert!(h.commands.try_recv().is_err());
        h.click("video-url-input");
        h.frame(vec![egui::Event::Text("https://example.test/watch".into())]);
        h.settle();
        h.click("video-probe");
        let request = match h.commands.try_recv().unwrap() {
            Command::VideoProbe { request, url } => {
                assert_eq!(url, "https://example.test/watch");
                request
            }
            _ => panic!("expected video probe"),
        };
        h.settle();
        assert!(!h.control("video-probe").enabled);
        assert!(painted_text(&h.frame(Vec::new())).contains("Memeriksa video"));
        h.click("video-url-input");
        h.key(egui::Key::End);
        h.frame(vec![egui::Event::Text("x".into())]);
        h.updates.send(Update::VideoProbe { request, result: Err("stale".into()) }).unwrap();
        h.settle();
        assert!(h.app.video.result.is_none());
        h.click("video-probe");
        let request = match h.commands.try_recv().unwrap() {
            Command::VideoProbe { request, .. } => request,
            _ => panic!("expected video probe"),
        };
        let metadata = rdm_core::video_metadata::parse_metadata(br#"{"title":"Fixture","formats":[{"format_id":"v1","ext":"mp4","height":720,"vcodec":"avc","acodec":"aac"}]}"#).unwrap();
        h.updates.send(Update::VideoProbe { request, result: Ok(metadata) }).unwrap();
        h.settle();
        let text = painted_text(&h.frame(Vec::new()));
        assert!(text.contains("Fixture"));
        assert!(text.contains("720p"));
        assert!(text.contains("pilih kualitas"));
        h.key(egui::Key::Escape);
        assert!(!h.app.add_open);
        assert!(h.app.video.result.is_none());
    }
}

#[test]
fn video_review_requires_explicit_quality_and_submit() {
    let mut h = Harness::new();
    h.size = egui::vec2(1100.0, 900.0);
    h.updates.send(Update::VideoReview("https://example.test/watch".into())).unwrap();
    h.settle();
    assert!(h.app.add_video_tab && h.commands.try_recv().is_err());
    h.click("video-probe");
    let Command::VideoProbe { request, .. } = h.commands.try_recv().unwrap() else { panic!() };
    let metadata = rdm_core::video_metadata::parse_metadata(br#"{"title":"Fixture","formats":[{"format_id":"v1","ext":"mp4","height":720,"vcodec":"avc","acodec":"aac"}]}"#).unwrap();
    h.updates.send(Update::VideoProbe { request, result: Ok(metadata) }).unwrap();
    h.settle();
    let choice = h.control(("video-quality", "v1")).id;
    h.ctx.memory_mut(|m| m.request_focus(choice));
    h.key(egui::Key::Enter);
    h.settle();
    assert!(h.commands.try_recv().is_err());
    h.click("video-submit");
    let Command::AddVideo(req, id) = h.commands.try_recv().unwrap() else { panic!() };
    assert_eq!(id, "v1");
    assert_eq!(req.name.as_deref(), Some("Fixture.mp4"));
    assert!(req.headers.is_empty());
}

#[test]
fn video_audio_choice_uses_title_and_keeps_manual_edits() {
    let mut h = Harness::new();
    h.size = egui::vec2(1100.0, 900.0);
    h.updates.send(Update::VideoReview("https://example.test/watch".into())).unwrap();
    h.settle();
    h.click("video-probe");
    let Command::VideoProbe { request, .. } = h.commands.try_recv().unwrap() else { panic!() };
    let metadata = rdm_core::video_metadata::parse_metadata(br#"{"title":"LANY | Stuck","formats":[
        {"format_id":"140","ext":"m4a","vcodec":"none","acodec":"aac","abr":128},
        {"format_id":"18","ext":"mp4","vcodec":"avc","acodec":"aac"}]}"#).unwrap();
    h.updates.send(Update::VideoProbe { request, result: Ok(metadata) }).unwrap();
    h.settle();
    assert!(painted_text(&h.frame(vec![])).contains("Audio saja"));
    assert!(painted_text(&h.frame(vec![])).contains("MP3"));
    h.click(("video-quality", rdm_core::video_metadata::MP3));
    h.settle();
    assert_eq!(h.app.video.filename, "LANY - Stuck");
    h.app.video.filename = "Lagu saya".into();
    h.click(("video-quality", "140"));
    h.settle();
    h.click("video-submit");
    let Command::AddVideo(req, id) = h.commands.try_recv().unwrap() else { panic!() };
    assert_eq!(id, "140");
    assert_eq!(req.name.as_deref(), Some("Lagu saya.m4a"));
}

#[test]
fn video_dialog_reports_closed_bridge_without_remaining_busy() {
    let mut h = Harness::new();
    h.commands.close();
    h.app.video_url = "https://example.test/watch".into();
    h.app.open_add();
    h.settle();
    h.click("add-tab-video");
    h.settle();
    h.click("video-probe");
    h.settle();
    assert!(h.app.video.pending.is_none());
    assert!(h.app.video.result.as_ref().unwrap().as_ref().unwrap_err().contains("sudah berhenti"));
    assert!(h.control("video-probe").enabled);
}

#[test]
fn video_tab_switch_and_reopen_discard_late_probe_without_losing_http_draft() {
    let mut h = Harness::new();
    h.app.add_url = "https://example.test/file".into();
    h.app.video_url = "https://example.test/watch".into();
    h.app.open_add();
    h.settle();
    h.click("add-tab-video");
    h.settle();
    h.click("video-probe");
    let first = match h.commands.try_recv().unwrap() {
        Command::VideoProbe { request, .. } => request,
        _ => panic!("expected video probe"),
    };
    h.click("add-tab-http");
    h.settle();
    assert_eq!(h.app.add_url, "https://example.test/file");
    h.updates.send(Update::VideoProbe { request: first, result: Err("stale".into()) }).unwrap();
    h.settle();
    assert!(h.app.video.result.is_none());
    h.click("add-tab-video");
    h.settle();
    h.click("video-probe");
    let second = match h.commands.try_recv().unwrap() {
        Command::VideoProbe { request, .. } => request,
        _ => panic!("expected video probe"),
    };
    h.key(egui::Key::Escape);
    h.app.open_add();
    h.settle();
    h.click("add-tab-video");
    h.updates.send(Update::VideoProbe { request: second, result: Err("stale".into()) }).unwrap();
    h.settle();
    assert!(h.app.video.result.is_none());
    assert_eq!(h.app.video_url, "https://example.test/watch");
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn settings_opens_torrent_without_shrinking_main_workspace() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.settle();
        let before = h.control("add").rect;
        h.click("settings");
        h.settle();
        assert!(painted_text(&h.frame(Vec::new())).lines().any(|line| line == "Buka torrent"));
        h.click("settings-torrent");
        h.settle();
        assert!(!h.app.settings_open);
        assert!(h.app.torrent.is_open());
        h.key(egui::Key::Escape);
        h.settle();
        assert!(!h.app.torrent.is_open());
        assert_eq!(h.control("add").rect, before);
    }
}

#[test]
fn clay_filename_keeps_unicode_and_extension_when_shortened() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let name = "laporan-édisi-panjang-untuk-pengujian-berkas.rar";
            let short = theme::fit_filename(ui, name, 150.0, 17.0);
            assert!(short.contains('…'));
            assert!(short.ends_with(".rar"));
            assert_eq!(
                theme::fit_filename(ui, "arsip.zip", 300.0, 17.0),
                "arsip.zip"
            );
        });
    });
}

#[test]
fn system_theme_tracks_native_input_but_manual_choice_overrides_it() {
    let mut h = Harness::new();
    h.app.system_theme = true;
    for system in [egui::Theme::Dark, egui::Theme::Light] {
        let input = egui::RawInput {
            system_theme: Some(system),
            ..Default::default()
        };
        let _ = h.ctx.run(input, |ctx| h.app.frame(ctx));
        assert_eq!(h.app.dark, system == egui::Theme::Dark);
    }
    h.app.system_theme = false;
    h.app.dark = true;
    let input = egui::RawInput {
        system_theme: Some(egui::Theme::Light),
        ..Default::default()
    };
    let _ = h.ctx.run(input, |ctx| h.app.frame(ctx));
    assert!(h.app.dark);
}

#[test]
fn table_b_columns_keep_header_alignment_across_name_lengths() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.size = egui::vec2(1100.0, 780.0);
        h.app.system_theme = false;
        h.app.dark = dark;
        h.app.rows_loaded = true;
        h.app.rows = vec![
            row(1, DownloadStatus::Paused),
            row(2, DownloadStatus::Error),
        ];
        h.app.rows[0].name = "a.zip".into();
        h.app.rows[1].name = "laporan-édisi-panjang-untuk-pengujian-kolom.rar".into();
        h.settle();
        let name_x = h.control(("table-heading", "Nama file")).rect.left();
        let status_x = h.control(("table-heading", "Status")).rect.left();
        for id in [1_u64, 2] {
            // The type tile and the status glyph sit in front of their text.
            assert!((h.control(("table-name", id)).rect.left() - name_x - 46.0).abs() < 1.0);
            assert!((h.control(("table-status", id)).rect.left() - status_x - 20.0).abs() < 1.0);
        }
    }
}

#[test]
fn compact_workspace_wheel_reaches_rows_without_horizontal_drift() {
    let mut h = Harness::new();
    h.size = egui::vec2(380.0, 480.0);
    h.app.rows_loaded = true;
    h.app.rows = (1..=8).map(|id| row(id, DownloadStatus::Paused)).collect();
    h.settle();
    let before = h.control(("row-select", 8_u64)).rect;
    for _ in 0..20 {
        h.frame(vec![
            egui::Event::PointerMoved(egui::pos2(160.0, 290.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -60.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
    }
    h.settle();
    let after = h.control(("row-select", 8_u64)).rect;
    assert!(
        (after.left() - before.left()).abs() < 1.0,
        "horizontal drift: {before:?} {after:?}"
    );
    assert!(
        after.top() < before.top(),
        "scroll did not advance: {before:?} {after:?}"
    );
    h.key(egui::Key::End);
    h.settle();
    let end = h.control(("row-body", 1_u64));
    assert!(
        end.rect.left() >= 0.0 && end.rect.right() <= 380.0,
        "row out of width: {:?}",
        end.rect
    );
    let name = h.control(("row-select", 1_u64)).rect;
    assert!(name.left() >= 0.0 && name.right() <= 380.0);
}

#[test]
fn notices_expire_after_five_seconds_and_new_text_restarts_timer() {
    let mut h = Harness::new();
    for (time, text, visible) in [
        (1.0, "Pertama", true),
        (5.9, "Pertama", true),
        (6.0, "Pertama", false),
        (7.0, "Kedua", true),
        (9.0, "Ketiga", true),
        (13.9, "Ketiga", true),
        (14.0, "Ketiga", false),
    ] {
        if h.app.notice.as_deref() != Some(text) {
            h.app.notice = Some(text.into());
        }
        let input = egui::RawInput {
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, h.size)),
            ..Default::default()
        };
        let _ = h.ctx.run(input, |ctx| h.app.frame(ctx));
        assert_eq!(h.app.notice.is_some(), visible, "time={time}");
    }
}

#[test]
fn queue_limits_window_fits_screen_and_escape_closes_it() {
    for size in [egui::vec2(1100.0, 780.0), egui::vec2(380.0, 480.0)] {
        let mut h = Harness::new();
        h.size = size;
        h.updates.send(Update::Queue(queue())).unwrap();
        h.settle();
        h.app.open_settings();
        h.settle();
        h.click("queue-limits");
        h.settle();
        for key in [
            "queue-active-input",
            "queue-threads-input",
            "queue-apply",
            "queue-limits-close",
        ] {
            let rect = h.control(key).rect;
            assert!(
                rect.left() >= 0.0
                    && rect.right() <= size.x
                    && rect.top() >= 0.0
                    && rect.bottom() <= size.y,
                "{key}: {rect:?} screen={size:?}"
            );
        }
        h.key(egui::Key::Escape);
        assert!(!h.app.queue_limits_open);
    }
}

struct Harness {
    app: App,
    ctx: egui::Context,
    commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
    updates: std::sync::mpsc::Sender<Update>,
    torrent_commands: tokio::sync::mpsc::UnboundedReceiver<crate::torrent::Command>,
    torrent_updates: std::sync::mpsc::Sender<crate::torrent::Update>,
    size: egui::Vec2,
}

#[test]
fn progress_only_opens_for_new_engine_events_not_restored_rows() {
    let mut h = Harness::new();
    h.updates.send(Update::Rows(vec![row(11, DownloadStatus::Paused)])).unwrap();
    h.settle();
    assert!(h.app.progress.is_empty());
    h.updates.send(Update::Added(12)).unwrap();
    h.updates.send(Update::Rows(vec![row(11, DownloadStatus::Paused), row(12, DownloadStatus::Downloading)])).unwrap();
    h.settle();
    assert_eq!(h.app.progress.keys().copied().collect::<Vec<_>>(), [12]);
    h.app.progress.remove(&12);
    h.updates.send(Update::Rows(vec![row(12, DownloadStatus::Completed)])).unwrap();
    h.settle();
    assert!(h.app.progress.is_empty());
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn progress_content_shows_real_states_and_redacts_error_urls() {
    for dark in [false, true] {
        for width in [320.0, 560.0] {
            for status in [DownloadStatus::Queued, DownloadStatus::Downloading, DownloadStatus::Paused, DownloadStatus::Completed, DownloadStatus::Error] {
                let h = Harness::new();
                let mut window = progress::ProgressWindow::default();
                let mut item = row(12, status);
                item.last_error = Some("HTTP failed https://example.test/private?token=secret".into());
                theme::apply(&h.ctx, dark);
                let output = h.ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 500.0))),
                    ..Default::default()
                }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| window.ui(&h.app.bridge, ui, 12, Some(&item))); });
                let text = painted_text(&output);
                assert!(text.contains("Lokasi file"));
                assert!(text.contains("Menutup jendela tidak menghentikan unduhan."));
                assert_eq!(text.contains("Buka file"), status == DownloadStatus::Completed);
                assert!(!text.contains("token=secret"));
                assert!(h.commands.is_empty());
            }
        }
    }
}

#[test]
fn completed_progress_opens_file_only_on_explicit_activation() {
    let mut h = Harness::new();
    let mut window = progress::ProgressWindow::default();
    let mut item = row(12, DownloadStatus::Downloading);
    let mut frame = |item: &Row, events| {
        let _ = h.ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 500.0))),
            events,
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| window.ui(&h.app.bridge, ui, item.id, Some(item)));
        });
    };
    frame(&item, vec![]);
    frame(&item, vec![]);
    assert!(h.commands.is_empty());
    let mut tap = |item: &Row, key| {
        for pressed in [true, false] {
            frame(item, vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
    };
    tap(&item, egui::Key::Tab);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control(("progress-folder", 12_u64)).id));
    item.status = DownloadStatus::Completed;
    tap(&item, egui::Key::Enter);
    assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFolder(path)) if path == PathBuf::from(&item.folder)));
    assert!(h.commands.is_empty());
    tap(&item, egui::Key::Tab);
    tap(&item, egui::Key::Enter);
    assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(12))));
    assert!(h.commands.is_empty());
    assert!(h.control(("progress-folder", 12_u64)).rect.right()
        <= h.control(("progress-file", 12_u64)).rect.left());
}

impl Harness {
    fn new() -> Self {
        let folder = PathBuf::from(r"C:\rdm-test\Downloads");
        let (bridge, commands, updates) = Bridge::test_channel(folder);
        let (worker, torrent_commands, torrent_updates) = crate::torrent::Worker::test_channel();
        torrent_updates.send(crate::torrent::Update::Rows(Vec::new())).unwrap();
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        Self {
            app: App::with_torrent(
                bridge,
                IntegrationSettings::default(),
                r"C:\rdm-test".into(),
                torrent_view::TorrentView::with_worker(worker),
            ),
            ctx,
            commands,
            updates,
            torrent_commands,
            torrent_updates,
            size: egui::vec2(1100.0, 1600.0),
        }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.frame_with_modifiers(events, egui::Modifiers::NONE)
    }

    fn frame_with_modifiers(&mut self, events: Vec<egui::Event>, modifiers: egui::Modifiers) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            events,
            modifiers,
            focused: true,
            ..Default::default()
        };
        eframe::App::raw_input_hook(&mut self.app, &self.ctx, &mut input);
        self.ctx.run(input, |ctx| self.app.frame(ctx))
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }

    #[track_caller]
    fn control(&self, key: impl std::hash::Hash + std::fmt::Debug) -> theme::Control {
        let id = egui::Id::new(&key);
        self.ctx
            .data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdm-controls")))
            .and_then(|controls| controls.get(&id).copied())
            .unwrap_or_else(|| panic!("Missing control {key:?}: dark={}, viewport={:?}, zoom={}",
                self.app.dark, self.size, self.ctx.zoom_factor()))
    }

    fn click(&mut self, key: impl std::hash::Hash + std::fmt::Debug) {
        let control = self.control(key);
        let pos = control
            .interact_rect
            .intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size))
            .center();
        assert!(
            control.interact_rect.contains(pos),
            "control outside viewport: rect={:?}, interact={:?}, screen={:?}",
            control.rect,
            control.interact_rect,
            self.size
        );
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        self.frame(vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.frame(vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.settle();
    }

    fn key(&mut self, key: egui::Key) {
        self.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        self.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
    }
}

/// The single queue button changes its key with the queue state.
fn queue_button(h: &Harness) -> &'static str {
    let controls = h.ctx.data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdm-controls"))).unwrap();
    let shown: Vec<_> = ["queue-start", "queue-pause"].into_iter()
        .filter(|key| controls.contains_key(&egui::Id::new(key))).collect();
    assert_eq!(shown.len(), 1, "exactly one queue button: {shown:?}");
    shown[0]
}

fn row(id: u64, status: DownloadStatus) -> Row {
    Row {
        id,
        name: format!("file-{id}.bin"),
        folder: r"C:\rdm-test\Downloads".into(),
        url: format!("https://example.test/{id}?token=secret"),
        status,
        last_error: None,
        threads: None,
        downloaded: 10,
        total: Some(100),
        speed_bps: 0.0,
        eta: None,
        completed_at_ms: None,
    }
}

fn queue() -> QueueSnapshot {
    QueueSnapshot {
        settings: rdm_core::QueueSettings {
            order: vec![1, 2, 3],
            max_active: 2,
            default_threads: 8,
        },
        active: vec![1],
        running: false,
        last_error: None,
        shutting_down: false,
    }
}

fn request() -> rdm_core::NewDownload {
    rdm_core::NewDownload {
        url: "https://example.test/file".into(),
        folder: PathBuf::from(r"C:\rdm-test"),
        name: None,
        headers: Default::default(),
        kind: rdm_core::DownloadKind::Http,
        start: false,
    }
}

#[test]
fn validates_all_urls_before_batch_submission() {
    assert!(download_urls("").is_err());
    for invalid in [
        "file:///x",
        "https://",
        "http://host:99999/x",
        "https://user:password@host/file",
        "https://host/a b",
    ] {
        assert!(download_urls(invalid).is_err(), "{invalid}");
    }
    assert_eq!(
        download_urls(" https://example.test/a%20b\r\n\nHTTP://localhost/file ")
            .unwrap()
            .len(),
        2
    );
    assert!(download_urls(&"https://example.test/file\n".repeat(101)).is_err());
    let mut h = Harness::new();
    h.app.add_url = "https://example.test/a\ninvalid".into();
    h.app.open_add();
    h.settle();
    h.click("add-submit");
    assert!(h.app.add_open);
    assert!(h.app.add_error.is_some());
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn real_text_input_submits_add_and_escape_restores_focus() {
    let mut h = Harness::new();
    h.settle();
    let origin = h.control("add").id;
    h.ctx.memory_mut(|m| m.request_focus(origin));
    h.key(egui::Key::Enter);
    h.settle();
    assert!(h.app.add_open);
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(h.control("add-url-input").id)
    );
    h.frame(vec![egui::Event::Text("https://example.test/file".into())]);
    h.settle();
    assert_eq!(h.app.add_url, "https://example.test/file");
    assert!(!h.control("add").enabled);
    h.click("add-submit");
    assert!(
        matches!(h.commands.try_recv(), Ok(Command::Add(new)) if new.url == "https://example.test/file" && new.start)
    );
    assert!(!h.app.add_open);
    h.app.open_add();
    h.settle();
    h.key(egui::Key::Escape);
    assert!(!h.app.add_open);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(origin));
}

#[test]
fn conflict_consent_resets_and_exact_engine_path_survives() {
    let mut h = Harness::new();
    for name in ["actual-sanitized.bin", "second.bin"] {
        h.updates
            .send(Update::Conflict {
                request: request(),
                path: format!(r"C:\rdm-test\{name}"),
            })
            .unwrap();
    }
    h.settle();
    assert_eq!(
        h.app.conflicts.front().unwrap().path,
        r"C:\rdm-test\actual-sanitized.bin"
    );
    assert!(!h.control("conflict-replace").enabled);
    h.click("conflict-consent");
    assert!(h.control("conflict-replace").enabled);
    h.click("conflict-replace");
    assert!(matches!(
        h.commands.try_recv(),
        Ok(Command::AddResolved(_, rdm_core::ConflictPolicy::Replace))
    ));
    assert_eq!(h.app.conflicts.len(), 1);
    assert!(!h.app.replace_confirmed);
    assert!(!h.control("conflict-replace").enabled);
    h.key(egui::Key::Escape);
    assert!(h.app.conflicts.is_empty());
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn selection_survives_filters_and_remove_uses_fixed_snapshot_without_files() {
    let mut h = Harness::new();
    h.updates
        .send(Update::Rows(vec![
            row(1, DownloadStatus::Paused),
            row(2, DownloadStatus::Error),
        ]))
        .unwrap();
    h.settle();
    h.click("select-visible");
    h.click(("filter", 4_usize));
    assert_eq!(h.app.selected.len(), 2);
    h.click("selected-remove");
    h.updates
        .send(Update::Rows(vec![
            row(2, DownloadStatus::Error),
            row(3, DownloadStatus::Paused),
        ]))
        .unwrap();
    h.settle();
    h.click("remove-confirm");
    assert!(matches!(
        h.commands.try_recv(),
        Ok(Command::Remove(1, false))
    ));
    assert!(matches!(
        h.commands.try_recv(),
        Ok(Command::Remove(2, false))
    ));
    assert!(h.commands.try_recv().is_err());
    assert_eq!(h.app.rows.len(), 2);
}

#[test]
fn connection_edit_blocks_admitted_worker_and_reorder_keeps_active_positions() {
    let mut h = Harness::new();
    h.updates
        .send(Update::Rows(vec![
            row(1, DownloadStatus::Paused),
            row(2, DownloadStatus::Queued),
            row(3, DownloadStatus::Queued),
        ]))
        .unwrap();
    h.updates.send(Update::Queue(queue())).unwrap();
    h.app.details_id = Some(1);
    h.settle();
    assert!(!h.control("connections-default").enabled);
    h.app.details_id = Some(3);
    h.settle();
    h.click("connections-default");
    h.click("connections-save");
    assert!(matches!(
        h.commands.try_recv(),
        Ok(Command::SetConnections(3, Some(8)))
    ));
    h.click("order-up");
    assert!(
        matches!(h.commands.try_recv(), Ok(Command::ReorderQueue(order)) if order == vec![1, 3, 2])
    );
}

#[test]
fn queue_settings_sync_clean_values_but_keep_unsaved_draft() {
    let mut h = Harness::new();
    h.updates.send(Update::Queue(queue())).unwrap();
    h.settle();
    h.app.queue_threads_edit = 5;
    let mut next = queue();
    next.settings.max_active = 4;
    next.settings.default_threads = 12;
    h.updates.send(Update::Queue(next)).unwrap();
    h.settle();
    assert_eq!(h.app.queue_active_edit, 4);
    assert_eq!(h.app.queue_threads_edit, 5);
    h.click("queue-start");
    assert!(matches!(h.commands.try_recv(), Ok(Command::StartQueue)));
}

#[test]
fn url_redaction_and_filters_cover_secret_and_status_cases() {
    assert_eq!(
        redact_urls("Gagal (HTTPS://host/x?secret=a), http://other/y"),
        "Gagal ([URL disembunyikan]), [URL disembunyikan]"
    );
    for (filter, status) in [
        (1, DownloadStatus::Downloading),
        (2, DownloadStatus::Paused),
        (3, DownloadStatus::Completed),
        (4, DownloadStatus::Error),
        (1, DownloadStatus::Queued),
    ] {
        let r = row(9, status);
        assert!(matches_filter(&r, filter, "FILE-9"));
        assert!(matches_filter(&r, filter, "EXAMPLE.TEST"));
        assert!(!matches_filter(&r, filter, "missing"));
    }
}

fn painted_text(output: &egui::FullOutput) -> String {
    fn collect(shape: &egui::epaint::Shape, out: &mut String) {
        match shape {
            egui::epaint::Shape::Text(text) => {
                out.push_str(text.galley.text());
                out.push('\n');
            }
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect(shape, out);
                }
            }
            _ => {}
        }
    }
    let mut text = String::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut text);
    }
    text
}

#[test]
fn rendered_summary_excludes_active_and_unopened_errors_hide_urls() {
    let mut h = Harness::new();
    let mut failed = row(2, DownloadStatus::Error);
    failed.last_error = Some("request https://example.test/file?token=ROW_SECRET failed".into());
    h.updates.send(Update::Rows(vec![failed])).unwrap();
    h.updates.send(Update::Queue(queue())).unwrap();
    h.updates
        .send(Update::Notice(
            "Gagal HTTPS://host/file?token=NOTICE_SECRET".into(),
        ))
        .unwrap();
    h.settle();
    let output = h.frame(vec![]);
    let text = painted_text(&output);
    assert!(text.contains("1 aktif, 2 menunggu"), "{text}");
    assert!(!text.contains("ROW_SECRET"));
    assert!(!text.contains("NOTICE_SECRET"));
    assert!(text.contains("[URL disembunyikan]"));
    h.app.details_id = Some(2);
    h.settle();
    assert!(painted_text(&h.frame(vec![])).contains("ROW_SECRET"));
}

#[test]
fn settings_validation_rejects_reserved_port_and_hides_key_on_close() {
    let mut h = Harness::new();
    h.app.settings_open = true;
    h.app.settings_edit.port = 15151;
    h.settle();
    h.click("settings-save");
    assert!(h.app.settings_error.as_ref().unwrap().contains("15151"));
    assert!(h.commands.try_recv().is_err());
    h.app.settings_edit.port = 15152;
    h.app.settings_edit.api_auth_enabled = true;
    h.app.settings_edit.api_key.clear();
    h.click("settings-save");
    assert!(h.app.settings_error.is_some());
    assert!(h.commands.try_recv().is_err());
    h.app.settings_edit.api_key = "test-key-not-a-secret".into();
    h.click("settings-save");
    assert!(
        matches!(h.commands.try_recv(), Ok(Command::ApplySettings(settings)) if settings.port == 15152 && settings.api_auth_enabled)
    );
    assert!(h.app.settings_open);
    h.app.reveal_key = true;
    h.key(egui::Key::Escape);
    assert!(!h.app.settings_open);
    assert!(!h.app.reveal_key);
}

#[test]
fn modal_blocks_background_and_tab_stays_inside_dialog() {
    let mut h = Harness::new();
    h.updates.send(Update::Queue(queue())).unwrap();
    h.settle();
    h.app.open_add();
    h.settle();
    h.click(queue_button(&h));
    assert!(h.commands.try_recv().is_err());
    assert!(h.app.add_open);
    h.click("add-url-input");
    for _ in 0..16 {
        h.key(egui::Key::Tab);
        let focused = h.ctx.memory(|m| m.focused());
        let controls = h
            .ctx
            .data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdm-controls")))
            .unwrap();
        if let Some(id) = focused {
            assert!(
                controls
                    .values()
                    .any(|control| control.id == id && control.enabled),
                "focus escaped enabled dialog controls"
            );
        }
    }
}

#[test]
fn dialog_bounds_hold_across_widths_and_themes() {
    for dark in [false, true] {
        for width in [380.0, 700.0, 1100.0] {
            for dialog in [
                Dialog::Add,
                Dialog::Settings,
                Dialog::Conflict(0),
                Dialog::Remove,
                Dialog::Details(2),
            ] {
                let mut h = Harness::new();
                h.size = egui::vec2(width, 760.0);
                h.app.dark = dark;
                h.updates
                    .send(Update::Rows(vec![row(2, DownloadStatus::Queued)]))
                    .unwrap();
                h.updates.send(Update::Queue(queue())).unwrap();
                let key = match dialog {
                    Dialog::Add => {
                        h.app.open_add();
                        "add"
                    }
                    Dialog::Settings => {
                        h.app.settings_open = true;
                        "settings"
                    }
                    Dialog::Conflict(_) => {
                        h.app.conflicts.push_back(PendingConflict {
                            request: request(),
                            path: r"C:\rdm-test\target.bin".into(),
                        });
                        "conflict"
                    }
                    Dialog::Remove => {
                        h.app.confirm_remove = Some(ConfirmRemove {
                            items: vec![(2, "target.bin".into())],
                            delete_file: false,
                        });
                        "remove"
                    }
                    Dialog::Details(id) => {
                        h.app.details_id = Some(id);
                        "details"
                    }
                    Dialog::Torrent | Dialog::TorrentExit => unreachable!(),
                };
                h.settle();
                let rect = h.control(("dialog", key)).rect;
                assert!(
                    rect.min.x >= 0.0
                        && rect.max.x <= width + 1.0
                        && rect.min.y >= 0.0
                        && rect.max.y <= 761.0,
                    "{dialog:?}, dark={dark}, width={width}: {rect:?}"
                );
            }
        }
    }
}

#[test]
fn toolbar_controls_wrap_without_overflow_in_both_themes() {
    for dark in [false, true] {
        for width in [320.0, 380.0, 700.0, 1100.0] {
            let mut h = Harness::new();
            h.size = egui::vec2(width, 900.0);
            h.app.dark = dark;
            h.settle();
            let controls: Vec<_> = ["add", "browser", "settings", "theme"]
                .into_iter()
                .map(|key| (key, h.control(key)))
                .collect();
            for (key, control) in &controls {
                assert!(
                    control.rect.left() >= 0.0 && control.rect.right() <= width + 1.0,
                    "{key}, dark={dark}, width={width}: {:?}",
                    control.rect
                );
                assert!(control.rect.height() >= 34.0);
                assert!(control.interact_rect.width() >= control.rect.width() - 1.0);
            }
            for (index, (key, control)) in controls.iter().enumerate() {
                for (other_key, other) in &controls[index + 1..] {
                    assert!(
                        !control.rect.intersects(other.rect),
                        "{key} overlaps {other_key}, dark={dark}, width={width}"
                    );
                    assert_ne!(control.id, other.id);
                }
            }
        }
    }
}

#[test]
fn narrow_dialog_wheel_reveals_bottom_actions() {
    for settings in [false, true] {
        let mut h = Harness::new();
        h.size = egui::vec2(380.0, 600.0);
        if settings {
            h.app.settings_open = true;
        } else {
            h.app.open_add();
        }
        h.settle();
        let key = if settings {
            "settings-close"
        } else {
            "add-submit"
        };
        for _ in 0..30 {
            h.frame(vec![
                egui::Event::PointerMoved(egui::pos2(190.0, 300.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -120.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        h.settle();
        let control = h.control(key);
        assert!(
            control.interact_rect.height() >= 34.0,
            "{key}: {:?}",
            control.interact_rect
        );
        assert!(
            control.rect.bottom() <= h.size.y,
            "{key}: {:?}",
            control.rect
        );
    }
}

#[test]
fn add_input_downloads_through_real_bridge_and_engine() {
    use std::io::{Read, Write};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    let dir = std::env::temp_dir().join(format!(
        "rdm-gui-e2e-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let payload: Vec<u8> = (0..262144).map(|i| (i % 251) as u8).collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = stop.clone();
    let served = payload.clone();
    let server = std::thread::spawn(move || {
        while !worker_stop.load(Ordering::SeqCst) {
            let (mut stream, _) = match listener.accept() {
                Ok(client) => client,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(error) => panic!("{error}"),
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && request.len() < 16384 {
                if stream.read(&mut byte).unwrap_or(0) == 0 {
                    break;
                }
                request.push(byte[0]);
            }
            let request = String::from_utf8_lossy(&request);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                served.len()
            );
            let _ = stream.write_all(header.as_bytes());
            if !request.starts_with("HEAD ") {
                let _ = stream.write_all(&served);
            }
        }
    });
    let mut settings = IntegrationSettings::default();
    settings.api_enabled = false;
    let engine = rdm_core::DownloadEngine::new(dir.join("db"), Default::default()).unwrap();
    let bridge = crate::bridge::spawn(dir.clone(), engine, settings.clone(), egui::Context::default());
    let mut h = Harness::new();
    let (worker, commands, updates) = crate::torrent::Worker::test_channel();
    h.torrent_commands = commands;
    h.torrent_updates = updates;
    h.torrent_updates.send(crate::torrent::Update::Rows(Vec::new())).unwrap();
    h.app = App::with_torrent(bridge, settings, dir.display().to_string(), torrent_view::TorrentView::with_worker(worker));
    h.settle();
    h.click("add");
    h.frame(vec![egui::Event::Text(format!(
        "http://{address}/fixture.bin"
    ))]);
    h.settle();
    h.click("add-submit");
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        h.frame(vec![]);
        if h.app
            .rows
            .iter()
            .any(|row| row.status == DownloadStatus::Completed)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let completed = h
        .app
        .rows
        .iter()
        .any(|row| row.status == DownloadStatus::Completed);
    let actual = std::fs::read(dir.join("Downloads/fixture.bin"));
    h.click("add");
    h.frame(vec![egui::Event::Text(format!(
        "http://{address}/fixture.bin"
    ))]);
    h.settle();
    h.click("add-submit");
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.app.conflicts.is_empty() && Instant::now() < deadline {
        h.frame(vec![]);
        std::thread::sleep(Duration::from_millis(10));
    }
    h.settle();
    assert_eq!(
        h.app.conflicts.front().unwrap().path,
        dir.join("Downloads")
            .join("fixture.bin")
            .display()
            .to_string()
    );
    assert!(!h.control("conflict-replace").enabled);
    h.click("conflict-numbered");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        h.frame(vec![]);
        if h.app.rows.len() == 2
            && h.app
                .rows
                .iter()
                .all(|row| row.status == DownloadStatus::Completed)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let names: Vec<_> = h.app.rows.iter().map(|row| row.name.clone()).collect();
    assert_eq!(names.len(), 2);
    assert_ne!(names[0], names[1]);
    for name in &names {
        assert_eq!(
            std::fs::read(dir.join("Downloads").join(name)).unwrap(),
            payload
        );
    }
    h.click("select-visible");
    h.click("selected-remove");
    h.click("remove-confirm");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !h.app.rows.is_empty() && Instant::now() < deadline {
        h.frame(vec![]);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(h.app.rows.is_empty());
    for name in &names {
        assert!(dir.join("Downloads").join(name).is_file());
    }
    h.app.bridge.send(Command::ExitApp);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !h.app.bridge.closed.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(h);
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    assert!(completed, "GUI did not receive completed row");
    assert_eq!(actual.unwrap(), payload);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn compact_page_keys_scroll_the_workspace_in_both_themes() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.size = egui::vec2(380.0, 600.0);
        h.updates
            .send(Update::Rows(
                (1..=30)
                    .map(|id| row(id, DownloadStatus::Completed))
                    .collect(),
            ))
            .unwrap();
        h.updates.send(Update::Queue(queue())).unwrap();
        h.settle();
        let top = h.control(("row-select", 30_u64)).rect.top();
        h.key(egui::Key::PageDown);
        h.settle();
        let paged = h.control(("row-select", 30_u64)).rect.top();
        assert!(
            paged < top - 100.0,
            "PageDown did not scroll compact workspace, dark={dark}"
        );
        h.key(egui::Key::PageUp);
        h.settle();
        assert!((h.control(("row-select", 30_u64)).rect.top() - top).abs() < 1.0);
        h.key(egui::Key::End);
        h.settle();
        let bottom = h.control(("row-select", 30_u64)).rect.top();
        assert!(bottom < paged - 100.0);
        h.key(egui::Key::Home);
        h.settle();
        assert!((h.control(("row-select", 30_u64)).rect.top() - top).abs() < 1.0);
        h.click("search");
        h.key(egui::Key::End);
        h.settle();
        assert!(
            (h.control(("row-select", 30_u64)).rect.top() - top).abs() < 1.0,
            "End scrolled while search held focus"
        );
    }
}

#[test]
fn page_keys_scroll_the_download_list() {
    let mut h = Harness::new();
    h.size = egui::vec2(1100.0, 900.0);
    h.updates
        .send(Update::Rows(
            (1..=30)
                .map(|id| row(id, DownloadStatus::Completed))
                .collect(),
        ))
        .unwrap();
    h.settle();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, h.size);
    // Default sort "Terbaru" renders the highest id first, so row 30 is the
    // visually first row and row 1 the visually last one. Layout positions
    // are read from `rect`, which stays valid for culled (off-screen) rows;
    // `interact_rect` is only meaningful for rows that are painted.
    let at = |h: &Harness, id: u64| h.control(("row-select", id)).rect.min.y;
    let top = at(&h, 30);

    // While the search field holds focus, Home/End keep their text cursor
    // role and must not scroll the list.
    h.click("search");
    h.key(egui::Key::End);
    h.settle();
    assert_eq!(
        at(&h, 30),
        top,
        "End must keep the text cursor role while search has focus"
    );
    // Clicking a plain button surrenders the text focus and frees the keys.
    h.click("select-visible");
    h.key(egui::Key::End);
    h.settle();
    let bottom = at(&h, 30);
    assert!(
        bottom < top - 300.0,
        "End must scroll down after search loses focus: {top} -> {bottom}"
    );
    assert!(
        h.control(("row-select", 1_u64))
            .interact_rect
            .intersects(screen),
        "visually last row (id 1) must be visible after End"
    );

    h.key(egui::Key::Home);
    h.settle();
    assert!(at(&h, 30) >= top - 1.0, "Home must scroll back to the top");
    h.key(egui::Key::PageDown);
    h.settle();
    let paged = at(&h, 30);
    assert!(
        paged < top - 100.0 && paged > bottom + 100.0,
        "PageDown must scroll one page, not to the bottom: top={top}, paged={paged}, end={bottom}"
    );
    assert!(
        !h.control(("row-select", 1_u64))
            .interact_rect
            .intersects(screen),
        "the bottom row must be out of view after one page down"
    );
    h.key(egui::Key::PageUp);
    h.settle();
    let back = at(&h, 30);
    assert!(
        back >= top - 1.0,
        "PageUp must undo a single page down: {back} vs {top}"
    );
}

#[test]
fn progress_fill_width_handles_empty_full_and_tiny_fractions() {
    let height = 7.0;
    assert_eq!(super::views::progress_fill_width(300.0, 0.0, height), 0.0);
    assert_eq!(super::views::progress_fill_width(300.0, 1.2, height), 300.0);
    assert_eq!(super::views::progress_fill_width(300.0, 0.5, height), 150.0);
    assert_eq!(
        super::views::progress_fill_width(300.0, 0.001, height),
        height
    );
}

#[cfg(windows)]
#[test]
fn tray_actions_use_queue_commands_and_graceful_exit() {
    let mut h = Harness::new();
    h.app.tray_action(&h.ctx, crate::tray::Action::Pause);
    assert!(matches!(h.commands.try_recv(), Ok(Command::PauseQueue)));
    h.app.tray_action(&h.ctx, crate::tray::Action::Resume);
    assert!(matches!(h.commands.try_recv(), Ok(Command::StartQueue)));
    assert!(!h.app.exiting);
    h.app.tray_action(&h.ctx, crate::tray::Action::Exit);
    assert!(h.app.exiting);
    assert!(matches!(h.torrent_commands.try_recv(), Ok(crate::torrent::Command::PrepareExit)));
    assert!(h.commands.try_recv().is_err());
    h.torrent_updates.send(crate::torrent::Update::ExitReady).unwrap();
    h.settle();
    assert!(matches!(h.commands.try_recv(), Ok(Command::ExitApp)));
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn zoom_keeps_toolbar_and_dialog_inside_viewport() {
    for dark in [false, true] {
        for zoom in [1.25, 1.5, 2.0] {
            let mut h = Harness::new();
            h.app.system_theme = false;
            h.app.dark = dark;
            h.ctx.set_zoom_factor(zoom);
            h.size = egui::vec2(1100.0 / zoom, 900.0 / zoom);
            h.settle();
            for key in ["add", "browser", "settings", "theme"] {
                let rect = h.control(key).rect;
                assert!(
                    rect.left() >= 0.0 && rect.right() <= h.size.x + 1.0,
                    "{key}, zoom={zoom}, dark={dark}: {rect:?}"
                );
            }
            let add = h.control("add");
            if add.interact_rect.height() < add.rect.height() {
                h.key(egui::Key::PageDown);
                h.settle();
                assert!(
                    h.control("add").rect.top() < add.rect.top(),
                    "scroll did not move add, zoom={zoom}, max_offset={}, before={:?}, interact={:?}, after={:?}",
                    h.app.max_offset, add.rect, add.interact_rect, h.control("add").rect
                );
            }
            let add = h.control("add");
            assert!(
                add.interact_rect.contains_rect(add.rect),
                "add remains clipped after scrolling, zoom={zoom}, dark={dark}: rect={:?}, interact={:?}",
                add.rect, add.interact_rect
            );
            h.click("add");
            let rect = h.control(("dialog", "add")).rect;
            assert!(
                rect.left() >= 0.0
                    && rect.right() <= h.size.x + 1.0
                    && rect.bottom() <= h.size.y + 1.0,
                "zoom={zoom}, dark={dark}: {rect:?}"
            );
            h.key(egui::Key::Escape);
            assert!(!h.app.add_open);
        }
    }
}

#[test]
fn browser_page_offers_a_way_back_to_the_download_list() {
    let mut h = Harness::new();
    h.settle();
    h.click("browser");
    assert!(h.app.browser_page);
    h.click("browser-back");
    assert!(!h.app.browser_page);
}

#[test]
fn toolbar_icon_controls_keep_their_actions_in_both_themes() {
    for dark in [false, true] {
        for width in [380.0, 1100.0] {
            let mut h = Harness::new();
            h.size = egui::vec2(width, 1200.0);
            h.app.system_theme = false;
            h.app.dark = dark;
            h.updates
                .send(Update::Rows(vec![row(1, DownloadStatus::Paused)]))
                .unwrap();
            h.settle();

            h.click("sort");
            h.click(("sort-option", 1_usize));
            assert_eq!(h.app.sort, 1);
            h.click(("filter", 2_usize));
            assert_eq!(h.app.filter, 2);
            h.click("select-visible");
            assert!(!h.control("selected-pause").enabled);
            h.click("selected-start");
            assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1))));
            assert!(h.commands.try_recv().is_err());

            h.click("selected-clear");
            assert!(h.app.selected.is_empty());
            h.click("add");
            assert!(h.app.add_open);
            h.key(egui::Key::Escape);
            assert!(!h.app.add_open);
        }
    }
}

#[test]
fn toolbar_icon_rasters_are_visible_with_transparent_margins() {
    for name in icons::NAMES {
        let bytes = icons::raster(name);
        assert_eq!(bytes.len(), 32 * 32 * 4, "{name}");
        assert!(bytes.chunks_exact(4).any(|pixel| pixel[3] > 240), "{name}");
        for edge in 0..32 {
            for (x, y) in [(edge, 0), (edge, 31), (0, edge), (31, edge)] {
                assert_eq!(bytes[(y * 32 + x) * 4 + 3], 0, "{name} clipped at ({x}, {y})");
            }
        }
    }
}

#[test]
fn one_queue_button_stays_inside_every_window_width() {
    for width in [380.0, 720.0, 1100.0, 1600.0] {
        let mut h = Harness::new();
        h.size = egui::vec2(width, 900.0);
        h.updates.send(Update::Queue(queue())).unwrap();
        h.settle();
        let button = h.control(queue_button(&h)).rect;
        assert!(button.left() >= 0.0 && button.right() <= width, "width={width}: {button:?}");
        assert!(!button.intersects(h.control("select-visible").rect));
    }
}

#[test]
fn row_focus_follows_the_download_when_status_and_order_change() {
    let mut h = Harness::new();
    h.updates.send(Update::Rows(vec![row(1, DownloadStatus::Downloading)])).unwrap();
    h.settle();
    let id = h.control(("inline-main", 1_u64)).id;
    h.ctx.memory_mut(|memory| memory.request_focus(id));
    let mut failed = row(1, DownloadStatus::Error);
    failed.last_error = Some("HTTP 503".into());
    h.updates.send(Update::Rows(vec![failed, row(2, DownloadStatus::Paused)])).unwrap();
    h.settle();
    assert_eq!(h.control(("inline-main", 1_u64)).id, id);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(id));
    h.key(egui::Key::Enter);
    assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1))));
}

#[test]
fn inline_row_actions_send_one_command_for_their_own_row() {
    for width in [380.0, 600.0, 1100.0] {
        let mut h = Harness::new();
        h.size = egui::vec2(width, 1200.0);
        h.updates.send(Update::Rows(vec![
            row(1, DownloadStatus::Completed),
            row(2, DownloadStatus::Paused),
            row(3, DownloadStatus::Error),
            row(4, DownloadStatus::Downloading),
        ])).unwrap();
        h.settle();
        h.click(("inline-main", 1_u64));
        assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(1))));
        for id in [2_u64, 3] {
            h.click(("inline-main", id));
            assert!(matches!(h.commands.try_recv(), Ok(Command::Start(actual)) if actual == id));
        }
        h.click(("inline-main", 4_u64));
        assert!(matches!(h.commands.try_recv(), Ok(Command::Pause(4))));
        h.click(("inline-folder", 2_u64));
        assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFolder(_))));
        h.click(("inline-remove", 2_u64));
        assert_eq!(h.app.confirm_remove.as_ref().unwrap().items, vec![(2, "file-2.bin".to_string())]);
        assert!(h.commands.try_recv().is_err(), "removal must wait for confirmation");
    }
}

#[test]
fn finished_time_names_today_yesterday_and_older_days() {
    let at = |text: &str| chrono::DateTime::parse_from_rfc3339(text).unwrap();
    let now = at("2026-03-01T09:00:00+07:00");
    assert_eq!(fmt_finished(at("2026-03-01T00:05:00+07:00"), now), "Hari ini 00.05");
    assert_eq!(fmt_finished(at("2026-02-28T23:59:00+07:00"), now), "Kemarin 23.59");
    assert_eq!(fmt_finished(at("2025-08-17T10:00:00+07:00"), now), "17 Agu 2025, 10.00");
}

#[test]
fn idle_list_refreshes_slowly_and_active_list_quickly() {
    let mut h = Harness::new();
    h.torrent_updates.send(crate::torrent::Update::Rows(Vec::new())).unwrap();
    h.updates.send(Update::Rows(vec![row(1, DownloadStatus::Completed)])).unwrap();
    h.settle();
    let ctx = h.ctx.clone();
    h.app.live_until = 0.0;
    assert_eq!(h.app.refresh_interval(&ctx), Duration::from_millis(2000));
    h.updates.send(Update::Rows(vec![row(1, DownloadStatus::Downloading)])).unwrap();
    h.settle();
    assert_eq!(h.app.refresh_interval(&ctx), Duration::from_millis(400));
}

#[test]
fn large_batch_opens_a_limited_number_of_progress_windows() {
    let mut h = Harness::new();
    for id in 1..=500 {
        h.updates.send(Update::Added(id)).unwrap();
    }
    h.settle();
    assert_eq!(h.app.progress.len(), MAX_PROGRESS_WINDOWS);
}
