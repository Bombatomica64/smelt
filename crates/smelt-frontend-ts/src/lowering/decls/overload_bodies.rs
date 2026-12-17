//! One body per overload: an overloaded function's implementation lowered at
//! each of its overload signatures (`docs/design/variadic-callable-generics.md`,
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
//! Lowered once, the implementation is what every call reaches, so its erased
//! argument list and erased return are every caller's. A team porting it by
//! hand writes one Rust function per overload instead, each typed as its
//! overload says. That is this rule: for each overload the implementation can
//! be lowered at, the frontend lowers the implementation's body a second time
//! into its own function item, with
//!
//! - each fixed parameter at the overload's type at the same position;
//! - a rest parameter at the TUPLE of the overload's remaining parameters,
//!   bound through `lowering::tuple_rest` (so `args.length` is the overload's
//!   arity and `args[1]` its second parameter), the fixed parameters named
//!   after the overload's own;
//! - the return at the overload's declared return. A body that produces a
//!   wider value (`unknown`) is converted at its `return` by the same adapter
//!   a call of the implementation converts its result with today.
//!
//! A call that selects the overload calls its body (`stdlib::item_call`). The
//! implementation item stays: a reference to the function as a VALUE has no
//! overload to select.
//!
//! # Requirements
//!
//! - **Behaviour.** The body is the implementation's own source; a call runs
//!   it on the same arguments. The parameters keep their positions, and the
//!   rest tuple holds exactly the arguments the call passed, because an
//!   overload with an optional or rest parameter is not lowered (its argument
//!   count is not fixed by the overload, so `args.length` would not be).
//! - **Types.** Each parameter and the return are the overload's, so nothing
//!   about them is erased that the overload states.
//!
//! An implementation qualifies when it is a plain synchronous function whose
//! parameters are identifiers without defaults (a default or a destructuring
//! pattern runs per call against the implementation's own types), that has no
//! type parameters of its own and does not read `arguments`, and whose
//! signature is WIDER than its overloads: some parameter or the return
//! contains an erased type. An implementation already typed as narrowly as its
//! overloads gains nothing from a second body.

use crate::OverloadSignature;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::BindingPattern;
use smelt_hir::{Function, Item};

impl ModuleBuilder<'_> {
    /// Lower the implementation `function` (`name_text`) once per overload it
    /// can be lowered at, and record each body on its overload signature (see
    /// the module docs).
    pub(in crate::lowering) fn lower_overload_bodies(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        implementation: &Function,
    ) {
        if crate::proto::with(|_| ()).is_some() {
            self.proto_lower_instantiations(function, name_text, implementation);
            return;
        }
        if !self.implementation_takes_overload_bodies(function, implementation) {
            return;
        }
        let Some(overloads) = self.functions.overloads(name_text).cloned() else {
            return;
        };
        let mut bodies = Vec::with_capacity(overloads.len());
        for (index, overload) in overloads.iter().enumerate() {
            let body = if overload_fits_implementation(overload, function) {
                self.lower_overload_body(function, name_text, overload, index)
            } else {
                None
            };
            bodies.push(body);
        }
        if bodies.iter().all(Option::is_none) {
            return;
        }
        let with_bodies = overloads
            .into_iter()
            .zip(&bodies)
            .map(|(mut overload, body)| {
                overload.body = *body;
                overload
            })
            .collect::<Vec<_>>();
        self.functions
            .set_overloads(name_text.to_owned(), with_bodies.clone());
        let key = self.export_key(name_text);
        self.ctx.overloads.write().insert(key, with_bodies);
    }

    /// PROTOTYPE: one body per instantiation the calls asked for.
    fn proto_lower_instantiations(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        implementation: &Function,
    ) {
        let decl = crate::proto::decl(self.file_id.0, implementation.name);
        let wanted = crate::proto::with(|state| {
            (state.pass > 1).then(|| state.requests.get(&decl).cloned()).flatten()
        }).flatten().unwrap_or_default();
        for (index, sig) in wanted.into_iter().enumerate() {
            let fixed = function.params.items.len();
            let count = sig.0.len();
            let simple = function.type_parameters.is_none() && !function.r#async && !function.generator
                && function.params.items.iter().all(|p| matches!(p.pattern, BindingPattern::BindingIdentifier(_)))
                && !Self::function_reads_arguments(function);
            let outcome = if !simple {
                Err("implementation shape".to_owned())
            } else if count < fixed || (count > fixed && function.params.rest.is_none()) {
                Err("argument count".to_owned())
            } else {
                let overload = OverloadSignature {
                    type_params: Vec::new(), params: sig.0.clone(), param_lengths: vec![None; count],
                    rest: None, min_rest: 0, required_params: None, return_ty: sig.1,
                    deferred_return: None, is_async: false, param_names: vec![None; count], body: None,
                };
                let erasures = self.ctx.krate.erasures.len();
                let lowered = self.lower_function_declaration(function, name_text, Some(&overload));
                let outcome = match lowered {
                    Err(error) => Err(format!("lower: {error:?}").chars().take(260).collect()),
                    Ok(lowered) => match self.settled_overload_body(lowered.function) {
                        None => Err("body erased".to_owned()),
                        Some(mut kept) => {
                            kept.name = self.intern_source_name(&format!("{name_text}_at_{index}"));
                            let item = self.ctx.krate.push_item(Item::Function(kept));
                            self.overload_body_items.push(item);
                            Ok(item)
                        }
                    },
                };
                self.ctx.krate.erasures.truncate(erasures);
                outcome
            };
            crate::proto::with(|state| { state.lowered += 1; state.bodies.insert((decl, sig), outcome); });
        }
    }

    /// Lower the body of overload number `index` into a new function item.
    ///
    /// `None` when the implementation does not lower at this overload's types:
    /// the overload's calls keep calling the implementation.
    fn lower_overload_body(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        overload: &OverloadSignature,
        index: usize,
    ) -> Option<smelt_hir::ItemId> {
        let erasures = self.ctx.krate.erasures.len();
        let lowered = self.lower_function_declaration(function, name_text, Some(overload));
        let kept = lowered
            .ok()
            .and_then(|lowered| self.settled_overload_body(lowered.function));
        // The body either holds no erased value (below) or is dropped, so
        // what lowering it recorded erased is not in the program.
        self.ctx.krate.erasures.truncate(erasures);
        let mut kept = kept?;
        kept.name = self.intern_source_name(&format!("{name_text}_overload_{index}"));
        let item = self.ctx.krate.push_item(Item::Function(kept));
        self.overload_body_items.push(item);
        Some(item)
    }

    /// `lowered`, an overload body, with its statically settling calls
    /// rewritten (`smelt_hir::static_calls`), when nothing in it is erased;
    /// otherwise `None`, and its body is emptied.
    ///
    /// An overload body that still holds an erased value is the
    /// implementation's erased computation over again: its calls would trade
    /// the erasure at each call site for the same erasure in a second copy of
    /// the implementation, and the module declaring it would be the less
    /// typed for it. A body that settles completely is what a hand port
    /// writes for the overload.
    fn settled_overload_body(&mut self, lowered: Function) -> Option<Function> {
        let body = lowered.body?;
        smelt_hir::static_calls::specialize_calls_in(
            &mut self.ctx.krate,
            body,
            lowered.return_ty,
            Some(self.file_id),
        );
        let erased = smelt_hir::static_calls::body_mentions_erased(&self.ctx.krate, body)
            || lowered
                .params
                .iter()
                .any(|param| self.type_holds_erased_part(param.ty))
            || self.type_holds_erased_part(lowered.return_ty)
            || !self.type_params_inferable_from_arguments(&lowered);
        if erased {
            let why = smelt_hir::static_calls::proto_why(&self.ctx.krate, body);
            let sig = lowered.params.iter().any(|p| self.type_holds_erased_part(p.ty)) || self.type_holds_erased_part(lowered.return_ty);
            let name = self.ctx.krate.symbols.get(lowered.name).unwrap_or("?").to_owned();
            crate::proto::with(|state| state.log.push(format!("ERASED\t{name}\t0\tsig={sig} {why:?}")));
            if let Some(slot) = usize::try_from(body.0)
                .ok()
                .and_then(|index| self.ctx.krate.bodies.get_mut(index))
            {
                let span = slot.blocks.first().map_or(lowered.span, |block| block.span);
                *slot = smelt_hir::Body::new(None, span);
                slot.id = body;
            }
            return None;
        }
        Some(lowered)
    }

    /// Whether `ty` is or holds a part that renders erased: `unknown`, or a
    /// type name nothing in the program declares (a type-level computation such
    /// as `Merge<T, Source>`, which keeps its name and has no Rust type).
    fn type_holds_erased_part(&self, ty: smelt_hir::TypeId) -> bool {
        match self.krate_type(ty) {
            Some(smelt_hir::Type::Unknown) | None => true,
            Some(smelt_hir::Type::Class { .. })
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
                    self.krate_type(param.ty).is_some_and(|ty| {
                        !matches!(ty, smelt_hir::Type::Function(_))
                            && ty
                                .children()
                                .any(|child| self.type_param_in_nested_callback(child, name))
                    })
                })
        })
    }

    /// Whether a parameter of type `ty` is a callback whose own parameter or
    /// return types hold the type parameter `name` in a value position.
    ///
    /// Not inside a union (`flatMap`'s `(item: T) => U | readonly U[]`): what
    /// a closure returns there is one arm or the other, which names no `U`
    /// for Rust, so the emitter erases it.
    fn type_param_inferable_from_callback(
        &self,
        ty: smelt_hir::TypeId,
        name: smelt_hir::Symbol,
    ) -> bool {
        let Some(smelt_hir::Type::Function(callback)) = self.krate_type(ty) else {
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
                    && !self.type_param_in_union(part, name)
            })
    }

    /// Whether `ty` holds a union that mentions the type parameter `name`.
    fn type_param_in_union(&self, ty: smelt_hir::TypeId, name: smelt_hir::Symbol) -> bool {
        match self.krate_type(ty) {
            Some(smelt_hir::Type::Union(_)) => self.mentions_type_param_named(ty, name),
            Some(other) => other
                .children()
                .any(|child| self.type_param_in_union(child, name)),
            None => false,
        }
    }

    /// The type behind `ty`.
    fn krate_type(&self, ty: smelt_hir::TypeId) -> Option<&smelt_hir::Type> {
        self.ctx.krate.types.get(ty)
    }

    /// Whether `ty` holds a function type that mentions the type parameter
    /// `name`: below a container, a callback Rust cannot name generically.
    fn type_param_in_nested_callback(
        &self,
        ty: smelt_hir::TypeId,
        name: smelt_hir::Symbol,
    ) -> bool {
        match self.krate_type(ty) {
            Some(smelt_hir::Type::Function(_)) => self.mentions_type_param_named(ty, name),
            Some(other) => other
                .children()
                .any(|child| self.type_param_in_nested_callback(child, name)),
            None => false,
        }
    }

    /// Whether `ty` mentions the type parameter `name` anywhere.
    fn mentions_type_param_named(&self, ty: smelt_hir::TypeId, name: smelt_hir::Symbol) -> bool {
        match self.krate_type(ty) {
            Some(smelt_hir::Type::TypeParam { name: found }) => *found == name,
            Some(other) => other
                .children()
                .any(|child| self.mentions_type_param_named(child, name)),
            None => false,
        }
    }

    /// Whether `ty` holds the type parameter `name` outside any function type.
    fn type_param_in_value_position(&self, ty: smelt_hir::TypeId, name: smelt_hir::Symbol) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(smelt_hir::Type::TypeParam { name: found }) => *found == name,
            Some(smelt_hir::Type::Function(_)) | None => false,
            Some(other) => other
                .children()
                .any(|child| self.type_param_in_value_position(child, name)),
        }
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
    fn erases_an_overload_type(&self, ty: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(smelt_hir::Type::List(item)) => self.type_contains_unknown(*item),
            _ => self.type_contains_unknown(ty),
        }
    }
}

/// Whether `overload` fixes every argument the implementation `function`
/// receives: no optional or rest parameter of its own, one parameter per fixed
/// implementation parameter, and any further ones only for an implementation
/// rest parameter to take.
fn overload_fits_implementation(
    overload: &OverloadSignature,
    function: &oxc::ast::ast::Function<'_>,
) -> bool {
    let fixed = function.params.items.len();
    overload.rest.is_none()
        && overload
            .required_params
            .is_none_or(|required| required == overload.params.len())
        && overload.deferred_return.is_none()
        && !overload.is_async
        && if function.params.rest.is_some() {
            overload.params.len() >= fixed
        } else {
            overload.params.len() == fixed
        }
}
