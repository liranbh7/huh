//! Resolvers: one strategy per input type.
//!
//! Each module exposes a typed `resolve(input) -> Result<Info, Error>` for
//! direct use and tests, plus a unit struct implementing [`Resolver`] so
//! callers can treat every resolver uniformly.

use std::fmt::Display;

pub mod binary;
pub mod device;
pub mod net;
pub mod pid;
pub mod processname;

/// A resolver failure. The message is for diagnostics; huh only reports which
/// input types yielded no results.
pub type Error = String;

/// A resolved result, ready to be printed.
pub type Report = Box<dyn Display>;

/// The strategy interface: turns an input string into a printable report.
pub trait Resolver {
    /// Short name used in messages, e.g. "port".
    fn name(&self) -> &'static str;

    /// Resolves `input`, or fails if it does not describe a live thing of
    /// this kind (e.g. a port nobody is listening on).
    fn resolve(&self, input: &str) -> Result<Report, Error>;
}
