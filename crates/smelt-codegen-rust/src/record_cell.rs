//! The cell of a reference record: what the handle `Name(Rc<..>)` shares.
//!
//! One place says how a record's fields are stored, so that the code that names the
//! type of a cell (to tell which record an object is) and the code that makes one agree.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate root and the emitter shards"
)]

/// The Rust type of the cell of the record `name` at the arguments `args` (`<T>`, or
/// nothing).
pub(crate) fn cell_type(name: &str, args: &str) -> String {
    format!("::std::cell::RefCell<{name}Inner{args}>")
}

/// A new cell, shared by the handles that will be cloned from the first one, whose
/// record is `inner`.
pub(crate) fn new_shared_cell(inner: &str) -> String {
    format!("::std::rc::Rc::new(::std::cell::RefCell::new({inner}))")
}
