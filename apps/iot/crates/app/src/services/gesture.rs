//! The page's input stage, read from the frame: the tree says which control a finger reached
//! and what it offers, so no page keeps a list of sources. A held finger stays with the
//! control it landed on.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::{Hit, Rect};

use crate::shared::intent::{GestureIntent, InputIntent, Layer};
use crate::shared::model::MonthDay;
use crate::shared::ui::keyboard;
use crate::shared::ui::role;
use crate::shared::ui::target::Target;
use crate::shared::ui::widgets::{
    calendar, carousel, chart, date_picker, dialog, dots, heatmap, keypad, pager, picker,
    popup_menu, rating, reorderable_list, sheet, table, timeline, tree_view, wheel,
};

/// The intent this input asks for, or `None` when the frame offers nothing for it. A box that
/// does not answer a press still stops a higher one from looking lower when it floats.
pub fn claim(op: &InputIntent, target: &Target) -> Option<GestureIntent> {
    if let Some(hit) = target.held() {
        return resolve(hit, &op.event);
    }
    let (x, y) = crate::shared::ui::target::point(&op.event)?;
    for hit in target.path(x, y) {
        if hit.tag == 0 {
            if hit.z_index > 0 {
                return None;
            }
            continue;
        }
        return resolve(hit, &op.event);
    }
    None
}

fn resolve(hit: Hit, event: &InputEvent) -> Option<GestureIntent> {
    let InputEvent::Gesture(gesture) = event else {
        return None;
    };
    let tag = hit.tag;
    let y = |value: u16| i16::try_from(value).unwrap_or(i16::MAX);
    match hit.interaction.role {
        role::TABLE => tap(gesture, |x, y| {
            let row = table::row_at(hit.rect, x, y)?;
            (usize::from(row) < usize::from(hit.interaction.a)).then_some(row)
        })
        .map(|value| GestureIntent::Tap {
            tag,
            value: u16::from(value),
        }),
        role::TIMELINE => tap(gesture, |x, y| {
            timeline::row_at(hit.rect, usize::from(hit.interaction.a), x, y)
        })
        .map(|value| GestureIntent::Tap {
            tag,
            value: u16::from(value),
        }),
        role::TREE => tap(gesture, |x, y| {
            tree_view::row_at(hit.rect, usize::from(hit.interaction.a), x, y)
        })
        .map(|value| GestureIntent::Tap {
            tag,
            value: u16::from(value),
        }),
        role::CHART => tap(gesture, |x, y| {
            chart::column_at(hit.rect, usize::from(hit.interaction.a), x, y)
        })
        .map(|value| GestureIntent::Tap {
            tag,
            value: u16::from(value),
        }),
        role::CALENDAR => tap(gesture, |x, y| calendar_day(hit, x, y))
            .map(|value| GestureIntent::Tap { tag, value }),
        role::RATING => tap(gesture, |x, y| {
            rating::star_at(hit.rect, hit.interaction.a as u8, x, y)
        })
        .map(|value| GestureIntent::Tap {
            tag,
            value: u16::from(value),
        }),
        role::DOTS => tap(gesture, |x, y| {
            dots::dot_at(hit.rect, hit.interaction.a as u8, x, y)
        })
        .map(|value| GestureIntent::Tap {
            tag: pager::CARD,
            value: u16::from(value),
        }),
        role::HEATMAP => tap(gesture, |x, y| heatmap::cell_at(hit.rect, x, y))
            .map(|value| GestureIntent::Tap { tag, value }),
        role::KEYPAD => tap(gesture, |x, y| keypad::Keypad::key_at(hit.rect, x, y))
            .map(|cell| GestureIntent::Pad { cell }),
        role::KEYBOARD => tap(gesture, |x, y| {
            keyboard::key_at(hit.rect, x, y, Layer::from_code(hit.interaction.a))
        })
        .map(|key| GestureIntent::Key {
            key,
            at_ms: at_ms(gesture),
        }),
        role::WHEEL => wheel_intent(hit, gesture, y),
        role::POINT => point_intent(hit, gesture),
        role::HANDLE => handle_intent(hit, gesture),
        role::MENU => menu_intent(hit, gesture),
        role::SHEET => sheet_intent(hit, gesture),
        role::DIALOG => tap(gesture, |x, y| Some(dialog::tap(hit.rect, x, y)))
            .map(|(tag, value)| GestureIntent::Tap { tag, value }),
        role::PICKER_DATE | role::PICKER_TIME | role::PICKER_MONTH => {
            picker_intent(hit, gesture, y)
        }
        role::PAGER => tap(gesture, |x, y| {
            pager::page_at(
                hit.rect,
                hit.interaction.a as u8,
                hit.interaction.b as u8,
                x,
                y,
            )
        })
        .map(|card| GestureIntent::Tap {
            tag: pager::CARD,
            value: u16::from(card),
        }),
        role::CAROUSEL => tap(gesture, |x, y| {
            pager::page_at(
                carousel::body(hit.rect),
                hit.interaction.a as u8,
                hit.interaction.b as u8,
                x,
                y,
            )
        })
        .map(|card| GestureIntent::Tap {
            tag: carousel::CARD,
            value: u16::from(card),
        }),
        _ => tap(gesture, |_, _| Some(())).map(|()| GestureIntent::Tap { tag, value: 0 }),
    }
}

fn tap<T>(gesture: &GestureEvent, read: impl FnOnce(i32, i32) -> Option<T>) -> Option<T> {
    let GestureEvent::Tap { x, y, .. } = gesture else {
        return None;
    };
    read(i32::from(*x), i32::from(*y))
}

fn at_ms(gesture: &GestureEvent) -> u32 {
    match gesture {
        GestureEvent::Tap { at_ms, .. }
        | GestureEvent::Drag { at_ms, .. }
        | GestureEvent::Swipe { at_ms, .. } => *at_ms,
        _ => 0,
    }
}

fn calendar_day(hit: Hit, x: i32, y: i32) -> Option<u16> {
    calendar::day_at(hit.rect, hit.interaction.a, hit.interaction.b as u8, x, y).map(u16::from)
}

fn wheel_intent(hit: Hit, gesture: &GestureEvent, y: impl Fn(u16) -> i16) -> Option<GestureIntent> {
    match gesture {
        GestureEvent::Press { id, x, y: at, .. } => {
            let columns = u8::try_from(hit.interaction.a).unwrap_or(1).max(1);
            let column = wheel::column_at(hit.rect, columns, i32::from(*x), i32::from(*at))?;
            Some(GestureIntent::Wheel {
                id: *id,
                column,
                y: y(*at),
                at_ms: 0,
                rect: hit.rect,
            })
        }
        GestureEvent::Drag {
            id, y: at, at_ms, ..
        } => Some(GestureIntent::Wheel {
            id: *id,
            column: 0,
            y: y(*at),
            at_ms: *at_ms,
            rect: hit.rect,
        }),
        GestureEvent::Tap {
            id, y: at, at_ms, ..
        } => Some(GestureIntent::WheelEnd {
            id: *id,
            y: y(*at),
            at_ms: *at_ms,
            rect: hit.rect,
        }),
        GestureEvent::Swipe {
            id, end_y, at_ms, ..
        } => Some(GestureIntent::WheelEnd {
            id: *id,
            y: y(*end_y),
            at_ms: *at_ms,
            rect: hit.rect,
        }),
        _ => None,
    }
}

fn point_intent(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let tag = hit.tag;
    match gesture {
        GestureEvent::Press { id, x, y, .. } | GestureEvent::Drag { id, x, y, .. } => {
            Some(GestureIntent::Point {
                id: *id,
                tag,
                x: *x,
                y: *y,
                rect: hit.rect,
            })
        }
        GestureEvent::Tap { .. } | GestureEvent::Swipe { .. } | GestureEvent::LongPress { .. } => {
            Some(GestureIntent::Tap { tag, value: 0 })
        }
        _ => None,
    }
}

fn handle_intent(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let tag = hit.tag;
    match gesture {
        GestureEvent::Press { id, x, y } => {
            let row = reorderable_list::handle_at(
                hit.rect,
                usize::from(hit.interaction.a),
                i32::from(*x),
                i32::from(*y),
            )?;
            Some(GestureIntent::Press {
                id: *id,
                tag,
                value: u16::from(row),
                x: *x,
                y: *y,
            })
        }
        GestureEvent::Drag { id, x, y, at_ms } => Some(GestureIntent::Drag {
            id: *id,
            tag,
            x: *x,
            y: *y,
            at_ms: *at_ms,
        }),
        GestureEvent::Tap { .. } | GestureEvent::Swipe { .. } | GestureEvent::LongPress { .. } => {
            Some(GestureIntent::Tap { tag, value: 0 })
        }
        _ => None,
    }
}

fn menu_intent(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    tap(gesture, |x, y| {
        let card = popup_menu::card(hit.rect, hit.interaction.b as i16);
        Some(popup_menu::tap(card, x, y).unwrap_or((hit.interaction.a, 0)))
    })
    .map(|(tag, value)| GestureIntent::Tap { tag, value })
}

fn sheet_intent(hit: Hit, gesture: &GestureEvent) -> Option<GestureIntent> {
    let edge = if hit.interaction.b == 1 {
        sheet::Edge::Left
    } else {
        sheet::Edge::Bottom
    };
    tap(gesture, |x, y| {
        let card = sheet::card(hit.rect, edge);
        Some(sheet::tap(card, x, y).unwrap_or((hit.interaction.a, 0)))
    })
    .map(|(tag, value)| GestureIntent::Tap { tag, value })
}

fn picker_intent(
    hit: Hit,
    gesture: &GestureEvent,
    y: impl Fn(u16) -> i16,
) -> Option<GestureIntent> {
    let body = picker::frame(hit.rect).body;
    match gesture {
        GestureEvent::Press { id, x, y: at, .. } => {
            let columns = match hit.interaction.role {
                role::PICKER_DATE => 3,
                role::PICKER_TIME => hit.interaction.a as u8,
                _ => return None,
            };
            let column = wheel::column_at(body, columns, i32::from(*x), i32::from(*at))?;
            Some(GestureIntent::Wheel {
                id: *id,
                column,
                y: y(*at),
                at_ms: 0,
                rect: body,
            })
        }
        GestureEvent::Drag {
            id, y: at, at_ms, ..
        } => Some(GestureIntent::Wheel {
            id: *id,
            column: 0,
            y: y(*at),
            at_ms: *at_ms,
            rect: body,
        }),
        GestureEvent::Tap { id, x, y: at, .. } => {
            if hit.interaction.role != role::PICKER_MONTH
                && body.contains(i32::from(*x), i32::from(*at))
            {
                return Some(GestureIntent::WheelEnd {
                    id: *id,
                    y: y(*at),
                    at_ms: at_ms(gesture),
                    rect: body,
                });
            }
            let (tag, value) = picker_tap(hit, body, i32::from(*x), i32::from(*at))?;
            Some(GestureIntent::Tap { tag, value })
        }
        GestureEvent::Swipe {
            id, end_y, at_ms, ..
        } => Some(GestureIntent::WheelEnd {
            id: *id,
            y: y(*end_y),
            at_ms: *at_ms,
            rect: body,
        }),
        _ => None,
    }
}

fn picker_tap(hit: Hit, body: Rect, x: i32, y: i32) -> Option<(u16, u16)> {
    if hit.interaction.role == role::PICKER_MONTH {
        let month = MonthDay {
            year: hit.interaction.a,
            month: hit.interaction.b as u8,
            day: 0,
        };
        if let Some(day) = date_picker::day_at(body, month, x, y) {
            return Some((picker::DAY, u16::from(day)));
        }
        if let Some(direction) = date_picker::nav_at(body, x, y) {
            return Some((
                if direction < 0 {
                    picker::PREV
                } else {
                    picker::NEXT
                },
                0,
            ));
        }
    }
    match picker::action_at(hit.rect, x, y) {
        Some(true) => Some((picker::OK, 0)),
        Some(false) => Some((picker::CANCEL, 0)),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::ui::role;
    use crate::shared::ui::target::Target;
    use iot_core::ui::{Style, Ui};

    fn frame(style: Style) -> iot_core::ui::Layout {
        let mut ui = crate::shared::surface::headless();
        ui.node(style);
        crate::shared::surface::finish(&mut ui);
        ui.geometry()
    }

    fn tap(x: u16, y: u16) -> InputIntent {
        InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Tap {
                id: 0,
                x,
                y,
                held_ms: 10,
                at_ms: 20,
            }),
        }
    }

    #[test]
    fn a_plain_tag_answers_a_tap_with_its_own_tag() {
        let layout = frame(Style::new().width(100).height(100).tag(7));
        let op = tap(10, 10);
        let target = Target::new(&layout);
        assert_eq!(
            claim(&op, &target),
            Some(GestureIntent::Tap { tag: 7, value: 0 })
        );
    }

    #[test]
    fn a_press_on_a_plain_tag_waits_for_the_lift() {
        let layout = frame(Style::new().width(100).height(100).tag(7));
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Press {
                id: 0,
                x: 10,
                y: 10,
            }),
        };
        let target = Target::new(&layout);
        assert_eq!(claim(&op, &target), None);
    }

    #[test]
    fn a_row_family_turns_the_point_into_its_row() {
        let layout = frame(Style::new().width(100).height(80).tag(9).interact(
            role::TIMELINE,
            4,
            0,
        ));
        let op = tap(10, 10);
        let target = Target::new(&layout);
        assert_eq!(
            claim(&op, &target),
            Some(GestureIntent::Tap { tag: 9, value: 0 })
        );
    }

    #[test]
    fn a_modal_layer_swallows_a_tap_it_does_not_answer() {
        let mut ui = crate::shared::surface::headless();
        ui.node(Style::new().width(100).height(100).tag(7));
        ui.node(
            Style::new()
                .at(Rect::new(0, 0, 100, 100))
                .z_index(10)
                .tag(8)
                .interact(role::TABLE, 0, 0),
        );
        crate::shared::surface::finish(&mut ui);
        let layout = ui.geometry();
        let op = tap(2, 2);
        let target = Target::new(&layout);
        assert_eq!(
            claim(&op, &target),
            None,
            "the page under the card stays out"
        );
    }

    #[test]
    fn a_held_finger_reads_the_control_it_landed_on() {
        let layout = frame(
            Style::new()
                .width(100)
                .height(100)
                .tag(7)
                .interact(role::POINT, 0, 0),
        );
        let op = tap(10, 10);
        let target = Target::with_held(&layout, 7);
        assert_eq!(
            claim(&op, &target),
            Some(GestureIntent::Tap { tag: 7, value: 0 })
        );
    }

    fn _unused(_: Ui<'_, '_>) {}
}
