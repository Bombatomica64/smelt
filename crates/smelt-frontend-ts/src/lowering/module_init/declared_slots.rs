//! Module slots that their declaration statement fills.
//!
//! Most module slots hold one initializer expression, which the slot evaluates
//! (`mutable_globals`). Two declarations have none to give it:
//!
//! * a destructuring pattern (`const { a, b: [c] } = make()`) evaluates one
//!   expression for several bindings, in an order only the pattern knows. The
//!   statement lowers in the module body as any destructuring does, then stores
//!   each name it bound in the name's slot;
//! * a `let x: T;` is `undefined` until something assigns it, whatever its type
//!   says. Its slot holds `T | undefined`, as the storage of a static field
//!   without an initializer does (`HirCtx::absent_static_storage`);
//! * an initializer that waits (`export const config = await load()`) can only
//!   run in the module body, the one evaluation that can wait. The module body
//!   evaluates it where the source does and stores the value in the slot.

use std::collections::HashSet;

use oxc::ast::ast::{
    BindingIdentifier, BindingPattern, Declaration, Expression, Program, Statement,
    VariableDeclaration, VariableDeclarationKind, VariableDeclarator,
};
use smelt_hir::{
    BlockId, Body, ErasureReason, Expr, ExprKind, Item, ItemId, Literal, Module, MutableGlobalInit,
    MutableGlobalItem, Stmt, Type, Visibility,
};

use super::super::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::module_graph::awaits;

impl ModuleBuilder<'_> {
    /// Give a slot to each module binding without an initializer of its own that
    /// a body outside the module body reads, or a function writes.
    ///
    /// A test module replays its private bindings in every test, so only a
    /// binding it exports, or that a function of it writes, takes one there.
    pub(super) fn collect_declared_slots(
        &mut self,
        program: &Program<'_>,
        item_reads: &HashSet<String>,
        module: &mut Module,
    ) {
        let (mut wanted, _, _) = Self::collect_mutated_names(program);
        wanted.extend(self.specifier_exported_names(program));
        wanted.extend(self.reserved_names());
        if !self.test_tier_module {
            wanted.extend(item_reads.iter().cloned());
        }
        // A binding whose initializer waits is read through a slot only from
        // outside the module body: by an importer or by an item. A write the
        // body makes needs none, and `collect_mutated_names` counts a write to
        // any binding of that name, a function's own local included.
        let mut read_outside_the_body = Self::exported_awaited_names(program);
        if !self.test_tier_module {
            read_outside_the_body.extend(item_reads.iter().cloned());
        }
        for statement in &program.body {
            let variable = match statement {
                Statement::VariableDeclaration(variable) => variable,
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(variable) => variable,
                    _ => continue,
                },
                _ => continue,
            };
            for (declarator, binding) in self.declared_slot_bindings(program, variable) {
                let name = binding.name.as_str();
                let wants_slot = if declarator.init.as_ref().is_some_and(awaits)
                    && matches!(declarator.id, BindingPattern::BindingIdentifier(_))
                {
                    read_outside_the_body.iter().any(|read| read == name)
                } else {
                    wanted.contains(name)
                };
                if !wants_slot || self.mutable_global_items.contains_key(name) {
                    continue;
                }
                let item = self.declare_declared_slot(declarator, binding);
                module.items.push(item);
                self.items.insert(name.to_owned(), item);
                self.mutable_global_items.insert(name.to_owned(), item);
                if variable.kind != VariableDeclarationKind::Const {
                    self.ctx.reassignable_globals.insert(item);
                }
            }
        }
    }

    /// The bindings of `variable` that have no initializer of their own, each
    /// with its declarator.
    ///
    /// A pattern that names members of something Smelt resolves while compiling
    /// (the statics of a function, an imported module) binds no value.
    pub(super) fn declared_slot_bindings<'a>(
        &self,
        program: &Program<'_>,
        variable: &'a VariableDeclaration<'a>,
    ) -> Vec<(&'a VariableDeclarator<'a>, &'a BindingIdentifier<'a>)> {
        if variable.declare {
            return Vec::new();
        }
        variable
            .declarations
            .iter()
            .filter(|declarator| match (&declarator.id, &declarator.init) {
                (BindingPattern::BindingIdentifier(_), init) => init.as_ref().is_none_or(awaits),
                (_, Some(init)) => match init.without_parentheses() {
                    Expression::Identifier(source) => {
                        !self.names_function(program, source.name.as_str())
                    }
                    Expression::AwaitExpression(awaited) => {
                        !matches!(awaited.argument, Expression::ImportExpression(_))
                    }
                    _ => true,
                },
                (_, None) => false,
            })
            .flat_map(|declarator| {
                declarator
                    .id
                    .get_binding_identifiers()
                    .into_iter()
                    .map(move |binding| (declarator, binding))
            })
            .collect()
    }

    /// Whether the module binding `name` is a function this module declares or
    /// imports.
    fn names_function(&self, program: &Program<'_>, name: &str) -> bool {
        let declared = |declaration: &Declaration<'_>| {
            matches!(declaration, Declaration::FunctionDeclaration(function)
                if function.id.as_ref().is_some_and(|id| id.name == name))
        };
        self.items
            .get(name)
            .is_some_and(|item| matches!(self.item_ref(*item), Item::Function(_)))
            || program.body.iter().any(|statement| match statement {
                Statement::ExportDeclaration(export) => declared(&export.declaration),
                other => other.as_declaration().is_some_and(declared),
            })
    }

    /// Declare the slot of `binding`, which `declarator` gives no initializer of
    /// its own.
    pub(super) fn declare_declared_slot(
        &mut self,
        declarator: &VariableDeclarator<'_>,
        binding: &BindingIdentifier<'_>,
    ) -> ItemId {
        let name = binding.name.as_str();
        let span = self.span(binding.span.start, binding.span.end);
        let is_pattern = !matches!(declarator.id, BindingPattern::BindingIdentifier(_));
        // The module body stores the value of a pattern or of an initializer
        // that waits; only a binding with no initializer starts `undefined`.
        let filled_by_body = is_pattern || declarator.init.is_some();
        let declared = declarator
            .type_annotation
            .as_ref()
            .filter(|_| !is_pattern)
            .and_then(|annotation| self.ts_type_to_hir(&annotation.type_annotation).ok())
            .or_else(|| self.checker_binding_type(binding.span.start, binding.span.end))
            .unwrap_or_else(|| self.erase_at(ErasureReason::MissingAnnotation, span, name));
        let holds_undefined = matches!(self.ctx.krate.types.get(declared), Some(Type::Unknown));
        let ty = if filled_by_body || holds_undefined {
            declared
        } else {
            smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, declared)
        };
        let symbol = self.intern_source_name(name);
        let item = self.declare_item(
            name,
            Item::MutableGlobal(MutableGlobalItem {
                name: symbol,
                ty,
                init: if filled_by_body {
                    MutableGlobalInit::Pending
                } else {
                    MutableGlobalInit::Literal(Literal::Undefined)
                },
                visibility: Visibility::Public,
                span,
            }),
        );
        if ty != declared {
            self.ctx.absent_static_storage.insert(item);
            self.ctx.unassigned_module_slots.insert(item);
        }
        self.module_globals.insert(name.to_owned(), ty);
        item
    }

    /// The exported bindings whose initializer waits.
    fn exported_awaited_names(program: &Program<'_>) -> Vec<String> {
        Self::exported_declarators(program)
            .into_iter()
            .filter(|declarator| declarator.init.as_ref().is_some_and(awaits))
            .filter_map(|declarator| declarator.id.get_binding_identifier())
            .map(|binding| binding.name.to_string())
            .collect()
    }

    /// Evaluate the waiting initializer `init` of the slot of `binding` here,
    /// in the module body, and store its value: what every later read reads.
    /// `false` when `binding` has no such slot.
    pub(in crate::lowering) fn store_awaited_slot(
        &mut self,
        binding: &BindingIdentifier<'_>,
        init: &Expression<'_>,
        body: &mut Body,
        block: BlockId,
    ) -> Result<bool, crate::SmeltError> {
        let name = binding.name.as_str();
        if !awaits(init) || !self.is_lifted_global_declarator(name, binding.span) {
            return Ok(false);
        }
        let Some(slot) = self.mutable_global_ref(name) else {
            return Ok(false);
        };
        let span = self.span(binding.span.start, binding.span.end);
        let value = self.expression_with_hint(init, body, Some(slot.ty))?;
        let store = body.push_expr(Expr {
            kind: ExprKind::GlobalSet {
                item: slot.item,
                value,
            },
            ty: slot.ty,
            span,
        });
        body.push_stmt_to_block(block, Stmt::Expr(store));
        self.install_unset_initializer(slot.item, name, span);
        Ok(true)
    }

    /// Whether `declarator` is a pattern whose names have slots that the module
    /// body already fills: lowering it again would evaluate it twice.
    pub(in crate::lowering) fn is_stored_pattern(
        &self,
        declarator: &VariableDeclarator<'_>,
    ) -> bool {
        !matches!(declarator.id, BindingPattern::BindingIdentifier(_))
            && declarator
                .id
                .get_binding_identifiers()
                .iter()
                .any(|binding| {
                    self.is_lifted_global_declarator(binding.name.as_str(), binding.span)
                })
    }

    /// Store each name the pattern `declarator` just bound in its slot, which is
    /// what every later read of the name reads.
    pub(in crate::lowering) fn store_declared_slots(
        &mut self,
        declarator: &VariableDeclarator<'_>,
        body: &mut Body,
        block: BlockId,
    ) {
        for binding in declarator.id.get_binding_identifiers() {
            let name = binding.name.as_str();
            if !self.is_lifted_global_declarator(name, binding.span) {
                continue;
            }
            let (Some(slot), Some(local)) =
                (self.mutable_global_ref(name), self.scope.lookup(name))
            else {
                continue;
            };
            let Some(local_ty) = body.local_at(local).map(|local| local.ty) else {
                continue;
            };
            let span = self.span(binding.span.start, binding.span.end);
            let value = body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: local_ty,
                span,
            });
            let store = body.push_expr(Expr {
                kind: ExprKind::GlobalSet {
                    item: slot.item,
                    value,
                },
                ty: slot.ty,
                span,
            });
            body.push_stmt_to_block(block, Stmt::Expr(store));
            self.scope.unbind(name);
            self.install_unset_initializer(slot.item, name, span);
        }
    }

    /// Make reading the slot `item` before its declaration stores it throw, as
    /// JavaScript does for any `let` or `const`.
    fn install_unset_initializer(&mut self, item: ItemId, name: &str, span: smelt_hir::Span) {
        let Some(ty) = self.mutable_global_type(item) else {
            return;
        };
        let mut init = Body::new(None, span);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let message = init.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(format!(
                "Cannot access '{name}' before initialization"
            ))),
            ty: string_ty,
            span,
        });
        let thrown =
            self.error_object_from_message(Some(message), "ReferenceError", span, &mut init);
        init.push_stmt(Stmt::Throw(thrown));
        self.install_global_initializer(item, name, init, ty, span);
    }
}
