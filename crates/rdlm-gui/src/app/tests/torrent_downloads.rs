use super::*;
use crate::torrent::{Command as TorrentCommand, Row as TorrentRow, Status as TorrentStatus, Update as TorrentUpdate};
use rdlm_server::torrent_review::{ReviewError, TorrentReviewRequest};

fn torrent_row(id: u64, status: TorrentStatus) -> TorrentRow {
    TorrentRow {
        id, name: format!("torrent-{id}.bin"), folder: r"C:\QA\payload".into(), status,
        state: status.label().into(), progress: 25, total: 100, uploaded: 8,
        download_speed: "32 KiB/s".into(), upload_speed: "8 KiB/s".into(), peers: None,
        policy: Default::default(), editable: matches!(status, TorrentStatus::Saved | TorrentStatus::Paused | TorrentStatus::Completed),
        can_pause: status != TorrentStatus::Saved,
        completed_files: Default::default(),
    }
}

fn ready(dark: bool, width: f32, height: f32, zoom: f32) -> Harness {
    let mut h = Harness::new();
    h.size = egui::vec2(width / zoom, height / zoom);
    h.ctx.set_zoom_factor(zoom);
    h.ctx.enable_accesskit();
    h.app.system_theme = false;
    h.app.dark = dark;
    h.updates.send(Update::Rows(Vec::new())).unwrap();
    h.settle();
    h
}

fn submit(h: &Harness, source: &str) {
    let receipt = h.app.bridge.torrent_reviews.sender().submit(TorrentReviewRequest { source: source.into() }).unwrap();
    assert_eq!(receipt.status, "pendingReview");
    assert!(!receipt.network_started);
}

#[track_caller]
fn focus_by_tab(h: &mut Harness, key: impl std::hash::Hash + Copy + std::fmt::Debug) {
    for _ in 0..100 {
        let control = h.control(key);
        if h.ctx.memory(|memory| memory.focused()) == Some(control.id)
            && control.interact_rect.contains_rect(control.rect.shrink(0.5))
        {
            return;
        }
        h.key(egui::Key::Tab);
        h.settle();
    }
    let control = h.control(key);
    panic!("Control {key:?} was not reachable by Tab: dark={}, viewport={:?}, zoom={}, target={:?}, rect={:?}, interact={:?}, focused={:?}",
        h.app.dark, h.size, h.ctx.zoom_factor(), control.id, control.rect, control.interact_rect,
        h.ctx.memory(|memory| memory.focused()));
}

fn tab(h: &mut Harness, backwards: bool) {
    let modifiers = if backwards { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
    for pressed in [true, false] {
        h.frame(vec![egui::Event::Key {
            key: egui::Key::Tab, physical_key: None, pressed, repeat: false, modifiers,
        }]);
    }
    h.settle();
}

#[track_caller]
fn assert_focus_visible(h: &Harness, expected: egui::Id, step: &str) {
    let scenario = format!("{step}: dark={}, viewport={:?}, zoom={}, target={expected:?}",
        h.app.dark, h.size, h.ctx.zoom_factor());
    let focused = h.ctx.memory(|memory| memory.focused());
    if focused != Some(expected) {
        let controls = h.ctx.data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdlm-controls"))).unwrap();
        let footer: Vec<_> = ["default-folder", "queue-start", "queue-pause", "queue-limits"]
            .into_iter().filter_map(|key| controls.get(&egui::Id::new(key))
                .map(|control| (key, control.id, control.rect, control.enabled))).collect();
        panic!("{scenario}: focused={focused:?}, footer={footer:?}");
    }
    let response = h.ctx.read_response(expected).unwrap();
    assert!(response.enabled(), "{scenario}");
    assert!(response.rect.height() >= 44.0, "{scenario}: focus target too short: {:?}", response.rect);
    assert!(response.interact_rect.contains_rect(response.rect.shrink(0.5)), "{scenario}: focus target clipped: {:?}, interact={:?}", response.rect, response.interact_rect);
    assert!(h.ctx.screen_rect().contains_rect(response.rect), "{scenario}: focus target outside screen: {:?}", response.rect);
}

fn painted_text(output: &egui::FullOutput) -> String {
    fn collect(shape: &egui::epaint::Shape, text: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Vec(shapes) => for shape in shapes { collect(shape, text); },
            egui::epaint::Shape::Text(shape) => text.push(shape.galley.text().into()),
            _ => {}
        }
    }
    let mut text = Vec::new();
    for shape in &output.shapes { collect(&shape.shape, &mut text); }
    text.join("\n")
}

#[test]
fn tab_boundary_identifies_torrent_open_between_http_content_and_fixed_footer() {
    for dark in [false, true] {
        for count in [0, 10] {
            let mut h = ready(dark, 800.0, 700.0, 1.0);
            h.updates.send(Update::Rows((1..=count).map(|id| row(id, DownloadStatus::Paused)).collect())).unwrap();
            h.updates.send(Update::Queue(queue())).unwrap();
            h.settle();
            let origin = if count == 0 { h.control("empty-add").id }
                else { h.control(("row-body", 1_u64)).id };
            h.ctx.memory_mut(|memory| memory.request_focus(origin));
            h.settle();
            h.key(egui::Key::Tab);
            h.settle();
            let control = h.control("settings");
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(control.id), "dark={dark}, HTTP rows={count}");
            assert!(control.rect.height() >= 44.0);
            assert!(control.interact_rect.contains_rect(control.rect.shrink(0.5)), "torrent action clipped: {:?}", control.rect);
            for expected in [origin] {
                tab(&mut h, true);
                assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(expected));
            }
            assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
        }
    }
}

#[test]
fn compact_end_reaches_torrent_section_or_last_torrent_not_last_http_row() {
    for dark in [false, true] {
        for count in [0, 8] {
            let mut h = ready(dark, 380.0, 600.0, 1.0);
            h.updates.send(Update::Rows((1..=30).map(|id| row(id, DownloadStatus::Completed)).collect())).unwrap();
            h.torrent_updates.send(TorrentUpdate::Rows((1..=count).map(|id| torrent_row(id, TorrentStatus::Saved)).collect())).unwrap();
            h.updates.send(Update::Queue(queue())).unwrap();
            h.settle();
            let top = h.control(("row-select", 30_u64)).rect.top();
            h.key(egui::Key::End);
            h.settle();
            let last = if count == 0 { h.control(("row-body", 1_u64)) }
                else { h.control(("torrent-manage", 1_u64)) };
            assert!(last.rect.height() >= 44.0);
            assert!(last.interact_rect.contains_rect(last.rect.shrink(0.5)), "End destination clipped: {:?}, dark={dark}, torrents={count}", last.rect);
            assert!(h.ctx.screen_rect().contains_rect(last.rect));
            assert!(h.control(("row-select", 30_u64)).rect.top() < top - 100.0);
            h.key(egui::Key::Home);
            h.settle();
            assert!((h.control(("row-select", 30_u64)).rect.top() - top).abs() < 1.0);
            assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
        }
    }
}

#[test]
fn torrent_shortcut_reveals_manage_below_a_long_http_list() {
    for width in [380.0, 1100.0] {
        let mut h = ready(false, width, 720.0, 1.0);
        h.updates.send(Update::Rows((1..=30).map(|id| row(id, DownloadStatus::Completed)).collect())).unwrap();
        h.torrent_updates.send(TorrentUpdate::Rows(vec![torrent_row(1, TorrentStatus::Saved)])).unwrap();
        h.settle();
        focus_by_tab(&mut h, "torrent-jump");
        h.key(egui::Key::Enter);
        h.settle();
        assert_focus_visible(&h, h.control(("torrent-manage", 1_u64)).id, "torrent shortcut");
        h.key(egui::Key::Enter);
        h.settle();
        assert_eq!(h.app.dialog(), Some(Dialog::Torrent));
        assert!(h.torrent_commands.try_recv().is_err());
    }
}

#[test]
fn consumed_review_returns_visible_search_focus_after_escape() {
    let mut h = ready(false, 380.0, 700.0, 1.0);
    submit(&h, "https://example.test/review");
    h.settle();
    focus_by_tab(&mut h, "torrent-review-use");
    h.key(egui::Key::Enter);
    h.settle();
    assert_eq!(h.app.dialog(), Some(Dialog::Torrent));
    h.key(egui::Key::Escape);
    h.settle();
    assert_focus_visible(&h, h.control("search").id, "consumed review fallback after Escape");
    assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
}

#[test]
fn first_zoomed_torrent_panel_keeps_each_keyboard_target_visible_with_error() {
    for error in [None, Some("Checkpoint fixture gagal https://example.test/private?token=fixture-private")] {
        let mut h = ready(false, 600.0, 800.0, 2.0);
        if let Some(error) = error {
            h.torrent_updates.send(TorrentUpdate::Error(error.into())).unwrap();
        }
        h.settle();
        focus_by_tab(&mut h, "add");
        h.key(egui::Key::Enter);
        h.settle();
        h.click("add-tab-torrent");
        h.settle();
        assert_focus_visible(&h, h.control("torrent-consent").id, "first panel consent");
        for key in ["torrent-source", "torrent-pick-source", "torrent-peers", "torrent-close"] {
            tab(&mut h, false);
            assert_focus_visible(&h, h.control(key).id, &format!("first panel {key}, error={}", error.is_some()));
        }
        h.key(egui::Key::Space);
        h.settle();
        assert_eq!(h.app.dialog(), None);
        assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
    }
}

#[test]
fn narrow_queue_menu_remains_reachable_in_both_directions() {
    let mut h = ready(false, 380.0, 700.0, 1.0);
    h.updates.send(Update::Queue(queue())).unwrap();
    h.settle();
    let keys = ["queue-menu"];
    let controls = keys.map(|key| h.control(key));
    for (key, control) in keys.into_iter().zip(&controls) {
        focus_by_tab(&mut h, key);
        assert_focus_visible(&h, control.id, key);
    }
    tab(&mut h, true);
    tab(&mut h, false);
    assert_focus_visible(&h, controls[0].id, "back to queue dropdown");
    assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
}

#[test]
fn both_transfer_lists_follow_visual_tab_order_before_footer_across_viewports() {
    for dark in [false, true] {
        for (width, height, zoom) in [(1100.0, 1000.0, 1.0), (800.0, 700.0, 1.0), (380.0, 700.0, 1.0),
            (1100.0, 1000.0, 2.0), (600.0, 800.0, 2.0)] {
            let mut h = ready(dark, width, height, zoom);
            h.updates.send(Update::Rows((1..=10).map(|id| row(id, DownloadStatus::Paused)).collect())).unwrap();
            h.torrent_updates.send(TorrentUpdate::Rows((1..=12).map(|id| {
                let mut row = torrent_row(id, TorrentStatus::Saved);
                row.name = format!("arsip-é-中文-dengan-nama-panjang-untuk-torrent-{id}.bin");
                row
            }).collect())).unwrap();
            h.updates.send(Update::Queue(queue())).unwrap();
            h.settle();
            assert_ne!(h.control(("row-select", 1_u64)).id, h.control(("torrent-manage", 1_u64)).id);
            focus_by_tab(&mut h, ("row-select", 10_u64));
            let mut expected = Vec::new();
            for id in (1_u64..=10).rev() {
                for key in ["row-select", "row-body"] {
                    expected.push(h.control((key, id)).id);
                }
            }
            expected.extend((1_u64..=12).rev().map(|id| h.control(("torrent-manage", id)).id));
            for (index, id) in expected.iter().enumerate() {
                if index != 0 { tab(&mut h, false); }
                assert_focus_visible(&h, *id, &format!("main forward step {index}"));
            }
            for (index, id) in expected[..expected.len() - 1].iter().rev().enumerate() {
                tab(&mut h, true);
                assert_focus_visible(&h, *id, &format!("main backward step {index}"));
            }
            assert!(h.app.selected.is_empty());
            assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
        }
    }
}

#[test]
fn review_use_keyboard_modal_cycles_and_keyboard_close_work_in_both_themes_and_zoom() {
    for dark in [false, true] {
        for (width, height, zoom) in [(1100.0, 1000.0, 1.0), (600.0, 800.0, 1.0), (380.0, 700.0, 1.0),
            (1100.0, 1000.0, 2.0), (600.0, 800.0, 2.0)] {
            let mut h = ready(dark, width, height, zoom);
            let source = "https://example.test/review?token=fixture-private";
            submit(&h, source);
            h.settle();
            focus_by_tab(&mut h, "torrent-review-use");
            assert_focus_visible(&h, h.control("torrent-review-use").id, "review use");
            h.key(if dark { egui::Key::Enter } else { egui::Key::Space });
            h.settle();
            assert_eq!(h.app.dialog(), Some(Dialog::Torrent));
            assert!(h.app.bridge.torrent_reviews.pending().is_none());
            assert_focus_visible(&h, h.control("torrent-source").id, "initial source focus");
            assert!(!h.control("torrent-inspect").enabled);
            for backwards in [false, true] {
                for index in 0..24 {
                    tab(&mut h, backwards);
                    let focused = h.ctx.memory(|memory| memory.focused()).unwrap();
                    assert_focus_visible(&h, focused, &format!("modal step {index}, backward={backwards}"));
                    assert_eq!(h.ctx.read_response(focused).unwrap().layer_id.order, egui::Order::Foreground);
                }
            }
            focus_by_tab(&mut h, "torrent-close");
            h.key(if dark { egui::Key::Space } else { egui::Key::Enter });
            h.settle();
            assert_eq!(h.app.dialog(), None);
            assert_focus_visible(&h, h.control("search").id, "return to search after keyboard close");
            submit(&h, "https://example.test/another-review");
            assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
        }
    }
}

#[test]
fn torrent_list_loading_empty_filtered_and_error_feedback_preserve_explicit_retry() {
    for dark in [false, true] {
        for (width, height, zoom) in [(1100.0, 1000.0, 1.0), (380.0, 700.0, 1.0), (600.0, 800.0, 2.0)] {
            let mut h = ready(dark, width, height, zoom);
            let (worker, commands, updates) = crate::torrent::Worker::test_channel();
            h.app.torrent = torrent_view::TorrentView::with_worker(worker);
            h.torrent_commands = commands;
            h.torrent_updates = updates;
            h.settle();
            h.key(egui::Key::End);
            h.settle();
            let text = painted_text(&h.frame(Vec::new()));
            assert!(text.contains("Memuat catatan torrent lokal"));
            assert!(!text.contains("0 torrent tersimpan"));
            assert_eq!(h.app.filter_count(0), None);
            h.torrent_updates.send(TorrentUpdate::Error("Checkpoint fixture gagal https://example.test/private?token=fixture-private".into())).unwrap();
            h.settle();
            h.key(egui::Key::End);
            h.settle();
            let text = painted_text(&h.frame(Vec::new()));
            assert!(text.contains("Operasi torrent gagal"));
            assert!(!text.contains("fixture-private") && !text.contains("Memuat catatan torrent lokal"));
            focus_by_tab(&mut h, "add");
            h.key(egui::Key::Enter);
            h.settle();
            h.click("add-tab-torrent");
            h.settle();
            focus_by_tab(&mut h, "torrent-close");
            let text = painted_text(&h.frame(Vec::new()));
            assert!(text.contains("Checkpoint fixture gagal"));
            assert!(!text.contains("fixture-private"));
            h.key(egui::Key::Escape);
            h.settle();
            h.torrent_updates.send(TorrentUpdate::Rows(Vec::new())).unwrap();
            h.settle();
            assert!(h.app.torrent.error().is_some(), "A polling snapshot must not clear an operation error");
            focus_by_tab(&mut h, "add");
            h.key(egui::Key::Space);
            h.settle();
            h.click("add-tab-torrent");
            h.settle();
            focus_by_tab(&mut h, "torrent-consent");
            h.key(egui::Key::Space);
            focus_by_tab(&mut h, "torrent-inspect");
            h.key(egui::Key::Enter);
            assert!(matches!(h.torrent_commands.try_recv(), Ok(TorrentCommand::Inspect(_, true))));
            assert!(h.app.torrent.error().is_none());
            h.torrent_updates.send(TorrentUpdate::Rows(Vec::new())).unwrap();
            h.torrent_updates.send(TorrentUpdate::Applied).unwrap();
            h.settle();
            h.key(egui::Key::Escape);
            h.settle();
            h.key(egui::Key::End);
            h.settle();
            let text = painted_text(&h.frame(Vec::new()));
            assert!(!text.contains("Belum ada torrent. Gunakan Tambah unduhan"));
            assert!(!text.lines().any(|line| line == "Torrent"));
            assert!(!text.contains("Torrent dikelola per item"));
            assert_eq!(h.app.filter_count(0), Some(0));
            h.torrent_updates.send(TorrentUpdate::Rows(vec![torrent_row(1, TorrentStatus::Saved)])).unwrap();
            h.app.search = "tidak-ada-torrent-yang-cocok".into();
            h.settle();
            h.key(egui::Key::End);
            h.settle();
            assert!(painted_text(&h.frame(Vec::new())).contains("Tidak ada torrent yang cocok"));
            assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
        }
    }
}

#[test]
fn viewport_close_and_external_bridge_shutdown_wait_for_torrent_save_acknowledgment() {
    for trigger in ["viewport", "bridge"] {
        let mut h = ready(false, 800.0, 700.0, 1.0);
        let sender = h.app.bridge.torrent_reviews.sender();
        let request = TorrentReviewRequest { source: "https://example.test/review".into() };
        sender.submit(request.clone()).unwrap();
        let output = if trigger == "viewport" {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, h.size)),
                focused: true, ..Default::default()
            };
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
            eframe::App::raw_input_hook(&mut h.app, &h.ctx, &mut input);
            h.ctx.run(input, |ctx| h.app.frame(ctx))
        } else {
            h.app.bridge.closed.store(true, Ordering::SeqCst);
            h.frame(Vec::new())
        };
        assert_eq!(sender.submit(request.clone()).unwrap_err(), ReviewError::Unavailable);
        assert!(matches!(h.torrent_commands.try_recv(), Ok(TorrentCommand::PrepareExit)));
        assert!(h.commands.try_recv().is_err());
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(!commands.contains(&egui::ViewportCommand::Close));
        h.settle();
        assert_eq!(h.app.dialog(), Some(Dialog::TorrentExit));
        h.torrent_updates.send(TorrentUpdate::ExitReady).unwrap();
        let output = h.frame(Vec::new());
        assert!(matches!(h.commands.try_recv(), Ok(Command::ExitApp)));
        assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Close));
        h.settle();
        assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
        assert_eq!(sender.submit(request).unwrap_err(), ReviewError::Unavailable);
    }
}

#[test]
fn real_rpc_review_and_exit_wait_for_gui_torrent_acknowledgment() {
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    let dir = std::env::temp_dir().join(format!("rdlm-rpc-review-exit-{}-{}",
        std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    let mut settings = IntegrationSettings::default();
    settings.api_enabled = false;
    let engine = rdlm_core::DownloadEngine::new(dir.join("db"), Default::default()).unwrap();
    let bridge = crate::bridge::spawn(dir.clone(), engine, settings.clone(), egui::Context::default());
    let closed = bridge.closed.clone();
    let sender = bridge.torrent_reviews.sender();
    let mut h = ready(false, 800.0, 700.0, 1.0);
    let (worker, commands, updates) = crate::torrent::Worker::test_channel();
    h.torrent_commands = commands;
    h.torrent_updates = updates;
    h.app = App::with_torrent(bridge, settings, dir.display().to_string(), torrent_view::TorrentView::with_worker(worker));
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut client = loop {
                if let Ok(client) = rdlm_server::rpc::RpcClient::connect(&dir).await { break client; }
                tokio::time::sleep(Duration::from_millis(10)).await;
            };
            let receipt = client.call("submitTorrentForReview", serde_json::json!({"source":"https://example.test/review"})).await.unwrap().unwrap();
            assert_eq!(receipt, serde_json::json!({"status":"pendingReview","networkStarted":false}));
            assert_eq!(h.app.bridge.torrent_reviews.pending().unwrap().source, "https://example.test/review");
            assert!(h.torrent_commands.try_recv().is_err());
            client.call("exit", serde_json::json!({})).await.unwrap().unwrap();
        }).await.expect("RPC review/exit deadline");
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while !closed.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(closed.load(Ordering::SeqCst));
    let output = h.frame(Vec::new());
    assert_eq!(sender.submit(TorrentReviewRequest { source: "https://example.test/next".into() }).unwrap_err(), ReviewError::Unavailable);
    assert!(matches!(h.torrent_commands.try_recv(), Ok(TorrentCommand::PrepareExit)));
    let viewport = &output.viewport_output[&egui::ViewportId::ROOT].commands;
    assert!(viewport.contains(&egui::ViewportCommand::CancelClose));
    assert!(!viewport.contains(&egui::ViewportCommand::Close));
    h.settle();
    assert_eq!(h.app.dialog(), Some(Dialog::TorrentExit));
    h.torrent_updates.send(TorrentUpdate::ExitReady).unwrap();
    let output = h.frame(Vec::new());
    assert!(output.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Close));
    h.settle();
    assert!(h.torrent_commands.try_recv().is_err());
    drop(h);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => break,
            Err(error) if Instant::now() >= deadline => panic!("fixture cleanup: {error}"),
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

#[test]
fn review_preview_omits_https_path_tokens_and_magnet_parameters() {
    assert_eq!(torrent_list::review_preview("https://example.test/private-token/file?token=secret"), "Sumber HTTPS: example.test");
    assert_eq!(torrent_list::review_preview("magnet:?xt=urn:btih:0123456789012345678901234567890123456789&tr=https%3A%2F%2Fsecret.test&dn=secret"), "Sumber magnet BitTorrent v1");
    let path = std::env::temp_dir().join("private-parent").join("fixture.torrent");
    assert_eq!(torrent_list::review_preview(path.to_str().unwrap()), "File lokal: fixture.torrent");
}

#[test]
fn review_polling_and_discard_do_not_process_source_in_both_themes_and_zoom() {
    for dark in [false, true] {
        for (width, height, zoom) in [(1100.0, 1000.0, 1.0), (380.0, 700.0, 1.0), (600.0, 800.0, 2.0)] {
            let mut h = ready(dark, width, height, zoom);
            let source = "https://example.test/private-token/file?token=secret";
            submit(&h, source);
            h.settle();
            let sender = h.app.bridge.torrent_reviews.sender();
            assert_eq!(sender.submit(TorrentReviewRequest { source: source.into() }).unwrap_err(), ReviewError::InboxFull);
            assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
            focus_by_tab(&mut h, "torrent-review-discard");
            let output = h.frame(Vec::new());
            let text = painted_text(&output);
            assert!(!text.contains("secret") && !text.contains("private-token"), "review leaked source: {text}");
            let control = h.control("torrent-review-discard");
            assert!(control.rect.height() >= 44.0);
            assert!(h.ctx.screen_rect().contains_rect(control.rect));
            if dark { h.key(egui::Key::Space); } else { h.click("torrent-review-discard"); }
            h.settle();
            assert!(h.app.bridge.torrent_reviews.pending().is_none());
            assert!(!h.app.torrent.is_open());
            submit(&h, source);
            assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
        }
    }
}

#[test]
fn using_review_opens_source_modal_without_inspection_and_returns_to_search() {
    for dark in [false, true] {
        let mut h = ready(dark, 1100.0, 1000.0, 1.0);
        let source = "https://example.test/not-fetched?token=secret";
        submit(&h, source);
        h.settle();
        h.click("torrent-review-use");
        assert!(h.app.bridge.torrent_reviews.pending().is_none());
        assert_eq!(h.app.dialog(), Some(Dialog::Torrent));
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("torrent-source").id));
        assert!(!h.control("torrent-inspect").enabled);
        let output = h.frame(Vec::new());
        let source_node = accessibility::node(&h, &output, "torrent-source");
        assert_eq!(source_node.value(), Some(source));
        for key in ["settings", "theme", "search", "add"] {
            assert!(!h.control(key).enabled, "torrent modal did not block {key}");
        }
        assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
        h.key(egui::Key::Escape);
        h.settle();
        assert_eq!(h.app.dialog(), None);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("search").id));
        submit(&h, source);
    }
}

#[test]
fn blocked_review_keeps_slot_until_inflight_inspection_acknowledgment() {
    let mut h = ready(false, 1100.0, 1600.0, 1.0);
    h.click("add");
    h.settle();
    h.click("add-tab-torrent");
    h.settle();
    h.click("torrent-consent");
    h.click("torrent-inspect");
    assert!(matches!(h.torrent_commands.try_recv(), Ok(TorrentCommand::Inspect(_, true))));
    h.key(egui::Key::Escape);
    h.settle();
    let source = "https://example.test/review";
    submit(&h, source);
    h.settle();
    assert!(!h.control("torrent-review-use").enabled);
    h.click("torrent-review-use");
    assert_eq!(h.app.bridge.torrent_reviews.pending().unwrap().source, source);
    assert!(!h.app.torrent.is_open());
    assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
    h.torrent_updates.send(TorrentUpdate::Applied).unwrap();
    h.settle();
    assert!(h.control("torrent-review-use").enabled);
    h.click("torrent-review-use");
    assert!(h.app.torrent.is_open());
    assert!(h.app.bridge.torrent_reviews.pending().is_none());
    assert!(h.torrent_commands.try_recv().is_err());
}

#[test]
fn torrent_counts_filters_and_sort_never_join_http_selection_or_bulk() {
    let mut h = ready(false, 1100.0, 1600.0, 1.0);
    h.updates.send(Update::Rows(vec![row(1, DownloadStatus::Paused), row(2, DownloadStatus::Completed), row(3, DownloadStatus::Error)])).unwrap();
    h.torrent_updates.send(TorrentUpdate::Rows(vec![
        torrent_row(1, TorrentStatus::Saved), torrent_row(2, TorrentStatus::Seeding),
        torrent_row(3, TorrentStatus::Error), torrent_row(4, TorrentStatus::Paused),
        torrent_row(5, TorrentStatus::Downloading), torrent_row(6, TorrentStatus::Initializing),
    ])).unwrap();
    h.settle();
    for (filter, count) in [(0, 9), (1, 3), (2, 3), (3, 2), (4, 2), (5, 0)] {
        assert_eq!(h.app.filter_count(filter), Some(count));
    }
    assert_eq!(h.app.filtered_torrents().iter().map(|row| row.id).collect::<Vec<_>>(), vec![6, 5, 4, 3, 2, 1]);
    h.app.sort = 1;
    assert_eq!(h.app.filtered_torrents().iter().map(|row| row.id).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5, 6]);
    h.app.filter = 3;
    assert_eq!(h.app.filtered_torrents().iter().map(|row| row.id).collect::<Vec<_>>(), vec![2]);
    h.app.filter = 0;
    h.app.search = "C:\\QA".into();
    assert!(h.app.filtered_torrents().is_empty(), "torrent filtering searched private folder paths");
    h.app.search.clear();
    h.settle();
    h.click("select-visible");
    assert_eq!(h.app.selected, BTreeSet::from([1, 2, 3]));
    h.click("selected-menu");
    h.settle();
    h.click("selected-start");
    assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1))));
    assert!(matches!(h.commands.try_recv(), Ok(Command::Start(3))));
    assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
    h.click("bulk-action");
    h.click(("bulk-option", "all-start"));
    assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1))));
    assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
    h.click("selected-menu");
    h.settle();
    h.click("selected-remove");
    assert_eq!(h.app.confirm_remove.as_ref().unwrap().items.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>(), vec!["file-1.bin", "file-2.bin", "file-3.bin"]);
}

#[test]
fn torrent_completion_notifies_once() {
    let mut h = ready(false, 1100.0, 1000.0, 1.0);
    let active = torrent_row(1, TorrentStatus::Downloading);
    h.torrent_updates.send(TorrentUpdate::Rows(vec![active])).unwrap();
    h.settle();
    assert!(h.app.notice.is_none());
    h.torrent_updates.send(TorrentUpdate::Rows(vec![torrent_row(1, TorrentStatus::Completed)])).unwrap();
    h.settle();
    assert!(h.app.notice.as_deref().is_some_and(|value| value.contains("Torrent selesai")));
    h.app.notice = None;
    h.torrent_updates.send(TorrentUpdate::Rows(vec![torrent_row(1, TorrentStatus::Completed)])).unwrap();
    h.settle();
    assert!(h.app.notice.is_none());
}

#[test]
fn name_and_size_sort_use_torrent_metadata_and_deterministic_id_ties() {
    let mut h = ready(false, 1100.0, 1000.0, 1.0);
    let mut a = torrent_row(1, TorrentStatus::Saved);
    let mut b = torrent_row(2, TorrentStatus::Saved);
    let mut c = torrent_row(3, TorrentStatus::Saved);
    a.name = "zeta.bin".into(); b.name = "Alpha.bin".into(); c.name = "alpha.bin".into();
    a.total = 10; b.total = 50; c.total = 50;
    h.torrent_updates.send(TorrentUpdate::Rows(vec![c, a, b])).unwrap();
    h.settle();
    for sort in [2, 3] {
        h.app.sort = sort;
        assert_eq!(h.app.filtered_torrents().iter().map(|row| row.id).collect::<Vec<_>>(), vec![2, 3, 1]);
    }
    h.app.search = "ALPHA".into();
    assert_eq!(h.app.filtered_torrents().len(), 2);
}

#[test]
fn torrent_manage_modal_uses_fresh_consent_and_routes_start_pause_only_to_worker() {
    for dark in [false, true] {
        let mut h = ready(dark, 1100.0, 1600.0, 1.0);
        h.updates.send(Update::Rows(vec![row(1, DownloadStatus::Paused)])).unwrap();
        h.torrent_updates.send(TorrentUpdate::Rows(vec![torrent_row(1, TorrentStatus::Paused)])).unwrap();
        h.settle();
        assert_ne!(h.control(("row-select", 1_u64)).id, h.control(("torrent-manage", 1_u64)).id);
        focus_by_tab(&mut h, ("torrent-manage", 1_u64));
        h.key(egui::Key::Enter);
        h.settle();
        assert_eq!(h.app.dialog(), Some(Dialog::Torrent));
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("torrent-consent").id));
        assert!(!h.control(("torrent-start", 1_u64)).enabled);
        let controls = h.ctx.data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdlm-controls"))).unwrap();
        assert!(!controls.contains_key(&egui::Id::new("torrent-source")));
        for _ in 0..24 {
            h.key(egui::Key::Tab);
            h.settle();
            let focused = h.ctx.memory(|memory| memory.focused()).unwrap();
            let response = h.ctx.read_response(focused).unwrap();
            assert_eq!(response.layer_id.order, egui::Order::Foreground);
            assert!(response.enabled());
        }
        focus_by_tab(&mut h, "torrent-consent");
        h.key(egui::Key::Space);
        focus_by_tab(&mut h, ("torrent-start", 1_u64));
        h.key(egui::Key::Enter);
        assert!(matches!(h.torrent_commands.try_recv(), Ok(TorrentCommand::Start(1, true, peers)) if peers.is_empty()));
        h.torrent_updates.send(TorrentUpdate::Rows(vec![torrent_row(1, TorrentStatus::Downloading)])).unwrap();
        h.torrent_updates.send(TorrentUpdate::Applied).unwrap();
        h.settle();
        focus_by_tab(&mut h, ("torrent-pause", 1_u64));
        h.key(egui::Key::Space);
        assert!(matches!(h.torrent_commands.try_recv(), Ok(TorrentCommand::Pause(1))));
        focus_by_tab(&mut h, "torrent-close");
        h.click("torrent-close");
        assert_eq!(h.app.dialog(), None);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control(("torrent-manage", 1_u64)).id));
        assert!(h.app.selected.is_empty());
        assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
    }
}

#[test]
fn startup_saved_row_does_not_show_verified_percent_or_enter_completed_filter() {
    let mut h = ready(false, 1100.0, 1600.0, 1.0);
    let mut saved = torrent_row(1, TorrentStatus::Saved);
    saved.progress = saved.total;
    h.torrent_updates.send(TorrentUpdate::Rows(vec![saved])).unwrap();
    h.settle();
    let text = painted_text(&h.frame(Vec::new()));
    assert!(text.contains("Data lama belum diverifikasi ulang"));
    assert!(!text.contains("100.0%"));
    assert_eq!(h.app.filter_count(3), Some(0));
    h.app.filter = 3;
    assert!(h.app.filtered_torrents().is_empty());
    assert!(h.commands.try_recv().is_err() && h.torrent_commands.try_recv().is_err());
}

#[test]
fn exit_closes_review_before_checkpoint_and_retry_never_reopens_ingress() {
    let mut h = ready(false, 1100.0, 1000.0, 1.0);
    let sender = h.app.bridge.torrent_reviews.sender();
    let request = TorrentReviewRequest { source: "https://example.test/review".into() };
    sender.submit(request.clone()).unwrap();
    assert!(!h.app.prepare_exit());
    assert_eq!(sender.submit(request.clone()).unwrap_err(), ReviewError::Unavailable);
    assert!(matches!(h.torrent_commands.try_recv(), Ok(TorrentCommand::PrepareExit)));
    assert!(h.commands.try_recv().is_err());
    h.settle();
    assert_eq!(h.app.dialog(), Some(Dialog::TorrentExit));
    h.key(egui::Key::Escape);
    assert_eq!(h.app.dialog(), Some(Dialog::TorrentExit));
    h.torrent_updates.send(TorrentUpdate::ExitFailed("disk penuh https://example.test/?token=secret".into())).unwrap();
    h.settle();
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("torrent-retry-exit").id));
    assert!(!painted_text(&h.frame(Vec::new())).contains("secret"));
    h.key(egui::Key::Enter);
    assert!(matches!(h.torrent_commands.try_recv(), Ok(TorrentCommand::PrepareExit)));
    assert!(h.commands.try_recv().is_err());
    assert_eq!(sender.submit(request).unwrap_err(), ReviewError::Unavailable);
    h.torrent_updates.send(TorrentUpdate::ExitReady).unwrap();
    h.frame(Vec::new());
    assert!(matches!(h.commands.try_recv(), Ok(Command::ExitApp)));
    h.settle();
    assert!(h.commands.try_recv().is_err(), "ExitApp was sent more than once");
}
