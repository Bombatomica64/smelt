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

use super::functions::LoweredDeclaration;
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
        let LoweredDeclaration {
            function: mut lowered,
            ..
        } = self
            .lower_function_declaration(function, name_text, Some(overload))
            .ok()?;
        lowered.name = self.intern_source_name(&format!("{name_text}_overload_{index}"));
        let item = self.ctx.krate.push_item(Item::Function(lowered));
        self.overload_body_items.push(item);
        Some(item)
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
        let plain_rest = function.params.rest.as_ref().is_none_or(|rest| {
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
        && overload.required_params.is_none_or(|required| required == overload.params.len())
        && overload.deferred_return.is_none()
        && !overload.is_async
        && if function.params.rest.is_some() {
            overload.params.len() >= fixed
        } else {
            overload.params.len() == fixed
        }
}
