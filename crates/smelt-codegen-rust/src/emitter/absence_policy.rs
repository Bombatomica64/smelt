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
//! fn kind<T: .., TAbsence: SmeltAbsence<T>>(value: T) -> JsString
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

use std::collections::BTreeSet;

use super::call_decision::for_each_emitted_body;
use super::*;
use crate::classify::for_each_operand_flow;
use crate::generic_bindings::{TypeParamBinding, type_param_occurs};

/// The policy for a value whose Rust type reads its absence right.
const OWN_ABSENCE: &str = "SmeltOwnAbsence";

/// The type parameters that carry a policy, and the policies the program
/// defines for them.
#[derive(Clone, Debug, Default)]
pub(crate) struct AbsencePolicies {
    /// The type parameters of each function that have one, in the order the
    /// function declares them.
    carried: HashMap<FuncId, Vec<Symbol>>,
    /// The types a call hands a policy of the program's own for
    /// (`SmeltAbsence<n>`): those no runtime policy reads.
    defined: BTreeSet<u32>,
}

/// What a call gives one type parameter of its callee.
struct Handed {
    /// The function the call is written in.
    caller: FuncId,
    /// The function called, and its type parameter.
    target: (FuncId, Symbol),
    /// Whether the type given holds a `null` of its own.
    holds_null: bool,
    /// The caller's type parameters the type given mentions.
    mentions: Vec<Symbol>,
}

impl AbsencePolicies {
    /// Decide the policies of `mir`, whose calls `context` has decided.
    pub(super) fn decide(mir: &Mir, context: &EmitContext) -> Result<Self, EmitError> {
        let mut handed = Vec::new();
        let mut observed: HashSet<(FuncId, Symbol)> = HashSet::new();
        for_each_emitted_body(mir, context, |emitter, owner| {
            emitter.collect_handed(owner, &mut handed, &mut observed)
        })?;
        let mut needed: HashSet<(FuncId, Symbol)> = HashSet::new();
        grow(&mut observed, &handed, |call, known| {
            known.contains(&call.target).then(|| {
                call.mentions
                    .iter()
                    .map(|name| (call.caller, *name))
                    .collect()
            })
        });
        grow(&mut needed, &handed, |call, known| {
            let nullable = call.holds_null
                || call
                    .mentions
                    .iter()
                    .any(|name| known.contains(&(call.caller, *name)));
            (nullable && observed.contains(&call.target)).then(|| vec![call.target])
        });
        let mut carried: HashMap<FuncId, Vec<Symbol>> = HashMap::new();
        for function in &mir.functions {
            let names: Vec<Symbol> = function
                .type_params
                .iter()
                .map(|param| param.name)
                .filter(|name| needed.contains(&(function.id, *name)))
                .collect();
            if !names.is_empty() {
                carried.insert(function.id, names);
            }
        }
        Ok(Self {
            carried,
            defined: BTreeSet::new(),
        })
    }

    /// Whether the program has any.
    pub(super) fn is_empty(&self) -> bool {
        self.carried.is_empty()
    }

    /// The type parameters of `function` that carry one.
    pub(super) fn carried_by(&self, function: FuncId) -> &[Symbol] {
        self.carried.get(&function).map_or(&[], Vec::as_slice)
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
                for name in context.absences.carried_by(call.function.id) {
                    if let Some(TypeParamBinding::Concrete(ty)) =
                        pinned.as_ref().and_then(|call| call.bindings.get(*name))
                    {
                        emitter.absence_policy(ty, &mut defined)?;
                    }
                }
            }
            Ok(())
        })?;
        self.defined = defined;
        Ok(self)
    }
}

/// Add to `known` what `step` derives from each call until nothing is new.
fn grow(
    known: &mut HashSet<(FuncId, Symbol)>,
    handed: &[Handed],
    step: impl Fn(&Handed, &HashSet<(FuncId, Symbol)>) -> Option<Vec<(FuncId, Symbol)>>,
) {
    loop {
        let found: Vec<(FuncId, Symbol)> = handed
            .iter()
            .filter_map(|call| step(call, known))
            .flatten()
            .filter(|key| !known.contains(key))
            .collect();
        if found.is_empty() {
            return;
        }
        known.extend(found);
    }
}

/// Whether `ty` has an erased part.
fn holds_unknown(mir: &Mir, ty: TypeId) -> bool {
    mir.types.get(ty).is_none_or(|kind| {
        matches!(kind, Type::Unknown) || kind.children().any(|child| holds_unknown(mir, child))
    })
}

/// Whether a value of type parameter `name` keeps its type in a slot of `slot`:
/// the slot spells a type parameter and has no erased part.
fn keeps_type_param(mir: &Mir, slot: TypeId) -> bool {
    let mut names = HashSet::new();
    crate::generic_bindings::collect_type_param_occurrences(mir, slot, &mut names);
    !names.is_empty() && !holds_unknown(mir, slot)
}

/// The Rust name of the policy of the type parameter `name`.
fn policy_param(mir: &Mir, name: Symbol) -> Result<String, EmitError> {
    mir.symbols
        .get(name)
        .map(|text| format!("{}Absence", crate::names::type_param(text)))
        .ok_or_else(|| EmitError::new("type parameter has unknown symbol"))
}

/// The Rust name of the policy the program defines for `ty`.
fn defined_policy(ty: TypeId) -> String {
    format!("SmeltAbsence{}", ty.0)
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
        self.context
            .absences
            .carried_by(self.function.id)
            .iter()
            .copied()
            .collect()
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
        if !self.absence_params().contains(&name) {
            debug_assert!(
                !self
                    .context
                    .absences
                    .carried_by(self.function.id)
                    .contains(&name),
                "a type parameter lost the policy its function declares"
            );
            return Ok(None);
        }
        Ok(Some(RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{}::erase({value})",
                policy_param(self.mir, name)?,
                value = value.delimited()
            ),
        ))))
    }

    /// The erasure of `value`, a union with an arm of a type parameter that
    /// carries a policy here: arm by arm, since the enum's own conversion reads
    /// its `T` by the Rust type. `None` for any other union.
    pub(super) fn erased_union_by_policy(
        &self,
        ty: TypeId,
        value: &RustExpr,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !self.mentions_absence_param(ty) {
            return Ok(None);
        }
        let Some(members) = self.concrete_union_members(ty) else {
            return Ok(None);
        };
        let name = union::union_name(ty);
        let arms = members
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
        Ok(Some(RustExpr::atom(format!(
            "match {} {{ {arms} }}",
            value.delimited()
        ))))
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

    /// The policies a call that pins `pinned` hands `function`, in the order it
    /// declares them; empty when it declares none.
    pub(super) fn absence_arguments(
        &self,
        function: &MirFunction,
        pinned: Option<&call_generics::CallMonomorphization>,
    ) -> Result<Vec<String>, EmitError> {
        self.context
            .absences
            .carried_by(function.id)
            .iter()
            .map(
                |name| match pinned.and_then(|call| call.bindings.get(*name)) {
                    Some(TypeParamBinding::Concrete(ty)) => {
                        self.absence_policy(ty, &mut BTreeSet::new())
                    }
                    _ => Ok(OWN_ABSENCE.to_owned()),
                },
            )
            .collect()
    }

    /// The type arguments a method call spells to hand on its policies, or `""`
    /// when the method declares none.
    pub(super) fn absence_turbofish(
        &self,
        function: &MirFunction,
        pinned: Option<&call_generics::CallMonomorphization>,
    ) -> Result<String, EmitError> {
        if self.context.absences.carried_by(function.id).is_empty() {
            return Ok(String::new());
        }
        self.call_turbofish(function, pinned)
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
                    smelt_hir::Absence::Null => "SmeltNullAbsence",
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
                let policy = defined_policy(ty);
                Ok(if handed.is_empty() {
                    policy
                } else {
                    format!("{policy}<{}>", handed.join(", "))
                })
            }
        }
    }

    /// The type parameters `ty` mentions, in a fixed order.
    fn params_of(&self, ty: TypeId) -> Vec<Symbol> {
        let mut names = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, ty, &mut names);
        let mut ordered: Vec<Symbol> = names.into_iter().collect();
        ordered.sort_unstable_by_key(|name| name.0);
        ordered
    }

    /// Whether the conversions of the Rust type of a `ty` read an absent value
    /// in it as another than the source type says: it holds a `T | null`, or a
    /// type parameter that carries a policy here.
    fn own_reading_differs(&self, ty: TypeId, depth: usize) -> bool {
        self.holds_null_absent_in(ty, depth, &|nominal, depth| {
            if let Some(Type::TypeParam { name }) = self.mir.types.get(nominal) {
                return match self.role.closure_inherited_type_args().get(name) {
                    Some(given) => self.own_reading_differs(*given, depth.saturating_add(1)),
                    None => self.absence_params().contains(name),
                };
            }
            self.mentions_absence_param(nominal)
                || self
                    .carried_type_args(nominal)
                    .into_iter()
                    .any(|arg| self.own_reading_differs(arg, depth.saturating_add(1)))
        })
    }

    /// Record what this body, part of `owner`, does with the type parameters of
    /// `owner`: what its calls hand on, and the ones it observes itself.
    fn collect_handed(
        &self,
        owner: FuncId,
        handed: &mut Vec<Handed>,
        observed: &mut HashSet<(FuncId, Symbol)>,
    ) -> Result<(), EmitError> {
        let own: Vec<Symbol> = self
            .mir
            .function(owner)
            .map_or_default(|function| function.type_params.iter())
            .map(|param| param.name)
            .collect();
        let mentions = |ty: TypeId| -> Vec<Symbol> {
            own.iter()
                .copied()
                .filter(|name| type_param_occurs(self.mir, ty, *name))
                .collect()
        };
        let mut observe = |ty: Option<TypeId>| {
            for name in ty.map(&mentions).unwrap_or_default() {
                observed.insert((owner, name));
            }
        };
        for call in self.static_calls()? {
            let pinned = self.call_monomorphization(call)?;
            let lifted = self.callee_free_function_type_params(call.function);
            for name in &lifted {
                if let Some(TypeParamBinding::Concrete(ty)) =
                    pinned.as_ref().and_then(|call| call.bindings.get(*name))
                {
                    handed.push(Handed {
                        caller: owner,
                        target: (call.function.id, *name),
                        holds_null: self.own_reading_differs(ty, 0),
                        mentions: mentions(ty),
                    });
                }
            }
            for (index, arg) in call.args.iter().enumerate() {
                let keeps = pinned.is_some()
                    && call
                        .function
                        .params
                        .get(index)
                        .and_then(|param| self.function_local_decl(call.function, *param).ok())
                        .is_some_and(|slot| keeps_type_param(self.mir, slot.ty));
                if !keeps {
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
                if !keeps_type_param(self.mir, slot) {
                    observe(self.operand_ty(operand).ok());
                }
            },
        );
        for block in &self.function.blocks {
            let mut operation = |value: &Rvalue, dest: Option<TypeId>| {
                if matches!(value, Rvalue::Use(_) | Rvalue::Closure { .. }) {
                    return;
                }
                let mut read = Vec::new();
                value.reads(|operand| read.extend(self.operand_ty(operand).ok()));
                let moves = if crate::generic_lifting::rvalue_preserves_opacity(value) {
                    !read
                        .iter()
                        .chain(&dest)
                        .any(|ty| holds_unknown(self.mir, *ty))
                } else {
                    dest.is_some_and(|ty| keeps_type_param(self.mir, ty))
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
        let name = defined_policy(ty);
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
        output.push_str(&format!(
            "/// How a `{target}` is read where a generic function erases it.\n\
             pub struct {name}{arguments}{marker};\n\
             impl{header} SmeltAbsence<{target}> for {name}{arguments} {{\n    \
             fn erase(value: {target}) -> SmeltUnknown {{ {erased} }}\n}}\n\n",
            erased = erased.delimited()
        ));
    }
    Ok(output)
}
