//! The panel's words: the language, the product copy, and the fixed words no language moves.

mod en;
pub mod lang;
pub mod msg;
pub mod words;
mod zh_hans;
mod zh_hant;

pub use self::lang::Lang;
pub use self::msg::Msg;
