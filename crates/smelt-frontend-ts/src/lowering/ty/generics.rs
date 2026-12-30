//! Generic type-parameter scope management and type-argument substitution.
//!
//! Handles pushing/popping type-parameter scopes, resolving parameters and
//! their constraints, building substitution maps, and applying substitutions
//! through HIR types, interface fields, and method signatures.

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{Declaration, Program, Statement};

use crate::SmeltError;
use crate::lowering::DeclaredParams;
use crate::lowering::ModuleBuilder;
use crate::lowering::erasure::NotNewErasure;
use crate::lowering::ty::callable_params::CallableParts;
use crate::lowering::ty::element_params::RecordMembers;
use smelt_hir::{ErasureReason, Field, FunctionType, MethodSig, Span, Type, TypeParamDef};

/// How a generic declaration's parameters are read, beyond the plain
/// reading of each as a type parameter (see
/// [`ModuleBuilder::push_type_parameter_scope_carrying`]).
#[derive(Default)]
pub(in crate::lowering) struct ScopeReadings {
    /// Array-bounded parameters carried as their element, with a concrete
    /// element bound when they have one (`ty/element_params.rs`).
    pub(in crate::lowering) element_carried: HashMap<String, Option<smelt_hir::TypeId>>,
    /// Parameters read as a primitive type (`ty/primitive_params.rs`).
    pub(in crate::lowering) primitive: HashMap<String, smelt_hir::TypeId>,
    /// Parameters standing for a whole argument list, declaring no bound.
    pub(in crate::lowering) argument_lists: HashSet<String>,
    /// Callable-bounded parameters read as their function type
    /// (`ty/callable_params.rs`).
    pub(in crate::lowering) callables: HashSet<String>,
}

impl ModuleBuilder<'_> {
    /// Lower a TypeScript type parameter declaration and push its symbols as an active scope.
    pub(in crate::lowering) fn push_type_parameter_scope(
        &mut self,
        params: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
    ) -> Result<Vec<TypeParamDef>, SmeltError> {
        self.push_type_parameter_scope_carrying(params, &ScopeReadings::default())
    }

    /// [`Self::push_type_parameter_scope`] where each parameter named in
    /// `element_carried` stands for a list: its name resolves to `List(T)`, or
    /// to `List(bound)` when the map gives it a concrete element bound, and
    /// its lowered constraint and default are the element types of the
    /// declared ones (see `ty/element_params.rs`). Each parameter named in
    /// `primitive` resolves to the primitive type given there (see
    /// `ty/primitive_params.rs`). Each parameter named in `argument_lists`
    /// stands for a whole argument list and declares no bound: its erased
    /// array bound is what every argument tuple satisfies, so nothing of it
    /// is lowered (`docs/design/variadic-callable-generics.md`, Rule A).
    pub(in crate::lowering) fn push_type_parameter_scope_carrying(
        &mut self,
        params: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
        readings: &ScopeReadings,
    ) -> Result<Vec<TypeParamDef>, SmeltError> {
        let ScopeReadings {
            element_carried,
            primitive,
            argument_lists,
            callables,
        } = readings;
        let Some(params) = params else {
            self.types.push_param_types(HashMap::new());
            self.types.push_param_constraints(HashMap::new());
            return Ok(Vec::new());
        };

        let mut scope = HashMap::new();
        for param in &params.params {
            let name = self.intern_declared_type_param(param);
            let mut ty = self.ctx.krate.types.intern(Type::TypeParam { name });
            if let Some(bound) = element_carried.get(param.name.name.as_str()) {
                ty = self.ctx.krate.types.intern(Type::List(bound.unwrap_or(ty)));
            }
            if let Some(bound) = primitive.get(param.name.name.as_str()) {
                ty = *bound;
            }
            let span = self.span(param.span.start, param.span.end);
            if self.ctx.endless_params.is_declared_at(span) {
                ty = self.erase_at(ErasureReason::EndlessInstances, span, &param.name.name);
            }
            scope.insert(param.name.name.to_string(), ty);
        }
        // The parts of each callable view are in scope under keys no source
        // reference spells, so the view's types count as this declaration's.
        let mut parts = HashMap::new();
        for param in &params.params {
            let spelling = param.name.name.as_str();
            if !callables.contains(spelling) {
                continue;
            }
            let declared = self.callable_parts(param);
            for (suffix, part) in [("args", declared.arguments), ("ret", declared.returned)] {
                let ty = self.ctx.krate.types.intern(Type::TypeParam { name: part });
                scope.insert(Self::callable_part_scope_key(spelling, suffix), ty);
            }
            parts.insert(spelling.to_owned(), declared);
        }
        self.types.push_param_types(scope);

        // The names are in scope while the constraints and defaults lower, so
        // one may mention a sibling (`<T, K extends keyof T>`). A failure
        // there must not leave the name scope pushed without its constraint
        // scope: the push is all-or-nothing.
        let mut lowered = Vec::new();
        let mut constraints = HashMap::new();
        let mut lower_bounds = || -> Result<(), SmeltError> {
            for param in &params.params {
                let name = self.intern_declared_type_param(param);
                if argument_lists.contains(param.name.name.as_str()) {
                    lowered.push(TypeParamDef {
                        name,
                        constraint: None,
                        default: None,
                        span: self.span(param.span.start, param.span.end),
                        implicit_param: None,
                        callable_view: None,
                    });
                    continue;
                }
                let constraint = param
                    .constraint
                    .as_ref()
                    .map(|constraint| self.ts_type_to_hir(constraint))
                    .transpose()?;
                let carried = element_carried.contains_key(param.name.name.as_str());
                let constraint = constraint
                    .map(|ty| self.carried_element_or_self(ty, carried))
                    .filter(|ty| {
                        !carried || !matches!(self.ctx.krate.types.get(*ty), Some(Type::Unknown))
                    });
                let view = parts.get(param.name.name.as_str()).and_then(|declared| {
                    let bound = constraint?;
                    let (view, uses_return) = self.callable_view(bound, *declared)?;
                    let mut view_parts = vec![declared.arguments];
                    if uses_return {
                        view_parts.push(declared.returned);
                    }
                    self.ctx
                        .callable_view_type_params
                        .insert(name, (bound, view_parts));
                    Some((view, uses_return, *declared))
                });
                if let Some(constraint) = constraint {
                    constraints.insert(name, view.map_or(constraint, |(view, ..)| view));
                }
                let default = param
                    .default
                    .as_ref()
                    .map(|default| self.ts_type_to_hir(default))
                    .transpose()?
                    .map(|ty| self.carried_element_or_self(ty, carried));
                let span = self.span(param.span.start, param.span.end);
                lowered.push(TypeParamDef {
                    name,
                    constraint,
                    default,
                    span,
                    implicit_param: None,
                    callable_view: view.map(|(view, ..)| view),
                });
                if let Some((_, uses_return, declared)) = view {
                    self.ctx
                        .argument_list_type_params
                        .insert(declared.arguments);
                    let declare = |part| TypeParamDef {
                        name: part,
                        constraint: None,
                        default: None,
                        span,
                        implicit_param: None,
                        callable_view: None,
                    };
                    lowered.push(declare(declared.arguments));
                    if uses_return {
                        lowered.push(declare(declared.returned));
                    }
                }
            }
            Ok(())
        };
        let bounds = lower_bounds();
        self.types.push_param_constraints(constraints);
        if let Err(error) = bounds {
            self.types.pop_param_scope();
            return Err(error);
        }
        Ok(lowered)
    }

    /// Run `lower` inside the type-parameter scope of `params`, popping it on
    /// EVERY exit path, an early `return Err(..)` or `?` inside `lower`
    /// included.
    ///
    /// This is the scoped form of [`Self::push_type_parameter_scope`] /
    /// [`Self::pop_type_parameter_scope`], in the same shape as
    /// `with_fn_ctx`: a scope left pushed by a failed declaration would
    /// otherwise stay active for every item lowered after it, so a later
    /// reference to a type with the same name as one of its parameters
    /// resolved to that stale parameter. `lower` receives the lowered
    /// parameter declarations.
    pub(in crate::lowering) fn with_type_parameter_scope<R>(
        &mut self,
        params: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
        lower: impl FnOnce(&mut Self, Vec<TypeParamDef>) -> Result<R, SmeltError>,
    ) -> Result<R, SmeltError> {
        let defs = self.push_type_parameter_scope(params)?;
        let result = lower(self, defs);
        self.pop_type_parameter_scope();
        result
    }

    /// [`Self::with_type_parameter_scope`] for a CLASS METHOD's own type
    /// parameters: the scope is pushed by
    /// [`Self::push_method_type_parameter_scope`], so a bounded method
    /// parameter lowers as its bound (a method slot cannot be generic), and it
    /// is popped on every exit path. `lower` receives the unbounded parameters.
    pub(in crate::lowering) fn with_method_type_parameter_scope<R>(
        &mut self,
        params: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
        lower: impl FnOnce(&mut Self, Vec<TypeParamDef>) -> Result<R, SmeltError>,
    ) -> Result<R, SmeltError> {
        let defs = self.push_method_type_parameter_scope(params)?;
        let result = lower(self, defs);
        self.pop_type_parameter_scope();
        result
    }

    /// The symbol a declared type parameter is known by: its own spelling when
    /// rendered, but an identity owned by its DECLARING ITEM.
    ///
    /// `Type::TypeParam` is identified by its symbol alone, and every
    /// substitution map in the pipeline is keyed by it. Interned by spelling,
    /// two unrelated parameters that share a name (`class Holder<Value>` and
    /// `class Parser<Value>`) would be one type, so a substitution meant for one
    /// would silently rewrite the other. The identity key therefore names
    /// the module and the owning item's path (`type_param_owners`): the overload
    /// signatures of one function, or of one method, share their parameters as
    /// TypeScript does, and every other item's parameters are distinct. The
    /// rendering stays the source spelling, unless Rust forbids it.
    pub(in crate::lowering) fn intern_declared_type_param(
        &mut self,
        param: &oxc::ast::ast::TSTypeParameter<'_>,
    ) -> smelt_hir::Symbol {
        let spelling = param.name.name.as_str();
        // Every declaration of a parsed module is in the owner map; a miss (a
        // builder that never scanned its program) keys by the declaration
        // site, which is still never shared with another item.
        let site = format!("@{}", param.span.start);
        let known = self.type_param_owners.get(&param.span.start);
        let module = known.and_then(|owner| owner.module.as_ref());
        let item = known.map_or(&site, |owner| &owner.item);
        let written = known.and_then(|owner| owner.written.as_deref());
        let key = format!(
            "{spelling}\u{1f}tp{}:{item}",
            module.unwrap_or(&self.module_key).as_str()
        );
        let symbols = &mut self.ctx.krate.symbols;
        let name = symbols.intern_rendered(&key, written.unwrap_or(spelling));
        self.ctx.krate.names.record(name, spelling);
        name
    }

    /// Push the type-parameter scope of a generic CLOSURE value (an arrow
    /// expression lowered as a closure rather than lifted to an item).
    ///
    /// A Rust closure — and the `Rc<dyn Fn(..)>` slot it is stored in — cannot
    /// be generic over its own parameters, so a hand-written port of
    /// `<K extends string>(key: K): K => key` writes `|key: String| key`. Each
    /// own parameter with a constraint therefore resolves to that constraint
    /// inside the closure, the same erase-to-constraint rule a callable
    /// interface's generic call signature follows (`decls::call_signature`),
    /// so the closure and the slot it is stored into agree on one concrete
    /// signature. An unconstrained parameter has no single type to stand for
    /// it and stays a [`Type::TypeParam`].
    ///
    /// The declaration is first pushed as an ordinary scope so a constraint
    /// may mention a sibling parameter (`<T, K extends keyof T>`); when any
    /// parameter is constrained that scope is replaced by the erased one. Pop
    /// it with [`Self::pop_type_parameter_scope`] as usual. Returns every
    /// declared parameter, constraint included.
    pub(in crate::lowering) fn push_closure_type_parameter_scope(
        &mut self,
        params: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
    ) -> Result<Vec<TypeParamDef>, SmeltError> {
        self.push_constraint_resolving_scope(params, false)
    }

    /// The function type `ty` where its signature declares the type parameters `declared`.
    pub(in crate::lowering) fn listing_own_params(
        &mut self,
        ty: smelt_hir::TypeId,
        declared: &[TypeParamDef],
    ) -> smelt_hir::TypeId {
        self.listing_params(ty, smelt_hir::own_params::listed(declared))
    }

    /// [`Self::listing_own_params`] where the parameters `written` are in scope.
    pub(in crate::lowering) fn listing_params_in_scope(
        &mut self,
        ty: smelt_hir::TypeId,
        written: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
    ) -> smelt_hir::TypeId {
        let written = written.into_iter().flat_map(|written| &written.params);
        let in_scope = written.filter_map(|param| {
            let param = self.types.param_type(param.name.name.as_str())?;
            match self.ctx.krate.types.get(param) {
                Some(Type::TypeParam { name }) => Some(*name),
                _ => None,
            }
        });
        let type_params = in_scope.collect();
        self.listing_params(ty, type_params)
    }

    /// The function type `ty` where its signature lists `type_params`.
    fn listing_params(
        &mut self,
        ty: smelt_hir::TypeId,
        type_params: Vec<smelt_hir::Symbol>,
    ) -> smelt_hir::TypeId {
        let types = &mut self.ctx.krate.types;
        match types.get(ty) {
            Some(Type::Function(function)) if !type_params.is_empty() => {
                let function = FunctionType {
                    type_params,
                    ..function.clone()
                };
                self.ctx.krate.own_params.extend(types.own_names(&function));
                types.intern(Type::Function(function))
            }
            _ => ty,
        }
    }

    /// `context`, the signature expected of the closure at `span`, as the closure's body has
    /// it: the parameters it lists are the ones the closure writes itself, when it writes as
    /// many, else they are declared for the body in the scope of the closure's `own`, and
    /// join those. A declaration that returns a function of the type has them so too.
    pub(in crate::lowering) fn context_in_body(
        &mut self,
        context: FunctionType,
        span: Span,
        own: &mut Vec<TypeParamDef>,
    ) -> FunctionType {
        let written = smelt_hir::own_params::listed(own);
        let mut declared = Vec::new();
        if written.len() == context.type_params.len() {
            let types = &mut self.ctx.krate.types;
            declared.extend(
                written
                    .into_iter()
                    .map(|name| types.intern(Type::TypeParam { name })),
            );
        }
        for position in declared.len()..context.type_params.len() {
            let key = format!(
                "T{position}\u{1f}tp{}:@{}",
                self.module_key.as_str(),
                span.start
            );
            let mut names = std::iter::once("T".to_owned())
                .chain((1u32..).map(|number| format!("T{number}")))
                .filter(|name| self.types.param_type(name).is_none());
            let spelling = names.nth(position).unwrap_or_default();
            let symbols = &mut self.ctx.krate.symbols;
            let name = symbols.intern_rendered(&key, &spelling);
            let param = self.ctx.krate.types.intern(Type::TypeParam { name });
            self.types
                .rebind_innermost(&format!("\u{1f}expected:{}", name.0), param);
            declared.push(param);
            own.push(TypeParamDef {
                name,
                constraint: None,
                default: None,
                span,
                implicit_param: None,
                callable_view: None,
            });
        }
        if declared.is_empty() {
            context
        } else {
            self.ctx.krate.types.opened(&context, &declared)
        }
    }

    /// Reads `answer`, what a call answers, outside the signature called: a parameter the
    /// signature lists is one no scope declares there, an open position.
    pub(in crate::lowering) fn open_answer(
        &mut self,
        answer: smelt_hir::ExprId,
        body: &mut smelt_hir::Body,
    ) {
        let index = usize::try_from(answer.0).ok();
        let Some(answer) = index.and_then(|index| body.exprs.get_mut(index)) else {
            return;
        };
        let listed = self.ctx.krate.types.unlisted_own_params(answer.ty);
        if listed.is_empty() {
            return;
        }
        let open: HashMap<_, _> = listed
            .into_iter()
            .map(|own| {
                let key = format!("T\u{1f}answered:{}", own.0);
                let name = self.ctx.krate.symbols.intern_rendered(&key, "T");
                self.ctx.krate.own_params.push((name, own));
                (own, self.ctx.krate.types.intern(Type::TypeParam { name }))
            })
            .collect();
        answer.ty = self.substitute_type_params(answer.ty, &open);
    }

    /// Gives `closure`, lowered in the scope of the type parameters `declared`, the type a
    /// value of it has outside.
    pub(in crate::lowering) fn close_signature(
        &mut self,
        closure: smelt_hir::ExprId,
        declared: &[TypeParamDef],
        body: &mut smelt_hir::Body,
    ) {
        let ty = self.listing_own_params(Self::expr_ty(body, closure), declared);
        let index = usize::try_from(closure.0).ok();
        if let Some(closure) = index.and_then(|index| body.exprs.get_mut(index)) {
            closure.ty = ty;
        }
    }

    /// The scope [`Self::push_closure_type_parameter_scope`] describes; with
    /// `keep_erased_bounds`, a parameter whose constraint admits every object
    /// (`T extends JSONValue | {} | InvalidJSONValue`, see [`Self::bound_erases`])
    /// stays a [`Type::TypeParam`] instead of resolving to that constraint,
    /// and is returned with no constraint, as an unconstrained one is.
    ///
    /// Resolving to an erased bound buys nothing a type parameter does not
    /// already give: every caller's argument would be erased at the call, and
    /// the parameter's uses inside the body could only treat it as the tagged
    /// value. Kept generic, a caller's concrete type reaches the body, which
    /// converts it at exactly the dynamic operations that need the tagged value
    /// (through the uniform `IntoSmeltUnknown` bound every type parameter
    /// carries). Only a declaration Rust can make generic may keep it: a
    /// closure stored as `Rc<dyn Fn>` cannot, so closures and call signatures
    /// pass `false`.
    fn push_constraint_resolving_scope(
        &mut self,
        params: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
        keep_erased_bounds: bool,
    ) -> Result<Vec<TypeParamDef>, SmeltError> {
        let mut defs = self.push_type_parameter_scope(params)?;
        let Some(params) = params else {
            return Ok(defs);
        };
        if keep_erased_bounds {
            for def in &mut defs {
                if def
                    .constraint
                    .is_some_and(|constraint| self.bound_erases(constraint))
                {
                    def.constraint = None;
                }
            }
        }
        if defs.iter().all(|def| def.constraint.is_none()) {
            return Ok(defs);
        }
        self.pop_type_parameter_scope();
        // A constraint may name a sibling (`<E2 extends Env, M extends H<E2>>`).
        // Lowered while every name was still a parameter, `M`'s bound reads
        // `H<E2>`; in this scope `E2` itself is read at `Env`, so `M` is read
        // at `H<Env>`, the same type a sibling's own `H<E2>` lowers to here.
        // TypeScript rejects circular constraints, so each pass resolves at
        // least one more level and `defs.len()` passes reach the fixpoint.
        let mut resolved: HashMap<smelt_hir::Symbol, smelt_hir::TypeId> = defs
            .iter()
            .filter_map(|def| Some((def.name, def.constraint?)))
            .collect();
        for _ in 0..defs.len() {
            let mut changed = false;
            for def in &defs {
                let Some(&bound) = resolved.get(&def.name) else {
                    continue;
                };
                let substituted = self.substitute_type_params(bound, &resolved);
                if substituted != bound {
                    resolved.insert(def.name, substituted);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut scope = HashMap::new();
        let mut constraints = HashMap::new();
        for (param, def) in params.params.iter().zip(&defs) {
            let ty = match resolved.get(&def.name).copied() {
                Some(constraint) => {
                    constraints.insert(def.name, constraint);
                    constraint
                }
                None => self
                    .ctx
                    .krate
                    .types
                    .intern(Type::TypeParam { name: def.name }),
            };
            scope.insert(param.name.name.to_string(), ty);
        }
        self.types.push_param_types(scope);
        self.types.push_param_constraints(constraints);
        Ok(defs)
    }

    /// Whether a type-parameter bound ADMITS EVERY OBJECT, so that resolving
    /// the parameter to it would erase every record a caller passes: the bound
    /// is the tagged value itself (`unknown`), or a string-keyed map of erased
    /// values (how `{}`, `object` and `Record<string, unknown>` lower), or a
    /// union or optional with such a member (`JSONValue | {} | InvalidJSONValue`).
    /// A narrower bound (`extends Date`, `extends string`, a literal union)
    /// names the type every argument already has, and keeps resolving to it.
    fn bound_erases(&self, bound: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(bound) {
            Some(Type::Unknown) => true,
            Some(Type::Dict(_, value)) => {
                matches!(self.ctx.krate.types.get(*value), Some(Type::Unknown))
            }
            Some(Type::Union(members)) => members.iter().any(|member| self.bound_erases(*member)),
            Some(Type::Optional(inner, _)) => self.bound_erases(*inner),
            _ => false,
        }
    }

    /// Whether `left` and `right` are the same type up to a consistent
    /// renaming of type parameters that are NOT in scope here.
    ///
    /// Each generic declaration owns its parameters (`intern_declared_type_param`),
    /// so `asc: <T>(x: T, y: T) => x > y` and `desc: <T>(x: T, y: T) => x < y`
    /// have two different `T`s and two different interned function types.
    /// Seen from the code that holds both values, though, neither `T` is in
    /// scope: each is bound by its own value's signature, and the two
    /// signatures are alpha-equivalent — one type, as TypeScript reports it.
    /// A parameter that IS in scope (the enclosing function's `T`) names one
    /// type here and is never renamed.
    pub(in crate::lowering) fn alpha_equivalent_types(
        &self,
        left: smelt_hir::TypeId,
        right: smelt_hir::TypeId,
    ) -> bool {
        let mut renaming = HashMap::new();
        self.alpha_equivalent_under(left, right, &mut renaming)
    }

    /// [`Self::alpha_equivalent_types`] with the renaming built so far
    /// (`left` parameter -> `right` parameter).
    fn alpha_equivalent_under(
        &self,
        left: smelt_hir::TypeId,
        right: smelt_hir::TypeId,
        renaming: &mut HashMap<smelt_hir::TypeId, smelt_hir::TypeId>,
    ) -> bool {
        if left == right && renaming.is_empty() {
            return true;
        }
        let (Some(left_ty), Some(right_ty)) = (
            self.ctx.krate.types.get(left),
            self.ctx.krate.types.get(right),
        ) else {
            return false;
        };
        match (left_ty, right_ty) {
            (
                Type::TypeParam { .. } | Type::Mapped(_),
                Type::TypeParam { .. } | Type::Mapped(_),
            ) => {
                if !self.type_param_is_out_of_scope(left) || !self.type_param_is_out_of_scope(right)
                {
                    return left == right;
                }
                // A bijection: each side's parameter maps to exactly one.
                match renaming.get(&left) {
                    Some(mapped) => *mapped == right,
                    None if renaming.values().any(|mapped| *mapped == right) => false,
                    None => {
                        renaming.insert(left, right);
                        true
                    }
                }
            }
            (Type::List(left_item), Type::List(right_item))
            | (Type::Set(left_item), Type::Set(right_item))
            | (Type::Optional(left_item, _), Type::Optional(right_item, _))
            | (Type::Future(left_item), Type::Future(right_item)) => {
                self.alpha_equivalent_under(*left_item, *right_item, renaming)
            }
            (Type::Dict(left_key, left_value), Type::Dict(right_key, right_value))
            | (Type::JsMap(left_key, left_value), Type::JsMap(right_key, right_value)) => {
                self.alpha_equivalent_under(*left_key, *right_key, renaming)
                    && self.alpha_equivalent_under(*left_value, *right_value, renaming)
            }
            (Type::Tuple(left_items), Type::Tuple(right_items))
            | (Type::Union(left_items), Type::Union(right_items)) => {
                self.alpha_equivalent_slices(left_items, right_items, renaming)
            }
            (
                Type::Class {
                    name: left_name,
                    args: left_args,
                },
                Type::Class {
                    name: right_name,
                    args: right_args,
                },
            ) => {
                left_name == right_name
                    && self.alpha_equivalent_slices(left_args, right_args, renaming)
            }
            (Type::Function(left_fn), Type::Function(right_fn)) => {
                left_fn.rest == right_fn.rest
                    && left_fn.required_params == right_fn.required_params
                    && left_fn.mutable_params == right_fn.mutable_params
                    && left_fn.is_async == right_fn.is_async
                    && left_fn.may_throw == right_fn.may_throw
                    && self.alpha_equivalent_slices(&left_fn.params, &right_fn.params, renaming)
                    && self.alpha_equivalent_under(left_fn.return_ty, right_fn.return_ty, renaming)
            }
            (
                Type::Generator {
                    is_async: left_async,
                    yield_ty: left_yield,
                    return_ty: left_return,
                    next_ty: left_next,
                },
                Type::Generator {
                    is_async: right_async,
                    yield_ty: right_yield,
                    return_ty: right_return,
                    next_ty: right_next,
                },
            ) => {
                left_async == right_async
                    && self.alpha_equivalent_under(*left_yield, *right_yield, renaming)
                    && self.alpha_equivalent_under(*left_return, *right_return, renaming)
                    && self.alpha_equivalent_under(*left_next, *right_next, renaming)
            }
            (
                Type::GeneratorResult {
                    yield_ty: left_yield,
                    return_ty: left_return,
                },
                Type::GeneratorResult {
                    yield_ty: right_yield,
                    return_ty: right_return,
                },
            ) => {
                self.alpha_equivalent_under(*left_yield, *right_yield, renaming)
                    && self.alpha_equivalent_under(*left_return, *right_return, renaming)
            }
            _ => left == right,
        }
    }

    /// [`Self::alpha_equivalent_under`] position by position over two lists
    /// of the same length.
    fn alpha_equivalent_slices(
        &self,
        lefts: &[smelt_hir::TypeId],
        rights: &[smelt_hir::TypeId],
        renaming: &mut HashMap<smelt_hir::TypeId, smelt_hir::TypeId>,
    ) -> bool {
        lefts.len() == rights.len()
            && lefts.iter().zip(rights).all(|(left_item, right_item)| {
                self.alpha_equivalent_under(*left_item, *right_item, renaming)
            })
    }

    /// Push the type-parameter scope of a CLASS METHOD's own parameters
    /// (`set<D extends Date>(date: D): D`), and return the ones that stay
    /// type parameters.
    ///
    /// A method is emitted inside its class's `impl`, and it is also stored in
    /// a virtual-method slot (`Rc<dyn Fn ..>`, see
    /// `virtual_class_method_fields`) and in the prototype entries; neither
    /// can be generic over the method's own parameters. A bounded one is therefore
    /// fixed at its bound, by the same erase-to-constraint rule as a generic
    /// closure ([`Self::push_closure_type_parameter_scope`]): every `D` a caller
    /// can pass IS a `Date`, so the method, its slot and every override agree on
    /// `SmeltDate` and an override receives the caller's own date handle instead
    /// of an erased copy. An unbounded parameter has no single type to stand for
    /// it, stays a [`Type::TypeParam`], and is returned so the caller can record
    /// it; so does a bounded one whose bound erases (see
    /// [`Self::push_constraint_resolving_scope`]): fixing it at the tagged value
    /// would erase every caller's argument for no gain.
    pub(in crate::lowering) fn push_method_type_parameter_scope(
        &mut self,
        params: Option<&oxc::ast::ast::TSTypeParameterDeclaration<'_>>,
    ) -> Result<Vec<TypeParamDef>, SmeltError> {
        let defs = self.push_constraint_resolving_scope(params, true)?;
        Ok(defs
            .into_iter()
            .filter(|def| def.constraint.is_none())
            .collect())
    }

    /// Record the type-parameter declarations of every class in this program.
    ///
    /// A PREPASS. It runs twice over the crate for two different reasons, and
    /// both are needed:
    ///
    /// * crate-wide, from `predeclare_type_declarations_with_path`, before ANY
    ///   module body is lowered — a dependency cycle through a barrel file
    ///   routinely lowers a consumer before the module that declares the class
    ///   it references, and such a reference must still take the declaration's
    ///   type-parameter DEFAULTS;
    /// * per module, from `ModuleBuilder::program`, so a standalone lowering
    ///   (`dump-hir`, the frontend's own tests) that never runs the crate-wide
    ///   pass still sees its own classes. TypeScript hoists class TYPES, and the
    ///   forward-function-type and predeclaration passes lower signatures before
    ///   any class item exists, so "the class is already an `Item::Class`" is
    ///   not a condition this rule can depend on even within one file.
    ///
    /// Recording is keyed by the symbol the DECLARATION itself gets, which is
    /// `module_qualified_type_name` where the crate declares the spelling more
    /// than once and the bare interned spelling otherwise — the same two-step
    /// `class_declaration` and `resolve_type_reference_symbol` both take. Keying
    /// by the bare spelling instead would merge two unrelated declarations: a
    /// crate with a generic `class Context<E, P, I>` in one module and a plain
    /// `class Context` in another renames one of them, and a reference to the
    /// plain one must not pick up the generic one's defaults. The map is on
    /// [`crate::context::HirCtx`] so it outlives the module.
    ///
    /// Each declaration's parameters are lowered in the declaration's OWN
    /// parameter scope, because a default may mention an earlier parameter of
    /// the same list (`class Pair<A, B = A[]>`). A class whose parameters fail
    /// to lower is skipped rather than reported: this pass exists only to
    /// enrich later references, and the real diagnostic is raised when the class
    /// itself is lowered.
    pub(in crate::lowering) fn collect_class_type_parameter_defaults(
        &mut self,
        program: &Program<'_>,
    ) {
        for statement in &program.body {
            let exported = match statement {
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                _ => None,
            };
            // Interfaces, and object-shaped aliases (which lower to interfaces,
            // see `type_alias_declaration`), are referenced the same way and
            // need the same defaults: a forward reference reaches the class
            // arm of `type_reference_to_hir` before the declaration exists.
            let declared: Option<(&str, Option<&_>, Option<RecordMembers<'_, '_>>)> =
                match (statement, exported) {
                    (Statement::ClassDeclaration(class), _)
                    | (_, Some(Declaration::ClassDeclaration(class))) => class
                        .id
                        .as_ref()
                        .map(|id| (id.name.as_str(), class.type_parameters.as_deref(), None)),
                    (Statement::TSInterfaceDeclaration(interface), _)
                    | (_, Some(Declaration::TSInterfaceDeclaration(interface))) => Some((
                        interface.id.name.as_str(),
                        interface.type_parameters.as_deref(),
                        Some(RecordMembers::Interface(interface)),
                    )),
                    (Statement::TSTypeAliasDeclaration(alias), _)
                    | (_, Some(Declaration::TSTypeAliasDeclaration(alias)))
                        if matches!(
                            alias.type_annotation,
                            oxc::ast::ast::TSType::TSTypeLiteral(_)
                        ) =>
                    {
                        Some((
                            alias.id.name.as_str(),
                            alias.type_parameters.as_deref(),
                            Some(RecordMembers::Alias(&alias.type_annotation)),
                        ))
                    }
                    _ => None,
                };
            let Some((name, params, members)) = declared else {
                continue;
            };
            let pushed = match members {
                Some(members) => self.push_record_type_parameter_scope(params, members),
                None => self.push_type_parameter_scope(params),
            };
            let Ok(lowered) = pushed else {
                self.pop_type_parameter_scope();
                continue;
            };
            self.pop_type_parameter_scope();
            let symbol = self
                .module_qualified_type_name(name)
                .unwrap_or_else(|| self.intern_type_name(name));
            self.ctx.class_type_params.insert(symbol, lowered);
        }
    }

    /// Record every class declaration's constructor parameter types (see
    /// [`crate::context::HirCtx::class_constructor_params`]).
    ///
    /// A PREPASS run beside `collect_class_type_parameter_defaults`, for the
    /// same reason: a construction can be lowered before its class item
    /// exists. Hono's `#clone()` builds `new Hono<E, ..>({ router, getPath })`
    /// inside `class Hono` itself; with no parameter types the options object
    /// had no contextual type, became an erased record, and lost its router on
    /// the way back into `HonoOptions`. Each annotation is lowered in the
    /// class's own type-parameter scope; a parameter whose annotation is
    /// missing or fails to lower records no hint (`Unknown` is not recorded),
    /// and the class itself reports any real error when it is lowered.
    pub(in crate::lowering) fn collect_class_constructor_param_types(
        &mut self,
        program: &Program<'_>,
    ) {
        for statement in &program.body {
            let class = match statement {
                Statement::ClassDeclaration(class) => class,
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::ClassDeclaration(class) => class,
                    _ => continue,
                },
                _ => continue,
            };
            let Some(id) = class.id.as_ref() else {
                continue;
            };
            let Some(constructor) = class.body.body.iter().find_map(|element| match element {
                oxc::ast::ast::ClassElement::MethodDefinition(method)
                    if method.kind == oxc::ast::ast::MethodDefinitionKind::Constructor =>
                {
                    Some(method)
                }
                _ => None,
            }) else {
                continue;
            };
            if self
                .push_type_parameter_scope(class.type_parameters.as_deref())
                .is_err()
            {
                self.pop_type_parameter_scope();
                continue;
            }
            if let Some(list_ty) = self.arguments_list_type(&constructor.value) {
                self.pop_type_parameter_scope();
                let symbol = self
                    .module_qualified_type_name(id.name.as_str())
                    .unwrap_or_else(|| self.intern_type_name(id.name.as_str()));
                self.ctx.class_constructor_params.insert(
                    symbol,
                    DeclaredParams {
                        types: vec![list_ty],
                        rest: Some(0),
                    },
                );
                continue;
            }
            let params: Option<Vec<smelt_hir::TypeId>> = constructor
                .value
                .params
                .items
                .iter()
                .map(|param| {
                    let annotation = param.type_annotation.as_ref()?;
                    let ty = self.ts_type_to_hir(&annotation.type_annotation).ok()?;
                    let ty = self.presence_widened_param_type(param, ty);
                    Some(if param.optional {
                        smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty)
                    } else {
                        ty
                    })
                })
                .collect();
            let rest_list = constructor.value.params.rest.as_ref().map(|rest| {
                let annotation = rest.type_annotation.as_ref()?;
                self.ts_type_to_hir(&annotation.type_annotation).ok()
            });
            self.pop_type_parameter_scope();
            let Some(mut types) = params else { continue };
            let rest = rest_list.flatten().map(|list_ty| {
                let index = types.len();
                types.push(list_ty);
                index
            });
            let symbol = self
                .module_qualified_type_name(id.name.as_str())
                .unwrap_or_else(|| self.intern_type_name(id.name.as_str()));
            // The module's own pass replaces what the predeclaration recorded:
            // only by then is each record type declared, which decides the
            // parameters that may hold an absent value.
            self.ctx
                .class_constructor_params
                .insert(symbol, DeclaredParams { types, rest });
        }
    }

    /// Pop the current TypeScript type parameter scope.
    pub(in crate::lowering) fn pop_type_parameter_scope(&mut self) {
        self.types.pop_param_scope();
    }

    /// Builds a substitution map from generic parameter symbols to actual argument types.
    pub(in crate::lowering) fn type_argument_substitution(
        &mut self,
        type_params: &[TypeParamDef],
        args: &[smelt_hir::TypeId],
        span: Span,
    ) -> Result<HashMap<smelt_hir::Symbol, smelt_hir::TypeId>, SmeltError> {
        if args.len() > type_params.len() {
            if type_params.is_empty() {
                return Ok(HashMap::new());
            }
            return Err(SmeltError::unsupported(
                span,
                "too many generic type arguments",
            ));
        }
        let mut substitutions = HashMap::new();
        for (idx, param) in type_params.iter().enumerate() {
            let actual = if let Some(arg) = args.get(idx) {
                self.explicit_type_argument_binding(param, *arg)
            } else if let Some(default) = param.default {
                self.substitute_type_params(default, &substitutions)
            } else {
                self.ctx
                    .krate
                    .types
                    .intern(Type::TypeParam { name: param.name })
            };
            substitutions.insert(param.name, actual);
        }
        Ok(substitutions)
    }

    /// Complete a short type-argument list from the declaration's defaults.
    ///
    /// TypeScript lets a type reference omit TRAILING type arguments whenever
    /// every omitted parameter declares a default: `class C<A, B = string,
    /// C = number>` referenced as `C<X>` means `C<X, string, number>`, and a
    /// declaration whose parameters ALL have defaults may be referenced with no
    /// argument list at all (`C` where every parameter is defaulted). A default
    /// is itself lowered in the declaration's own parameter scope, so an
    /// earlier parameter may appear in a later default (`<A, B = A[]>`); the
    /// substitution map is therefore built left to right and applied to each
    /// default as it is taken.
    ///
    /// Returns `None` when the list cannot be completed — some omitted
    /// parameter has no default, which `tsc` rejects except where inference
    /// supplies the argument. Callers keep whatever shorter list they already
    /// had in that case rather than inventing arguments.
    ///
    /// DYNAMIC BOUNDARY: a parameter defaulted to `any` (`E extends Env = any`)
    /// lowers to [`Type::Unknown`], because source `any` in a type position IS
    /// a dynamic boundary under the project's `SmeltUnknown` rules — the
    /// declaration itself says "whatever the instantiation supplies, unchecked".
    /// Taking the default is still strictly better than dropping the argument:
    /// a dropped argument leaves the reference with the WRONG ARITY, which no
    /// later stage can repair, whereas the default is the type the source
    /// actually means.
    pub(in crate::lowering) fn type_arguments_with_defaults(
        &mut self,
        type_params: &[TypeParamDef],
        args: &[smelt_hir::TypeId],
    ) -> Option<Vec<smelt_hir::TypeId>> {
        if type_params.is_empty() || args.len() >= type_params.len() {
            return None;
        }
        let mut substitutions = HashMap::new();
        let mut completed = Vec::with_capacity(type_params.len());
        for (idx, param) in type_params.iter().enumerate() {
            let actual = if let Some(arg) = args.get(idx) {
                *arg
            } else {
                let default = param.default?;
                self.substitute_type_params(default, &substitutions)
            };
            substitutions.insert(param.name, actual);
            completed.push(actual);
        }
        Some(completed)
    }

    /// Bind every one of a callee's own type parameters that argument
    /// inference left unbound to `unknown`, so an instantiated call result
    /// never carries a raw callee `TypeParam`.
    ///
    /// A call without explicit type arguments instantiates the callee's
    /// signature from whatever `substitutions` inference produced from the
    /// arguments. A parameter no argument binds (`createNullObject<T =
    /// any>(): Record<string, T>` called with no arguments) used to stay as the
    /// raw `TypeParam { name: T }` in the call's result type. Because HIR type
    /// parameters are identified by NAME, that leaked callee `T` was then
    /// indistinguishable from the CALLER's own `T` (`class Router<T> { m =
    /// createNullObject() }` typed `m` as `Record<string, Router::T>`) or was
    /// simply unbound in the caller.
    ///
    /// Why `unknown` and not TypeScript's default / constraint / contextual
    /// type: the call's HIR type must agree with what the EMITTED callee
    /// returns, and Rust codegen binds a callee's type parameters from the
    /// call's ARGUMENTS only (`decide_call_monomorphization` in
    /// `smelt-codegen-rust`). A parameter no argument binds is therefore
    /// erased at every such call site — either the definition erases it
    /// outright (`signature_type_params` finds no inference source, e.g. a
    /// return-only `T` or one reachable only through `T | ((i) => T)`), or the
    /// site demotes because the binding is not concrete. Typing the result
    /// from the default instead (`range<T = number>(..): Generator<T>` as
    /// `Generator<number>`) described a value the definition never returns,
    /// and not every container can be converted after the fact (radash's
    /// `range` generator, E0308). That liftability decision is whole-program
    /// (it depends on every call site in the MIR), so the frontend cannot
    /// reproduce it; it instead mirrors the rule the decision is built on.
    ///
    /// DYNAMIC BOUNDARY: this `unknown` is the erased callee generic itself;
    /// it is what codegen rendered the leaked, out-of-scope parameter as
    /// before, so it adds no new erasure — it only stops aliasing an
    /// unrelated caller parameter. A parameter only the return names is
    /// bound from the checker's instance of the call where it has one, and
    /// codegen names it in a turbofish; this is the call it has none for
    /// (`const id = identity()`, kept generic by the checker).
    /// A parameter with a primitive constraint is first instantiated to it
    /// ([`Self::bind_primitive_constraints`]).
    pub(in crate::lowering) fn complete_callee_type_substitution(
        &mut self,
        type_params: &[TypeParamDef],
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        self.bind_unbound_view_parts(type_params, substitutions);
        if type_params
            .iter()
            .all(|param| substitutions.contains_key(&param.name))
        {
            return;
        }
        self.bind_primitive_constraints(type_params, substitutions);
        let unknown = self.erase(ErasureReason::UnfilledGeneric);
        for param in type_params {
            substitutions.entry(param.name).or_insert(unknown);
        }
    }

    /// Bind each argument-list parameter of `type_params` (Rule A of
    /// `docs/design/variadic-callable-generics.md`) that `substitutions`
    /// leaves unbound to its bound, the erased rest list (an erased value in
    /// a rest slot reads as that list, see [`Self::substitute_type_params`]).
    /// The parts of a callable view are bound first
    /// ([`Self::bind_unbound_view_parts`]).
    /// A type spelled with a callee's parameters is out of scope at the call;
    /// a leaked argument list in a rest slot would take no positional
    /// argument at all, where the bound packs every argument as the
    /// declaration did before argument lists were kept.
    pub(in crate::lowering) fn bind_unbound_argument_lists(
        &mut self,
        type_params: &[TypeParamDef],
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        self.bind_unbound_view_parts(type_params, substitutions);
        let unbound: Vec<smelt_hir::Symbol> = type_params
            .iter()
            .map(|param| param.name)
            .filter(|name| {
                self.ctx.argument_list_type_params.contains(name)
                    && !substitutions.contains_key(name)
            })
            .collect();
        if unbound.is_empty() {
            return;
        }
        // The declaration's own erased bound; no new erasure at the call.
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        for name in unbound {
            substitutions.insert(name, unknown);
        }
    }

    /// Bind the parts of each callable view of `type_params` (`FArgs`,
    /// `FRet`: Rule B of `docs/design/variadic-callable-generics.md`,
    /// `ty/callable_params.rs`) that `substitutions` leaves unbound to the
    /// erased value. A call site never binds them, since whether they exist
    /// is decided after lowering (codegen binds a lifted view's parts per
    /// call); erased they read as the bound reads them, since a part reaches
    /// a signature only as `Parameters<F>` (in a rest slot, where the erased
    /// value reads as the erased rest list) or as `ReturnType<F>` of a bound
    /// returning `any`.
    pub(in crate::lowering) fn bind_unbound_view_parts(
        &mut self,
        type_params: &[TypeParamDef],
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        let parts = self.callable_view_parts(type_params);
        if parts.iter().all(|part| substitutions.contains_key(part)) {
            return;
        }
        // The declaration's own erased bound; no new erasure at the call.
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        for part in parts {
            substitutions.entry(part).or_insert(unknown);
        }
    }

    /// `ty`, a callee type spelled with `type_params`, with the parts of
    /// their callable views at the erased value
    /// ([`Self::bind_unbound_view_parts`]): what a call reads off the declared
    /// signature before, or instead of, binding the parameters themselves.
    pub(in crate::lowering) fn view_parts_at_bound(
        &mut self,
        type_params: &[TypeParamDef],
        ty: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let mut substitutions = HashMap::new();
        self.bind_unbound_view_parts(type_params, &mut substitutions);
        if substitutions.is_empty() {
            return ty;
        }
        self.substitute_type_params(ty, &substitutions)
    }

    /// `ty`, a type a call keeps as DECLARED (it renders as the erased
    /// function), with only its argument lists bound
    /// ([`Self::bind_unbound_argument_lists`]).
    pub(in crate::lowering) fn argument_lists_at_bound(
        &mut self,
        type_params: &[TypeParamDef],
        ty: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let mut substitutions = HashMap::new();
        self.bind_unbound_argument_lists(type_params, &mut substitutions);
        if substitutions.is_empty() {
            return ty;
        }
        self.substitute_type_params(ty, &substitutions)
    }

    /// Bind every parameter of `type_params` that is unbound, or bound only to
    /// `unknown`, to its constraint when the constraint is a primitive or a
    /// union of primitives.
    ///
    /// `K extends keyof T` (which lowers to `string`) can only be instantiated
    /// with that primitive's values, so the constraint is a sound and concrete
    /// instantiation where inference found nothing better: `Record<K, V>`
    /// then has string keys instead of erased ones. The same holds for a union
    /// of primitives such as `K extends PropertyKey`: every value the
    /// definition can hand back for `K` is one of the constraint's arms, and
    /// the arm a value is in is decided by the value itself. That is also why
    /// the constraint is preferred over a narrower type the checker reports
    /// for the call: `invert<K extends PropertyKey, V>` returns its keys
    /// through `Object.keys(obj) as K[]`, so for `invert({ 1: 'a' })` the
    /// checker says `K = 1` while the value is the string `'1'`; the
    /// constraint holds it as the string it is. Any other constraint leaves
    /// the parameter as inference left it.
    pub(in crate::lowering) fn bind_primitive_constraints(
        &self,
        type_params: &[TypeParamDef],
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        for param in type_params {
            let open = substitutions
                .get(&param.name)
                .is_none_or(|bound| self.ctx.krate.types.get(*bound) == Some(&Type::Unknown));
            if let Some(constraint) = param.constraint
                && open
                && self.is_primitive_constraint(constraint)
            {
                substitutions.insert(param.name, constraint);
            }
        }
    }

    /// Whether `constraint` is a primitive, or a union of primitives (see
    /// [`Self::bind_primitive_constraints`]).
    fn is_primitive_constraint(&self, constraint: smelt_hir::TypeId) -> bool {
        match self.ctx.krate.types.get(constraint) {
            Some(Type::String | Type::Float | Type::Int | Type::Bool) => true,
            Some(Type::Union(items)) => items.iter().all(|item| {
                matches!(
                    self.ctx.krate.types.get(*item),
                    Some(
                        Type::String
                            | Type::Float
                            | Type::Int
                            | Type::Bool
                            | Type::BigInt
                            | Type::Symbol
                    )
                )
            }),
            _ => false,
        }
    }

    /// Infer callee type-parameter bindings from one `expected` (declared) /
    /// `actual` pair, binding only the callee's `own` parameters.
    ///
    /// Wraps [`Self::infer_overload_type`] with the one case it cannot see:
    /// HIR type parameters are identified by NAME, so when a caller's `T` flows
    /// into a callee's same-named `T` (`function tally<T>(x: T) { ident(x) }`)
    /// the declared and actual types are the SAME interned type, the matcher
    /// answers "compatible" at once, and nothing is bound. The call's result
    /// would then fall through to the callee's default or `unknown`. After the
    /// matcher succeeds, a structural walk binds each still-unbound own
    /// parameter that sits at a position where `actual` holds that identical
    /// type — the binding is the caller's type, which is what inference means.
    ///
    /// The identity walk binds only `own` names; bindings the matcher itself
    /// makes are left as they are (callers that must not rebind caller-scope
    /// names filter the map to `own`). Returns the matcher's verdict.
    pub(in crate::lowering) fn infer_callee_type_bindings(
        &mut self,
        own: &[TypeParamDef],
        expected: smelt_hir::TypeId,
        actual: smelt_hir::TypeId,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> bool {
        let matched = self.infer_overload_type(expected, actual, substitutions);
        if matched {
            self.bind_identical_own_type_params(own, expected, actual, substitutions);
        }
        matched
    }

    /// Bind each unbound `own` type parameter in `expected` whose counterpart
    /// in `actual` is the identical type (see
    /// [`Self::infer_callee_type_bindings`]). Walks only positions where both
    /// sides have the same type constructor and arity; anything else is left
    /// to the ordinary matcher.
    fn bind_identical_own_type_params(
        &self,
        own: &[TypeParamDef],
        expected: smelt_hir::TypeId,
        actual: smelt_hir::TypeId,
        substitutions: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) {
        let (Some(expected_ty), Some(actual_ty)) = (
            self.ctx.krate.types.get(expected).cloned(),
            self.ctx.krate.types.get(actual).cloned(),
        ) else {
            return;
        };
        let walk =
            |pairs: Vec<(smelt_hir::TypeId, smelt_hir::TypeId)>,
             bindings: &mut HashMap<smelt_hir::Symbol, smelt_hir::TypeId>| {
                for (declared_part, given_part) in pairs {
                    self.bind_identical_own_type_params(own, declared_part, given_part, bindings);
                }
            };
        match (expected_ty, actual_ty) {
            (Type::TypeParam { name }, _) => {
                if expected == actual
                    && own.iter().any(|param| param.name == name)
                    && !substitutions.contains_key(&name)
                {
                    substitutions.insert(name, actual);
                }
            }
            (Type::List(declared), Type::List(given))
            | (Type::Set(declared), Type::Set(given))
            | (Type::Optional(declared, _), Type::Optional(given, _))
            | (Type::Future(declared), Type::Future(given)) => {
                walk(vec![(declared, given)], substitutions);
            }
            (Type::Dict(declared_key, declared_value), Type::Dict(given_key, given_value))
            | (Type::JsMap(declared_key, declared_value), Type::JsMap(given_key, given_value)) => {
                walk(
                    vec![(declared_key, given_key), (declared_value, given_value)],
                    substitutions,
                );
            }
            (Type::Tuple(declared), Type::Tuple(given))
            | (Type::Union(declared), Type::Union(given))
                if declared.len() == given.len() =>
            {
                walk(declared.into_iter().zip(given).collect(), substitutions);
            }
            (
                Type::Class {
                    name: declared_name,
                    args: declared,
                },
                Type::Class {
                    name: given_name,
                    args: given,
                },
            ) if declared_name == given_name && declared.len() == given.len() => {
                walk(declared.into_iter().zip(given).collect(), substitutions);
            }
            (Type::Function(declared), Type::Function(given))
                if declared.params.len() == given.params.len() =>
            {
                let mut pairs = declared
                    .params
                    .into_iter()
                    .zip(given.params)
                    .collect::<Vec<_>>();
                pairs.push((declared.return_ty, given.return_ty));
                walk(pairs, substitutions);
            }
            _ => {}
        }
    }

    /// The type parameters a callable item declares.
    ///
    /// A function, a lifted arrow const and a method carry them on
    /// `Function::type_params`. Anything else declares none.
    pub(in crate::lowering) fn callee_own_type_params(
        &self,
        item: smelt_hir::ItemId,
    ) -> Vec<TypeParamDef> {
        match self.item_ref(item) {
            smelt_hir::Item::Function(function) => function.type_params.clone(),
            _ => Vec::new(),
        }
    }

    /// The union of `items`, an arm that is a union itself joined in: `T | string`
    /// at `T = number | string` is `number | string`. The absence of an arm is
    /// that of the union, as where the source spells it: `T | number` at `T =
    /// string | undefined` is `(string | number) | undefined`.
    fn joined_union(&mut self, items: Vec<smelt_hir::TypeId>) -> smelt_hir::TypeId {
        let mut arms = Vec::with_capacity(items.len());
        let (mut undefined, mut null) = (false, false);
        for item in items {
            let (present, may_be_undefined, may_be_null) =
                smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, item);
            undefined |= may_be_undefined;
            null |= may_be_null;
            let parts = match self.ctx.krate.types.get(present) {
                Some(Type::Union(inner)) => inner.clone(),
                _ => vec![present],
            };
            for part in parts {
                if !arms.contains(&part) {
                    arms.push(part);
                }
            }
        }
        let joined = match arms.as_slice() {
            [single] => *single,
            _ => self.ctx.krate.types.intern(Type::Union(arms)),
        };
        smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            joined,
            undefined,
            null,
        )
    }

    /// Substitute generic type parameters within a previously lowered HIR type.
    pub(in crate::lowering) fn substitute_type_params(
        &mut self,
        ty: smelt_hir::TypeId,
        substitutions: &HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> smelt_hir::TypeId {
        let Some(value) = self.ctx.krate.types.get(ty).cloned() else {
            return ty;
        };
        match value {
            Type::TypeParam { name } => substitutions.get(&name).copied().unwrap_or(ty),
            Type::List(item) => {
                let item = self.substitute_type_params(item, substitutions);
                self.ctx.krate.types.intern(Type::List(item))
            }
            Type::Set(item) => {
                let item = self.substitute_type_params(item, substitutions);
                self.ctx.krate.types.intern(Type::Set(item))
            }
            Type::Dict(key, value) => {
                let key = self.substitute_type_params(key, substitutions);
                let value = self.substitute_type_params(value, substitutions);
                self.ctx.krate.types.intern(Type::Dict(key, value))
            }
            Type::JsMap(key, value) => {
                let key = self.substitute_type_params(key, substitutions);
                let value = self.substitute_type_params(value, substitutions);
                self.ctx.krate.types.intern(Type::JsMap(key, value))
            }
            Type::Mapped(base) => {
                let base = self.substitute_type_params(base, substitutions);
                self.ctx.krate.types.intern(Type::Mapped(base))
            }
            Type::Tuple(items) => {
                let items = items
                    .into_iter()
                    .map(|item| self.substitute_type_params(item, substitutions))
                    .collect();
                self.ctx.krate.types.intern(Type::Tuple(items))
            }
            Type::Optional(item, absence) => {
                let item = self.substitute_type_params(item, substitutions);
                smelt_hir::type_normalize::wrap_optional(&mut self.ctx.krate.types, item, absence)
            }
            Type::Union(items) => {
                let mut possible = Vec::with_capacity(items.len());
                let mut arms = Vec::with_capacity(items.len());
                for item in items {
                    let arm = self.substitute_type_params(item, substitutions);
                    if arm == item || !self.has_no_value(arm, &mut Vec::new()) {
                        possible.push(arm);
                    }
                    arms.push(arm);
                }
                self.joined_union(if possible.is_empty() { arms } else { possible })
            }
            Type::Class { name, args } => {
                let args = args
                    .into_iter()
                    .map(|arg| self.substitute_type_params(arg, substitutions))
                    .collect();
                self.ctx.krate.types.intern(Type::Class { name, args })
            }
            Type::Function(function) => {
                let argument_list_rest = function
                    .rest
                    .filter(|index| index + 1 == function.params.len())
                    .filter(|index| {
                        function
                            .params
                            .get(*index)
                            .is_some_and(|param| self.is_argument_list_param(*param))
                    });
                let mut params: Vec<smelt_hir::TypeId> = function
                    .params
                    .iter()
                    .map(|param| self.substitute_type_params(*param, substitutions))
                    .collect();
                // An argument list instantiated at nothing (`unknown`: no
                // callback fixed it) is its bound, the erased rest LIST, as it
                // read before argument lists were kept: a scalar `unknown`
                // in a rest slot would read as one argument.
                if let Some(slot) = argument_list_rest.and_then(|index| params.get_mut(index))
                    && matches!(self.ctx.krate.types.get(*slot), Some(Type::Unknown))
                {
                    *slot = self.ctx.krate.types.intern(Type::List(*slot));
                }
                let return_ty = self.substitute_type_params(function.return_ty, substitutions);
                let mut rest = function.rest;
                let mut required_params = function.required_params;
                // An argument list bound to a tuple (`(...args: A) => R` with
                // `A := [X, Y]`) is the fixed-arity `(x: X, y: Y) => R`, as
                // TypeScript reads it and as a tuple rest annotation lowers
                // (`lowering/tuple_rest.rs`).
                if let Some(index) = rest.filter(|index| index + 1 == params.len())
                    && let Some(elements) = params
                        .get(index)
                        .and_then(|rest_ty| self.fixed_tuple_rest_elements(*rest_ty))
                {
                    params.truncate(index);
                    required_params = Some(
                        index
                            + elements
                                .iter()
                                .take_while(|element| {
                                    !matches!(
                                        self.ctx.krate.types.get(**element),
                                        Some(Type::Optional(..))
                                    )
                                })
                                .count(),
                    );
                    params.extend(elements);
                    rest = None;
                }
                self.ctx.krate.types.intern(Type::Function(FunctionType {
                    params,
                    return_ty,
                    rest,
                    required_params,
                    ..function
                }))
            }
            Type::Future(item) => {
                let item = self.substitute_type_params(item, substitutions);
                self.ctx.krate.types.intern(Type::Future(item))
            }
            Type::Generator {
                is_async,
                yield_ty,
                return_ty,
                next_ty,
            } => {
                let yield_ty = self.substitute_type_params(yield_ty, substitutions);
                let return_ty = self.substitute_type_params(return_ty, substitutions);
                let next_ty = self.substitute_type_params(next_ty, substitutions);
                self.ctx.krate.types.intern(Type::Generator {
                    is_async,
                    yield_ty,
                    return_ty,
                    next_ty,
                })
            }
            Type::GeneratorResult {
                yield_ty,
                return_ty,
            } => {
                let yield_ty = self.substitute_type_params(yield_ty, substitutions);
                let return_ty = self.substitute_type_params(return_ty, substitutions);
                self.ctx.krate.types.intern(Type::GeneratorResult {
                    yield_ty,
                    return_ty,
                })
            }
            // Substituted position by position and left unevaluated: only
            // `ty/deferred_index.rs` evaluates, after it has read the keys a
            // call spells.
            Type::IndexedAccess { object, index } => {
                let object = self.substitute_type_params(object, substitutions);
                let index = self.substitute_type_params(index, substitutions);
                self.ctx
                    .krate
                    .types
                    .intern(Type::IndexedAccess { object, index })
            }
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::Float
            | Type::String
            | Type::Variants(_)
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
            | Type::Unknown
            | Type::PyValue
            | Type::Never
            | Type::None(_) => ty,
        }
    }

    /// Whether no value is of type `ty`: it is `never`, or an object type or a
    /// tuple that requires a property or an item of such a type.
    ///
    /// Behavior: an arm of a union that a type argument leaves without a value
    /// (`{ matched: true; value: T }` at `never`) is no arm a value can be in.
    /// Type preservation: `State<never>` is then the arms that remain, which
    /// name every value it has, and nothing in it is stored erased.
    ///
    /// `judging` holds the declarations above `ty`. One met again, at whatever
    /// arguments, answers no: its other properties decide, and an argument that
    /// grows with each turn ends there.
    fn has_no_value(
        &mut self,
        ty: smelt_hir::TypeId,
        judging: &mut Vec<smelt_hir::Symbol>,
    ) -> bool {
        match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::Never) => true,
            Some(Type::Mapped(base)) => self.has_no_value(base, judging),
            Some(Type::Tuple(items)) => items.iter().any(|item| self.has_no_value(*item, judging)),
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.has_no_value(*arm, judging)),
            // A class instance is made by its constructor, whatever it declares.
            Some(Type::Class { name, args }) if self.class_by_symbol(name).is_none() => {
                if !args.iter().any(|arg| self.type_mentions_never(*arg)) || judging.contains(&name)
                {
                    return false;
                }
                let Some((fields, substitutions)) = self.find_interface(name).map(|shape| {
                    let bound = shape.type_params.iter().map(|param| param.name).zip(args);
                    (shape.fields.clone(), bound.collect::<HashMap<_, _>>())
                }) else {
                    return false;
                };
                judging.push(name);
                let has_none = fields.iter().any(|field| {
                    let held = self.substitute_type_params(field.ty, &substitutions);
                    !field.optional && self.has_no_value(held, judging)
                });
                judging.pop();
                has_none
            }
            _ => false,
        }
    }

    /// Substitute type parameters through interface fields.
    pub(in crate::lowering) fn substituted_fields(
        &mut self,
        fields: &[Field],
        substitutions: &HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> Vec<Field> {
        fields
            .iter()
            .cloned()
            .map(|mut field| {
                field.ty = self.substitute_type_params(field.ty, substitutions);
                field
            })
            .collect()
    }

    /// Substitute type parameters through interface method signatures.
    pub(in crate::lowering) fn substituted_methods(
        &mut self,
        methods: &[MethodSig],
        substitutions: &HashMap<smelt_hir::Symbol, smelt_hir::TypeId>,
    ) -> Vec<MethodSig> {
        methods
            .iter()
            .cloned()
            .map(|mut method| {
                method.return_ty = self.substitute_type_params(method.return_ty, substitutions);
                for param in &mut method.params {
                    param.ty = self.substitute_type_params(param.ty, substitutions);
                }
                method
            })
            .collect()
    }
}

/// The fresh parameters of callable views (`callable_params.rs`), declared
/// with the scope that pushes them.
impl ModuleBuilder<'_> {
    /// The fresh parameters of the view of the declared parameter `param`:
    /// rendered `{F}Args` and `{F}Ret`, keyed by the parameter's own identity
    /// so they are never shared with another declaration's, and spelled
    /// `{F}$args` / `{F}$ret` in scope, which no source reference can name.
    pub(in crate::lowering) fn callable_parts(
        &mut self,
        param: &oxc::ast::ast::TSTypeParameter<'_>,
    ) -> CallableParts {
        let declared = self.intern_declared_type_param(param);
        let spelling = param.name.name.as_str();
        let mut part = |suffix: &str, rendered: &str| {
            let key = format!("{declared:?}\u{1f}{suffix}");
            let name = self
                .ctx
                .krate
                .symbols
                .intern_rendered(&key, &format!("{spelling}{rendered}"));
            self.ctx
                .krate
                .names
                .record(name, Self::callable_part_scope_key(spelling, suffix));
            name
        };
        CallableParts {
            arguments: part("args", "Args"),
            returned: part("ret", "Ret"),
        }
    }

    /// The scope key of one part of a view of the parameter spelled `spelling`.
    pub(in crate::lowering) fn callable_part_scope_key(spelling: &str, suffix: &str) -> String {
        format!("{spelling}${suffix}")
    }
}
