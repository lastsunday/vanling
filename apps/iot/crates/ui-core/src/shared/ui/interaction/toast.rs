//! A short queue of timed notices: the page pushes, the clock pops.

use crate::shared::intent::GestureIntent;
use crate::shared::ui::interaction::controller::{Controller, EventResult};
use crate::shared::ui::widgets::toast::Tone;

const CAPACITY: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: &'static [u8],
    pub action: &'static [u8],
    pub action_tag: u16,
    pub tone: Tone,
    remaining_ms: u16,
}

impl Notice {
    pub const fn new(text: &'static [u8], tone: Tone, ms: u16) -> Self {
        Self {
            text,
            action: b"",
            action_tag: 0,
            tone,
            remaining_ms: if ms == 0 { 1 } else { ms },
        }
    }

    pub const fn action(mut self, label: &'static [u8], tag: u16) -> Self {
        self.action = label;
        self.action_tag = tag;
        self
    }

    pub const fn remaining_ms(&self) -> u16 {
        self.remaining_ms
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToastHost {
    dismiss: u16,
    queue: [Option<Notice>; CAPACITY],
    head: u8,
    len: u8,
}

impl ToastHost {
    pub const fn new(dismiss: u16) -> Self {
        Self {
            dismiss,
            queue: [None; CAPACITY],
            head: 0,
            len: 0,
        }
    }

    /// The queue holds the newest notices; a full host drops the one on screen.
    pub fn push(&mut self, notice: Notice) {
        if usize::from(self.len) == CAPACITY {
            self.pop();
        }
        let tail = (usize::from(self.head) + usize::from(self.len)) % CAPACITY;
        self.queue[tail] = Some(notice);
        self.len += 1;
    }

    pub fn current(&self) -> Option<Notice> {
        self.queue[usize::from(self.head)]
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn dismiss(&mut self) {
        self.pop();
    }

    pub fn clear(&mut self) {
        self.queue = [None; CAPACITY];
        self.head = 0;
        self.len = 0;
    }

    pub fn pop(&mut self) {
        if self.len == 0 {
            return;
        }
        self.queue[usize::from(self.head)] = None;
        self.head = (usize::from(self.head) + 1) as u8 % CAPACITY as u8;
        self.len -= 1;
    }
}

impl Controller for ToastHost {
    fn handle_event(&mut self, intent: &GestureIntent) -> EventResult {
        let GestureIntent::Tap { tag, .. } = *intent else {
            return EventResult::Ignored;
        };
        if self.current().is_some() && tag == self.dismiss {
            self.pop();
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn tick(&mut self, step_ms: u16) {
        let Some(notice) = self.current() else {
            return;
        };
        let left = notice.remaining_ms.saturating_sub(step_ms);
        if left == 0 {
            self.pop();
        } else {
            self.queue[usize::from(self.head)] = Some(Notice {
                remaining_ms: left,
                ..notice
            });
        }
    }

    fn reset(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Rect;

    fn notice(text: &'static [u8], ms: u16) -> Notice {
        Notice::new(text, Tone::Info, ms)
    }

    fn tap(tag: u16) -> GestureIntent {
        GestureIntent::Tap {
            id: 0,
            tag,
            value: 0,
            rect: Rect::default(),
        }
    }

    #[test]
    fn the_queue_shows_the_oldest_and_expires_it() {
        let mut host = ToastHost::new(9);
        host.push(notice(b"one", 100));
        host.push(notice(b"two", 100));
        assert_eq!(host.current().unwrap().text, b"one");
        host.tick(99);
        assert_eq!(host.current().unwrap().text, b"one");
        host.tick(1);
        assert_eq!(host.current().unwrap().text, b"two");
        host.tick(100);
        assert!(host.is_empty());
    }

    #[test]
    fn a_full_queue_drops_the_one_on_screen() {
        let mut host = ToastHost::new(9);
        for text in [b"a", b"b", b"c", b"d", b"e"] {
            host.push(Notice::new(text, Tone::Info, 100));
        }
        assert_eq!(host.current().unwrap().text, b"b");
    }

    #[test]
    fn the_dismiss_tag_pops_only_while_a_notice_is_up() {
        let mut host = ToastHost::new(9);
        assert!(!host.handle_event(&tap(9)).is_handled());
        host.push(notice(b"one", 100));
        assert!(!host.handle_event(&tap(8)).is_handled());
        assert!(host.handle_event(&tap(9)).is_handled());
        assert!(host.is_empty());
    }

    #[test]
    fn reset_drops_the_queue() {
        let mut host = ToastHost::new(9);
        host.push(notice(b"one", 100));
        host.reset();
        assert!(host.is_empty());
    }
}
