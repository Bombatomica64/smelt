//! Function signature predeclaration: overload signatures, forward function
//! types and predeclared function items, so a body can call a function declared
//! further down.

use super::super::checker_types::iterator_shape::{
    arrow_returned_spans, returned_expression_spans,
};
use super::super::support::is_implemented_overload_signature;
use super::super::{AssertionNarrowing, ModuleBuilder, RestParam};
use crate::{CloserResults, OverloadSignature, SmeltError};
use oxc::ast::ast::{BindingPattern, Declaration, Expression, Program, Statement};
use oxc::span::GetSpan;
use smelt_hir::{ErasureReason, Function, FunctionOwner, FunctionType, Item, Param, Step, Type};
use smelt_ts_model::TsTypeKind;
use smelt_ts_model::model::TsDeferredKind;
use std::collections::HashSet;

impl ModuleBuilder<'_> {
    /// Drop imported overloads shadowed by implementations in the current module.
    ///
    /// Overload signatures are valid only for their concrete implementation.
    /// Because the builder carries visible items across files, a local helper
    /// with the same name as an imported overloaded function must not inherit
    /// that imported function's return surface.
    pub(in crate::lowering) fn shadow_cross_module_overloads(
        &mut self,
        implemented_functions: &HashSet<String>,
    ) {
        self.functions.shadow_implementations(implemented_functions);
    }

    /// Collect TypeScript overload signatures for concrete implementations.
    pub(in crate::lowering) fn collect_overload_signatures(
        &mut self,
        program: &Program<'_>,
        implemented_functions: &HashSet<String>,
    ) {
        for statement in &program.body {
            match statement {
                Statement::FunctionDeclaration(function)
                    if is_implemented_overload_signature(function, implemented_functions) =>
                {
                    self.collect_overload_signature(function);
                }
                Statement::ExportDeclaration(export) => {
                    if let Declaration::FunctionDeclaration(function) = &export.declaration
                        && is_implemented_overload_signature(function, implemented_functions)
                    {
                        self.collect_overload_signature(function);
                    }
                }
                _ => {}
            }
        }
    }

    /// Collect one overload signature, skipping signatures outside the current type surface.
    pub(in crate::lowering) fn collect_overload_signature(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
    ) {
        let Some(id) = &function.id else {
            return;
        };
        if let Ok(signature) = self.overload_signature(function, None) {
            let name = id.name.as_str();
            self.functions.push_overload(name.to_owned(), signature);
            let declared = self.functions.overloads(name).cloned().unwrap_or_default();
            self.publish_export(|ctx| &mut ctx.overloads, name, declared);
        }
    }

    /// Lower a TypeScript overload declaration into callable metadata.
    ///
    /// A function with a body may leave out the type of a parameter that has a
    /// default, and the return type: `lowered` is that function, with those its
    /// body was found to have.
    pub(in crate::lowering) fn overload_signature(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        lowered: Option<&Function>,
    ) -> Result<OverloadSignature, SmeltError> {
        let mut type_params = self.push_function_type_parameter_scope(
            function.type_parameters.as_deref(),
            crate::lowering::ty::element_params::FunctionSignature::of_function(function),
        )?;
        match self.push_hoisted_return_type_params(function.return_type.as_deref()) {
            Ok(hoisted) => type_params.extend(hoisted),
            Err(error) => {
                self.pop_type_parameter_scope();
                return Err(error);
            }
        }
        let result = (|| {
            let mut params = Vec::new();
            let annotated = function.params.items.iter();
            let deferred_params = annotated
                .map(|param| self.deferred_return_type(param.type_annotation.as_deref()?))
                .collect();
            for (index, param) in function.params.items.iter().enumerate() {
                if param.type_annotation.is_none()
                    && let Some(found) = lowered.and_then(|lowered| lowered.params.get(index))
                {
                    params.push(found.ty);
                    continue;
                }
                let annotation = param.type_annotation.as_ref().ok_or_else(|| {
                    SmeltError::unsupported(
                        self.span(param.span.start, param.span.end),
                        "overload parameters must have explicit type annotations",
                    )
                })?;
                params.push(self.ts_type_to_hir(&annotation.type_annotation)?);
            }
            if let Some(rest) = &function.params.rest {
                let annotation = rest.type_annotation.as_ref().ok_or_else(|| {
                    SmeltError::unsupported(
                        self.span(rest.span.start, rest.span.end),
                        "overload rest parameters must have explicit type annotations",
                    )
                })?;
                let rest_ty = self.ts_type_to_hir(&annotation.type_annotation)?;
                params.push(self.type_param_constraint_or_self(rest_ty));
            }
            // An ASSERTION overload (`asserts condition`) returns void at runtime,
            // exactly as `function_declaration` records for the implementation
            // signature. Lowering the annotation structurally instead yields `Bool`
            // (a `TSTypePredicate` is boolean-shaped), and the selected overload's
            // return type is what types the call's destination — so the call site
            // ended up with a `Bool` destination for a `None`-returning function and
            // the emitter dropped the call altogether, silently evaluating only its
            // arguments. es-toolkit `invariant` is exactly that shape: two `asserts
            // condition` overloads plus an implementation, and all four of its specs
            // saw a call that never happened.
            //
            // A `value is T` PREDICATE overload keeps `Bool`: a type predicate really
            // does return a boolean, and its callers read that boolean.
            let assertion_return = function
                .return_type
                .as_ref()
                .and_then(|annotation| self.assertion_return_type(&annotation.type_annotation))
                .transpose()?;
            // The return is also lowered for the calls that select this
            // overload, with an indexed access over a type parameter kept for
            // each call to evaluate (`ty/deferred_index.rs`).
            let (return_ty, deferred_return) = if assertion_return.is_some() {
                (self.ctx.krate.types.intern(Type::UNDEFINED), None)
            } else {
                function
                    .return_type
                    .as_ref()
                    .map(|annotation| self.overload_return_types(annotation))
                    .transpose()?
                    .or_else(|| lowered.map(|lowered| (lowered.return_ty, None)))
                    .ok_or_else(|| {
                        SmeltError::unsupported(
                            self.span(function.span.start, function.span.end),
                            "overload declarations must have explicit return types",
                        )
                    })?
            };
            let name_start = function.id.as_ref().map_or(0, |id| id.span.start);
            Ok(OverloadSignature {
                declared_at: (self.path.clone(), name_start),
                type_params,
                params,
                rest: function
                    .params
                    .rest
                    .as_ref()
                    .map(|_| function.params.items.len()),
                required_params: Some(Self::required_parameter_count(&function.params)),
                return_ty,
                deferred_return,
                deferred_params,
                accesses: Vec::new(),
                is_async: function.r#async,
                param_names: function
                    .params
                    .items
                    .iter()
                    .map(|param| match &param.pattern {
                        BindingPattern::BindingIdentifier(binding) => {
                            Some(binding.name.to_string())
                        }
                        _ => None,
                    })
                    .collect(),
                bindings: Vec::new(),
                keeps_arity: false,
                closer_results: CloserResults::None,
                read_by_key: Vec::new(),
                by_argument: Vec::new(),
                given: Vec::new(),
            })
        })();
        self.pop_type_parameter_scope();
        result
    }

    /// Collect top-level function signatures before lowering function bodies.
    pub(in crate::lowering) fn collect_forward_function_types(
        &mut self,
        program: &Program<'_>,
        implemented_functions: &HashSet<String>,
    ) {
        for statement in &program.body {
            match statement {
                Statement::FunctionDeclaration(function) => {
                    if function.declare {
                        self.declare_ambient_function(function);
                        continue;
                    }
                    if is_implemented_overload_signature(function, implemented_functions) {
                        continue;
                    }
                    self.collect_forward_function_type(function);
                }
                Statement::ExportDeclaration(export) => {
                    let Declaration::FunctionDeclaration(function) = &export.declaration else {
                        continue;
                    };
                    if function.declare {
                        self.declare_ambient_function(function);
                        continue;
                    }
                    if is_implemented_overload_signature(function, implemented_functions) {
                        continue;
                    }
                    self.collect_forward_function_type(function);
                }
                _ => {}
            }
        }
    }

    /// Record `declare function f(..)`: like `declare const f`, it says the host
    /// provides `f`, so `f` is read from the global object at its declared type.
    ///
    /// The type of a generic or overloaded one is not one function type, and
    /// its value is called as it is.
    fn declare_ambient_function(&mut self, function: &oxc::ast::ast::Function<'_>) {
        let Some(id) = &function.id else {
            return;
        };
        let name = id.name.as_str();
        let overloaded = !self.ambient_value_declarations.insert(name.to_owned());
        let declared = (!overloaded && function.type_parameters.is_none())
            .then(|| self.forward_function_type(function, name).ok())
            .flatten();
        let ty = match declared {
            Some((_, ty, _)) => ty,
            None => self.erase_with(ErasureReason::ByName, "ambient function"),
        };
        self.module_globals.insert(name.to_owned(), ty);
    }

    /// Collect one function declaration signature for hoisted callback references.
    pub(in crate::lowering) fn collect_forward_function_type(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
    ) {
        let Some(id) = &function.id else {
            return;
        };
        let Ok(_type_params) = self.push_function_type_parameter_scope(
            function.type_parameters.as_deref(),
            crate::lowering::ty::element_params::FunctionSignature::of_function(function),
        ) else {
            return;
        };
        if self
            .push_hoisted_return_type_params(function.return_type.as_deref())
            .is_err()
        {
            self.pop_type_parameter_scope();
            return;
        }
        let result = self.forward_function_type(function, id.name.as_str());
        self.pop_type_parameter_scope();
        if let Ok((symbol, ty, rest)) = result {
            self.functions
                .set_forward_type(id.name.to_string(), symbol, ty);
            if let Some(rest) = rest {
                self.functions.set_rest(id.name.to_string(), rest);
                self.publish_export(|ctx| &mut ctx.function_rests, id.name.to_string(), rest);
            }
        }
    }

    /// Build the callable type for a forward function declaration.
    pub(in crate::lowering) fn forward_function_type(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
    ) -> Result<(smelt_hir::Symbol, smelt_hir::TypeId, Option<RestParam>), SmeltError> {
        let name = self.intern_source_name(name_text);
        let mut params = Vec::new();
        let arguments_list = self.arguments_list_type(function);
        if arguments_list.is_none() {
            for (index, param) in function.params.items.iter().enumerate() {
                let ty = self.function_parameter_type(param)?;
                params.push(self.overload_omitted_param_type(name_text, index, param, ty));
            }
        }
        let rest = if let Some(list_ty) = arguments_list {
            params.push(list_ty);
            let (_, item_ty) = self.rest_param_array_type(list_ty)?;
            Some(RestParam { index: 0, item_ty })
        } else if let Some(rest) = &function.params.rest {
            let Some(annotation) = &rest.type_annotation else {
                return Err(SmeltError::unsupported(
                    self.span(rest.span.start, rest.span.end),
                    "rest function parameters must have explicit array type annotations",
                ));
            };
            let ty = self.ts_type_to_hir(&annotation.type_annotation)?;
            // A fixed-width tuple rest is fixed parameters (`lowering::tuple_rest`).
            if let Some(elements) = self.fixed_tuple_rest_elements(ty) {
                params.extend(elements);
                None
            } else {
                let (ty, item_ty) = self.rest_param_array_type(ty).map_err(|_error| {
                    SmeltError::unsupported(
                        self.span(rest.span.start, rest.span.end),
                        "rest function parameter type must be an array type",
                    )
                })?;
                let index = params.len();
                params.push(ty);
                Some(RestParam { index, item_ty })
            }
        } else {
            None
        };
        let return_ty = self
            .function_return_type_or_overload(function, name_text)
            .ok()
            .or_else(|| self.body_return_type(function, name_text))
            .or_else(|| {
                self.checker_declaration_return_type(
                    function,
                    function.id.as_ref().map(|id| id.span),
                )
            })
            .unwrap_or_else(|| {
                let span = self.span(function.span.start, function.span.end);
                self.erase_at(ErasureReason::MissingAnnotation, span, "function return")
            });
        let mutable_params = self.mutable_params_from_returned_tuple_state(&params, return_ty);
        let ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            rest: rest.map(|rest| rest.index),
            mutable_params,
            is_async: function.r#async,
            ..FunctionType::new(params, return_ty)
        }));
        Ok((name, ty, rest))
    }

    /// Resolve a function return type from its annotation or implementation overloads.
    pub(in crate::lowering) fn function_return_type_or_overload(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        if let Some(return_ty) =
            self.function_return_type_annotation_or_overload(function, name_text)?
        {
            return Ok(return_ty);
        }
        Err(SmeltError::unsupported(
            self.span(function.span.start, function.span.end),
            "function declarations must have an explicit return type",
        ))
    }

    /// The return an unannotated overload implementation is lowered at.
    ///
    /// One Rust return type cannot be both an array and an object map, so when
    /// the overloads disagree between those shapes the value is a real dynamic
    /// boundary: which one a call produces depends on its run-time argument
    /// (`all(promises)` over an array or a record). Otherwise the implementation
    /// keeps the last overload's return.
    fn overload_implementation_return(
        &mut self,
        name_text: &str,
        last_return: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let shape = |builder: &Self, ty: smelt_hir::TypeId| {
            let settled = match builder.ctx.krate.types.get(ty) {
                Some(Type::Future(inner)) => *inner,
                _ => ty,
            };
            match builder.ctx.krate.types.get(settled) {
                Some(Type::List(_) | Type::Tuple(_)) => Some(false),
                Some(Type::Dict(..)) => Some(true),
                _ => None,
            }
        };
        let returns = self
            .functions
            .overloads(name_text)
            .map_or_default(|signatures| {
                signatures
                    .iter()
                    .map(|signature| signature.return_ty)
                    .collect::<Vec<_>>()
            });
        let is_async = matches!(self.ctx.krate.types.get(last_return), Some(Type::Future(_)));
        let shapes = returns
            .iter()
            .filter_map(|ty| shape(self, *ty))
            .collect::<Vec<_>>();
        if !(shapes.contains(&true) && shapes.contains(&false)) {
            return last_return;
        }
        // The overload returns as one union, each arm at its awaited type.
        let arms = returns
            .iter()
            .map(|ty| match self.ctx.krate.types.get(*ty) {
                Some(Type::Future(inner)) => *inner,
                _ => *ty,
            })
            .collect::<Vec<_>>();
        let joined = self.ctx.krate.types.intern(Type::Union(arms));
        if is_async {
            self.ctx.krate.types.intern(Type::Future(joined))
        } else {
            joined
        }
    }

    /// Resolve an optional function return annotation or implementation overload.
    pub(in crate::lowering) fn function_return_type_annotation_or_overload(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
    ) -> Result<Option<smelt_hir::TypeId>, SmeltError> {
        if let Some(return_type) = &function.return_type {
            let declared =
                self.function_return_annotation_type(function, &return_type.type_annotation)?;
            // A function returning an any-written local by name returns its
            // erased elements (see `lowering::any_written_locals`).
            if self.any_written_returns.contains(&function.span.start) {
                let span = self.span(return_type.span.start, return_type.span.end);
                return Ok(Some(self.erased_element_type(declared, span)));
            }
            if function.r#async || function.generator {
                return Ok(Some(declared));
            }
            let returned = returned_expression_spans(function);
            let annotation = return_type.type_annotation.span();
            return Ok(Some(self.unrelated_return(&returned, annotation, declared)));
        }
        if let Some(signature) = self.functions.last_overload(name_text) {
            let last_return = signature.return_ty;
            if signature.deferred_return.is_some() {
                // The overload's own record of this erasure moved to where it
                // erases something (`ty/deferred_index.rs`): here, the
                // implementation is emitted with the access erased.
                let span = self.span(function.span.start, function.span.end);
                let _erased = self.erase_at(
                    ErasureReason::TypeLevel,
                    span,
                    "indexed access in the overload return an implementation inherits",
                );
            }
            return Ok(Some(
                self.overload_implementation_return(name_text, last_return),
            ));
        }
        Ok(None)
    }

    /// The type `arrow` returns where its annotation lowers to `declared`
    /// ([`Self::unrelated_return`]).
    pub(in crate::lowering) fn annotated_arrow_return(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'_>,
        annotation: &oxc::ast::ast::TSType<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let declared = self.body_answer_type(annotation, || arrow_returned_spans(arrow))?;
        if arrow.r#async {
            return Ok(declared);
        }
        let returned = arrow_returned_spans(arrow);
        Ok(self.unrelated_return(&returned, annotation.span(), declared))
    }

    /// What a function returns when its annotation says nothing about the values it
    /// returns: the union of the types they have; `declared` otherwise. `returned` are
    /// the expressions it returns, and `annotation` is where its return is declared.
    ///
    /// ```ts
    /// function sumOf<T extends bigint[] | number[]>(data: T): T[number] {
    ///   let out = typeof data[0] === "bigint" ? 0n : 0;
    ///   for (const value of data) out += value; // @ts-expect-error
    ///   return out;
    /// }
    /// ```
    ///
    /// returns the number `0` for an empty `bigint[]`. No concrete type is
    /// assignable to a type parameter, so TypeScript let the `return` through
    /// unchecked and the declaration says nothing about the value.
    ///
    /// Nor is one to a conditional type that is still open, where `declared` is erased:
    ///
    /// ```ts
    /// function words<S extends string>(text: S): string extends S ? string[] : Words<S> {
    ///   const found: string[] = text.split(" "); // @ts-expect-error
    ///   return found;
    /// }
    /// ```
    ///
    /// A `found as Words<S>` is of the open type itself, so the return stays erased: such
    /// a cast may be false. An object may have more than its type says, and stays too.
    fn unrelated_return(
        &mut self,
        returned: &[(u32, u32)],
        annotation: oxc::span::Span,
        declared: smelt_hir::TypeId,
    ) -> smelt_hir::TypeId {
        let is_open = match self.ctx.krate.types.get(declared) {
            Some(Type::TypeParam { .. } | Type::Mapped(_)) => false,
            Some(Type::Unknown) if self.annotates_open_condition(annotation) => true,
            _ => return declared,
        };
        let mut arms = Vec::new();
        for (start, end) in returned {
            let ty = self
                .ts_facts
                .and_then(|facts| facts.type_id_at(&self.path, *start, *end))
                .and_then(|id| self.checker_type_spelled(id));
            match ty {
                Some(ty)
                    if !(self.type_mentions_unknown(ty)
                        || self.type_mentions_type_param(ty)
                        || self.type_mentions_void(ty)
                        || is_open && self.type_holds_object(ty)) =>
                {
                    match self.ctx.krate.types.get(ty).cloned() {
                        Some(Type::Union(items)) => arms.extend(items),
                        _ => arms.push(ty),
                    }
                }
                _ => return declared,
            }
        }
        arms.sort_unstable_by_key(|arm| arm.0);
        arms.dedup();
        match arms.as_slice() {
            [] => declared,
            [only] => *only,
            _ => self.ctx.krate.types.intern(Type::Union(arms)),
        }
    }

    /// Whether the checker leaves the type written at `annotation` a conditional type.
    fn annotates_open_condition(&self, annotation: oxc::span::Span) -> bool {
        self.ts_facts
            .and_then(|facts| facts.type_node_at(&self.path, annotation.start, annotation.end))
            .is_some_and(|ty| matches!(ty.kind, TsTypeKind::Deferred(TsDeferredKind::Conditional)))
    }

    /// Whether a value of type `ty` may be or hold an object with properties.
    fn type_holds_object(&self, ty: smelt_hir::TypeId) -> bool {
        self.ctx.krate.types.search(ty, |_, kind| match kind {
            Type::List(_) | Type::Tuple(_) | Type::Optional(..) | Type::Union(_) => Step::Into,
            Type::Bool
            | Type::Float
            | Type::BigInt
            | Type::String
            | Type::Symbol
            | Type::None(_) => Step::Past,
            _ => Step::Found,
        })
    }

    /// Reserve HIR item slots for hoisted top-level function declarations.
    pub(in crate::lowering) fn predeclare_function_items(
        &mut self,
        program: &Program<'_>,
        implemented_functions: &HashSet<String>,
        errors: &mut Vec<SmeltError>,
    ) {
        for statement in &program.body {
            match statement {
                Statement::FunctionDeclaration(function) => {
                    if function.declare
                        || is_implemented_overload_signature(function, implemented_functions)
                    {
                        continue;
                    }
                    if let Err(error) = self.predeclare_function_item(function) {
                        errors.push(error);
                    }
                }
                Statement::ExportDeclaration(export) => {
                    let Declaration::FunctionDeclaration(function) = &export.declaration else {
                        continue;
                    };
                    if function.declare
                        || is_implemented_overload_signature(function, implemented_functions)
                    {
                        continue;
                    }
                    if let Err(error) = self.predeclare_function_item(function) {
                        errors.push(error);
                    }
                }
                _ => {}
            }
        }
    }

    /// Reserve one function item with its callable signature and no body yet.
    pub(in crate::lowering) fn predeclare_function_item(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
    ) -> Result<(), SmeltError> {
        let id = function.id.as_ref().ok_or_else(|| {
            SmeltError::unsupported(
                self.span(function.span.start, function.span.end),
                "anonymous function declarations are not lowered yet",
            )
        })?;
        if self.scope.has_function_item(id.name.as_str()) {
            return Ok(());
        }
        // A constructor function becomes a synthesized class, so it gets no
        // callable function item to shadow the class binding.
        if self.classes.is_constructor_function(id.name.as_str()) {
            return Ok(());
        }
        let mut type_params = self.push_function_type_parameter_scope(
            function.type_parameters.as_deref(),
            crate::lowering::ty::element_params::FunctionSignature::of_function(function),
        )?;
        match self.push_hoisted_return_type_params(function.return_type.as_deref()) {
            Ok(hoisted) => type_params.extend(hoisted),
            Err(error) => {
                self.pop_type_parameter_scope();
                return Err(error);
            }
        }
        let predicate_return = function
            .return_type
            .as_ref()
            .and_then(|annotation| self.predicate_return_type(&annotation.type_annotation))
            .transpose();
        let result = self.predeclared_function(function, id.name.as_str(), type_params);
        // What a call of this item reads its result from, when the declared
        // return indexes a type parameter (`ty/deferred_index.rs`).
        let deferred_return = function
            .return_type
            .as_ref()
            .and_then(|annotation| self.deferred_return_type(annotation));
        let returns_date = result
            .as_ref()
            .is_ok_and(|predeclared| self.type_is_known_date_value(predeclared.return_ty));
        self.pop_type_parameter_scope();
        let item = self.declare_item(id.name.as_str(), Item::Function(result?));
        if let Some(deferred_return) = deferred_return {
            self.ctx.deferred_returns.insert(item, deferred_return);
        }
        if returns_date {
            self.ctx.date_returning_functions.insert(item);
        }
        if let Ok(Some((parameter_name, target))) = predicate_return
            && let Some(param_index) = function.params.items.iter().position(|param| {
                matches!(
                    &param.pattern,
                    BindingPattern::BindingIdentifier(binding)
                        if binding.name.as_str() == parameter_name
                )
            })
        {
            self.functions.set_predicate(
                id.name.to_string(),
                AssertionNarrowing {
                    param_index,
                    target,
                },
            );
        }
        self.items.insert(id.name.to_string(), item);
        self.scope.register_function_item(id.name.to_string(), item);
        Ok(())
    }

    /// Build the body-less function item used by declaration hoisting.
    ///
    /// A later parameter's default initializer may reference an earlier
    /// parameter (`function f(array, value, end = array.length)`), so each
    /// parameter binding is registered as a local before the next parameter's
    /// type (and any default initializer it lowers) is inferred. The local
    /// scope is saved and restored around the loop because this prepass runs
    /// before the function body is lowered and must not leak parameter bindings
    /// into the surrounding module scope.
    pub(in crate::lowering) fn predeclared_function(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        name_text: &str,
        type_params: Vec<smelt_hir::TypeParamDef>,
    ) -> Result<Function, SmeltError> {
        let name = self.intern_source_name(name_text);
        let mut params = Vec::new();
        let arguments_list = self.arguments_list_type(function);
        let declared = if arguments_list.is_some() {
            &[][..]
        } else {
            &function.params.items[..]
        };
        self.with_empty_lexical_scope(|this| {
            for (index, param) in declared.iter().enumerate() {
                let ty = this.function_parameter_type(param)?;
                let ty = this.overload_omitted_param_type(name_text, index, param, ty);
                let local = smelt_hir::LocalId(u32::try_from(index).unwrap_or(u32::MAX));
                let (param_name, span) =
                    if let BindingPattern::BindingIdentifier(binding) = &param.pattern {
                        this.scope.bind(binding.name.to_string(), local);
                        (
                            this.intern_source_name(binding.name.as_str()),
                            this.span(binding.span.start, binding.span.end),
                        )
                    } else {
                        (
                            this.intern_source_name(&format!("__param{index}")),
                            this.span(param.span.start, param.span.end),
                        )
                    };
                params.push(Param {
                    name: param_name,
                    local,
                    ty,
                    span,
                });
            }
            Ok::<_, SmeltError>(())
        })?;
        let mut rest_index = None;
        if let Some(list_ty) = arguments_list {
            let (_, item_ty) = self.rest_param_array_type(list_ty)?;
            let rest_param = RestParam { index: 0, item_ty };
            rest_index = Some(0);
            self.functions.set_rest(name_text.to_owned(), rest_param);
            self.publish_export(
                |ctx| &mut ctx.function_rests,
                name_text.to_owned(),
                rest_param,
            );
            params.push(Param {
                name: self.intern_synthesized_name(
                    crate::lowering::arguments_forwarding::ARGUMENTS_LIST_NAME,
                ),
                local: smelt_hir::LocalId(0),
                ty: list_ty,
                span: self.span(function.span.start, function.span.end),
            });
        } else if let Some(rest) = &function.params.rest {
            let BindingPattern::BindingIdentifier(binding) = &rest.rest.argument else {
                return Err(SmeltError::unsupported(
                    self.span(rest.span.start, rest.span.end),
                    "destructured rest parameters need rest binding lowering",
                ));
            };
            let Some(annotation) = &rest.type_annotation else {
                return Err(SmeltError::unsupported(
                    self.span(rest.span.start, rest.span.end),
                    "rest function parameters must have explicit array type annotations",
                ));
            };
            let ty = self.ts_type_to_hir(&annotation.type_annotation)?;
            // A fixed-width tuple rest is fixed parameters, named as the
            // function body names them (`lowering::tuple_rest`).
            if let Some(elements) = self.fixed_tuple_rest_elements(ty) {
                for (offset, element) in elements.into_iter().enumerate() {
                    let index = params.len();
                    params.push(Param {
                        name: self.intern_source_name(&format!("{}__{offset}", binding.name)),
                        local: smelt_hir::LocalId(u32::try_from(index).unwrap_or(u32::MAX)),
                        ty: element,
                        span: self.span(binding.span.start, binding.span.end),
                    });
                }
            } else {
                let (ty, item_ty) = self.rest_param_array_type(ty).map_err(|_error| {
                    SmeltError::unsupported(
                        self.span(rest.span.start, rest.span.end),
                        "rest function parameter type must be an array type",
                    )
                })?;
                let index = params.len();
                rest_index = Some(index);
                let rest_param = RestParam { index, item_ty };
                self.functions.set_rest(name_text.to_owned(), rest_param);
                self.publish_export(
                    |ctx| &mut ctx.function_rests,
                    name_text.to_owned(),
                    rest_param,
                );
                params.push(Param {
                    name: self.intern_source_name(binding.name.as_str()),
                    local: smelt_hir::LocalId(u32::try_from(index).unwrap_or(u32::MAX)),
                    ty,
                    span: self.span(binding.span.start, binding.span.end),
                });
            }
        }
        let return_ty = self
            .function_return_type_or_overload(function, name_text)
            .ok()
            .or_else(|| self.body_return_type(function, name_text))
            .or_else(|| {
                self.checker_declaration_return_type(
                    function,
                    function.id.as_ref().map(|id| id.span),
                )
            })
            .unwrap_or_else(|| {
                let span = self.span(function.span.start, function.span.end);
                self.erase_at(ErasureReason::MissingAnnotation, span, "function return")
            });
        let required_params = Self::required_parameter_count(&function.params);
        Ok(Function {
            name,
            span: self.span(function.span.start, function.span.end),
            type_params,
            params,
            rest: rest_index,
            required_params: Some(required_params),
            length: Some(Self::formal_parameters_function_length(&function.params)),
            return_ty,
            is_async: function.r#async,
            is_test: false,
            body: None,
            owner: FunctionOwner::Module,
        })
    }

    /// Export `export const alias = fn` (optionally `fn as Sig`) as the item
    /// `fn` itself, exactly like `export { fn as alias }`.
    ///
    /// The ordinary exported-const path makes an importer INLINE the const's
    /// initializer, and that initializer names a binding private to this
    /// module (`const _getQueryParam = (..) => ..; export const getQueryParam =
    /// _getQueryParam as ..` in Hono's `utils/url`), which the importing module
    /// cannot resolve — the call lowered to `undefined`. When the initializer
    /// is (a type-level wrapper around) a bare name bound to a function item,
    /// the const IS that function under a second name, so the alias is
    /// published as the item.
    pub(super) fn alias_exported_function_consts(
        &mut self,
        variable: &oxc::ast::ast::VariableDeclaration<'_>,
    ) {
        if !matches!(variable.kind, oxc::ast::ast::VariableDeclarationKind::Const) {
            return;
        }
        for declarator in &variable.declarations {
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                continue;
            };
            let Some(mut init) = declarator.init.as_ref() else {
                continue;
            };
            loop {
                init = match init {
                    Expression::ParenthesizedExpression(inner) => &inner.expression,
                    Expression::TSAsExpression(inner) => &inner.expression,
                    Expression::TSSatisfiesExpression(inner) => &inner.expression,
                    Expression::TSNonNullExpression(inner) => &inner.expression,
                    _ => break,
                };
            }
            let Expression::Identifier(target) = init else {
                continue;
            };
            let Some(item) = self.items.get(target.name.as_str()).copied() else {
                continue;
            };
            let is_function = self
                .ctx
                .krate
                .items
                .get(usize::try_from(item.0).unwrap_or(usize::MAX))
                .is_some_and(|candidate| matches!(candidate, Item::Function(_)));
            if !is_function {
                continue;
            }
            let exported = binding.name.as_str().to_owned();
            self.items.insert(exported, item);
        }
    }
}
