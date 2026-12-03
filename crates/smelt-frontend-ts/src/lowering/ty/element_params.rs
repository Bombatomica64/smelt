//! Array-constrained function type parameters, carried as their element type.
//!
//! # The rule
//!
//! A function type parameter whose constraint lowers to a list
//! (`T extends readonly unknown[]`, `T extends ReadonlyArray<X> | readonly []`,
//! `T extends number[]`) is generic over its ELEMENT: inside the declaration
//! the name `T` resolves to `List(T)`, and the parameter symbol `T` itself
//! stands for the element, constrained by the element of the declared
//! constraint (none for `unknown[]`: an `unknown` bound admits every type).
//! An element bounded by a concrete type (`T extends readonly number[]`) is
//! read as that type instead (`List(number)`), as a hand port writes it. `T[number]` then reads the element off the list like any
//! indexed access over an array (`ty/annotations.rs`), and `{ [K in keyof T]: F<T[K]> }`
//! is a list of `F<element>`.
//!
//! This is the signature a hand port writes: remeda's
//! `dropWhile<T extends IterableContainer>(data: T, predicate: (item: T[number], ..) => boolean): T[number][]`
//! is `fn drop_while<T>(data: Vec<T>, predicate: impl Fn(&T, ..) -> bool) -> Vec<T>`.
//! Without the rule `T[number]` is a type-level operator over a free
//! parameter, which neither Smelt nor the checker can evaluate at the
//! declaration, so it erased, and with it every value read out of `data`.
//!
//! # Requirements
//!
//! - Behaviour: none of the runtime operations change. A value of `T` is an
//!   array at run time whatever `T` is instantiated to, because its
//!   constraint says so, and the lowering already represents arrays and the
//!   tuples a caller may pass as lists of their element.
//! - Type preservation: `T[number]` keeps the element type each call
//!   instantiates (`number` for `dropWhile([1, 2], ..)`) instead of
//!   `unknown`; `T` keeps "list of that element".
//!
//! # Scope
//!
//! Function-like declarations and type aliases take the rule (see
//! [`ModuleBuilder::push_alias_type_parameter_scope`] for which aliases).
//!
//! A parameter that types a rest parameter or is spread into a tuple anywhere
//! in the signature (`<A extends any[]>(f: (...args: A) => R)`,
//! `zipped: ReadonlyArray<[...T]>`) is not carried: there it is a positional
//! TUPLE (an argument list, a row), whose positions have their own types, and
//! one element type would union them.
//!
//! A function's type parameters are bound per call by inference, which reads
//! the element straight off a list argument; an alias's by explicit
//! arguments. An explicit type argument for a carried parameter names the
//! whole list, so [`ModuleBuilder::type_argument_substitution`] peels it back
//! to the element (`HirCtx::element_carried_type_params`). Classes and
//! interfaces keep the plain scope: their instances carry their arguments
//! into struct layouts and constructor inference that read them unpeeled.

use std::collections::{HashMap, HashSet};

use oxc::ast::ast::{
    Argument, ArrowFunctionBody, ArrowFunctionExpression, BindingPattern, CallExpression, Expression, FormalParameters,
    Function, FunctionBody, IdentifierReference, TSIntersectionType, TSRestType, TSType,
    TSTypeAnnotation, TSTypeReference,
    TSTypeName, TSTypeParameterDeclaration,
};
use oxc::ast_visit::{Visit, walk};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::ty::callable_params::CallableUses;
use crate::lowering::ty::generics::ScopeReadings;
use crate::lowering::erasure::NotNewErasure;
use smelt_hir::{ErasureReason, Type, TypeId, TypeParamDef};

/// The value parameters and return annotation of a function-like declaration,
/// read to find the type parameters that type a rest parameter.
#[derive(Clone, Copy)]
pub(in crate::lowering) struct FunctionSignature<'s, 'a> {
    /// The declaration's own value parameters.
    pub(in crate::lowering) params: &'s FormalParameters<'a>,
    /// The declared return annotation, if any.
    pub(in crate::lowering) return_type: Option<&'s TSTypeAnnotation<'a>>,
    /// The body, read to find the argument lists it inspects; `None` for a
    /// bodyless signature.
    pub(in crate::lowering) body: Option<SignatureBody<'s, 'a>>,
}

/// The body of a function-like declaration: a function's block or an arrow's
/// block or expression.
#[derive(Clone, Copy)]
pub(in crate::lowering) enum SignatureBody<'s, 'a> {
    /// A `function` declaration or expression body.
    Function(&'s FunctionBody<'a>),
    /// An arrow function body.
    Arrow(&'s ArrowFunctionBody<'a>),
}

impl<'a> SignatureBody<'_, 'a> {
    /// Walk the body with `visitor`.
    fn visit_with(self, visitor: &mut impl Visit<'a>) {
        match self {
            Self::Function(body) => visitor.visit_function_body(body),
            Self::Arrow(body) => visitor.visit_arrow_function_body(body),
        }
    }
}

impl<'s, 'a> FunctionSignature<'s, 'a> {
    /// The signature of a function declaration or expression.
    pub(in crate::lowering) fn of_function(function: &'s Function<'a>) -> Self {
        Self {
            params: &function.params,
            return_type: function.return_type.as_deref(),
            body: function.body.as_deref().map(SignatureBody::Function),
        }
    }

    /// The signature of an arrow function.
    pub(in crate::lowering) fn of_arrow(arrow: &'s ArrowFunctionExpression<'a>) -> Self {
        Self {
            params: &arrow.params,
            return_type: arrow.return_type.as_deref(),
            body: Some(SignatureBody::Arrow(&arrow.body)),
        }
    }

    /// Names of the bare type references that annotate a rest parameter or
    /// are spread into a tuple type (`[...T]`) in this signature, its
    /// function-typed parameters and return included.
    fn rest_parameter_type_names(self) -> HashSet<String> {
        let mut finder = RestParameterTypes::default();
        finder.visit_formal_parameters(self.params);
        if let Some(return_type) = self.return_type {
            finder.visit_ts_type_annotation(return_type);
        }
        finder.names
    }

    /// Names of the type parameters that stand for a whole argument list
    /// (Rule A of `docs/design/variadic-callable-generics.md`): the bare
    /// references typing a rest parameter of a CALLABLE in this signature
    /// (`f: (...args: A) => R`, a returned `(...args: A) => R`), less the one
    /// typing the declaration's OWN rest parameter. A call site packs its own
    /// trailing arguments into the rest list, and packing them into a tuple
    /// instead is a call-lowering rule of its own, so a parameter that also
    /// types the own rest keeps the list reading.
    fn argument_list_type_names(self) -> HashSet<String> {
        let mut finder = RestParameterTypes::default();
        for item in &self.params.items {
            finder.visit_formal_parameter(item);
        }
        if let Some(rest) = &self.params.rest
            && let Some(annotation) = &rest.type_annotation
        {
            finder.visit_ts_type_annotation(annotation);
        }
        if let Some(return_type) = self.return_type {
            finder.visit_ts_type_annotation(return_type);
        }
        let mut own = RestParameterTypes::default();
        if let Some(rest) = &self.params.rest
            && let Some(annotation) = &rest.type_annotation
        {
            own.record_bare_reference(&annotation.type_annotation);
        }
        finder.names.retain(|name| !own.names.contains(name));
        let opaque = self.opaque_argument_lists();
        finder
            .names
            .retain(|name| !opaque.inspected.contains(name) && !opaque.bare_outside_rest.contains(name));
        finder.names
    }

    /// The type parameters whose argument-list VALUES the body inspects: a closure in the body declares `...args: A` or `...args:
    /// Parameters<F>` and reads `args` other than by passing it along whole
    /// (`f(...args)`, `f.apply(thisArg, args)`). An argument list is an opaque
    /// tuple with no positions, so `args.slice(0, n)`, `args.length` or
    /// `args[0]` keep the parameter's erased reading (Rule A of
    /// `docs/design/variadic-callable-generics.md`, "What stays a boundary").
    /// A shadowing name only over-reports, which erases more, never less.
    ///
    /// A list also stays erased where it is a value outside a rest slot: a
    /// `Parameters<F>` or a bare `A` typing anything but a rest parameter
    /// (`argsArr: Parameters<F>`, `let first: Parameters<F>[0]`), in the
    /// signature or the body. A rest binding is the one place an argument
    /// list is a value; anywhere else the callers' instantiation (a tuple)
    /// and an unlifted callee's (the erased list) would disagree.
    fn opaque_argument_lists(self) -> OpaqueArgumentLists {
        let mut finder = InspectedArgumentLists::default();
        let mut outside_rest = ListTypesOutsideRest::default();
        outside_rest.visit_formal_parameters(self.params);
        if let Some(return_type) = self.return_type {
            outside_rest.visit_ts_type_annotation(return_type);
        }
        if let Some(body) = self.body {
            body.visit_with(&mut finder);
            body.visit_with(&mut outside_rest);
        }
        finder.inspected.extend(outside_rest.parameters_of);
        OpaqueArgumentLists {
            inspected: finder.inspected,
            bare_outside_rest: outside_rest.bare,
        }
    }

    /// What this signature does with its callable-bounded parameters (Rule B
    /// of `docs/design/variadic-callable-generics.md`): the names that are a
    /// member of an intersection anywhere (`T & MemoizedFunction`, a callable
    /// RECORD, left undecomposed), and the names whose instantiated return the
    /// caller sees (named bare in the return annotation, or `ReturnType<F>`
    /// anywhere).
    fn callable_uses(self) -> CallableUses {
        let mut intersected = IntersectedTypes::default();
        intersected.visit_formal_parameters(self.params);
        let mut exposed = ExposedReturns::default();
        exposed.visit_formal_parameters(self.params);
        if let Some(return_type) = self.return_type {
            intersected.visit_ts_type_annotation(return_type);
            exposed.visit_ts_type_annotation(return_type);
            exposed.record_bare_names(&return_type.type_annotation);
        }
        CallableUses {
            intersected: intersected.names,
            exposed_returns: exposed.names,
            inspected: self.opaque_argument_lists().inspected,
        }
    }
}

/// Collects the names whose instantiated return a caller sees: each `F` read
/// as `ReturnType<F>`, and (through [`Self::record_bare_names`]) each bare
/// reference of a return annotation outside any type argument list.
#[derive(Default)]
struct ExposedReturns {
    /// The names found so far.
    names: HashSet<String>,
}

impl ExposedReturns {
    /// Record the bare references of `ty` that are not a type argument of
    /// another reference (`F`, `F | undefined`, `() => F`; not
    /// `DebouncedFunction<F>`, whose own members decide what it exposes).
    fn record_bare_names(&mut self, ty: &TSType<'_>) {
        match ty {
            TSType::TSTypeReference(reference) => {
                if reference.type_arguments.is_none()
                    && let TSTypeName::IdentifierReference(name) = &reference.type_name
                {
                    self.names.insert(name.name.to_string());
                }
            }
            TSType::TSUnionType(union) => {
                for member in &union.types {
                    self.record_bare_names(member);
                }
            }
            TSType::TSParenthesizedType(inner) => self.record_bare_names(&inner.type_annotation),
            TSType::TSFunctionType(function) => {
                self.record_bare_names(&function.return_type.type_annotation);
            }
            _ => {}
        }
    }
}

impl<'a> Visit<'a> for ExposedReturns {
    fn visit_ts_type_reference(&mut self, it: &TSTypeReference<'a>) {
        if let TSTypeName::IdentifierReference(name) = &it.type_name
            && name.name == "ReturnType"
            && let Some(arguments) = &it.type_arguments
            && let [TSType::TSTypeReference(argument)] = arguments.params.as_slice()
            && argument.type_arguments.is_none()
            && let TSTypeName::IdentifierReference(argument) = &argument.type_name
        {
            self.names.insert(argument.name.to_string());
        }
        walk::walk_ts_type_reference(self, it);
    }
}

/// The argument lists a declaration keeps opaque (see
/// [`FunctionSignature::opaque_argument_lists`]).
struct OpaqueArgumentLists {
    /// Lists the body inspects or that `Parameters<F>` spells outside a rest
    /// annotation: neither Rule A nor Rule B applies to them.
    inspected: HashSet<String>,
    /// Names spelled bare outside a rest annotation. An argument-list
    /// candidate (Rule A) among them stays a list; for a callable-bounded
    /// parameter a bare use (`func: F`) is its ordinary use, so Rule B ignores
    /// this set.
    bare_outside_rest: HashSet<String>,
}

/// Collects the names an argument-list type spells outside a rest annotation:
/// `F` for each `Parameters<F>`, and each bare reference, typing anything but a
/// rest parameter.
#[derive(Default)]
struct ListTypesOutsideRest {
    /// `F` of each `Parameters<F>` found.
    parameters_of: HashSet<String>,
    /// Each bare reference found.
    bare: HashSet<String>,
}

impl<'a> Visit<'a> for ListTypesOutsideRest {
    fn visit_formal_parameters(&mut self, it: &FormalParameters<'a>) {
        for item in &it.items {
            self.visit_formal_parameter(item);
        }
        // The rest annotation itself (`...args: A`, `...args: Parameters<F>`)
        // is the one position a list is a value; anything nested deeper in it
        // is not.
        if let Some(rest) = &it.rest
            && let Some(annotation) = &rest.type_annotation
            && InspectedArgumentLists::rest_list_name(&annotation.type_annotation).is_none()
        {
            self.visit_ts_type_annotation(annotation);
        }
    }

    fn visit_ts_type_reference(&mut self, it: &TSTypeReference<'a>) {
        if let TSTypeName::IdentifierReference(name) = &it.type_name {
            match &it.type_arguments {
                None => {
                    self.bare.insert(name.name.to_string());
                }
                Some(_) => {
                    if let Some(list) = InspectedArgumentLists::reference_list_name(it) {
                        self.parameters_of.insert(list);
                    }
                }
            }
        }
        walk::walk_ts_type_reference(self, it);
    }
}

/// Finds the argument-list parameters whose rest-bound values a body inspects
/// (see [`FunctionSignature::opaque_argument_lists`]).
#[derive(Default)]
struct InspectedArgumentLists {
    /// The type parameter names found inspected so far.
    inspected: HashSet<String>,
}

impl InspectedArgumentLists {
    /// The type parameter a rest annotation stands for as a whole list: `A`
    /// for a bare `A`, `F` for `Parameters<F>`.
    fn rest_list_name(annotation: &TSType<'_>) -> Option<String> {
        let TSType::TSTypeReference(reference) = annotation else {
            return None;
        };
        Self::reference_list_name(reference)
    }

    /// [`Self::rest_list_name`] of one type reference.
    fn reference_list_name(reference: &TSTypeReference<'_>) -> Option<String> {
        let TSTypeName::IdentifierReference(name) = &reference.type_name else {
            return None;
        };
        match &reference.type_arguments {
            None => Some(name.name.to_string()),
            Some(arguments) if name.name == "Parameters" => match arguments.params.as_slice() {
                [TSType::TSTypeReference(argument)] if argument.type_arguments.is_none() => {
                    match &argument.type_name {
                        TSTypeName::IdentifierReference(argument) => Some(argument.name.to_string()),
                        TSTypeName::QualifiedName(_) | TSTypeName::ThisExpression(_) => None,
                    }
                }
                _ => None,
            },
            Some(_) => None,
        }
    }

    /// Record `list` as inspected when `body` reads `binding` other than by
    /// passing it along whole.
    fn check_uses(&mut self, list: String, binding: &str, body: SignatureBody<'_, '_>) {
        let mut uses = ArgumentListUses {
            binding,
            inspected: false,
        };
        body.visit_with(&mut uses);
        if uses.inspected {
            self.inspected.insert(list);
        }
    }

    /// Check the rest parameter of a closure with `params` and `body`.
    fn check_closure(&mut self, params: &FormalParameters<'_>, body: SignatureBody<'_, '_>) {
        let Some(rest) = &params.rest else {
            return;
        };
        let (BindingPattern::BindingIdentifier(binding), Some(annotation)) =
            (&rest.rest.argument, &rest.type_annotation)
        else {
            return;
        };
        if let Some(list) = Self::rest_list_name(&annotation.type_annotation) {
            self.check_uses(list, binding.name.as_str(), body);
        }
    }
}

impl<'a> Visit<'a> for InspectedArgumentLists {
    fn visit_function(&mut self, it: &Function<'a>, flags: oxc::syntax::scope::ScopeFlags) {
        if let Some(body) = &it.body {
            self.check_closure(&it.params, SignatureBody::Function(body));
        }
        walk::walk_function(self, it, flags);
    }

    fn visit_arrow_function_expression(&mut self, it: &ArrowFunctionExpression<'a>) {
        self.check_closure(&it.params, SignatureBody::Arrow(&it.body));
        walk::walk_arrow_function_expression(self, it);
    }
}

/// Whether a body reads one rest binding other than by passing it along
/// whole: spread into a call (`f(...args)`) or handed to `apply` as its
/// argument array (`f.apply(thisArg, args)`).
struct ArgumentListUses<'n> {
    /// The rest binding's name.
    binding: &'n str,
    /// Whether an inspecting read was found.
    inspected: bool,
}

impl ArgumentListUses<'_> {
    /// Whether `expression` is a bare read of the binding.
    fn is_binding(&self, expression: &Expression<'_>) -> bool {
        matches!(expression, Expression::Identifier(identifier) if identifier.name == self.binding)
    }
}

impl<'a> Visit<'a> for ArgumentListUses<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        let is_apply = matches!(
            &it.callee,
            Expression::StaticMemberExpression(member) if member.property.name == "apply"
        );
        self.visit_expression(&it.callee);
        for (index, argument) in it.arguments.iter().enumerate() {
            let passed_whole = match argument {
                Argument::SpreadElement(spread) => self.is_binding(&spread.argument),
                _ => is_apply
                    && index == 1
                    && argument.as_expression().is_some_and(|value| self.is_binding(value)),
            };
            if !passed_whole {
                self.visit_argument(argument);
            }
        }
    }

    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if it.name == self.binding {
            self.inspected = true;
        }
    }
}

/// Collects the names of the bare type references that are members of an
/// intersection type.
#[derive(Default)]
struct IntersectedTypes {
    /// The names found so far.
    names: HashSet<String>,
}

impl<'a> Visit<'a> for IntersectedTypes {
    fn visit_ts_intersection_type(&mut self, it: &TSIntersectionType<'a>) {
        for member in &it.types {
            if let TSType::TSTypeReference(reference) = member
                && reference.type_arguments.is_none()
                && let TSTypeName::IdentifierReference(name) = &reference.type_name
            {
                self.names.insert(name.name.to_string());
            }
        }
        walk::walk_ts_intersection_type(self, it);
    }
}

/// Collects the names of the bare type references that annotate rest
/// parameters or are spread into tuple types: the type parameters used as
/// positional tuples.
#[derive(Default)]
struct RestParameterTypes {
    /// The names found so far.
    names: HashSet<String>,
}

impl RestParameterTypes {
    /// Record `ty` when it is a bare reference to a name.
    fn record_bare_reference(&mut self, ty: &TSType<'_>) {
        if let TSType::TSTypeReference(reference) = ty
            && reference.type_arguments.is_none()
            && let TSTypeName::IdentifierReference(name) = &reference.type_name
        {
            self.names.insert(name.name.to_string());
        }
    }
}

impl<'a> Visit<'a> for RestParameterTypes {
    fn visit_formal_parameters(&mut self, it: &FormalParameters<'a>) {
        if let Some(rest) = &it.rest
            && let Some(annotation) = &rest.type_annotation
        {
            self.record_bare_reference(&annotation.type_annotation);
        }
        walk::walk_formal_parameters(self, it);
    }

    fn visit_ts_rest_type(&mut self, it: &TSRestType<'a>) {
        self.record_bare_reference(&it.type_annotation);
        walk::walk_ts_rest_type(self, it);
    }
}

impl ModuleBuilder<'_> {
    /// Push the type-parameter scope of a FUNCTION-LIKE declaration, carrying
    /// every array-constrained parameter as its element (see the module docs).
    ///
    /// The declaration is first pushed as an ordinary scope, which decides
    /// which constraints are lists; when one is, that scope and the erasure
    /// records its constraints made are replaced by the carrying scope, so
    /// every parameter's bounds lower once, against the final meaning of its
    /// siblings. Pop it with [`Self::pop_type_parameter_scope`].
    pub(in crate::lowering) fn push_function_type_parameter_scope(
        &mut self,
        params: Option<&TSTypeParameterDeclaration<'_>>,
        signature: FunctionSignature<'_, '_>,
    ) -> Result<Vec<TypeParamDef>, SmeltError> {
        self.push_element_carrying_scope(
            params,
            &signature.rest_parameter_type_names(),
            &signature.argument_list_type_names(),
            Some(&signature.callable_uses()),
        )
    }

    /// Push the type-parameter scope of a type alias whose body is `body`,
    /// carrying every array-constrained parameter as its element.
    ///
    /// An alias is instantiated by explicit arguments wherever it is named,
    /// which [`Self::explicit_type_argument_binding`] peels to the element,
    /// so its body may read `T[number]` as the element as a function does.
    /// The caller keeps the plain scope for an alias that becomes an
    /// interface: those share their parameters with the class-default
    /// prepass (`collect_class_type_parameter_defaults`).
    pub(in crate::lowering) fn push_alias_type_parameter_scope(
        &mut self,
        params: Option<&TSTypeParameterDeclaration<'_>>,
        body: &TSType<'_>,
    ) -> Result<Vec<TypeParamDef>, SmeltError> {
        let mut finder = RestParameterTypes::default();
        finder.visit_ts_type(body);
        self.push_element_carrying_scope(params, &finder.names, &HashSet::new(), None)
    }

    /// Push `params`, carrying every array-constrained parameter not named in
    /// `argument_lists` as its element (see
    /// [`Self::push_function_type_parameter_scope`]), and reading each
    /// erased-element array parameter named in `callable_rests` as a whole
    /// argument list (Rule A of `docs/design/variadic-callable-generics.md`).
    /// With `decompose_callables` (what the signature does with each
    /// parameter), a callable-bounded parameter is decomposed into its
    /// argument list and return (Rule B, `ty/callable_params.rs`).
    fn push_element_carrying_scope(
        &mut self,
        params: Option<&TSTypeParameterDeclaration<'_>>,
        argument_lists: &HashSet<String>,
        callable_rests: &HashSet<String>,
        decompose_callables: Option<&CallableUses>,
    ) -> Result<Vec<TypeParamDef>, SmeltError> {
        let records_before = self.ctx.krate.erasures.len();
        let defs = self.push_type_parameter_scope(params)?;
        let Some(params) = params else {
            return Ok(defs);
        };
        let carried: HashMap<String, Option<TypeId>> = params
            .params
            .iter()
            .zip(&defs)
            .filter(|(param, _)| !argument_lists.contains(param.name.name.as_str()))
            .filter_map(|(param, def)| {
                let element = self.list_element_type(def.constraint?)?;
                Some((
                    param.name.name.to_string(),
                    self.concrete_element_bound(element),
                ))
            })
            .collect();
        let primitive = Self::primitive_bounded_params(params, &defs);
        let whole_lists: HashSet<String> = params
            .params
            .iter()
            .zip(&defs)
            .filter(|(param, def)| {
                callable_rests.contains(param.name.name.as_str())
                    && def.default.is_none()
                    && def.constraint.is_some_and(|bound| self.is_erased_element_list(bound))
            })
            .map(|(param, _)| param.name.name.to_string())
            .collect();
        let callables = match decompose_callables {
            Some(uses) => self.decomposed_callable_params(params, &defs, uses),
            None => HashMap::new(),
        };
        if carried.is_empty() && primitive.is_empty() && whole_lists.is_empty() && callables.is_empty()
        {
            return Ok(defs);
        }
        self.pop_type_parameter_scope();
        self.ctx.krate.erasures.truncate(records_before);
        for callable in callables.values() {
            self.ctx.argument_list_type_params.insert(callable.arguments);
        }
        let readings = ScopeReadings {
            element_carried: carried.clone(),
            primitive,
            argument_lists: whole_lists.clone(),
            callables,
        };
        let carrying_defs = self.push_type_parameter_scope_carrying(Some(params), &readings)?;
        for param in &params.params {
            let name = self.intern_declared_type_param(param);
            if carried.contains_key(param.name.name.as_str()) {
                self.ctx.element_carried_type_params.insert(name);
            }
            if whole_lists.contains(param.name.name.as_str()) {
                self.ctx.argument_list_type_params.insert(name);
            }
        }
        Ok(carrying_defs)
    }

    /// [`Self::with_type_parameter_scope`] for a function-like declaration:
    /// the scope is pushed by [`Self::push_function_type_parameter_scope`] and
    /// popped on every exit path of `lower`.
    pub(in crate::lowering) fn with_function_type_parameter_scope<R>(
        &mut self,
        params: Option<&TSTypeParameterDeclaration<'_>>,
        signature: FunctionSignature<'_, '_>,
        lower: impl FnOnce(&mut Self, Vec<TypeParamDef>) -> Result<R, SmeltError>,
    ) -> Result<R, SmeltError> {
        let defs = self.push_function_type_parameter_scope(params, signature)?;
        let result = lower(self, defs);
        self.pop_type_parameter_scope();
        result
    }

    /// The element bound a carried parameter is read AS, when it has one.
    ///
    /// An element bounded by a concrete type (`T extends readonly number[]`)
    /// is that type: a hand port writes `Vec<f64>`, and a type parameter
    /// bounded by `number` would only reach Rust as the erased value (codegen
    /// carries unbounded parameters as generics). An element with no bound
    /// (`unknown[]`), a bound naming another parameter, or a bound that is a
    /// union of shapes (`PropertyKey`, `string | number`, an optional) stays
    /// a generic parameter: each call then binds the member it uses (`["a"]`
    /// binds `string`), where the union read as the element would make every
    /// value the union. A `string` bound stays generic too: Smelt lowers
    /// `keyof T` to `string`, a narrowing of the key type `string | number |
    /// symbol` (remeda's `Keys extends readonly (keyof T)[]` holds symbol
    /// keys), so a string element bound may stand for property keys.
    fn concrete_element_bound(&self, element: TypeId) -> Option<TypeId> {
        let single_shape = !matches!(
            self.ctx.krate.types.get(element),
            Some(
                Type::Unknown | Type::Union(_) | Type::Optional(..) | Type::PropKey | Type::String
            )
        );
        (single_shape && !self.type_mentions_any_param(element)).then_some(element)
    }

    /// Whether `ty` mentions a type parameter anywhere.
    fn type_mentions_any_param(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { .. }) => true,
            Some(other) => other
                .children()
                .any(|child| self.type_mentions_any_param(child)),
            None => false,
        }
    }

    /// Whether `ty` is an array whose element is erased (`any[]`,
    /// `unknown[]`, `readonly unknown[]`): the bound every argument list
    /// satisfies, and nothing narrower.
    fn is_erased_element_list(&self, ty: TypeId) -> bool {
        self.list_element_type(ty)
            .is_some_and(|element| matches!(self.ctx.krate.types.get(element), Some(Type::Unknown)))
    }

    /// The element type of `ty` when it is a list.
    fn list_element_type(&self, ty: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::List(element)) => Some(*element),
            _ => None,
        }
    }

    /// For a `carried` parameter, the element of its declared bound or
    /// default `ty`; `ty` itself otherwise.
    ///
    /// The ordinary pass already established that a carried parameter's
    /// constraint is a list, so the element always exists for it; a default
    /// that is not a list (`= []` lowers to one) keeps its lowered type.
    pub(in crate::lowering) fn carried_element_or_self(&self, ty: TypeId, carried: bool) -> TypeId {
        if carried {
            self.list_element_type(ty).unwrap_or(ty)
        } else {
            ty
        }
    }

    /// The binding of `param` for an explicit type argument `actual`.
    ///
    /// A carried parameter stands for the element of the list the source
    /// spells, so `f<number[]>(..)` binds it to `number`, and a tuple argument
    /// binds the union of its items, which is what TypeScript reads as the
    /// tuple's `[number]` (`never` for `[]`). That loses only the positions,
    /// which a list of the parameter does not keep in the body either. A type
    /// parameter argument is read through its constraint (the element of a
    /// parameter that is itself a tuple is no single type a hand port could
    /// name), and an argument that is no array at all has no element.
    pub(in crate::lowering) fn explicit_type_argument_binding(
        &mut self,
        param: &TypeParamDef,
        actual: TypeId,
    ) -> TypeId {
        if !self.ctx.element_carried_type_params.contains(&param.name) {
            return actual;
        }
        let argument = self.type_param_constraint_or_self(actual);
        match self.ctx.krate.types.get(argument).cloned() {
            Some(Type::List(element)) => element,
            Some(Type::Tuple(items)) => {
                let mut members = Vec::new();
                for item in items {
                    for member in self.flatten_union_member_types(item) {
                        if !members.contains(&member) {
                            members.push(member);
                        }
                    }
                }
                if members.is_empty() {
                    self.ctx.krate.types.intern(Type::Never)
                } else {
                    self.union_of_types_or_unknown(members)
                }
            }
            // not a new erasure: the argument itself is already erased
            Some(Type::Unknown) => self.unknown_type(NotNewErasure::ErasedUpstream),
            _ => self.erase_with(
                ErasureReason::TypeLevel,
                "non-array argument for an element-carried type parameter",
            ),
        }
    }
}
