//! The page's gesture layers, in one order: the source already holding the finger, then a
//! fresh hit read through whatever is on top. The scroll box takes what no source claims.

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::ui::source::GestureSource;
use crate::shared::ui::target::Target;

/// One page's sources, drawn topmost first. A held finger only reaches the sources that hold
/// it, so a second finger cannot answer for the first one's drag.
pub fn sample_layers(
    sources: &[&dyn GestureSource],
    op: &InputIntent,
    target: &Target,
) -> Option<GestureIntent> {
    if let Some(id) = op
        .id()
        .filter(|id| sources.iter().any(|source| source.captured(*id)))
    {
        return sources
            .iter()
            .filter(|source| source.captured(id))
            .find_map(|source| source.held(op, target));
    }
    sources.iter().find_map(|source| source.fresh(op, target))
}

/// The same order for a page with one source.
pub fn sample(
    source: &dyn GestureSource,
    op: &InputIntent,
    target: &Target,
) -> Option<GestureIntent> {
    sample_layers(&[source], op, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iot_core::drivers::input::{GestureEvent, InputEvent};
    use iot_core::ui::Layout;

    #[derive(Clone, Copy)]
    struct Probe {
        captures: Option<u8>,
        fresh: Option<u16>,
        held: Option<u16>,
    }

    impl GestureSource for Probe {
        fn captured(&self, id: u8) -> bool {
            self.captures == Some(id)
        }

        fn held(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
            self.held.map(|value| GestureIntent::Tap { tag: 1, value })
        }

        fn fresh(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
            self.fresh.map(|value| GestureIntent::Tap { tag: 2, value })
        }
    }

    const NONE: Probe = Probe {
        captures: None,
        fresh: None,
        held: None,
    };

    fn input(id: u8) -> InputIntent {
        InputIntent {
            source: 0,
            event: InputEvent::Gesture(GestureEvent::Press { id, x: 0, y: 0 }),
        }
    }

    #[test]
    fn a_fresh_finger_is_answered_by_the_topmost_source_that_wants_it() {
        let op = input(0);
        let target = Target::new(&Layout::EMPTY, &op.event);
        let second = Probe {
            fresh: Some(1),
            ..NONE
        };
        let third = Probe {
            fresh: Some(9),
            ..NONE
        };
        let sources: [&dyn GestureSource; 3] = [&NONE, &second, &third];
        assert_eq!(
            sample_layers(&sources, &op, &target),
            Some(GestureIntent::Tap { tag: 2, value: 1 })
        );
    }

    #[test]
    fn a_held_finger_reaches_only_the_source_that_captured_it() {
        let op = input(3);
        let target = Target::new(&Layout::EMPTY, &op.event);
        let second = Probe {
            captures: Some(3),
            held: Some(2),
            ..NONE
        };
        let third = Probe {
            held: Some(3),
            ..NONE
        };
        let sources: [&dyn GestureSource; 3] = [&NONE, &second, &third];
        assert_eq!(
            sample_layers(&sources, &op, &target),
            Some(GestureIntent::Tap { tag: 1, value: 2 })
        );
        assert_eq!(sample_layers(&sources, &input(4), &target), None);
    }

    #[test]
    fn a_reference_forwards_to_its_source() {
        let op = input(1);
        let target = Target::new(&Layout::EMPTY, &op.event);
        let probe = Probe {
            captures: Some(1),
            held: Some(5),
            ..NONE
        };
        let source = &probe;
        assert_eq!(
            sample(&source, &op, &target),
            Some(GestureIntent::Tap { tag: 1, value: 5 })
        );
    }
}
