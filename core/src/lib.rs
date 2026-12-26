//! The engine behind Found: listing, sorting, searching, sizing and moving
//! files. It knows nothing about windows or widgets. Each platform's app talks
//! to it through the C interface in [`ffi`], declared in
//! `include/found_core.h`.

pub mod batch_rename;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod fuzzy;
pub mod job;
pub mod listing;
pub mod name;
pub mod ops;
pub mod search;
pub mod size;
pub mod sys;
