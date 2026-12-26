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
use oxc::ast::ast::{BindingPattern, Declaration as Declared, Program, Statement};
use smelt_hir::instances::{
    Binder, CallSignature, Declaration, InstanceId, InstanceKey, Outcome, Unresolved,
};
use smelt_hir::{
    BodyId, ExprId, ExprKind, Function, FunctionType, Item, ItemId, Span, Symbol, Type, TypeId,
    static_calls,
};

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
        let recursive = self.calls_itself(function, &overloads);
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
        self.lower_instances(function, requested, recursive);
        let bodiless: Vec<_> = overloads
            .into_iter()
            .filter(|overload| {
                let key = self.instance_key(item, overload);
                key.and_then(|key| self.ctx.krate.instances.body(&key))
                    .is_none()
            })
            .collect();
        let requested = self.requests_of_calls(item, name_text, &bodiless);
        self.lower_instances(function, requested, recursive);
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
        if std::env::var_os("SMELT_C_TRACE").is_some() {
            eprintln!(
                "CTRACE {name_text} params {} takes {} holds {}",
                implementation.type_params.len(),
                Self::takes_instances(function),
                self.holds_its_types(implementation)
            );
        }
        if implementation.type_params.is_empty()
            || function.r#async
            || Self::function_reads_arguments(function)
        {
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
        if self.type_params_named_at_each_call(implementation, &return_only)
            && self.holds_its_types(implementation)
        {
            return;
        }
        let Some(mut own) = self.signature_of_lowered(function, implementation) else {
            return;
        };
        own.keeps_arity = !Self::takes_instances(function);
        self.ctx.generic_signatures.insert(item, own.clone());
        let own = [own];
        let recursive = self.calls_itself(function, &own);
        let requested = self.requests_of_calls(item, name_text, &own);
        self.lower_instances(function, requested, recursive);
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
            for (index, (slot, declared)) in params.iter_mut().zip(declared).enumerate() {
                let types = &mut self.ctx.krate.types;
                if let Some(Type::Optional(_, absence)) = types.get(declared).cloned()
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
        let mut requested: Vec<Requested> = Vec::new();
        for declared in signatures {
            if std::env::var_os("SMELT_C_TRACE").is_some() {
                eprintln!(
                    "CTRACE {name_text} calls {} declared {:?}",
                    facts.calls_of_overload(&declared.declared_at).len(),
                    declared
                );
            }
            for (path, span, call) in facts.calls_of_overload(&declared.declared_at) {
                let instance = facts.instantiation(path, span.0, span.1);
                let Some(signature) = self.overload_at_call(declared, call, instance) else {
                    if std::env::var_os("SMELT_C_TRACE").is_some() {
                        eprintln!(
                            "CTRACE {name_text} no signature at {path} {span:?}: {:?} args {:?}",
                            call.signature, call.arguments
                        );
                    }
                    continue;
                };
                let name = format!("{name_text}_at_{}", requested.len());
                if std::env::var_os("SMELT_C_TRACE").is_some() {
                    eprintln!(
                        "CTRACE {name_text} key {:?} for {:?}",
                        self.instance_key(item, &signature),
                        signature
                    );
                }
                requested.extend(self.request_body(item, (name_text, name), &signature));
                if let Some(key) = self.instance_key(item, &signature) {
                    self.ctx.probe_sites.insert((path.to_owned(), span), key);
                }
            }
        }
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
        let own = self.instance_key(item, &declared)?;
        if let Some(body) = self.ctx.krate.instances.body(&own) {
            return Some(body);
        }
        let facts = self.ts_facts?;
        let resolved = facts.overload_call(&self.path, call.start, call.end)?;
        let instance = facts.instantiation(&self.path, call.start, call.end);
        let signature = self.overload_at_call(&declared, resolved, instance);
        let key = signature.and_then(|signature| self.instance_key(item, &signature));
        let old = self
            .ctx
            .probe_sites
            .get(&(self.path.clone(), (call.start, call.end)));
        if old != key.as_ref() {
            eprintln!(
                "KEYDIFF {} {:?} old {:?} new {:?}",
                self.path,
                call,
                old.map(|k| (k, self.ctx.krate.instances.body(k))),
                key
            );
        }
        self.ctx.krate.instances.body(&key?)
    }

    /// Lower the body of each instance of `requested`.
    ///
    /// A function that calls itself is lowered again once every body has an
    /// item, so a recursive call reaches the body of its own signature; and
    /// again whenever one is dropped, because the others may have called it.
    ///
    /// A body dropped because a call it returns would reach an instance of a
    /// generic function that is not lowered yet (`static_calls`, "return
    /// demand") waits for that instance ([`Self::lower_waiting_instances`]).
    fn lower_instances(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        requested: Vec<Requested>,
        recursive: bool,
    ) {
        let mut kept = Vec::new();
        for (id, mut body) in requested {
            let lowered = self.lower_requested(function, &mut body);
            let outcome = match lowered {
                Some((lowered, _)) if self.settles(&lowered, body.kept) || recursive => {
                    let item = self.ctx.krate.push_item(Item::Function(lowered));
                    kept.push((id, body, item));
                    Outcome::Body(item)
                }
                Some((_, wanted)) if !wanted.is_empty() => {
                    self.wait_for(id, body, wanted);
                    continue;
                }
                _ => Outcome::Unresolved(Unresolved::DoesNotSettle),
            };
            self.ctx.krate.instances.settle(id, outcome);
        }
        let mut again = recursive;
        while std::mem::take(&mut again) {
            for (id, body, item) in std::mem::take(&mut kept) {
                let lowered = self.lower_instance(function, &body);
                if let Some((lowered, _)) =
                    lowered.filter(|(lowered, _)| self.settles(lowered, body.kept))
                {
                    if let Some(slot) = self
                        .ctx
                        .krate
                        .items
                        .get_mut(usize::try_from(item.0).unwrap_or(usize::MAX))
                    {
                        *slot = Item::Function(lowered);
                    }
                    kept.push((id, body, item));
                } else {
                    let dropped = Outcome::Unresolved(Unresolved::DoesNotSettle);
                    again |= self.ctx.krate.instances.settle(id, dropped);
                }
            }
        }
        self.overload_body_items
            .extend(kept.into_iter().map(|(_, _, item)| item));
    }

    /// `body` lowered, at the return it keeps where its signature claims less
    /// ([`Self::return_it_keeps`]).
    fn lower_requested(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        body: &mut RequestedBody,
    ) -> Option<(Function, Vec<InstanceKey>)> {
        let lowered = self.lower_instance(function, body)?;
        let Some(returned) = self.return_it_keeps(&lowered.0) else {
            return Some(lowered);
        };
        if self.type_holds_erased_part(returned) {
            body.kept = Some(self.innermost_returns(body.signature.return_ty, returned));
        }
        body.signature.return_ty = returned;
        self.lower_instance(function, body)
    }

    /// Leave the instance `id`, lowered as `body`, until those of `wanted` are
    /// settled.
    fn wait_for(&mut self, id: InstanceId, body: RequestedBody, wanted: Vec<InstanceKey>) {
        let wanted: Vec<_> = wanted
            .into_iter()
            .map(|key| self.ctx.krate.request_instance(key, Some(id)))
            .collect();
        self.ctx.krate.instances.wait(id, wanted);
        self.waiting_instances.insert(id, body);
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
        // Another module's functions are lowered already.
        let own: HashSet<ItemId> = self.items.values().copied().collect();
        loop {
            let foreign = |key: &InstanceKey| !own.contains(&key.declaration());
            for id in self.ctx.krate.instances.pending(foreign) {
                let closed = Outcome::Unresolved(Unresolved::ModuleIsLowered);
                self.ctx.krate.instances.settle(id, closed);
            }
            let Some(id) = self.ctx.krate.instances.next_ready(|_| true) else {
                break;
            };
            let requested = self
                .waiting_instances
                .remove(&id)
                .or_else(|| self.body_at_binding(program, id));
            let function = requested
                .as_ref()
                .and_then(|body| module_function(program, &body.function));
            match (requested, function) {
                (Some(body), Some(function)) => {
                    self.lower_instances(function, vec![(id, body)], false);
                }
                _ => {
                    let dropped = Outcome::Unresolved(Unresolved::DoesNotSettle);
                    self.ctx.krate.instances.settle(id, dropped);
                }
            }
        }
        // Those left wait for each other.
        for id in self.ctx.krate.instances.pending(|_| true) {
            let dropped = Outcome::Unresolved(Unresolved::DoesNotSettle);
            self.ctx.krate.instances.settle(id, dropped);
        }
        self.waiting_instances.clear();
    }

    /// How to lower `id`, an instance only a binding asks for.
    fn body_at_binding(&mut self, program: &Program<'_>, id: InstanceId) -> Option<RequestedBody> {
        let key = self.ctx.krate.instances.key_of(id)?.clone();
        let generic = key.declaration();
        let (name, function) = self
            .items
            .iter()
            .filter(|(_, item)| **item == generic)
            .find_map(|(name, _)| Some((name.clone(), module_function(program, name)?)))?;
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
        let instances = &self.ctx.krate.instances;
        let count = instances
            .bodies_of(generic)
            .filter(|(known, _)| known.is_as_declared())
            .count();
        Some(RequestedBody {
            name: format!("{name}_bound_{count}"),
            function: name,
            signature,
            kept: None,
        })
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

    /// The implementation lowered as `body` says, with its
    /// statically settling calls rewritten (`smelt_hir::static_calls`), and
    /// the instances of generic functions its returned calls would reach had
    /// they existed; `None` when it does not lower there.
    fn lower_instance(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        body: &RequestedBody,
    ) -> Option<(Function, Vec<InstanceKey>)> {
        let (name, signature) = (&body.name, &body.signature);
        let erasures = self.ctx.krate.erasures.len();
        self.push_instance_scope(function, signature);
        self.kept_return = body.kept;
        let lowered = self.lower_function_declaration(function, name, Some(signature));
        self.kept_return = None;
        self.pop_type_parameter_scope();
        // A kept body holds no erased value, so what lowering it recorded
        // erased is not in the program.
        self.ctx.krate.erasures.truncate(erasures);
        if let Err(error) = &lowered
            && std::env::var_os("SMELT_C_TRACE").is_some()
        {
            eprintln!("CTRACE {name} does not lower: {error:?}");
        }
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
        if matches!(
            self.ctx.krate.types.get(instance.return_ty),
            Some(Type::Generator { .. })
        ) {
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
        if std::env::var_os("SMELT_C_TRACE").is_some() {
            let w = self.widened(claim, &produced);
            eprintln!(
                "CTRACE keeps claim {claim:?} {} produced {:?} -> {w:?} {}",
                self.c_trace(claim),
                produced
                    .iter()
                    .map(|t| self.c_trace(*t))
                    .collect::<Vec<_>>(),
                self.c_trace(w)
            );
        }
        Some(self.widened(claim, &produced))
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
                self.value_type(body, expr)
                    .is_none_or(|ty| self.type_holds_erased_part(ty))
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
        // to `[unknown, undefined]`).
        let arms = match self.ctx.krate.types.get(claim) {
            Some(Type::Union(arms)) => arms.clone(),
            _ => vec![claim],
        };
        let arms: Vec<TypeId> = arms
            .into_iter()
            .filter(|arm| {
                !produced
                    .iter()
                    .any(|ty| ty != arm && self.type_accepts_all_of(*ty, *arm))
            })
            .chain(produced.iter().copied())
            .collect();
        self.union_of_member_types(&arms)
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

    /// The type of each value `body` gives its caller, after the type the
    /// return `returned` claims for it: what it returns, and what a generator
    /// yields.
    fn given_types(&mut self, returned: TypeId, body: BodyId) -> Vec<(TypeId, TypeId)> {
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
    /// `[bigint, bigint]` holds a number first).
    fn value_type(&mut self, body: BodyId, expr: ExprId) -> Option<TypeId> {
        let node = self.expr_in(body, expr)?;
        let (ty, kind) = (node.ty, node.kind.clone());
        let is_union = matches!(self.ctx.krate.types.get(ty), Some(Type::Union(_)));
        let elements = match kind {
            ExprKind::TupleLit(elements) => elements,
            ExprKind::ListLit(elements) if is_union => elements,
            _ => return Some(ty),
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
        self.stored_types(body)
            .into_iter()
            .all(|(slot, ty)| self.type_accepts_all_of(slot, ty))
    }

    /// The type of each local `body` stores a value into, and of the value.
    fn stored_types(&mut self, body: BodyId) -> Vec<(TypeId, TypeId)> {
        let index = usize::try_from(body.0).unwrap_or(usize::MAX);
        let Some(lowered) = self.ctx.krate.bodies.get(index) else {
            return Vec::new();
        };
        let stored = static_calls::stored_values(lowered);
        let slots: Vec<TypeId> = lowered.locals.iter().map(|local| local.ty).collect();
        stored
            .into_iter()
            .filter_map(|(local, value)| {
                let slot = *slots.get(usize::try_from(local.0).ok()?)?;
                Some((slot, self.value_type(body, value)?))
            })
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
                .given_types(function.return_ty, body)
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
        if slot == held {
            return false;
        }
        let types = &self.ctx.krate.types;
        match (types.get(slot), types.get(held)) {
            (_, Some(Type::None(_))) | (None, _) | (_, None) => false,
            (_, Some(Type::Optional(held, _))) => self.puts_another_type_in_a_param(slot, *held),
            (Some(Type::Optional(slot, _)), _) => self.puts_another_type_in_a_param(*slot, held),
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
                        .any(|(slot, held)| self.puts_another_type_in_a_param(slot, held))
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
                .given_types(instance.return_ty, id)
                .into_iter()
                .all(|(claim, ty)| self.type_accepts_all_of(claim, ty))
            && self.stores_only_accepted(id)
            && self.asserts_only_related(id)
            && self.type_params_inferable_from_arguments(instance);
        if !kept && std::env::var_os("SMELT_C_TRACE").is_some() {
            let produced = self.produced_types(instance.return_ty, id);
            let stores = self.stores_only_accepted(id);
            let mut ids = vec![id];
            while let Some(id) = ids.pop() {
                let body = self.ctx.krate.bodies[id.0 as usize].clone();
                for (i, local) in body.locals.iter().enumerate() {
                    if self.type_holds_erased_part(local.ty) {
                        eprintln!(
                            "  B{} local {i} {:?} {}",
                            id.0,
                            self.ctx
                                .krate
                                .symbols
                                .source(local.name.unwrap_or(instance.name)),
                            self.c_trace(local.ty)
                        );
                    }
                }
                for (i, e) in body.exprs.iter().enumerate() {
                    if let ExprKind::Closure(c) = &e.kind {
                        ids.push(c.body);
                    }
                    if self.type_holds_erased_part(e.ty) {
                        eprintln!("  B{} #{i} {} : {:?}", id.0, self.c_trace(e.ty), e.kind);
                    }
                }
                eprintln!(
                    "  B{} blocks {:?} stmts {:?}",
                    id.0, body.blocks, body.stmts
                );
            }
            eprintln!(
                "CTRACE dropped {:?} erased {erased} body-erased {} stores {} asserts {} inferable {}\n  return {}\n  produced {:?}\n  params {:?}",
                self.ctx.krate.symbols.source(instance.name),
                static_calls::body_mentions_erased(&self.ctx.krate, id, admitted),
                stores,
                self.asserts_only_related(id),
                self.type_params_inferable_from_arguments(instance),
                self.c_trace(instance.return_ty),
                produced
                    .iter()
                    .map(|ty| self.c_trace(*ty))
                    .collect::<Vec<_>>(),
                instance
                    .params
                    .iter()
                    .map(|p| self.c_trace(p.ty))
                    .collect::<Vec<_>>(),
            );
        }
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

    /// TEMPORARY.
    fn c_trace(&self, ty: TypeId) -> String {
        match self.ctx.krate.types.get(ty) {
            Some(part) => {
                let kids: Vec<_> = part.children().map(|c| self.c_trace(c)).collect();
                let head: String = format!("{part:?}")
                    .chars()
                    .take_while(|c| c.is_alphanumeric())
                    .collect();
                format!("{head}<{}>", kids.join(", "))
            }
            None => "?".into(),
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
        if Some(ty) == admitted {
            return false;
        }
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown | Type::Never) | None => true,
            // What `next(..)` is given, the caller has typed.
            Some(Type::Generator {
                yield_ty,
                return_ty,
                ..
            }) => [*yield_ty, *return_ty]
                .into_iter()
                .any(|part| self.holds_erased_part_beside(part, admitted)),
            Some(Type::Class { .. })
                if self.stdlib_class_of_type(ty).is_none()
                    && self.class_type_erases_to_unknown(ty) =>
            {
                true
            }
            Some(other) => other
                .children()
                .any(|child| self.holds_erased_part_beside(child, admitted)),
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
