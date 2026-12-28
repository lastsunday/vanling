//! The widget vocabulary: components, page furniture, drawing primitives, and the input path.

#[cfg(feature = "page-model")]
pub mod draw;
pub mod foundation;
pub mod interaction;
#[cfg(feature = "page-model")]
pub mod layout;
#[cfg(feature = "page-model")]
pub mod widgets;
