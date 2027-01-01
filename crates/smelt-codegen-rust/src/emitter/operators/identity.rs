//! Which object a value is: what `===` compares for two objects.
//!
//! [`Identity`] says where the identity of a value of a type is read, decided
//! from the types alone. Two objects compare in one space of identities: the
//! object id every container and host object takes from one counter, or the
//! address of a record's cell. [`FunctionEmitter::identity_beside`] picks the
//! space two operands share.
//!
//! A Rust `Clone` of each of these types shares the identity, so the clones the
//! generated code makes do not change the answer.

use smelt_hir::{Symbol, Type, TypeId};
use smelt_stdlib::StdlibClass;

use super::super::FunctionEmitter;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;
use crate::structural_views::cases;

/// Where the identity of an object is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Identity {
    /// The object id it answers: a list, or an object of the host.
    ObjectId,
    /// The object id one of its fields holds: a dictionary, a map, a set, a
    /// regular expression or a match.
    IdField,
    /// The address of the store its handles share: a mutable container of
    /// Python's `collections`.
    Store,
    /// The address of the iterator a generator adapts, or its own.
    Generator,
    /// The address of the cell a handle that may be a view has its root in.
    ViewRoot,
    /// The address of the cell of a handle of this record.
    Cell(Symbol),
    /// The object id a record has once it is erased, which is the one of the
    /// dictionary it may have been made from.
    ErasedRecord(Symbol),
    /// The object this record stands in for, or itself.
    StandsFor(Symbol),
    /// That of the container an instance of a class that extends one holds.
    Held(Box<HeldIdentity>),
}

impl Identity {
    /// Whether it is read from the value itself, and not from its erased form.
    pub(in crate::emitter) const fn is_typed(&self) -> bool {
        match self {
            Self::ObjectId | Self::IdField | Self::Store | Self::Cell(_) => true,
            Self::Generator
            | Self::ViewRoot
            | Self::ErasedRecord(_)
            | Self::StandsFor(_)
            | Self::Held(_) => false,
        }
    }
}

/// The container an instance of a class that extends one holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::emitter) struct HeldIdentity {
    /// The type of the instance.
    instance: TypeId,
    /// The field with the container.
    contents: Symbol,
    /// Where the container's own identity is read.
    identity: Identity,
}

impl FunctionEmitter<'_> {
    /// Whether `===` compares values of type `ty` by the object they are rather
    /// than by contents.
    pub(in crate::emitter) fn is_reference_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(
                Type::List(_)
                    | Type::Dict(_, _)
                    | Type::JsMap(_, _)
                    | Type::Set(_)
                    | Type::Tuple(_)
                    | Type::Class { .. }
                    | Type::Function(_)
                    | Type::Generator {
                        is_async: false,
                        ..
                    }
            )
        )
    }

    /// Where the identity of a value of type `ty` is read; `None` where its Rust
    /// type keeps none: a dictionary in a `HashMap`, a tuple, a record held by
    /// value. A class compared by `===` is never one of those: `classify`
    /// gives it a handle.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only class handles and the containers with an object id carry a JavaScript identity"
    )]
    pub(in crate::emitter) fn identity(&self, ty: TypeId) -> Option<Identity> {
        match self.mir.types.get(ty)? {
            Type::List(_) => Some(Identity::ObjectId),
            Type::Generator {
                is_async: false, ..
            } => Some(Identity::Generator),
            Type::Dict(key, _)
                if self.dict_uses_smelt_record(*key) || self.dict_uses_js_key_map(*key) =>
            {
                Some(Identity::IdField)
            }
            Type::JsMap(_, _) | Type::Set(_) => Some(Identity::IdField),
            Type::Class { name, .. } => self.class_identity(*name),
            _ => None,
        }
    }

    /// Where the identity of an instance of `class` is read.
    fn class_identity(&self, class: Symbol) -> Option<Identity> {
        if self.is_regexp_class_symbol(class).unwrap_or(false)
            || self.is_match_class_symbol(class).unwrap_or(false)
        {
            return Some(Identity::IdField);
        }
        // A class of the runtime that erases through an adapter is a JavaScript
        // object, and mints an id when it is built. `==` of the Rust type
        // compares contents, which `toEqual` asks and `===` never does.
        if self
            .stdlib_class_of_symbol(class)
            .ok()
            .flatten()
            .is_some_and(StdlibClass::erases_through_adapter)
        {
            return Some(Identity::ObjectId);
        }
        if self
            .stdlib_class_of_symbol(class)
            .ok()
            .flatten()
            .is_some_and(|known| {
                matches!(
                    known,
                    StdlibClass::PyDeque
                        | StdlibClass::PyCounter
                        | StdlibClass::PyDefaultDict
                        | StdlibClass::PyOrderedDict
                )
            })
        {
            return Some(Identity::Store);
        }
        // A widened handle may be a placeholder over a view
        // (`crate::class_widening`).
        if self.context.is_widened_class(class) || self.context.structural_views().retargets(class)
        {
            return Some(Identity::ViewRoot);
        }
        self.context
            .is_reference_class(class)
            .then_some(Identity::Cell(class))
    }

    /// Where the identity of a value of type `ty` is read when it is compared
    /// with a value of type `other`: in the space the two share.
    ///
    /// A record beside a dictionary, which may be its adopted view
    /// (`SmeltRecord::smelt_adopt_typed`), is read by its erased object id, and so
    /// is one beside an `Error`, which is that object for a class that extends it. An
    /// instance of a class that extends `Map` or `Set` beside a container is
    /// read by the container it holds. Two records of which one may stand in for
    /// another object (`crate::stray_storage::records`) are read by the object
    /// they are.
    pub(in crate::emitter) fn identity_beside(
        &self,
        ty: TypeId,
        other: TypeId,
    ) -> Option<Identity> {
        let record = match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) if self.context.is_reference_class(*name) => Some(*name),
            _ => None,
        };
        let is_dictionary = matches!(self.mir.types.get(other), Some(Type::Dict(key, _)) if self.dict_uses_smelt_record(*key));
        if let Some(name) = record
            && (is_dictionary || self.is_object_handle_type(other))
            && self.context.demand().has(Need::Unknown)
        {
            return Some(Identity::ErasedRecord(name));
        }
        if record.is_some()
            && matches!(
                self.mir.types.get(other),
                Some(Type::JsMap(..) | Type::Set(_))
            )
            && let Some((contents, held)) = self.held_container_field(ty)
        {
            return self.identity(held).map(|identity| {
                Identity::Held(Box::new(HeldIdentity {
                    instance: ty,
                    contents,
                    identity,
                }))
            });
        }
        if let Some(name) = record
            && self.is_plain_handle(ty)
            && self.is_plain_handle(other)
            && (self.may_stand_in(ty) || self.may_stand_in(other))
        {
            return Some(Identity::StandsFor(name));
        }
        self.identity(ty)
    }

    /// Whether `ty` is a class handle that holds its object's own cell, so that
    /// its `==` compares the cells.
    pub(super) fn is_plain_handle(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. })
                if self.context.is_reference_class(*name)
                    && !self.context.is_widened_class(*name)
                    && !self.context.structural_views().retargets(*name)
        )
    }

    /// Whether an object of type `ty` may stand in for another one, or be stood
    /// in for.
    fn may_stand_in(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. }) if self.context.strays().stands_in(*name)
        )
    }

    /// The identity of the value `read`, taken where `identity` says.
    pub(in crate::emitter) fn write_identity(
        &self,
        identity: &Identity,
        read: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let value = &read.read_in_place();
        Ok(match identity {
            Identity::ObjectId => value.postfix(".id()"),
            Identity::IdField => value.postfix(".id"),
            Identity::Store => RustExpr::atom(format!(
                "::std::rc::Rc::as_ptr(&{}).addr()",
                value.postfix(".store").delimited()
            )),
            Identity::Generator => value.postfix(".identity()"),
            Identity::ViewRoot => RustExpr::atom(format!(
                "(({}).smelt_identity() as usize)",
                value.delimited()
            )),
            Identity::Cell(record) => RustExpr::atom(format!(
                "({})",
                cases::address_text(self.context, *record, &format!("({})", value.delimited()))
            )),
            Identity::ErasedRecord(record) => {
                RustExpr::atom(crate::function_identity::reference_object_id(
                    self.context,
                    *record,
                    &format!("({})", value.delimited()),
                ))
            }
            Identity::StandsFor(record) => RustExpr::atom(format!(
                "smelt_record_identity(&{})",
                cases::shared_cell(self.context, *record, &format!("({})", value.delimited()))
            )),
            Identity::Held(held) => {
                let container =
                    self.reference_field_read_expr(value, held.instance, held.contents)?;
                self.write_identity(&held.identity, &container.cloned_value())?
            }
        })
    }

    /// Whether two values, each with where its identity is read, are one object.
    pub(in crate::emitter) fn write_same_identity(
        &self,
        (left, left_identity): (&RustExpr, &Identity),
        (right, right_identity): (&RustExpr, &Identity),
    ) -> Result<RustExpr, EmitError> {
        Ok(RustExpr::loose(format!(
            "{} == {}",
            self.write_identity(left_identity, left)?
                .as_binary_operand(),
            self.write_identity(right_identity, right)?
                .as_binary_operand()
        )))
    }
}
