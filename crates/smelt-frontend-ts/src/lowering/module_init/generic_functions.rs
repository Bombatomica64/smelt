//! The order a module's generic functions are lowered in.
//!
//! A call of a generic function reaches the body lowered for the types it is
//! called at (`decls/overload_bodies.rs`), which exists once the function is
//! lowered. The body of a function hides from no caller, wherever each is
//! written:
//!
//! ```ts
//! function main() { return first([1, 2]); }
//! function first<T>(items: T[]) { return pick(items, 0); }
//! function pick<T>(items: T[], at: number) { return items[at] as T; }
//! ```
//!
//! So before a statement is lowered, the generic functions it names are, each
//! after those it names itself: `pick`, `first`, `main`. The module's items keep
//! the order of the source.
//!
//! One that reads a class or a constant declared above it is not lowered above
//! that: the members of a class are known once its declaration is lowered, and
//! a constant that only what follows it reads has its item from its statement on.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::decls::overload_bodies::module_function;
use oxc::ast::ast::{Declaration, Function, Program, Statement};
use oxc::span::{GetSpan, Span};
use smelt_hir::{Item, ItemId};

use super::forward_arrows::ForwardArrowQueue;
use crate::lowering::support::is_implemented_overload_signature;

/// The generic functions of a module, in source order.
pub(super) struct GenericFunctions<'a, 'src> {
    /// The functions.
    functions: Vec<GenericFunction<'a, 'src>>,
    /// The module.
    program: &'a Program<'src>,
}

/// A generic function and whether it is lowered.
struct GenericFunction<'a, 'src> {
    /// Its name.
    name: &'a str,
    /// The function.
    function: &'a Function<'src>,
    /// The statement that declares it.
    statement: &'a Statement<'src>,
    /// How far it is.
    state: State,
}

/// How far the lowering of a function is.
enum State {
    /// Not lowered yet.
    Declared,
    /// Lowered, or being lowered; its statement has not taken the outcome yet.
    Started(Option<Result<ItemId, SmeltError>>),
}

/// The function that `statement` declares.
fn declared_function<'a, 'src>(statement: &'a Statement<'src>) -> Option<&'a Function<'src>> {
    match statement {
        Statement::FunctionDeclaration(function) => Some(function),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::FunctionDeclaration(function) => Some(function),
            _ => None,
        },
        _ => None,
    }
}

impl<'a, 'src> GenericFunctions<'a, 'src> {
    /// The generic functions of `program`; `implemented` names those that have
    /// overload signatures, which are no functions of their own.
    pub(super) fn of(
        program: &'a Program<'src>,
        implemented: &std::collections::HashSet<String>,
        builder: &ModuleBuilder<'_>,
    ) -> Self {
        let functions = program
            .body
            .iter()
            .filter_map(|statement| {
                let function = declared_function(statement)?;
                let name = function.id.as_ref()?.name.as_str();
                let takes_types = builder.functions.has_overloads(name)
                    || builder.items.get(name).is_some_and(|item| {
                        matches!(builder.item_ref(*item), Item::Function(declared)
                            if !declared.type_params.is_empty())
                    });
                (takes_types
                    && !function.declare
                    && !is_implemented_overload_signature(function, implemented)
                    && !builder.is_module_constructor_function(function))
                .then_some(GenericFunction {
                    name,
                    function,
                    statement,
                    state: State::Declared,
                })
            })
            .collect();
        Self { functions, program }
    }

    /// The outcome of the function at `span`, if it is lowered already.
    fn take(&mut self, span: Span) -> Option<Result<ItemId, SmeltError>> {
        let entry = self
            .functions
            .iter_mut()
            .find(|entry| entry.function.span == span)?;
        match &mut entry.state {
            State::Declared => {
                entry.state = State::Started(None);
                None
            }
            State::Started(outcome) => outcome.take(),
        }
    }
}

impl ModuleBuilder<'_> {
    /// Lower the generic functions of the module that the source at `span`
    /// names and that are not lowered yet, and the instances of them it calls.
    pub(super) fn lower_generics_named_in(
        &mut self,
        span: Span,
        queue: &mut ForwardArrowQueue<'_, '_>,
        module_items: &[ItemId],
    ) {
        self.lower_generics_before(span, queue, module_items);
        self.settle_module_instances(queue.generics.program);
    }

    /// [`Self::lower_generics_named_in`] without the instances: the functions
    /// of a circle of calls have theirs once all are lowered.
    fn lower_generics_before(
        &mut self,
        span: Span,
        queue: &mut ForwardArrowQueue<'_, '_>,
        module_items: &[ItemId],
    ) {
        for index in 0..queue.generics.functions.len() {
            let Some(entry) = queue.generics.functions.get(index) else {
                continue;
            };
            let (own, function, statement) = (entry.function.span, entry.function, entry.statement);
            let is_due = matches!(entry.state, State::Declared)
                && own != span
                && !statement.span().contains_inclusive(span)
                && self.source_facts.mentions(span, entry.name)
                && !self.reads_class_above(own, queue)
                && !self.reads_value_above(own, span, queue.generics.program);
            if !is_due {
                continue;
            }
            if let Some(started) = queue.generics.functions.get_mut(index) {
                started.state = State::Started(None);
            }
            self.lower_generics_before(own, queue, module_items);
            let anchor = self.span(statement.span().start, statement.span().end);
            let lowered = self.with_erasure_anchor(anchor, |this| {
                this.settled_function(function, queue.generics.program)
            });
            self.note_lowered_function(statement, module_items);
            if let Some(settled) = queue.generics.functions.get_mut(index) {
                settled.state = State::Started(Some(lowered));
            }
        }
    }

    /// Whether the function at `span` names a class that is declared above it
    /// and not lowered yet.
    fn reads_class_above(&self, span: Span, queue: &ForwardArrowQueue<'_, '_>) -> bool {
        queue
            .unlowered_classes()
            .any(|(name, class)| class.start < span.start && self.source_facts.mentions(span, name))
    }

    /// Whether the function at `span` names a variable that is declared above it,
    /// by the statement at `current`, the one being lowered, or after that.
    fn reads_value_above(&self, span: Span, current: Span, program: &Program<'_>) -> bool {
        let variables = program.body.iter().filter_map(|statement| match statement {
            Statement::VariableDeclaration(variable) => Some(variable),
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(variable) => Some(variable),
                _ => None,
            },
            _ => None,
        });
        variables
            .filter(|variable| {
                variable.span.end > current.start && variable.span.start < span.start
            })
            .flat_map(|variable| &variable.declarations)
            .flat_map(|declared| declared.id.get_binding_identifiers())
            .any(|name| self.source_facts.mentions(span, name.name.as_str()))
    }

    /// Lower the function declaration `function` of the module, or take what
    /// came of it where a statement above named it.
    pub(super) fn module_function_declaration(
        &mut self,
        function: &Function<'_>,
        queue: &mut ForwardArrowQueue<'_, '_>,
    ) -> Result<ItemId, SmeltError> {
        if let Some(lowered) = queue.generics.take(function.span) {
            return lowered;
        }
        self.declare_given_classes(function, queue.generics.program);
        let lowered = self.settled_function(function, queue.generics.program);
        self.settle_module_instances(queue.generics.program);
        lowered
    }

    /// Lower `function` of `program`, its calls reaching the instances they ask
    /// for.
    fn settled_function(
        &mut self,
        function: &Function<'_>,
        program: &Program<'_>,
    ) -> Result<ItemId, SmeltError> {
        let item = self.function_declaration(function)?;
        self.settle_calls_of((function, item), &|name| module_function(program, name))?;
        Ok(item)
    }

    /// Lower the instances asked for of the functions of `program`.
    pub(super) fn settle_module_instances(&mut self, program: &Program<'_>) {
        self.settle_instances(&|name| module_function(program, name));
    }
}
