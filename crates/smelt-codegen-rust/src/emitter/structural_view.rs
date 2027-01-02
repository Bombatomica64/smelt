//! Conversions and property access of structural views
//! (`crate::structural_views`): a record viewed as another record type shares
//! its cell, a cast back checks the cell's concrete record, and a property of
//! a view target is read and written through its trait's accessors.

use super::function_name::signature_length;
use super::local_binding::PlaceTarget;
use super::*;
use crate::generic_bindings::TypeParamBinding;
use crate::rust::{RustExpr, RustType};
use crate::structural_views::cases;
use smelt_hir::Absence;

/// The records a view cast to another record type may stand for.
#[derive(Debug)]
pub(crate) struct ViewedRecords {
    /// The view target the handle is of.
    seen: Symbol,
    /// Whether its records are the cases of an enum ([`cases`]), so that the cast
    /// matches one; the cell is asked for its type otherwise.
    by_case: bool,
    /// The records, the most likely first, each with the type arguments its cell has.
    records: Vec<(Symbol, Vec<TypeId>)>,
}

impl FunctionEmitter<'_> {
    /// The shape name of `ty` when it is a view target: its handle holds
    /// `Rc<dyn <Name>SmeltView>`, so its properties are reached through
    /// accessors and never through `.0.borrow()`.
    pub(super) fn view_target_name(&self, ty: TypeId) -> Option<Symbol> {
        match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) if self.context.structural_views().is_target(*name) => {
                Some(*name)
            }
            _ => None,
        }
    }

    /// The accessor pair of `field` when `ty` is a polymorphic class of a
    /// multiple-inheritance hierarchy, whose cell lends a field view
    /// (`crate::class_polymorphism::lends_field_view`).
    ///
    /// The pair is spelled fully qualified (`<Owner>SmeltFields::count`), so
    /// the call resolves on the receiver's concrete record as well (an
    /// inherited body emitted on a subclass reads its own flat record, which
    /// implements every view of its MRO).
    pub(super) fn field_view_accessors(
        &self,
        ty: TypeId,
        field: Symbol,
    ) -> Option<(String, String)> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return None;
        };
        let polymorphic = self.context.polymorphic_classes();
        if !crate::class_polymorphism::lends_field_view(self.mir, polymorphic, *name) {
            return None;
        }
        let owner =
            crate::class_polymorphism::field_view_owner(self.mir, polymorphic, *name, field)?;
        let owner_trait = crate::class_polymorphism::fields_trait_name(
            self.context.names().type_name(owner).ok()?.as_str(),
        );
        let (get, get_mut) = crate::class_polymorphism::field_accessor_names(
            &self.context.names().field_text(self.mir, field),
        );
        Some((
            format!("{owner_trait}::{get}"),
            format!("{owner_trait}::{get_mut}"),
        ))
    }

    /// Whether `ty` is a view target (see [`Self::view_target_name`]).
    pub(super) fn is_view_target_type(&self, ty: TypeId) -> bool {
        self.view_target_name(ty).is_some()
    }

    /// Whether a read of the property `field` of a value of the record type `ty` finds
    /// its accessor and has to run it (`crate::accessor_prelude`). A view answers the
    /// value.
    pub(super) fn reads_accessor(&self, ty: TypeId, field: Symbol) -> bool {
        let payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
        !self.is_view_target_type(payload)
            && crate::accessor_prelude::is_accessor_field_of_type(self.mir, ty, field)
    }

    /// The accessor names of the property `field` of the view target `owner`.
    pub(super) fn view_accessors(
        &self,
        owner: Symbol,
        field: Symbol,
    ) -> Result<crate::structural_views::AccessorNames, EmitError> {
        let shape = crate::structural_views::is_viewable_shape(self.mir, owner)
            .ok_or_else(|| EmitError::new("a view target is not an object shape"))?;
        let fields = crate::structural_views::viewed_properties(self.mir, shape);
        crate::structural_views::accessor_names(self.mir, self.context, owner, &fields)
            .remove(&field)
            .ok_or_else(|| EmitError::new("a view target does not declare the property read"))
    }

    /// The call of the method `callee` reads of a view, with the rendered arguments
    /// `args`: the instance runs it, and no function value is made. `None` for a
    /// callee that is something else.
    pub(super) fn viewed_method_call(
        &self,
        callee: &Operand,
        args: &str,
    ) -> Result<Option<String>, EmitError> {
        let Some(Place::Field { base, field }) = callee.place() else {
            return Ok(None);
        };
        let Some(owner) = self.view_target_name(self.local_decl(*base)?.ty) else {
            return Ok(None);
        };
        Ok(self
            .view_accessors(owner, *field)?
            .method_call(&self.local_value(*base)?.tight(), args))
    }

    /// What the view target `owner` lends for its property `field` of the
    /// handle `base`, to read or to `write`.
    fn view_storage_place(
        &self,
        base: &str,
        owner: Symbol,
        field: Symbol,
        write: bool,
    ) -> Result<String, EmitError> {
        let accessors = self.view_accessors(owner, field)?;
        Ok(if write {
            accessors.write_call(base, self.context.strays().leaves(owner, field))
        } else {
            format!("(*{})", accessors.read_call(base))
        })
    }

    /// The cell of the record `base` of type `base_ty`, to borrow for its
    /// property `field`: `base.0`, asked first whether the property holds
    /// what its field cannot when a view may have left that there
    /// (`crate::stray_storage`).
    pub(super) fn field_cell(
        &self,
        base: &str,
        base_ty: TypeId,
        field: Symbol,
        write: bool,
    ) -> Result<String, EmitError> {
        let cell = format!("{base}.0");
        let Some(own) = self.stray_field(base_ty, field) else {
            return Ok(cell);
        };
        let stand_in = if write {
            None
        } else {
            self.stand_in_cell(&cell, base_ty, &own)?
        };
        Ok(stand_in
            .unwrap_or_else(|| crate::stray_storage::typed_cell(self.mir, &cell, &own, write)))
    }

    /// The address of the object `handle`, of the record `record` and of type `ty`, is a
    /// handle of. A view of a generic class (`crate::class_widening`) has a cell of its
    /// own, which is not where the object keeps its values.
    pub(in crate::emitter) fn object_address(
        &self,
        handle: &str,
        ty: TypeId,
        record: Symbol,
    ) -> String {
        if crate::class_widening::handle_may_be_view(self.mir, self.context, ty) {
            format!("{handle}.smelt_identity() as usize")
        } else {
            cases::address_text(self.context, record, handle)
        }
    }

    /// Whether `object`, which may be absent, holds its property `field` otherwise
    /// than in the field of the record its handle is of
    /// ([`smelt_mir::Rvalue::PropertyKept`]). `true` where nothing tells.
    pub(super) fn property_kept(
        &self,
        object: &Operand,
        field: Symbol,
    ) -> Result<RustExpr, EmitError> {
        let unknown = || RustExpr::atom("true".to_owned());
        let object_ty = self.operand_ty(object)?;
        let (record, optional) = match self.mir.types.get(object_ty) {
            Some(Type::Optional(held, _)) => (*held, true),
            _ => (object_ty, false),
        };
        let Some(Type::Class { name, .. }) = self.mir.types.get(record).filter(|_| {
            self.is_reference_class_type(record) && !self.reads_accessor(record, field)
        }) else {
            return Ok(unknown());
        };
        let value = self.operand_borrow_expr(object)?;
        let handle = if optional {
            "smelt_own".to_owned()
        } else {
            value.tight().to_string()
        };
        let mut kept = format!(
            "smelt_property_kept({}, {})",
            self.object_address(&handle, record, *name),
            crate::stray_storage::key_text(self.mir, field)
        );
        if self.is_view_target_type(record) || self.context.is_polymorphic_class(*name) {
            let own = self.type_rust_name(*name)?;
            kept = if self.context.structural_views().is_closed(*name) {
                format!(
                    "({kept} || !matches!({handle}.0, {}))",
                    cases::case_text(&own, &own, "_")
                )
            } else {
                format!(
                    "({kept} || !{handle}.0.clone().smelt_any().is::<{}>())",
                    crate::record_cell::cell_type(
                        &own,
                        &self.rendered_type(record)?.argument_list()
                    )
                )
            };
        }
        Ok(RustExpr::atom(if optional {
            format!("{}.as_ref().is_some_and(|smelt_own| {kept})", value.tight())
        } else {
            kept
        }))
    }

    /// The cell to borrow to read the property `own`, one that holds a record, of the
    /// record of type `base_ty` whose cell is `cell`
    /// (`crate::stray_storage::records`).
    fn stand_in_cell(
        &self,
        cell: &str,
        base_ty: TypeId,
        own: &MirField,
    ) -> Result<Option<String>, EmitError> {
        let record = smelt_hir::type_normalize::peel_optional(&self.mir.types, base_ty).0;
        let Some(Type::Class { name, args }) = self.mir.types.get(record) else {
            return Ok(None);
        };
        let params = crate::structural_views::record_type_params(self.mir, *name);
        let mut bound = CalleeTypeParamBindings::unbound(params.iter().copied());
        for (param, arg) in params.iter().zip(args) {
            bound.state(*param, *arg);
        }
        let Some(ty) =
            crate::generic_bindings::substituted_type_id_interning(self.mir, own.ty, &bound)
        else {
            return Ok(None);
        };
        let field = MirField { ty, ..own.clone() };
        let accessor = self
            .field_view_accessors(record, own.name)
            .map(|(_, get_mut)| get_mut);
        let stored = self.context.names().field_text(self.mir, own.name);
        let place = |fresh: &str| match &accessor {
            Some(get_mut) => format!("*{get_mut}(&mut *{fresh}.borrow_mut())"),
            None => format!("{fresh}.borrow_mut().{stored}"),
        };
        crate::stray_storage::records::typed_read(
            self.mir,
            self.context,
            &crate::stray_storage::records::Owner {
                cell,
                handle: self.rendered_type(record)?.as_str(),
                place: &place,
                keyed: crate::presence_storage::is_presence_field_of_type(
                    self.mir, record, own.name,
                ),
            },
            (&field, self.rendered_type(ty)?.as_str()),
        )
    }

    /// `key in base` for a class instance `base` of type `base_ty` from which a view may
    /// delete the property; `None` for one that always has it.
    pub(super) fn instance_presence(
        &self,
        base: &RustExpr,
        base_ty: TypeId,
        key: &str,
    ) -> Option<RustExpr> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty) else {
            return None;
        };
        crate::classes::find_class(self.mir, *name)?;
        let field = self
            .class_or_interface_fields(*name)
            .into_iter()
            .find(|own| self.symbol_source_name(own.name) == Ok(key))?;
        self.stray_field(base_ty, field.name)?;
        Some(RustExpr::atom(format!(
            "smelt_stray_get({}, {key:?}).is_none_or(|smelt_kept| smelt_kept.is_some())",
            self.object_address(&base.tight(), base_ty, *name)
        )))
    }

    /// `field in base` for a property a view may leave holding what its field
    /// cannot, `base` being a record of type `base_ty` that stores it; `None`
    /// for any other property.
    pub(super) fn stray_presence(
        &self,
        base: &RustExpr,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        if self.is_view_target_type(base_ty) || self.stray_field(base_ty, field).is_none() {
            return Ok(None);
        }
        let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty) else {
            return Ok(None);
        };
        let stored = self.context.names().field_text(self.mir, field);
        let place = if crate::class_widening::handle_may_be_view(self.mir, self.context, base_ty) {
            format!(
                "smelt_own.{}()",
                crate::class_widening::read_accessor(&stored)
            )
        } else {
            self.stored_field_read(base_ty, "smelt_own.0", field)
        };
        let test = if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            "is_present"
        } else {
            "is_some"
        };
        Ok(Some(RustExpr::atom(format!(
            "{{ let smelt_own = &{}; smelt_stray_get({}, {:?}).map_or_else(|| {place}.{test}(), |smelt_kept| smelt_kept.is_some()) }}",
            base.delimited(),
            self.object_address("smelt_own", base_ty, *name),
            self.symbol_source_name(field)?
        ))))
    }

    /// Whether `operand` reads a property that may hold what its field cannot, so
    /// that the read throws and no use of it may leave the read out.
    pub(super) fn reads_stray_property(&self, operand: &Operand) -> Result<bool, EmitError> {
        let (Operand::Copy(place) | Operand::Move(place)) = operand else {
            return Ok(false);
        };
        let Place::Field { base, field } = place else {
            return Ok(false);
        };
        let base_ty = self.local_decl(*base)?.ty;
        let payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, base_ty).0;
        Ok(match self.mir.types.get(payload) {
            Some(Type::Union(arms)) => arms
                .iter()
                .any(|arm| self.stray_field(*arm, *field).is_some()),
            _ => self.stray_field(payload, *field).is_some(),
        })
    }

    /// `value`, which the types of `operands` answer, after a read of each of them
    /// that may hold what its type does not say: that read throws.
    pub(super) fn after_stray_reads(
        &self,
        operands: &[&Operand],
        value: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let mut reads = String::new();
        for operand in operands {
            if self.reads_stray_property(operand)? {
                let read = self.operand_expr(operand)?;
                reads.push_str(&format!("let _ = {}; ", read.delimited()));
            }
        }
        Ok(if reads.is_empty() {
            value
        } else {
            RustExpr::atom(format!("{{ {reads}{} }}", value.delimited()))
        })
    }

    /// The property `field` of a record of type `ty`, when a view may leave it
    /// holding what its field cannot.
    fn stray_field(&self, ty: TypeId, field: Symbol) -> Option<MirField> {
        let payload = smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0;
        let Some(Type::Class { name, .. }) = self.mir.types.get(payload) else {
            return None;
        };
        if !self.context.strays().stores(*name, field) {
            return None;
        }
        self.class_or_interface_fields(*name)
            .into_iter()
            .find(|own| own.name == field)
    }

    /// The value inside `storage`, the storage of the property `field` of a
    /// record of type `base_ty`: itself, or what a property stored with its
    /// presence holds (`crate::presence_storage`).
    fn stored_value_place(
        &self,
        storage: String,
        base_ty: TypeId,
        field: Symbol,
        write: bool,
    ) -> String {
        if !crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            return storage;
        }
        let place = RustExpr::chain(storage);
        let value = if write {
            crate::presence_storage::write_place(&place)
        } else {
            crate::presence_storage::read_place(&place)
        };
        value.delimited().to_owned()
    }

    /// The storage of the property `field`, kept with its presence, of the
    /// record `base`: what a key test or a `delete` asks.
    pub(super) fn presence_storage_place(
        &self,
        base: &RustExpr,
        local: Option<LocalId>,
        base_ty: TypeId,
        field: Symbol,
        write: bool,
    ) -> Result<RustExpr, EmitError> {
        if let Some(owner) = self.view_target_name(base_ty) {
            return Ok(RustExpr::chain(self.view_storage_place(
                &base.tight(),
                owner,
                field,
                write,
            )?));
        }
        // A field that keeps its presence is never in a `Cell` of its own, so what is
        // read there is a value.
        if self.own_cell_path(base_ty, field).is_some() {
            let cell = self.field_cell(&base.tight(), base_ty, field, write)?;
            return Ok(RustExpr::chain(
                self.stored_field_read(base_ty, &cell, field),
            ));
        }
        let may_be_view =
            crate::class_widening::handle_may_be_view(self.mir, self.context, base_ty)
                && local.is_none_or(|held| self.field_goes_through_accessors(held, base_ty));
        if !may_be_view && self.stray_field(base_ty, field).is_some() {
            let cell = self.field_cell(&base.tight(), base_ty, field, write)?;
            let borrow = if write { "borrow_mut" } else { "borrow" };
            return Ok(RustExpr::chain(format!(
                "{cell}.{borrow}().{}",
                self.context.names().field_text(self.mir, field)
            )));
        }
        if may_be_view {
            let name = self.context.names().field_text(self.mir, field);
            let guard = if write {
                crate::class_widening::write_accessor(&name)
            } else {
                crate::class_widening::read_accessor(&name)
            };
            return Ok(RustExpr::atom(format!("(*{}.{guard}())", base.tight())));
        }
        let cell = match (self.is_reference_class_type(base_ty), write) {
            (true, true) => ".0.borrow_mut()",
            (true, false) => ".0.borrow()",
            (false, _) => "",
        };
        Ok(base.postfix(format!(
            "{cell}.{}",
            self.context.names().field_text(self.mir, field)
        )))
    }

    /// The place of the declared property `field` inside the reference
    /// record `base` (a handle of type `base_ty`), for reading.
    ///
    /// `base.0.borrow().field` for a record that owns its cell; for a view
    /// target, the property lent by whichever record the object was built as
    /// (`(*base.0.field())`). Either way the borrow is a temporary of the
    /// enclosing statement.
    pub(super) fn reference_field_read_place(
        &self,
        base: &str,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<String, EmitError> {
        if let Some(owner) = self.view_target_name(base_ty) {
            let storage = self.view_storage_place(base, owner, field, false)?;
            return Ok(self.stored_value_place(storage, base_ty, field, false));
        }
        if let Some((get, _)) = self.field_view_accessors(base_ty, field) {
            let cell = self.field_cell(base, base_ty, field, false)?;
            return Ok(format!("(*{get}(&*{cell}.borrow()))"));
        }
        let cell = self.field_cell(base, base_ty, field, false)?;
        let place = self.stored_field_read(base_ty, &cell, field);
        if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            return Ok(crate::presence_storage::read_place(&RustExpr::chain(place))
                .delimited()
                .to_owned());
        }
        Ok(place)
    }

    /// [`Self::reference_field_read_expr`] for a handle that is no local of the body, as
    /// the value an optional chain goes on from: one of a generic class that may be a view
    /// (`crate::class_widening`) is read through its accessor.
    pub(super) fn handle_field_read_expr(
        &self,
        base: &RustExpr,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<RustExpr, EmitError> {
        if self.is_view_target_type(base_ty)
            || self.field_view_accessors(base_ty, field).is_some()
            || !crate::class_widening::handle_may_be_view(self.mir, self.context, base_ty)
        {
            return self.reference_field_read_expr(base, base_ty, field);
        }
        let name = self.context.names().field_text(self.mir, field);
        let read = base.postfix(format!(
            ".{}()",
            crate::class_widening::read_accessor(&name)
        ));
        if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            return Ok(crate::presence_storage::read_place(&read));
        }
        Ok(read)
    }

    /// [`Self::reference_field_read_place`] over a rendered receiver, as an
    /// expression: for a record that owns its cell, exactly the postfix
    /// chain the emitter always built (`base.0.borrow().field`).
    pub(super) fn reference_field_read_expr(
        &self,
        base: &RustExpr,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<RustExpr, EmitError> {
        if self.reads_through_place(base_ty, field) {
            return Ok(RustExpr::chain(self.reference_field_read_place(
                &base.tight(),
                base_ty,
                field,
            )?));
        }
        let place = base.postfix(self.stored_field_read(base_ty, ".0", field));
        if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            return Ok(crate::presence_storage::read_place(&place));
        }
        Ok(place)
    }

    /// The property `field` of a record of type `base_ty` whose cell is `cell`, read
    /// from where the record stores it (`crate::record_cell`).
    pub(super) fn stored_field_read(&self, base_ty: TypeId, cell: &str, field: Symbol) -> String {
        let name = self.context.names().field_text(self.mir, field);
        if let Some(own) = self.own_cell_path(base_ty, field) {
            format!("{cell}.{own}.get()")
        } else {
            format!("{cell}.borrow().{name}")
        }
    }

    /// The way from the cell of a record of type `base_ty` to the `Cell` its property
    /// `field` has of its own (`crate::record_cell`), if it has one.
    pub(super) fn own_cell_path(&self, base_ty: TypeId, field: Symbol) -> Option<String> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(base_ty) else {
            return None;
        };
        let text = self.context.names().field_text(self.mir, field);
        self.context
            .cell_fields()
            .path(*name, field, &text)
            .filter(|_| !self.is_view_target_type(base_ty))
    }

    /// Where the property `field` of the reference record `base_text`, which reads the
    /// local `local` when it is one, is written.
    pub(super) fn reference_field_write_target(
        &self,
        base_text: &str,
        local: Option<LocalId>,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<PlaceTarget, EmitError> {
        if let Some(own) = self.own_cell_path(base_ty, field) {
            return Ok(PlaceTarget::OwnCell {
                cell: RustExpr::chain(format!(
                    "{}.{own}",
                    self.field_cell(base_text, base_ty, field, true)?
                )),
                acts: self.stray_field(base_ty, field).is_some(),
            });
        }
        Ok(PlaceTarget::Direct(RustExpr::from(match local {
            Some(held) => self.reference_field_write_place_at(base_text, held, base_ty, field)?,
            None => self.reference_field_write_place(base_text, base_ty, field)?,
        })))
    }

    /// [`Self::reference_field_read_place`] for writing:
    /// `base.0.borrow_mut().field`, or `(*base.0.field_mut())` on a view
    /// target.
    pub(super) fn reference_field_write_place(
        &self,
        base: &str,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<String, EmitError> {
        if let Some(owner) = self.view_target_name(base_ty) {
            let storage = self.view_storage_place(base, owner, field, true)?;
            return Ok(self.stored_value_place(storage, base_ty, field, true));
        }
        if let Some((_, get_mut)) = self.field_view_accessors(base_ty, field) {
            let cell = self.field_cell(base, base_ty, field, true)?;
            return Ok(format!("(*{get_mut}(&mut *{cell}.borrow_mut()))"));
        }
        let place = format!(
            "{}.borrow_mut().{}",
            self.field_cell(base, base_ty, field, true)?,
            self.context.names().field_text(self.mir, field)
        );
        if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            return Ok(
                crate::presence_storage::write_place(&RustExpr::chain(place))
                    .delimited()
                    .to_owned(),
            );
        }
        Ok(place)
    }

    /// The place of declared property `field` of the reference handle
    /// rendered as `base_text`, which reads the local `local` (of type
    /// `base_ty`), for reading.
    ///
    /// A view target lends the property through its trait
    /// ([`Self::reference_field_read_place`]); a handle of a widened generic
    /// class that may be a converting view reads through its accessor guard
    /// ([`Self::reference_field_read_suffix`]); any other record borrows its
    /// own cell. The two view kinds never meet: a view target is a
    /// non-generic object shape, a widened class a generic class.
    pub(super) fn reference_field_read_place_at(
        &self,
        base_text: &str,
        local: LocalId,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<String, EmitError> {
        if self.local_reads_through_place(local, base_ty, field) {
            return self.reference_field_read_place(base_text, base_ty, field);
        }
        let place = format!(
            "{base_text}{}",
            self.reference_field_read_suffix(local, base_ty, field)
        );
        if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            return Ok(crate::presence_storage::read_place(&RustExpr::chain(place))
                .delimited()
                .to_owned());
        }
        Ok(place)
    }

    /// [`Self::reference_field_read_place_at`] over a rendered receiver, as an
    /// expression.
    pub(super) fn reference_field_read_expr_at(
        &self,
        base: &RustExpr,
        local: LocalId,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<RustExpr, EmitError> {
        if self.local_reads_through_place(local, base_ty, field) {
            return self.reference_field_read_expr(base, base_ty, field);
        }
        let place = base.postfix(self.reference_field_read_suffix(local, base_ty, field));
        if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            return Ok(crate::presence_storage::read_place(&place));
        }
        Ok(place)
    }

    /// [`Self::reference_field_read_place_at`] for writing.
    pub(super) fn reference_field_write_place_at(
        &self,
        base_text: &str,
        local: LocalId,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<String, EmitError> {
        if self.local_reads_through_place(local, base_ty, field) {
            return self.reference_field_write_place(base_text, base_ty, field);
        }
        let place = self.reference_field_write_text(base_text, local, base_ty, field);
        if crate::presence_storage::is_presence_field_of_type(self.mir, base_ty, field) {
            return Ok(
                crate::presence_storage::write_place(&RustExpr::chain(place))
                    .delimited()
                    .to_owned(),
            );
        }
        Ok(place)
    }

    /// Whether the property `field` of a record of type `base_ty` is reached by
    /// more than a borrow of its cell.
    pub(super) fn reads_through_place(&self, base_ty: TypeId, field: Symbol) -> bool {
        self.is_view_target_type(base_ty)
            || self.field_view_accessors(base_ty, field).is_some()
            || self.stray_field(base_ty, field).is_some()
    }

    /// [`Self::reads_through_place`] for the handle `local`. Where that may be a view
    /// of a generic class (`crate::class_widening`), its accessor asks for the kept
    /// value, of the object that has it.
    pub(super) fn local_reads_through_place(
        &self,
        local: LocalId,
        base_ty: TypeId,
        field: Symbol,
    ) -> bool {
        self.is_view_target_type(base_ty)
            || self.field_view_accessors(base_ty, field).is_some()
            || (self.stray_field(base_ty, field).is_some()
                && !self.field_goes_through_accessors(local, base_ty))
    }

    /// Whether the property `field` of a record of type `base_ty` is read from
    /// another place than the record's own field: through a view of it, or from
    /// a stand-in for the object kept there.
    pub(super) fn reads_through_view(
        &self,
        base_ty: TypeId,
        field: Symbol,
    ) -> Result<bool, EmitError> {
        Ok(self.is_view_target_type(base_ty)
            || self.field_view_accessors(base_ty, field).is_some()
            || match self.stray_field(base_ty, field) {
                Some(own) => self.stand_in_cell("", base_ty, &own)?.is_some(),
                None => false,
            })
    }

    /// The two distinct object shapes of a record-to-record conversion.
    fn shape_pair(&self, source: TypeId, target: TypeId) -> Option<(Symbol, Symbol)> {
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return None;
        };
        (from != to).then_some((*from, *to))
    }

    /// Whether `source`, a record of a type viewed as `target`'s, is that view
    /// at the very type arguments `target` has.
    fn views_at_arguments(&self, source: TypeId, target: TypeId) -> bool {
        let (Some((_, to)), Some(Type::Class { args: wanted, .. })) =
            (self.shape_pair(source, target), self.mir.types.get(target))
        else {
            return false;
        };
        self.natural_arguments(source, to)
            .is_some_and(|natural| natural == *wanted)
    }

    /// The type arguments at which the record type `source` is the view target
    /// `to`, whatever slot it is handed to.
    fn natural_arguments(&self, source: TypeId, to: Symbol) -> Option<Vec<TypeId>> {
        let Some(Type::Class { name, args: held }) = self.mir.types.get(source) else {
            return None;
        };
        self.arguments_seen_as(*name, held, to)
    }

    /// The type arguments at which the record `from` built at `held` is the view
    /// target `to`.
    fn arguments_seen_as(&self, from: Symbol, held: &[TypeId], to: Symbol) -> Option<Vec<TypeId>> {
        if from == to {
            return Some(held.to_vec());
        }
        let params = crate::structural_views::record_type_params(self.mir, from);
        if params.len() != held.len() {
            return None;
        }
        let mut bindings = CalleeTypeParamBindings::unbound(params.iter().copied());
        for (param, arg) in params.iter().zip(held) {
            bindings.state(*param, *arg);
        }
        crate::structural_views::instance_args(self.mir, from, to)?
            .into_iter()
            .map(|own| {
                crate::generic_bindings::substituted_type_id_interning(self.mir, own, &bindings)
            })
            .collect()
    }

    /// The type a record of type `source` has where it is seen in place as the
    /// record of type `target`: `target`'s record at the source's own type
    /// arguments for it. `None` when it is not seen so.
    pub(super) fn seen_type(&self, source: TypeId, target: TypeId) -> Option<TypeId> {
        let (from, to) = self.shape_pair(source, target)?;
        if !self.context.structural_views().converts(from, to) {
            return None;
        }
        let args = self.natural_arguments(source, to)?;
        (!args.is_empty()).then(|| self.mir.types.intern_late(Type::Class { name: to, args }))
    }

    /// `value` handed to a parameter `target` of a callee that erases its type
    /// parameters, `emitted` being those it keeps: the same object at the
    /// erased arguments (`crate::view_retarget`).
    pub(super) fn erased_callee_view_expr(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
        emitted: &HashSet<Symbol>,
    ) -> Result<Option<RustExpr>, EmitError> {
        if self.type_mentions_any(target, emitted) {
            return Ok(None);
        }
        let erased = HashSet::new();
        self.viewed_elsewhere(source, target, &erased)?
            .map(|own| self.write_retarget(value, (source, own, target), &erased))
            .transpose()
    }

    /// The type at which a record of type `source` is the view target `target`
    /// of itself, when that is `target`'s record at other type arguments
    /// (`crate::view_retarget`), `spelled` being the type parameters `target` may
    /// name. `None` when `target` has no such wrapper or the arguments are the
    /// record's own.
    pub(super) fn viewed_elsewhere(
        &self,
        source: TypeId,
        target: TypeId,
        spelled: &HashSet<Symbol>,
    ) -> Result<Option<TypeId>, EmitError> {
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(None);
        };
        let views = self.context.structural_views();
        if !views.retargets(*to) || !(from == to || views.converts(*from, *to)) {
            return Ok(None);
        }
        let Some(args) = self.natural_arguments(source, *to) else {
            return Ok(None);
        };
        let own = self.type_id(Type::Class { name: *to, args })?;
        let (held, wanted) = self.without_erasure_records(|| {
            Ok::<_, EmitError>((
                self.rendered_type(own)?,
                self.retargeted_type(target, spelled)?,
            ))
        })?;
        Ok(held.differs_from(&wanted).then_some(own))
    }

    /// The Rust type of the view target `target` where `spelled` are the type
    /// parameters it may name.
    pub(super) fn retargeted_type(
        &self,
        target: TypeId,
        spelled: &HashSet<Symbol>,
    ) -> Result<RustType, EmitError> {
        Self::rust_type_with_scoped_type_params(
            self.mir,
            self.context,
            target,
            &TypeSubstitution::lexical(spelled),
        )
    }

    /// `value`, a record of type `source` that is a view at the type `own`, at
    /// the type arguments of `target` ([`Self::viewed_elsewhere`]).
    pub(super) fn write_retarget(
        &self,
        value: &RustExpr,
        (source, own_record, target): (TypeId, TypeId, TypeId),
        spelled: &HashSet<Symbol>,
    ) -> Result<RustExpr, EmitError> {
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Err(EmitError::new("internal: a view of no record"));
        };
        let own = if from == to {
            value.cloned_value().into_string()
        } else {
            crate::structural_views::upcast_handle_expr(
                self.mir,
                self.context,
                (*from, *to),
                &self.rendered_type(own_record)?.argument_list(),
                value,
            )?
        };
        let between = (
            self.without_unspelled(own_record, spelled)?,
            self.without_unspelled(target, spelled)?,
        );
        if crate::view_retarget::holds_itself(self.mir, *to) {
            return self.view_by_function(&own, between, *to, spelled);
        }
        self.retarget_text(&own, between, spelled)
    }

    /// The record type `record` as it is spelled where only the type parameters `spelled`
    /// are in scope: any other is erased, also in the types of its properties.
    fn without_unspelled(
        &self,
        record: TypeId,
        spelled: &HashSet<Symbol>,
    ) -> Result<TypeId, EmitError> {
        let mut unspelled = Vec::new();
        crate::generic_bindings::visit_type_params(self.mir, record, &mut |param| {
            if !spelled.contains(&param) {
                unspelled.push(param);
            }
            false
        });
        if unspelled.is_empty() {
            return Ok(record);
        }
        let erased = self.type_id(Type::Unknown)?;
        let mut bindings = CalleeTypeParamBindings::unbound(unspelled.iter().copied());
        for param in unspelled {
            bindings.state(param, erased);
        }
        Ok(
            crate::generic_bindings::substituted_type_id_interning(self.mir, record, &bindings)
                .unwrap_or(record),
        )
    }

    /// `own`, a record of type `own_record`, at the type arguments of `target`.
    fn retarget_text(
        &self,
        own: &str,
        (own_record, target): (TypeId, TypeId),
        spelled: &HashSet<Symbol>,
    ) -> Result<RustExpr, EmitError> {
        let (Some(Type::Class { args: own_args, .. }), Some(Type::Class { name: to, args })) =
            (self.mir.types.get(own_record), self.mir.types.get(target))
        else {
            return Err(EmitError::new("internal: a view of no record"));
        };
        let handle = self.retargeted_type(target, spelled)?.expression_path();
        let handed = crate::view_retarget::handed_properties(self.mir, *to);
        if handed.is_empty()
            && !own_args
                .iter()
                .chain(args)
                .any(|arg| mentions_null(self.mir, *arg))
        {
            return Ok(RustExpr::atom(format!("{handle}::smelt_retarget({own})")));
        }
        let scope = RenderScope::lexical(spelled.clone());
        let codecs = |of: &[TypeId]| -> Result<String, EmitError> {
            let each = of
                .iter()
                .map(|arg| self.codec_text(*arg, &scope))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(crate::view_retarget::codec_tuple(self.context, *to, each))
        };
        let of_handed = handed
            .into_iter()
            .map(|property| {
                self.handed_conversions(property, (own_record, target), (own_args, args), &scope)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let conversions = if of_handed.is_empty() {
            String::new()
        } else {
            format!(", ({},)", of_handed.join(", "))
        };
        Ok(RustExpr::atom(format!(
            "{handle}::smelt_retarget_as({own}, {}, {}{conversions})",
            codecs(own_args)?,
            codecs(args)?
        )))
    }

    /// [`Self::retarget_text`] of a record `name` that may hold another of its own: by a
    /// function of the module, whose conversions of what it holds call it again
    /// (`EmitContext::record_view_helpers`).
    ///
    /// That recursion is finite at run time, through a record that holds itself too: a
    /// property is converted when it is read.
    fn view_by_function(
        &self,
        own: &str,
        (own_record, target): (TypeId, TypeId),
        name: Symbol,
        spelled: &HashSet<Symbol>,
    ) -> Result<RustExpr, EmitError> {
        let mut params = Vec::new();
        for ty in [own_record, target] {
            crate::generic_bindings::visit_type_params(self.mir, ty, &mut |param| {
                if spelled.contains(&param) && !params.contains(&param) {
                    params.push(param);
                }
                false
            });
        }
        let bounds = crate::classes::view_param_bounds(self.mir, self.context, name);
        let declared = params
            .into_iter()
            .filter_map(|param| self.mir.symbols.get(param))
            .map(|param| {
                format!(
                    "{}: {bounds}",
                    crate::names::type_param(param).into_string()
                )
            })
            .collect::<Vec<_>>();
        let generics = if declared.is_empty() {
            String::new()
        } else {
            format!("<{}>", declared.join(", "))
        };
        let signature = format!(
            "{generics}(smelt_value: {}) -> {}",
            self.retargeted_type(own_record, spelled)?.into_string(),
            self.retargeted_type(target, spelled)?.into_string()
        );
        let ordinal = self.hoisted_helper(
            &self.context.minted.record_view_helpers,
            (own_record.0, target.0, signature),
            || {
                // The expansions in progress at this call are not the function's.
                let _suspended =
                    helper_reservation::suspend(&self.conversions.type_expansion_stack);
                self.retarget_text("smelt_value", (own_record, target), spelled)
            },
        )?;
        Ok(RustExpr::atom(format!(
            "{}{ordinal}({own})",
            crate::RECORD_VIEW_HELPER_PREFIX
        )))
    }

    /// The conversions of the handed property `field`, declared at
    /// `declared`: from the record `held` stores it at to the one `wanted`
    /// does, and back.
    ///
    /// Each record type is one generic record at the type arguments beside it.
    fn handed_conversions(
        &self,
        (field, declared): (Symbol, TypeId),
        (held, wanted): (TypeId, TypeId),
        (held_args, wanted_args): (&[TypeId], &[TypeId]),
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(wanted) else {
            return Err(EmitError::new("a view's target is no record"));
        };
        let params = crate::structural_views::record_type_params(self.mir, *name);
        let at = |args: &[TypeId]| {
            let mut bindings = CalleeTypeParamBindings::unbound(params.iter().copied());
            for (param, arg) in params.iter().zip(args) {
                bindings.state(*param, *arg);
            }
            crate::generic_bindings::substituted_type_id_interning(self.mir, declared, &bindings)
                .ok_or_else(|| EmitError::new("a property has no type at its record's"))
        };
        let own = (held, at(held_args)?);
        let seen = (wanted, at(wanted_args)?);
        if let (Some(there), Some(back)) = (
            self.seen_list_text(own.1, seen.1, scope)?,
            self.seen_list_text(seen.1, own.1, scope)?,
        ) {
            return Ok(format!("(|smelt_value| {there}, |smelt_value| {back})"));
        }
        // A slot holds its callable at the declared ABI (`record_slot_abi`).
        let between = |from: (TypeId, TypeId), to: (TypeId, TypeId)| {
            let read =
                self.slot_read_at_substituted_abi(RustExpr::bound("smelt_value"), from.0, field)?;
            let converted = self.rendered_at_type(&read, from.1, to.1, scope)?;
            let stored = self.slot_write_at_declared_abi(converted, to.0, field)?;
            self.same_function(stored, from.1, to.1)
        };
        Ok(format!(
            "(|smelt_value| {}, |smelt_value| {})",
            between(own, seen)?.delimited(),
            between(seen, own)?.delimited()
        ))
    }

    /// The list `smelt_value`, or an optional one, of type `from` as the same array
    /// at `to` (`SmeltList::into_seen_list`): what either side writes the other
    /// reads. `None` for another type, and for items that do not cross as they are.
    fn seen_list_text(
        &self,
        from: TypeId,
        to: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<String>, EmitError> {
        let types = &self.mir.types;
        Ok(match (types.get(from), types.get(to)) {
            (Some(Type::Optional(held, _)), Some(Type::Optional(wanted, _))) => self
                .seen_list_text(*held, *wanted, scope)?
                .map(|list| format!("smelt_value.map(|smelt_value| {list})")),
            // A record is seen in place at either side: no item is another object.
            (Some(Type::List(held)), Some(Type::List(wanted)))
                if self.is_seen_item(*held, *wanted) =>
            {
                Some(format!(
                    "smelt_value.linked_view(|smelt_value| Ok({}), |smelt_value| Ok({}), ::std::rc::Rc::new(|_, _, _, _, _| ()), |smelt_step| smelt_step())",
                    self.seen_item_text(*held, *wanted, scope)?,
                    self.seen_item_text(*wanted, *held, scope)?
                ))
            }
            // Through the erased value each would be a copy: the items are converted.
            (Some(Type::List(held)), Some(Type::List(wanted)))
                if self.holds_seen_record(*held, *wanted) =>
            {
                None
            }
            (Some(Type::List(held)), Some(Type::List(wanted)))
                if self.crosses_whole(*held, *wanted) =>
            {
                Some(format!(
                    "smelt_value.into_seen_list({}, {})",
                    self.item_erasure_text(*held, scope)?,
                    self.item_erasure_text(*wanted, scope)?
                ))
            }
            _ => None,
        })
    }

    /// Whether an item of type `held` of a list is, at `wanted`, a record that is seen in
    /// place, an optional one, or a list of such.
    fn is_seen_item(&self, held: TypeId, wanted: TypeId) -> bool {
        match (self.mir.types.get(held), self.mir.types.get(wanted)) {
            (Some(Type::Optional(own, _)), Some(Type::Optional(seen, _)))
            | (Some(Type::List(own)), Some(Type::List(seen))) => self.is_seen_item(*own, *seen),
            _ => {
                held != wanted
                    && self.sees_in_place(held, wanted)
                    && self.sees_in_place(wanted, held)
            }
        }
    }

    /// The item `smelt_value` of type `from` at `to` ([`Self::is_seen_item`]).
    fn seen_item_text(
        &self,
        from: TypeId,
        to: TypeId,
        scope: &RenderScope,
    ) -> Result<String, EmitError> {
        if let Some(list) = self.seen_list_text(from, to, scope)? {
            return Ok(list);
        }
        let item = self.rendered_at_type(&RustExpr::bound("smelt_value"), from, to, scope)?;
        Ok(item.delimited().to_owned())
    }

    /// Whether a value of type `held` holds a record, outside any other record, that is
    /// seen in place where the value goes to `wanted`: the conversion then reaches each
    /// one, which through the erased value would be a copy.
    pub(super) fn holds_seen_record(&self, held: TypeId, wanted: TypeId) -> bool {
        if held == wanted {
            return false;
        }
        if self.sees_in_place(held, wanted) {
            return true;
        }
        let (Some(own), Some(seen)) = (self.mir.types.get(held), self.mir.types.get(wanted)) else {
            return false;
        };
        match (own, seen) {
            (Type::Union(arms), Type::Union(others)) => arms.iter().any(|arm| {
                others
                    .iter()
                    .any(|other| self.holds_seen_record(*arm, *other))
            }),
            (Type::Class { .. }, _) | (_, Type::Class { .. }) => false,
            _ => {
                std::mem::discriminant(own) == std::mem::discriminant(seen)
                    && own
                        .children()
                        .zip(seen.children())
                        .any(|(part, other)| self.holds_seen_record(part, other))
            }
        }
    }

    /// The erasure of a list item of type `ty`, lent.
    fn item_erasure_text(&self, ty: TypeId, scope: &RenderScope) -> Result<String, EmitError> {
        let own = self.rust_type(ty, false, &scope.substitution())?;
        let erased = self.erase_rendered(&RustExpr::bound("smelt_item"), ty)?;
        Ok(format!(
            "|smelt_item: &{own}| {{ let smelt_item = smelt_item.clone(); {} }}",
            erased.delimited()
        ))
    }

    /// `converted`, the callable `smelt_value` of type `from` adapted to `to`,
    /// as the same JavaScript function (`seen.hit === own.hit`): both ends are
    /// slots of a record, so each is a shared callable or an absent one. Any other
    /// value is as it was converted.
    fn same_function(
        &self,
        converted: RustExpr,
        from: TypeId,
        to: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let present = |ty: TypeId| match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => (*inner, true),
            _ => (ty, false),
        };
        let ((from_function, optional), (to_function, _)) = (present(from), present(to));
        if !self.context.demand().has(Need::FunctionIdentity)
            || !self.is_callable_handle(from_function)?
            || !self.is_callable_handle(to_function)?
        {
            return Ok(converted);
        }
        let length = match self.mir.types.get(from_function) {
            Some(Type::Function(function)) => signature_length(function),
            _ => return Ok(converted),
        };
        let link = if optional {
            format!(
                "if let (Some(smelt_seen), Some(smelt_own)) = (&smelt_converted, &smelt_own_function) {{{link} }}",
                link = self.same_function_link("*smelt_seen", "*smelt_own", length)
            )
        } else {
            self.same_function_link("smelt_converted", "smelt_own_function", length)
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_own_function = smelt_value.clone(); let smelt_converted = {}; {link} smelt_converted }}",
            converted.delimited()
        )))
    }

    /// The conversions (`SmeltCodec`) of the type argument `ty`: its own, unless
    /// a `null` in it is a `None` those would take for `undefined`.
    fn codec_text(&self, ty: TypeId, scope: &RenderScope) -> Result<String, EmitError> {
        if !mentions_null(self.mir, ty) {
            return Ok(crate::view_retarget::DEFAULT_CODEC.to_owned());
        }
        let value = RustExpr::bound("smelt_value");
        Ok(format!(
            "SmeltCodec {{ erase: |smelt_value| {}, take: |smelt_value| {} }}",
            self.erase_rendered(&value, ty)?.delimited(),
            self.extract_rendered(&value, ty, scope)?.delimited()
        ))
    }

    /// Whether a record of type `source` is seen in place as one of type
    /// `target`, at `target`'s type arguments or behind a converting view.
    pub(super) fn sees_in_place(&self, source: TypeId, target: TypeId) -> bool {
        // One record at two lists of type arguments.
        if let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
            && from == to
        {
            return self.context.structural_views().retargets(*to);
        }
        self.shape_pair(source, target).is_some_and(|(from, to)| {
            let views = self.context.structural_views();
            views.converts(from, to)
                && (views.retargets(to) || self.views_at_arguments(source, target))
        })
    }

    /// Whether a record of type `source` is `target` without a conversion of
    /// its parts: seen in place, or copied where nobody can tell. A call keeps
    /// the type arguments its checker resolved for such an argument
    /// (`FunctionEmitter::pin_call`), and the conversion asks the same plan
    /// ([`Self::is_viewed`]).
    pub(super) fn record_fits(&self, source: TypeId, target: TypeId) -> bool {
        self.map_view_fits(source, target)
            || self.sees_in_place(source, target)
            || self.shape_pair(source, target).is_some_and(|(from, to)| {
                let views = self.context.structural_views();
                (views.converts(from, to) || views.copies(from, to))
                    && self.views_at_arguments(source, target)
            })
    }

    /// Whether a record of type `source` is planned to be seen in place as the
    /// view target `target`, at the very type arguments that one has
    /// (`StructuralViews::converts`).
    pub(super) fn is_viewed(&self, source: TypeId, target: TypeId) -> bool {
        self.shape_pair(source, target).is_some_and(|(from, to)| {
            self.context.structural_views().converts(from, to)
                && self.views_at_arguments(source, target)
        })
    }

    /// `value` (of shape type `source`) viewed as the view target `target`
    /// ([`Self::is_viewed`]): the same `Rc`, unsized into the target's trait
    /// object, or re-viewed through the source trait's conversion method.
    ///
    /// Behavior: the result is the same object as `value` (identity, writes
    /// both ways, own keys). Type preservation: the result has `target`'s
    /// handle type, `value` keeps its own, and nothing is erased.
    pub(super) fn write_view(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let (from, to) = self
            .shape_pair(source, target)
            .ok_or_else(|| EmitError::new("internal: a view of no record"))?;
        if std::env::var_os("SMELT_STRUCT_VIEW_TRACE").is_some() {
            let name = |symbol: Symbol| self.mir.symbols.get(symbol).unwrap_or("?").to_owned();
            #[expect(
                clippy::print_stderr,
                reason = "SMELT_STRUCT_VIEW_TRACE is an opt-in developer trace"
            )]
            {
                eprintln!("struct-view share {} -> {}", name(from), name(to));
            }
        }
        Ok(RustExpr::atom(crate::structural_views::upcast_handle_expr(
            self.mir,
            self.context,
            (from, to),
            &self.rendered_type(target)?.argument_list(),
            value,
        )?))
    }

    /// Why the record-to-record conversion `source -> target` builds a copy
    /// instead of a view. `None` when the two are not both records.
    pub(super) fn record_copy_reason(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Option<&'static str> {
        let (
            Some(Type::Class {
                name: from,
                args: from_args,
            }),
            Some(Type::Class {
                name: to,
                args: to_args,
            }),
        ) = (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return None;
        };
        let class = |name: Symbol| crate::classes::find_class(self.mir, name).is_some();
        Some(if from == to {
            "same-record-other-arguments"
        } else if class(*to) {
            "class-target"
        } else if class(*from)
            && crate::structural_views::view_source_fields(self.mir, *from).is_none()
        {
            "class-not-viewable"
        } else if !from_args.is_empty() || !to_args.is_empty() {
            "generic"
        } else if crate::structural_views::view_source_fields(self.mir, *from).is_none()
            || crate::structural_views::is_viewable_shape(self.mir, *to).is_none()
        {
            "callable-accessor-or-index-shape"
        } else if crate::structural_views::shares(self.mir, *from, *to) {
            "shares-but-no-flow-seen-or-subclass-redeclares-or-optional-property-held-at-another-type"
        } else {
            let held =
                crate::structural_views::view_source_fields(self.mir, *from).unwrap_or_default();
            let declared = crate::structural_views::is_viewable_shape(self.mir, *to)
                .map_or_default(|shape| {
                    crate::structural_views::viewed_properties(self.mir, shape)
                });
            if declared
                .iter()
                .all(|wanted| held.iter().any(|field| field.name == wanted.name))
            {
                "property-at-another-type"
            } else {
                "property-the-source-lacks"
            }
        })
    }

    /// With `SMELT_STRUCT_VIEW_TRACE` set, print one line to stderr for the
    /// record-to-record conversion `source -> target` the adapter is about to
    /// emit as a field-wise copy, naming why it is not a view. A measurement
    /// aid, the counterpart of `SMELT_LITERAL_RECORD_TRACE`: it is how the
    /// conversions that still copy are counted per cause.
    pub(super) fn trace_record_copy(&self, source: TypeId, target: TypeId) {
        if std::env::var_os("SMELT_STRUCT_VIEW_TRACE").is_none() {
            return;
        }
        let (
            Some(Type::Class { name: from, .. }),
            Some(Type::Class { name: to, .. }),
            Some(reason),
        ) = (
            self.mir.types.get(source),
            self.mir.types.get(target),
            self.record_copy_reason(source, target),
        )
        else {
            return;
        };
        let name = |symbol: Symbol| self.mir.symbols.get(symbol).unwrap_or("?").to_owned();
        #[expect(
            clippy::print_stderr,
            reason = "SMELT_STRUCT_VIEW_TRACE is an opt-in developer trace"
        )]
        {
            eprintln!("struct-view copy {} -> {} {reason}", name(*from), name(*to));
        }
    }

    /// The records a view held at the view target type `source` may stand for
    /// when it is a `target`; `None` when there is none.
    ///
    /// The cells tried are the ones both types can hold: `target`'s own cell
    /// and, when `target` is a view target too, each shape that implements
    /// both traits.
    pub(crate) fn viewed_records(&self, source: TypeId, target: TypeId) -> Option<ViewedRecords> {
        let (from, to) = self.shape_pair(source, target)?;
        let views = self.context.structural_views();
        if !views.is_target(from) || !self.context.is_reference_class(to) {
            return None;
        }
        // A polymorphic class handle holds the cell of any concrete class of
        // its hierarchy (`crate::class_polymorphism`).
        let polymorphic = self.context.polymorphic_classes();
        let hierarchy = |handle: Symbol| {
            if polymorphic.contains(&handle) {
                crate::class_polymorphism::concrete_classes(self.mir, polymorphic, handle)
            } else {
                Vec::new()
            }
        };
        let (from_cells, to_cells) = (hierarchy(from), hierarchy(to));
        let holds = |handle: Symbol, cell: Symbol| {
            handle == cell
                || views.converts(cell, handle)
                || (handle == from && from_cells.contains(&cell))
                || (handle == to && to_cells.contains(&cell))
        };
        let mut cells = Vec::new();
        for candidate in std::iter::once(to)
            .chain(std::iter::once(from))
            .chain(views.implementors(from).iter().copied())
        {
            if holds(from, candidate) && holds(to, candidate) && !cells.contains(&candidate) {
                cells.push(candidate);
            }
        }
        let records: Vec<_> = cells
            .into_iter()
            .flat_map(|cell| {
                self.cell_arguments(cell, source, target)
                    .into_iter()
                    .map(move |args| (cell, args))
            })
            .collect();
        (!records.is_empty()).then(|| ViewedRecords {
            seen: from,
            by_case: views.is_closed(from),
            records,
        })
    }

    /// The record of type `target` that `value`, a view of type `source`, stands for.
    pub(super) fn record_behind_view(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let viewed = self
            .viewed_records(source, target)
            .ok_or_else(|| EmitError::new("internal: no record behind the view is the target"))?;
        Ok(RustExpr::atom(format!(
            "{{ let smelt_struct_value = {}; {}.expect(\"a narrowed value is an instance of its narrowed class\") }}",
            value.cloned_value().tight(),
            self.write_viewed_record(&viewed, target)?
        )))
    }

    /// The handle bound to `smelt_struct_value`, a view, as an `Option` of the
    /// record type `target`: the same object when its cell is one of `viewed`
    /// ([`Self::viewed_records`]).
    pub(crate) fn write_viewed_record(
        &self,
        viewed: &ViewedRecords,
        target: TypeId,
    ) -> Result<String, EmitError> {
        let Some(Type::Class { name: to, .. }) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: a view of no record"));
        };
        let target_type = self.type_rust_name(*to)?;
        let handle = "smelt_struct_value";
        let mut text = "None".to_owned();
        for (cell, args) in viewed.records.iter().rev() {
            text = if viewed.by_case {
                let (found, _) = cases::picked(self.context, (viewed.seen, *cell), handle)?;
                let held = cases::held_text(self.context, *cell, *to, "smelt_cell.clone()")?;
                format!("if {found} {{ Some({target_type}({held})) }} else {{ {text} }}")
            } else {
                let cell_type = self.type_rust_name(*cell)?;
                let carried = self
                    .context
                    .type_param_elision()
                    .retain_carried(*cell, self.listed_args_here(*cell, args)?);
                let generics = if carried.is_empty() {
                    String::new()
                } else {
                    format!("<{}>", carried.join(", "))
                };
                format!(
                    "match ::std::rc::Rc::clone(&smelt_view_any).downcast::<{record_cell}>() {{ Ok(smelt_cell) => Some({target_type}({})), Err(_) => {text} }}",
                    cases::held_text(self.context, *cell, *to, "smelt_cell")?,
                    record_cell = crate::record_cell::cell_type(&cell_type, &generics)
                )
            };
        }
        Ok(if viewed.by_case {
            format!("{{ {text} }}")
        } else {
            format!("{{ let smelt_view_any = {handle}.0.clone().smelt_any(); {text} }}")
        })
    }

    /// The type arguments a cell of the record `cell` can have been built at when
    /// it is behind a handle of type `source` and one of type `target`.
    ///
    /// The two handles state those that their properties mention. A `Pair<A, B>`
    /// seen as a `Left<A>` says nothing of its `B`: there it is each instance of
    /// `Pair` that the program names and both handles can hold.
    fn cell_arguments(&self, cell: Symbol, source: TypeId, target: TypeId) -> Vec<Vec<TypeId>> {
        let handles: Vec<(Symbol, &[TypeId])> = [source, target]
            .into_iter()
            .filter_map(|handle| match self.mir.types.get(handle) {
                Some(Type::Class { name, args }) => Some((*name, args.as_slice())),
                _ => None,
            })
            .collect();
        let params = crate::structural_views::record_type_params(self.mir, cell);
        if params.is_empty() {
            return vec![Vec::new()];
        }
        let held_by_both = |args: &[TypeId]| {
            handles.iter().all(|(handle, wanted)| {
                self.arguments_seen_as(cell, args, *handle)
                    .is_some_and(|seen| seen == *wanted)
            })
        };
        if let Some((_, own)) = handles.iter().rev().find(|(handle, _)| *handle == cell) {
            return vec![own.to_vec()];
        }
        let mut seen_at = Vec::new();
        let mut stated = Vec::new();
        for (handle, wanted) in &handles {
            if let Some(own) = crate::structural_views::instance_args(self.mir, cell, *handle) {
                seen_at.extend(own);
                stated.extend(wanted.iter().copied().map(Some));
            }
        }
        let bindings = crate::generic_bindings::collect_bindings_from_types_in_scope(
            self.mir,
            &params,
            &seen_at,
            &stated,
            &self.current_function_type_params(),
            &|ty| crate::union_storage::union_is_concrete(self.mir, ty, &|_| false),
        );
        let told = params
            .iter()
            .map(|param| match bindings.get(*param)? {
                TypeParamBinding::Concrete(bound) => Some(bound),
                TypeParamBinding::Erased
                | TypeParamBinding::Unbound
                | TypeParamBinding::Conflict { .. }
                | TypeParamBinding::Unsupported(_) => None,
            })
            .collect::<Option<Vec<_>>>();
        if let Some(args) = told {
            return held_by_both(&args).then_some(args).into_iter().collect();
        }
        self.mir
            .types
            .all()
            .iter()
            .filter_map(|ty| {
                let Type::Class { name, args } = ty else {
                    return None;
                };
                (*name == cell).then_some(args)
            })
            .filter(|args| {
                !args.iter().any(|arg| {
                    crate::generic_bindings::visit_type_params(self.mir, *arg, &mut |_| true)
                }) && held_by_both(args)
            })
            .cloned()
            .collect()
    }
}

/// Whether `null` is part of the type `ty`.
fn mentions_null(mir: &Mir, ty: TypeId) -> bool {
    mir.types.holds(ty, |kind| {
        matches!(
            kind,
            Type::Optional(_, Absence::Null) | Type::None(Absence::Null)
        )
    })
}
