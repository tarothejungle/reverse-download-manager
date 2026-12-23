use super::*;

fn ready(dark: bool, size: egui::Vec2) -> Harness {
    let mut h = Harness::new();
    h.app.system_theme = false;
    h.app.dark = dark;
    h.app.sort = 1;
    h.size = size;
    h.updates
        .send(Update::Rows(vec![
            row(1, DownloadStatus::Completed),
            row(2, DownloadStatus::Paused),
            row(3, DownloadStatus::Error),
            row(4, DownloadStatus::Downloading),
        ]))
        .unwrap();
    h.updates.send(Update::Queue(queue())).unwrap();
    h.settle();
    h
}

fn pointer(
    h: &mut Harness,
    key: impl std::hash::Hash + std::fmt::Debug,
    button: egui::PointerButton,
    modifiers: egui::Modifiers,
) {
    let control = h.control(key);
    let pos = control.rect.intersect(control.interact_rect).center();
    assert!(control.interact_rect.contains(pos));
    pointer_at(h, pos, button, modifiers);
}

fn pointer_at(
    h: &mut Harness,
    pos: egui::Pos2,
    button: egui::PointerButton,
    modifiers: egui::Modifiers,
) {
    h.frame_with_modifiers(vec![egui::Event::PointerMoved(pos)], modifiers);
    for pressed in [true, false] {
        h.frame_with_modifiers(
            vec![egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers,
            }],
            modifiers,
        );
    }
    h.settle();
}

#[test]
fn menu_folder_and_copy_actions_use_the_selected_row_and_close() {
    for dark in [false, true] {
        let mut h = ready(dark, egui::vec2(800.0, 1200.0));
        menu(&mut h, 2);
        h.click(("row-folder", 2_u64));
        assert!(
            matches!(h.commands.try_recv(), Ok(Command::OpenFolder(path)) if path == PathBuf::from(row(2, DownloadStatus::Paused).folder))
        );
        assert!(h.commands.try_recv().is_err());
        for (control, expected) in [
            ("row-copy-url", row(2, DownloadStatus::Paused).url),
            (
                "row-copy-path",
                PathBuf::from(row(2, DownloadStatus::Paused).folder)
                    .join("file-2.bin")
                    .display()
                    .to_string(),
            ),
        ] {
            menu(&mut h, 2);
            let id = h.control((control, 2_u64)).id;
            h.ctx.memory_mut(|memory| memory.request_focus(id));
            h.settle();
            let output = h.frame(vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            assert_eq!(output.platform_output.copied_text, expected);
            h.frame(vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            h.settle();
            assert!(h.app.row_menu.is_none());
            assert!(h.commands.try_recv().is_err());
            assert_eq!(
                h.ctx.memory(|memory| memory.focused()),
                Some(h.control(("row-body", 2_u64)).id)
            );
        }
    }
}

#[test]
fn remove_menu_requires_explicit_confirmation_and_space_toggles_file_consent() {
    for delete_file in [false, true] {
        let mut h = ready(false, egui::vec2(800.0, 1200.0));
        menu(&mut h, 2);
        h.click(("row-remove", 2_u64));
        assert!(h.commands.try_recv().is_err());
        assert!(!h.app.confirm_remove.as_ref().unwrap().delete_file);
        if delete_file {
            let id = h.control("remove-files").id;
            h.ctx.memory_mut(|memory| memory.request_focus(id));
            h.settle();
            h.key(egui::Key::Space);
            assert!(h.app.confirm_remove.as_ref().unwrap().delete_file);
        }
        assert!(h.commands.try_recv().is_err());
        h.click("remove-confirm");
        assert!(
            matches!(h.commands.try_recv(), Ok(Command::Remove(2, actual)) if actual == delete_file)
        );
        assert!(h.commands.try_recv().is_err());
        assert!(h.app.confirm_remove.is_none());
    }
}

#[test]
fn wrapped_card_lower_body_and_space_activate_without_duplicate_commands() {
    let mut h = ready(false, egui::vec2(380.0, 1200.0));
    let rect = h
        .ctx
        .read_response(egui::Id::new(("row-pointer", 1_u64)))
        .unwrap()
        .interact_rect;
    assert!(rect.height() > 60.0);
    let pos = egui::pos2(rect.center().x, rect.bottom() - 10.0);
    pointer_at(
        &mut h,
        pos,
        egui::PointerButton::Primary,
        egui::Modifiers::NONE,
    );
    assert!(h.app.selected.is_empty());
    assert!(h.commands.try_recv().is_err());
    pointer_at(
        &mut h,
        pos,
        egui::PointerButton::Primary,
        egui::Modifiers::NONE,
    );
    assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(1))));
    assert!(h.commands.try_recv().is_err());
    h.key(egui::Key::Space);
    assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(1))));
    assert!(h.commands.try_recv().is_err());
    let id = h.control(("row-body", 2_u64)).id;
    h.ctx.memory_mut(|memory| memory.request_focus(id));
    h.settle();
    h.key(egui::Key::Space);
    assert!(h.app.row_menu.is_some());
    assert!(h.commands.try_recv().is_err());
}

fn key(h: &mut Harness, key: egui::Key, modifiers: egui::Modifiers) {
    for pressed in [true, false] {
        h.frame_with_modifiers(
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }],
            modifiers,
        );
    }
    h.settle();
}

fn menu(h: &mut Harness, id: u64) {
    let origin = h.control(("row-body", id)).id;
    h.ctx.memory_mut(|memory| memory.request_focus(origin));
    h.settle();
    key(h, egui::Key::F10, egui::Modifiers::SHIFT);
    assert!(h.app.row_menu.is_some());
}

#[test]
fn completed_double_click_in_one_frame_opens_once() {
    let mut h = ready(false, egui::vec2(1100.0, 1000.0));
    let control = h.control(("row-body", 1_u64));
    let pos = control.rect.intersect(control.interact_rect).center();
    h.frame(vec![egui::Event::PointerMoved(pos)]);
    let events = [true, false, true, false]
        .into_iter()
        .map(|pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        })
        .collect();
    h.frame(events);
    h.settle();
    assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(1))));
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn completed_double_click_and_enter_open_once_without_inline_actions() {
    for dark in [false, true] {
        for size in [
            egui::vec2(1100.0, 1000.0),
            egui::vec2(800.0, 1000.0),
            egui::vec2(380.0, 1200.0),
        ] {
            let mut h = ready(dark, size);
            let controls = h
                .ctx
                .data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdlm-controls")))
                .unwrap();
            for key in ["row-details", "row-menu", "row-open", "row-start"] {
                assert!(!controls.contains_key(&egui::Id::new((key, 1_u64))));
            }
            assert!(!controls.contains_key(&egui::Id::new(("table-heading", "Tindakan"))));
            pointer(
                &mut h,
                ("row-body", 1_u64),
                egui::PointerButton::Primary,
                egui::Modifiers::NONE,
            );
            assert!(h.app.selected.is_empty());
            assert!(h.commands.try_recv().is_err());
            pointer(
                &mut h,
                ("row-body", 1_u64),
                egui::PointerButton::Primary,
                egui::Modifiers::NONE,
            );
            assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(1))));
            assert!(h.commands.try_recv().is_err());
            let origin = h.control(("row-body", 1_u64)).id;
            h.ctx.memory_mut(|memory| memory.request_focus(origin));
            h.key(egui::Key::Enter);
            assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(1))));
            assert!(h.commands.try_recv().is_err());
            assert!(h.app.row_menu.is_none());
        }
    }
}

#[test]
fn only_checkboxes_change_selection_not_row_clicks_with_modifiers() {
    for dark in [false, true] {
        for size in [egui::vec2(1100.0, 2400.0), egui::vec2(800.0, 2400.0), egui::vec2(380.0, 2400.0)] {
            let mut h = ready(dark, size);
            for initial in [vec![], vec![2_u64, 3]] {
                h.app.selected = initial.into_iter().collect();
                let expected = h.app.selected.clone();
                h.settle();
                for modifiers in [egui::Modifiers::NONE, egui::Modifiers::CTRL, egui::Modifiers::COMMAND, egui::Modifiers::SHIFT] {
                    for id in [1_u64, 2, 3, 4] {
                        pointer(&mut h, ("row-body", id), egui::PointerButton::Primary, modifiers);
                        assert_eq!(h.app.selected, expected, "dark={dark}, size={size:?}, row={id}, modifiers={modifiers:?}");
                    }
                }
                assert!(h.commands.try_recv().is_err());
            }
        }
    }
}

#[test]
fn row_selection_checkbox_does_not_start_or_open_downloads() {
    let mut h = ready(false, egui::vec2(800.0, 1200.0));
    h.click(("row-select", 2_u64));
    h.click(("row-select", 3_u64));
    assert_eq!(h.app.selected, [2_u64, 3].into_iter().collect());
    h.click(("row-select", 3_u64));
    assert_eq!(h.app.selected, [2_u64].into_iter().collect());
    h.click(("row-select", 1_u64));
    assert_eq!(h.app.selected, [1_u64, 2].into_iter().collect());
    h.click(("row-select", 1_u64));
    assert_eq!(h.app.selected, [2_u64].into_iter().collect());
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn right_click_and_keyboard_menu_route_same_actions_and_restore_row_focus() {
    for dark in [false, true] {
        let mut h = ready(dark, egui::vec2(800.0, 1200.0));
        for mouse in [true, false] {
            if mouse {
                pointer(
                    &mut h,
                    ("row-body", 1_u64),
                    egui::PointerButton::Secondary,
                    egui::Modifiers::NONE,
                );
            } else {
                menu(&mut h, 1);
            }
            assert!(h.app.row_menu.is_some());
            assert!(h.control(("row-open", 1_u64)).enabled);
            h.click(("row-open", 1_u64));
            assert!(matches!(h.commands.try_recv(), Ok(Command::OpenFile(1))));
            assert!(h.commands.try_recv().is_err());
            assert!(h.app.row_menu.is_none());
            assert_eq!(
                h.ctx.memory(|memory| memory.focused()),
                Some(h.control(("row-body", 1_u64)).id)
            );
        }
        for (id, pause) in [(2_u64, false), (3, false), (4, true)] {
            menu(&mut h, id);
            assert!(!h.control(("row-open", id)).enabled);
            h.click((if pause { "row-pause" } else { "row-start" }, id));
            assert!(
                matches!((h.commands.try_recv(), pause), (Ok(Command::Start(actual)), false) | (Ok(Command::Pause(actual)), true) if actual == id)
            );
            assert!(h.commands.try_recv().is_err());
        }
        menu(&mut h, 2);
        h.key(egui::Key::Escape);
        h.settle();
        assert!(h.app.row_menu.is_none());
        assert_eq!(
            h.ctx.memory(|memory| memory.focused()),
            Some(h.control(("row-body", 2_u64)).id)
        );
        h.key(egui::Key::Enter);
        h.settle();
        assert!(h.app.row_menu.is_some());
        assert!(h.commands.try_recv().is_err());
    }
}

#[test]
fn row_menu_keyboard_focus_is_contained_and_details_remove_return_to_source_row() {
    for dark in [false, true] {
        let mut h = ready(dark, egui::vec2(800.0, 1200.0));
        h.ctx.enable_accesskit();
        menu(&mut h, 2);
        h.key(egui::Key::Tab);
        h.settle();
        assert_eq!(
            h.ctx.memory(|memory| memory.focused()),
            Some(h.control(("row-start", 2_u64)).id)
        );
        h.key(egui::Key::Tab);
        h.settle();
        assert_eq!(
            h.ctx.memory(|memory| memory.focused()),
            Some(h.control(("row-details", 2_u64)).id)
        );
        h.key(egui::Key::Enter);
        h.settle();
        assert_eq!(h.app.details_id, Some(2));
        assert!(h.app.row_menu.is_none());
        assert!(!h.control(("row-body", 2_u64)).enabled);
        h.key(egui::Key::Escape);
        h.settle();
        assert_eq!(
            h.ctx.memory(|memory| memory.focused()),
            Some(h.control(("row-body", 2_u64)).id)
        );
        menu(&mut h, 2);
        h.click(("row-remove", 2_u64));
        assert_eq!(
            h.app.confirm_remove.as_ref().unwrap().items,
            vec![(2, "file-2.bin".into())]
        );
        assert!(!h.app.confirm_remove.as_ref().unwrap().delete_file);
        assert!(h.commands.try_recv().is_err());
        h.key(egui::Key::Escape);
        h.settle();
        assert!(h.app.confirm_remove.is_none());
        assert_eq!(
            h.ctx.memory(|memory| memory.focused()),
            Some(h.control(("row-body", 2_u64)).id)
        );
        let output = h.frame(vec![]);
        let node = accessibility::node(&h, &output, ("row-body", 2_u64));
        assert_eq!(node.role(), egui::accesskit::Role::Button);
        assert!(node.name().unwrap().contains("Shift+F10"));
    }
}

#[test]
fn queue_dropdown_pauses_once_and_limits_live_in_settings() {
    let mut h = ready(false, egui::vec2(1100.0, 900.0));
    h.click("queue-menu");
    h.settle();
    h.click("queue-pause");
    assert!(matches!(h.commands.try_recv(), Ok(Command::PauseQueue)));
    assert!(h.commands.try_recv().is_err());
    h.click("settings");
    h.settle();
    h.click("queue-limits");
    h.settle();
    assert!(h.app.queue_limits_open);
    assert!(!h.app.settings_open);
    assert!(h.control("queue-active-input").enabled);
}

#[test]
fn single_queue_dropdown_starts_once_and_has_no_separate_queue_button() {
    for dark in [false, true] {
        let mut h = ready(dark, egui::vec2(1100.0, 900.0));
        let mut idle = queue();
        idle.running = false;
        h.updates.send(Update::Queue(idle)).unwrap();
        h.settle();
        h.click("queue-menu");
        h.settle();
        h.click("queue-start");
        assert!(matches!(h.commands.try_recv(), Ok(Command::StartQueue)));
        assert!(h.commands.try_recv().is_err());
        h.settle();
        let controls = h.ctx.data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdlm-controls"))).unwrap();
        assert!(!controls.contains_key(&egui::Id::new("queue-start")));
        assert!(!controls.contains_key(&egui::Id::new("queue-pause")));
    }
}

#[test]
fn selected_menu_enqueues_only_selection_and_pause_does_not_pause_queue() {
    for dark in [false, true] {
        let mut h = ready(dark, egui::vec2(1100.0, 900.0));
        h.updates.send(Update::Rows(vec![
            row(1, DownloadStatus::Paused),
            row(2, DownloadStatus::Downloading),
            row(3, DownloadStatus::Completed),
        ])).unwrap();
        let mut paused = queue();
        paused.running = false;
        h.updates.send(Update::Queue(paused)).unwrap();
        h.app.selected.extend([1, 2, 3]);
        h.settle();
        h.click("selected-menu");
        h.settle();
        h.click("selected-start");
        assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1))));
        assert!(h.commands.try_recv().is_err());
        h.click("selected-menu");
        h.settle();
        h.click("selected-pause");
        assert!(matches!(h.commands.try_recv(), Ok(Command::Pause(2))));
        assert!(h.commands.try_recv().is_err());
    }
}

#[test]
fn header_checkbox_toggles_filtered_selection_without_clearing_hidden_rows() {
    for dark in [false, true] {
        let mut h = ready(dark, egui::vec2(1100.0, 900.0));
        h.app.search = h.app.rows.iter().find(|row| row.id == 1).unwrap().name.clone();
        h.app.selected.insert(2);
        h.settle();
        h.click("select-visible");
        assert!(h.app.selected.contains(&1));
        assert!(h.app.selected.contains(&2));
        h.click("select-visible");
        assert!(!h.app.selected.contains(&1));
        assert!(h.app.selected.contains(&2));
    }
}

#[test]
fn add_tabs_preserve_http_draft_and_do_not_start_torrent_network() {
    let mut h = ready(false, egui::vec2(1100.0, 900.0));
    h.click("add");
    h.app.add_url = "https://example.test/file.zip".into();
    h.app.add_folder = "D:\\FixtureDownloads".into();
    h.app.add_name = "fixture.zip".into();
    h.app.add_start_now = false;
    h.click("add-tab-torrent");
    h.settle();
    assert_eq!(h.app.dialog(), Some(Dialog::Torrent));
    assert!(!h.control("torrent-inspect").enabled);
    assert!(h.torrent_commands.try_recv().is_err());
    h.click("add-tab-http");
    h.settle();
    assert_eq!(h.app.dialog(), Some(Dialog::Add));
    assert_eq!(h.app.add_url, "https://example.test/file.zip");
    assert_eq!(h.app.add_folder, "D:\\FixtureDownloads");
    assert_eq!(h.app.add_name, "fixture.zip");
    assert!(!h.app.add_start_now);
    assert!(h.torrent_commands.try_recv().is_err());
}

#[test]
fn wide_toolbar_keeps_navigation_right_aligned_with_filters() {
    for dark in [false, true] {
        for width in [1100.0, 1600.0] {
            let h = ready(dark, egui::vec2(width, 900.0));
            let filter = h.control("filter-status").rect;
            let add = h.control("add").rect;
            let browser = h.control("browser").rect;
            assert!(
                add.bottom() - filter.top() <= 48.0,
                "toolbar consumed excess height: {filter:?} {add:?}"
            );
            assert!(filter.top() < 250.0, "toolbar pushed down: {filter:?}");
            assert!(
                (filter.center().y - add.center().y).abs() <= 2.0,
                "navigation wrapped on wide window: {filter:?} {add:?}"
            );
            assert!(
                add.right() > width - 40.0,
                "primary action not at right edge: {add:?}, width={width}"
            );
            assert!(browser.left() > h.control("select-visible").rect.right());
        }
    }
}

#[test]
fn toolbar_footer_metadata_hold_during_repeated_resize_and_selection() {
    for dark in [false, true] {
        let mut h = ready(dark, egui::vec2(1100.0, 1000.0));
        h.app.selected.extend([2, 3]);
        for _ in 0..2 {
            for width in [1600.0, 1100.0, 900.0, 760.0, 550.0, 380.0, 1600.0] {
                h.size = egui::vec2(width, 1000.0);
                h.settle();
                let keys = [
                    "search",
                    "sort",
                    "bulk-action",
                    "filter-status",
                    "select-visible",
                    "selected-menu",
                    "browser",
                    "add",
                ];
                for (index, key) in keys.iter().enumerate() {
                    let a = h.control(key).rect;
                    assert!(
                        a.left() >= 0.0 && a.right() <= width,
                        "{key} overflows: {a:?}, width={width}"
                    );
                    for other in &keys[index + 1..] {
                        assert!(
                            !a.shrink(0.5).intersects(h.control(other).rect.shrink(0.5)),
                            "{key}/{other} overlap, width={width}"
                        );
                    }
                }
                let summary = h.control("footer-summary").rect;
                let state = h.control("footer-queue").rect;
                assert!(summary.right() <= width && state.right() <= width);
                if width >= 1100.0 {
                    assert!(
                        (summary.center().y - state.center().y).abs() <= 1.0,
                        "metadata baseline differs: {summary:?} {state:?}"
                    );
                    assert!(
                        (state.right() - (width - 12.0)).abs() <= 4.0,
                        "queue metadata is not right aligned: {state:?}, width={width}"
                    );
                }
                assert!(!summary.shrink(0.5).intersects(state.shrink(0.5)));
            }
        }
    }
}
