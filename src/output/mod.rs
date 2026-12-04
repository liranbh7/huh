//! Turning resolver results into human-readable text.
//!
//! `format` has the table renderer and unit formatting; `print` implements
//! `Display` for each resolver's `Info`.

pub mod format;
mod print;
