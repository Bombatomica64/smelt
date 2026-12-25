//! Crossing shapes: the questions the coercion seam asks before it emits.
//!
//! Whether a value of one type can be rendered at another (a dictionary value
//! into a record field, a callback into a differently-shaped function slot, a
//! value into an optional's inner type), and the field or element shape an
//! adapter will walk (a class's storage fields, a function's trailing rest
//! element). Pure predicates over MIR types: nothing here renders Rust text or
//! re-enters a coercion verb, so every adapter can ask them without depending
//! on another adapter.

use super::*;
use crate::generic_bindings::substitute_existing_type;

impl FunctionEmitter<'_> {
    /// Returns whether `source` can be coerced before wrapping into `Option`.
    pub(super) fn can_coerce_to_optional_inner(&self, source: TypeId, inner: TypeId) -> bool {
        self.has_dynamic_shape(inner)
            || self.structural_record_adapter_available(source, inner)
            || self.string_dict_record_adapter_available(source, inner)
            || self.builtin_value_at_record(source, inner)
            || self.record_reads_as_dict(source, inner)
            || self.host_value_reads_erased(source, inner)
            || self.callable_object_and_function(source, inner)
            || matches!(
                (self.mir.types.get(source), self.mir.types.get(inner)),
                (Some(Type::Int), Some(Type::Float))
                    | (Some(Type::Float), Some(Type::Int | Type::FixedInt(_)))
                    | (Some(Type::FixedInt(_)), Some(Type::Float))
                    | (
                        Some(Type::Int | Type::Float | Type::Bool),
                        Some(Type::PyInt)
                    )
                    | (Some(Type::PyInt), Some(Type::Float | Type::Int))
                    | (Some(Type::List(_)), Some(Type::Tuple(_)))
                    | (Some(Type::List(_)), Some(Type::List(_)))
                    | (Some(Type::Dict(_, _)), Some(Type::Dict(_, _)))
                    | (Some(Type::Function(_)), Some(Type::Function(_)))
            )
    }

    /// Whether a generated record (a struct of declared fields) is asked for
    /// at a dictionary type: the object of its own enumerable properties.
    pub(super) fn record_reads_as_dict(&self, source: TypeId, target: TypeId) -> bool {
        matches!(self.mir.types.get(target), Some(Type::Dict(_, _)))
            && self
                .structural_record_fields(source)
                .is_some_and(|fields| !fields.is_empty())
    }

    /// Whether a concrete host value (`Blob`, `Headers`) is asked for at a
    /// type whose adapters read an erased object: a collection, or the record
    /// of an object type (`source as { type: string }` where `instanceof`
    /// narrowed `source` to a `Blob`). A class is nominal, and a record every
    /// member of which the host class exposes has its own adapter
    /// (`structural_record_adapter`).
    pub(super) fn host_value_reads_erased(&self, source: TypeId, target: TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.mir.types.get(source) else {
            return false;
        };
        let reads_erased = match self.mir.types.get(target) {
            Some(Type::Dict(_, _) | Type::List(_) | Type::Set(_)) => true,
            Some(Type::Class { name: record, .. }) => {
                crate::classes::find_class(self.mir, *record).is_none()
                    && self.can_extract_unknown_object_record(target)
                    && !self.structural_record_adapter_available(source, target)
            }
            _ => false,
        };
        reads_erased
            && self
                .stdlib_class_of_symbol(*name)
                .ok()
                .flatten()
                .is_some_and(smelt_stdlib::StdlibClass::erases_through_adapter)
    }

    /// Returns true when a string-keyed dictionary can fill a structural record.
    fn string_dict_record_adapter_available(&self, source: TypeId, target: TypeId) -> bool {
        let Some(Type::Dict(source_key, _)) = self.mir.types.get(source) else {
            return false;
        };
        self.mir.types.get(*source_key).is_some_and(Type::is_text)
            && self.is_structural_record_adapter_target(target)
            && self
                .structural_record_fields(target)
                .is_some_and(|fields| !fields.is_empty())
    }

    /// Returns whether an erased object can be safely expanded into a record.
    ///
    /// Expansion depth is guarded while rendering so callback-bearing records
    /// may retain nested option bags without infinitely expanding cyclic shapes.
    pub(super) fn can_extract_unknown_object_record(&self, target: TypeId) -> bool {
        self.structural_record_fields(target)
            .is_some_and(|fields| !fields.is_empty())
    }

    /// Returns matching source/target fields for a structural record adapter.
    pub(super) fn structural_record_adapter_fields(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Option<Vec<(Option<MirField>, MirField)>> {
        if source == target || !self.is_structural_record_adapter_target(target) {
            return None;
        }
        // A field the source class redeclares is stored, and so read here, at
        // its declaring level's type (`redeclared_field`).
        let source_fields: Vec<MirField> = self
            .structural_record_fields(source)?
            .into_iter()
            .map(|mut field| {
                if let Some(stored) = self.redeclared_field_storage(source, field.name) {
                    field.ty = stored;
                }
                field
            })
            .collect();
        let target_fields = self.structural_record_fields(target)?;
        if target_fields.is_empty() {
            // A field-less base class is still a distinct struct, and an
            // instance of a class extending it converts to it (`function
            // f(): Model { return new User(); }` with neither declaring a
            // field): nothing to pair, but the value must be rebuilt as the
            // base or the result is `expected Model, found User`.
            let subclass_of_target = matches!(
                (self.mir.types.get(source), self.mir.types.get(target)),
                (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. }))
                    if crate::classes::class_chain_contains(self.mir, *from, *to)
            );
            return subclass_of_target.then(Vec::new);
        }
        let field_key =
            |field: &MirField| Some(self.context.names().field_text(self.mir, field.name));
        // A DOWNCAST: the target declares every source field and adds more
        // (`base as Derived` where `interface Derived extends Base`). `tsc`
        // only accepts an assertion between comparable types, and a target that
        // is not assignable from the source must then be assignable TO it, so
        // this shape reaches codegen only through an assertion. At runtime the
        // added properties are absent until the source assigns them
        // (`handlerSet.params = {}` right after the cast); the adapter fills
        // them with their default value, the non-optional spelling of absent.
        let is_downcast = !source_fields.is_empty()
            && source_fields.iter().all(|source_field| {
                target_fields
                    .iter()
                    .any(|target_field| field_key(target_field) == field_key(source_field))
            });
        let mut adapted_fields = Vec::new();
        for target_field in target_fields {
            let source_field = source_fields
                .iter()
                .find(|field| field_key(field) == field_key(&target_field))
                .cloned();
            if source_field.is_none()
                && !is_downcast
                && !self.is_virtual_method_storage_field(target, target_field.name)
                && !self.is_interface_method_slot_bound_by_source(source, target, target_field.name)
                && !self.class_getter_answers(source, target, target_field.name)
                && !matches!(
                    self.mir.types.get(target_field.ty),
                    Some(Type::Optional(..))
                )
            {
                return None;
            }
            adapted_fields.push((source_field, target_field));
        }
        Some(adapted_fields)
    }

    /// Returns whether a nominal Rust storage type may receive field-wise values.
    ///
    /// Interface records always use structural assignment. Class storage is
    /// also adapted when a source value exposes every destination field, which
    /// covers TypeScript base-class references emitted as concrete Rust
    /// structs.
    pub(super) fn is_structural_record_adapter_target(&self, target: TypeId) -> bool {
        matches!(self.mir.types.get(target), Some(Type::Class { .. }))
    }

    /// Whether a value of type `source` used at `target` is a string, number,
    /// boolean, bigint or array at a record type (`"abc"` at `{ length: number }`).
    ///
    /// Such a value has the members of its prototype, so the record is read off
    /// it member by member, as for an erased one (`smelt_record_source`).
    pub(super) fn builtin_value_at_record(&self, source: TypeId, target: TypeId) -> bool {
        self.indexes_utf16()
            && matches!(
                self.mir.types.get(source),
                Some(
                    Type::String
                        | Type::Float
                        | Type::Int
                        | Type::Bool
                        | Type::BigInt
                        | Type::List(_)
                        | Type::Tuple(_)
                )
            )
            && self.is_record_of_builtin_members(target)
    }

    /// Whether `ty` is a class or an object type the program declares, stored
    /// as its generated struct, whose members a value that is not an object can
    /// have (`record::builtin_member_keys`).
    pub(in crate::emitter) fn is_record_of_builtin_members(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. })
                if self.mir.has_class(*name) || self.mir.has_interface(*name)
        ) && !self.is_erased_class_type(ty)
            && self.structural_record_fields(ty).is_some_and(|fields| {
                super::record::builtin_member_keys(self.mir, &fields).is_some()
            })
    }

    /// Whether a string-keyed dictionary's value type can populate a record field.
    ///
    /// The sibling emitter modules use this to ask "would the field-wise adapter
    /// have something to put here?" without emitting the adapter — see
    /// `union::record_member_accepts_source_fields`.
    pub(in crate::emitter) fn dict_value_fits_field(&self, value: TypeId, field: TypeId) -> bool {
        self.can_render_dict_value_as(value, field)
    }

    /// Returns whether a dictionary value can be meaningfully assigned to a field.
    pub(super) fn can_render_dict_value_as(&self, source: TypeId, target: TypeId) -> bool {
        self.can_render_non_function_dict_value_as(source, target)
            || self.can_adapt_rendered_function_value(source, target)
            || self.callable_object_and_function(source, target)
    }

    /// Whether one of the types is a callable object's and the other a
    /// function's: the object is read as the function in its slot
    /// (`callable_object_call_slot_expr`), and the function fills the slot of a
    /// new object (`callable_interface_from_function_expr`).
    fn callable_object_and_function(&self, source: TypeId, target: TypeId) -> bool {
        let function = |ty| matches!(self.mir.types.get(ty), Some(Type::Function(_)));
        let object = |ty| self.callable_interface_call_field_ty(ty).is_some();
        function(target) && object(source) || function(source) && object(target)
    }

    /// Whether a record whose values are `source` can never hold a value of
    /// the field type `target`, because `target` is a union emitted as a
    /// concrete enum and `source` is none of its arms.
    ///
    /// Projecting `{ method: 'HEAD' }` (`Record<string, string>`) into
    /// `RequestInit` reaches `headers: Record | Headers | [string, string][]`;
    /// a string is not a header list, so the key is absent for every value the
    /// record can hold. An erased or union-typed source is still projected at
    /// run time.
    pub(super) fn record_value_misses_concrete_union(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> bool {
        source != target
            && !matches!(
                self.mir.types.get(source),
                Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
            )
            && self
                .concrete_union_members(target)
                .is_some_and(|members| !members.contains(&source))
    }

    /// Returns whether a non-callback dictionary value can populate a field.
    fn can_render_non_function_dict_value_as(&self, source: TypeId, target: TypeId) -> bool {
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(target) {
            // An optional field accepts the inner type (the `get` already supplies
            // the outer `Option`) or an absent value. It must ALSO accept a source
            // that is itself optional-shaped — the checks below reach that through
            // `source == target` — so fall through rather than returning here. The
            // early return dropped every field whose dictionary value carried the
            // same `Option<T>` the field declares: an object literal
            // `{ edges: ['leading'] }` projected into an interface whose `edges` is
            // `Array<...> | undefined` silently became `edges: None`.
            if self.can_render_non_function_dict_value_as(source, *inner)
                || matches!(self.mir.types.get(source), Some(Type::None(_)))
            {
                return true;
            }
        }
        source == target
            || self.structural_record_adapter_available(source, target)
            || self.string_dict_record_adapter_available(source, target)
            || matches!(
                (self.mir.types.get(source), self.mir.types.get(target)),
                (Some(Type::Int), Some(Type::Float))
                    | (Some(Type::Float), Some(Type::Int))
                    // A Bun `int32` field the frontend proved every literal
                    // store into (`lowering::int32`).
                    | (Some(Type::Float), Some(Type::FixedInt(_)))
                    | (
                        Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_)),
                        _
                    )
                    | (
                        _,
                        Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_))
                    )
            )
            || self.is_erased_class_type(source)
            || self.is_erased_class_type(target)
            || self.generator_adapter_available(source, target)
            || self.container_items_render_as(source, target)
    }

    /// Whether `source` and `target` are containers (or promises) of one kind whose items a
    /// dictionary value can hold at the other's type: a list of `RegExpRouter`s
    /// fills a field that is a list of `Router`s, item by item.
    fn container_items_render_as(&self, source: TypeId, target: TypeId) -> bool {
        match (self.mir.types.get(source), self.mir.types.get(target)) {
            (Some(Type::List(from)), Some(Type::List(to)))
            | (Some(Type::Set(from)), Some(Type::Set(to)))
            | (Some(Type::Future(from)), Some(Type::Future(to))) => {
                self.can_render_dict_value_as(*from, *to)
            }
            (Some(Type::Dict(from_key, from)), Some(Type::Dict(to_key, to))) => {
                from_key == to_key && self.can_render_dict_value_as(*from, *to)
            }
            (Some(Type::Tuple(from)), Some(Type::Tuple(to))) => {
                from.len() == to.len()
                    && from.iter().zip(to).all(|(from_item, to_item)| {
                        self.can_render_dict_value_as(*from_item, *to_item)
                    })
            }
            _ => false,
        }
    }

    /// Whether a synchronous generator of `source` converts to one of
    /// `target` through `SmeltGenerator::adapt`, the arm of
    /// `rendered_at_type` that re-types one state machine: each value sent in
    /// (`next`, a `return` argument) converts from the target's type to the
    /// source's, and each step out (a yield, a completion) from the source's
    /// to the target's. An `Iterable<T>` is a thunk answering such a
    /// generator, so a callback taking an `Iterable<number>` given where an
    /// erased `Iterable<T>` is passed adapts through this.
    fn generator_adapter_available(&self, source: TypeId, target: TypeId) -> bool {
        let (
            Some(&Type::Generator {
                is_async: false,
                yield_ty: source_yield,
                return_ty: source_return,
                next_ty: source_next,
            }),
            Some(&Type::Generator {
                is_async: false,
                yield_ty: target_yield,
                return_ty: target_return,
                next_ty: target_next,
            }),
        ) = (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return false;
        };
        [
            (target_next, source_next),
            (target_return, source_return),
            (source_yield, target_yield),
            (source_return, target_return),
        ]
        .into_iter()
        .all(|(from, to)| self.can_render_dict_value_as(from, to))
    }

    /// The generated field `field` of a concrete class/interface storage type:
    /// [`Self::structural_record_fields`]' entry of that name, with only that
    /// field substituted (a class's layout is indexed by name).
    pub(in crate::emitter) fn structural_record_field(
        &self,
        ty: TypeId,
        field: Symbol,
    ) -> Option<MirField> {
        let Some(Type::Class { name, args }) = self.mir.types.get(ty) else {
            return None;
        };
        if let Some(class) = crate::classes::find_class(self.mir, *name) {
            let declared = self.class_layout(class).field(field)?.clone();
            return self
                .substitute_record_field_type_params(&class.type_params, args, vec![declared])
                .pop();
        }
        self.structural_record_fields(ty)?
            .into_iter()
            .find(|candidate| candidate.name == field)
    }

    /// Returns the generated fields for a concrete class/interface storage type.
    pub(in crate::emitter) fn structural_record_fields(&self, ty: TypeId) -> Option<Vec<MirField>> {
        let Some(Type::Class { name, args }) = self.mir.types.get(ty) else {
            return None;
        };
        // The struct that owns the symbol answers: a class over a same-named
        // interface, which merges into it (see `names::type_claim_order`).
        if let Some(class) = crate::classes::find_class(self.mir, *name) {
            return Some(self.substitute_record_field_type_params(
                &class.type_params,
                args,
                self.class_fields(class),
            ));
        }
        let interface = self
            .mir
            .interfaces
            .iter()
            .find(|interface| interface.name == *name)?;
        let fields = crate::classes::effective_interface_fields(self.mir, interface);
        Some(self.substitute_record_field_type_params(&interface.type_params, args, fields))
    }

    /// Substitute concrete class/interface arguments into structural fields.
    ///
    /// Generated storage structs keep their Rust generic parameters, but
    /// adapter emission usually works with an instantiated type such as
    /// `MatchFnResult<f64>`. Field reads must therefore use the instantiated
    /// payload type instead of the declaration-time type parameter.
    pub(in crate::emitter) fn substitute_record_field_type_params(
        &self,
        type_params: &[smelt_hir::TypeParamDef],
        args: &[TypeId],
        fields: Vec<MirField>,
    ) -> Vec<MirField> {
        // A parameter the reference leaves off takes its declared default, as
        // the type renderer does (see the `Type::Class` arm of `rust_type`),
        // so a field's type matches the struct the reference renders as.
        let substitutions = type_params
            .iter()
            .enumerate()
            .filter_map(|(index, param)| {
                args.get(index)
                    .copied()
                    .or(if args.is_empty() { None } else { param.default })
                    .map(|arg| (param.name, arg))
            })
            .collect::<HashMap<_, _>>();
        if substitutions.is_empty() {
            return fields;
        }
        fields
            .into_iter()
            .map(|mut field| {
                // A declared union without an enum of its own is stored erased
                // whatever the record is instantiated at: every write, read and
                // adapter sees the declared storage, not the instance's enum.
                // A callable field is a slot with the ABI it declares, which its
                // writes and its calls adapt (`emitter::record_slot_abi`).
                let is_slot = matches!(self.mir.types.get(field.ty), Some(Type::Function(_)));
                if is_slot || !self.is_stored_as_declared(field.ty, &substitutions) {
                    field.ty = self.substitute_type_params_late(field.ty, &substitutions);
                } else if self.is_erased_union(field.ty)
                    && let Some(unknown) = self.existing_type_id(Type::Unknown)
                {
                    field.ty = unknown;
                }
                field
            })
            .collect()
    }

    /// Whether the field type `ty` of a generic record is stored the same at
    /// every instantiation, and read at the one `substitutions` gives: the type
    /// parameters it mentions all stand inside a union that is stored erased
    /// (`T | string`).
    ///
    /// A read of the field converts it to the instance's type, so the conversion
    /// must stay the object the record holds, which depends on what the union
    /// holds at this instance ([`Self::stays_one_object_erased`]). A tuple has no
    /// storage of its own. Any container of such a union would be read as a copy
    /// that loses the writes made through it, and is not converted. That includes
    /// a list: its link to a typed list lasts only as long as the typed list the
    /// record was built from.
    fn is_stored_as_declared(&self, ty: TypeId, substitutions: &HashMap<Symbol, TypeId>) -> bool {
        if !crate::deep_equality::mentions_type_param(self.mir, ty, 0) {
            return false;
        }
        match self.mir.types.get(ty) {
            Some(Type::Union(_)) => self.is_shared_erased_union(ty, substitutions),
            Some(Type::Optional(inner, _) | Type::Mapped(inner)) => {
                self.is_stored_as_declared(*inner, substitutions)
            }
            Some(Type::Tuple(items)) => items.iter().all(|item| {
                !crate::deep_equality::mentions_type_param(self.mir, *item, 0)
                    || self.is_stored_as_declared(*item, substitutions)
                    || self.is_function_over_erased_union(*item, substitutions)
            }),
            _ => false,
        }
    }

    /// Whether `ty` is a function whose type parameters all stand inside unions
    /// that are stored erased. A callable is adapted, never written to.
    fn is_function_over_erased_union(
        &self,
        ty: TypeId,
        substitutions: &HashMap<Symbol, TypeId>,
    ) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Function(function))
        if function.params.iter().chain([&function.return_ty]).all(|part| {
            !crate::deep_equality::mentions_type_param(self.mir, *part, 0)
                || self.is_stored_as_declared(*part, substitutions)
        }))
    }

    /// Whether `ty` is a union stored erased whose every arm, at the instance
    /// `substitutions` gives, stays one object there.
    fn is_shared_erased_union(&self, ty: TypeId, substitutions: &HashMap<Symbol, TypeId>) -> bool {
        self.is_erased_union(ty)
            && matches!(self.mir.types.get(ty), Some(Type::Union(arms))
            if arms.iter().all(|arm| {
                self.stays_one_object_erased(substitute_existing_type(self.mir, *arm, substitutions))
            }))
    }

    /// Whether a value of type `ty` read from an erased slot is the object that
    /// was stored there, whatever type arguments the reader asks for.
    ///
    /// A primitive has no identity, and a record without type parameters is one
    /// Rust type, whose handle the erasure hands back. A list erases to a live
    /// view that keeps the typed list. A generic record is not:
    /// its handle is a `Box<f64>`, and code that is generic itself asks for a
    /// `Box<SmeltUnknown>`, which is built anew. The same goes for a `Map`, a
    /// `Set`, a dictionary and a function.
    fn stays_one_object_erased(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(
                Type::Bool
                | Type::Int
                | Type::PyInt
                | Type::Float
                | Type::FixedInt(_)
                | Type::BigInt
                | Type::String
                | Type::PyStr
                | Type::Symbol
                | Type::None(_)
                | Type::Never
                | Type::Unknown
                | Type::TypeParam { .. },
            ) => true,
            Some(Type::Class { name, args }) => {
                args.is_empty()
                    && crate::structural_views::record_type_params(self.mir, *name).is_empty()
            }
            Some(Type::List(item)) => self.stays_one_object_erased(*item),
            Some(Type::Optional(inner, _) | Type::Mapped(inner)) => {
                self.stays_one_object_erased(*inner)
            }
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.stays_one_object_erased(*arm)),
            _ => false,
        }
    }

    /// Whether `ty` is a union without a generated enum.
    pub(in crate::emitter) fn is_erased_union(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Union(_)))
            && !self.context.is_stored_union(self.mir, ty)
    }

    /// Returns whether a generated storage type is an interface-shaped record.
    pub(in crate::emitter) fn is_interface_record_type(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::Class { name, .. })
                if self
                    .mir
                    .interfaces
                    .iter()
                    .any(|interface| interface.name == *name)
        )
    }

    /// Returns true when `source` can be field-wise adapted to `target`.
    ///
    /// TypeScript option bags are structurally compatible, but generated Rust
    /// structs are nominal. This predicate intentionally only enables the
    /// adapter when the destination is an emitted interface record; ordinary
    /// class-to-class conversion still keeps Rust's nominal identity.
    pub(in crate::emitter) fn structural_record_adapter_available(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> bool {
        self.structural_record_adapter_fields(source, target)
            .is_some()
            // A modeled host class carries its members behind accessors rather
            // than as generated fields, so the field-pairing answer above is
            // `None` for one; it is still structurally assignable to a record
            // whose every declared member it exposes. Kept in lock-step with
            // `host_class_to_record_adapter`, which emits that conversion.
            || self.host_class_record_adapter_available(source, target)
    }

    /// Whether every member a target record declares can be read off a host value.
    ///
    /// The availability half of `host_class_to_record_adapter`: an
    /// optional target field the source does not expose is absent, any other
    /// missing member means the conversion does not exist.
    fn host_class_record_adapter_available(&self, source: TypeId, target: TypeId) -> bool {
        if source == target || !self.exposes_host_members(source).unwrap_or(false) {
            return false;
        }
        let Some(target_fields) = self.structural_record_fields(target) else {
            return false;
        };
        if target_fields.is_empty() {
            return false;
        }
        target_fields.iter().all(|field| {
            let Ok(member) = self.symbol_source_name(field.name) else {
                return false;
            };
            match self.host_class_member_read(&RustExpr::path("smelt_host_value"), source, member) {
                Ok(Some(_)) => true,
                Ok(None) => matches!(self.mir.types.get(field.ty), Some(Type::Optional(..))),
                Err(_) => false,
            }
        })
    }

    /// Returns whether a callback map value can be wrapped for a typed field.
    ///
    /// The wrapper may discard arguments, as TypeScript permits, but it cannot
    /// invent a different return value or convert incompatible argument types.
    pub(super) fn can_adapt_rendered_function_value(&self, source: TypeId, target: TypeId) -> bool {
        let (Some(Type::Function(source_function)), Some(Type::Function(target_function))) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return false;
        };
        // The adapter closure takes the *target* parameters and forwards them to
        // the source callback. The source may legally declare more parameters than
        // the target when the surplus are optional (their values are filled with
        // defaults at the forwarding site); this is what lets a `Promise` `resolve`
        // typed `(value?) => void` flow into a `() => void` slot. We still require
        // every target parameter the source actually consumes to be renderable into
        // the matching source parameter type.
        //
        // An erased-rest TARGET (`(...args: never) => unknown`) accepts every
        // function value, async or not: `rendered_at_type` erases the typed
        // callable and extracts the variadic erased callable from it, which is
        // the conversion `const f: AnyFn = g` already takes. Answering `false`
        // here made a record projection (`const b: Box = { f: g }`) store
        // `SmeltErasedFunction::default()` in the field, dropping the function.
        if self.is_erased_unknown_rest_function(target_function)
            && !self.is_erased_unknown_rest_function(source_function)
        {
            return true;
        }
        if source_function.is_async != target_function.is_async {
            return false;
        }
        // An erased-rest source is the `SmeltErasedFunction` callable ABI: the
        // adapter does not forward the target's arguments *into* the source's
        // declared rest-list parameter, it packs them into a
        // `Vec<SmeltUnknown>` and calls `.call(..)` (see the `packed` branch in
        // `rendered_function_shape_adapter`). So the per-parameter
        // renderability test below asks the wrong question — `f64` is not
        // renderable as `unknown[]` yet erases to `SmeltUnknown` perfectly
        // well. What the packed call really needs is a return value that can
        // come back out of `SmeltUnknown`, which every erased slot answers.
        // Without this an overloaded callable interface whose overloads differ
        // only by parameter *type* (`(v: string): string; (v: number): number;`)
        // failed to adapt its erased `__smelt_call` slot to the overload the
        // call site selected, emitting a raw field read and an E0308.
        if self.is_erased_unknown_rest_function(source_function) {
            let unknown_ty = self.mir.types.intern_late(Type::Unknown);
            return self
                .can_render_non_function_dict_value_as(unknown_ty, target_function.return_ty);
        }
        // A trailing rest parameter in the SOURCE collects every target
        // argument from its position on (`(...args) => ..` stored in a
        // fixed-arity slot), so each of those must render as the list's
        // element rather than as the list.
        //
        // A target with a rest list of its own hands that list's elements on
        // too, each converted to the source's element; it must not start
        // before the source's rest, whose fixed parameters a list could not
        // fill.
        if let Some((rest, element)) = self.trailing_rest_element(source_function) {
            let target_list = self.trailing_rest_element(target_function);
            if target_list.is_some_and(|(list_index, _)| list_index < rest) {
                return false;
            }
            return self
                .can_render_dict_value_as(source_function.return_ty, target_function.return_ty)
                && target_function
                    .params
                    .iter()
                    .enumerate()
                    .all(|(index, target_param)| match target_list {
                        Some((list_index, target_element)) if index == list_index => {
                            self.can_render_dict_value_as(target_element, element)
                        }
                        _ => {
                            let into = if index < rest {
                                source_function.params[index]
                            } else {
                                element
                            };
                            self.can_render_dict_value_as(*target_param, into)
                        }
                    });
        }
        // A parameter or return that is itself a callable converts through
        // this same adapter, parameters contravariantly: `ts-pattern`'s
        // `otherwise: (handler: (value: i) => R) => R` read off a
        // `Match<unknown>` and stored in a `Match<number[]>` wraps `handler`
        // back into `(value: unknown) => R` before calling the stored slot.
        let shared = source_function
            .params
            .len()
            .min(target_function.params.len());
        self.can_render_dict_value_as(source_function.return_ty, target_function.return_ty)
            && source_function
                .params
                .iter()
                .take(shared)
                .zip(target_function.params.iter().take(shared))
                .all(|(source_param, target_param)| {
                    self.can_render_dict_value_as(*target_param, *source_param)
                })
    }

    /// The position and element type of a function's trailing rest parameter,
    /// when it has one whose type is a list.
    pub(super) fn trailing_rest_element(&self, function: &FunctionType) -> Option<(usize, TypeId)> {
        let rest = function.rest?;
        if rest + 1 != function.params.len() {
            return None;
        }
        match self.mir.types.get(*function.params.get(rest)?) {
            Some(Type::List(element)) => Some((rest, *element)),
            _ => None,
        }
    }

    /// Whether `list_ty` is a list whose elements render as `SmeltUnknown` at
    /// `scope`.
    ///
    /// `Type::Unknown` is that outright. A `Type::TypeParam` is too whenever
    /// `scope` does not spell it: `rust_type` resolves such a name to
    /// [`crate::type_substitution::Resolved::Erased`], so `List<T>` is emitted
    /// as `SmeltList<SmeltUnknown>` and the per-element conversion the general
    /// path would run is `into_smelt_unknown()` on a value that already IS a
    /// `SmeltUnknown` — the identity impl. An *in-scope* `T` is a real Rust
    /// generic and must keep going through the general path, which converts each
    /// element through the corresponding inbound or outbound boundary adapter.
    ///
    /// Scope-aware rather than unconditional, and deliberately so: pass the
    /// scope the asked-about type was (or will be) rendered at. A value of the
    /// item being emitted was rendered at `&self.render_scope()`; a coercion
    /// target is rendered at the scope its render position threads, which a
    /// callee argument narrows (`callee_parameter_render_scope`).
    pub(in crate::emitter) fn list_items_render_as_unknown(
        &self,
        list_ty: TypeId,
        scope: &RenderScope,
    ) -> bool {
        let Some(Type::List(item)) = self.mir.types.get(list_ty) else {
            return false;
        };
        match self.mir.types.get(*item) {
            Some(Type::Unknown) => true,
            // One of a base's, in a body its subclass has a copy of, is what the
            // subclass extends the base at.
            Some(Type::TypeParam { name }) => {
                !scope.spells(*name)
                    && self
                        .inherited_bound(*name)
                        .is_none_or(|bound| self.mir.types.get(bound) == Some(&Type::Unknown))
            }
            _ => false,
        }
    }
}
