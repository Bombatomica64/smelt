//! Which absent value the `None` of a generic function's `T` is.
//!
//! `number | null` and `number | undefined` are both `Option<f64>`
//! (`docs/null-and-undefined.md`), so a generic body that asks its `T` which
//! one it holds has no answer in the Rust type:
//!
//! ```ts
//! function kind<T>(value: T): string { return value === null ? "n" : typeof value }
//! kind<number | null>(null)
//! ```
//!
//! The caller knows, and a hand port has it say so with a type, as a
//! `HashMap<K, V, S>` is told its hasher:
//!
//! ```rust,ignore
//! fn kind<T: .., SmeltAbsenceT: SmeltAbsence<T>>(value: T) -> JsString
//! kind::<_, SmeltNullAbsence<SmeltOwnAbsence>>(value)
//! ```
//!
//! # The rule
//!
//! [`AbsencePolicies::decide`] gives a lifted type parameter `T` of a function
//! such a companion when both hold:
//!
//! - some body of the function **observes** `T`: a value whose type mentions it
//!   reaches an erased slot or an operation other than a move, or is handed to
//!   a function that observes it in turn;
//! - some call **instantiates** `T` at a type holding a `null` its Rust type
//!   would call `undefined`, directly or by passing on such a `T` of its own.
//!
//! The decision is part of the representation plan. It reads MIR and what the
//! plan's calls pinned, never a rendering.
//!
//! # Requirements
//!
//! Behavior: a generic body tells `null` from `undefined` as Node does,
//! wherever it asks and however many generic functions pass the value on. Type
//! preservation: the value keeps its one-layer `Option<T>`; nothing is erased
//! that was not. A program with no such instantiation keeps its exact emission.

use smelt_hir::Step;
use std::collections::BTreeSet;

use super::call_decision::for_each_emitted_body;
use super::record_absence::{collect_record_instances, declared_records, shared_with_bases};
use super::*;
use crate::classify::for_each_operand_flow;
use crate::generic_bindings::{TypeParamBinding, type_param_occurs};
use crate::type_substitution::TypeSubstitution;

/// The policy for a value whose Rust type reads its absence right.
pub(super) const OWN_ABSENCE: &str = "SmeltOwnAbsence";

/// The type parameters that carry a policy, and the policies the program
/// defines for them.
#[derive(Clone, Debug, Default)]
pub(crate) struct AbsencePolicies {
    /// The type parameters of each function that have one, in the order the
    /// function declares them.
    carried: HashMap<FuncId, Vec<Symbol>>,
    /// The type parameters of each class and interface that have one, in the
    /// order the record declares them.
    records: HashMap<Symbol, Vec<Symbol>>,
    /// The types a call hands a policy of the program's own for
    /// (`SmeltAbsence<n>`): those no runtime policy reads.
    defined: BTreeSet<u32>,
    /// The type parameters given a `null` by some call that no body of their
    /// function was found to observe. Erasing one is a defect of this analysis.
    unobserved: HashSet<Param>,
    /// The type parameters that some call gives a type whose value can be
    /// `null` or `undefined` itself: a `Some(value)` of an `Option<T>` can then
    /// hold an absent value.
    absent: HashSet<Param>,
}

/// What declares a type parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Owner {
    /// A function or a method.
    Function(FuncId),
    /// A class or an interface.
    Record(Symbol),
}

/// A type parameter, by its declaration.
pub(super) type Param = (Owner, Symbol);

/// What the bodies of a program do with its type parameters.
#[derive(Default)]
pub(super) struct Uses {
    /// The parameters a body observes itself.
    pub(super) observed: HashSet<Param>,
    /// The parameters some call gives a type with a `null` of its own.
    pub(super) given_null: HashSet<Param>,
    /// The parameters some call gives a type that can be absent.
    pub(super) given_absent: HashSet<Param>,
    /// `(caller's, callee's)`: a call gives the callee's a type that mentions
    /// the caller's.
    pub(super) handed: Vec<(Param, Param)>,
}

/// Every parameter `from` reaches along `edges`.
fn reached(mut from: HashSet<Param>, edges: &[(Param, Param)]) -> HashSet<Param> {
    let mut next: HashMap<Param, Vec<Param>> = HashMap::new();
    for (start, end) in edges {
        next.entry(*start).or_default().push(*end);
    }
    let mut pending: Vec<Param> = from.iter().copied().collect();
    while let Some(param) = pending.pop() {
        for end in next.get(&param).into_iter().flatten() {
            if from.insert(*end) {
                pending.push(*end);
            }
        }
    }
    from
}

/// The type parameters an override shares with the method it overrides, both
/// ways: a call of one may enter the other, so they declare the same policies.
fn shared_with_overrides(mir: &Mir) -> Vec<(Param, Param)> {
    let mut shared = Vec::new();
    for class in &mir.classes {
        for own_id in class.methods.iter().chain(&class.static_methods) {
            let Some(own) = mir.function(*own_id) else {
                continue;
            };
            for ancestor in mir.class_mro(class.name).into_iter().skip(1) {
                let Some(base) = crate::classes::find_class(mir, ancestor) else {
                    continue;
                };
                for overridden_id in base.methods.iter().chain(&base.static_methods) {
                    let Some(overridden) = mir.function(*overridden_id) else {
                        continue;
                    };
                    if !overrides(own, overridden) {
                        continue;
                    }
                    for (left, right) in own.type_params.iter().zip(&overridden.type_params) {
                        let pair = (
                            (Owner::Function(own.id), left.name),
                            (Owner::Function(overridden.id), right.name),
                        );
                        shared.extend([pair, (pair.1, pair.0)]);
                    }
                }
            }
        }
    }
    shared
}

/// Whether `own`, a method of a subclass, has the key of `base`, one of its
/// base's, on the same side of the class.
fn overrides(own: &MirFunction, base: &MirFunction) -> bool {
    match (&own.origin, &base.origin) {
        (HirOrigin::ClassMethod { method: key, .. }, HirOrigin::ClassMethod { method, .. })
        | (
            HirOrigin::ClassStaticMethod { method: key, .. },
            HirOrigin::ClassStaticMethod { method, .. },
        ) => key == method,
        _ => false,
    }
}

impl AbsencePolicies {
    /// Decide the policies of `mir`, whose calls `context` has decided.
    pub(super) fn decide(mir: &Mir, context: &EmitContext) -> Result<Self, EmitError> {
        let mut uses = Uses::default();
        for_each_emitted_body(mir, context, |emitter, owner| {
            emitter.collect_uses(owner, &mut uses)
        })?;
        collect_record_instances(mir, context, &mut uses)?;
        let mut shared = shared_with_overrides(mir);
        shared.extend(shared_with_bases(mir));
        let given: Vec<_> = uses.handed.iter().chain(&shared).copied().collect();
        let asked: Vec<_> = uses
            .handed
            .iter()
            .map(|(caller, callee)| (*callee, *caller))
            .chain(shared.iter().copied())
            .collect();
        let nullable = reached(uses.given_null, &given);
        let observed = reached(uses.observed, &asked);
        let absent = reached(uses.given_absent, &given);
        let mut carried: HashMap<FuncId, Vec<Symbol>> = HashMap::new();
        for function in &mir.functions {
            let lifted = FunctionEmitter::new(mir, context, function)?
                .callee_free_function_type_params(function);
            let names: Vec<Symbol> = function
                .type_params
                .iter()
                .map(|param| param.name)
                .filter(|name| {
                    let key = (Owner::Function(function.id), *name);
                    lifted.contains(name) && nullable.contains(&key) && observed.contains(&key)
                })
                .collect();
            if !names.is_empty() {
                carried.insert(function.id, names);
            }
        }
        let mut records = HashMap::new();
        for (record, params) in declared_records(mir) {
            let names: Vec<Symbol> = context
                .type_param_elision()
                .retain_carried(record, params.iter().map(|param| param.name).collect())
                .into_iter()
                .filter(|name| {
                    let key = (Owner::Record(record), *name);
                    nullable.contains(&key) && observed.contains(&key)
                })
                .collect();
            if !names.is_empty() {
                records.insert(record, names);
            }
        }
        Ok(Self {
            carried,
            records,
            defined: BTreeSet::new(),
            unobserved: nullable.difference(&observed).copied().collect(),
            absent,
        })
    }

    /// Whether the program has any.
    pub(super) fn is_empty(&self) -> bool {
        self.carried.is_empty() && self.records.is_empty()
    }

    /// Whether `other` finds the same type parameters absent themselves.
    pub(super) fn agree_on_the_absent(&self, other: &Self) -> bool {
        self.absent == other.absent
    }

    /// The type parameters of `function` whose value can be absent itself.
    fn absent_in(&self, function: FuncId) -> impl Iterator<Item = Symbol> {
        self.absent
            .iter()
            .filter(move |(owner, _)| *owner == Owner::Function(function))
            .map(|(_, name)| *name)
    }

    /// Whether the type parameter `name` of a class or an interface can be
    /// absent itself.
    pub(super) fn absent_in_a_record(&self, name: Symbol) -> bool {
        self.absent
            .iter()
            .any(|(owner, param)| matches!(owner, Owner::Record(_)) && *param == name)
    }

    /// The type parameters of `function` that carry one.
    pub(crate) fn carried_by(&self, function: FuncId) -> &[Symbol] {
        self.carried.get(&function).map_or(&[], Vec::as_slice)
    }

    /// The type parameters of the class or interface `record` that carry one.
    pub(crate) fn carried_by_record(&self, record: Symbol) -> &[Symbol] {
        self.records.get(&record).map_or(&[], Vec::as_slice)
    }

    /// Whether a class or an interface has one.
    pub(super) fn has_records(&self) -> bool {
        !self.records.is_empty()
    }

    /// Whether the type parameter `name` of a class or an interface has one.
    pub(super) fn is_of_a_record(&self, name: Symbol) -> bool {
        self.records.values().any(|names| names.contains(&name))
    }

    /// Whether the type parameter `name` has one, whatever declares it.
    pub(super) fn names_a_policy(&self, name: Symbol) -> bool {
        self.is_of_a_record(name) || self.carried.values().any(|names| names.contains(&name))
    }

    /// These policies with the ones the program itself defines, found by
    /// spelling what every call hands on. `context` holds `self`.
    pub(super) fn with_definitions(
        mut self,
        mir: &Mir,
        context: &EmitContext,
    ) -> Result<Self, EmitError> {
        let mut defined = BTreeSet::new();
        for_each_emitted_body(mir, context, |emitter, _| {
            for call in emitter.static_calls()? {
                let pinned = emitter.call_monomorphization(call)?;
                let carried = context.absences.carried_by(call.function.id);
                if carried.is_empty() {
                    continue;
                }
                let given = emitter.given_types(call, pinned.as_ref())?;
                for (param, given_ty) in call.function.type_params.iter().zip(given) {
                    if let Some(ty) = given_ty
                        && carried.contains(&param.name)
                    {
                        emitter.absence_policy(ty, &mut defined)?;
                    }
                }
            }
            Ok(())
        })?;
        if let Some(host) = mir.functions.first() {
            FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())?
                .define_record_policies(&mut defined)?;
        }
        self.defined = defined;
        Ok(self)
    }
}

/// The Rust name of the policy of the type parameter `name`. The emitter's
/// prefix keeps it apart from every source name.
pub(super) fn policy_param(mir: &Mir, name: Symbol) -> Result<String, EmitError> {
    mir.symbols
        .get(name)
        .map(|text| format!("SmeltAbsence{}", crate::names::type_param(text)))
        .ok_or_else(|| EmitError::new("type parameter has unknown symbol"))
}

/// The Rust name of the policy the program defines for `ty`.
pub(super) fn defined_policy(mir: &Mir, ty: TypeId) -> String {
    format!("SmeltAbsence{}", mir.types.number(ty))
}

impl FunctionEmitter<'_> {
    /// The type parameters in scope here that carry a policy.
    pub(super) fn absence_params(&self) -> HashSet<Symbol> {
        if self.context.absences.is_empty() || self.hoisted_module_item.get() {
            return HashSet::new();
        }
        if let emit_role::EmitRole::Closure(scope) = &self.role {
            return scope.absence_params.clone();
        }
        let absences = &self.context.absences;
        let mut params: HashSet<Symbol> = absences
            .carried_by(self.function.id)
            .iter()
            .copied()
            .collect();
        if absences.has_records() {
            let declared = self.current_function_type_params();
            params.extend(
                declared
                    .into_iter()
                    .filter(|name| absences.is_of_a_record(*name)),
            );
        }
        params
    }

    /// The type parameters in scope here that some call gives a type whose
    /// value can be absent itself.
    pub(super) fn absent_params(&self) -> HashSet<Symbol> {
        if let emit_role::EmitRole::Closure(scope) = &self.role {
            return scope.absent_params.clone();
        }
        let absences = &self.context.absences;
        let mut params: HashSet<Symbol> = absences.absent_in(self.function.id).collect();
        params.extend(
            self.current_function_type_params()
                .into_iter()
                .filter(|name| absences.absent_in_a_record(*name)),
        );
        params
    }

    /// Whether a value of `ty` is a type parameter's that can be absent itself.
    pub(super) fn may_hold_absent(&self, ty: TypeId) -> bool {
        matches!(
            self.mir.types.get(ty),
            Some(Type::TypeParam { name }) if self.absent_params().contains(name)
        ) && self.is_lifted_type_param(ty)
    }

    /// Whether a value of `ty` can be `null` or `undefined`.
    pub(super) fn can_be_absent(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(
                Type::Optional(..) | Type::None(_) | Type::Unknown | Type::IndexedAccess { .. },
            )
            | None => true,
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.can_be_absent(*arm)),
            Some(&Type::Mapped(base)) => self.can_be_absent(base),
            Some(_) => false,
        }
    }

    /// Whether a value of type `ty` can be `null` for some type arguments: one that
    /// [can be absent](Self::can_be_absent), or a type parameter by itself. A list of
    /// a type parameter's values is a list whatever the argument is.
    fn can_be_null(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { .. }) => true,
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.can_be_null(*arm)),
            Some(&Type::Mapped(base)) => self.can_be_null(base),
            _ => self.can_be_absent(ty),
        }
    }

    /// Whether `ty` mentions a type parameter that carries a policy here.
    pub(super) fn mentions_absence_param(&self, ty: TypeId) -> bool {
        self.absence_params()
            .into_iter()
            .any(|name| type_param_occurs(self.mir, ty, name))
    }

    /// The erasure of `value`, a `name`, through the policy it carries here.
    pub(super) fn erased_by_policy(
        &self,
        name: Symbol,
        value: &RustExpr,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(policy) = self.erasure_policy(name)? else {
            return Ok(None);
        };
        Ok(Some(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!("{policy}::erase({value})", value = value.delimited()),
        ))))
    }

    /// The policy that says which absent value a `name` erases to here; `None`
    /// where its own type does.
    pub(super) fn erasure_policy(&self, name: Symbol) -> Result<Option<String>, EmitError> {
        if self.context.absences.has_records()
            && let Some(bound) = self.inherited_bound(name)
        {
            let scope = self.current_function_type_params();
            let policy = self.with_inherited_bound(|| {
                let lexical = TypeSubstitution::lexical(&scope);
                self.policy_in(bound, &lexical, &mut BTreeSet::new())
            })?;
            return Ok((policy != OWN_ABSENCE).then_some(policy));
        }
        if !self.absence_params().contains(&name) {
            // A closure or a generated item has no parameters of its function's.
            let own_body = !matches!(self.role, emit_role::EmitRole::Closure(_));
            debug_assert!(
                !(own_body
                    && self
                        .context
                        .absences
                        .unobserved
                        .contains(&(Owner::Function(self.function.id), name))),
                "a generic body erases a type parameter it was not found to observe"
            );
            return Ok(None);
        }
        policy_param(self.mir, name).map(Some)
    }

    /// The erasure of `value`, a union its program stores in an enum.
    ///
    /// The enum's own conversion reads its type parameters by their Rust type.
    /// Where that misreads an absent value (a `T` that carries a policy here,
    /// or a `Chain<number | null>` stored in the enum of every `Chain<T>`), each
    /// arm is erased at its source type instead.
    pub(super) fn erased_union(&self, ty: TypeId, value: &RustExpr) -> Result<RustExpr, EmitError> {
        if self.mentions_absence_param(ty) {
            return self.erased_arms(ty, value);
        }
        if let Some(erased) = self.hoisted_erasure(ty, value)? {
            return Ok(erased);
        }
        Ok(value
            .postfix(self.carrier_format(self.carrier()?, format_args!(".into_smelt_unknown()"))))
    }

    /// The erasure of `value`, a union stored in an enum, arm by arm.
    fn erased_arms(&self, ty: TypeId, value: &RustExpr) -> Result<RustExpr, EmitError> {
        let name = self.union_name(ty);
        let arms = self
            .concrete_union_members(ty)
            .ok_or_else(|| EmitError::new("erased union is not stored in an enum"))?
            .iter()
            .enumerate()
            .map(|(index, member)| {
                let erased = self.erase_rendered(&RustExpr::path("smelt_arm"), *member)?;
                Ok(format!(
                    "{name}::M{index}(smelt_arm) => {}",
                    erased.delimited()
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        Ok(RustExpr::atom(format!(
            "match {} {{ {arms} }}",
            value.delimited()
        )))
    }

    /// Whether `ty` is stored in a generic enum at a type argument that holds a
    /// typed callable, which has no conversion of its own: the enum's own one is
    /// bounded by its parameters'.
    fn is_enum_at_a_function(&self, ty: TypeId) -> bool {
        self.context
            .union_instance(self.mir, ty)
            .is_some_and(|instance| {
                instance
                    .arguments()
                    .any(|(_, argument)| self.holds_bare_function(argument))
            })
    }

    /// `__smelt_erase_value_<n>(value)`: the erasure of `value`, a union or a
    /// record, by its source type `ty`, registered on first use.
    ///
    /// `None` when the conversion of its Rust type reads it right, or when a
    /// module-level function cannot name the type (it mentions a type parameter
    /// in scope). A function, and not the inline text, because the type may hold
    /// itself: the inner value calls the same function, so it is read by the
    /// same rule at any depth.
    pub(super) fn hoisted_erasure(
        &self,
        ty: TypeId,
        value: &RustExpr,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.is_misread_by_its_type(ty) {
            return Ok(None);
        }
        let scoped_text = self.rendered_type(ty)?.into_string();
        let hoisted = HoistedModuleItemScope::enter(self);
        let module_text = self.rendered_type(ty)?.into_string();
        if module_text != scoped_text {
            return Ok(None);
        }
        let helpers = &self.context.minted.value_erasure_helpers;
        let key = (ty.0, module_text);
        let existing = helpers.borrow().get(&key).map(|(ordinal, _)| *ordinal);
        let ordinal = if let Some(ordinal) = existing {
            ordinal
        } else {
            let reservation = helper_reservation::reserve(&self.context.minted, helpers, key);
            let _outer = helper_reservation::suspend(&self.conversions.record_conversion_stack);
            let whole = RustExpr::path("smelt_value");
            let body = if self.concrete_union_members(ty).is_some() {
                self.erased_arms(ty, &whole)?
            } else {
                self.concrete_class_unknown_object_expr(&whole, ty)?
            };
            reservation.commit(body.into_string())
        };
        drop(hoisted);
        Ok(Some(RustExpr::atom(format!(
            "{}{ordinal}({})",
            crate::VALUE_ERASURE_HELPER_PREFIX,
            value.delimited()
        ))))
    }

    /// Whether the conversion of the Rust type of `ty` reads a value it holds
    /// as another one.
    fn is_misread_by_its_type(&self, ty: TypeId) -> bool {
        self.own_reading_differs(ty, 0) || self.is_enum_at_a_function(ty)
    }

    /// Whether the union `ty`, stored in an enum, is erased otherwise than by
    /// the conversion of that enum ([`Self::erased_union`]).
    pub(super) fn has_own_erasure(&self, ty: TypeId) -> bool {
        self.mentions_absence_param(ty) || self.is_misread_by_its_type(ty)
    }

    /// The `<..>` entries this function declares for its policies.
    pub(super) fn absence_generics(&self) -> Result<Vec<String>, EmitError> {
        self.context
            .absences
            .carried_by(self.function.id)
            .iter()
            .map(|name| {
                let param = self
                    .mir
                    .symbols
                    .get(*name)
                    .map(crate::names::type_param)
                    .ok_or_else(|| EmitError::new("type parameter has unknown symbol"))?;
                Ok(format!(
                    "{}: SmeltAbsence<{param}>",
                    policy_param(self.mir, *name)?
                ))
            })
            .collect()
    }

    /// The policies a call that enters `function` hands it, in the order it
    /// declares them, given `given` for each of its type parameters; empty when
    /// it declares none.
    pub(super) fn absence_arguments(
        &self,
        function: &MirFunction,
        given: &[Option<TypeId>],
    ) -> Result<Vec<String>, EmitError> {
        let carried = self.context.absences.carried_by(function.id);
        function
            .type_params
            .iter()
            .enumerate()
            .filter(|(_, param)| carried.contains(&param.name))
            .map(|(index, _)| match given.get(index) {
                Some(Some(ty)) => self.absence_policy(*ty, &mut BTreeSet::new()),
                _ => Ok(OWN_ABSENCE.to_owned()),
            })
            .collect()
    }

    /// The type arguments a method call with `supplied` arguments, its receiver
    /// counted, spells: to hand on its policies, and to name what only an
    /// argument it leaves out mentions. `""` when there is neither.
    pub(super) fn absence_turbofish(
        &self,
        entered: &MirFunction,
        given: &[Option<TypeId>],
        supplied: usize,
    ) -> Result<String, EmitError> {
        let absences = self.absence_arguments(entered, given)?;
        let named = self.params_named_at(entered, supplied)?;
        let liftable = self.context.lifted_type_params(entered.id);
        if absences.is_empty() && !named.iter().any(|name| liftable.contains(name)) {
            return Ok(String::new());
        }
        self.turbofish(entered, &named, given, absences)
    }

    /// The policy that reads a `ty` as its source type says. A type no runtime
    /// policy reads is added to `defined`.
    fn absence_policy(&self, ty: TypeId, defined: &mut BTreeSet<u32>) -> Result<String, EmitError> {
        if !self.own_reading_differs(ty, 0) {
            return Ok(OWN_ABSENCE.to_owned());
        }
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name }) => {
                match self.role.closure_inherited_type_args().get(name) {
                    Some(given) => self.absence_policy(*given, defined),
                    None => policy_param(self.mir, *name),
                }
            }
            Some(&Type::Mapped(base)) => self.absence_policy(base, defined),
            Some(&Type::Optional(inner, absence)) => {
                let policy = match absence {
                    smelt_hir::Absence::Null | smelt_hir::Absence::Declined => "SmeltNullAbsence",
                    smelt_hir::Absence::Undefined => "SmeltUndefinedAbsence",
                };
                Ok(format!(
                    "{policy}<{}>",
                    self.absence_policy(inner, defined)?
                ))
            }
            _ => {
                defined.insert(ty.0);
                let handed = self
                    .params_of(ty)
                    .into_iter()
                    .map(|name| {
                        if self.absence_params().contains(&name) {
                            policy_param(self.mir, name)
                        } else {
                            Ok(OWN_ABSENCE.to_owned())
                        }
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let policy = defined_policy(self.mir, ty);
                Ok(if handed.is_empty() {
                    policy
                } else {
                    format!("{policy}<{}>", handed.join(", "))
                })
            }
        }
    }

    /// The type parameters `ty` mentions, in a fixed order.
    pub(super) fn params_of(&self, ty: TypeId) -> Vec<Symbol> {
        let mut names = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, ty, &mut names);
        let mut ordered: Vec<Symbol> = names.into_iter().collect();
        ordered.sort_unstable_by_key(|name| name.0);
        ordered
    }

    /// Whether the conversions of the Rust type of a `ty` read an absent value
    /// in it as another than the source type says: it holds a `T | null`, or a
    /// type parameter that carries a policy here.
    pub(super) fn own_reading_differs(&self, ty: TypeId, depth: usize) -> bool {
        self.holds_null_absent_in(ty, depth, &|nominal, level| {
            if let Some(Type::TypeParam { name }) = self.mir.types.get(nominal) {
                return match self.role.closure_inherited_type_args().get(name) {
                    Some(given) => self.own_reading_differs(*given, level.saturating_add(1)),
                    None => self.absence_params().contains(name),
                };
            }
            self.mentions_absence_param(nominal)
                || self
                    .carried_type_args(nominal)
                    .into_iter()
                    .any(|arg| self.own_reading_differs(arg, level.saturating_add(1)))
        })
    }

    /// Whether `ty` has an erased part: `unknown`, or a union that no enum
    /// stores (`T | number | null`).
    fn holds_unknown(&self, ty: TypeId) -> bool {
        self.mir.types.search(ty, |part, kind| {
            Step::found_or_into(
                matches!(kind, Type::Unknown)
                    || matches!(kind, Type::Union(_))
                        && self.concrete_union_members(part).is_none(),
            )
        })
    }

    /// Whether a slot typed `slot` takes a value at a type parameter: it spells
    /// one and has no erased part.
    fn keeps_type_param(&self, slot: TypeId) -> bool {
        let mut names = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, slot, &mut names);
        !names.is_empty() && !self.holds_unknown(slot)
    }

    /// Whether `call`, which pins `pinned`, takes the argument of a parameter
    /// typed `slot` at its own type: each type parameter `slot` spells is given
    /// a type with no erased part, by the call or, for one of the class, by the
    /// instance.
    fn call_keeps(
        &self,
        call: StaticCall<'_>,
        pinned: Option<&call_generics::CallMonomorphization>,
        slot: TypeId,
    ) -> bool {
        let settled = |ty: Option<TypeId>| ty.is_some_and(|known| !self.holds_unknown(known));
        if !self.keeps_type_param(slot) {
            return false;
        }
        // A constructor takes its class's parameters from the instance it builds.
        if matches!(call.function.origin, HirOrigin::ClassConstructor { .. }) {
            return settled(call.dest);
        }
        self.params_of(slot).into_iter().all(|name| {
            match pinned.and_then(|pins| pins.bindings.get(name)) {
                Some(TypeParamBinding::Concrete(ty)) => settled(Some(ty)),
                Some(_) => false,
                None => {
                    let own = &call.function.type_params;
                    !own.iter().any(|param| param.name == name)
                        && settled(call.args.first().and_then(|arg| self.operand_ty(arg).ok()))
                }
            }
        })
    }

    /// Whether `value` is the truth of an object that may be absent: true for
    /// any object, so nothing it holds is read.
    fn asks_whether_an_object_is_there(&self, value: &Rvalue) -> bool {
        let Rvalue::Unary {
            op: smelt_hir::UnaryOp::Not,
            operand,
        } = value
        else {
            return false;
        };
        self.operand_ty(operand).is_ok_and(|ty| {
            matches!(
                self.mir
                    .types
                    .get(crate::classify::strip_optionals(self.mir, ty)),
                Some(Type::Class { .. } | Type::List(_) | Type::Set(_) | Type::Dict(..))
            )
        })
    }

    /// The type parameters a body of `owner` can name: its own, and those of the
    /// class it is a member of.
    fn params_in_scope_of(&self, owner: FuncId) -> Vec<Param> {
        let Some(function) = self.mir.function(owner) else {
            return Vec::new();
        };
        let own = function
            .type_params
            .iter()
            .map(|param| (Owner::Function(owner), param.name));
        let class = match function.origin {
            HirOrigin::ClassMethod { class, .. } | HirOrigin::ClassConstructor { class, .. } => {
                crate::classes::find_class(self.mir, class)
            }
            HirOrigin::ClassStaticMethod { .. } | HirOrigin::Body(_) => None,
        };
        let of_class = class.into_iter().flat_map(|found| {
            found
                .type_params
                .iter()
                .map(|param| (Owner::Record(found.name), param.name))
        });
        own.chain(of_class).collect()
    }

    /// Record what this body, part of `owner`, does with the type parameters of
    /// `owner`: what its calls hand on, and the ones it observes itself.
    fn collect_uses(&self, owner: FuncId, uses: &mut Uses) -> Result<(), EmitError> {
        let Uses {
            observed,
            given_null,
            given_absent,
            handed,
        } = uses;
        let own = self.params_in_scope_of(owner);
        let mentions = |ty: TypeId| -> Vec<Param> {
            own.iter()
                .copied()
                .filter(|(_, name)| type_param_occurs(self.mir, ty, *name))
                .collect()
        };
        let mut observe = |ty: Option<TypeId>| {
            observed.extend(ty.map_or_default(&mentions));
        };
        for call in self.static_calls()? {
            let pinned = self.call_monomorphization(call)?;
            let lifted = self.callee_free_function_type_params(call.function);
            let given = self.given_types(call, pinned.as_ref())?;
            // A result converted into an erased place is read there.
            let is_erased_after = call.dest.is_some_and(|dest| self.holds_unknown(dest));
            for (param, given_ty) in call.function.type_params.iter().zip(given) {
                let name = &param.name;
                if !lifted.contains(name) {
                    // The callee holds the value erased, and a generic class it
                    // stores it in holds it so too.
                    if given_ty.is_none_or(|ty| self.can_be_absent(ty) || !mentions(ty).is_empty())
                    {
                        given_absent.insert((Owner::Function(call.function.id), *name));
                    }
                    continue;
                }
                if let Some(ty) = given_ty {
                    let target = (Owner::Function(call.function.id), *name);
                    if self.own_reading_differs(ty, 0) {
                        given_null.insert(target);
                    }
                    if self.can_be_absent(ty) {
                        given_absent.insert(target);
                    }
                    if is_erased_after
                        && type_param_occurs(self.mir, call.function.return_ty, *name)
                    {
                        observe(Some(ty));
                    }
                    handed.extend(
                        mentions(ty)
                            .into_iter()
                            .map(|own_param| (own_param, target)),
                    );
                } else {
                    // The call passes erased values.
                    given_absent.insert((Owner::Function(call.function.id), *name));
                }
            }
            for (index, arg) in call.args.iter().enumerate() {
                let slot = call
                    .function
                    .params
                    .get(index)
                    .and_then(|param| self.function_local_decl(call.function, *param).ok());
                if !slot.is_some_and(|decl| self.call_keeps(call, pinned.as_ref(), decl.ty)) {
                    observe(self.operand_ty(arg).ok());
                }
            }
        }
        if own.is_empty() {
            return Ok(());
        }
        for_each_operand_flow(
            self.mir,
            (&self.function.locals, &self.function.blocks),
            self.function.return_ty,
            true,
            |operand, slot, _| {
                if !self.keeps_type_param(slot) {
                    observe(self.operand_ty(operand).ok());
                }
            },
        );
        for block in &self.function.blocks {
            let mut operation = |value: &Rvalue, dest: Option<TypeId>| {
                if matches!(value, Rvalue::Use(_) | Rvalue::Closure { .. })
                    || self.asks_whether_an_object_is_there(value)
                {
                    return;
                }
                let mut read = Vec::new();
                value.reads(|operand| read.extend(self.operand_ty(operand).ok()));
                // A default asks whether the value it replaces is `undefined`.
                if let Rvalue::OptionalDefault { optional, .. } = value {
                    observe(self.operand_ty(optional).ok());
                    return;
                }
                let moves = if self.sort_asks_its_items(value) {
                    false
                } else if matches!(value, Rvalue::List(_) | Rvalue::Tuple(_)) {
                    // Each part takes the type the container has for it.
                    dest.is_some_and(|ty| !self.holds_unknown(ty))
                } else if crate::item_use::ItemUse::of(value).moves() {
                    !read.iter().chain(&dest).any(|ty| self.holds_unknown(*ty))
                } else {
                    dest.is_some_and(|ty| self.keeps_type_param(ty))
                };
                if !moves {
                    for ty in read {
                        observe(Some(ty));
                    }
                }
            };
            for statement in &block.statements {
                if let Some(value) = statement.value() {
                    let dest = statement
                        .defs()
                        .and_then(|local| self.local_decl(local).ok())
                        .map(|decl| decl.ty);
                    operation(value, dest);
                }
            }
            match &block.terminator {
                Some(Terminator::Call {
                    callee: Callee::Op(value, _),
                    dest,
                    ..
                }) => operation(value, Some(self.local_decl(*dest)?.ty)),
                Some(Terminator::Call {
                    callee: Callee::Builtin(_),
                    args,
                    ..
                }) => {
                    for arg in args {
                        observe(self.operand_ty(arg).ok());
                    }
                }
                Some(
                    Terminator::Switch { cond: read, .. }
                    | Terminator::Match {
                        scrutinee: read, ..
                    }
                    | Terminator::Throw(read),
                ) => observe(self.operand_ty(read).ok()),
                _ => {}
            }
        }
        Ok(())
    }
}

/// The policies the program defines (`SmeltAbsence<n>`): how a type no runtime
/// policy reads is erased, written by the same adapters that erase it where its
/// type is known.
pub(crate) fn emit_absence_policies(mir: &Mir, context: &EmitContext) -> Result<String, EmitError> {
    let mut output = String::new();
    let Some(host) = mir.functions.first() else {
        return Ok(output);
    };
    for ty in context.absences.defined.iter().copied().map(TypeId) {
        let params = FunctionEmitter::new(mir, context, host)?.params_of(ty);
        let scope: HashSet<Symbol> = params.iter().copied().collect();
        let emitter = FunctionEmitter::for_policy(mir, context, host, scope)?;
        let bounds = crate::classes::generated_type_param_bounds(context.demand());
        let mut policies = Vec::new();
        let mut generics = Vec::new();
        for name in &params {
            let param = emitter.union_type_param_name(*name)?;
            let policy = policy_param(mir, *name)?;
            generics.push(format!(
                "{param}: {bounds}, {policy}: SmeltAbsence<{param}>"
            ));
            policies.push(policy);
        }
        let name = defined_policy(mir, ty);
        let (arguments, marker, header) = if policies.is_empty() {
            (String::new(), String::new(), String::new())
        } else {
            let list = policies.join(", ");
            (
                format!("<{list}>"),
                format!("(::std::marker::PhantomData<({list},)>)"),
                format!("<{}>", generics.join(", ")),
            )
        };
        let target = emitter.rendered_type(ty)?;
        let erased = emitter.erase_rendered(&RustExpr::path("value"), ty)?;
        // Which absent value a type that can hold one holds is what its erasure says.
        let null_test = if !context.demand().has(Need::NullTest) {
            String::new()
        } else if emitter.can_be_null(ty) {
            format!(
                "    fn is_null(value: &{target}) -> bool {{ matches!(Self::erase(value.clone()), SmeltUnknown::Null) }}\n"
            )
        } else {
            format!("    fn is_null(_: &{target}) -> bool {{ false }}\n")
        };
        output.push_str(&format!(
            "/// How a `{target}` is read where a generic function erases it.\n\
             #[derive(Clone, Debug, Default, PartialEq)]\n\
             pub struct {name}{arguments}{marker};\n\
             impl{header} SmeltAbsence<{target}> for {name}{arguments} {{\n    \
             fn erase(value: {target}) -> SmeltUnknown {{ {erased} }}\n{null_test}}}\n\n",
            erased = erased.delimited()
        ));
    }
    Ok(output)
}
