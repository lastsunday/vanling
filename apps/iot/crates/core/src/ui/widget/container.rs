//! The layout containers as values: each wraps one existing `Ui` declaration.

use super::{Children, Widget};
use crate::ui::{NodeId, Style, Ui};

macro_rules! container {
    ($name:ident, $method:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug)]
        pub struct $name<C> {
            style: Style,
            children: C,
        }

        impl<C> $name<C> {
            pub const fn new(style: Style, children: C) -> Self {
                Self { style, children }
            }
        }

        impl<C: Children> Widget for $name<C> {
            fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
                let Self { style, children } = self;
                ui.$method(style, move |ui| children.build(ui))
            }
        }
    };
}

container!(Column, column, "Children stacked down the page.");
container!(Row, row, "Children laid left to right.");
container!(Stack, stack, "Children on top of each other.");
container!(Wrap, wrap, "Children flowed onto more than one line.");
container!(ScrollView, scroll, "Children in the page's scroll box.");
