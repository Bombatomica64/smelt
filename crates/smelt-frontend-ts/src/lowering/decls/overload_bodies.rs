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
//! So is one that reads or writes a record of its type parameter `T` at a
//! `keyof T` (`total<T>(rows: T[], key: keyof T)`), though its calls are typed
//! without: what it reads is erased in the one definition, and is the field in the
//! body for one `T` (`lowering/ty/bound_access.rs`). A call at a dictionary, which
//! has no fields, asks for none.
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
//!   run time, and the instance would convert the strings it holds. And so is one
//!   that asks whether the answer of a function is there where that may be an
//!   element past the end of a list, or hands such an element to a function
//!   that puts it in a list ([`smelt_hir::missing_answers`]).

use std::collections::{HashMap, HashSet};

use crate::lowering::ModuleBuilder;
use crate::lowering::ty::bound_access::NamedAccess;
use crate::{CloserResults, OverloadSignature, SmeltError};
use oxc::ast::ast::{BindingPattern, Declaration as Declared, Program, Statement};
use smelt_hir::instances::{
    Binder, CallSignature, Declaration, InstanceId, InstanceKey, Outcome, Unresolved,
};
use smelt_hir::missing_answers::{asks_a_missing_answer, puts_missing_element};
use smelt_hir::{
    BodyId, ExprId, ExprKind, Function, FunctionType, Item, ItemId, Span, Step, Symbol, Type,
    TypeId, TypeParamDef, static_calls,
};

/// Whose body is being lowered.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::lowering) enum LoweredBody {
    /// The body of the declaration, at its own type parameters.
    Declaration,
    /// The body of an instance, at the types it was requested with.
    Instance,
}

/// How to lower a requested instance (`smelt_hir::instances`).
#[derive(Clone)]
pub(in crate::lowering) struct RequestedBody {
    /// The function it instantiates.
    function: String,
    /// Its item name.
    name: String,
    /// The signature it is lowered at.
    signature: OverloadSignature,
    /// What the signature claims and the body returns more than, and the type
    /// that holds both, where a caught value is the reason.
    kept: Option<(TypeId, TypeId)>,
}

/// An instance to lower, and how.
type Requested = (InstanceId, RequestedBody);

/// The instances a body calls that are not settled, and the signature of one a
/// call asks for.
pub(in crate::lowering) type Wanted = Vec<(InstanceKey, Option<OverloadSignature>)>;

/// What lowering an instance came to.
enum Attempt {
    /// A body that settles.
    Lowered(Box<Function>),
    /// It calls these, which are not settled.
    Waits(Wanted),
    /// Its body erases a value, or claims of one what it is not.
    DoesNotSettle,
}

impl ModuleBuilder<'_> {
    /// Instantiate the implementation `function` (`name_text`), the function
    /// `item`, at its overloads and its calls, or a generic `function` whose
    /// Rust definition cannot carry its type parameters at its calls (see the
    /// module docs).
    pub(in crate::lowering) fn lower_overload_bodies(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        (item, implementation): (ItemId, &Function),
    ) {
        let overloads = self.functions.overloads(name_text).cloned();
        let Some(overloads) = overloads.filter(|list| !list.is_empty()) else {
            self.lower_generic_instances(function, name_text, (item, implementation));
            return;
        };
        if !self.implementation_takes_overload_bodies(function, implementation) {
            return;
        }
        self.declare_instances_of(function, (item, implementation));
        let mut requested = Vec::new();
        for (index, overload) in overloads.iter().enumerate() {
            let takes_body = overload.rest.is_none()
                && overload.required_params == Some(overload.params.len())
                && overload.deferred_return.is_none();
            if takes_body {
                let name = format!("{name_text}_overload_{index}");
                requested.extend(self.request_body(item, (name_text, name), overload));
            }
        }
        self.waiting_instances.extend(requested);
        self.waiting_overloads
            .push((item, name_text.to_owned(), overloads));
    }

    /// Ask for the bodies of the overloads that got none of their own, at the
    /// signature of each call. Whether there was an overloaded function left to
    /// look at.
    fn request_bodiless_overloads(&mut self) -> bool {
        let waiting = std::mem::take(&mut self.waiting_overloads);
        let found = !waiting.is_empty();
        for (item, name, overloads) in waiting {
            let bodiless: Vec<_> = overloads
                .into_iter()
                .filter(|overload| {
                    let key = self.instance_key(item, overload);
                    key.and_then(|key| self.ctx.krate.instances.body(&key))
                        .is_none()
                })
                .collect();
            let requested = self.requests_of_calls(item, &name, &bodiless);
            self.waiting_instances.extend(requested);
        }
        found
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
        (item, implementation): (ItemId, &Function),
    ) {
        if Self::function_reads_arguments(function) {
            return;
        }
        let by_argument = self.params_read_untyped(function, implementation);
        if implementation.type_params.is_empty() && by_argument.is_empty() {
            return;
        }
        self.declare_instances_of(function, (item, implementation));
        let spelled = TypeNames::of_parameters(function);
        let return_only: Vec<Span> = function
            .type_parameters
            .iter()
            .flat_map(|declaration| &declaration.params)
            .filter(|param| !spelled.contains(param.name.name.as_str()))
            .map(|param| self.span(param.span.start, param.span.end))
            .collect();
        let types_its_calls = self.type_params_named_at_each_call(implementation, &return_only)
            && self.holds_its_types(implementation);
        let closer_results = match (self.may_answer_closer(function), types_its_calls) {
            (true, true) => CloserResults::Only,
            (true, false) => CloserResults::Some,
            (false, _) => CloserResults::None,
        };
        let mut read_by_key = Vec::new();
        if types_its_calls && closer_results == CloserResults::None && by_argument.is_empty() {
            read_by_key = self.type_params_read_by_key(function);
            if read_by_key.is_empty() {
                return;
            }
        }
        let mark = self.begin_try();
        let own = self.signature_of_lowered(function, implementation);
        self.end_try(mark, false);
        let Some(mut own) = own else {
            return;
        };
        own.keeps_arity = !Self::takes_instances(function);
        own.closer_results = closer_results;
        own.read_by_key = read_by_key;
        own.by_argument = by_argument;
        self.ctx.generic_signatures.insert(item, own.clone());
        let requested = self.requests_of_calls(item, name_text, &[own]);
        self.waiting_instances.extend(requested);
    }

    /// Whether a call of `function` may answer a closer type than the one its
    /// return is lowered to: part of it is only a type once its type parameters
    /// are (`Exclude<T, S>`, which is a `T` until then).
    fn may_answer_closer(&self, function: &oxc::ast::ast::Function<'_>) -> bool {
        use oxc::span::GetSpan as _;
        function.return_type.as_ref().is_some_and(|returned| {
            let span = returned.type_annotation.span();
            self.type_node_is_deferred(span.start, span.end)
        })
    }

    /// The signature `function`, lowered as `lowered`, declares. What it erases
    /// is recorded with the declaration.
    fn signature_of_lowered(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        lowered: &Function,
    ) -> Option<OverloadSignature> {
        let erasures = self.ctx.krate.erasures.len();
        let signature = self.overload_signature(function, Some(lowered));
        self.ctx.krate.erasures.truncate(erasures);
        signature.ok()
    }

    /// Tell the registry that `function`, lowered as `implementation`, the
    /// function `item`, can be lowered at other types.
    fn declare_instances_of(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        (item, implementation): (ItemId, &Function),
    ) {
        let named = TypeNames::of_body(function);
        let read: HashSet<Symbol> = function
            .type_parameters
            .iter()
            .flat_map(|declaration| &declaration.params)
            .filter(|param| named.contains(param.name.name.as_str()))
            .map(|param| self.intern_declared_type_param(param))
            .collect();
        self.own_generics.insert(item);
        self.ctx.krate.instances.declare(Declaration {
            item,
            binders: implementation
                .type_params
                .iter()
                .map(|param| Binder {
                    name: param.name,
                    is_read: read.contains(&param.name),
                })
                .collect(),
            signature: CallSignature {
                params: implementation.params.iter().map(|param| param.ty).collect(),
                rest: implementation.rest,
                required_params: implementation.required_params,
                return_ty: implementation.return_ty,
            },
        });
    }

    /// What asks for `item` as `signature` says; `None` when it can have no
    /// instance.
    ///
    /// One that keeps the declared arity takes `undefined` where the
    /// declaration does, but for the parameters it leaves the default of out.
    fn instance_key(&mut self, item: ItemId, signature: &OverloadSignature) -> Option<InstanceKey> {
        let mut params = signature.params.clone();
        if signature.keeps_arity {
            let declared = self.ctx.krate.instances.signature_of(item)?.params.clone();
            for (index, (slot, written)) in params.iter_mut().zip(declared).enumerate() {
                let types = &mut self.ctx.krate.types;
                if let Some(Type::Optional(_, absence)) = types.get(written).cloned()
                    && !signature.given.contains(&index)
                {
                    *slot = smelt_hir::type_normalize::optional_with(types, *slot, absence);
                }
            }
        }
        let asked = CallSignature {
            params,
            rest: signature.rest,
            required_params: signature.required_params,
            return_ty: signature.return_ty,
        };
        let krate = &self.ctx.krate;
        krate
            .instances
            .key(&krate.types, item, &signature.bindings, &asked)
    }

    /// Ask for the body of `item`, the function `function`, at `signature`,
    /// under `name`; `None` when it was asked for before.
    fn request_body(
        &mut self,
        item: ItemId,
        (function, name): (&str, String),
        signature: &OverloadSignature,
    ) -> Option<Requested> {
        let key = self.instance_key(item, signature)?;
        if self.ctx.krate.instances.find(&key).is_some() {
            return None;
        }
        let id = self.ctx.krate.request_instance(key, None);
        let body = RequestedBody {
            function: function.to_owned(),
            name,
            signature: signature.clone(),
            kept: None,
        };
        Some((id, body))
    }

    /// Ask for the body of `item` (`name_text`) at each signature the checker
    /// resolved a call of one of `signatures` to.
    fn requests_of_calls(
        &mut self,
        item: ItemId,
        name_text: &str,
        signatures: &[OverloadSignature],
    ) -> Vec<Requested> {
        let Some(facts) = self.ts_facts else {
            return Vec::new();
        };
        // Its bodies ask for what they have of this again.
        let mark = self.begin_try();
        let mut requested: Vec<Requested> = Vec::new();
        for declared in signatures {
            for (path, span, call) in facts.calls_of_overload(&declared.declared_at) {
                let instance = facts.instantiation(path, span.0, span.1);
                let Some(signature) = self.overload_at_call(declared, call, instance) else {
                    continue;
                };
                if !self.names_what_it_reads(&signature)
                    || self.may_read_a_missing_field(&signature, instance)
                {
                    continue;
                }
                let name = format!("{name_text}_at_{}", requested.len());
                requested.extend(self.request_body(item, (name_text, name), &signature));
            }
        }
        self.end_try(mark, false);
        requested
    }

    /// The body a call of `item` reaches: the one at the signature of the
    /// overload it resolves to, or at what the checker instantiated that (or
    /// the function's own signature) as there.
    pub(in crate::lowering) fn instance_called(
        &mut self,
        item: ItemId,
        overload: Option<&OverloadSignature>,
        call: oxc::span::Span,
    ) -> Option<ItemId> {
        let declared = overload
            .cloned()
            .or_else(|| self.ctx.generic_signatures.get(&item).cloned())?;
        let mark = self.begin_try();
        let body = self.instance_of_signature((item, declared), overload.is_none(), call);
        self.end_try(mark, body.is_some());
        body
    }

    /// [`Self::instance_called`] of `item` by the signature `declared`, which is an
    /// overload's or the function's own (`is_own`).
    fn instance_of_signature(
        &mut self,
        (item, declared): (ItemId, OverloadSignature),
        is_own: bool,
        call: oxc::span::Span,
    ) -> Option<ItemId> {
        let own = self.instance_key(item, &declared)?;
        if let Some(body) = self.instance_or_want(own, None) {
            return Some(body);
        }
        let facts = self.ts_facts?;
        let resolved = facts.overload_call(&self.path, call.start, call.end)?;
        let instance = facts.instantiation(&self.path, call.start, call.end);
        let mut signature = self.overload_at_call(&declared, resolved, instance)?;
        if !self.names_what_it_reads(&signature)
            || self.may_read_a_missing_field(&signature, instance)
        {
            return None;
        }
        // Called at its own type parameters, it is the declaration. One that
        // binds none is asked for at other types where a type parameter is its
        // bound (`words<S extends string>(text: S): Words<S>`), but for a
        // function whose own parameters name or erase one (`(T | string)[]`):
        // the call left it open. An overload has no body to be. Nor is a call the
        // declaration that gave a parameter without a type the type of its argument.
        let takes_argument_types = (declared.by_argument.iter())
            .any(|index| declared.params.get(*index) != signature.params.get(*index));
        let is_declaration = if takes_argument_types {
            false
        } else if signature.bindings.is_empty() {
            is_own
                && declared.params.iter().any(|ty| {
                    self.mentions_type_params(*ty, &declared.type_params)
                        || self.type_holds_erased_part(*ty)
                })
        } else {
            signature.bindings.iter().all(|(param, bound)| {
                matches!(self.ctx.krate.types.get(*bound), Some(Type::TypeParam { name }) if name == param)
            })
        };
        if is_declaration {
            return None;
        }
        signature.type_params = self.open_type_params(&signature, call);
        let key = self.instance_key(item, &signature)?;
        self.instance_or_want(key, Some(signature))
    }

    /// The type parameters of the calling function that `signature` mentions:
    /// `attempt(work)` in `defer<R>(work: () => Promise<R>)` calls `attempt` at
    /// `Promise<R>`, whose body is generic over `R`.
    fn open_type_params(
        &self,
        signature: &OverloadSignature,
        call: oxc::span::Span,
    ) -> Vec<TypeParamDef> {
        let bound = signature.bindings.iter().map(|(_, ty)| *ty);
        let mut pending: Vec<TypeId> = signature
            .params
            .iter()
            .copied()
            .chain([signature.return_ty])
            .chain(bound)
            .collect();
        pending.reverse();
        let mut open: Vec<TypeParamDef> = Vec::new();
        while let Some(ty) = pending.pop() {
            match self.ctx.krate.types.get(ty) {
                Some(&Type::TypeParam { name }) if open.iter().all(|found| found.name != name) => {
                    let constraint = self.types.param_constraint(name);
                    pending.extend(constraint);
                    open.push(TypeParamDef {
                        name,
                        constraint,
                        default: None,
                        span: self.span(call.start, call.end),
                        implicit_param: None,
                        callable_view: None,
                    });
                }
                Some(other) => pending.extend(other.children()),
                None => {}
            }
        }
        open
    }

    /// The body `key` reaches. One the body of an instance calls and that is
    /// not settled is noted, for that instance to wait for: `signature` says
    /// how to lower it where nothing asked for it before.
    fn instance_or_want(
        &mut self,
        key: InstanceKey,
        signature: Option<OverloadSignature>,
    ) -> Option<ItemId> {
        let instances = &self.ctx.krate.instances;
        let known = instances.find(&key).and_then(|id| instances.outcome(id));
        match known {
            Some(Outcome::Body(item)) => return Some(item),
            Some(Outcome::Unresolved(_)) => return None,
            Some(Outcome::Pending) => {}
            None if signature.is_none()
                || !key
                    .item()
                    .is_some_and(|item| self.own_generics.contains(&item)) =>
            {
                return None;
            }
            None => {}
        }
        if let Some(wants) = &mut self.instance_wants {
            wants.push((key, signature));
        }
        None
    }

    /// Lower the body of each instance asked for, and of those these ask for,
    /// until none is left. `functions` finds a function of this module by name.
    ///
    /// A body that calls an instance not settled yet waits for it. Those that
    /// wait for each other, as one that calls itself does, are lowered together
    /// ([`Self::lower_circle`]).
    pub(in crate::lowering) fn settle_instances<'p, 'a: 'p>(
        &mut self,
        functions: &dyn Fn(&str) -> Option<&'p oxc::ast::ast::Function<'a>>,
    ) {
        if self.waiting_instances.is_empty() && self.waiting_overloads.is_empty() {
            return;
        }
        loop {
            self.close_foreign_instances();
            if let Some(id) = self.ctx.krate.instances.next_ready(|_| true) {
                let outcome = match self.lower_waiting(id, functions) {
                    Attempt::Lowered(lowered) => {
                        let item = self.ctx.krate.push_item(Item::Function(*lowered));
                        self.overload_body_items.push(item);
                        Outcome::Body(item)
                    }
                    Attempt::Waits(wanted) => {
                        self.wait_for(id, wanted);
                        continue;
                    }
                    Attempt::DoesNotSettle => Outcome::Unresolved(Unresolved::DoesNotSettle),
                };
                self.ctx.krate.instances.settle(id, outcome);
            } else if !self.ctx.krate.instances.pending(|_| true).is_empty() {
                self.lower_circle(functions);
            } else if !self.request_bodiless_overloads() {
                break;
            }
        }
        self.waiting_instances.clear();
    }

    /// Settle what was asked for of another module's functions, which are
    /// lowered already.
    fn close_foreign_instances(&mut self) {
        let own = &self.own_generics;
        let foreign = self
            .ctx
            .krate
            .instances
            .pending(|key| !key.item().is_some_and(|item| own.contains(&item)));
        for id in foreign {
            let closed = Outcome::Unresolved(Unresolved::ModuleIsLowered);
            self.ctx.krate.instances.settle(id, closed);
        }
    }

    /// Lower the instance `id`, as it was asked for.
    fn lower_waiting<'p, 'a: 'p>(
        &mut self,
        id: InstanceId,
        functions: &dyn Fn(&str) -> Option<&'p oxc::ast::ast::Function<'a>>,
    ) -> Attempt {
        let requested = self
            .waiting_instances
            .get(&id)
            .cloned()
            .or_else(|| self.body_at_binding(id, functions));
        let Some((mut body, function)) =
            requested.and_then(|body| functions(&body.function).map(|function| (body, function)))
        else {
            return Attempt::DoesNotSettle;
        };
        let mark = self.begin_try();
        let lowered = self.lower_requested(function, &mut body);
        let attempt = match lowered {
            Some((early, wanted)) if !wanted.is_empty() => {
                self.take_back_body(early.body);
                Attempt::Waits(wanted)
            }
            Some((lowered, _)) if self.is_the_declaration(&body.function, &lowered) => {
                self.take_back_body(lowered.body);
                Attempt::DoesNotSettle
            }
            Some((lowered, _)) if self.settles(&lowered, body.kept) => {
                Attempt::Lowered(Box::new(lowered))
            }
            _ => Attempt::DoesNotSettle,
        };
        self.end_try(mark, matches!(attempt, Attempt::Lowered(_)));
        self.waiting_instances.insert(id, body);
        attempt
    }

    /// Whether `instance` is the declaration of `name` over again: it has the same
    /// signature, and that body erases nothing either.
    fn is_the_declaration(&self, name: &str, instance: &Function) -> bool {
        let declaration = self
            .items
            .get(name)
            .and_then(|id| self.ctx.krate.items.get(usize::try_from(id.0).ok()?));
        let Some(Item::Function(declared)) = declaration else {
            return false;
        };
        let slots = |function: &Function| -> Vec<TypeId> {
            function.params.iter().map(|param| param.ty).collect()
        };
        declared.return_ty == instance.return_ty
            && slots(declared) == slots(instance)
            && declared.body.is_some_and(|body| {
                !static_calls::body_mentions_erased(&self.ctx.krate, body, None)
            })
    }

    /// Lower the instances that wait for each other. Each has its item before
    /// any body is lowered, so a call among them reaches the body of its own
    /// signature; one that does not settle is taken back, and the others, which
    /// may have called it, are lowered again.
    fn lower_circle<'p, 'a: 'p>(
        &mut self,
        functions: &dyn Fn(&str) -> Option<&'p oxc::ast::ast::Function<'a>>,
    ) {
        let mut circle: Vec<(InstanceId, ItemId)> = Vec::new();
        let mut again = true;
        while std::mem::take(&mut again) {
            for id in self.ctx.krate.instances.pending(|_| true) {
                again = true;
                let outcome = self.declared_body(id, functions).map_or(
                    Outcome::Unresolved(Unresolved::DoesNotSettle),
                    |declared| {
                        let item = self.ctx.krate.push_item(Item::Function(declared));
                        circle.push((id, item));
                        Outcome::Body(item)
                    },
                );
                self.ctx.krate.instances.settle(id, outcome);
            }
            for (id, item) in std::mem::take(&mut circle) {
                let claimed = self.returned_by(id);
                let attempt = self.lower_waiting(id, functions);
                // Its calls were typed at what it claimed to return.
                again |= self.returned_by(id) != claimed;
                match attempt {
                    Attempt::Lowered(lowered) => {
                        self.put_function(item, *lowered);
                        circle.push((id, item));
                    }
                    // It calls one nothing asked for before, which joins them.
                    Attempt::Waits(wanted) => {
                        self.request_wanted(Some(id), wanted);
                        circle.push((id, item));
                        again = true;
                    }
                    Attempt::DoesNotSettle => {
                        self.take_back_function(item);
                        let dropped = Outcome::Unresolved(Unresolved::DoesNotSettle);
                        again |= self.ctx.krate.instances.settle(id, dropped);
                    }
                }
            }
        }
        self.overload_body_items
            .extend(circle.into_iter().map(|(_, item)| item));
    }

    /// What the instance `id` is lowered to return.
    fn returned_by(&self, id: InstanceId) -> Option<TypeId> {
        Some(self.waiting_instances.get(&id)?.signature.return_ty)
    }

    /// The function of the instance `id` as its calls see it: its signature,
    /// and the body it has before the instances it calls have theirs.
    fn declared_body<'p, 'a: 'p>(
        &mut self,
        id: InstanceId,
        functions: &dyn Fn(&str) -> Option<&'p oxc::ast::ast::Function<'a>>,
    ) -> Option<Function> {
        let body = self
            .waiting_instances
            .get(&id)
            .cloned()
            .or_else(|| self.body_at_binding(id, functions))?;
        let function = functions(&body.function)?;
        // It is lowered once more, as what it is.
        let mark = self.begin_try();
        let lowered = self.lower_instance(function, &body);
        self.end_try(mark, false);
        let (lowered, _) = lowered?;
        self.waiting_instances.insert(id, body);
        Some(lowered)
    }

    /// `body` lowered, at the return it keeps where its signature claims less
    /// ([`Self::return_it_keeps`]), and the instances it waits for.
    fn lower_requested(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        body: &mut RequestedBody,
    ) -> Option<(Function, Wanted)> {
        let lowered = self.lower_instance(function, body)?;
        // What it returns is known once those it calls are.
        if !lowered.1.is_empty() {
            return Some(lowered);
        }
        let Some(returned) = self.return_it_keeps(&lowered.0) else {
            return Some(lowered);
        };
        if self.is_claimed_closer(lowered.0.return_ty, lowered.0.body?) {
            self.take_back_body(lowered.0.body);
            return None;
        }
        self.take_back_body(lowered.0.body);
        if self.type_holds_erased_part(returned) {
            body.kept = Some(self.innermost_returns(body.signature.return_ty, returned));
        }
        body.signature.return_ty = returned;
        self.lower_instance(function, body)
    }

    /// Leave the instance `id` until those of `wanted` are settled.
    fn wait_for(&mut self, id: InstanceId, wanted: Wanted) {
        let wanted = self.request_wanted(Some(id), wanted);
        self.ctx.krate.instances.wait(id, wanted);
    }

    /// Ask for `wanted` on behalf of the instance `id`, or of a function that is
    /// none.
    fn request_wanted(&mut self, id: Option<InstanceId>, wanted: Wanted) -> Vec<InstanceId> {
        let mut requested = Vec::with_capacity(wanted.len());
        for (key, signature) in wanted {
            let Some(item) = key.item() else {
                continue;
            };
            let known = self.ctx.krate.instances.find(&key).is_some();
            let count = self.ctx.krate.instances.requests_of(item);
            let instance = self.ctx.krate.request_instance(key, id);
            let name = self
                .items
                .iter()
                .find(|(_, own)| **own == item)
                .map(|(name, _)| name.clone());
            if let (false, Some(signature), Some(function)) = (known, signature, name) {
                let body = RequestedBody {
                    name: format!("{function}_within_{count}"),
                    function,
                    signature,
                    kept: None,
                };
                self.waiting_instances.insert(instance, body);
            }
            requested.push(instance);
        }
        requested
    }

    /// Settle the instances that `function`, just lowered as the item `item`,
    /// calls, and lower it again where one of them has a body: its calls reach
    /// it, and what they give is typed.
    pub(in crate::lowering) fn settle_calls_of<'p, 'a: 'p>(
        &mut self,
        (function, item): (&oxc::ast::ast::Function<'_>, ItemId),
        functions: &dyn Fn(&str) -> Option<&'p oxc::ast::ast::Function<'a>>,
    ) -> Result<(), SmeltError> {
        let (mut wants, mut recorded) = std::mem::take(&mut self.unsettled_calls);
        let Some(name) = function.id.as_ref().map(|id| id.name.as_str()) else {
            return Ok(());
        };
        while !wants.is_empty() {
            let wanted = self.request_wanted(None, std::mem::take(&mut wants));
            self.settle_instances(functions);
            let instances = &self.ctx.krate.instances;
            let has_body =
                |id: &InstanceId| matches!(instances.outcome(*id), Some(Outcome::Body(_)));
            if !wanted.iter().any(has_body) {
                break;
            }
            // What the first body erased is not in the program.
            self.ctx.krate.erasures.drain(recorded.clone());
            self.take_back_function(item);
            let first = self.ctx.krate.erasures.len();
            let outer = self.instance_wants.replace(Vec::new());
            let lowered = self.lower_function_declaration(function, name, None);
            wants = std::mem::replace(&mut self.instance_wants, outer).unwrap_or_default();
            recorded = first..self.ctx.krate.erasures.len();
            self.put_function(item, lowered?.function);
        }
        Ok(())
    }

    /// How to lower `id`, an instance only a binding asks for.
    fn body_at_binding<'p, 'a: 'p>(
        &mut self,
        id: InstanceId,
        functions: &dyn Fn(&str) -> Option<&'p oxc::ast::ast::Function<'a>>,
    ) -> Option<RequestedBody> {
        let key = self.ctx.krate.instances.key_of(id)?.clone();
        let generic = key.item()?;
        let (name, function) = self
            .items
            .iter()
            .filter(|(_, item)| **item == generic)
            .find_map(|(name, _)| Some((name.clone(), functions(name)?)))?;
        let Item::Function(lowered) = self
            .ctx
            .krate
            .items
            .get(usize::try_from(generic.0).ok()?)?
            .clone()
        else {
            return None;
        };
        let mut signature = self.signature_of_lowered(function, &lowered)?;
        let substitution = key.binding().iter().copied().collect::<HashMap<_, _>>();
        signature.params = signature
            .params
            .iter()
            .map(|param| self.substitute_type_params(*param, &substitution))
            .collect();
        signature.return_ty = self.substitute_type_params(signature.return_ty, &substitution);
        signature.type_params = Vec::new();
        signature.keeps_arity = !Self::takes_instances(function);
        signature.bindings = key.binding().to_vec();
        Some(RequestedBody {
            name: format!(
                "{name}_bound_{}",
                self.ctx.krate.instances.requests_before(id)
            ),
            function: name,
            signature,
            kept: None,
        })
    }

    /// The implementation lowered as `body` says, with its
    /// statically settling calls rewritten (`smelt_hir::static_calls`), and
    /// the instances of generic functions its returned calls would reach had
    /// they existed; `None` when it does not lower there.
    fn lower_instance(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        body: &RequestedBody,
    ) -> Option<(Function, Wanted)> {
        let (name, signature) = (&body.name, &body.signature);
        let erasures = self.ctx.krate.erasures.len();
        let bodies = self.ctx.krate.bodies.len();
        self.push_instance_scope(function, signature);
        self.kept_return = body.kept;
        let outer = self.instance_wants.replace(Vec::new());
        self.lowered = LoweredBody::Instance;
        let lowered = self.lower_function_declaration(function, name, Some(signature));
        self.lowered = LoweredBody::Declaration;
        let mut wants = std::mem::replace(&mut self.instance_wants, outer).unwrap_or_default();
        self.kept_return = None;
        if let Ok(made) = &lowered {
            self.note_instance_texts(function, &made.function, bodies);
        }
        self.pop_instance_scope();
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
        wants.extend(wanted.into_iter().map(|key| (key, None)));
        Some((lowered, wants))
    }

    /// Put each type parameter `function` declares in scope as what
    /// `signature` binds it to, for its body to read; a carried array
    /// parameter (`ty/element_params.rs`) as the list of its bound element.
    /// Pop it with [`Self::pop_instance_scope`].
    fn push_instance_scope(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        signature: &OverloadSignature,
    ) {
        let mut scope = HashMap::new();
        let mut names = HashMap::new();
        for param in function
            .type_parameters
            .iter()
            .flat_map(|declared| &declared.params)
        {
            let name = self.intern_declared_type_param(param);
            names.insert(name, param.name.name.to_string());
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
        let accesses = signature.accesses.iter().filter_map(|own| {
            Some(NamedAccess {
                object: names.get(&own.object)?.clone(),
                key: names.get(&own.key)?.clone(),
                ty: own.ty,
            })
        });
        self.named_accesses = accesses.collect();
        self.key_parameters = self.keys_among_parameters(function);
        // The caller's own, which no name of the declaration means.
        for param in &signature.type_params {
            let ty = self
                .ctx
                .krate
                .types
                .intern(Type::TypeParam { name: param.name });
            scope.insert(format!("{} of the caller", param.name.0), ty);
        }
        self.types.push_param_types(scope);
        let open = signature.type_params.iter();
        self.types.push_param_constraints(
            open.filter_map(|param| Some((param.name, param.constraint?)))
                .collect(),
        );
    }

    /// Takes back what [`Self::push_instance_scope`] put in scope.
    fn pop_instance_scope(&mut self) {
        self.named_accesses.clear();
        self.key_parameters.clear();
        self.pop_type_parameter_scope();
    }

    /// The return `instance` keeps where the signature claims less than it
    /// returns: the union of both, when nothing returned is erased. `sum` of
    /// an empty `bigint[]` returns the number `0` behind a `bigint` claim, and
    /// a port says `bigint | number`.
    ///
    /// A generator and an async function keep their claim: what they return is
    /// not what a call gives.
    fn return_it_keeps(&mut self, instance: &Function) -> Option<TypeId> {
        let is_generator = matches!(
            self.ctx.krate.types.get(instance.return_ty),
            Some(Type::Generator { .. })
        );
        if is_generator || instance.is_async {
            return None;
        }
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
        if !breaks || self.produces_erased(claim, body) {
            return None;
        }
        Some(self.widened(claim, &produced))
    }

    /// Whether the signature says more of a value than `body` does: `claim` is
    /// one part of what the value's own type holds.
    ///
    /// `pick<T, K extends keyof T>(x: T, k: K): T[K]` answers `x[k]`, which is
    /// `number` at the call `pick(pair, 1)` and any item of the pair in the
    /// body. The body is no proof of the claim, and at the wider type the call
    /// would lose what the checker knows of it. What a call answers is no such
    /// read: its type is the return its callee keeps, so a `bigint` claimed
    /// over a call answering `bigint | number` is a claim the call breaks.
    fn is_claimed_closer(&mut self, claim: TypeId, body: BodyId) -> bool {
        let claimed = match self.ctx.krate.types.get(claim) {
            Some(Type::Function(claimed)) => Some(claimed.return_ty),
            _ => None,
        };
        static_calls::produced_values(&self.ctx.krate, body)
            .into_iter()
            .any(|expr| {
                let closure = self.expr_in(body, expr).and_then(|node| match &node.kind {
                    ExprKind::Closure(closure) => Some(closure.body),
                    _ => None,
                });
                if let (Some(claimed), Some(closure)) = (claimed, closure) {
                    return self.is_claimed_closer(claimed, closure);
                }
                if self
                    .expr_in(body, expr)
                    .is_some_and(|node| matches!(node.kind, ExprKind::Call { .. }))
                {
                    return false;
                }
                self.value_type(body, expr).is_some_and(|ty| {
                    self.type_accepts_all_of(ty, claim) && !self.type_accepts_all_of(claim, ty)
                })
            })
    }

    /// Whether `body`, claimed to return `claim`, produces an erased value
    /// other than one it caught ([`static_calls::erased_only_as_caught`]).
    fn produces_erased(&mut self, claim: TypeId, body: BodyId) -> bool {
        let claimed = match self.ctx.krate.types.get(claim) {
            Some(Type::Function(claimed)) => Some(claimed.return_ty),
            _ => None,
        };
        static_calls::produced_values(&self.ctx.krate, body)
            .into_iter()
            .any(|expr| {
                let closure = self.expr_in(body, expr).and_then(|node| match &node.kind {
                    ExprKind::Closure(closure) => Some(closure.body),
                    _ => None,
                });
                if let (Some(claimed), Some(closure)) = (claimed, closure) {
                    return self.produces_erased(claimed, closure);
                }
                let Some(ty) = self.value_type(body, expr) else {
                    return true;
                };
                self.holds_undeclared_part(ty)
                    || self.type_holds_erased_part(ty)
                        && !static_calls::erased_only_as_caught(&self.ctx.krate, body, expr)
            })
    }

    /// `claim` and `kept`, or what the functions they are return, however far.
    fn innermost_returns(&self, claim: TypeId, kept: TypeId) -> (TypeId, TypeId) {
        let mut returns = (claim, kept);
        while let (Some(Type::Function(claimed)), Some(Type::Function(widened))) = (
            self.ctx.krate.types.get(returns.0),
            self.ctx.krate.types.get(returns.1),
        ) {
            returns = (claimed.return_ty, widened.return_ty);
        }
        returns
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
        // An arm another holds all of says nothing (`[Error, undefined]` next
        // to `[unknown, undefined]`), nor does a claimed tuple where the body gives a
        // list of such items.
        let arms = match self.ctx.krate.types.get(claim) {
            Some(Type::Union(arms)) => arms.clone(),
            _ => vec![claim],
        };
        let arms: Vec<TypeId> = arms
            .into_iter()
            .filter(|arm| {
                !produced.iter().any(|ty| {
                    ty != arm
                        && (self.type_accepts_all_of(*ty, *arm) || self.lists_items_of(*ty, *arm))
                })
            })
            .chain(produced.iter().copied())
            .collect();
        self.union_of_member_types(&arms)
    }

    /// Whether `list` is a list whose items can be all those of the tuple `tuple`.
    fn lists_items_of(&self, list: TypeId, tuple: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        matches!((types.get(list), types.get(tuple)), (Some(Type::List(item)), Some(Type::Tuple(items)))
            if items.iter().all(|part| self.type_accepts_all_of(*item, *part)))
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
                    let held = self
                        .entry_that_may_miss(body, expr)
                        .or_else(|| self.value_type(body, expr))?;
                    Some((held, closure))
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

    /// The type of the lookup behind the value `expr` of `body`, one that a slot with
    /// no room for a missing entry converted
    /// ([`Self::absent_static_at_slot`]): `o[k]` of a dictionary, returned as a `T[K]`.
    fn entry_that_may_miss(&self, body: BodyId, expr: ExprId) -> Option<TypeId> {
        let value = self.expr_in(body, expr)?;
        let ExprKind::OptionalCoalesce { optional, fallback } = value.kind else {
            return None;
        };
        // A fallback the source writes has a place of its own.
        let is_conversion = self.expr_in(body, fallback)?.span == value.span;
        is_conversion
            .then(|| self.expr_in(body, optional).map(|read| read.ty))
            .flatten()
    }

    /// The type of each value `body`, the body of `function`, gives its caller,
    /// after the type the return of `function` claims for it: what it returns,
    /// what the promise of an async function settles with, and what a generator
    /// yields.
    fn given_types(&mut self, function: &Function, body: BodyId) -> Vec<(TypeId, TypeId)> {
        let returned = function.return_ty;
        if function.is_async
            && let Some(&Type::Future(settled)) = self.ctx.krate.types.get(returned)
        {
            let produced = self.produced_types(settled, body);
            return produced
                .into_iter()
                .map(|ty| match self.ctx.krate.types.get(ty) {
                    // A promise it returns is awaited.
                    Some(Type::Future(awaited)) => (settled, *awaited),
                    _ => (settled, ty),
                })
                .collect();
        }
        let Some(&Type::Generator {
            yield_ty,
            return_ty,
            ..
        }) = self.ctx.krate.types.get(returned)
        else {
            let produced = self.produced_types(returned, body);
            return produced.into_iter().map(|ty| (returned, ty)).collect();
        };
        let produced = self.produced_types(return_ty, body);
        let yielded = static_calls::yielded_values(&self.ctx.krate, body);
        let yielded: Vec<TypeId> = yielded
            .into_iter()
            .filter_map(|expr| self.value_type(body, expr))
            .collect();
        produced
            .into_iter()
            .map(|ty| (return_ty, ty))
            .chain(yielded.into_iter().map(|ty| (yield_ty, ty)))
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
    /// tuple literal, typed at the tuple it was asked for, or at a union of
    /// tuples, holds what its elements hold (`[0, left]` asked for as
    /// `[bigint, bigint]` holds a number first), and a promise what the
    /// closures it calls produce.
    fn value_type(&mut self, body: BodyId, expr: ExprId) -> Option<TypeId> {
        let node = self.expr_in(body, expr)?;
        let (ty, kind) = (node.ty, node.kind.clone());
        let is_union = matches!(self.ctx.krate.types.get(ty), Some(Type::Union(_)));
        let elements = match kind {
            ExprKind::TupleLit(elements) => elements,
            ExprKind::ListLit(elements) if is_union => elements,
            ExprKind::AsyncOp { .. } => {
                return Some(self.type_by_settled_values(body, expr).unwrap_or(ty));
            }
            _ => return Some(ty),
        };
        let held = elements
            .iter()
            .map(|element| self.value_type(body, *element))
            .collect::<Option<Vec<_>>>()?;
        Some(self.ctx.krate.types.intern(Type::Tuple(held)))
    }

    /// The type of the promise `expr` of `body` by the values it settles with
    /// ([`static_calls::settled_values`]).
    fn type_by_settled_values(&mut self, body: BodyId, expr: ExprId) -> Option<TypeId> {
        let krate = &self.ctx.krate;
        let lowered = krate.bodies.get(usize::try_from(body.0).ok()?)?;
        let values = static_calls::settled_values(krate, lowered, expr)?;
        let mut settled = Vec::with_capacity(values.len());
        for (part, value, _) in values {
            let ty = match part {
                Some(part) => self.value_type(part, value)?,
                None => match self.ctx.krate.types.get(self.expr_in(body, value)?.ty) {
                    Some(Type::Future(item)) => *item,
                    _ => return None,
                },
            };
            // A handler's own promise is awaited too.
            settled.push(match self.ctx.krate.types.get(ty) {
                Some(Type::Future(item)) => *item,
                _ => ty,
            });
        }
        let settled = self.union_of_member_types(&settled);
        Some(self.ctx.krate.types.intern(Type::Future(settled)))
    }

    /// Whether every value `body` stores into a local, an element or a field is
    /// one the place's type accepts. The signature is a claim about the body, as
    /// its return is: a `last: S | undefined` assigned an item of `T` nothing
    /// narrowed to `S` holds a `T` the instance at `S = string` would convert as
    /// if erased.
    fn stores_only_accepted(&mut self, body: BodyId) -> bool {
        self.stored_types(body)
            .into_iter()
            .all(|(slot, ty)| self.type_accepts_all_of(slot, ty))
    }

    /// The type of each place `body` stores a value into, and of the value.
    fn stored_types(&mut self, body: BodyId) -> Vec<(TypeId, TypeId)> {
        let index = usize::try_from(body.0).unwrap_or(usize::MAX);
        let Some(lowered) = self.ctx.krate.bodies.get(index) else {
            return Vec::new();
        };
        static_calls::stored_places(lowered)
            .into_iter()
            .filter_map(|(slot, value)| Some((slot, self.value_type(body, value)?)))
            .collect()
    }

    /// Whether every type assertion in `body` relates its operand's type and
    /// the asserted one, one accepting all of the other. An assertion is
    /// erased at run time: `Object.keys(obj) as K[]` still holds strings, and
    /// an instance at `K = number` would hold them as numbers. The definition
    /// erases `K`, so only the instance can assert disjoint types.
    fn asserts_only_related(&self, body: BodyId) -> bool {
        static_calls::assertions_of(&self.ctx.krate, body)
            .into_iter()
            .all(|(operand, asserted)| {
                self.type_accepts_all_of(asserted, operand)
                    || self.type_accepts_all_of(operand, asserted)
            })
    }

    /// Whether the generic `function` as lowered has the types its source
    /// states: nothing in its signature is erased, and it returns and stores no
    /// value of another type where it says a type parameter.
    ///
    /// `tryit<Return>(func: () => Return): Return extends Promise<any> ? ... :
    /// ...` does not, as its return is a type only at a binding, and neither
    /// does a `range<T = number>(..): T[]` that fills the list with numbers.
    fn holds_its_types(&mut self, function: &Function) -> bool {
        let slots = function.params.iter().map(|param| param.ty);
        let is_erased = slots.chain([function.return_ty]).any(|ty| {
            self.type_holds_erased_part(ty) || self.names_foreign_type_param(ty, function)
        });
        let Some(body) = function.body else {
            return !is_erased;
        };
        !is_erased
            && !self
                .given_types(function, body)
                .into_iter()
                .any(|(claim, ty)| self.puts_another_type_in_a_param(claim, ty))
            && !self
                .stored_types(body)
                .into_iter()
                .any(|(slot, ty)| self.puts_another_type_in_a_param(slot, ty))
    }

    /// Whether a value of type `held` in a place of type `slot` is of another
    /// type where the place says a type parameter: a `number` in a `T`. An
    /// absent value is not, which a narrowed local still has in its type.
    fn puts_another_type_in_a_param(&self, slot: TypeId, held: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        if slot == held || types.is_closed_recursion(slot) {
            return false;
        }
        match (types.get(slot), types.get(held)) {
            (_, Some(Type::None(_)) | None) | (None, _) => false,
            (_, Some(Type::Optional(present, _))) => {
                self.puts_another_type_in_a_param(slot, *present)
            }
            (Some(Type::Optional(present, _)), _) => {
                self.puts_another_type_in_a_param(*present, held)
            }
            (_, Some(Type::Union(arms))) => arms
                .iter()
                .any(|arm| self.puts_another_type_in_a_param(slot, *arm)),
            (Some(Type::Union(arms)), _) => arms
                .iter()
                .all(|arm| self.puts_another_type_in_a_param(*arm, held)),
            (Some(Type::TypeParam { .. }), _) => true,
            (Some(place), Some(value)) => {
                std::mem::discriminant(place) == std::mem::discriminant(value)
                    && place.children().count() == value.children().count()
                    && place
                        .children()
                        .zip(value.children())
                        .any(|(part, given)| self.puts_another_type_in_a_param(part, given))
            }
        }
    }

    /// Whether `instance` is kept: it holds no erased value, and it returns
    /// what its signature says. The body of one that is not is emptied.
    fn settles(&mut self, instance: &Function, caught: Option<(TypeId, TypeId)>) -> bool {
        let Some(id) = instance.body else {
            return false;
        };
        // The type of a return that holds what the body caught.
        let admitted = caught.map(|(_, kept)| kept);
        let slots = instance.params.iter().map(|param| param.ty);
        let erased = slots.chain([instance.return_ty]).any(|ty| {
            self.holds_erased_part_beside(ty, admitted)
                || self.names_foreign_type_param(ty, instance)
        }) || static_calls::body_mentions_erased(&self.ctx.krate, id, admitted);
        let kept = !erased
            && self
                .given_types(instance, id)
                .into_iter()
                .all(|(claim, ty)| self.type_accepts_all_of(claim, ty))
            && self.stores_only_accepted(id)
            && self.asserts_only_related(id)
            && !self.tests_a_missing_answer(id)
            && !puts_missing_element(&self.ctx.krate, id)
            && self.type_params_inferable_from_arguments(instance);
        if !kept {
            self.take_back_body(Some(id));
        }
        kept
    }

    /// Whether the source of `body` asks whether a call's answer is there where
    /// the answer may be a missing element and its type here cannot say so
    /// ([`asks_a_missing_answer`]).
    fn tests_a_missing_answer(&self, body: BodyId) -> bool {
        asks_a_missing_answer(&self.ctx.krate, body, |span, ty| {
            self.presence_tests
                .answers
                .get(&(span.start, span.end))
                .is_some_and(|test| self.test_needs_absence(ty, *test))
        })
    }

    /// Make `function` what the item `item` is, in place of the function it was.
    fn put_function(&mut self, item: ItemId, function: Function) {
        self.take_back_function(item);
        let index = usize::try_from(item.0).unwrap_or(usize::MAX);
        if let Some(slot) = self.ctx.krate.items.get_mut(index) {
            *slot = Item::Function(function);
        }
    }

    /// Take back the body of the function `item`
    /// ([`Self::take_back_body`]).
    fn take_back_function(&mut self, item: ItemId) {
        if let Item::Function(function) = self.item_ref(item) {
            self.take_back_body(function.body);
        }
    }

    /// Empty `body` and the closures it makes, and leave the functions lifted
    /// out of it without one, which nothing calls: every body of the crate is
    /// in the program, and a function without one is not.
    fn take_back_body(&mut self, body: Option<BodyId>) {
        let mut pending: Vec<BodyId> = body.into_iter().collect();
        while let Some(id) = pending.pop() {
            let index = usize::try_from(id.0).unwrap_or(usize::MAX);
            let Some(slot) = self.ctx.krate.bodies.get_mut(index) else {
                continue;
            };
            let Some(span) = slot.blocks.first().map(|block| block.span) else {
                continue;
            };
            let mut empty = smelt_hir::Body::new(None, span);
            empty.id = id;
            let taken = std::mem::replace(slot, empty);
            for expr in &taken.exprs {
                match &expr.kind {
                    ExprKind::Closure(closure) => pending.push(closure.body),
                    // Each lifted function is taken once: it may call itself.
                    ExprKind::Item(item, _) if self.lifted_functions.remove(item) => {
                        let at = usize::try_from(item.0).unwrap_or(usize::MAX);
                        if let Some(Item::Function(lifted)) = self.ctx.krate.items.get_mut(at) {
                            pending.extend(lifted.body.take());
                        }
                    }
                    _ => {}
                }
            }
        }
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
        self.holds_erased_part_beside(ty, None)
    }

    /// Whether `ty` holds a part that renders erased
    /// ([`Self::type_holds_erased_part`]) anywhere but in the type `admitted`.
    fn holds_erased_part_beside(&self, ty: TypeId, admitted: Option<TypeId>) -> bool {
        let is_admitted = |part| {
            admitted
                .is_some_and(|admitted| static_calls::is_part_of(&self.ctx.krate, part, admitted))
        };
        self.ctx.krate.types.search(ty, |part, kind| match kind {
            _ if is_admitted(part) => Step::Past,
            Type::Unknown | Type::Never => Step::Found,
            Type::Generator {
                yield_ty,
                return_ty,
                ..
            } => Step::Each(vec![*yield_ty, *return_ty]),
            _ => Step::found_or_into(self.is_undeclared(part)),
        })
    }

    /// Whether `ty` is a type name nothing in the program declares.
    pub(in crate::lowering) fn is_undeclared(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::Class { .. }))
            && self.stdlib_class_of_type(ty).is_none()
            && self.class_type_erases_to_unknown(ty)
    }

    /// Whether `ty` is or holds a type nothing in the program declares. What a
    /// body caught has no type to lose; this one had one, so a value of it is
    /// never excused as caught.
    fn holds_undeclared_part(&self, ty: TypeId) -> bool {
        self.ctx
            .krate
            .types
            .search(ty, |part, _| Step::found_or_into(self.is_undeclared(part)))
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
    /// A callback may be one that is left out (`keyOf?: (item: T) => K`), an
    /// element of a list or an arm of a union: the emitter stores it typed, and
    /// a call names the type an omitted one would have given. A type parameter
    /// met only in the returned function (`takeLast<T>(n): (data: T[]) => T[]`)
    /// is not inferable from the arguments, and the emitter erases one met in a
    /// callback below a record, so either body would be the implementation's
    /// erased computation over again (`smelt_codegen_rust::generic_lifting`).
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
            }) && function
                .params
                .iter()
                .all(|param| self.stores_its_callbacks(param.ty, name))
    }

    /// Whether every callback in a parameter of type `ty` that spells the type
    /// parameter `name` is stored typed whatever the body does: it is the
    /// parameter itself, or what an absence or a list holds. One beside other
    /// arms (`T | ((at: number) => T)`) is told from them by a test in the
    /// body, which often reads the erased value.
    fn stores_its_callbacks(&self, ty: TypeId, name: Symbol) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Function(_)) | None => true,
            Some(Type::Optional(held, _) | Type::List(held)) => {
                self.stores_its_callbacks(*held, name)
            }
            Some(_) => !self.type_param_below(ty, name, |part| matches!(part, Type::Function(_))),
        }
    }

    /// Whether a parameter of type `ty` is or holds a callback whose own
    /// parameter or return types hold the type parameter `name` in a value
    /// position.
    ///
    /// Not inside a union (`flatMap`'s `(item: T) => U | readonly U[]`): what
    /// a closure returns there is one arm or the other, which names no `U`
    /// for Rust, so the emitter erases it.
    fn type_param_inferable_from_callback(&self, ty: TypeId, name: Symbol) -> bool {
        let callback = match self.ctx.krate.types.get(ty) {
            Some(Type::Function(callback)) => callback,
            Some(Type::Optional(held, _) | Type::List(held)) => {
                return self.type_param_inferable_from_callback(*held, name);
            }
            _ => return false,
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
        self.ctx
            .krate
            .types
            .search(ty, |_, part| settles(part).map_or(Step::Into, Step::found))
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
    /// it is neither async nor a generator, and does not read `arguments`. A
    /// parameter the calls leave out is a local holding `undefined`, which its
    /// default then replaces.
    fn takes_instances(function: &oxc::ast::ast::Function<'_>) -> bool {
        let plain_rest =
            function.params.rest.as_ref().is_none_or(|rest| {
                matches!(rest.rest.argument, BindingPattern::BindingIdentifier(_))
            });
        !function.r#async
            && !function.generator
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
pub(in crate::lowering) fn module_function<'p, 'a>(
    program: &'p Program<'a>,
    name: &str,
) -> Option<&'p oxc::ast::ast::Function<'a>> {
    program
        .body
        .iter()
        .filter_map(|statement| match statement {
            Statement::FunctionDeclaration(function) => Some(&**function),
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declared::FunctionDeclaration(function) => Some(&**function),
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
struct TypeNames {
    /// The names found so far.
    names: HashSet<String>,
}

impl TypeNames {
    /// The names the body of `function` spells.
    fn of_body(function: &oxc::ast::ast::Function<'_>) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut collector = Self::default();
        if let Some(body) = &function.body {
            collector.visit_function_body(body);
        }
        collector.names
    }

    /// The names `function`'s `this` and parameter annotations spell.
    fn of_parameters(function: &oxc::ast::ast::Function<'_>) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut collector = Self::default();
        if let Some(this_param) = &function.this_param {
            collector.visit_ts_this_parameter(this_param);
        }
        collector.visit_formal_parameters(&function.params);
        collector.names
    }
}

impl<'a> oxc::ast_visit::Visit<'a> for TypeNames {
    fn visit_ts_type_reference(&mut self, it: &oxc::ast::ast::TSTypeReference<'a>) {
        if let oxc::ast::ast::TSTypeName::IdentifierReference(name) = &it.type_name {
            self.names.insert(name.name.to_string());
        }
        oxc::ast_visit::walk::walk_ts_type_reference(self, it);
    }
}
