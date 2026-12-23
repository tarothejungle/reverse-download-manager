use super::*;
use crate::{theme, torrent::PeerCounts};
use egui::{accesskit::{Node, NodeId, Role}, epaint::Shape};
use rdlm_server::torrent_review::{ReviewError, TorrentReviewRequest};

mod real_transfer;

const VIEWPORTS: [(f32, f32, f32); 5] = [
    (1100.0, 1000.0, 1.0), (600.0, 800.0, 1.0), (380.0, 700.0, 1.0),
    (1100.0, 1000.0, 2.0), (600.0, 800.0, 2.0),
];

#[test]
fn real_worker_magnet_cancel_and_exit_clean_up_before_gui_unlocks() {
    use std::{io::Read, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
    for exiting in [false, true] {
        let root = std::env::temp_dir().join(format!("rdlm-panel-magnet-{}-{}",
            std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut h = Harness::new(false, 800.0, 700.0, 1.0);
        h.view.worker = Worker::spawn(root.clone());
        h.view.source = format!("magnet:?xt=urn:btih:0123456789012345678901234567890123456789&tr=http%3A%2F%2F127.0.0.1%3A{port}%2Fannounce");
        h.view.consent = true;
        h.settle();
        h.click("torrent-inspect");
        let deadline = Instant::now() + Duration::from_secs(10);
        let (mut tracker, _) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    h.frame(Vec::new());
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("Tracker connection absent: {error}"),
            }
        };
        tracker.set_nonblocking(false).unwrap();
        tracker.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        assert!(tracker.read(&mut [0; 4096]).unwrap() > 0);
        if exiting {
            assert!(!h.view.prepare_exit());
        } else {
            h.click("torrent-cancel-inspection");
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            h.frame(Vec::new());
            if if exiting { h.view.exit_ready() } else { !h.view.busy } { break; }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!h.view.busy);
        assert_eq!(h.view.exit_ready(), exiting);
        assert!(h.view.files.is_empty() && !h.view.metadata_current);
        assert!(h.view.error.as_deref().unwrap().contains("dibatalkan"));
        assert_eq!(tracker.read(&mut [0; 1]).unwrap(), 0);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        if !exiting {
            h.settle();
            assert!(h.control("torrent-inspect").enabled);
            let source = root.with_extension("torrent");
            std::fs::write(&source, b"d4:infod6:lengthi1e4:name11:fixture.bin12:piece lengthi16384e6:pieces20:00000000000000000000ee").unwrap();
            h.type_into("torrent-source", source.to_str().unwrap());
            assert!(!h.view.consent);
            h.click("torrent-consent");
            h.click("torrent-inspect");
            let deadline = Instant::now() + Duration::from_secs(10);
            while h.view.busy && Instant::now() < deadline {
                h.frame(Vec::new());
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(!h.view.busy && h.view.metadata_current);
            assert_eq!(h.view.files.len(), 1);
            assert_eq!(h.view.files[0].name, "fixture.bin");
            assert!(h.view.error.is_none());
            assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
            std::fs::remove_file(source).unwrap();
        }
        drop(h);
        std::fs::remove_dir(root).unwrap();
    }
}

#[test]
fn inspection_cancel_keeps_admission_closed_until_ack_and_allows_retry() {
    let mut h = Harness::new(false, 800.0, 700.0, 1.0);
    h.view.source = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789".into();
    h.view.consent = true;
    h.settle();
    h.click("torrent-inspect");
    assert!(matches!(h.commands.try_recv(), Ok(Command::Inspect(_, true))));
    h.click("torrent-cancel-inspection");
    assert!(h.view.busy && h.view.inspecting);
    assert!(!h.control("torrent-inspect").enabled);
    h.updates.send(Update::Error("Inspeksi torrent dibatalkan".into())).unwrap();
    h.settle();
    assert!(!h.view.busy && !h.view.inspecting);
    assert!(!h.view.metadata_current);
    h.click("torrent-inspect");
    assert!(matches!(h.commands.try_recv(), Ok(Command::Inspect(_, true))));
    assert!(h.view.busy && h.view.inspecting);
}

#[test]
fn folder_selection_respects_component_boundaries_and_busy_state() {
    let mut h = Harness::new(false, 800.0, 700.0, 1.0);
    h.updates.send(Update::Metadata(vec![
        FileRow { name: "root.bin".into(), size: 1 },
        FileRow { name: "data/a.bin".into(), size: 2 },
        FileRow { name: "data/nested/b.bin".into(), size: 3 },
        FileRow { name: "database/c.bin".into(), size: 4 },
    ])).unwrap();
    h.updates.send(Update::Applied).unwrap();
    h.settle();
    h.click(("torrent-folder-group", "data"));
    assert_eq!(h.view.selected, vec![true, false, false, true]);
    h.click(("torrent-file", 1_usize));
    assert_eq!(h.view.selected, vec![true, true, false, true]);
    h.click(("torrent-folder-group", "data"));
    assert_eq!(h.view.selected, vec![true, true, true, true]);
    h.click(("torrent-folder-group", "data/nested"));
    assert_eq!(h.view.selected, vec![true, true, false, true]);
    h.view.busy = true;
    h.settle();
    assert!(!h.control(("torrent-folder-group", "data")).enabled);
    assert!(!h.control(("torrent-file", 1_usize)).enabled);
    assert!(h.commands.try_recv().is_err());
}

struct Harness {
    view: TorrentView,
    ctx: egui::Context,
    commands: tokio::sync::mpsc::UnboundedReceiver<Command>,
    updates: mpsc::Sender<Update>,
    size: egui::Vec2,
    blocked: bool,
}

#[test]
fn open_folder_uses_selected_torrent_destination() {
    let mut h = Harness::new(false, 1100.0, 1000.0, 1.0);
    h.row(TransferPolicy::default(), true);
    h.settle();
    let folder = h.view.rows[0].folder.clone();
    h.click(("torrent-open-folder", 1_u64));
    assert_eq!(h.view.take_open_folder(), Some(folder));
    assert_eq!(h.view.take_open_folder(), None);
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn open_file_routes_the_selected_completed_torrent_path_to_its_worker() {
    let mut h = Harness::new(false, 1100.0, 1100.0, 1.0);
    h.row(TransferPolicy::default(), true);
    h.settle();
    let mut row = h.view.rows[0].clone();
    row.status = crate::torrent::Status::Completed;
    row.completed_files = vec![PathBuf::from("first.txt"), PathBuf::from("docs/second.txt")].into();
    h.updates.send(Update::Rows(vec![row])).unwrap();
    h.view.open_row(1);
    h.settle();
    h.click(("torrent-open-file", 1_u64));
    assert!(h.commands.try_recv().is_err(), "Choosing a file must be explicit for multi-file torrents");
    h.click(("torrent-file-choice", 1_u64, 1_usize));
    assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(1, path)) if path == PathBuf::from("docs/second.txt")));
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn offline_verification_is_keyboard_accessible_without_consent() {
    use crate::torrent::Status;
    for dark in [false, true] {
        for (width, height, zoom) in VIEWPORTS {
            let mut h = Harness::new(dark, width, height, zoom);
            h.row(TransferPolicy::default(), true);
            let mut row = h.view.rows[0].clone();
            row.status = Status::Saved;
            row.can_pause = false;
            h.updates.send(Update::Rows(vec![row.clone()])).unwrap();
            h.view.open_row(1);
            h.settle();
            let verify = ("torrent-verify-offline", 1_u64);
            let control = h.control(verify);
            assert!(control.enabled);
            for _ in 0..25 {
                if h.ctx.memory(|memory| memory.focused()) == Some(control.id) { break; }
                h.key(egui::Key::Tab, false);
            }
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(control.id));
            h.reveal(verify);
            h.key(egui::Key::Enter, false);
            assert!(matches!(h.commands.try_recv(), Ok(Command::VerifyOffline(1))));
            assert!(!h.view.consent && h.view.verifying_offline);
            assert!(!h.control(verify).enabled);
            assert!(!h.control(("torrent-start", 1_u64)).enabled);
            h.click("torrent-cancel-verification");
            assert!(h.commands.try_recv().is_err());
            h.updates.send(Update::Applied).unwrap();
            h.settle();
            assert!(h.control(verify).enabled);
        }
    }
}

impl Harness {
    fn new(dark: bool, width: f32, height: f32, zoom: f32) -> Self {
        let (worker, commands, updates) = Worker::test_channel();
        let mut view = TorrentView::with_worker(worker);
        view.open();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, dark);
        ctx.set_zoom_factor(zoom);
        Self { view, ctx, commands, updates, size: egui::vec2(width, height), blocked: false }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size / self.ctx.zoom_factor())),
            events, focused: true, ..Default::default()
        };
        theme::filter_input(&self.ctx, &mut input);
        self.ctx.run(input, |ctx| {
            theme::begin_frame(ctx);
            self.view.poll();
            egui::CentralPanel::default().show(ctx, |_| {});
            self.view.show(ctx, self.blocked);
            let mut controls = ctx.data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdlm-controls"))).unwrap();
            for control in controls.values_mut() {
                // TextEdit returns its inner rect. Read the registered target before end_pass swaps frames.
                let response = ctx.read_response(control.id).unwrap();
                control.rect = response.rect;
                control.interact_rect = response.interact_rect;
            }
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("rdlm-controls"), controls));
            theme::finish_frame(ctx);
        })
    }

    fn settle(&mut self) {
        for _ in 0..3 { self.frame(Vec::new()); }
    }

    fn control(&self, key: impl std::hash::Hash) -> theme::Control {
        self.control_id(egui::Id::new(key))
    }

    fn control_id(&self, key: egui::Id) -> theme::Control {
        self.ctx.data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdlm-controls")))
            .unwrap()[&key]
    }

    fn reveal(&mut self, key: impl std::hash::Hash + Copy) -> theme::Control {
        for _ in 0..32 {
            let control = self.control(key);
            if control.interact_rect.is_positive()
                && control.interact_rect.contains_rect(control.rect.shrink(0.5))
                && self.ctx.screen_rect().contains_rect(control.rect)
            {
                return control;
            }
            let window = self.ctx.memory(|memory| memory.area_rect(egui::Id::new(("rdlm-dialog", "torrent")))).unwrap();
            let direction = if control.rect.center().y > window.center().y { -1.0 } else { 1.0 };
            self.frame(vec![egui::Event::PointerMoved(window.center()), egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, direction * 120.0),
                modifiers: egui::Modifiers::NONE,
            }]);
            self.settle();
        }
        panic!("control could not be scrolled into view: {:?}", self.control(key).rect);
    }

    fn click(&mut self, key: impl std::hash::Hash + Copy) {
        let control = self.reveal(key);
        let pos = control.interact_rect.center();
        assert!(self.ctx.screen_rect().contains(pos), "control outside screen: {:?}", control.rect);
        assert!(control.interact_rect.is_positive() && control.interact_rect.contains(pos) && control.rect.contains(pos),
            "control outside scroll viewport: rect={:?}, hit={:?}", control.rect, control.interact_rect);
        self.frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        self.settle();
    }

    fn key(&mut self, key: egui::Key, shift: bool) {
        for pressed in [true, false] {
            self.frame(vec![egui::Event::Key {
                key, physical_key: None, pressed, repeat: false,
                modifiers: egui::Modifiers { shift, ..Default::default() },
            }]);
        }
        self.settle();
    }

    fn type_into(&mut self, key: impl std::hash::Hash + Copy, value: &str) {
        self.click(key);
        let modifiers = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        self.frame(vec![egui::Event::Key {
            key: egui::Key::A, physical_key: None, pressed: true, repeat: false, modifiers,
        }, egui::Event::Text(value.into()), egui::Event::Key {
            key: egui::Key::A, physical_key: None, pressed: false, repeat: false, modifiers,
        }]);
        self.settle();
    }

    fn node<'a>(&self, output: &'a egui::FullOutput, key: impl std::hash::Hash) -> &'a Node {
        let id = NodeId(self.control(key).id.value());
        &output.platform_output.accesskit_update.as_ref().unwrap().nodes.iter()
            .find(|(candidate, _)| *candidate == id).unwrap().1
    }

    fn row(&mut self, policy: TransferPolicy, editable: bool) {
        self.updates.send(Update::Rows(vec![Row {
            id: 1, name: "fixture.bin".into(), folder: PathBuf::from(r"C:\QA\payload"),
            status: if editable { crate::torrent::Status::Paused } else { crate::torrent::Status::Seeding },
            state: if editable { "Paused" } else { "Seeding" }.into(),
            progress: 262144, total: 262144, uploaded: 65536,
            download_speed: "0 B/s".into(), download_bps: 0.0, upload_speed: "32 KiB/s".into(),
            peers: (!editable).then_some(PeerCounts { live: 1, connecting: 2, seen: 3, seeders: 0 }),
            policy, editable, can_pause: true, completed_files: Default::default(),
        }])).unwrap();
        self.settle();
    }
}

fn text(output: &egui::FullOutput) -> String {
    fn collect(shape: &Shape, lines: &mut Vec<String>) {
        match shape {
            Shape::Vec(children) => for child in children { collect(child, lines); },
            Shape::Text(text) => lines.push(text.galley.text().to_owned()),
            _ => {}
        }
    }
    let mut lines = Vec::new();
    for shape in &output.shapes { collect(&shape.shape, &mut lines); }
    lines.join("\n")
}

fn fill_draft(view: &mut TorrentView, name: &str) {
    view.source = format!("https://example.test/{name}?token=fixture");
    view.folder = format!(r"C:\QA\{name} é");
    view.peers = "127.0.0.1:45678, [::1]:45679".into();
    view.files = vec![
        FileRow { name: format!("{name}-keep.bin"), size: 7 },
        FileRow { name: format!("{name}-chosen.bin"), size: 11 },
        FileRow { name: format!("{name}-changed.bin"), size: 13 },
    ];
    view.selected = vec![false, true, false];
    view.new_policy = PolicyDraft { seed: true, download: " 64 ".into(), upload: "32".into() };
    view.consent = true;
    view.metadata_current = true;
}

fn assert_draft(actual: &SavedDraft, expected: &SavedDraft) {
    assert_eq!(actual.source, expected.source);
    assert_eq!(actual.folder, expected.folder);
    assert_eq!(actual.peers, expected.peers);
    assert_eq!(actual.selected, expected.selected);
    assert_eq!(actual.files.iter().map(|file| (&file.name, file.size)).collect::<Vec<_>>(),
        expected.files.iter().map(|file| (&file.name, file.size)).collect::<Vec<_>>());
    assert_eq!(actual.policy.seed, expected.policy.seed);
    assert_eq!(actual.policy.download, expected.policy.download);
    assert_eq!(actual.policy.upload, expected.policy.upload);
}

#[test]
fn use_review_and_repeated_restore_keep_both_drafts_but_never_restore_consent() {
    for dark in [false, true] {
        let mut h = Harness::new(dark, 1100.0, 1600.0, 1.0);
        fill_draft(&mut h.view, "original");
        let original = h.view.draft();
        let (sender, mut inbox) = TorrentReviewInbox::new();
        let source = "https://example.test/incoming?token=fixture";
        sender.submit(TorrentReviewRequest { source: source.into() }).unwrap();
        assert!(h.view.use_review(&mut inbox));
        assert_draft(h.view.saved_draft.as_ref().unwrap(), &original);
        assert_eq!(h.view.source, source);
        assert!(h.view.folder.is_empty() && h.view.peers.is_empty());
        assert!(h.view.files.is_empty() && h.view.selected.is_empty());
        assert!(h.view.new_policy == PolicyDraft::from(TransferPolicy::default()));
        assert!(!h.view.consent && !h.view.metadata_current);
        assert!(inbox.pending().is_none());
        fill_draft(&mut h.view, "incoming");
        h.view.new_policy.seed = false;
        h.view.new_policy.upload = "128".into();
        let incoming = h.view.draft();
        for (active, saved) in [(&original, &incoming), (&incoming, &original)] {
            h.view.consent = true;
            h.view.metadata_current = true;
            h.view.error = Some("Kesalahan draf lain".into());
            h.settle();
            h.click("torrent-restore-draft");
            assert_draft(&h.view.draft(), active);
            assert_draft(h.view.saved_draft.as_ref().unwrap(), saved);
            assert!(!h.view.consent && !h.view.metadata_current);
            assert!(h.view.error.is_none() && h.view.selected_row.is_none());
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("torrent-source").id));
            assert!(!h.control("torrent-add").enabled);
            assert!(h.commands.try_recv().is_err());
        }
    }
}

#[test]
fn restored_draft_requires_reinspection_and_matches_selection_by_name_and_size() {
    let mut h = Harness::new(false, 1100.0, 1600.0, 1.0);
    fill_draft(&mut h.view, "original");
    let original = h.view.draft();
    let (sender, mut inbox) = TorrentReviewInbox::new();
    sender.submit(TorrentReviewRequest { source: "https://example.test/incoming".into() }).unwrap();
    assert!(h.view.use_review(&mut inbox));
    h.settle();
    h.click("torrent-restore-draft");
    h.click("torrent-consent");
    assert!(!h.control("torrent-add").enabled);
    h.click("torrent-add");
    assert!(h.commands.try_recv().is_err());
    h.click("torrent-inspect");
    assert!(matches!(h.commands.try_recv(), Ok(Command::Inspect(source, true)) if source == original.source));
    h.updates.send(Update::Metadata(vec![
        original.files[1].clone(), original.files[0].clone(),
        FileRow { name: original.files[2].name.clone(), size: original.files[2].size + 1 },
        FileRow { name: "new-file.bin".into(), size: 17 },
    ])).unwrap();
    h.frame(Vec::new());
    assert_eq!(h.view.selected, vec![true, false, true, true]);
    assert!(h.view.metadata_current && h.view.busy);
    assert!(!h.control("torrent-add").enabled);
    h.updates.send(Update::Rows(Vec::new())).unwrap();
    h.updates.send(Update::Applied).unwrap();
    h.settle();
    h.click("torrent-add");
    assert!(matches!(h.commands.try_recv(), Ok(Command::Add { folder, files, consent: true, policy })
        if folder == PathBuf::from(&original.folder) && files == vec![0, 2, 3]
        && policy == original.policy.parse().unwrap()));
    h.updates.send(Update::Added).unwrap();
    h.frame(Vec::new());
    assert!(h.view.files.is_empty() && h.view.selected.is_empty() && !h.view.metadata_current);
    assert!(h.view.busy, "Added must not release admission before the snapshot acknowledgment");
}

#[test]
fn full_saved_draft_slot_keeps_review_until_an_explicit_discard() {
    let mut h = Harness::new(false, 1100.0, 1600.0, 1.0);
    fill_draft(&mut h.view, "original");
    let original = h.view.draft();
    let (sender, mut inbox) = TorrentReviewInbox::new();
    sender.submit(TorrentReviewRequest { source: "https://example.test/incoming".into() }).unwrap();
    assert!(h.view.use_review(&mut inbox));
    let incoming = h.view.draft();
    let next = TorrentReviewRequest { source: "https://example.test/next".into() };
    sender.submit(next.clone()).unwrap();
    assert!(!h.view.use_review(&mut inbox));
    assert_eq!(inbox.pending(), Some(next.clone()));
    assert_draft(&h.view.draft(), &incoming);
    assert_draft(h.view.saved_draft.as_ref().unwrap(), &original);
    assert!(matches!(sender.submit(next.clone()), Err(ReviewError::InboxFull)));
    h.settle();
    h.click("torrent-restore-draft");
    assert!(!h.view.use_review(&mut inbox));
    assert_eq!(inbox.pending(), Some(next.clone()));
    assert_draft(&h.view.draft(), &original);
    assert_draft(h.view.saved_draft.as_ref().unwrap(), &incoming);
    h.click("torrent-discard-draft");
    assert!(h.view.saved_draft.is_none());
    assert_draft(&h.view.draft(), &original);
    assert_eq!(inbox.pending(), Some(next.clone()));
    assert!(h.commands.try_recv().is_err());
    assert!(h.view.use_review(&mut inbox));
    assert_eq!(h.view.source, next.source);
    assert_draft(h.view.saved_draft.as_ref().unwrap(), &original);
    assert!(!h.view.consent && !h.view.metadata_current);
    sender.submit(TorrentReviewRequest { source: "https://example.test/later".into() }).unwrap();
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn busy_picker_stopped_worker_and_exit_block_review_before_taking_the_slot() {
    for blocker in ["busy", "picker", "stopped", "exit"] {
        let mut h = Harness::new(false, 1100.0, 1600.0, 1.0);
        fill_draft(&mut h.view, "original");
        let original = h.view.draft();
        let (sender, mut inbox) = TorrentReviewInbox::new();
        let request = TorrentReviewRequest { source: "https://example.test/incoming".into() };
        sender.submit(request.clone()).unwrap();
        let (picker_sender, result) = mpsc::channel();
        match blocker {
            "busy" => h.view.busy = true,
            "picker" => h.view.picker = Some(Picker { kind: PickerKind::Source, result }),
            "stopped" => h.commands.close(),
            "exit" => h.view.exiting = true,
            _ => unreachable!(),
        }
        assert!(h.view.review_block_reason().is_some(), "{blocker}");
        assert!(!h.view.use_review(&mut inbox), "{blocker}");
        assert_eq!(inbox.pending(), Some(request));
        assert_draft(&h.view.draft(), &original);
        assert!(h.view.saved_draft.is_none() && h.view.consent && h.view.metadata_current);
        assert!(h.commands.try_recv().is_err());
        drop(picker_sender);
        if blocker == "picker" {
            h.view.poll();
            assert!(h.view.picker.is_none());
            assert_draft(&h.view.draft(), &original);
            assert!(inbox.pending().is_some());
            assert!(h.view.use_review(&mut inbox));
            assert!(h.commands.try_recv().is_err());
        }
    }
}

#[test]
fn protected_draft_controls_cannot_discard_or_swap_during_an_operation_or_picker() {
    for picker in [false, true] {
        let mut h = Harness::new(false, 1100.0, 1600.0, 1.0);
        fill_draft(&mut h.view, "original");
        let saved = h.view.draft();
        h.view.saved_draft = Some(h.view.draft());
        fill_draft(&mut h.view, "incoming");
        let active = h.view.draft();
        let (_sender, result) = mpsc::channel();
        if picker { h.view.picker = Some(Picker { kind: PickerKind::Folder, result }); }
        else { h.view.busy = true; }
        h.settle();
        for key in ["torrent-restore-draft", "torrent-discard-draft"] {
            assert!(!h.control(key).enabled);
            h.click(key);
            assert_draft(&h.view.draft(), &active);
            assert_draft(h.view.saved_draft.as_ref().unwrap(), &saved);
        }
        h.view.restore_draft();
        assert_draft(&h.view.draft(), &active);
        assert_draft(h.view.saved_draft.as_ref().unwrap(), &saved);
        assert!(h.commands.try_recv().is_err());
    }
}

#[test]
fn speed_draft_accepts_only_bounded_whole_kib_with_zero_unlimited() {
    for value in ["0", "16", "64", "4194303", " 32 "] {
        let draft = PolicyDraft { seed: true, download: value.into(), upload: value.into() };
        let policy = draft.parse().unwrap();
        let expected = NonZeroU32::new(value.trim().parse::<u32>().unwrap() * 1024);
        assert_eq!(policy.download_bps, expected);
        assert_eq!(policy.upload_bps, expected);
        assert!(policy.seed_after_complete);
    }
    for value in ["", " ", "1", "15", "16.0", "-16", "+16", "1,024", "1 024", "１６", "4194304", "4294967296", "00000000000"] {
        let draft = PolicyDraft { seed: false, download: value.into(), upload: "0".into() };
        assert!(draft.parse().is_err(), "accepted invalid rate {value:?}");
    }
}

#[test]
fn initial_tab_skips_torrent_window_container() {
    let mut h = Harness::new(false, 1100.0, 1000.0, 1.0);
    h.settle();
    h.key(egui::Key::Tab, false);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("add-tab-http").id));
    h.key(egui::Key::Tab, false);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("add-tab-torrent").id));
    h.key(egui::Key::Tab, false);
    let focused = h.ctx.memory(|memory| memory.focused());
    assert_ne!(focused, Some(h.control(("dialog", "torrent")).id), "Window container received control focus");
    assert_eq!(focused, Some(h.control("torrent-consent").id));
}

#[test]
fn seeding_checkbox_requires_consent_and_can_be_disabled_without_it() {
    let mut h = Harness::new(false, 1100.0, 1600.0, 1.0);
    h.row(TransferPolicy::default(), true);
    assert!(!h.control(("torrent-seed", Some(1_u64))).enabled);
    h.click("torrent-consent");
    h.click(("torrent-seed", Some(1_u64)));
    assert!(h.view.policy_drafts[&1].seed);
    assert!(h.commands.try_recv().is_err());
    assert!(!h.control(("torrent-start", 1_u64)).enabled);
    h.click("torrent-consent");
    assert!(h.control(("torrent-seed", Some(1_u64))).enabled);
    assert!(!h.control(("torrent-configure", 1_u64)).enabled);
    h.click(("torrent-configure", 1_u64));
    assert!(h.commands.try_recv().is_err());
    h.click(("torrent-seed", Some(1_u64)));
    assert!(!h.view.policy_drafts[&1].seed);
    h.view.policy_drafts.get_mut(&1).unwrap().upload = "32".into();
    h.settle();
    h.click(("torrent-configure", 1_u64));
    assert!(matches!(h.commands.try_recv(), Ok(Command::Configure { id: 1, consent: false, policy })
        if !policy.seed_after_complete && policy.upload_bps == NonZeroU32::new(32768)));
}

#[test]
fn unsaved_invalid_or_failed_policy_draft_blocks_start_and_survives_updates() {
    let mut h = Harness::new(false, 1100.0, 1600.0, 1.0);
    h.row(TransferPolicy::default(), true);
    h.click("torrent-consent");
    h.view.policy_drafts.get_mut(&1).unwrap().download = "15".into();
    h.settle();
    h.click(("torrent-configure", 1_u64));
    assert!(h.view.error.as_ref().unwrap().contains("16 KiB/s"));
    assert!(!h.view.busy);
    assert!(h.commands.try_recv().is_err());
    assert!(!h.control(("torrent-start", 1_u64)).enabled);
    h.view.policy_drafts.get_mut(&1).unwrap().download = "32".into();
    h.settle();
    h.click(("torrent-configure", 1_u64));
    assert!(matches!(h.commands.try_recv(), Ok(Command::Configure { id: 1, consent: true, .. })));
    assert!(h.view.busy);
    h.updates.send(Update::Error("Publikasi checkpoint gagal".into())).unwrap();
    h.row(TransferPolicy::default(), true);
    assert_eq!(h.view.policy_drafts[&1].download, "32");
    assert_eq!(h.view.rows[0].policy, TransferPolicy::default());
    assert!(h.view.error.as_ref().unwrap().contains("Publikasi"));
    assert!(!h.control(("torrent-start", 1_u64)).enabled);
    h.click(("torrent-configure", 1_u64));
    let policy = h.view.policy_drafts[&1].parse().unwrap();
    h.updates.send(Update::Configured(1, policy)).unwrap();
    h.row(policy, true);
    h.updates.send(Update::Applied).unwrap();
    h.settle();
    assert!(h.control(("torrent-start", 1_u64)).enabled);
    assert!(!h.control(("torrent-configure", 1_u64)).enabled);
    assert!(text(&h.frame(Vec::new())).contains("Pengaturan tersimpan"));
    h.view.policy_drafts.get_mut(&1).unwrap().upload = "64".into();
    let output = h.frame(Vec::new());
    assert!(!text(&output).contains("Pengaturan tersimpan"));
}

#[test]
fn new_torrent_validation_and_add_send_selected_files_and_exact_policy() {
    let mut h = Harness::new(true, 1100.0, 1600.0, 1.0);
    h.updates.send(Update::Metadata(vec![FileRow { name: "fixture.bin".into(), size: 262144 }])).unwrap();
    h.settle();
    assert!(!h.control("torrent-add").enabled);
    h.click("torrent-consent");
    h.view.folder = r"C:\QA\payload".into();
    h.view.new_policy.upload = "1".into();
    h.settle();
    h.click("torrent-add");
    assert!(h.view.error.as_ref().unwrap().contains("16 KiB/s"));
    assert!(h.commands.try_recv().is_err());
    h.view.new_policy.upload = "32".into();
    h.view.new_policy.download = "64".into();
    h.settle();
    h.click(("torrent-seed", None::<u64>));
    h.click("torrent-add");
    assert!(matches!(h.commands.try_recv(), Ok(Command::Add { folder, files, consent: true, policy })
        if folder == PathBuf::from(r"C:\QA\payload") && files == vec![0] && policy.seed_after_complete
        && policy.upload_bps == NonZeroU32::new(32768) && policy.download_bps == NonZeroU32::new(65536)));
    assert!(h.view.busy);
    assert!(!h.control("torrent-add").enabled);
}

#[test]
fn active_peer_stats_and_disabled_policy_controls_match_engine_row() {
    let mut h = Harness::new(true, 1100.0, 1600.0, 1.0);
    h.view.consent = true;
    h.row(TransferPolicy { seed_after_complete: true, ..Default::default() }, false);
    for kind in ["download", "upload"] {
        assert!(!h.control(("torrent-limit", Some(1_u64), kind)).enabled);
    }
    assert!(!h.control(("torrent-seed", Some(1_u64))).enabled);
    assert!(!h.control(("torrent-start", 1_u64)).enabled);
    assert!(h.control(("torrent-pause", 1_u64)).enabled);
    h.reveal(("torrent-seed", Some(1_u64)));
    let output = h.frame(Vec::new());
    let content = text(&output);
    assert!(content.contains("Peer sesi: 1 aktif | 2 menghubungkan | 3 dikenali | 0 seeder aktif"), "painted content: {content}");
    assert!(content.contains("Seeding"));
    h.click(("torrent-pause", 1_u64));
    assert!(matches!(h.commands.try_recv(), Ok(Command::Pause(1))));
}

#[tokio::test]
async fn acknowledged_start_cannot_unlock_policy_from_a_previous_paused_row() -> anyhow::Result<()> {
    let root = std::env::temp_dir().join(format!("rdlm-torrent-view-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()));
    let payload = root.join("payload");
    let records = root.join("records");
    let journal = records.join("1");
    std::fs::create_dir_all(&payload)?;
    std::fs::create_dir_all(&journal)?;
    let policy = TransferPolicy { seed_after_complete: true, ..Default::default() };
    let backend = rdlm_torrent::TorrentBackend::open(payload.clone(), true).await?;
    let handle = backend.add_with_policy(
        b"d4:infod6:lengthi1e4:name11:fixture.bin12:piece lengthi16384e6:pieces20:00000000000000000000ee".to_vec(),
        payload.clone(), vec![0], policy,
    ).await?;
    backend.save_checkpoint(&handle, &journal).await?;
    std::fs::write(journal.join("record.json"), serde_json::to_vec(&serde_json::json!({
        "version": 1, "folder": payload,
    }))?)?;
    backend.stop().await;
    drop(handle);
    drop(backend);

    let mut h = Harness::new(false, 1100.0, 1000.0, 1.0);
    h.view.consent = true;
    let mut worker = Worker::spawn(records);
    // Relay each real worker message into a separate frame to expose the acknowledgment boundary.
    std::mem::swap(&mut worker.updates, &mut h.view.worker.updates);
    let relay = std::mem::replace(&mut h.view.worker, worker);
    let result = (|| -> anyhow::Result<()> {
        let initial = relay.updates.recv_timeout(std::time::Duration::from_secs(5))?;
        anyhow::ensure!(matches!(&initial, Update::Rows(rows) if rows.len() == 1 && rows[0].editable));
        h.updates.send(initial)?;
        h.settle();
        h.click(("torrent-start", 1_u64));
        for _ in 0..10 {
            let update = relay.updates.recv_timeout(std::time::Duration::from_secs(5))?;
            let acknowledged = matches!(&update, Update::Applied);
            h.updates.send(update)?;
            let output = h.frame(Vec::new());
            anyhow::ensure!(h.view.error.is_none(), "Worker Start failed: {:?}", h.view.error);
            for key in [
                egui::Id::new(("torrent-seed", Some(1_u64))),
                egui::Id::new(("torrent-limit", Some(1_u64), "download")),
                egui::Id::new(("torrent-limit", Some(1_u64), "upload")),
                egui::Id::new(("torrent-configure", 1_u64)),
                egui::Id::new(("torrent-start", 1_u64)),
            ] {
                anyhow::ensure!(!h.control_id(key).enabled,
                    "Start acknowledgment unlocked stale paused controls: {key:?}");
                let node_id = NodeId(h.control_id(key).id.value());
                let node = &output.platform_output.accesskit_update.as_ref().unwrap().nodes.iter()
                    .find(|(candidate, _)| *candidate == node_id).unwrap().1;
                anyhow::ensure!(node.is_disabled(), "Start acknowledgment unlocked stale accessible controls: {key:?}");
            }
            if acknowledged {
                anyhow::ensure!(!h.view.busy && h.view.rows[0].state == "Live");
                anyhow::ensure!(h.control(("torrent-pause", 1_u64)).enabled);
                return Ok(());
            }
        }
        anyhow::bail!("Worker did not acknowledge Start");
    })();
    drop(h);
    drop(relay);
    std::fs::remove_dir_all(root)?;
    result
}

#[test]
fn intermediate_operation_updates_keep_command_admission_closed_until_acknowledgment() {
    let mut h = Harness::new(false, 1100.0, 1600.0, 1.0);
    h.view.consent = true;
    h.view.folder = r"C:\QA\payload".into();
    h.row(TransferPolicy::default(), true);
    h.click("torrent-inspect");
    assert!(matches!(h.commands.try_recv(), Ok(Command::Inspect(_, true))));
    h.updates.send(Update::Metadata(vec![FileRow { name: "fixture.bin".into(), size: 1 }])).unwrap();
    h.frame(Vec::new());
    assert!(h.view.busy, "Metadata released command admission before the operation acknowledgment");
    assert!(!h.control("torrent-add").enabled);
    h.row(TransferPolicy::default(), true);
    h.updates.send(Update::Applied).unwrap();
    h.settle();
    h.click("torrent-add");
    assert!(matches!(h.commands.try_recv(), Ok(Command::Add { .. })));
    h.updates.send(Update::Added).unwrap();
    h.frame(Vec::new());
    assert!(h.view.busy, "Added released command admission before the operation acknowledgment");
    assert!(!h.control(("torrent-start", 1_u64)).enabled);
    h.row(TransferPolicy::default(), true);
    h.updates.send(Update::Applied).unwrap();
    h.settle();
    h.view.policy_drafts.get_mut(&1).unwrap().upload = "32".into();
    h.settle();
    h.click(("torrent-configure", 1_u64));
    assert!(matches!(h.commands.try_recv(), Ok(Command::Configure { .. })));
    let policy = h.view.policy_drafts[&1].parse().unwrap();
    h.updates.send(Update::Configured(1, policy)).unwrap();
    h.frame(Vec::new());
    assert!(h.view.busy, "Configured released command admission before the operation acknowledgment");
    assert!(!h.control(("torrent-start", 1_u64)).enabled);
    h.row(policy, true);
    h.updates.send(Update::Applied).unwrap();
    h.settle();
    assert!(!h.view.busy && h.control(("torrent-start", 1_u64)).enabled);
}

#[test]
fn folder_keyboard_input_keeps_focus_when_inspection_acknowledgment_removes_busy_label() {
    for dark in [false, true] {
        for (width, height, zoom) in VIEWPORTS {
            let mut h = Harness::new(dark, width, height, zoom);
            h.view.consent = true;
            h.settle();
            h.click("torrent-inspect");
            assert!(matches!(h.commands.try_recv(), Ok(Command::Inspect(_, true))));
            h.updates.send(Update::Metadata(vec![FileRow { name: "fixture.bin".into(), size: 262144 }])).unwrap();
            h.settle();
            for _ in 0..16 {
                if h.ctx.memory(|memory| memory.focused()) == Some(h.control("torrent-folder").id) { break; }
                h.key(egui::Key::Tab, false);
            }
            let folder = h.control("torrent-folder");
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(folder.id));
            assert!(h.ctx.screen_rect().contains_rect(folder.rect));
            h.frame(vec![egui::Event::Text(r"C:\QA\pay".into())]);
            assert_eq!(h.view.folder, r"C:\QA\pay");
            h.updates.send(Update::Rows(Vec::new())).unwrap();
            h.updates.send(Update::Applied).unwrap();
            let output = h.frame(Vec::new());
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("torrent-folder").id),
                "Removing the busy label changed the focused folder widget identity");
            assert_eq!(output.platform_output.accesskit_update.as_ref().unwrap().focus, NodeId(folder.id.value()));
            h.frame(vec![egui::Event::Text("load".into())]);
            assert_eq!(h.view.folder, r"C:\QA\payload");
        }
    }
}

#[test]
fn starting_seeding_updates_accessible_policy_locks_in_scrolled_windows() {
    for dark in [false, true] {
        for (width, height, zoom) in VIEWPORTS {
            let mut h = Harness::new(dark, width, height, zoom);
            h.view.consent = true;
            let policy = TransferPolicy { seed_after_complete: true, ..Default::default() };
            h.row(policy, true);
            h.click(("torrent-start", 1_u64));
            assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1, true, _))));
            h.row(policy, false);
            h.updates.send(Update::Applied).unwrap();
            let output = h.frame(Vec::new());
            for key in [
                egui::Id::new(("torrent-seed", Some(1_u64))),
                egui::Id::new(("torrent-limit", Some(1_u64), "download")),
                egui::Id::new(("torrent-limit", Some(1_u64), "upload")),
                egui::Id::new(("torrent-configure", 1_u64)),
                egui::Id::new(("torrent-start", 1_u64)),
            ] {
                assert!(!h.control_id(key).enabled);
                let node_id = NodeId(h.control_id(key).id.value());
                let node = &output.platform_output.accesskit_update.as_ref().unwrap().nodes.iter()
                    .find(|(candidate, _)| *candidate == node_id).unwrap().1;
                assert!(node.is_disabled(), "accessible lock missing: {key:?}, dark={dark}, width={width}, zoom={zoom}");
            }
            assert!(h.control(("torrent-pause", 1_u64)).enabled);
        }
    }
}

#[test]
fn policy_controls_have_accessible_roles_names_and_busy_disabled_state() {
    let mut h = Harness::new(false, 1100.0, 1600.0, 1.0);
    h.view.consent = true;
    h.row(TransferPolicy::default(), true);
    let output = h.frame(Vec::new());
    let checkbox = h.node(&output, ("torrent-seed", Some(1_u64)));
    assert_eq!(checkbox.role(), Role::CheckBox);
    assert_eq!(checkbox.name(), Some("Lanjutkan seeding setelah selesai (torrent 1)"));
    for kind in ["download", "upload"] {
        let edit = h.node(&output, ("torrent-limit", Some(1_u64), kind));
        assert_eq!(edit.role(), Role::TextInput);
        assert!(!edit.labelled_by().is_empty());
        assert_eq!(edit.value(), Some("0"));
    }
    h.view.busy = true;
    h.settle();
    for kind in ["download", "upload"] {
        assert!(!h.control(("torrent-limit", Some(1_u64), kind)).enabled);
    }
    assert!(!h.control(("torrent-seed", Some(1_u64))).enabled);
    assert!(!h.control(("torrent-start", 1_u64)).enabled);
    assert!(!h.control(("torrent-pause", 1_u64)).enabled);
    assert!(text(&h.frame(Vec::new())).contains("Memproses torrent"));
}

#[test]
fn torrent_controls_reflow_and_keyboard_scroll_in_both_themes_and_zoom() {
    for dark in [false, true] {
        for (width, height, zoom) in VIEWPORTS {
            let mut h = Harness::new(dark, width, height, zoom);
            h.view.consent = true;
            h.row(TransferPolicy::default(), true);
            let output = h.frame(Vec::new());
            assert_eq!(output.pixels_per_point, zoom);
            assert_eq!(h.ctx.screen_rect().size(), egui::vec2(width / zoom, height / zoom));
            let keys = [
                egui::Id::new("torrent-consent"), egui::Id::new("torrent-source"),
                egui::Id::new("torrent-pick-source"), egui::Id::new("torrent-inspect"),
                egui::Id::new("torrent-peers"), egui::Id::new(("torrent-seed", Some(1_u64))),
                egui::Id::new(("torrent-limit", Some(1_u64), "download")),
                egui::Id::new(("torrent-limit", Some(1_u64), "upload")),
                egui::Id::new(("torrent-open-folder", 1_u64)),
                egui::Id::new(("torrent-start", 1_u64)), egui::Id::new(("torrent-pause", 1_u64)),
            ];
            for key in keys {
                let control = h.control_id(key);
                assert!(control.enabled);
                assert!(control.rect.height() >= 34.0,
                    "torrent target too small: {key:?}, dark={dark}, width={width}, zoom={zoom}, rect={:?}", control.rect);
                assert!(control.rect.left() >= -0.5 && control.rect.right() <= h.ctx.screen_rect().right() + 0.5,
                    "horizontal overflow: {key:?}, dark={dark}, width={width}, zoom={zoom}, rect={:?}", control.rect);
            }
            let consent = h.control("torrent-consent").id;
            h.ctx.memory_mut(|memory| memory.surrender_focus(consent));
            for tab in ["add-tab-http", "add-tab-torrent"] {
                h.key(egui::Key::Tab, false);
                assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control(tab).id));
            }
            for key in keys {
                h.key(egui::Key::Tab, false);
                let control = h.control_id(key);
                assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(control.id), "tab order {key:?}");
                assert!(control.interact_rect.contains_rect(control.rect.shrink(0.5)),
                    "focused control clipped: dark={dark}, width={width}, zoom={zoom}, rect={:?}, hit={:?}", control.rect, control.interact_rect);
            }
            h.key(egui::Key::Tab, true);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control(("torrent-start", 1_u64)).id));
            h.key(egui::Key::Escape, false);
            assert!(!h.view.open);
            assert!(h.commands.try_recv().is_err());
        }
    }
}

#[test]
fn first_file_focus_survives_short_initial_window() {
    let mut h = Harness::new(false, 1100.0, 1000.0, 1.0);
    h.view.consent = true;
    h.updates.send(Update::Metadata(vec![
        FileRow { name: "first.bin".into(), size: 1 },
        FileRow { name: "second.bin".into(), size: 1 },
    ])).unwrap();
    h.settle();
    for _ in 0..7 { h.key(egui::Key::Tab, false); }
    let control = h.control(("torrent-file", 0_usize));
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(control.id));
    assert!(control.interact_rect.contains_rect(control.rect.shrink(0.5)),
        "first file focus clipped: rect={:?}, hit={:?}", control.rect, control.interact_rect);
}

#[test]
fn metadata_form_keyboard_validation_selection_and_add_work_across_viewports() {
    for dark in [false, true] {
        for (width, height, zoom) in VIEWPORTS {
            let mut h = Harness::new(dark, width, height, zoom);
            h.updates.send(Update::Metadata(vec![
                FileRow { name: "fixture.bin".into(), size: 262144 },
                FileRow { name: format!("nested/{}.bin", "long-file-name-".repeat(8)), size: 98307 },
            ])).unwrap();
            h.settle();
            assert!(!h.control("torrent-add").enabled);
            assert!(!h.control(("torrent-seed", None::<u64>)).enabled);
            h.key(egui::Key::Tab, false);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("add-tab-http").id));
            h.key(egui::Key::Tab, false);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("add-tab-torrent").id));
            h.key(egui::Key::Tab, false);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("torrent-consent").id));
            h.key(egui::Key::Space, false);
            assert!(h.view.consent);
            let keys = [
                egui::Id::new("torrent-source"), egui::Id::new("torrent-pick-source"),
                egui::Id::new("torrent-inspect"), egui::Id::new(("torrent-folder-group", "nested")),
                egui::Id::new(("torrent-file", 0_usize)),
                egui::Id::new(("torrent-file", 1_usize)), egui::Id::new("torrent-folder"),
                egui::Id::new("torrent-pick-folder"), egui::Id::new(("torrent-seed", None::<u64>)),
                egui::Id::new(("torrent-limit", None::<u64>, "download")),
                egui::Id::new(("torrent-limit", None::<u64>, "upload")),
                egui::Id::new("torrent-add"), egui::Id::new("torrent-peers"),
            ];
            for key in keys {
                h.key(egui::Key::Tab, false);
                let control = h.control_id(key);
                assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(control.id), "metadata tab order {key:?}, width={width}, zoom={zoom}");
                assert!(h.ctx.screen_rect().contains_rect(control.rect));
                assert!(control.rect.height() >= 34.0,
                    "metadata target too small: {key:?}, dark={dark}, width={width}, zoom={zoom}, rect={:?}", control.rect);
                assert!(control.interact_rect.contains_rect(control.rect.shrink(0.5)),
                    "metadata focus clipped: {key:?}, width={width}, zoom={zoom}, rect={:?}, hit={:?}", control.rect, control.interact_rect);
            }
            h.click(("torrent-file", 1_usize));
            assert_eq!(h.view.selected, vec![true, false]);
            h.type_into("torrent-folder", r"C:\QA\payload");
            assert_eq!(h.view.folder, r"C:\QA\payload");
            h.click(("torrent-seed", None::<u64>));
            assert!(h.view.new_policy.seed);
            h.type_into(("torrent-limit", None::<u64>, "download"), "15");
            assert_eq!(h.view.new_policy.download, "15");
            h.click("torrent-add");
            assert!(h.view.error.as_ref().unwrap().contains("16 KiB/s"));
            assert!(h.commands.try_recv().is_err());
            h.type_into(("torrent-limit", None::<u64>, "download"), "64");
            h.type_into(("torrent-limit", None::<u64>, "upload"), "32");
            assert_eq!(h.view.new_policy.download, "64");
            assert_eq!(h.view.new_policy.upload, "32");
            h.key(egui::Key::Tab, false);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("torrent-add").id));
            h.key(egui::Key::Enter, false);
            assert!(matches!(h.commands.try_recv(), Ok(Command::Add { folder, files, consent: true, policy })
                if folder == PathBuf::from(r"C:\QA\payload") && files == vec![0] && policy.seed_after_complete
                && policy.download_bps == NonZeroU32::new(65536) && policy.upload_bps == NonZeroU32::new(32768)));
            assert!(h.view.busy && !h.control("torrent-add").enabled);
            h.updates.send(Update::Error("Publikasi checkpoint gagal".into())).unwrap();
            h.settle();
            assert!(!h.view.busy);
            assert_eq!(h.view.selected, vec![true, false]);
            assert_eq!(h.view.new_policy.download, "64");
            assert!(h.view.error.as_ref().unwrap().contains("Publikasi"));
        }
    }
}

#[test]
fn peer_validation_and_keyboard_start_pause_never_apply_unsaved_or_blocked_policy() {
    for dark in [false, true] {
        let mut h = Harness::new(dark, 600.0, 800.0, 2.0);
        h.row(TransferPolicy::default(), true);
        h.click("torrent-consent");
        h.type_into("torrent-peers", "not-an-address");
        h.click(("torrent-start", 1_u64));
        assert!(h.view.error.as_ref().unwrap().contains("Alamat peer"));
        assert!(!h.view.busy && h.commands.try_recv().is_err());
        h.type_into("torrent-peers", "127.0.0.1:45678, [::1]:45679");
        h.type_into(("torrent-limit", Some(1_u64), "download"), "32");
        assert!(!h.control(("torrent-start", 1_u64)).enabled);
        h.click(("torrent-start", 1_u64));
        assert!(h.commands.try_recv().is_err());
        h.click(("torrent-configure", 1_u64));
        let policy = h.view.policy_drafts[&1].parse().unwrap();
        assert!(matches!(h.commands.try_recv(), Ok(Command::Configure { id: 1, consent: true, policy: saved }) if saved == policy));
        h.updates.send(Update::Configured(1, policy)).unwrap();
        h.row(policy, true);
        h.updates.send(Update::Applied).unwrap();
        h.settle();
        h.reveal(("torrent-start", 1_u64));
        let start = h.control(("torrent-start", 1_u64)).id;
        h.ctx.memory_mut(|memory| memory.request_focus(start));
        h.key(egui::Key::Enter, false);
        assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1, true, peers))
            if peers == vec!["127.0.0.1:45678".parse().unwrap(), "[::1]:45679".parse().unwrap()]));
        h.row(policy, false);
        h.updates.send(Update::Applied).unwrap();
        h.settle();
        for kind in ["download", "upload"] {
            assert!(!h.control(("torrent-limit", Some(1_u64), kind)).enabled);
        }
        h.reveal(("torrent-pause", 1_u64));
        let pause = h.control(("torrent-pause", 1_u64)).id;
        h.ctx.memory_mut(|memory| memory.request_focus(pause));
        h.key(egui::Key::Space, false);
        assert!(matches!(h.commands.try_recv(), Ok(Command::Pause(1))));
        h.row(policy, true);
        h.updates.send(Update::Applied).unwrap();
        h.blocked = true;
        h.settle();
        for key in ["torrent-consent", "torrent-source", "torrent-inspect", "torrent-peers"] {
            assert!(!h.control(key).enabled);
        }
        for key in ["torrent-start", "torrent-pause", "torrent-configure"] {
            assert!(!h.control((key, 1_u64)).enabled);
        }
        h.click(("torrent-start", 1_u64));
        h.click(("torrent-pause", 1_u64));
        assert!(h.commands.try_recv().is_err());
    }
}

#[test]
fn stopped_worker_keeps_unsaved_policy_and_reports_restart_instead_of_success() {
    let mut h = Harness::new(false, 1100.0, 1000.0, 1.0);
    h.row(TransferPolicy::default(), true);
    h.view.policy_drafts.get_mut(&1).unwrap().upload = "32".into();
    h.settle();
    h.commands.close();
    h.click(("torrent-configure", 1_u64));
    assert!(!h.view.busy);
    assert!(h.view.error.as_ref().unwrap().contains("Buka ulang RDM"));
    assert_eq!(h.view.policy_drafts[&1].upload, "32");
    assert_eq!(h.view.rows[0].policy, TransferPolicy::default());
    assert!(h.view.saved_policy.is_none());
    assert!(!h.control(("torrent-start", 1_u64)).enabled);
}
