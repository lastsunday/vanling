//! One gesture source: a widget or a page that owns a layer of the input and answers it.

use core::marker::PhantomData;

use iot_core::drivers::input::{GestureEvent, InputEvent};
use iot_core::ui::Hit;

use crate::shared::intent::{GestureIntent, InputIntent};
use crate::shared::ui::tag::Tag;
use crate::shared::ui::target::Target;

/// A layer of the page's input. A page lists its sources in drawing order; the route asks
/// the sources holding the finger first, then every source for a fresh hit.
pub trait GestureSource {
    /// The source holds this finger already.
    fn captured(&self, _id: u8) -> bool {
        false
    }

    /// What the held finger's next sample means.
    fn held(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        None
    }

    /// What a fresh finger on this source means; `None` hands it to the next source.
    fn fresh(&self, _op: &InputIntent, _target: &Target) -> Option<GestureIntent> {
        None
    }
}

/// A tap's hit and the point inside it.
pub fn tap_point(target: &Target<'_>, op: &InputIntent) -> Option<(Hit, i32, i32)> {
    let InputEvent::Gesture(GestureEvent::Tap { x, y, .. }) = op.event else {
        return None;
    };
    Some((target.hit()?, i32::from(x), i32::from(y)))
}

/// The same read, only when the tap landed on `tag`.
pub fn tap_on(target: &Target<'_>, op: &InputIntent, tag: u16) -> Option<(Hit, i32, i32)> {
    let (hit, x, y) = tap_point(target, op)?;
    (hit.tag == tag).then_some((hit, x, y))
}

/// A tap on any tagged control: the page reads the tag itself.
#[derive(Clone, Copy, Debug, Default)]
pub struct AnyTag;

impl GestureSource for AnyTag {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        tap_point(target, op)?;
        Some(GestureIntent::Tap {
            tag: target.tag()?,
            value: 0,
        })
    }
}

/// A tap on one of `A`'s tags.
#[derive(Clone, Copy, Debug)]
pub struct Tags<A>(PhantomData<A>);

impl<A> Tags<A> {
    pub const NEW: Self = Self(PhantomData);
}

impl<A> Default for Tags<A> {
    fn default() -> Self {
        Self::NEW
    }
}

impl<A: Tag> GestureSource for Tags<A> {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        tap_point(target, op)?;
        let tag = target.tag()?;
        A::from_tag(tag)?;
        Some(GestureIntent::Tap { tag, value: 0 })
    }
}

/// A tap anywhere on one control.
#[derive(Clone, Copy, Debug)]
pub struct Single {
    tag: u16,
}

impl Single {
    pub const fn new(tag: u16) -> Self {
        Self { tag }
    }
}

impl GestureSource for Single {
    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        tap_on(target, op, self.tag)?;
        Some(GestureIntent::Tap {
            tag: self.tag,
            value: 0,
        })
    }
}

impl<T: GestureSource + ?Sized> GestureSource for &T {
    fn captured(&self, id: u8) -> bool {
        (**self).captured(id)
    }

    fn held(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        (**self).held(op, target)
    }

    fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
        (**self).fresh(op, target)
    }
}

macro_rules! tuple_source {
    ($($index:tt => $source:ident),+) => {
        impl<$($source: GestureSource),+> GestureSource for ($($source,)+) {
            fn captured(&self, id: u8) -> bool {
                false $(|| self.$index.captured(id))+
            }

            fn held(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
                let id = op.id()?;
                let mut answer: Option<GestureIntent> = None;
                $(
                    if answer.is_none() && self.$index.captured(id) {
                        answer = self.$index.held(op, target);
                    }
                )+
                answer
            }

            fn fresh(&self, op: &InputIntent, target: &Target) -> Option<GestureIntent> {
                let mut answer: Option<GestureIntent> = None;
                $(
                    if answer.is_none() {
                        answer = self.$index.fresh(op, target);
                    }
                )+
                answer
            }
        }
    };
}

tuple_source!(0 => A, 1 => B);
tuple_source!(0 => A, 1 => B, 2 => C);
tuple_source!(0 => A, 1 => B, 2 => C, 3 => D);
tuple_source!(0 => A, 1 => B, 2 => C, 3 => D, 4 => E);
tuple_source!(0 => A, 1 => B, 2 => C, 3 => D, 4 => E, 5 => F);
tuple_source!(0 => A, 1 => B, 2 => C, 3 => D, 4 => E, 5 => F, 6 => G);
tuple_source!(0 => A, 1 => B, 2 => C, 3 => D, 4 => E, 5 => F, 6 => G, 7 => H);
