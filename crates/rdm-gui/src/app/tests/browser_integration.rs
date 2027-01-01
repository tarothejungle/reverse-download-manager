use super::*;
use crate::browser::{Browser, Operation, Outcome, Status};

fn statuses() -> Vec<Status> {
    Browser::ALL.iter().map(|browser| Status {
        browser: *browser,
        executable: Some(PathBuf::from(format!(r"C:\rdm-qa\{}.exe", browser.key()))),
        ready: true,
        native_supported: browser.native_supported(),
        reason: "Toko QA tersedia. Bukan listing produksi.".into(),
    }).collect()
}

fn ready_page() -> Harness {
    let mut h = Harness::new();
    h.app.browser.statuses = Some(statuses());
    h.settle();
    h.click("browser");
    h
}

fn next_request(h: &mut Harness, expected: Operation) -> u64 {
    let Command::BrowserIntegration { request, operation } = h.commands.try_recv().unwrap() else { panic!("unexpected command") };
    assert_eq!(operation, expected);
    request
}

#[test]
fn opening_and_returning_during_detection_keeps_one_request_and_no_manual_setup() {
    let mut h = Harness::new();
    h.settle();
    h.click("browser");
    let request = next_request(&mut h, Operation::Detect);
    assert!(!h.control("browser-detect").enabled);
    let text = painted_text(&h.frame(vec![]));
    assert!(text.contains("Mendeteksi browser"), "{text}");
    for forbidden in ["Developer mode", "Load unpacked", "ID ekstensi", "Daftarkan Chrome", "chrome://extensions"] {
        assert!(!text.contains(forbidden), "{forbidden}");
    }
    h.click("browser-back");
    h.click("browser");
    h.updates.send(Update::Notice("Pesan antrean".into())).unwrap();
    h.settle();
    assert_eq!(h.app.browser.pending, Some((request, Operation::Detect)));
    assert!(h.commands.try_recv().is_err());
    h.updates.send(Update::BrowserIntegration { request, result: Ok(Outcome::Detected(statuses())) }).unwrap();
    h.settle();
    assert!(h.app.browser.pending.is_none());
    h.click("browser-back");
    h.click("browser");
    assert!(h.commands.try_recv().is_err(), "navigation must not perform installation or repeat detection");
}

#[test]
fn store_double_click_and_navigation_cannot_start_parallel_operations() {
    for browser in Browser::ALL {
        let mut h = ready_page();
        h.click(("browser-store", browser));
        let request = next_request(&mut h, Operation::OpenStore(browser));
        h.click(("browser-store", browser));
        h.click("browser-detect");
        for other in Browser::ALL {
            assert!(!h.control(("browser-store", other)).enabled);
        }
        h.click("browser-back");
        h.click("browser");
        h.click(("browser-store", Browser::Chrome));
        assert_eq!(h.app.browser.pending, Some((request, Operation::OpenStore(browser))));
        assert!(h.commands.try_recv().is_err());
        h.updates.send(Update::BrowserIntegration { request: request.wrapping_add(10), result: Err("stale result".into()) }).unwrap();
        h.updates.send(Update::Notice("Pesan engine".into())).unwrap();
        h.settle();
        assert!(h.app.browser.pending.is_some());
        h.updates.send(Update::BrowserIntegration { request, result: Ok(Outcome::StoreOpened { browser, registered: browser.native_supported() }) }).unwrap();
        h.settle();
        assert!(h.app.browser.pending.is_none());
        let notice = h.app.browser.notice.as_deref().unwrap();
        assert!(notice.contains(&format!("Toko {} dibuka", browser.label())));
        assert!(!notice.contains("Terhubung"));
        if browser == Browser::Opera { assert!(notice.contains("belum diverifikasi")); }
    }
}

#[test]
fn only_detected_browsers_with_valid_listings_have_a_store_action() {
    let mut h = Harness::new();
    let mut status = statuses();
    status[1].ready = false;
    status[1].reason = "Listing toko produksi belum tersedia.".into();
    status[2].executable = None;
    status[2].ready = false;
    h.app.browser.statuses = Some(status);
    h.settle();
    h.click("browser");
    let controls = h.ctx.data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdm-controls"))).unwrap();
    assert!(controls.contains_key(&egui::Id::new(("browser-store", Browser::Chrome))));
    for browser in [Browser::Edge, Browser::Brave] {
        assert!(!controls.contains_key(&egui::Id::new(("browser-store", browser))));
        h.app.request_browser_operation(Operation::OpenStore(browser));
    }
    assert!(h.commands.try_recv().is_err());
    let text = painted_text(&h.frame(vec![]));
    assert!(!text.contains("Listing toko produksi"));
    assert!(text.contains("Terdeteksi: Chrome, Edge, Opera"), "{text}");
    assert_eq!(text.matches("Folder ekstensi browser").count(), 1);
}

#[test]
fn errors_survive_navigation_and_unrelated_notices_until_an_explicit_retry() {
    let mut h = ready_page();
    h.click(("browser-store", Browser::Edge));
    let request = next_request(&mut h, Operation::OpenStore(Browser::Edge));
    h.updates.send(Update::BrowserIntegration { request, result: Err("Native host RDM tidak ditemukan.".into()) }).unwrap();
    h.settle();
    h.click("browser-back");
    h.updates.send(Update::Notice("Pesan lain".into())).unwrap();
    h.click("browser");
    assert!(h.app.browser.error.as_ref().unwrap().contains("tidak ditemukan"));
    assert!(h.commands.try_recv().is_err());
    assert!(painted_text(&h.frame(vec![])).contains("Integrasi belum selesai"));
    h.click("browser-detect");
    let retry = next_request(&mut h, Operation::Detect);
    assert_ne!(retry, request);
    h.updates.send(Update::BrowserIntegration { request, result: Err("older result".into()) }).unwrap();
    h.settle();
    assert_eq!(h.app.browser.pending, Some((retry, Operation::Detect)));
    assert!(h.app.browser.error.is_none());
    let empty: Vec<_> = statuses().into_iter().map(|mut status| {
        status.executable = None;
        status.ready = false;
        status
    }).collect();
    h.updates.send(Update::BrowserIntegration { request: retry, result: Ok(Outcome::Detected(empty)) }).unwrap();
    h.settle();
    assert!(painted_text(&h.frame(vec![])).contains("tidak terdeteksi. Pasang salah satunya"));
    assert!(h.app.browser.error.is_none());
}

#[test]
fn closed_command_channel_reports_an_error_instead_of_staying_busy() {
    let mut h = Harness::new();
    h.commands.close();
    h.settle();
    h.click("browser");
    assert!(h.app.browser.pending.is_none());
    assert!(h.app.browser.error.as_ref().unwrap().contains("sudah berhenti"));
    assert!(h.control("browser-detect").enabled);
}

#[test]
fn browser_actions_work_by_keyboard_and_modal_blocks_them() {
    let mut h = ready_page();
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.control("browser-back").id));
    h.key(egui::Key::Tab);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.control("browser-detect").id));
    h.key(egui::Key::Space);
    let request = next_request(&mut h, Operation::Detect);
    h.updates.send(Update::BrowserIntegration { request, result: Ok(Outcome::Detected(statuses())) }).unwrap();
    h.settle();
    let store = h.control(("browser-store", Browser::Brave)).id;
    h.ctx.memory_mut(|m| m.request_focus(store));
    h.key(egui::Key::Enter);
    let request = next_request(&mut h, Operation::OpenStore(Browser::Brave));
    h.app.open_add();
    h.settle();
    assert!(!h.control("browser-detect").enabled);
    h.click("browser-back");
    assert!(h.app.browser_page);
    h.key(egui::Key::Escape);
    assert!(!h.app.add_open);
    assert_eq!(h.app.browser.pending, Some((request, Operation::OpenStore(Browser::Brave))));
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn narrow_toolbar_opens_browser_and_restores_keyboard_focus_on_return() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.size = egui::vec2(380.0, 600.0);
        h.settle();
        let controls = |h: &Harness| h.ctx.data(|data| {
            data.get_temp::<theme::Controls>(egui::Id::new("rdm-controls")).unwrap()
        });
        for key in ["library", "browser-back"] {
            assert!(!controls(&h).contains_key(&egui::Id::new(key)));
        }
        let browser = h.control("browser").id;
        h.ctx.memory_mut(|memory| memory.request_focus(browser));
        h.key(egui::Key::Enter);
        h.settle();
        assert!(h.app.browser_page);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("browser-back").id));
        assert!(!controls(&h).contains_key(&egui::Id::new("add")));
        h.key(egui::Key::Space);
        h.settle();
        assert!(!h.app.browser_page);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("browser").id));
        assert!(!controls(&h).contains_key(&egui::Id::new("browser-back")));
        h.key(egui::Key::Tab);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("settings").id));
        h.key(egui::Key::Enter);
        assert!(h.app.settings_open);
    }
}

#[test]
fn browser_page_wraps_at_narrow_sizes_and_zoom_in_both_themes() {
    for dark in [false, true] {
        for (width, zoom) in [(320.0, 1.0), (380.0, 1.0), (1100.0, 1.0), (1100.0, 2.0)] {
            let mut h = ready_page();
            h.app.system_theme = false;
            h.app.dark = dark;
            h.size = egui::vec2(width / zoom, 900.0 / zoom);
            h.ctx.set_zoom_factor(zoom);
            h.settle();
            for control in std::iter::once(h.control("browser-back"))
                .chain(std::iter::once(h.control("browser-detect")))
                .chain(Browser::ALL.iter().map(|browser| h.control(("browser-store", *browser)))) {
                assert!(control.rect.left() >= 0.0 && control.rect.right() <= h.size.x + 1.0, "dark={dark}, width={width}, zoom={zoom}: {:?}", control.rect);
                assert!(control.rect.height() >= 34.0);
            }
            let output = h.frame(vec![]);
            for shape in output.shapes {
                if let egui::epaint::Shape::Text(text) = shape.shape {
                    // Right-aligned galleys extend left of their anchor; measure painted glyphs.
                    // The category strip scrolls sideways, so only its visible part counts.
                    let bounds = text.visual_bounding_rect().intersect(shape.clip_rect);
                    if !bounds.is_positive() { continue; }
                    assert!(bounds.left() >= 0.0 && bounds.right() <= h.size.x + 1.0,
                        "text overflows: {} dark={dark} width={width} zoom={zoom}, painted={bounds:?}", text.galley.text());
                }
            }
        }
    }
}
