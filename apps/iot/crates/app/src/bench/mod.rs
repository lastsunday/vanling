//! Bench-only drivers: probe bodies and the panel replay. `replay` is the panel's own control
//! path, selected by `panel-bench`; the product frame loop never names it.

pub mod probe;
#[cfg(feature = "localpage")]
pub(crate) mod replay;

#[cfg(feature = "localpage")]
pub use self::replay::run;
