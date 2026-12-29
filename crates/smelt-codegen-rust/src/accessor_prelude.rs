//! Record fields stored as accessors (object-literal `get`ters).
//!
//! JavaScript evaluates a getter on every read:
//!
//! ```ts
//! function makeCounter(): Counter {
//!   let value: number | undefined;
//!   return { bump: () => { value = (value ?? 0) + 1; }, get cachedValue() { return value; } };
//! }
//! ```
//!
//! `counter.cachedValue` answers `undefined` before `bump()` and `1` after it.
//! A struct field holding the getter's value at construction froze it at the
//! first value. A hand port stores the getter and calls it on each read, so a
//! record field that some construction site supplies through a getter
//! (`smelt_hir::Crate::accessor_fields`, decided by the frontend) is stored as
//! a `SmeltAccessor<T>` ([`ACCESSOR_TYPE`]) instead of a `T`:
//!
//! * construction from the literal hands the getter closure to
//!   `SmeltAccessor::new`; any other construction (an adapter rebuilding the
//!   record, a `Default`) supplies a plain value through
//!   `SmeltAccessor::constant`;
//! * every read of the field is `.get()`, which runs the getter now —
//!   a direct read, a destructuring, a spread (which copies the current value,
//!   as JavaScript's spread does);
//! * an erasure into `SmeltUnknown` runs nothing: the erased object stores the
//!   getter and the setter (`into_property`);
//! * a write of the field runs the setter, or throws a `TypeError` when the
//!   property has only a getter ([`write_statement`]);
//! * a value the program changed through a copy goes back without a write
//!   ([`store_back_statement`]).
//!
//! Which functions are getters and setters is stated by the program
//! (`Rvalue::AccessorFunction`): a field can hold a function value of the same
//! signature.
//!
//! Records no literal supplies through a getter keep plain fields.

#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible helpers are called from the emitter shards, outside this private module"
)]

use crate::rust::RustExpr;
use smelt_hir::{AccessorHalf, Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField, Place, Rvalue, Statement};

/// The generated accessor storage type.
pub(crate) const ACCESSOR_TYPE: &str = "SmeltAccessor";

/// Whether field `field` of the record named `owner` is stored as an accessor.
pub(crate) fn is_accessor_field(mir: &Mir, owner: Symbol, field: Symbol) -> bool {
    mir.accessor_fields.contains(&(owner, field))
}

/// Whether field `field` of a value of record type `ty` is an accessor.
pub(crate) fn is_accessor_field_of_type(mir: &Mir, ty: TypeId, field: Symbol) -> bool {
    match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => is_accessor_field(mir, *name, field),
        Some(Type::Optional(inner, _)) => is_accessor_field_of_type(mir, *inner, field),
        _ => false,
    }
}

/// The storage type text of an accessor of `value_ty_text`.
pub(crate) fn storage_type_text(value_ty_text: &str) -> String {
    format!("{ACCESSOR_TYPE}<{value_ty_text}>")
}

/// Wraps a plain value as an accessor that answers it.
pub(crate) fn constant_expr(value_text: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{ACCESSOR_TYPE}::constant({value_text})",
        value_text = value_text.delimited()
    ))
}

/// Wraps a getter closure (`Rc<dyn Fn() -> T>`) as an accessor.
pub(crate) fn getter_expr(getter_expr: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{ACCESSOR_TYPE}::new({getter_expr})",
        getter_expr = getter_expr.delimited()
    ))
}

/// Wraps the getter of a class instance whose class is named by `class` (a
/// `&'static str` expression) as an accessor.
pub(crate) fn class_getter_expr(getter: &RustExpr, class: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{ACCESSOR_TYPE}::of_class({getter}, {class})",
        getter = getter.delimited(),
        class = class.delimited()
    ))
}

/// Wraps a getter and a setter closure (`Rc<dyn Fn(T)>`) as an accessor.
pub(crate) fn property_expr(getter: &RustExpr, setter: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{ACCESSOR_TYPE}::property({getter}, {setter})",
        getter = getter.delimited(),
        setter = setter.delimited()
    ))
}

/// The statement writing `value` to the accessor field `property` at `place`. A
/// setter runs once the borrow `place` takes has ended, so it may use the record.
pub(crate) fn write_statement(place: &str, property: &str, value: &RustExpr) -> String {
    format!(
        "{{ let smelt_next_value = {value}; let smelt_put = {place}.put(smelt_next_value); smelt_put.finish({property:?}); }}",
        value = value.delimited()
    )
}

/// Runs the setter of the accessor field `property` at `slot` with `value`, or
/// throws when it has only a getter; `true` when the field holds a value instead.
pub(crate) fn set_expr(slot: &RustExpr, property: &str, value: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{{ let smelt_next_value = {value}; let smelt_accessor = {slot}; smelt_accessor.set({property:?}, smelt_next_value) }}",
        slot = slot.cloned_value().delimited(),
        value = value.delimited()
    ))
}

/// The cell of the object behind the view `handle`, an object of the record
/// `inner` (the Rust type of its cell's content) itself. A view's trait answers
/// the value of a property; its accessor is in the cell.
pub(crate) fn own_cell_expr(handle: &str, inner: &str) -> String {
    format!(
        "{handle}.0.clone().smelt_any().downcast::<::std::cell::RefCell<{inner}>>().expect(\"a literal is an object of its own record\")"
    )
}

/// The statement storing `value`, a copy of what the accessor field at `place`
/// answered that the program changed since, back into it.
pub(crate) fn store_back_statement(place: &str, value: &RustExpr) -> String {
    format!(
        "{{ let smelt_next_value = {value}; {place}.store_back(smelt_next_value); }}",
        value = value.delimited()
    )
}

/// The accessor of `field`, which no literal writes: it answers
/// `value`, and an optional field (`x?: T`) whose value is `None` is a key the
/// record does not have, as an `Option` field's `None` is.
pub(crate) fn stored_expr(mir: &Mir, field: &MirField, value: &RustExpr) -> RustExpr {
    if field.optional && holds_undefined(mir, field.ty) {
        RustExpr::atom(format!(
            "{ACCESSOR_TYPE}::from_option({value})",
            value = value.delimited()
        ))
    } else {
        constant_expr(value)
    }
}

/// Whether an accessor of a field of type `ty` tells an absent key from one
/// holding `undefined` (`SmeltAccessor::is_present`).
pub(crate) fn holds_undefined(mir: &Mir, ty: TypeId) -> bool {
    matches!(
        mir.types.get(ty),
        Some(Type::Optional(_, smelt_hir::Absence::Undefined))
    )
}

/// Whether the program defines a setter an accessor field named `field` can
/// hold: an object literal's or a class's.
pub(crate) fn may_have_setter(mir: &Mir, field: Symbol) -> bool {
    let of_class = mir
        .classes
        .iter()
        .flat_map(|class| &class.descriptors)
        .any(|member| member.name == field && member.setter.is_some());
    let functions = mir.functions.iter().map(|function| &function.blocks);
    let closures = mir.closures.iter().map(|closure| &closure.blocks);
    of_class
        || functions
            .chain(closures)
            .flatten()
            .flat_map(|block| &block.statements)
            .any(|statement| {
                matches!(statement, Statement::AssignPlace {
                    place: Place::Field { field: written, .. },
                    value: Rvalue::AccessorFunction { half: AccessorHalf::Set, .. },
                } if *written == field)
            })
}

/// The conversions between the values of an accessor field and erased ones,
/// each an expression over `smelt_value`.
pub(crate) struct AccessorConversions {
    /// The Rust type of the field's values.
    pub(crate) value_ty: String,
    /// The erased form of a value of the field.
    pub(crate) erase: RustExpr,
    /// The field's value of an erased one.
    pub(crate) recover: RustExpr,
}

/// The property an erased object stores for the accessor `slot`, a getter
/// staying one. A setter ([`may_have_setter`]) needs `recover`, the conversion of
/// a value written through the object.
pub(crate) fn erased_property_expr(
    slot: &RustExpr,
    erase: &RustExpr,
    recover: Option<&RustExpr>,
) -> RustExpr {
    let erased = erase.delimited();
    slot.postfix(recover.map_or_else(
        || format!(".into_property(|smelt_value| {erased})"),
        |conversion| {
            let recovered = conversion.delimited();
            format!(".into_property_with(|smelt_value| {erased}, |smelt_value| {recovered})")
        },
    ))
}

/// The accessor a record gets for the property `key` of the erased object
/// `object` (a `&SmeltObject` expression) when that is a getter: an `Option`.
pub(crate) fn of_object_expr(
    object: &RustExpr,
    key: &str,
    conversions: &AccessorConversions,
) -> RustExpr {
    RustExpr::atom(format!(
        "{ACCESSOR_TYPE}::<{value_ty}>::of_object({object}, {key:?}, |smelt_value| {recover}, |smelt_value| {erase})",
        value_ty = conversions.value_ty,
        object = object.delimited(),
        recover = conversions.recover.delimited(),
        erase = conversions.erase.delimited()
    ))
}

/// The accessor of a record that takes the place of the object whose property had the
/// accessor object `smelt_found`. It holds the record's `cell` weakly, because the record
/// holds it; `record` is the record of the cell `smelt_cell`.
pub(crate) fn of_adopted_expr(
    cell: &str,
    record: &str,
    conversions: &AccessorConversions,
) -> RustExpr {
    RustExpr::atom(format!(
        "{ACCESSOR_TYPE}::<{value_ty}>::of_adopted(smelt_found, {{ let smelt_weak = ::std::rc::Rc::downgrade(&{cell}); move || smelt_weak.upgrade().map_or(SmeltUnknown::Undefined, |smelt_cell| IntoSmeltUnknown::into_smelt_unknown({record})) }}, |smelt_value| {recover}, |smelt_value| {erase})",
        value_ty = conversions.value_ty,
        recover = conversions.recover.delimited(),
        erase = conversions.erase.delimited()
    ))
}

/// Reads an accessor field: runs the getter.
pub(crate) fn read_expr(field_text: &RustExpr) -> RustExpr {
    field_text.postfix(".get()").owned()
}

/// Reads the accessor field `slot` of a record behind a shared cell: the
/// accessor is copied out first, so no borrow of the record is held while its
/// getter runs, which may write the record.
pub(crate) fn read_shared_expr(slot: &RustExpr) -> RustExpr {
    RustExpr::atom(format!(
        "{{ let smelt_accessor = {slot}; smelt_accessor.into_read() }}",
        slot = slot.cloned_value().delimited()
    ))
    .owned()
}
