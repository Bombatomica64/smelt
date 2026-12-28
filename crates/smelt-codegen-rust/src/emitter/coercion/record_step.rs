//! How a record or a dictionary becomes another, decided before anything is
//! written.
//!
//! JavaScript has one kind of object, and handing one to a place of another type
//! hands over that object. So the first question is whether it can stay the same
//! one ([`SharedObject`]): the same handle, or a view of its cell. Only where Rust
//! has no such type is another object built from its properties, and
//! [`super::record_plan`] then says where each comes from.
//!
//! [`FunctionEmitter::record_step`] decides from the two types;
//! [`FunctionEmitter::write_record_step`] writes. A property is a part of the
//! value: converting it is [`FunctionEmitter::convert`]'s question.
//!
//! # Requirements
//!
//! Behavior: where the answer is a [`SharedObject`], a write through either name
//! is seen through the other and the two are `===`.
//!
//! Type preservation: only [`RecordStep::MapView`] goes through the erased value,
//! as the dictionary it answers is a view of one.

use smelt_hir::{Symbol, Type, TypeId};

use super::super::FunctionEmitter;
use super::super::render_scope::RenderScope;
use crate::EmitError;
use crate::rust::RustExpr;

/// How a record or a dictionary becomes another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum RecordStep {
    /// The record itself, at the callee's own type for it: the callee's type
    /// parameter is bound from this value.
    Handle,
    /// The same object.
    Shared(SharedObject),
    /// A new record of the members an object of the runtime has.
    HostMembers,
    /// The record behind a view, which a test found to be one of the target. Its
    /// properties do not pair up with the view's: `Cat` has `lives`, which the view
    /// `Named` lacks, and no `age`, which the view leaves optional.
    Behind,
    /// A cast no object passes; see [`FunctionEmitter::share_no_instance`].
    Impossible,
    /// A new record, property by property.
    Copied,
    /// The same conversion from inside itself, for a property that answers the
    /// record again.
    Reentered {
        /// Whether a function of the module does it. A type parameter has no name
        /// there: the property then keeps the default of its type.
        hoisted: bool,
    },
    /// A record as the dictionary its own index signature describes
    /// (`crate::emitter::keyed_record`).
    OwnDictionary,
    /// An instance as the live view a typed dictionary reads and writes.
    MapView,
    /// A dictionary at another value type, as the one it is
    /// ([`super::record_view`]).
    DictView,
    /// A new record of the entries of a dictionary, or the record it stands for.
    OfEntries,
}

/// How an object at another record type stays the same object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum SharedObject {
    /// The handle of a widened class at other type arguments
    /// (`crate::class_widening`): `Parser<number>` as `Parser<unknown>`.
    Widened,
    /// A converting view of the record, which is a view at the type `own`, at
    /// other type arguments (`crate::view_retarget`).
    Retargeted {
        /// The target's record at the arguments the object has.
        own: TypeId,
    },
    /// The same handle.
    Handle,
    /// An instance of a subclass as a polymorphic ancestor
    /// (`crate::class_polymorphism`).
    Upcast,
    /// A record as another that shares its properties
    /// (`crate::structural_views`).
    Viewed,
}

impl FunctionEmitter<'_> {
    /// How the record or dictionary `source` becomes the record or dictionary
    /// `target`; `None` when neither is about the other's properties, so that
    /// another rule converts them.
    ///
    /// # Errors
    /// A type the program does not have.
    pub(in crate::emitter) fn record_step(
        &self,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RecordStep>, EmitError> {
        let types = &self.mir.types;
        Ok(match (types.get(source), types.get(target)) {
            (Some(Type::Class { .. }), Some(Type::Class { .. })) => {
                self.record_at_record(source, target)?
            }
            (Some(Type::Dict(..)), Some(Type::Dict(..))) => self
                .is_viewed_dict(source, target, scope)
                .then_some(RecordStep::DictView),
            (Some(Type::Dict(..)), Some(Type::Class { .. })) => self
                .string_dict_record_adapter_available(source, target)
                .then_some(RecordStep::OfEntries),
            _ => None,
        })
    }

    /// [`Self::record_step`] of two records.
    fn record_at_record(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<RecordStep>, EmitError> {
        if self.binds_callee_record(source, target) {
            return Ok(Some(RecordStep::Handle));
        }
        if let Some(shared) = self.shared_object(source, target)? {
            return Ok(Some(RecordStep::Shared(shared)));
        }
        // A class of the runtime has no fields to pair: its data is behind the
        // accessors of the prelude's struct. But it has members, and TypeScript
        // assigns by members: a `Response` is a `ResponseInit`, for it has
        // `status`, `statusText` and `headers`.
        if self.host_class_record_adapter_available(source, target) {
            return Ok(Some(RecordStep::HostMembers));
        }
        if self
            .structural_record_adapter_fields(source, target)
            .is_none()
        {
            if self.viewed_records(source, target).is_some() {
                return Ok(Some(RecordStep::Behind));
            }
            return Ok(self
                .share_no_instance(source, target)
                .then_some(RecordStep::Impossible));
        }
        // A property is converted inside its record, and one that is a function
        // may answer the record again (es-toolkit's `CurriedFunction1<T1, R>`
        // answers a `CurriedFunction1<T1, R>`).
        if self.is_type_expanding(source, target) {
            return Ok(Some(RecordStep::Reentered {
                hoisted: self.module_spelling(source)?.is_some()
                    && self.module_spelling(target)?.is_some(),
            }));
        }
        Ok(Some(RecordStep::Copied))
    }

    /// Whether `target` is `source`'s record at type parameters of the callee
    /// alone, each of which is bound from this value: there is nothing to convert
    /// and the callee's parameters have no name here.
    fn binds_callee_record(&self, source: TypeId, target: TypeId) -> bool {
        let types = &self.mir.types;
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, args })) =
            (types.get(source), types.get(target))
        else {
            return false;
        };
        from == to
            && !args.is_empty()
            && args.iter().all(|arg| {
                matches!(types.get(*arg), Some(Type::TypeParam { name })
                    if !self.current_function_has_type_param(*name))
            })
    }

    /// How an object of type `source` at the type `target` stays the same object;
    /// `None` when a conversion would have to build another one. The one place
    /// that decides it.
    pub(in crate::emitter) fn shared_object(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<SharedObject>, EmitError> {
        if self.is_widened_elsewhere(source, target)? {
            return Ok(Some(SharedObject::Widened));
        }
        // A type parameter of the callee is bound from this value instead.
        let spelled = self.current_function_type_params();
        let binds = crate::generic_bindings::visit_type_params(self.mir, target, &mut |name| {
            !spelled.contains(&name)
        });
        if !binds && let Some(own) = self.viewed_elsewhere(source, target, &spelled)? {
            return Ok(Some(SharedObject::Retargeted { own }));
        }
        // A reference class is a handle on a shared cell, so the handle is the
        // object. At other type arguments it is another Rust type: with no
        // converting view either (a function over a type parameter has none), the
        // properties are converted.
        let name = |ty| match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        };
        if self.is_reference_class_type(target)
            && name(source) == name(target)
            && (binds || !self.is_record_at_other_arguments(source, target, &spelled)?)
        {
            return Ok(Some(SharedObject::Handle));
        }
        if self.is_upcast(source, target) {
            return Ok(Some(SharedObject::Upcast));
        }
        Ok(self
            .is_viewed(source, target)
            .then_some(SharedObject::Viewed))
    }

    /// Whether `source` and `target` are one object type at type arguments that
    /// are two Rust types, `spelled` being the type parameters they may name.
    fn is_record_at_other_arguments(
        &self,
        source: TypeId,
        target: TypeId,
        spelled: &std::collections::HashSet<Symbol>,
    ) -> Result<bool, EmitError> {
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, args })) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(false);
        };
        if from != to || args.is_empty() || self.mir.has_class(*from) {
            return Ok(false);
        }
        self.without_erasure_records(|| {
            let held = self.retargeted_type(source, spelled)?;
            Ok(held.differs_from(&self.retargeted_type(target, spelled)?))
        })
    }

    /// `value` as the record or dictionary `target`, by `step`, which is
    /// [`Self::record_step`] of `ends`.
    ///
    /// # Errors
    /// When a property cannot be written.
    pub(in crate::emitter) fn write_record_step(
        &self,
        step: RecordStep,
        value: &RustExpr,
        ends: (TypeId, TypeId),
        scope: &RenderScope,
    ) -> Result<RustExpr, EmitError> {
        let (source, target) = ends;
        match step {
            RecordStep::Handle => Ok(value.cloned_value()),
            RecordStep::Shared(shared) => self.write_shared_object(shared, value, source, target),
            RecordStep::HostMembers => self.record_of_host_members(value, source, target, scope),
            RecordStep::Behind => self.record_behind_view(value, source, target),
            RecordStep::Impossible => Ok(RustExpr::atom(
                "panic!(\"a narrowed value is not an instance of its narrowed class\")".to_owned(),
            )),
            RecordStep::Copied => self.copied_record(value, source, target, scope),
            RecordStep::Reentered { hoisted: true } => {
                self.hoisted_record_copy(value, source, target)
            }
            // The place has the record's type already, so the record itself, of
            // another type, would not do.
            RecordStep::Reentered { hoisted: false } => self.default_value(target),
            RecordStep::OwnDictionary => Ok(Self::own_dictionary(value)),
            RecordStep::MapView => {
                let Some(Type::Class { name, .. }) = self.mir.types.get(source) else {
                    return Err(EmitError::new("internal: a map view of no record"));
                };
                let view = self.map_view_of_instance(value, *name)?;
                let unknown = self.type_id(Type::Unknown)?;
                self.rendered_at_type(&view, unknown, target, scope)
            }
            RecordStep::DictView => self.dict_view(value, source, target, scope),
            RecordStep::OfEntries => {
                let Some(Type::Dict(key, item)) = self.mir.types.get(source) else {
                    return Err(EmitError::new("internal: a record of no dictionary"));
                };
                self.record_of_entries(value, (*key, *item), target, scope)
            }
        }
    }

    /// `value`, an object of type `source`, as the same object at `target`.
    fn write_shared_object(
        &self,
        shared: SharedObject,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        match shared {
            SharedObject::Widened => self.write_widened(value, source, target),
            SharedObject::Retargeted { own } => {
                let spelled = self.current_function_type_params();
                self.write_retarget(value, (source, own, target), &spelled)
            }
            SharedObject::Handle => Ok(value.cloned_value()),
            SharedObject::Upcast => self.write_upcast(value, source, target),
            SharedObject::Viewed => self.write_view(value, source, target),
        }
    }
}
