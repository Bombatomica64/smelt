//! The bodies of an overloaded function: its implementation instantiated at each
//! signature it is called at (`docs/design/variadic-callable-generics.md`,
//! "Overload bodies").
//!
//! TypeScript checks callers against the overload signatures and the body
//! against the implementation's own, usually wider, signature:
//!
//! ```ts
//! function add(value: number, addend: number): number;
//! function add(addend: number): (value: number) => number;
//! function add(...args: readonly unknown[]): unknown { return purry(addImplementation, args); }
//! ```
//!
//! A team porting it by hand writes one Rust function per signature. So does
//! this: the implementation is lowered again, as C++ instantiates a template,
//!
//! - at each overload's own signature, kept generic, which is what a caller
//!   outside the program reaches;
//! - where that has no body, at the signature the checker resolved each call
//!   of the overload to, once per distinct signature.
//!
//! A generic function without overloads whose Rust definition cannot carry a
//! type parameter (one no argument binds, such as the `S` of `partition<T, S
//! extends T>(data: T[], predicate: (value: T) => value is S): [S[], T[]]`) is
//! lowered the same way at each call's resolved signature, its type
//! parameters in scope as what the call binds them to. A generic `const`
//! arrow or function expression is such a function (`lowering/function_consts.rs`).
//!
//! A body returning `purry(partitionImplementation, args)` folds to a direct
//! call of the generic implementation (`smelt_hir::static_calls`), whose `S`
//! the body's declared return binds. Once every item of the module is
//! lowered, the implementation is lowered at that binding, as a call of it
//! there would instantiate it, and the body is lowered again to call it
//! ([`ModuleBuilder::lower_waiting_instances`]).
//!
//! Each fixed parameter takes the signature's type at its position, a rest
//! parameter the TUPLE of the remaining ones (`lowering::tuple_rest`), so
//! `args.length` is the number of arguments and `smelt_hir::static_calls`
//! folds the dispatch on it. The implementation item stays: the function read
//! as a VALUE resolves to no signature, and a signature without a body calls it.
//!
//! # Requirements
//!
//! - **Behaviour.** The body is the implementation's own source, run on the
//!   same arguments. An overload is only a claim about it: a body whose
//!   returned values are not all values of the claimed return (`sum` of an
//!   empty `bigint[]` returns the number `0`) is dropped.
//! - **Types.** Nothing in a kept body is erased, and each value stored into a
//!   local is one the local's type accepts. One that still holds an erased
//!   value is the implementation over again, and one that stores a value its
//!   signature does not admit would convert it as if it were erased: both are
//!   dropped. So is one asserting a type unrelated to its operand's
//!   (`Object.keys(obj) as K[]` at `K = number`): the assertion is erased at
//!   run time, and the instance would convert the strings it holds.

use std::collections::{HashMap, HashSet};

use crate::OverloadSignature;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{BindingPattern, Declaration, Program, Statement};
use smelt_hir::static_calls::WantedInstance;
use smelt_hir::{
    BindingInstance, BodyId, ExprId, ExprKind, Function, FunctionType, Item, ItemId, Span, Symbol,
    Type, TypeId, static_calls,
};
use smelt_ts_model::SpanKey;

/// What an instantiated body answers.
#[derive(Clone)]
pub(in crate::lowering) enum Answers {
    /// Every call of overload number `0`, at the overload's own signature.
    Overload(usize),
    /// These calls (path and span), at the signature the checker gave them.
    Calls(Vec<(String, SpanKey)>),
}

/// A body dropped for want of instances of generic functions at bindings
/// (`static_calls`, "return demand"), lowered again once they exist.
pub(in crate::lowering) struct WaitingInstance {
    /// The function it instantiates.
    function: String,
    /// Its item name.
    name: String,
    /// The signature it is lowered at.
    signature: OverloadSignature,
    /// What it answers.
    answers: Answers,
    /// The instances it wants.
    instances: Vec<WantedInstance>,
}

/// How many times the bodies waiting for instances are lowered again: an
/// instance may itself wait for another.
const INSTANCE_ROUNDS: usize = 4;

impl ModuleBuilder<'_> {
    /// Instantiate the implementation `function` (`name_text`) at its overloads
    /// and its calls, or a generic `function` whose Rust definition cannot
    /// carry its type parameters at its calls (see the module docs).
    pub(in crate::lowering) fn lower_overload_bodies(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        implementation: &Function,
    ) {
        let overloads = self.functions.overloads(name_text).cloned();
        let Some(overloads) = overloads.filter(|list| !list.is_empty()) else {
            self.lower_generic_instances(function, name_text, implementation);
            return;
        };
        if !self.implementation_takes_overload_bodies(function, implementation) {
            return;
        }
        let own = overloads
            .iter()
            .enumerate()
            .filter(|(_, overload)| {
                overload.rest.is_none()
                    && overload.required_params == Some(overload.params.len())
                    && overload.deferred_return.is_none()
            })
            .map(|(index, overload)| (overload.clone(), Answers::Overload(index)))
            .collect();
        let recursive = self.calls_itself(function, &overloads);
        let own = Self::named(name_text, own);
        self.lower_instances(function, name_text, own, recursive);
        let bodiless: Vec<_> = self
            .functions
            .overloads(name_text)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|overload| overload.body.is_none())
            .collect();
        let wanted = Self::named(name_text, self.instances_at_calls(&bodiless));
        self.lower_instances(function, name_text, wanted, recursive);
    }

    /// Instantiate the generic `function` (`name_text`), lowered as
    /// `implementation`, at the signature the checker resolved each of its
    /// calls to, where Rust cannot infer one of its type parameters from the
    /// arguments (`partition<T, S extends T>(data: T[], predicate: (value: T)
    /// => value is S): [S[], T[]]`, whose `S` only the predicate's claim
    /// names): the definition is erased there, and a port writes the function
    /// at the types it is used at.
    fn lower_generic_instances(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        implementation: &Function,
    ) {
        if implementation.type_params.is_empty() || !Self::takes_instances(function) {
            return;
        }
        let spelled = ParameterTypeNames::of(function);
        let return_only: Vec<Span> = function
            .type_parameters
            .iter()
            .flat_map(|declaration| &declaration.params)
            .filter(|param| !spelled.contains(param.name.name.as_str()))
            .map(|param| self.span(param.span.start, param.span.end))
            .collect();
        if self.type_params_named_at_each_call(implementation, &return_only) {
            return;
        }
        let Ok(own) = self.overload_signature(function) else {
            return;
        };
        let own = [own];
        let recursive = self.calls_itself(function, &own);
        let wanted = Self::named(name_text, self.instances_at_calls(&own));
        self.lower_instances(function, name_text, wanted, recursive);
    }

    /// Each body of `wanted` under its item name: `{f}_overload_{i}` for
    /// overload `i`, `{f}_at_{n}` for the `n`th set of calls.
    fn named(
        name_text: &str,
        wanted: Vec<(OverloadSignature, Answers)>,
    ) -> Vec<(String, OverloadSignature, Answers)> {
        wanted
            .into_iter()
            .enumerate()
            .map(|(index, (signature, answers))| {
                let name = match &answers {
                    Answers::Overload(overload) => format!("{name_text}_overload_{overload}"),
                    Answers::Calls(_) => format!("{name_text}_at_{index}"),
                };
                (name, signature, answers)
            })
            .collect()
    }

    /// One signature per distinct instantiation the checker resolved a call
    /// of one of `signatures` to, with the calls it answers.
    fn instances_at_calls(
        &mut self,
        signatures: &[OverloadSignature],
    ) -> Vec<(OverloadSignature, Answers)> {
        let Some(facts) = self.ts_facts else {
            return Vec::new();
        };
        let mut wanted: Vec<(OverloadSignature, Vec<(String, SpanKey)>)> = Vec::new();
        for declared in signatures {
            for (path, span, call) in facts.calls_of_overload(&declared.declared_at) {
                let Some(signature) = self.overload_at_call(
                    declared,
                    call,
                    facts.instantiation(path, span.0, span.1),
                ) else {
                    continue;
                };
                let site = (path.to_owned(), span);
                match wanted.iter_mut().find(|(known, _)| {
                    known.params == signature.params && known.return_ty == signature.return_ty
                }) {
                    Some((_, sites)) => sites.push(site),
                    None => wanted.push((signature, vec![site])),
                }
            }
        }
        wanted
            .into_iter()
            .map(|(signature, sites)| (signature, Answers::Calls(sites)))
            .collect()
    }

    /// Lower one body per signature of `wanted` and have it answer its calls.
    ///
    /// A function that calls itself is lowered again once every body has an
    /// item, so a recursive call reaches the body of its own signature; and
    /// again whenever one is dropped, because the others may have called it.
    ///
    /// A body dropped because a call it returns would reach a generic
    /// function of this module at a binding no instance exists for yet
    /// (`static_calls`, "return demand") waits for that instance
    /// ([`Self::lower_waiting_instances`]).
    fn lower_instances(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        wanted: Vec<(String, OverloadSignature, Answers)>,
        recursive: bool,
    ) {
        let mut kept = Vec::new();
        for (name, mut signature, answers) in wanted {
            let Some((mut lowered, mut instances)) =
                self.lower_instance(function, &name, &signature)
            else {
                continue;
            };
            if let Some(returned) = self.return_it_keeps(&lowered) {
                signature.return_ty = returned;
                let Some(widened) = self.lower_instance(function, &name, &signature) else {
                    continue;
                };
                (lowered, instances) = widened;
            }
            if self.settles(&lowered) || recursive {
                let item = self.ctx.krate.push_item(Item::Function(lowered));
                self.answer(name_text, &answers, Some(item));
                kept.push((name, signature, answers, item));
            } else if !instances.is_empty() {
                self.waiting_instances.push(WaitingInstance {
                    function: name_text.to_owned(),
                    name,
                    signature,
                    answers,
                    instances,
                });
            }
        }
        let mut again = recursive;
        while std::mem::take(&mut again) {
            for (name, signature, answers, item) in std::mem::take(&mut kept) {
                let lowered = self.lower_instance(function, &name, &signature);
                if let Some((lowered, _)) = lowered.filter(|(lowered, _)| self.settles(lowered)) {
                    if let Some(slot) = self
                        .ctx
                        .krate
                        .items
                        .get_mut(usize::try_from(item.0).unwrap_or(usize::MAX))
                    {
                        *slot = Item::Function(lowered);
                    }
                    kept.push((name, signature, answers, item));
                } else {
                    self.answer(name_text, &answers, None);
                    again = true;
                }
            }
        }
        self.overload_body_items
            .extend(kept.into_iter().map(|(_, _, _, item)| item));
    }

    /// Lower the generic functions of this module at the bindings the bodies
    /// waiting for them want, then those bodies again; once every item of
    /// `program` is lowered, so each generic has its signature.
    ///
    /// `partition`'s overload body returns `purry(partitionImplementation,
    /// args)`, which `static_calls` folds to `partitionImplementation(data,
    /// predicate)`: the arguments bind its `T`, and the return the body
    /// declares, `[PaidOrder[], Order[]]`, binds its `S`, as the checker
    /// infers a type parameter from the type the call's value is asked for.
    /// Rust cannot infer `S`, so a port writes `partitionImplementation` at
    /// that binding, and the body calls it there.
    pub(in crate::lowering) fn lower_waiting_instances(&mut self, program: &Program<'_>) {
        for _ in 0..INSTANCE_ROUNDS {
            let waiting = std::mem::take(&mut self.waiting_instances);
            let mut available = false;
            for (generic, binding) in waiting.iter().flat_map(|body| body.instances.clone()) {
                available |= self.lower_binding_instance(program, generic, binding);
            }
            if !available {
                return;
            }
            for body in waiting {
                let Some(function) = module_function(program, &body.function) else {
                    continue;
                };
                let wanted = vec![(body.name, body.signature, body.answers)];
                self.lower_instances(function, &body.function, wanted, false);
            }
        }
        self.waiting_instances.clear();
    }

    /// Whether the generic function `generic` of this module has an instance
    /// at `binding`, lowering it there when it has none yet; `false` when it
    /// does not settle there.
    fn lower_binding_instance(
        &mut self,
        program: &Program<'_>,
        generic: ItemId,
        binding: Vec<(Symbol, TypeId)>,
    ) -> bool {
        let known = &self.ctx.krate.binding_instances;
        if known
            .iter()
            .any(|known| known.generic == generic && known.binding == binding)
        {
            return true;
        }
        let count = known
            .iter()
            .filter(|known| known.generic == generic)
            .count();
        let Some((name, function)) = self
            .items
            .iter()
            .filter(|(_, item)| **item == generic)
            .find_map(|(name, _)| Some((name.clone(), module_function(program, name)?)))
        else {
            return false;
        };
        let Ok(mut signature) = self.overload_signature(function) else {
            return false;
        };
        let substitution = binding.iter().copied().collect::<HashMap<_, _>>();
        signature.params = signature
            .params
            .iter()
            .map(|param| self.substitute_type_params(*param, &substitution))
            .collect();
        signature.return_ty = self.substitute_type_params(signature.return_ty, &substitution);
        signature.type_params = Vec::new();
        signature.bindings.clone_from(&binding);
        let instance_name = format!("{name}_bound_{count}");
        let Some((lowered, _)) = self.lower_instance(function, &instance_name, &signature) else {
            return false;
        };
        if !self.settles(&lowered) {
            return false;
        }
        let instance = self.ctx.krate.push_item(Item::Function(lowered));
        self.overload_body_items.push(instance);
        self.ctx.krate.binding_instances.push(BindingInstance {
            generic,
            binding,
            instance,
        });
        true
    }

    /// Have the calls of `answers` reach `item`, or the implementation.
    fn answer(&mut self, name_text: &str, answers: &Answers, item: Option<ItemId>) {
        match answers {
            Answers::Overload(index) => {
                let mut overloads = self
                    .functions
                    .overloads(name_text)
                    .cloned()
                    .unwrap_or_default();
                if let Some(overload) = overloads.get_mut(*index) {
                    overload.body = item;
                }
                self.functions
                    .set_overloads(name_text.to_owned(), overloads.clone());
                let key = self.export_key(name_text);
                self.ctx.overloads.write().insert(key, overloads);
            }
            Answers::Calls(sites) => {
                for site in sites {
                    match item {
                        Some(item) => self.ctx.call_instances.insert(site.clone(), item),
                        None => self.ctx.call_instances.remove(site),
                    };
                }
            }
        }
    }

    /// Whether the body of `function` calls itself through one of `signatures`.
    fn calls_itself(
        &self,
        function: &oxc::ast::ast::Function<'_>,
        signatures: &[OverloadSignature],
    ) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        signatures
            .iter()
            .flat_map(|overload| facts.calls_of_overload(&overload.declared_at))
            .any(|(path, (start, end), _)| {
                path == self.path && function.span.start <= start && end <= function.span.end
            })
    }

    /// The implementation lowered at `signature` under `name`, with its
    /// statically settling calls rewritten (`smelt_hir::static_calls`), and
    /// the instances of generic functions its returned calls would reach had
    /// they existed; `None` when it does not lower there.
    fn lower_instance(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name: &str,
        signature: &OverloadSignature,
    ) -> Option<(Function, Vec<WantedInstance>)> {
        let erasures = self.ctx.krate.erasures.len();
        self.push_instance_scope(function, signature);
        let lowered = self.lower_function_declaration(function, name, Some(signature));
        self.pop_type_parameter_scope();
        // A kept body holds no erased value, so what lowering it recorded
        // erased is not in the program.
        self.ctx.krate.erasures.truncate(erasures);
        let lowered = lowered.ok()?.function;
        let (_, wanted) = static_calls::specialize_calls_in(
            &mut self.ctx.krate,
            lowered.body?,
            lowered.return_ty,
            Some(self.file_id),
        );
        Some((lowered, wanted))
    }

    /// Put each type parameter `function` declares in scope as what
    /// `signature` binds it to, for its body to read; a carried array
    /// parameter (`ty/element_params.rs`) as the list of its bound element.
    /// Pop it with [`Self::pop_type_parameter_scope`].
    fn push_instance_scope(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        signature: &OverloadSignature,
    ) {
        let mut scope = HashMap::new();
        for param in function
            .type_parameters
            .iter()
            .flat_map(|declared| &declared.params)
        {
            let name = self.intern_declared_type_param(param);
            let Some(&(_, bound)) = signature.bindings.iter().find(|(own, _)| *own == name) else {
                continue;
            };
            let bound = if self.ctx.element_carried_type_params.contains(&name) {
                self.ctx.krate.types.intern(Type::List(bound))
            } else {
                bound
            };
            scope.insert(param.name.name.to_string(), bound);
        }
        self.types.push_param_types(scope);
        self.types.push_param_constraints(HashMap::new());
    }

    /// The return `instance` keeps where the signature claims less than it
    /// returns: the union of both, when nothing returned is erased. `sum` of
    /// an empty `bigint[]` returns the number `0` behind a `bigint` claim, and
    /// a port says `bigint | number`.
    fn return_it_keeps(&mut self, instance: &Function) -> Option<TypeId> {
        self.type_it_keeps(instance.return_ty, instance.body?)
    }

    /// What `body`, claimed to return `claim`, keeps where it produces more
    /// than the claim holds ([`Self::return_it_keeps`]); `None` when the claim
    /// holds all of it, or when something it produces is erased. A callable
    /// claim keeps its parameters and widens its return to what the callables
    /// produced can return: `sum()` claims `(data: bigint[]) => bigint` and
    /// returns a function answering `0` for an empty list, which keeps
    /// `(data: bigint[]) => bigint | number`.
    fn type_it_keeps(&mut self, claim: TypeId, body: BodyId) -> Option<TypeId> {
        let produced = self.produced_types(claim, body);
        let breaks = produced
            .iter()
            .any(|ty| !self.type_accepts_all_of(claim, *ty));
        if !breaks || produced.iter().any(|ty| self.type_holds_erased_part(*ty)) {
            return None;
        }
        Some(self.widened(claim, &produced))
    }

    /// `claim` widened to hold each of `produced`: a callable claim, when
    /// every value produced is a callable, keeps its parameters and widens its
    /// return the same way (so a function returning a function widens the
    /// innermost return); any other claim widens to the union.
    fn widened(&mut self, claim: TypeId, produced: &[TypeId]) -> TypeId {
        if let Some(Type::Function(claimed)) = self.ctx.krate.types.get(claim).cloned() {
            let returns: Option<Vec<TypeId>> = produced
                .iter()
                .map(|ty| match self.ctx.krate.types.get(*ty) {
                    Some(Type::Function(callable)) => Some(callable.return_ty),
                    _ => None,
                })
                .collect();
            if let Some(returns) = returns {
                let return_ty = self.widened(claimed.return_ty, &returns);
                return self.ctx.krate.types.intern(Type::Function(FunctionType {
                    return_ty,
                    ..claimed
                }));
            }
        }
        self.union_of_member_types(&[&[claim][..], produced].concat())
    }

    /// The types of what `body` produces ([`static_calls::produced_values`])
    /// against the claim `claim`. A closure answering a callable claim
    /// produces that callable returning what its own body keeps against the
    /// claimed return: a closure is lowered at the type it was asked for, so
    /// its own type cannot tell.
    fn produced_types(&mut self, claim: TypeId, body: BodyId) -> Vec<TypeId> {
        let claimed = match self.ctx.krate.types.get(claim) {
            Some(Type::Function(claimed)) => Some(claimed.clone()),
            _ => None,
        };
        let values: Vec<(TypeId, Option<BodyId>)> =
            static_calls::produced_values(&self.ctx.krate, body)
                .into_iter()
                .filter_map(|expr| {
                    let closure = match &self.expr_in(body, expr)?.kind {
                        ExprKind::Closure(closure) => Some(closure.body),
                        _ => None,
                    };
                    Some((self.value_type(body, expr)?, closure))
                })
                .collect();
        values
            .into_iter()
            .map(|(ty, closure)| match (&claimed, closure) {
                (Some(claimed), Some(closure)) => {
                    match self.type_it_keeps(claimed.return_ty, closure) {
                        Some(return_ty) => {
                            self.ctx.krate.types.intern(Type::Function(FunctionType {
                                return_ty,
                                ..claimed.clone()
                            }))
                        }
                        None => ty,
                    }
                }
                _ => ty,
            })
            .collect()
    }

    /// The expression `expr` of `body`.
    fn expr_in(&self, body: BodyId, expr: ExprId) -> Option<&smelt_hir::Expr> {
        self.ctx
            .krate
            .bodies
            .get(usize::try_from(body.0).ok()?)?
            .exprs
            .get(usize::try_from(expr.0).ok()?)
    }

    /// The type of the value `expr` of `body` holds: its own, except that a
    /// tuple literal, typed at the tuple it was asked for, holds what its
    /// elements hold (`[0, left]` asked for as `[bigint, bigint]` holds a
    /// number first).
    fn value_type(&mut self, body: BodyId, expr: ExprId) -> Option<TypeId> {
        let node = self.expr_in(body, expr)?;
        let (ty, kind) = (node.ty, node.kind.clone());
        let ExprKind::TupleLit(elements) = kind else {
            return Some(ty);
        };
        let held = elements
            .iter()
            .map(|element| self.value_type(body, *element))
            .collect::<Option<Vec<_>>>()?;
        Some(self.ctx.krate.types.intern(Type::Tuple(held)))
    }

    /// Whether every value `body` stores into a local is one the local's type
    /// accepts. The signature is a claim about the body, as its return is: a
    /// `last: S | undefined` assigned an item of `T` nothing narrowed to `S`
    /// holds a `T` the instance at `S = string` would convert as if erased.
    fn stores_only_accepted(&mut self, body: BodyId) -> bool {
        let Some(lowered) = self
            .ctx
            .krate
            .bodies
            .get(usize::try_from(body.0).unwrap_or(usize::MAX))
        else {
            return false;
        };
        let stored = static_calls::stored_values(lowered);
        let slots: Vec<TypeId> = lowered.locals.iter().map(|local| local.ty).collect();
        stored.into_iter().all(|(local, value)| {
            let Some(&slot) = slots.get(usize::try_from(local.0).unwrap_or(usize::MAX)) else {
                return true;
            };
            self.value_type(body, value)
                .is_none_or(|ty| self.type_accepts_all_of(slot, ty))
        })
    }

    /// Whether every type assertion in `body` relates its operand's type and
    /// the asserted one, one accepting all of the other. An assertion is
    /// erased at run time: `Object.keys(obj) as K[]` still holds strings, and
    /// an instance at `K = number` would hold them as numbers. The definition
    /// erases `K`, so only the instance can assert disjoint types.
    fn asserts_only_related(&self, body: BodyId) -> bool {
        let Some(lowered) = self
            .ctx
            .krate
            .bodies
            .get(usize::try_from(body.0).unwrap_or(usize::MAX))
        else {
            return false;
        };
        lowered.exprs.iter().all(|expr| {
            let ExprKind::TypeAssert { value } = expr.kind else {
                return true;
            };
            let Some(operand) = usize::try_from(value.0)
                .ok()
                .and_then(|index| lowered.exprs.get(index))
                .map(|operand| operand.ty)
            else {
                return false;
            };
            self.type_accepts_all_of(expr.ty, operand) || self.type_accepts_all_of(operand, expr.ty)
        })
    }

    /// Whether `instance` is kept: it holds no erased value, and it returns
    /// what its signature says. The body of one that is not is emptied.
    fn settles(&mut self, instance: &Function) -> bool {
        let Some(id) = instance.body else {
            return false;
        };
        let slots = instance.params.iter().map(|param| param.ty);
        let erased = slots.chain([instance.return_ty]).any(|ty| {
            self.type_holds_erased_part(ty) || self.names_foreign_type_param(ty, instance)
        }) || static_calls::body_mentions_erased(&self.ctx.krate, id);
        let kept = !erased
            && self
                .produced_types(instance.return_ty, id)
                .into_iter()
                .all(|ty| self.type_accepts_all_of(instance.return_ty, ty))
            && self.stores_only_accepted(id)
            && self.asserts_only_related(id)
            && self.type_params_inferable_from_arguments(instance);
        if !kept
            && let Some(slot) = self
                .ctx
                .krate
                .bodies
                .get_mut(usize::try_from(id.0).unwrap_or(usize::MAX))
        {
            *slot = smelt_hir::Body::new(None, instance.span);
            slot.id = id;
        }
        kept
    }

    /// Whether `ty` mentions a type parameter `instance` does not declare: the
    /// `A` of a returned `<A>(first: A) => [A, B]`. A Rust closure is not
    /// generic, so that part renders erased.
    fn names_foreign_type_param(&self, ty: TypeId, instance: &Function) -> bool {
        self.any_part(ty, &|part| match part {
            Type::TypeParam { name } => {
                Some(instance.type_params.iter().all(|own| own.name != *name))
            }
            _ => None,
        })
    }

    /// Whether `ty` is or holds a part that renders erased: `unknown`, or a
    /// type name nothing in the program declares (a type-level computation such
    /// as `Merge<T, Source>`, which keeps its name and has no Rust type).
    pub(in crate::lowering) fn type_holds_erased_part(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown | Type::Never) | None => true,
            Some(Type::Class { .. })
                if self.stdlib_class_of_type(ty).is_none()
                    && self.class_type_erases_to_unknown(ty) =>
            {
                true
            }
            Some(other) => other
                .children()
                .any(|child| self.type_holds_erased_part(child)),
        }
    }

    /// Whether Rust infers each type parameter of the overload body `function`
    /// from the arguments of a call.
    ///
    /// Three places supply one: a plain value position of a parameter (its
    /// type itself, or an element, entry or field type of it), and a parameter
    /// or the return of a callback parameter (the data-last `fn
    /// drop_while<T>(predicate: Rc<dyn Fn(&T) -> bool>)`), where the closure's
    /// own type names it. One the signature does not mention at all (the `T
    /// extends string` of a `text: T` lowered as a string) needs no inference.
    ///
    /// A type parameter met only in the returned function (`takeLast<T>(n):
    /// (data: T[]) => T[]`) is not inferable from the arguments, and the
    /// emitter erases one met in a callback below a container (`fns: ((data: T)
    /// => boolean)[]`), so either body would be the implementation's erased
    /// computation over again (`smelt_codegen_rust::generic_lifting`).
    fn type_params_inferable_from_arguments(&self, function: &Function) -> bool {
        function
            .type_params
            .iter()
            .all(|type_param| self.type_param_inferable_from_arguments(function, type_param.name))
    }

    /// Whether each call of the plain generic `function` names every type
    /// parameter without a per-call port: Rust infers it from the arguments,
    /// or it is declared where no source parameter annotation spells it
    /// (`return_only`, by declaration span), so only the return does
    /// (`emptyOf<T>(): T[]`). That one is lifted and the call spells the
    /// instance its destination binds in a turbofish (`empty_of::<f64>()`,
    /// `smelt_codegen_rust::generic_lifting`'s return-only rule), as a hand
    /// port writes `Vec::<f64>::new()`; a port per call would copy the body
    /// for what one generic definition already types. The source spelling decides, not the lowered parameter types:
    /// `partition`'s `S` is spelled by its predicate's `value is S`, which the
    /// lowered `Fn(&T) -> bool` drops, and that one needs the ports.
    fn type_params_named_at_each_call(&self, function: &Function, return_only: &[Span]) -> bool {
        function.type_params.iter().all(|type_param| {
            return_only.contains(&type_param.span)
                || self.type_param_inferable_from_arguments(function, type_param.name)
        })
    }

    /// Whether Rust infers the type parameter `name` of `function` from the
    /// arguments of a call (see [`Self::type_params_inferable_from_arguments`]).
    fn type_param_inferable_from_arguments(&self, function: &Function, name: Symbol) -> bool {
        let mentioned = self.mentions_type_param_named(function.return_ty, name)
            || function
                .params
                .iter()
                .any(|param| self.mentions_type_param_named(param.ty, name));
        !mentioned
            || function.params.iter().any(|param| {
                self.type_param_in_value_position(param.ty, name)
                    || self.type_param_inferable_from_callback(param.ty, name)
            }) && !function.params.iter().any(|param| {
                let is_callback = |part: &Type| matches!(part, Type::Function(_));
                !self.ctx.krate.types.get(param.ty).is_some_and(is_callback)
                    && self.type_param_below(param.ty, name, is_callback)
            })
    }

    /// Whether a parameter of type `ty` is a callback whose own parameter or
    /// return types hold the type parameter `name` in a value position.
    ///
    /// Not inside a union (`flatMap`'s `(item: T) => U | readonly U[]`): what
    /// a closure returns there is one arm or the other, which names no `U`
    /// for Rust, so the emitter erases it.
    fn type_param_inferable_from_callback(&self, ty: TypeId, name: Symbol) -> bool {
        let Some(Type::Function(callback)) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        callback
            .params
            .iter()
            .enumerate()
            .filter(|(index, _)| callback.rest != Some(*index))
            .map(|(_, param)| *param)
            .chain(std::iter::once(callback.return_ty))
            .any(|part| {
                self.type_param_in_value_position(part, name)
                    && !self.type_param_below(part, name, |part| matches!(part, Type::Union(_)))
            })
    }

    /// Whether a part of `ty` settles as `true` under `settles`, which answers
    /// `None` for a part to look inside.
    fn any_part(&self, ty: TypeId, settles: &dyn Fn(&Type) -> Option<bool>) -> bool {
        self.ctx.krate.types.get(ty).is_some_and(|part| {
            settles(part)
                .unwrap_or_else(|| part.children().any(|child| self.any_part(child, settles)))
        })
    }

    /// Whether `ty` mentions the type parameter `name` anywhere.
    pub(in crate::lowering) fn mentions_type_param_named(&self, ty: TypeId, name: Symbol) -> bool {
        self.any_part(ty, &|part| {
            matches!(part, Type::TypeParam { name: found } if *found == name).then_some(true)
        })
    }

    /// Whether `ty` holds the type parameter `name` outside any function type.
    pub(in crate::lowering) fn type_param_in_value_position(
        &self,
        ty: TypeId,
        name: Symbol,
    ) -> bool {
        self.any_part(ty, &|part| match part {
            Type::TypeParam { name: found } => Some(*found == name),
            Type::Function(_) => Some(false),
            _ => None,
        })
    }

    /// Whether `ty` holds a part `below` picks that mentions `name`.
    fn type_param_below(&self, ty: TypeId, name: Symbol, below: fn(&Type) -> bool) -> bool {
        self.any_part(ty, &|part| {
            below(part).then(|| {
                part.children()
                    .any(|child| self.mentions_type_param_named(child, name))
            })
        })
    }

    /// Whether `function`, lowered as `implementation`, takes one body per
    /// overload (see the module docs for the conditions).
    fn implementation_takes_overload_bodies(
        &self,
        function: &oxc::ast::ast::Function<'_>,
        implementation: &Function,
    ) -> bool {
        let wider = implementation
            .params
            .iter()
            .map(|param| param.ty)
            .chain(std::iter::once(implementation.return_ty))
            .any(|ty| self.erases_an_overload_type(ty));
        function.type_parameters.is_none() && wider && Self::takes_instances(function)
    }

    /// Whether the body of `function` may be lowered again at a signature:
    /// it is neither async nor a generator, binds each parameter to a plain
    /// name with no default, and does not read `arguments`.
    fn takes_instances(function: &oxc::ast::ast::Function<'_>) -> bool {
        let plain_params = function.params.items.iter().all(|param| {
            matches!(param.pattern, BindingPattern::BindingIdentifier(_))
                && param.initializer.is_none()
                && !param.optional
        });
        let plain_rest =
            function.params.rest.as_ref().is_none_or(|rest| {
                matches!(rest.rest.argument, BindingPattern::BindingIdentifier(_))
            });
        !function.r#async
            && !function.generator
            && plain_params
            && plain_rest
            && !Self::function_reads_arguments(function)
    }

    /// Whether an implementation parameter or return of type `ty` erases what
    /// an overload may state: `unknown` (`any`) itself, or a list of it (the
    /// `...args: unknown[]` rest list), possibly optional or in a union.
    fn erases_an_overload_type(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::List(item)) => self.type_contains_unknown(*item),
            _ => self.type_contains_unknown(ty),
        }
    }
}

/// The function declared at the top of `program` as `name`, with a body.
fn module_function<'p, 'a>(
    program: &'p Program<'a>,
    name: &str,
) -> Option<&'p oxc::ast::ast::Function<'a>> {
    program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::FunctionDeclaration(function) => Some(&**function),
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => Some(&**function),
                _ => None,
            },
            _ => None,
        })
        .find(|function| {
            function.body.is_some() && function.id.as_ref().is_some_and(|id| id.name == name)
        })
}

/// The type names a function's source parameter annotations spell, type
/// predicates included (`predicate: (value: T) => value is S` spells `T` and
/// `S`). A name an inner generic shadows still counts, which only keeps a
/// function on the per-call ports.
#[derive(Default)]
struct ParameterTypeNames {
    /// The names found so far.
    names: HashSet<String>,
}

impl ParameterTypeNames {
    /// The names `function`'s `this` and parameter annotations spell.
    fn of(function: &oxc::ast::ast::Function<'_>) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut collector = Self::default();
        if let Some(this_param) = &function.this_param {
            collector.visit_ts_this_parameter(this_param);
        }
        collector.visit_formal_parameters(&function.params);
        collector.names
    }
}

impl<'a> oxc::ast_visit::Visit<'a> for ParameterTypeNames {
    fn visit_ts_type_reference(&mut self, it: &oxc::ast::ast::TSTypeReference<'a>) {
        if let oxc::ast::ast::TSTypeName::IdentifierReference(name) = &it.type_name {
            self.names.insert(name.name.to_string());
        }
        oxc::ast_visit::walk::walk_ts_type_reference(self, it);
    }
}
