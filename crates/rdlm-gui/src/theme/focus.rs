use egui::{Context, Event, Id, LayerId, RawInput, Rect, Response};

#[derive(Clone)]
struct Target {
    id: Id,
    rect: Rect,
    layer: LayerId,
    enabled: bool,
    group: u8,
}

pub(super) fn begin(ctx: &Context) {
    ctx.data_mut(|data| {
        data.insert_temp(Id::new("rdlm-focus-targets"), Vec::<Target>::new());
        data.insert_temp(Id::new("rdlm-focus-group"), 0_u8);
    });
}

pub(super) fn track(ctx: &Context, response: &Response) {
    if response.sense.focusable {
        ctx.data_mut(|data| {
            let group = data
                .get_temp::<u8>(Id::new("rdlm-focus-group"))
                .unwrap_or_default();
            let targets =
                data.get_temp_mut_or_default::<Vec<Target>>(Id::new("rdlm-focus-targets"));
            targets.retain(|target| target.id != response.id);
            targets.push(Target {
                id: response.id,
                rect: response.rect,
                layer: response.layer_id,
                enabled: response.enabled(),
                group,
            });
        });
    }
    let scroll = ctx.data_mut(|data| {
        if data.get_temp::<Id>(Id::new("rdlm-scroll-focus")) == Some(response.id) {
            data.remove::<Id>(Id::new("rdlm-scroll-focus"));
            true
        } else {
            false
        }
    });
    if scroll && response.enabled() {
        // Primary focus strokes extend four points beyond the hit target.
        let mut target = response.clone();
        target.rect = target.rect.expand(4.0);
        target.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
    }
}

pub fn filter_input(ctx: &Context, input: &mut RawInput) {
    // egui 0.29 traverses render order and offers popup Areas focus. Resolve
    // Tab against this frame's real controls instead, including fresh disabled state.
    input.events.retain(|event| {
        if let Event::Key {
            key: egui::Key::Tab,
            pressed,
            modifiers,
            ..
        } = event
        {
            if !modifiers.ctrl && !modifiers.alt && !modifiers.command && !modifiers.mac_cmd {
                if *pressed {
                    ctx.data_mut(|data| {
                        data.get_temp_mut_or_default::<Vec<bool>>(Id::new("rdlm-tab-steps"))
                            .push(modifiers.shift);
                    });
                }
                return false;
            }
        }
        true
    });
}

pub fn finish(ctx: &Context) {
    let steps = ctx
        .data_mut(|data| data.remove_temp::<Vec<bool>>(Id::new("rdlm-tab-steps")))
        .unwrap_or_default();
    if steps.is_empty() {
        return;
    }
    let mut targets = ctx
        .data(|data| data.get_temp::<Vec<Target>>(Id::new("rdlm-focus-targets")))
        .unwrap_or_default();
    let layer = targets
        .iter()
        .max_by_key(|target| target.layer.order)
        .map(|target| target.layer);
    targets.retain(|target| Some(target.layer) == layer && target.enabled);
    targets.sort_by(|a, b| {
        a.group.cmp(&b.group).then(
            a.rect
                .top()
                .total_cmp(&b.rect.top())
                .then(a.rect.left().total_cmp(&b.rect.left())),
        )
    });
    // Controls in one visual row can have slightly different heights/alignment.
    let mut start = 0;
    while start < targets.len() {
        let bottom = targets[start].rect.bottom();
        let mut end = start + 1;
        while end < targets.len()
            && targets[end].group == targets[start].group
            // List rows touch, and rounding must not join two of them.
            && targets[end].rect.top() < bottom - 1.0
        {
            end += 1;
        }
        targets[start..end].sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
        start = end;
    }
    if targets.is_empty() {
        return;
    }
    let mut focused = ctx.memory(|memory| memory.focused());
    for backwards in steps {
        let index = targets.iter().position(|target| Some(target.id) == focused);
        let next = match (index, backwards) {
            (Some(index), false) => (index + 1) % targets.len(),
            (Some(index), true) => (index + targets.len() - 1) % targets.len(),
            (None, false) => 0,
            (None, true) => targets.len() - 1,
        };
        focused = Some(targets[next].id);
    }
    if let Some(id) = focused {
        focus_and_reveal(ctx, id);
    }
}

pub fn focus_and_reveal(ctx: &Context, id: Id) {
    ctx.memory_mut(|memory| memory.request_focus(id));
    ctx.data_mut(|data| data.insert_temp(Id::new("rdlm-scroll-focus"), id));
    ctx.request_repaint();
}
