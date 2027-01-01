//! The arms of a union that hold another value of it in place.
//!
//! `type Pair = number | [Pair, Pair]` is an enum one of whose arms is a tuple of two of
//! them. Stored in place such a value would have no size, so the arm holds its tuple behind
//! an `Rc` (`M1(Rc<(Pair, Pair)>)`): a clone of a tree is one count, and a tuple nobody else
//! has is moved out of it without a copy. An arm that reaches the union through a list, a
//! dictionary or an object is behind a pointer already and is stored as any other.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub(crate)` states the visibility the items really have"
)]

use smelt_hir::TypeId;
use smelt_mir::Mir;

/// Whether the arm `member` of `union` is stored behind an `Rc`.
pub(crate) fn is_shared(mir: &Mir, union: TypeId, member: TypeId) -> bool {
    mir.types.arm_holds_union(union, member)
}

/// The type `ty` of the arm `member` of `union`, as the enum stores it.
pub(crate) fn stored_type(mir: &Mir, (union, member): (TypeId, TypeId), ty: String) -> String {
    if is_shared(mir, union, member) {
        format!("::std::rc::Rc<{ty}>")
    } else {
        ty
    }
}

/// `held`, a value of the arm `member` of `union`, as the enum stores it.
pub(crate) fn stored(mir: &Mir, (union, member): (TypeId, TypeId), held: &str) -> String {
    if is_shared(mir, union, member) {
        format!("::std::rc::Rc::new({held})")
    } else {
        held.to_owned()
    }
}

/// `read`, which uses up the value of the arm `member` of `union` that the pattern bound as
/// `bound`.
pub(crate) fn taken(
    mir: &Mir,
    (union, member): (TypeId, TypeId),
    bound: &str,
    read: &str,
) -> String {
    if is_shared(mir, union, member) {
        format!("{{ let {bound} = ::std::rc::Rc::unwrap_or_clone({bound}); {read} }}")
    } else {
        read.to_owned()
    }
}

/// The reference `bound` to the arm `member` of `union` as one to the value it holds: a
/// trait's function named by path takes no other.
pub(crate) fn lent(mir: &Mir, (union, member): (TypeId, TypeId), bound: &str) -> String {
    if is_shared(mir, union, member) {
        format!("&**{bound}")
    } else {
        bound.to_owned()
    }
}

/// The variant `name` as a function that makes the enum of a value of the arm `member` of
/// `union`.
pub(crate) fn constructor(mir: &Mir, (union, member): (TypeId, TypeId), name: &str) -> String {
    if is_shared(mir, union, member) {
        format!("|smelt_arm| {name}(::std::rc::Rc::new(smelt_arm))")
    } else {
        name.to_owned()
    }
}
