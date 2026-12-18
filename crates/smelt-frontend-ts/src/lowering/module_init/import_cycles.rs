//! Import cycles: what a module lowered before its import's own module can name.
//!
//! JavaScript links every import before it evaluates anything, so a function may
//! read a binding of a module that runs later. Modules lower in evaluation order,
//! and in a cycle some importer lowers first, when the declaration it names has no
//! item yet.
//!
//! Such an *early* declaration is declared ahead of the modules, like a function
//! called above its own declaration. Right before the first importer lowers, the
//! declaring module runs the signature phases once on their own
//! ([`ModuleBuilder::declare_early_bindings`]) and reserves an item for each early function, arrow constant and other variable.
//! Importers bind the reserved item, and the module's own lowering fills that
//! item instead of adding another ([`ModuleBuilder::declare_item`]).
//!
//! A constant that folds to a literal needs no item: the literal is published. A
//! class reserves its own item and one for each member (`class_shells`).

use std::collections::{BTreeSet, HashSet};

use oxc::ast::ast::{
    ArrowFunctionExpression, BindingPattern, Declaration, Expression, Function as FunctionNode,
    Program, Statement, VariableDeclarationKind, VariableDeclarator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::syntax::scope::ScopeFlags;
use smelt_hir::{
    ErasureReason, Function, FunctionOwner, Item, ItemId, MutableGlobalInit, MutableGlobalItem,
    Param, Type, Visibility,
};

use super::super::support::is_implemented_overload_signature;
use super::super::{ModuleBuilder, RestParam};
use super::phases::ModuleFacts;
use crate::SmeltError;
use crate::lowering::peel::{Wrappers, peel};
use crate::lowering::ty::element_params::FunctionSignature;

impl ModuleBuilder<'_> {
    /// Declare the declarations `early` of this module for the modules that
    /// lower before it; see the module docs.
    ///
    /// # Errors
    ///
    /// Returns what is wrong with a class that cannot be declared. Any other
    /// declaration that cannot is left out, and the module's own lowering reports
    /// what is wrong with it.
    pub(in crate::lowering) fn declare_early_bindings(
        &mut self,
        program: &Program<'_>,
        early: &BTreeSet<String>,
    ) -> Result<(), Vec<SmeltError>> {
        self.read_usage_facts(program);
        let ModuleFacts {
            implemented_functions,
        } = self.declare_early_scope(program);
        self.collect_overload_signatures(program, &implemented_functions);
        self.collect_forward_function_types(program, &implemented_functions);

        let declarations = program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                other => other.as_declaration(),
            })
            .collect::<Vec<_>>();
        let variables = declarations
            .iter()
            .filter_map(|declaration| match declaration {
                Declaration::VariableDeclaration(variable) if !variable.declare => Some(variable),
                _ => None,
            })
            .flat_map(|variable| {
                variable
                    .declarations
                    .iter()
                    .map(move |declarator| (variable.kind, declarator))
            })
            .filter_map(|(kind, declarator)| match &declarator.id {
                BindingPattern::BindingIdentifier(binding)
                    if early.contains(binding.name.as_str()) && declarator.init.is_some() =>
                {
                    Some((kind, binding.name.as_str(), declarator))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let constructors = Self::module_constructor_function_names(program);
        for declaration in declarations {
            match declaration {
                Declaration::VariableDeclaration(variable) => {
                    for (declarator, binding) in self.declared_slot_bindings(program, variable) {
                        if early.contains(binding.name.as_str()) {
                            let item = self.declare_declared_slot(declarator, binding);
                            self.reserve_pushed(binding.name.as_str(), item);
                        }
                    }
                }
                Declaration::FunctionDeclaration(function)
                    if !function.declare
                        && !is_implemented_overload_signature(function, &implemented_functions) =>
                {
                    // An early initializer calls a function no importer names.
                    if let Some(id) = &function.id
                        && !constructors.contains(id.name.as_str())
                    {
                        self.reserve_function(id.name.as_str(), function);
                    }
                }
                _ => {}
            }
        }
        let mut errors = Vec::new();
        self.declare_class_shells(program, early, &mut errors);
        self.declare_constructor_function_shells(program, early, &mut errors);
        self.reserve_function_statics(program);
        let (reassigned, _, _) = Self::collect_all_mutated_names(program);
        let typed_by_body = functions_typed_by_body(program);
        for (_, name, declarator) in variables {
            // A binding nothing reassigns is lowered as a constant, and one
            // that is reassigned holds a value whatever it starts as.
            let kind = if reassigned.contains(name) {
                VariableDeclarationKind::Let
            } else {
                VariableDeclarationKind::Const
            };
            if let Some(error) = self.reserve_variable(kind, name, declarator, &typed_by_body) {
                errors.push(error);
            }
        }
        self.collect_type_predicate_signatures(program);
        self.publish_module_bindings(&[]);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Add `item`, declared as `name`, filling the item reserved for that
    /// declaration when an earlier reader needed one.
    pub(in crate::lowering) fn declare_item(&mut self, name: &str, item: Item) -> ItemId {
        let Some(span) = reservable_span(&item) else {
            return self.ctx.krate.push_item(item);
        };
        let Some(reserved) = self.ctx.reserved_items.remove(&(span, name.to_owned())) else {
            return self.ctx.krate.push_item(item);
        };
        self.replace_item(reserved, item);
        reserved
    }

    /// Put `item` in the place of the crate's item `id`.
    pub(super) fn replace_item(&mut self, id: ItemId, item: Item) {
        if let Some(slot) = usize::try_from(id.0)
            .ok()
            .and_then(|index| self.ctx.krate.items.get_mut(index))
        {
            *slot = item;
        }
    }

    /// The item reserved for this module's declaration of `name` at `span` and
    /// not filled yet. A nested declaration of the same name is another one.
    pub(in crate::lowering) fn reserved_item(
        &self,
        name: &str,
        span: smelt_hir::Span,
    ) -> Option<ItemId> {
        self.ctx
            .reserved_items
            .get(&(span, name.to_owned()))
            .copied()
    }

    /// The return type the reserved function `name` was declared at, which its
    /// early callers already read.
    pub(in crate::lowering) fn reserved_return_type(
        &self,
        name: &str,
        span: smelt_hir::Span,
    ) -> Option<smelt_hir::TypeId> {
        match self.item_ref(self.reserved_item(name, span)?) {
            Item::Function(function)
                if !matches!(
                    self.ctx.krate.types.get(function.return_ty),
                    Some(Type::Unknown)
                ) =>
            {
                Some(function.return_ty)
            }
            _ => None,
        }
    }

    /// The names of this module whose reserved item is not filled yet.
    pub(super) fn reserved_names(&self) -> BTreeSet<String> {
        let bindings = self.ctx.module_bindings.get(&self.module_key);
        self.ctx
            .early_declarations
            .get(&self.module_key)
            .into_iter()
            .flatten()
            .filter(|name| {
                bindings
                    .and_then(|items| items.get(*name))
                    .and_then(|item| Some((reservable_span(self.item_ref(*item))?, *item)))
                    .is_some_and(|(span, item)| self.reserved_item(name, span) == Some(item))
            })
            .cloned()
            .collect()
    }

    /// One error for each reserved item the module's lowering did not fill: the
    /// modules before it would read an item that has no value.
    ///
    /// Each declaration the early phase reserves an item for fills it when it
    /// lowers, and one it cannot declare is left unreserved, for its own
    /// lowering to report. So this is a broken invariant, not a shape of source.
    pub(super) fn report_unfilled_reservations(&self, errors: &mut Vec<SmeltError>) {
        for name in self.reserved_names() {
            let span = self
                .items
                .get(name.as_str())
                .copied()
                .or_else(|| self.classes.item(&name))
                .and_then(|item| reservable_span(self.item_ref(item)));
            errors.push(SmeltError::internal(
                span.unwrap_or_else(|| self.span(0, 0)),
                format!(
                    "the item reserved for `{name}`, which a module evaluated before this one reads through an import cycle, was not filled by its declaration"
                ),
            ));
        }
    }

    /// Reserve `item` for the declaration `name` of this module.
    fn reserve(&mut self, name: &str, item: Item) {
        let id = self.ctx.krate.push_item(item);
        self.reserve_pushed(name, id);
    }

    /// Reserve the item `id` for the declaration `name` of this module.
    fn reserve_pushed(&mut self, name: &str, id: ItemId) {
        self.reserve_item(name, id);
        self.items.insert(name.to_owned(), id);
    }

    /// Reserve the item `id` for the declaration of `name` it spans.
    pub(super) fn reserve_item(&mut self, name: &str, id: ItemId) {
        if let Some(span) = reservable_span(self.item_ref(id)) {
            self.ctx.reserved_items.insert((span, name.to_owned()), id);
        }
    }

    /// Reserve the properties the module assigns to its functions
    /// (`f.placeholder = ..`, `function_statics`).
    fn reserve_function_statics(&mut self, program: &Program<'_>) {
        // The module's own lowering reports an error an assignment has.
        self.collect_function_static_properties(program, &mut Vec::new());
        for statement in &program.body {
            if let Statement::ExpressionStatement(statement) = statement
                && let Some(key) = self.function_static_property_key(&statement.expression)
                && let Some(item) = self.items.get(&key).copied()
            {
                self.reserve_item(&key, item);
            }
        }
    }

    /// Reserve the item of a top-level function declaration.
    fn reserve_function(&mut self, name: &str, function: &FunctionNode<'_>) {
        // The module's own lowering reports an error this declaration has.
        drop(self.predeclare_function_item(function));
        if let Some(item) = self.scope.function_item(name) {
            self.reserve_pushed(name, item);
        }
    }

    /// Declare an early variable: the function it names or holds, the literal it
    /// folds to, or else a module slot.
    ///
    /// `typed_by_body` are the functions of the module whose return type only
    /// their body gives, which this early pass has not lowered.
    fn reserve_variable(
        &mut self,
        kind: VariableDeclarationKind,
        name: &str,
        declarator: &VariableDeclarator<'_>,
        typed_by_body: &HashSet<String>,
    ) -> Option<SmeltError> {
        let (Some(init), BindingPattern::BindingIdentifier(binding)) =
            (&declarator.init, &declarator.id)
        else {
            return None;
        };
        if kind == VariableDeclarationKind::Const {
            if let Some(target) = Self::bare_identifier_initializer(init)
                && let Some(item) = self.items.get(target).copied()
                && matches!(self.item_ref(item), Item::Function(_))
            {
                self.items.insert(name.to_owned(), item);
                return None;
            }
            if let Some(literal) = self.consts.literal(name).cloned() {
                self.publish_export(|ctx| &mut ctx.const_literals, name, literal);
                return None;
            }
        }
        // The module's own lowering refuses it, as an import.
        if self.chooses_class(init) {
            return None;
        }
        let hint = declarator
            .type_annotation
            .as_ref()
            .and_then(|annotation| self.ts_type_to_hir(&annotation.type_annotation).ok());
        match peel(init, Wrappers::Transparent) {
            Expression::ArrowFunctionExpression(arrow)
                if kind == VariableDeclarationKind::Const =>
            {
                let declared = self.with_function_type_parameter_scope(
                    arrow.type_parameters.as_deref(),
                    FunctionSignature::of_arrow(arrow),
                    |this, type_params| this.predeclared_arrow(name, arrow, hint, type_params),
                );
                if let Ok(item) = declared {
                    self.reserve(name, Item::Function(item));
                }
            }
            Expression::FunctionExpression(function)
                if kind == VariableDeclarationKind::Const && function.body.is_some() =>
            {
                let declared = self.with_function_type_parameter_scope(
                    function.type_parameters.as_deref(),
                    FunctionSignature::of_function(function),
                    |this, type_params| this.predeclared_function(function, name, type_params),
                );
                if let Ok(item) = declared {
                    self.reserve(name, Item::Function(item));
                }
            }
            // A class expression names a class, not a value of one.
            Expression::ClassExpression(_) => {}
            _ => {
                // The slot's type, in order: the annotation, the checker's, then
                // what the frontend infers from the initializer.
                let known = |this: &Self, ty: smelt_hir::TypeId| {
                    !matches!(this.ctx.krate.types.get(ty), Some(Type::Unknown))
                };
                let checked = self
                    .module_globals
                    .get(name)
                    .copied()
                    .filter(|ty| known(self, *ty));
                let inferred = self.declared_initializer_type(init, binding.span).ok();
                let ty = hint
                    .or(checked)
                    .or_else(|| inferred.filter(|ty| known(self, *ty)));
                // With none of them, the type is erased where the binding's own
                // type is (`export const _ = any` of an erased `any`), which the
                // module's own lowering gives it as well. One a function body of
                // the module gives (`export let o = make()`) is not erased
                // there, and the modules lowered before would read it as
                // another type.
                let ty = match ty {
                    Some(ty) => Some(ty),
                    None if calls_any(init, typed_by_body) => None,
                    None => inferred.or_else(|| self.module_globals.get(name).copied()),
                };
                let Some(ty) = ty else {
                    return Some(SmeltError::unsupported(
                        self.span(binding.span.start, binding.span.end),
                        format!(
                            "`{name}` is read through an import cycle by a module lowered before this one, which cannot know its type yet (a function body of this module gives it): give it a type annotation"
                        ),
                    ));
                };
                let symbol = self.intern_source_name(name);
                let span = self.span(binding.span.start, binding.span.end);
                self.reserve(
                    name,
                    Item::MutableGlobal(MutableGlobalItem {
                        name: symbol,
                        ty,
                        init: MutableGlobalInit::Pending,
                        visibility: Visibility::Public,
                        span,
                    }),
                );
            }
        }
        None
    }

    /// The body-less function item of an arrow constant, with the signature its
    /// own lowering gives it (`arrow_function_const_declaration`).
    fn predeclared_arrow(
        &mut self,
        name_text: &str,
        arrow: &ArrowFunctionExpression<'_>,
        hint: Option<smelt_hir::TypeId>,
        type_params: Vec<smelt_hir::TypeParamDef>,
    ) -> Result<Function, SmeltError> {
        let contextual = self.contextual_function_type(hint);
        let types = self.arrow_callback_param_types_with_hint(arrow, contextual.as_ref())?;
        let mut params = Vec::new();
        for (index, (param, mut ty)) in arrow.params.items.iter().zip(types).enumerate() {
            let defaulted = matches!(param.pattern, BindingPattern::BindingIdentifier(_))
                && param
                    .initializer
                    .as_deref()
                    .is_some_and(|initializer| !self.initializer_is_type_zero_default(initializer));
            if param.optional || defaulted {
                ty = smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, ty);
            }
            let (name, span) = match &param.pattern {
                BindingPattern::BindingIdentifier(binding) => (
                    self.intern_source_name(binding.name.as_str()),
                    self.span(binding.span.start, binding.span.end),
                ),
                _ => (
                    self.synthetic_param_symbol(index),
                    self.span(param.span.start, param.span.end),
                ),
            };
            params.push(Self::signature_param(params.len(), name, ty, span));
        }
        let mut rest_index = None;
        if let Some(rest) = &arrow.params.rest {
            let span = self.span(rest.span.start, rest.span.end);
            let Some(annotation) = &rest.type_annotation else {
                return Err(SmeltError::unsupported(
                    span,
                    "rest arrow function parameters must have explicit array type annotations",
                ));
            };
            let declared = self.ts_type_to_hir(&annotation.type_annotation)?;
            if let Some(elements) = self.fixed_tuple_rest_elements(declared) {
                for element in elements {
                    let name = self.synthetic_param_symbol(params.len());
                    params.push(Self::signature_param(params.len(), name, element, span));
                }
            } else {
                let (ty, item_ty) = self.rest_param_array_type(declared)?;
                let index = params.len();
                rest_index = Some(index);
                let name = self.synthetic_param_symbol(index);
                params.push(Self::signature_param(index, name, ty, span));
                let rest_param = RestParam { index, item_ty };
                self.functions.set_rest(name_text.to_owned(), rest_param);
                self.publish_export(|ctx| &mut ctx.function_rests, name_text, rest_param);
            }
        }
        let return_ty = match &arrow.return_type {
            Some(annotation) => self.ts_type_to_hir(&annotation.type_annotation)?,
            None => contextual
                .map(|function| function.return_ty)
                .or_else(|| self.checker_function_return_type(arrow.span.start, arrow.span.end))
                .unwrap_or_else(|| {
                    let span = self.span(arrow.span.start, arrow.span.end);
                    self.erase_at(ErasureReason::MissingAnnotation, span, "function return")
                }),
        };
        Ok(Function {
            name: self.intern_source_name(name_text),
            span: self.span(arrow.span.start, arrow.span.end),
            type_params,
            params,
            rest: rest_index,
            required_params: Some(Self::arrow_required_params(arrow)),
            return_ty,
            is_async: arrow.r#async,
            is_test: false,
            body: None,
            owner: FunctionOwner::Module,
        })
    }

    /// The parameter at `index` of a signature that has no body.
    fn signature_param(
        index: usize,
        name: smelt_hir::Symbol,
        ty: smelt_hir::TypeId,
        span: smelt_hir::Span,
    ) -> Param {
        Param {
            name,
            local: smelt_hir::LocalId(u32::try_from(index).unwrap_or(u32::MAX)),
            ty,
            span,
        }
    }
}

/// The span that identifies the declaration `item` comes from; `None` for a kind
/// of item nothing reserves.
pub(super) const fn reservable_span(item: &Item) -> Option<smelt_hir::Span> {
    match item {
        Item::Function(function) => Some(function.span),
        Item::MutableGlobal(global) => Some(global.span),
        Item::Class(class) => Some(class.span),
        Item::Const(constant) => Some(constant.span),
        Item::Interface(_) | Item::TypeAlias(_) => None,
    }
}

/// The functions `program` declares at top level whose return type only their
/// body gives: no annotation states it.
fn functions_typed_by_body(program: &Program<'_>) -> HashSet<String> {
    let mut names = HashSet::new();
    for statement in &program.body {
        let declaration = match statement {
            Statement::ExportDeclaration(export) => Some(&export.declaration),
            other => other.as_declaration(),
        };
        match declaration {
            Some(Declaration::FunctionDeclaration(function)) if function.return_type.is_none() => {
                names.extend(function.id.as_ref().map(|id| id.name.to_string()));
            }
            Some(Declaration::VariableDeclaration(variable)) => {
                for declarator in &variable.declarations {
                    let untyped = declarator.type_annotation.is_none()
                        && match declarator
                            .init
                            .as_ref()
                            .map(Expression::without_parentheses)
                        {
                            Some(Expression::ArrowFunctionExpression(arrow)) => {
                                arrow.return_type.is_none()
                            }
                            Some(Expression::FunctionExpression(function)) => {
                                function.return_type.is_none()
                            }
                            _ => false,
                        };
                    if untyped && let Some(binding) = declarator.id.get_binding_identifier() {
                        names.insert(binding.name.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    names
}

/// Whether evaluating `expression` calls or constructs one of the functions
/// `names` by name. A function or class in it calls them when it is called.
fn calls_any(expression: &Expression<'_>, names: &HashSet<String>) -> bool {
    let mut found = CallsAny {
        names,
        found: false,
    };
    found.visit_expression(expression);
    found.found
}

/// The visitor behind [`calls_any`].
struct CallsAny<'n> {
    /// The names looked for.
    names: &'n HashSet<String>,
    /// Whether one was found.
    found: bool,
}

impl<'a> Visit<'a> for CallsAny<'_> {
    fn visit_function(&mut self, _: &FunctionNode<'a>, _: ScopeFlags) {}

    fn visit_arrow_function_expression(&mut self, _: &ArrowFunctionExpression<'a>) {}

    fn visit_class(&mut self, _: &oxc::ast::ast::Class<'a>) {}

    fn visit_call_expression(&mut self, call: &oxc::ast::ast::CallExpression<'a>) {
        if let Expression::Identifier(callee) = call.callee.without_parentheses() {
            self.found |= self.names.contains(callee.name.as_str());
        }
        walk::walk_call_expression(self, call);
    }
}
