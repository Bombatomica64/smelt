//! Property writes through an erased view of a reference-class instance.
//!
//! A reference class is one JavaScript object held by a shared cell
//! (`Rc<RefCell<Inner>>`), and its erased view (`IntoSmeltUnknown`) keeps that
//! identity: every erasure of the same cell has the same object id and carries
//! the instance's prototype members. A property WRITE through that view,
//! however, only updated the view's own field store — a snapshot — so the
//! instance never saw it. Hono's reg-exp router is the shape: `match` runs
//! with `this` erased and replaces itself with `this.match = match`, and the
//! next `router.match(..)` read the old field and rebuilt every matcher from
//! caches the first build had already released.
//!
//! The write therefore reaches the instance the view stands for: each
//! reference class gets a generated `__smelt_set_field(key, value)` method
//! that assigns an own-property field from an erased value, its erased view
//! carries that method under [`SET_FIELD_KEY`], and an erased property write
//! calls `smelt_object_write_through` after updating the view's own store.
//! The key sits under the runtime's `__smelt_method:` prefix, which key
//! enumeration, structural equality, hashing and JSON already skip.
//!
//! A class whose erased instances are live views (`super::live_view`) has no
//! such method: the view writes the instance itself. The method serves the
//! reference classes that keep a snapshot.
//!
//! The machinery is pay-for-use: [`program_writes_erased_fields`] gates all
//! of it, so a program that never writes a property through an erased value
//! is emitted exactly as before.

use crate::presence_storage;
use crate::rust::RustExpr;
use smelt_hir::Type;
use smelt_mir::{Callee, Mir, Operand, Place, Rvalue, Statement, Terminator};
use smelt_stdlib::runtime_symbols::markers::{SMELT_GET_CALLABLE_FIELD, SMELT_SET_FIELD};

use super::{EmitError, FunctionEmitter};

/// Erased-view key of the write-through hook (see the module docs).
pub(crate) const SET_FIELD_KEY: &str = "__smelt_method:__smelt_set_field";

/// Name of the generated per-class field setter method.
pub(crate) const SET_FIELD_METHOD: &str = SMELT_SET_FIELD;

/// Erased-view key of the live callable-member read hook (see
/// [`LIVE_MEMBER_PRELUDE`]).
pub(crate) const GET_CALLABLE_KEY: &str = "__smelt_method:__smelt_get_callable_field";

/// Name of the generated per-class live callable-field getter method.
pub(crate) const GET_CALLABLE_METHOD: &str = SMELT_GET_CALLABLE_FIELD;

/// Return whether any function or closure writes, defines or deletes a named
/// property through an erased (`unknown`, type-parameter, or union) value.
///
/// That is the only statement that can reach [`SET_FIELD_KEY`], so a program
/// without one needs none of the write-through machinery.
pub(crate) fn program_writes_erased_fields(mir: &Mir) -> bool {
    let erased = |locals: &[smelt_mir::LocalDecl], base: smelt_mir::LocalId| {
        usize::try_from(base.0)
            .ok()
            .and_then(|index| locals.get(index))
            .is_some_and(|local| {
                matches!(
                    mir.types.get(local.ty),
                    Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
                )
            })
    };
    let changes = |locals: &[smelt_mir::LocalDecl], value: &Rvalue| {
        matches!(
            value,
            Rvalue::DictRemoveKey {
                dict: Operand::Copy(Place::Local(dict)) | Operand::Move(Place::Local(dict)),
                ..
            } if erased(locals, *dict)
        ) || matches!(
            value,
            Rvalue::ReflectSet { .. }
                | Rvalue::ReflectDefine { .. }
                | Rvalue::DefineProperties { .. }
        )
    };
    let writes = |locals: &[smelt_mir::LocalDecl], blocks: &[smelt_mir::BasicBlock]| {
        blocks.iter().any(|block| {
            block.statements.iter().any(|statement| {
                matches!(
                    statement,
                    Statement::AssignPlace { place: Place::Field { base, .. } | Place::Index { base, .. }, .. }
                        if erased(locals, *base)
                ) || statement.value().is_some_and(|value| changes(locals, value))
            }) || matches!(
                &block.terminator,
                Some(Terminator::Call { callee: Callee::Op(value, _), .. }) if changes(locals, value)
            )
        })
    };
    mir.functions
        .iter()
        .any(|function| writes(&function.locals, &function.blocks))
        || mir
            .closures
            .iter()
            .any(|closure| writes(&closure.locals, &closure.blocks))
}

/// The erased-view entry that installs the write-through hook, as a statement
/// pushing onto the entry vector `entries` of a view of `receiver`.
///
/// Both erasure paths of a reference class use it: the generated
/// `into_smelt_unknown` (`self`, `__smelt_entries`) and the emitter's inline
/// struct adapter (`smelt_struct_value`, `smelt_object_entries`), so the two
/// views of one instance agree.
pub(crate) fn erased_view_entry_expr(
    receiver: &RustExpr,
    entries: &str,
    live_reads: bool,
) -> RustExpr {
    let setter = RustExpr::loose(format!(
        "{entries}.push(({SET_FIELD_KEY:?}.to_owned(), SmeltUnknown::Function(::std::rc::Rc::new({{ let smelt_receiver = {receiver}; move |smelt_args: Vec<SmeltUnknown>| {{ if let Some(SmeltUnknown::String(smelt_key)) = smelt_args.first() {{ smelt_receiver.{SET_FIELD_METHOD}(&smelt_key.to_string(), smelt_args.get(1).cloned()); }} Ok(SmeltUnknown::Undefined) }} }})))); ",
        receiver = receiver.cloned_value().tight()
    ));
    if !live_reads {
        return setter;
    }
    // The live-read hook (see `LIVE_MEMBER_PRELUDE`).
    RustExpr::loose(format!(
        "{setter}{entries}.push(({GET_CALLABLE_KEY:?}.to_owned(), SmeltUnknown::Function(::std::rc::Rc::new({{ let smelt_receiver = {receiver}; move |smelt_args: Vec<SmeltUnknown>| {{ Ok(match smelt_args.first() {{ Some(SmeltUnknown::String(smelt_key)) => smelt_receiver.{GET_CALLABLE_METHOD}(&smelt_key.to_string()), _ => SmeltUnknown::Undefined }}) }} }})))); ",
        setter = setter.delimited(),
        receiver = receiver.cloned_value().tight()
    ))
}

/// Whether a reference class's erased view carries the live callable-field
/// getter: the program reads `this` (so a receiver-bound slot may read a member
/// live) and the class has at least one callable own field to serve.
pub(crate) fn has_live_callable_fields(
    mir: &Mir,
    program_reads_this: bool,
    fields: &[smelt_mir::MirField],
) -> bool {
    program_reads_this
        && fields.iter().any(|field| {
            field.visibility.is_own_property()
                && matches!(mir.types.get(field.ty), Some(Type::Function(_)))
        })
}

impl FunctionEmitter<'_> {
    /// Render the `__smelt_get_callable_field` method of one reference class:
    /// the CURRENT value of each callable own-property field, erased, keyed by
    /// its source spelling (`Undefined` for any other key). Only callable
    /// fields are served: they are what a method call through a snapshot view
    /// must read live (see [`LIVE_MEMBER_PRELUDE`]), and erasing every field
    /// on each read would rebuild whole nested values for nothing.
    pub(crate) fn reference_callable_field_getter_method_text(
        &self,
        fields: &[smelt_mir::MirField],
    ) -> Result<String, EmitError> {
        let mut arms = String::new();
        for field in fields {
            if !field.visibility.is_own_property()
                || !matches!(self.mir.types.get(field.ty), Some(Type::Function(_)))
            {
                continue;
            }
            let key = self.symbol_source_name(field.name)?;
            let field_name = self
                .context
                .names()
                .field(self.mir, field.name)
                .into_string();
            // A slot a nested base level stores holds its callable at that
            // level's declared ABI (`record_slot_abi`); it is bridged to the
            // field's own type before it is erased.
            let stored_read =
                RustExpr::chain(format!("self.0.borrow().{field_name}")).cloned_value();
            let read = match self.own_class_record_ty() {
                Some(record_ty) => self
                    .record_slot_read_at_substituted_abi(&stored_read, record_ty, field)?
                    .unwrap_or(stored_read),
                None => stored_read,
            };
            let Ok(erased) = self.erase_rendered(&read, field.ty) else {
                continue;
            };
            // A closure capturing this instance weakly holds it strongly once
            // erased (see `emitter::weak_receiver`).
            let erased = if self.weak_receiver_field(field.name) {
                format!(
                    "smelt_keep_receiver_alive({erased}, self)",
                    erased = erased.delimited()
                )
            } else {
                erased.into_string()
            };
            arms.push_str(&format!("{key:?} => {erased}, "));
        }
        // One line on purpose: the whole method is the erased-view read
        // adapter, and `smelt-unknown-report` classifies it by the
        // `fn __smelt_get_callable_field(` marker (see its
        // `live_callable_field_getter_is_a_boundary` test).
        Ok(self.carrier_format(self.carrier()?, format_args!(
            "    /// The live value of a callable own field, for a read through this instance's erased view.\n    #[allow(dead_code, unreachable_patterns)]\n    fn {GET_CALLABLE_METHOD}(&self, key: &str) -> SmeltUnknown {{ match key {{ {arms}_ => SmeltUnknown::Undefined }} }}\n"
        )))
    }

    /// Render the `__smelt_set_field` method of one reference class.
    ///
    /// One arm per own-property field, keyed by the field's SOURCE spelling
    /// (the key an erased write uses), assigning the erased value converted to
    /// the field's declared type. A field whose type has no conversion from
    /// the erased carrier is left out, so a write to it keeps updating only
    /// the view, as before. `self` must be an emitter for a function of the
    /// class, so the class's type parameters are in the render scope.
    pub(crate) fn reference_field_setter_method_text(
        &self,
        fields: &[smelt_mir::MirField],
    ) -> Result<String, EmitError> {
        let unknown_ty = self.type_id(Type::Unknown)?;
        let mut arms = String::new();
        let mut removals = String::new();
        for field in fields {
            if !field.visibility.is_own_property() {
                continue;
            }
            // A field a subclass redeclares is stored at its declaring level's
            // type, and a slot a nested base level stores at that level's
            // declared ABI (`redeclared_field`, `record_slot_abi`).
            let record_ty = self.own_class_record_ty();
            let stored_ty = record_ty
                .and_then(|class_ty| self.redeclared_field_storage(class_ty, field.name))
                .unwrap_or(field.ty);
            let Ok(converted_at_storage) = self.rendered_at_type(
                &RustExpr::path("smelt_value"),
                unknown_ty,
                stored_ty,
                &self.render_scope(),
            ) else {
                continue;
            };
            let converted = match record_ty {
                Some(class_ty) if stored_ty == field.ty => self
                    .record_slot_abi_adapter(&converted_at_storage, class_ty, field)?
                    .unwrap_or(converted_at_storage),
                _ => converted_at_storage,
            };
            let key = self.symbol_source_name(field.name)?;
            // The same spelling the inner record's declaration uses.
            let field_name = self
                .context
                .names()
                .field(self.mir, field.name)
                .into_string();
            // `delete` reaches the key a field stores (`presence_storage`).
            let owner = record_ty.and_then(|class_ty| match self.mir.types.get(class_ty) {
                Some(Type::Class { name, .. }) => Some(*name),
                _ => None,
            });
            let presence = owner.is_some_and(|name| {
                presence_storage::is_presence_field(self.mir, name, field.name)
            });
            let stored = if presence {
                removals.push_str(&format!(
                    "{key:?} => self.0.borrow_mut().{field_name} = {}, ",
                    presence_storage::ABSENT
                ));
                presence_storage::present_expr(&converted)
            } else {
                converted
            };
            arms.push_str(&format!(
                "            {key:?} => {{ let smelt_field_value = {stored}; {pin}{store} }}\n",
                // Overwriting a weak-receiver closure someone else still holds
                // (see `emitter::weak_receiver`) keeps the instance alive for it.
                pin = if self.weak_receiver_field(field.name) {
                    format!(
                        "if self.0.borrow().{field_name}{}.smelt_closure_shared() {{ smelt_pin_receiver(self); }} ",
                        super::weak_receiver::closure_slot(self.mir, field.ty).unwrap_or("")
                    )
                } else {
                    String::new()
                },
                store = match owner {
                    Some(name) => crate::record_cell::store(
                        self.mir,
                        self.context,
                        name,
                        "self.0",
                        (field.name, "smelt_field_value"),
                    ),
                    None => format!("self.0.borrow_mut().{field_name} = smelt_field_value;"),
                },
                stored = stored.delimited()
            ));
        }
        let removal = if removals.is_empty() {
            "return".to_owned()
        } else {
            format!("{{ match key {{ {removals}_ => {{}} }} return }}")
        };
        Ok(self.carrier_format(self.carrier()?, format_args!(
            "    /// Assign an own-property field from a write through this instance's erased view, or remove one it deletes.\n    #[allow(dead_code, unreachable_patterns)]\n    fn {SET_FIELD_METHOD}(&self, key: &str, smelt_value: Option<SmeltUnknown>) {{\n        let Some(smelt_value) = smelt_value else {{ {removal} }};\n        match key {{\n{arms}            _ => {{ let _ = smelt_value; }}\n        }}\n    }}\n"
        )))
    }
}
