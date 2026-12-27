//! Switch, checkbox and radio: the same two-node shape with a different mark.

use crate::ui::panel::TOUCH_MIN;
use crate::ui::{NodeId, SemanticKind, SemanticMark, Style, Ui, Widget};

use crate::shared::ui::foundation::state::State;
use crate::shared::ui::foundation::theme::Theme;

#[derive(Clone, Copy, Debug)]
pub struct Switch {
    on: bool,
    state: State,
    tag: u16,
    theme: Option<&'static Theme>,
}

impl Switch {
    pub const fn new(on: bool) -> Self {
        Self {
            on,
            state: State::NONE,
            tag: 0,
            theme: None,
        }
    }

    pub const fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for Switch {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let off = self.state.has(State::DISABLED);
        let track = if off {
            theme.muted
        } else if self.on {
            theme.accent
        } else {
            theme.muted
        };
        let track = ui.color(track);
        let knob = ui.color(if off { theme.muted } else { theme.foreground });
        let left = if self.on { 20 } else { 2 };
        let id = ui.stack(
            Style::new()
                .size(TOUCH_MIN as i16, TOUCH_MIN as i16)
                .tag(self.tag),
            |ui| {
                ui.stack(
                    Style::new()
                        .absolute()
                        .left(4)
                        .top(12)
                        .width(36)
                        .height(20)
                        .background(track)
                        .bordered(),
                    |ui| {
                        ui.node(
                            Style::new()
                                .absolute()
                                .left(left)
                                .top(2)
                                .size(14, 14)
                                .background(knob),
                        );
                    },
                );
            },
        );
        ui.mark_semantic(
            id,
            SemanticMark::new(SemanticKind::Switch)
                .value(i32::from(self.on))
                .selected(self.on)
                .disabled(off),
        );
        id
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Checkbox {
    checked: bool,
    state: State,
    tag: u16,
    theme: Option<&'static Theme>,
}

impl Checkbox {
    pub const fn new(checked: bool) -> Self {
        Self {
            checked,
            state: State::NONE,
            tag: 0,
            theme: None,
        }
    }

    pub const fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for Checkbox {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let disabled = self.state.has(State::DISABLED);
        let edge = ui.color(if disabled {
            theme.muted
        } else if self.checked {
            theme.accent
        } else {
            theme.muted
        });
        let mark = ui.color(if disabled { theme.muted } else { theme.accent });
        let id = ui.stack(
            Style::new()
                .size(TOUCH_MIN as i16, TOUCH_MIN as i16)
                .tag(self.tag),
            |ui| {
                ui.stack(
                    Style::new()
                        .absolute()
                        .left(14)
                        .top(14)
                        .size(16, 16)
                        .bordered()
                        .color(edge),
                    |ui| {
                        if self.checked {
                            ui.text(
                                b"x",
                                Style::new().absolute().left(4).top(1).nowrap().color(mark),
                            );
                        }
                    },
                );
            },
        );
        ui.mark_semantic(
            id,
            SemanticMark::new(SemanticKind::Checkbox)
                .value(i32::from(self.checked))
                .selected(self.checked)
                .disabled(disabled),
        );
        id
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Radio {
    selected: bool,
    state: State,
    tag: u16,
    theme: Option<&'static Theme>,
}

impl Radio {
    pub const fn new(selected: bool) -> Self {
        Self {
            selected,
            state: State::NONE,
            tag: 0,
            theme: None,
        }
    }

    pub const fn state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    pub const fn tag(mut self, tag: u16) -> Self {
        self.tag = tag;
        self
    }
}

impl Widget for Radio {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let theme = self.theme.unwrap_or_else(|| Theme::of(ui.screen().theme));
        let disabled = self.state.has(State::DISABLED);
        let edge = ui.color(if disabled {
            theme.muted
        } else if self.selected {
            theme.accent
        } else {
            theme.muted
        });
        let dot = ui.color(if disabled { theme.muted } else { theme.accent });
        let id = ui.stack(
            Style::new()
                .size(TOUCH_MIN as i16, TOUCH_MIN as i16)
                .tag(self.tag),
            |ui| {
                ui.stack(
                    Style::new()
                        .absolute()
                        .left(14)
                        .top(14)
                        .size(16, 16)
                        .bordered()
                        .color(edge),
                    |ui| {
                        if self.selected {
                            ui.node(
                                Style::new()
                                    .absolute()
                                    .left(5)
                                    .top(5)
                                    .size(6, 6)
                                    .background(dot),
                            );
                        }
                    },
                );
            },
        );
        ui.mark_semantic(
            id,
            SemanticMark::new(SemanticKind::Radio)
                .value(i32::from(self.selected))
                .selected(self.selected)
                .disabled(disabled),
        );
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::surface::{finish, headless};

    fn side(widget: impl Widget) -> (i32, i32) {
        let mut ui = headless();
        widget.build(&mut ui);
        finish(&mut ui);
        let rect = ui.geometry().rect(1).expect("the toggle was laid out");
        (rect.w, rect.h)
    }

    #[test]
    fn every_toggle_answers_a_full_touch_target() {
        let min = TOUCH_MIN as i32;
        assert_eq!(side(Switch::new(true).tag(1)), (min, min));
        assert_eq!(side(Checkbox::new(true).tag(1)), (min, min));
        assert_eq!(side(Radio::new(true).tag(1)), (min, min));
    }
}
