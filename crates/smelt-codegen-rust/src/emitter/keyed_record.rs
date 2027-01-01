//! A record whose type has an index signature, reached by a key the type does
//! not declare.
//!
//! The frontend states such an access as one on the whole object seen as the
//! dictionary of its properties. That view costs several allocations and a
//! conversion each way, and most often the object is only asked for one entry.
//!
//! ```text
//! let bag_1: SmeltKeyed<Bag> = SmeltKeyed(bag.clone());  // was SmeltRecord<JsString, f64>
//! bag_1.insert(key, value);
//! ```
//!
//! * [`FunctionEmitter::own_dictionary`]: the conversion of a record to the
//!   dictionary of its own signature is a method of the record
//!   (`SmeltKeyedRecord::smelt_dictionary`), written once.
//! * [`keyed_locals`]: a temporary that holds the dictionary for single entries
//!   alone holds the record instead (`SmeltKeyed`), which asks for the declared
//!   names and looks in the open part for any other.
//!
//! # Requirements
//!
//! Behavior: an entry the open part has is the property, since the open part
//! never has a name the type declares (`open_part_text` puts those in their
//! fields), and a key that is none of those names is nowhere else. That is so of a
//! record of this very type alone: one of another type seen as it may declare the
//! key itself, so every access to it goes through the view. A declared
//! name of exactly the signature's type is its field ([`NamedArms`]), as long as
//! the object keeps nothing beside its fields; any other goes through the view.
//!
//! Types: the temporary answers the types the dictionary did.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{
    LocalId, LocalInit, LocalKind, Mir, MirFunction, Operand, Place, Read, Rvalue, Statement,
    Terminator,
};

use super::local_binding::PlaceTarget;
use super::{EmitContext, EmitError, FunctionEmitter};
use crate::runtime_demand::Need;
use crate::rust::{Lending, RustExpr};

/// The arms of a record's `smelt_named_get` and `smelt_named_set`: one for each
/// declared property. One that is always there and holds what the signature says is
/// read and written in its field.
#[derive(Debug, Default)]
pub(super) struct NamedArms {
    /// `if key == "size" { return SmeltNamed::Field(..); }`, one after the other.
    get: String,
    /// The same for a write.
    set: String,
    /// The keys that have one.
    keys: HashSet<String>,
}

impl NamedArms {
    /// Add the property `key`, whose value is `held` and is stored at `place`.
    pub(super) fn push(&mut self, key: &str, held: &RustExpr, place: &PlaceTarget) {
        self.get.push_str(&format!(
            "if key == {key:?} {{ return SmeltNamed::Field({}); }} ",
            held.delimited()
        ));
        let store = match place {
            PlaceTarget::OwnCell { .. } => place.assign(&RustExpr::path("value")),
            // What it held is dropped after the borrow.
            PlaceTarget::Direct(text) | PlaceTarget::SharedCell { text, .. } => format!(
                "let smelt_held = ::std::mem::replace(&mut {}, value); drop(smelt_held)",
                text.delimited()
            ),
        };
        self.set.push_str(&format!(
            "if key == {key:?} {{ {store}; return SmeltNamed::Field(()); }} "
        ));
        self.keys.insert(key.to_owned());
    }

    /// Add the declared property `key`, unless it is there: another one goes through
    /// the view of the whole object.
    pub(super) fn declare(&mut self, key: &str) {
        if self.keys.insert(key.to_owned()) {
            self.get.push_str(&format!(
                "if key == {key:?} {{ return SmeltNamed::Declared(()); }} "
            ));
            self.set.push_str(&format!(
                "if key == {key:?} {{ return SmeltNamed::Declared(value); }} "
            ));
        }
    }

    /// The two methods.
    fn methods(&self) -> String {
        format!(
            "    #[inline]\n    fn smelt_named_get(&self, key: JsStr<'_>) -> SmeltNamed<Self::Held, ()> {{ {}SmeltNamed::Open(()) }}\n    #[inline]\n    fn smelt_named_set(&self, key: JsStr<'_>, value: Self::Held) -> SmeltNamed<(), Self::Held> {{ {}SmeltNamed::Open(value) }}\n",
            self.get, self.set
        )
    }
}

/// Whether `target` is the dictionary the index signature of the record `source`
/// describes, in the program's types and in Rust.
pub(super) fn is_own_dictionary(
    mir: &Mir,
    context: &EmitContext,
    source: TypeId,
    target: TypeId,
) -> bool {
    let Some(Type::Class { name, args }) = mir.types.get(source) else {
        return false;
    };
    let Some(store) = string_dictionary(mir, *name) else {
        return false;
    };
    if !context.has_live_object(*name) || !has_keyed_impl(context) {
        return false;
    }
    if store == target {
        return true;
    }
    let params = crate::structural_views::record_type_params(mir, *name);
    // The record's Rust type has its parameters, and so has each union its enum:
    // one that dissolves at these arguments is another type.
    if params.is_empty()
        || crate::structural_views::own_generics_text(mir, context, *name)
            .is_ok_and(|generics| generics.is_empty())
    {
        return false;
    }
    let mut own = crate::generic_bindings::CalleeTypeParamBindings::unbound(params.iter().copied());
    for (param, arg) in params.iter().zip(args) {
        own.state(*param, *arg);
    }
    let same_enum = match (mir.types.get(store), mir.types.get(target)) {
        (Some(Type::Dict(_, declared)), Some(Type::Dict(_, held))) => {
            !matches!(mir.types.get(*declared), Some(Type::Union(_)))
                || context
                    .field_union(mir, *held)
                    .is_some_and(|instance| instance.generic == *declared)
        }
        _ => false,
    };
    same_enum
        && crate::generic_bindings::substituted_type_id_interning(mir, store, &own) == Some(target)
}

/// The dictionary the index signature of the record `name` describes, over string
/// keys: one over symbols too (`SmeltPropKeyRecord`) is a store of its own.
fn string_dictionary(mir: &Mir, name: Symbol) -> Option<TypeId> {
    mir.index_dictionary(name).filter(|store| {
        matches!(mir.types.get(*store), Some(Type::Dict(key, _)) if mir.types.get(*key) == Some(&Type::String))
    })
}

/// Whether the records of this program have the methods.
fn has_keyed_impl(context: &EmitContext) -> bool {
    crate::runtime_prelude::flag(context, "keyed_records") == Some(true)
}

/// The temporaries of `function` that hold a record as the dictionary of its
/// properties for single entries alone, with the type of the record.
pub(super) fn keyed_locals(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
) -> HashMap<LocalId, TypeId> {
    // A frozen object is asked whether it takes a write, and a stored getter is
    // called with the dictionary as its `this`.
    let demand = context.demand();
    if !has_keyed_impl(context)
        || demand.has(Need::ObjectIntegrity)
        || demand.has(Need::StoredGetters)
    {
        return HashMap::new();
    }
    let ty_of = |local: LocalId| {
        function
            .locals
            .get(usize::try_from(local.0).ok()?)
            .map(|decl| decl.ty)
    };
    let mut records = HashMap::new();
    for (at, decl) in function.locals.iter().enumerate() {
        if decl.kind != LocalKind::Temp || decl.init != LocalInit::Definite {
            continue;
        }
        if let Some(local) = u32::try_from(at).ok().map(LocalId)
            && !function.params.contains(&local)
            && let Some(record) = seen_record(function, local).and_then(ty_of)
            && is_own_dictionary(mir, context, record, decl.ty)
            && !holds_erased(mir, decl.ty)
        {
            records.insert(local, record);
        }
    }
    let whole = whole_reads(function);
    records.retain(|local, _| !whole.contains(local));
    records
}

/// Whether the dictionary `ty` holds erased values: the runtime reads and writes
/// such a one by helpers of its own, which take the dictionary.
fn holds_erased(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::Dict(_, value)) if {
        let held = smelt_hir::type_normalize::peel_optional(&mir.types, *value).0;
        matches!(mir.types.get(held), Some(Type::Unknown | Type::TypeParam { .. }))
    })
}

/// The local whose value `local` is, when one statement gives it that and
/// nothing else writes it.
fn seen_record(function: &MirFunction, local: LocalId) -> Option<LocalId> {
    let mut seen = None;
    for block in &function.blocks {
        for statement in &block.statements {
            match statement {
                Statement::Assign { dest, value } if *dest == local => {
                    let Rvalue::Use(
                        Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
                    ) = value
                    else {
                        return None;
                    };
                    if seen.replace(*source).is_some() {
                        return None;
                    }
                }
                Statement::AssignPlace {
                    place: Place::Local(dest),
                    ..
                } if *dest == local => return None,
                Statement::DictEntryUpdate { current, .. } if *current == local => return None,
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => {}
            }
        }
        if let Some(terminator) = &block.terminator
            && matches!(terminator, Terminator::Call { dest, .. } | Terminator::Await { dest, .. } if *dest == local)
        {
            return None;
        }
    }
    seen
}

/// The locals of `function` that some operation reads other than for one entry.
fn whole_reads(function: &MirFunction) -> HashSet<LocalId> {
    let mut whole = HashSet::new();
    for block in &function.blocks {
        for statement in &block.statements {
            let entry_of = entry_receiver(statement);
            let mut entry_read = false;
            statement.reads(|read| match read {
                Read::Base(base) => {
                    if !writes_entry(statement, base) {
                        whole.insert(base);
                    }
                }
                Read::Operand(operand) => {
                    // The receiver of the entry is one operand; another of the
                    // same local is the dictionary itself.
                    if !entry_read && entry_of == Some(operand) {
                        entry_read = true;
                    } else {
                        note_whole(operand, &mut whole);
                    }
                }
            });
        }
        if let Some(terminator) = &block.terminator {
            terminator.reads(|operand| note_whole(operand, &mut whole));
        }
    }
    whole
}

/// Note the local `operand` reads whole, and any its index does.
fn note_whole(operand: &Operand, whole: &mut HashSet<LocalId>) {
    let (Operand::Copy(place) | Operand::Move(place)) = operand else {
        return;
    };
    match place {
        Place::Local(local) => {
            whole.insert(*local);
        }
        Place::Index { index, .. } => note_whole(index, whole),
        Place::Field { .. } | Place::Global { .. } => {}
    }
}

/// The operand `statement` reads one entry of, that may not be there.
const fn entry_receiver(statement: &Statement) -> Option<&Operand> {
    if let Statement::Assign {
        value: Rvalue::OptionalIndex { receiver, .. },
        ..
    }
    | Statement::AssignPlace {
        value: Rvalue::OptionalIndex { receiver, .. },
        ..
    } = statement
    {
        Some(receiver)
    } else {
        None
    }
}

/// Whether `statement` writes one entry of `base`.
fn writes_entry(statement: &Statement, base: LocalId) -> bool {
    matches!(
        statement,
        Statement::AssignPlace {
            place: Place::Index { base: written, .. } | Place::Field { base: written, .. },
            ..
        } if *written == base
    )
}

impl FunctionEmitter<'_> {
    /// Whether `ty` is a record type with an index signature.
    pub(super) fn has_open_part(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Class { name, .. }) if self.mir.index_dictionary(*name).is_some())
    }

    /// Whether the index signature of the record `name` holds values of `ty`.
    pub(super) fn is_signature_type(&self, name: Symbol, ty: TypeId) -> bool {
        string_dictionary(self.mir, name).is_some_and(
            |store| matches!(self.mir.types.get(store), Some(Type::Dict(_, held)) if *held == ty),
        )
    }

    /// The record `value` as the dictionary of its properties.
    pub(super) fn own_dictionary(value: &RustExpr) -> RustExpr {
        value.read_in_place().postfix(".smelt_dictionary()")
    }

    /// The type of the record the temporary `local` holds in place of its
    /// dictionary ([`keyed_locals`]).
    pub(super) fn keyed_local(&self, local: LocalId) -> Option<TypeId> {
        self.keyed_locals.get(&local).copied()
    }

    /// The declared type of such a temporary.
    ///
    /// # Errors
    /// A type the program does not have.
    pub(super) fn keyed_local_type(&self, record: TypeId) -> Result<String, EmitError> {
        Ok(format!("SmeltKeyed<{}>", self.rendered_type(record)?))
    }

    /// The value of such a temporary, given the record by `value`.
    ///
    /// # Errors
    /// When the record cannot be written.
    pub(super) fn keyed_local_value(
        &self,
        value: &Rvalue,
        record: TypeId,
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::atom(format!(
            "SmeltKeyed({})",
            self.rvalue_expr_for_dest(value, record)?.delimited()
        )))
    }

    /// The `SmeltKeyedRecord` impl of the record `name`: `open` is its open
    /// part, and `named` reads and writes its declared properties.
    ///
    /// # Errors
    /// When the conversion cannot be written.
    pub(super) fn keyed_record_impl_text(
        &self,
        (name, rust_name): (Symbol, &str),
        open: &str,
        named: &NamedArms,
    ) -> Result<String, EmitError> {
        let Some(store) =
            string_dictionary(self.mir, name).filter(|_| has_keyed_impl(self.context))
        else {
            return Ok(String::new());
        };
        let Some(&Type::Dict(key_ty, value_ty)) = self.mir.types.get(store) else {
            return Ok(String::new());
        };
        let unknown = self.type_id(Type::Unknown)?;
        let scope = self.render_scope();
        let erased = if self.context.is_map_viewed_class(name) {
            self.map_view_of_instance(&RustExpr::receiver(Lending::Shared), name)?
        } else {
            RustExpr::chain("IntoSmeltUnknown::into_smelt_unknown(self.clone())")
        };
        let view = self.rendered_at_type(&erased, unknown, store, &scope)?;
        let generics =
            crate::structural_views::own_impl_generics_text(self.mir, self.context, name)?;
        let seen = if self.context.structural_views().is_target(name)
            || self.context.is_polymorphic_class(name)
        {
            format!(
                "    fn smelt_is_seen(&self) -> bool {{ !{}.smelt_any().is::<{}>() }}\n",
                crate::structural_views::cases::cloned_handle(self.context, name),
                crate::record_cell::cell_type(
                    rust_name,
                    &crate::structural_views::own_generics_text(self.mir, self.context, name)?
                )
            )
        } else {
            String::new()
        };
        Ok(format!(
            "impl{generics} SmeltKeyedRecord for {} {{\n    type Key = {};\n    type Held = {};\n    fn smelt_open_part(&self) -> {store_ty} {{ {open} }}\n    fn smelt_dictionary(&self) -> {store_ty} {{ {} }}\n{seen}{}}}\n",
            self.keyed_record_name(rust_name, name)?,
            self.rendered_type(key_ty)?,
            self.rendered_type(value_ty)?,
            view.delimited(),
            named.methods(),
            store_ty = self.rendered_type(store)?,
        ))
    }

    /// The Rust type of the record `name` over its own parameters.
    fn keyed_record_name(&self, rust_name: &str, name: Symbol) -> Result<String, EmitError> {
        Ok(format!(
            "{rust_name}{}",
            crate::structural_views::own_generics_text(self.mir, self.context, name)?
        ))
    }
}
