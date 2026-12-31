//! Class fields that are read, or stand in a default value, before they are set.
//!
//! JavaScript gives an object its fields one by one: until `this.q = ..` runs,
//! `this.q` is `undefined`. The generated struct has every field from the start,
//! so an unset one holds the default of its type. Between classes that name each
//! other that default does not end: `H { q: Q }` and `Q { h: H }` have no value
//! that is not made of a further one.
//!
//! ```ts
//! class Q { constructor(public h: H) {} }
//! class H { q: Q; constructor() { this.q = new Q(this); } }
//! ```
//!
//! A hand-written port says `q: Option<Q>`, and so does this pass:
//!
//! 1. [`construction`]: a field that every way through the constructor stores
//!    before `this` is used for anything else is *settled*. It is part of the
//!    struct literal, and no default is made for it.
//! 2. [`defaults`]: of the fields along which default values lead back to where
//!    they started, every one a constructor leaves unsettled is stored as an
//!    `Option`; then, in declaration order and depth first, every field that
//!    still leads to a type whose default is being made. After that every default
//!    ends, whatever order the program's tables are in.
//! 3. [`reads`]: a read of such a field is `undefined` until it is set. Where the
//!    reader has a place for `undefined` it gets it; anywhere else the read
//!    throws.
//!
//! Only the storage changes. The field keeps the type its source declares in HIR,
//! in every signature and in the typedness report.
//!
//! What 1 and 2 decide is proved in `proofs/src/Default.antt`: a settled field is
//! stored before any read, and after 2 every default ends.

mod construction;
mod defaults;
mod reads;
#[cfg(test)]
mod tests;

#[expect(
    clippy::redundant_pub_crate,
    reason = "shared with an analysis of the finished program, and with no other crate"
)]
pub(crate) use construction::fields_set_before_a_read;

use std::collections::{HashMap, HashSet};

use smelt_hir::{Absence, Symbol, Type};

use crate::Mir;

use super::super::{LowerError, LoweringFacts};

/// Stores the fields that need it as options, puts the settled ones in their
/// struct literal, and gives every read of an unset field JavaScript's behaviour
/// (see the module docs). Keeps `facts` true of the bodies it rewrites.
///
/// # Errors
///
/// A body has more blocks or locals than an id can name.
pub(in crate::lower) fn store_unset_fields(
    mir: &mut Mir,
    facts: &mut LoweringFacts,
) -> Result<(), LowerError> {
    let settled: HashMap<Symbol, HashSet<Symbol>> = mir
        .functions
        .iter()
        .filter_map(|function| construction::settled_fields(mir, function))
        .collect();
    let defaults = defaults::RecordDefaults::of(mir);
    let chosen = defaults.fields_to_unset(mir, &settled);
    retype(mir, &chosen);
    construction::settle_literals(mir, facts, &defaults, &settled).map_err(spanless)?;
    if !chosen.is_empty() {
        mir.clear_index();
        reads::check_reads(mir, facts, &chosen).map_err(spanless)?;
    }
    Ok(())
}

/// Stores each `(record, field)` of `chosen` as an option of its type.
fn retype(mir: &mut Mir, chosen: &HashSet<(Symbol, Symbol)>) {
    let types = &mut mir.types;
    let classes = mir
        .classes
        .iter_mut()
        .map(|class| (class.name, &mut class.fields));
    let interfaces = mir
        .interfaces
        .iter_mut()
        .map(|interface| (interface.name, &mut interface.fields));
    for (record, fields) in classes.chain(interfaces) {
        for field in fields {
            if chosen.contains(&(record, field.name)) {
                field.ty = types.intern(Type::Optional(field.ty, Absence::Undefined));
            }
        }
    }
}

/// A lowering error of the whole program.
const fn spanless(message: String) -> LowerError {
    LowerError {
        message,
        span: None,
    }
}
