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
//! - **Types.** Nothing in a kept body is erased. One that still holds an erased
//!   value is the implementation over again, and is dropped.

use crate::OverloadSignature;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::BindingPattern;
use smelt_hir::{
    BodyId, ExprId, ExprKind, Function, FunctionType, Item, ItemId, Symbol, Type, TypeId,
    static_calls,
};
use smelt_ts_model::SpanKey;

/// What an instantiated body answers.
enum Answers {
    /// Every call of overload number `0`, at the overload's own signature.
    Overload(usize),
    /// These calls (path and span), at the signature the checker gave them.
    Calls(Vec<(String, SpanKey)>),
}

impl ModuleBuilder<'_> {
    /// Instantiate the implementation `function` (`name_text`) at its overloads
    /// and its calls (see the module docs).
    pub(in crate::lowering) fn lower_overload_bodies(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        implementation: &Function,
    ) {
        let overloads = self.functions.overloads(name_text).cloned();
        let Some(overloads) = overloads.filter(|list| !list.is_empty()) else {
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
        self.lower_instances(function, name_text, own);
        let Some(facts) = self.ts_facts else {
            return;
        };
        let mut wanted: Vec<(OverloadSignature, Vec<(String, SpanKey)>)> = Vec::new();
        for overload in self
            .functions
            .overloads(name_text)
            .cloned()
            .unwrap_or_default()
        {
            if overload.body.is_some() {
                continue;
            }
            for (path, span, call) in facts.calls_of_overload(&overload.declared_at) {
                let Some(signature) = self.overload_at_call(&overload, call) else {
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
        let wanted = wanted
            .into_iter()
            .map(|(signature, sites)| (signature, Answers::Calls(sites)))
            .collect();
        self.lower_instances(function, name_text, wanted);
    }

    /// Lower one body per signature of `wanted` and have it answer its calls.
    ///
    /// A function that calls itself is lowered again once every body has an
    /// item, so a recursive call reaches the body of its own signature; and
    /// again whenever one is dropped, because the others may have called it.
    fn lower_instances(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        wanted: Vec<(OverloadSignature, Answers)>,
    ) {
        let recursive = self.calls_itself(function, name_text);
        let mut kept = Vec::new();
        for (index, (mut signature, answers)) in wanted.into_iter().enumerate() {
            let name = match &answers {
                Answers::Overload(overload) => format!("{name_text}_overload_{overload}"),
                Answers::Calls(_) => format!("{name_text}_at_{index}"),
            };
            let Some(mut lowered) = self.lower_instance(function, &name, &signature) else {
                continue;
            };
            if let Some(returned) = self.return_it_keeps(&lowered) {
                signature.return_ty = returned;
                let Some(widened) = self.lower_instance(function, &name, &signature) else {
                    continue;
                };
                lowered = widened;
            }
            if self.settles(&lowered) || recursive {
                let item = self.ctx.krate.push_item(Item::Function(lowered));
                self.answer(name_text, &answers, Some(item));
                kept.push((name, signature, answers, item));
            }
        }
        let mut again = recursive;
        while std::mem::take(&mut again) {
            for (name, signature, answers, item) in std::mem::take(&mut kept) {
                let lowered = self.lower_instance(function, &name, &signature);
                if let Some(lowered) = lowered.filter(|lowered| self.settles(lowered)) {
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

    /// Whether the body of `function` calls one of its own overloads.
    fn calls_itself(&self, function: &oxc::ast::ast::Function<'_>, name_text: &str) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let overloads = self.functions.overloads(name_text).into_iter().flatten();
        overloads
            .flat_map(|overload| facts.calls_of_overload(&overload.declared_at))
            .any(|(path, (start, end), _)| {
                path == self.path && function.span.start <= start && end <= function.span.end
            })
    }

    /// The implementation lowered at `signature` under `name`, with its
    /// statically settling calls rewritten (`smelt_hir::static_calls`); `None`
    /// when it does not lower there.
    fn lower_instance(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name: &str,
        signature: &OverloadSignature,
    ) -> Option<Function> {
        let erasures = self.ctx.krate.erasures.len();
        let lowered = self.lower_function_declaration(function, name, Some(signature));
        // A kept body holds no erased value, so what lowering it recorded
        // erased is not in the program.
        self.ctx.krate.erasures.truncate(erasures);
        let lowered = lowered.ok()?.function;
        static_calls::specialize_calls_in(
            &mut self.ctx.krate,
            lowered.body?,
            lowered.return_ty,
            Some(self.file_id),
        );
        Some(lowered)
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
        function.type_params.iter().all(|type_param| {
            let name = type_param.name;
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
        let plain_params = function.params.items.iter().all(|param| {
            matches!(param.pattern, BindingPattern::BindingIdentifier(_))
                && param.initializer.is_none()
                && !param.optional
        });
        let plain_rest =
            function.params.rest.as_ref().is_none_or(|rest| {
                matches!(rest.rest.argument, BindingPattern::BindingIdentifier(_))
            });
        let wider = implementation
            .params
            .iter()
            .map(|param| param.ty)
            .chain(std::iter::once(implementation.return_ty))
            .any(|ty| self.erases_an_overload_type(ty));
        !function.r#async
            && !function.generator
            && function.type_parameters.is_none()
            && plain_params
            && plain_rest
            && wider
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
