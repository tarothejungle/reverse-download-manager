use super::*;
use egui::accesskit::{Action as AccessibleAction, Node, NodeId, Role};
use egui::epaint::{ClippedShape, Shape};

pub(super) fn node<'a>(h: &Harness, output: &'a egui::FullOutput, key: impl std::hash::Hash + std::fmt::Debug) -> &'a Node {
    let id = NodeId(h.control(key).id.value());
    &output
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|(candidate, _)| *candidate == id)
        .unwrap()
        .1
}

fn shapes(output: &egui::FullOutput) -> Vec<&Shape> {
    fn collect<'a>(shape: &'a Shape, out: &mut Vec<&'a Shape>) {
        if let Shape::Vec(children) = shape {
            for child in children {
                collect(child, out);
            }
        } else {
            out.push(shape);
        }
    }
    let mut out = Vec::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut out);
    }
    out
}

#[test]
fn header_icons_have_button_names_without_hover_in_both_themes() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.ctx.enable_accesskit();
        h.settle();
        let output = h.frame(vec![]);
        for (key, name) in [
            ("settings", "Pengaturan"),
            ("theme", if dark { "Tema: gelap" } else { "Tema: terang" }),
        ] {
            let control = node(&h, &output, key);
            assert_eq!(control.role(), Role::Button, "{key}, dark={dark}");
            assert_eq!(control.name(), Some(name), "{key}, dark={dark}");
            assert!(control.supports_action(AccessibleAction::Focus));
        }
        h.click("add");
        let output = h.frame(vec![]);
        for key in ["settings", "theme"] {
            assert!(
                node(&h, &output, key).is_disabled(),
                "modal must disable {key}"
            );
        }
    }
}

#[test]
fn header_icons_paint_focus_without_pointer_hover() {
    for dark in [false, true] {
        for key in ["settings", "theme"] {
            let mut h = Harness::new();
            h.app.system_theme = false;
            h.app.dark = dark;
            h.settle();
            let control = h.control(key);
            h.ctx.memory_mut(|memory| memory.request_focus(control.id));
            let output = h.frame(vec![]);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(control.id));
            assert!(shapes(&output).iter().any(|shape| matches!(shape,
                Shape::Rect(rect) if rect.rect == control.rect && rect.stroke.width >= 2.0 && rect.stroke.color == Palette::new(dark).accent
            )), "missing visible keyboard focus: {key}, dark={dark}");
        }
    }
}

#[test]
fn icon_button_disabled_parameter_blocks_pointer_and_keyboard_actions() {
    assert_disabled_icon(true, false);
}

#[test]
fn icon_button_inherits_disabled_parent_even_when_locally_enabled() {
    assert_disabled_icon(false, true);
    assert_disabled_icon(false, false);
}

fn assert_disabled_icon(parent_enabled: bool, locally_enabled: bool) {
    for dark in [false, true] {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, dark);
        let icons = icons::Icons::load(&ctx);
        let mut clicked = false;
        let mut frame = |events| {
            theme::begin_frame(&ctx);
            ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if !parent_enabled {
                            ui.disable();
                        }
                        let response = theme::icon_button(
                            ui,
                            "disabled-icon",
                            &icons.gear,
                            "Pengaturan",
                            locally_enabled,
                        );
                        assert!(
                            !response.enabled(),
                            "parent={parent_enabled}, local={locally_enabled}, dark={dark}"
                        );
                        clicked |= response.clicked();
                    });
                },
            )
        };
        frame(vec![]);
        let control = ctx
            .data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdlm-controls")))
            .unwrap()[&egui::Id::new("disabled-icon")];
        let pos = control.rect.center();
        let hovered = frame(vec![egui::Event::PointerMoved(pos)]);
        assert_eq!(
            hovered.platform_output.cursor_icon,
            egui::CursorIcon::NotAllowed
        );
        for pressed in [true, false] {
            frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        frame(vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert_ne!(ctx.memory(|memory| memory.focused()), Some(control.id));
        for key in [egui::Key::Enter, egui::Key::Space] {
            for pressed in [true, false] {
                frame(vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
        }
        let output = frame(vec![]);
        assert!(!clicked);
        let tree = output.platform_output.accesskit_update.unwrap();
        let accessible = &tree
            .nodes
            .iter()
            .find(|(id, _)| *id == NodeId(control.id.value()))
            .unwrap()
            .1;
        assert_eq!(accessible.role(), Role::Button);
        assert_eq!(accessible.name(), Some("Pengaturan"));
        assert!(accessible.is_disabled());
    }
}

#[test]
fn disabled_control_between_enabled_buttons_does_not_consume_tab() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    theme::apply(&ctx, false);
    let frame = |events| {
        theme::begin_frame(&ctx);
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    theme::button(ui, "first", "Pertama", true, Action::Normal);
                    theme::button(ui, "disabled", "Nonaktif", false, Action::Normal);
                    theme::button(ui, "last", "Terakhir", true, Action::Normal);
                });
            },
        )
    };
    frame(vec![]);
    let controls = ctx
        .data(|data| data.get_temp::<theme::Controls>(egui::Id::new("rdlm-controls")))
        .unwrap();
    ctx.memory_mut(|memory| memory.request_focus(controls[&egui::Id::new("first")].id));
    frame(vec![egui::Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert_eq!(
        ctx.memory(|memory| memory.focused()),
        Some(controls[&egui::Id::new("last")].id)
    );
}

#[test]
fn primary_icon_text_uses_on_accent_in_actual_rendered_states() {
    for dark in [false, true] {
        for state in ["rest", "hover", "pressed", "focus"] {
            let mut h = Harness::new();
            h.app.system_theme = false;
            h.app.dark = dark;
            h.settle();
            let control = h.control("add");
            let pos = control.rect.center();
            if state == "hover" || state == "pressed" {
                h.frame(vec![egui::Event::PointerMoved(pos)]);
            }
            if state == "pressed" {
                h.frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            if state == "focus" {
                h.ctx.memory_mut(|memory| memory.request_focus(control.id));
            }
            let output = h.frame(vec![]);
            let text = shapes(&output)
                .into_iter()
                .find_map(|shape| match shape {
                    Shape::Text(text) if text.galley.text() == "Tambah unduhan" => Some(text),
                    _ => None,
                })
                .unwrap();
            let meshes = h.ctx.tessellate(
                vec![ClippedShape {
                    clip_rect: control.rect,
                    shape: Shape::Text(text.clone()),
                }],
                output.pixels_per_point,
            );
            let colors: Vec<_> = meshes
                .iter()
                .flat_map(|mesh| match &mesh.primitive {
                    egui::epaint::Primitive::Mesh(mesh) => {
                        mesh.vertices.iter().map(|vertex| vertex.color).collect()
                    }
                    _ => Vec::new(),
                })
                .filter(|color| color.a() != 0)
                .collect();
            assert!(!colors.is_empty());
            assert!(
                colors
                    .iter()
                    .all(|color| *color == Palette::new(dark).on_accent),
                "rendered text ignores on-accent: dark={dark}, state={state}, color={:?}",
                colors.first()
            );
        }
    }
}

#[test]
fn primary_buttons_paint_two_tone_focus_in_both_themes() {
    for dark in [false, true] {
        for key in ["add", "empty-add"] {
            let mut h = Harness::new();
            h.app.system_theme = false;
            h.app.dark = dark;
            h.app.rows_loaded = true;
            h.settle();
            let control = h.control(key);
            h.ctx.memory_mut(|memory| memory.request_focus(control.id));
            let output = h.frame(vec![]);
            let p = Palette::new(dark);
            for (rect, color) in [
                (control.rect, p.on_accent),
                (control.rect.expand(3.0), p.progress),
            ] {
                assert!(shapes(&output).iter().any(|shape| matches!(shape,
                    Shape::Rect(shape) if shape.rect == rect && shape.stroke.width >= 2.0 && shape.stroke.color == color
                )), "missing two-tone focus: {key}, dark={dark}, color={color:?}");
            }
        }
    }
}

#[test]
fn toolbar_combos_have_names_and_unpadded_values_after_selection() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.ctx.enable_accesskit();
        h.settle();
        for (key, name, value) in [
            ("sort", "Urutkan", "Terbaru"),
            ("bulk-action", "Tindakan semua HTTP/HLS", "Tindakan semua"),
            ("filter-status", "Filter status", "Semua"),
        ] {
            let output = h.frame(vec![]);
            let control = node(&h, &output, key);
            assert_eq!(control.role(), Role::ComboBox, "{key}");
            assert_eq!(control.name(), Some(name), "{key}, dark={dark}");
            assert_eq!(control.value(), Some(value), "{key}, dark={dark}");
            assert_eq!(control.is_expanded(), Some(false), "{key}");
        }
        h.click("sort");
        h.click(("sort-option", 2_usize));
        h.click("filter-status");
        h.click(("filter", 4_usize));
        let output = h.frame(vec![]);
        assert_eq!(node(&h, &output, "sort").value(), Some("Nama A-Z"));
        assert_eq!(node(&h, &output, "filter-status").value(), Some("Gagal"));
    }
}

#[test]
fn escape_closes_each_combo_and_returns_focus_to_its_trigger() {
    for dark in [false, true] {
        for key in ["sort", "bulk-action", "filter-status"] {
            let mut h = Harness::new();
            h.app.system_theme = false;
            h.app.dark = dark;
            h.ctx.enable_accesskit();
            h.settle();
            let control = h.control(key);
            h.ctx.memory_mut(|memory| memory.request_focus(control.id));
            h.key(egui::Key::Enter);
            h.settle();
            assert!(
                egui::ComboBox::is_open(&h.ctx, control.id),
                "{key} did not open by keyboard"
            );
            let output = h.frame(vec![]);
            assert_eq!(node(&h, &output, key).is_expanded(), Some(true));
            h.key(egui::Key::Escape);
            h.settle();
            assert!(
                !egui::ComboBox::is_open(&h.ctx, control.id),
                "Escape did not close {key}, dark={dark}"
            );
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(control.id));
            assert!(h.commands.try_recv().is_err());
        }
    }
}

#[test]
fn combo_keyboard_selection_closes_popup_and_restores_trigger_focus() {
    for dark in [false, true] {
        for key in ["sort", "filter-status", "bulk-action"] {
            let mut h = Harness::new();
            h.app.system_theme = false;
            h.app.dark = dark;
            h.updates
                .send(Update::Rows(vec![
                    row(1, DownloadStatus::Paused),
                    row(2, DownloadStatus::Error),
                ]))
                .unwrap();
            h.ctx.enable_accesskit();
            h.settle();
            let control = h.control(key);
            h.ctx.memory_mut(|memory| memory.request_focus(control.id));
            h.key(egui::Key::Space);
            h.settle();
            assert!(egui::ComboBox::is_open(&h.ctx, control.id));
            h.key(egui::Key::Tab);
            let first = match key {
                "sort" => h.control(("sort-option", 0_usize)).id,
                "filter-status" => h.control(("filter", 0_usize)).id,
                _ => h.control(("bulk-option", "all-start")).id,
            };
            assert_eq!(
                h.ctx.memory(|memory| memory.focused()),
                Some(first),
                "Tab must focus the first enabled option, not the popup area"
            );
            if key != "bulk-action" {
                h.key(egui::Key::Tab);
            }
            let output = h.frame(vec![]);
            let focused = h.ctx.memory(|memory| memory.focused());
            let focused_node = output
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .find(|(id, _)| Some(id.0) == focused.map(|id| id.value()))
                .unwrap();
            assert_eq!(focused_node.1.role(), Role::Button);
            let chosen = match key {
                "sort" => h.control(("sort-option", 1_usize)).id,
                "filter-status" => h.control(("filter", 3_usize)).id,
                _ => first,
            };
            assert_eq!(focused, Some(chosen));
            h.key(egui::Key::Enter);
            h.settle();
            assert!(
                !egui::ComboBox::is_open(&h.ctx, control.id),
                "keyboard selection did not close {key}"
            );
            assert_eq!(
                h.ctx.memory(|memory| memory.focused()),
                Some(control.id),
                "{key} lost trigger focus"
            );
            match key {
                "sort" => assert_eq!(h.app.sort, 1),
                "filter-status" => assert_eq!(h.app.filter, 3),
                _ => assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1)))),
            }
            assert!(h.commands.try_recv().is_err());
        }
    }
}

#[test]
fn main_tab_order_follows_visual_order_instead_of_panel_render_order() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.app.rows_loaded = true;
        let mut idle = queue();
        idle.active.clear();
        idle.settings.order.clear();
        h.updates.send(Update::Queue(idle)).unwrap();
        h.settle();
        let expected = [
            "settings",
            "theme",
            "search",
            "sort",
            "bulk-action",
            "filter-status",
            "queue-menu",
            "browser",
            "add",
            "empty-add",
        ];
        let mut actual = Vec::new();
        for _ in &expected {
            h.key(egui::Key::Tab);
            h.settle();
            let focused = h.ctx.memory(|memory| memory.focused());
            actual.push(
                expected
                    .iter()
                    .find(|key| Some(h.control(**key).id) == focused)
                    .copied()
                    .unwrap_or("untracked"),
            );
        }
        assert_eq!(actual, expected, "dark={dark}");
        h.key(egui::Key::Tab);
        assert_eq!(
            h.ctx.memory(|m| m.focused()),
            Some(h.control("settings").id)
        );
        for key in expected.iter().rev() {
            tab(&mut h, true);
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.control(*key).id));
        }
    }
}

fn tab(h: &mut Harness, backwards: bool) {
    let modifiers = egui::Modifiers {
        shift: backwards,
        ..Default::default()
    };
    for pressed in [true, false] {
        h.frame(vec![egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }]);
    }
    h.settle();
}

#[test]
fn bulk_popup_skips_disabled_options_and_cycles_a_single_enabled_option() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.updates
            .send(Update::Rows(vec![row(1, DownloadStatus::Error)]))
            .unwrap();
        h.settle();
        h.click("bulk-action");
        let option = h.control(("bulk-option", "all-retry")).id;
        for backwards in [false, false, true, true] {
            tab(&mut h, backwards);
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(option));
            assert!(h.commands.try_recv().is_err());
        }
        h.key(egui::Key::Space);
        assert!(matches!(h.commands.try_recv(), Ok(Command::Start(1))));
        assert!(h.commands.try_recv().is_err());
        assert!(!egui::ComboBox::is_open(
            &h.ctx,
            h.control("bulk-action").id
        ));
    }
}

#[test]
fn empty_bulk_popup_keeps_focus_on_trigger_until_escape() {
    let mut h = Harness::new();
    h.settle();
    let origin = h.control("bulk-action").id;
    h.ctx.memory_mut(|m| m.request_focus(origin));
    h.key(egui::Key::Enter);
    for backwards in [false, true, false] {
        tab(&mut h, backwards);
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(origin));
    }
    h.key(egui::Key::Escape);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(origin));
    assert!(h.commands.try_recv().is_err());
}

#[test]
fn dialog_tab_uses_current_disabled_state_and_never_leaves_modal() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.settle();
        h.click("add");
        h.app.add_url = "https://example.test/a\nhttps://example.test/b".into();
        // No settling frame: the name input becomes disabled during this Tab.
        tab(&mut h, false);
        assert_eq!(
            h.ctx.memory(|m| m.focused()),
            Some(h.control("add-folder-input").id)
        );
        let expected = [
            "add-tab-http",
            "add-tab-video",
            "add-tab-torrent",
            "add-url-input",
            "add-folder-input",
            "add-default-folder",
            "add-start",
            "add-cancel",
            "add-submit",
        ];
        for backwards in [false, true] {
            for _ in 0..18 {
                tab(&mut h, backwards);
                let focused = h.ctx.memory(|m| m.focused());
                assert!(expected
                    .iter()
                    .any(|key| Some(h.control(*key).id) == focused));
            }
        }
        h.key(egui::Key::Escape);
        assert!(!h.app.add_open);
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.control("add").id));
    }
}

#[test]
fn video_dialog_keyboard_navigation_and_pending_state_stay_inside_modal() {
    for dark in [false, true] {
        for size in [egui::vec2(380.0, 600.0), egui::vec2(1100.0, 900.0)] {
            let mut h = Harness::new();
            h.size = size;
            h.app.system_theme = false;
            h.app.dark = dark;
            h.settle();
            h.click("add");
            let tab_id = h.control("add-tab-video").id;
            h.ctx.memory_mut(|memory| memory.request_focus(tab_id));
            h.key(egui::Key::Enter);
            h.settle();
            assert!(h.app.add_video_tab);
            tab(&mut h, false);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("add-tab-torrent").id));
            tab(&mut h, false);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("video-url-input").id));
            h.frame(vec![egui::Event::Text("https://example.test/watch".into())]);
            tab(&mut h, false);
            assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("video-probe").id));
            h.key(egui::Key::Enter);
            assert!(matches!(h.commands.try_recv(), Ok(Command::VideoProbe { .. })));
            h.settle();
            assert!(!h.control("video-probe").enabled);
            let expected = ["add-tab-http", "add-tab-video", "add-tab-torrent", "video-url-input", "video-close"];
            for backwards in [false, true] {
                for _ in 0..12 {
                    tab(&mut h, backwards);
                    let focused = h.ctx.memory(|memory| memory.focused());
                    assert!(expected.iter().any(|key| Some(h.control(*key).id) == focused), "dark={dark}, size={size:?}, focus={focused:?}");
                }
            }
            h.key(egui::Key::Escape);
            assert!(!h.app.add_open);
            assert!(h.app.video.pending.is_none());
        }
    }
}

#[test]
fn video_long_result_keeps_close_reachable_and_redacts_sensitive_title() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.size = egui::vec2(380.0, 600.0);
        h.app.system_theme = false;
        h.app.dark = dark;
        h.app.open_add();
        h.settle();
        h.click("add-tab-video");
        h.settle();
        let request = h.app.video.begin();
        let formats = (0..120).map(|i| rdlm_core::video_metadata::VideoFormat {
            id: format!("v{i}"), extension: "mp4".into(), height: Some(720), has_audio: true,
            audio_only: false, kbps: None, fps: None, hdr: false, direct: false, codec: "",
        }).collect();
        h.updates.send(Update::VideoProbe { request, result: Ok(rdlm_core::video_metadata::VideoMetadata {
            title: "https://example.test/private?token=secret".into(), formats, audio_formats: vec![], fast_youtube: false,
        }) }).unwrap();
        h.settle();
        let text = painted_text(&h.frame(vec![]));
        assert!(!text.contains("token=secret"));
        let input = h.control("video-url-input").id;
        h.ctx.memory_mut(|memory| memory.request_focus(input));
        tab(&mut h, false);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("video-probe").id));
        tab(&mut h, false);
        assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(h.control("video-close").id));
        h.settle();
        let close = h.control("video-close");
        assert!(close.interact_rect.height() >= 40.0, "close clipped: {:?}", close.interact_rect);
        h.key(egui::Key::Enter);
        assert!(!h.app.add_open);
        assert!(h.commands.try_recv().is_err());
    }
}

#[test]
fn tab_scrolls_offscreen_dialog_actions_into_view() {
    let mut h = Harness::new();
    h.size = egui::vec2(380.0, 600.0);
    h.settle();
    h.click("settings");
    assert!(h.control("settings-save").interact_rect.height() < 40.0);
    for _ in 0..24 {
        tab(&mut h, false);
        if h.ctx.memory(|m| m.focused()) == Some(h.control("settings-save").id) {
            break;
        }
    }
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(h.control("settings-save").id)
    );
    assert!(h.control("settings-save").interact_rect.height() >= 40.0);
    assert!(h.control("settings-save").rect.bottom() <= h.size.y);
}

#[test]
fn narrow_page_actions_do_not_overlap_filter_controls() {
    for dark in [false, true] {
        for width in [380.0, 550.0, 650.0, 800.0, 1100.0] {
            for selected in [false, true] {
                let mut h = Harness::new();
                h.app.system_theme = false;
                h.app.dark = dark;
                h.size = egui::vec2(width, 600.0);
                h.updates
                    .send(Update::Rows(vec![row(1, DownloadStatus::Paused)]))
                    .unwrap();
                h.updates.send(Update::Queue(queue())).unwrap();
                if selected {
                    h.app.selected.insert(1);
                }
                h.settle();
                for action in ["browser", "add"] {
                    let rect = h.control(action).rect;
                    if width < 650.0 {
                        assert!(
                            rect.top() >= h.control("filter-status").rect.bottom(),
                            "{action} overlaps filter row, dark={dark}"
                        );
                    }
                    let mut others = vec![
                        "browser",
                        "add",
                        "filter-status",
                        "select-visible",
                    ];
                    if selected {
                        others.extend([
                            "selected-menu",
                        ]);
                    }
                    for other in others {
                        if action != other {
                            assert!(!rect.intersects(h.control(other).rect), "{action} overlaps {other}, width={width}, selected={selected}, dark={dark}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn reopening_scrolled_dialog_reveals_initial_focus() {
    for dark in [false, true] {
        for (opener, initial, last) in [
            ("settings", "settings-folder-input", "settings-save"),
            ("add", "add-url-input", "add-submit"),
        ] {
            let mut h = Harness::new();
            h.app.system_theme = false;
            h.app.dark = dark;
            h.size = egui::vec2(380.0, 600.0);
            h.settle();
            h.click(opener);
            for _ in 0..24 {
                tab(&mut h, false);
                if h.ctx.memory(|m| m.focused()) == Some(h.control(last).id) {
                    break;
                }
            }
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.control(last).id));
            h.key(egui::Key::Escape);
            h.click(opener);
            assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.control(initial).id));
            assert!(
                h.control(initial).interact_rect.height() >= 40.0,
                "initial focus clipped on reopening {opener}, dark={dark}"
            );
        }
    }
}

#[test]
fn scrolled_dialog_keeps_the_entire_primary_focus_ring_visible() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.size = egui::vec2(550.0, 380.0);
        h.settle();
        h.click("settings");
        for _ in 0..24 {
            tab(&mut h, false);
            if h.ctx.memory(|m| m.focused()) == Some(h.control("settings-save").id) {
                break;
            }
        }
        assert_eq!(
            h.ctx.memory(|m| m.focused()),
            Some(h.control("settings-save").id)
        );
        let output = h.frame(vec![]);
        assert_primary_focus_unclipped(&h, &output, "settings-save");
    }
}

fn assert_primary_focus_unclipped(h: &Harness, output: &egui::FullOutput, key: &str) {
    fn find(shape: &Shape, target: egui::Rect, color: egui::Color32) -> bool {
        match shape {
            Shape::Vec(children) => children.iter().any(|shape| find(shape, target, color)),
            Shape::Rect(rect) => {
                rect.rect == target && rect.stroke.width == 2.0 && rect.stroke.color == color
            }
            _ => false,
        }
    }
    let ring = h.control(key).rect.expand(3.0);
    let clipped = output
        .shapes
        .iter()
        .find(|shape| find(&shape.shape, ring, Palette::new(h.app.dark).progress))
        .expect("primary focus ring not painted");
    assert!(
        clipped
            .clip_rect
            .contains_rect(ring.expand(1.0).shrink(0.1)),
        "{key} focus ring clipped: ring={ring:?}, clip={:?}",
        clipped.clip_rect
    );
}

#[test]
fn footer_notice_at_zoom_keeps_focused_actions_fully_visible() {
    for dark in [false, true] {
        for size in [egui::vec2(380.0, 600.0), egui::vec2(550.0, 380.0)] {
            for backwards in [false, true] {
                let mut h = Harness::new();
                h.app.system_theme = false;
                h.app.dark = dark;
                h.updates.send(Update::Rows(vec![])).unwrap();
                h.updates.send(Update::Queue(queue())).unwrap();
                h.settle();
                h.size = size;
                h.settle();
                h.app.notice = Some("Pengaturan disimpan. Perubahan folder bawaan berlaku setelah aplikasi dibuka ulang.".into());
                h.settle();
                let footer =
                    egui::containers::panel::PanelState::load(&h.ctx, egui::Id::new("app-footer"))
                        .unwrap()
                        .rect;
                assert!(
                    footer.height() <= size.y * 0.35 + 24.0 + 1.0,
                    "footer exceeds height budget: {footer:?}"
                );
                let origin = h.control("theme").id;
                h.ctx.memory_mut(|m| m.request_focus(origin));
                let mut keys = ["queue-menu", "add", "dismiss-notice"];
                if backwards {
                    keys.reverse();
                }
                for key in keys {
                    let id = h.control(key).id;
                    for _ in 0..32 {
                        if h.ctx.memory(|m| m.focused()) == Some(id) {
                            break;
                        }
                        tab(&mut h, backwards);
                    }
                    assert_eq!(h.ctx.memory(|m| m.focused()), Some(id), "did not reach {key}, backwards={backwards}, dark={dark}, size={size:?}, latest={:?}", h.control(key).id);
                    let control = h.control(key);
                    assert!(control.interact_rect.contains_rect(control.rect.shrink(0.5)), "{key} clipped with notice, size={size:?}, dark={dark}: rect={:?}, interact={:?}", control.rect, control.interact_rect);
                }
                let dismiss = h.control("dismiss-notice").id;
                for _ in 0..32 {
                    if h.ctx.memory(|m| m.focused()) == Some(dismiss) {
                        break;
                    }
                    tab(&mut h, backwards);
                }
                assert_eq!(h.ctx.memory(|m| m.focused()), Some(dismiss));
                h.key(egui::Key::Enter);
                assert!(h.app.notice.is_none());
                h.settle();
                let search = h.control("search");
                let origin = h.control("theme").id;
                h.ctx.memory_mut(|m| m.request_focus(origin));
                tab(&mut h, false);
                assert_eq!(h.ctx.memory(|m| m.focused()), Some(search.id));
                assert!(h
                    .control("search")
                    .interact_rect
                    .contains_rect(h.control("search").rect.shrink(0.5)));
            }
        }
    }
}

#[test]
fn narrow_footer_keeps_toolbar_focus_visible_after_resize() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.updates.send(Update::Rows(vec![])).unwrap();
        h.updates.send(Update::Queue(queue())).unwrap();
        h.settle();
        h.size = egui::vec2(380.0, 600.0);
        h.settle();
        let search = h.control("search");
        assert!(
            search.rect.bottom() < h.size.y - 160.0,
            "footer consumed content: search={:?}, dark={dark}",
            search.rect
        );
        assert!(search.interact_rect.height() >= 40.0);
        let origin = h.control("theme").id;
        h.ctx.memory_mut(|m| m.request_focus(origin));
        tab(&mut h, false);
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.control("search").id));
        assert!(h.control("search").interact_rect.height() >= 40.0);
    }
}

#[test]
fn scrolling_rows_remain_before_fixed_footer_in_tab_order() {
    for dark in [false, true] {
        let mut h = Harness::new();
        h.app.system_theme = false;
        h.app.dark = dark;
        h.size = egui::vec2(800.0, 700.0);
        h.updates
            .send(Update::Rows(
                (1..=10).map(|id| row(id, DownloadStatus::Paused)).collect(),
            ))
            .unwrap();
        h.updates.send(Update::Queue(queue())).unwrap();
        h.settle();
        assert!(h.control(("row-body", 1_u64)).interact_rect.height() < 40.0);
        let first = h.control(("row-select", 10_u64)).id;
        h.ctx.memory_mut(|m| m.request_focus(first));
        for id in (1_u64..=10).rev() {
            for key in ["row-body"] {
                tab(&mut h, false);
                assert_eq!(
                    h.ctx.memory(|m| m.focused()),
                    Some(h.control((key, id)).id),
                    "{key}: {id}, dark={dark}"
                );
            }
            assert!(
                h.control(("row-body", id)).interact_rect.height() >= 40.0,
                "focused row {id} is clipped, dark={dark}"
            );
            tab(&mut h, false);
            let next = if id > 1 {
                h.control(("row-select", id - 1)).id
            } else {
                h.control("settings").id
            };
            assert_eq!(
                h.ctx.memory(|m| m.focused()),
                Some(next),
                "after row {id}, dark={dark}"
            );
        }
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(h.control("settings").id));
        for id in 1_u64..=10 {
            for key in ["row-body", "row-select"] {
                tab(&mut h, true);
                assert_eq!(
                    h.ctx.memory(|m| m.focused()),
                    Some(h.control((key, id)).id),
                    "reverse {key}: {id}, dark={dark}"
                );
            }
        }
    }
}
