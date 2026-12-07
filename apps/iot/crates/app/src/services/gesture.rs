//! The page's input stage, read from the frame: the tree says which control a finger reached
//! and what it offers, so no page keeps a list of sources. A held finger stays with the
//! control it landed on. Each role's geometry lives in the component that declared it.

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::Hit;

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::ui::foundation::role;
use crate::shared::ui::interaction::input::{id, tap};
use crate::shared::ui::interaction::target::Target;
use crate::shared::ui::widgets::keyboard;
use crate::shared::ui::widgets::{
    calendar, candidates, carousel, chart, color_picker, context_menu, dialog, dots, field,
    heatmap, keypad, pager, picker, popup_menu, rating, reorderable_list, sheet, table, tables,
    timeline, tree_view, wheel,
};

/// The intent this input asks for, or `None` when the frame offers nothing for it. A box that
/// does not answer a press still stops a higher one from looking lower when it floats.
pub fn claim(op: &InputIntent, target: &Target) -> Option<GestureIntent> {
    if let Some(hit) = target.held() {
        return resolve(hit, &op.event);
    }
    let (x, y) = crate::shared::ui::interaction::target::point(&op.event)?;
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

type Resolver = fn(Hit, &GestureEvent) -> Option<GestureIntent>;

/// The one manifest: a role names the component that reads it. Zero is a plain tag.
fn resolver(role: u16) -> Option<Resolver> {
    Some(match role {
        role::TABLE => table::resolve,
        role::TIMELINE => timeline::resolve,
        role::TREE => tree_view::resolve,
        role::TREE_ROW => tables::resolve_tree,
        role::CHART => chart::resolve,
        role::CALENDAR => calendar::resolve,
        role::RATING => rating::resolve,
        role::DOTS => dots::resolve,
        role::HEATMAP => heatmap::resolve,
        role::KEYPAD => keypad::Keypad::resolve,
        role::KEYBOARD => keyboard::resolve,
        role::TEXT => field::resolve,
        role::CANDIDATE => candidates::resolve,
        role::WHEEL => wheel::resolve,
        role::POINT => color_picker::resolve,
        role::HANDLE => reorderable_list::resolve,
        role::MENU => popup_menu::resolve,
        role::CONTEXT_MENU => context_menu::resolve,
        role::SHEET => sheet::resolve,
        role::DIALOG => dialog::resolve,
        role::PICKER_DATE | role::PICKER_TIME | role::PICKER_MONTH => picker::resolve,
        role::PAGER => pager::resolve,
        role::CAROUSEL => carousel::resolve,
        _ => return None,
    })
}

fn resolve(hit: Hit, event: &InputEvent) -> Option<GestureIntent> {
    let InputEvent::Gesture(gesture) = event else {
        return None;
    };
    match resolver(hit.interaction.role) {
        Some(read) => read(hit, gesture),
        None => match gesture {
            GestureEvent::LongPress { x, y, .. } => Some(GestureIntent::Hold {
                id: id(gesture),
                tag: hit.tag,
                x: *x,
                y: *y,
                rect: hit.rect,
            }),
            _ => tap(gesture, |_, _| Some(())).map(|()| GestureIntent::Tap {
                id: id(gesture),
                tag: hit.tag,
                value: 0,
                rect: hit.rect,
            }),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::ui::foundation::role;
    use crate::shared::ui::interaction::target::Target;
    use iot_core::ui::{Rect, Style, Ui};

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
            Some(GestureIntent::Tap {
                id: 0,
                tag: 7,
                value: 0,
                rect: layout.rect(7).unwrap(),
            })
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
    fn a_long_press_on_a_plain_tag_reaches_the_field_under_it() {
        let layout = frame(Style::new().width(100).height(100).tag(7));
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::LongPress {
                id: 0,
                x: 10,
                y: 20,
                held_ms: 600,
            }),
        };
        let target = Target::new(&layout);
        assert_eq!(
            claim(&op, &target),
            Some(GestureIntent::Hold {
                id: 0,
                tag: 7,
                x: 10,
                y: 20,
                rect: layout.rect(7).unwrap(),
            })
        );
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
            Some(GestureIntent::Tap {
                id: 0,
                tag: 9,
                value: 0,
                rect: layout.rect(9).unwrap(),
            })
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
    fn a_swipe_that_starts_on_a_field_is_its_lift_not_the_page_flick() {
        let layout = frame(
            Style::new()
                .width(100)
                .height(100)
                .tag(7)
                .interact(role::TEXT, 0, 0),
        );
        let op = InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Swipe {
                id: 0,
                direction: iot_core::drivers::input::SwipeDirection::Left,
                x: 10,
                y: 10,
                end_x: 80,
                end_y: 10,
                held_ms: 100,
                distance_px: 70,
                at_ms: 200,
            }),
        };
        let target = Target::new(&layout);
        assert_eq!(
            claim(&op, &target),
            Some(GestureIntent::Tap {
                id: 0,
                tag: 7,
                value: 0,
                rect: layout.rect(7).unwrap(),
            }),
            "dragging one selection end quickly must not fling the page"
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
            Some(GestureIntent::Tap {
                id: 0,
                tag: 7,
                value: 0,
                rect: layout.rect(7).unwrap(),
            })
        );
    }

    fn _unused(_: Ui<'_, '_>) {}
}
