//! What a page's components are: values that declare themselves into the tree.

mod container;
mod leaf;

pub use container::{Column, Row, ScrollView, Stack, Wrap};
pub use leaf::{Node, Spacer, Text};

use super::declare::Ui;
use super::layout::NodeId;

/// A component that declares itself into a page's tree and hands back its root.
pub trait Widget {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId;
}

/// The children of a container: one widget, a tuple of them, or a collection.
pub trait Children {
    fn build(self, ui: &mut Ui<'_, '_>);

    /// Stretches this widget's root to the parent's full content width.
    fn fill(self) -> Fill<Self>
    where
        Self: Widget + Sized,
    {
        Fill(self)
    }

    /// Takes an equal share of the free main-axis space in a flex row or column.
    fn flex(self) -> Flex<Self>
    where
        Self: Widget + Sized,
    {
        Flex(self)
    }

    /// Pins this widget's root width to a share of its parent's content width.
    fn share(self, percent: i16) -> Share<Self>
    where
        Self: Widget + Sized,
    {
        Share {
            widget: self,
            percent,
        }
    }
}

/// A widget whose root width follows its parent's content box.
#[derive(Clone, Copy, Debug)]
pub struct Fill<W>(pub W);

impl<W: Widget> Widget for Fill<W> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let id = self.0.build(ui);
        ui.update_style(id, |style| {
            style.width = super::layout::Length::Percent(100)
        });
        id
    }
}

/// A widget that grows into a flex container's free space from a zero basis.
#[derive(Clone, Copy, Debug)]
pub struct Flex<W>(pub W);

impl<W: Widget> Widget for Flex<W> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let id = self.0.build(ui);
        ui.update_style(id, |style| {
            style.width = super::layout::Length::Auto;
            style.grow = 1;
            style.shrink = 0;
            style.basis = super::layout::Length::Px(0);
        });
        id
    }
}

/// A widget whose root width is a percentage of its parent's content box.
#[derive(Clone, Copy, Debug)]
pub struct Share<W> {
    widget: W,
    percent: i16,
}

impl<W: Widget> Widget for Share<W> {
    fn build(self, ui: &mut Ui<'_, '_>) -> NodeId {
        let id = self.widget.build(ui);
        ui.update_style(id, |style| {
            style.width = super::layout::Length::Percent(self.percent)
        });
        id
    }
}

impl<W: Widget> Children for W {
    fn build(self, ui: &mut Ui<'_, '_>) {
        Widget::build(self, ui);
    }
}

impl Children for () {
    fn build(self, _: &mut Ui<'_, '_>) {}
}

impl<W: Children> Children for Option<W> {
    fn build(self, ui: &mut Ui<'_, '_>) {
        if let Some(child) = self {
            child.build(ui);
        }
    }
}

/// `if`/`else` and two-arm `match`: only the taken side is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Either<A, B> {
    Left(A),
    Right(B),
}

impl<A, B> Either<A, B> {
    /// `if`/`else` as a value: both arms are built as values, one of them becomes the tree.
    pub fn new(cond: bool, left: A, right: B) -> Self {
        if cond {
            Self::Left(left)
        } else {
            Self::Right(right)
        }
    }
}

impl<A: Children, B: Children> Children for Either<A, B> {
    fn build(self, ui: &mut Ui<'_, '_>) {
        match self {
            Self::Left(child) => child.build(ui),
            Self::Right(child) => child.build(ui),
        }
    }
}

/// A `for` loop over any iterator; the closure returns one or more children per item.
pub struct Each<I, F> {
    items: I,
    make: F,
}

impl<I, F> Each<I, F> {
    pub const fn new(items: I, make: F) -> Self {
        Self { items, make }
    }
}

impl<I, F, W> Children for Each<I, F>
where
    I: IntoIterator,
    F: FnMut(<I as IntoIterator>::Item) -> W,
    W: Children,
{
    fn build(self, ui: &mut Ui<'_, '_>) {
        let Self { items, mut make } = self;
        for item in items {
            make(item).build(ui);
        }
    }
}

macro_rules! tuple_children {
    ($($ty:ident $idx:tt),+) => {
        impl<$($ty: Children),+> Children for ($($ty,)+) {
            fn build(self, ui: &mut Ui<'_, '_>) {
                $(self.$idx.build(ui);)+
            }
        }
    };
}

tuple_children!(A 0);
tuple_children!(A 0, B 1);
tuple_children!(A 0, B 1, C 2);
tuple_children!(A 0, B 1, C 2, D 3);
tuple_children!(A 0, B 1, C 2, D 3, E 4);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15, Q 16);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15, Q 16, R 17);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15, Q 16, R 17, S 18);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15, Q 16, R 17, S 18, T 19);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15, Q 16, R 17, S 18, T 19, U 20);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15, Q 16, R 17, S 18, T 19, U 20, V 21);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15, Q 16, R 17, S 18, T 19, U 20, V 21, W 22);
tuple_children!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11, M 12, N 13, O 14, P 15, Q 16, R 17, S 18, T 19, U 20, V 21, W 22, X 23);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{PaintScreen, Style};

    fn page() -> Ui<'static, 'static> {
        Ui::headless(40, 30, PaintScreen::default())
    }

    #[test]
    fn nested_containers_declare_the_same_tree_as_closures() {
        let mut values = page();
        values.add(Column::new(
            Style::new(),
            (Text::new(b"a", Style::new()), Row::new(Style::new(), ())),
        ));

        let mut closures = page();
        closures.column(Style::new(), |ui| {
            ui.text(b"a", Style::new());
            ui.row(Style::new(), |_| {});
        });

        assert_eq!(values.node_count(), closures.node_count());
        assert_eq!(values.text_bytes(), closures.text_bytes());
    }

    #[test]
    fn a_branch_builds_only_the_side_it_takes() {
        let mut ui = page();
        ui.add(Column::new(
            Style::new(),
            Either::new(
                true,
                Text::new(b"left", Style::new()),
                Text::new(b"right", Style::new()),
            ),
        ));
        assert_eq!(ui.text_bytes(), 4);
    }

    #[test]
    fn an_absent_child_does_not_take_a_node() {
        let mut absent = page();
        absent.add(Column::new(Style::new(), None::<Text>));

        let mut empty = page();
        empty.add(Column::new(Style::new(), ()));

        assert_eq!(absent.node_count(), empty.node_count());
    }

    #[test]
    fn either_builds_one_arm_only() {
        for left in [true, false] {
            let mut ui = page();
            ui.add(Column::new(
                Style::new(),
                Either::new(
                    left,
                    Text::new(b"left", Style::new()),
                    (
                        Text::new(b"right", Style::new()),
                        Text::new(b"!", Style::new()),
                    ),
                ),
            ));
            assert_eq!(ui.node_count(), if left { 3 } else { 4 });
        }
    }

    #[test]
    fn each_builds_one_child_per_item() {
        let mut ui = page();
        ui.add(Column::new(
            Style::new(),
            Each::new(0..3, |_| Text::new(b"x", Style::new())),
        ));
        assert_eq!(ui.node_count(), 5);
    }
}
