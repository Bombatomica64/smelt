//! Module lowering driver: `ModuleBuilder::program` runs the prepass phases
//! (`phases`) and then lowers the top-level statements into the module body.
//!
//! Each prepass lives in the child module for its concern: imports, exports and
//! re-exports (cross-module name resolution), declaration names and
//! predeclared signatures, module globals and slots, const items, forward
//! arrows and object consts. This file keeps the statement loop and the
//! module-exit async drain.

mod binding_usage;
mod class_shells;
mod const_collections;
mod const_items;
mod construction;
mod declared_slots;
mod forward_arrows;
mod generic_functions;
mod globals;
mod identity_slots;
mod import_cycles;
mod imports;
mod inner_objects;
mod module_exports;
mod mutable_globals;
mod object_consts;
mod phases;
mod predeclare_functions;
mod predeclare_members;
pub(in crate::lowering) use predeclare_members::declares_inferred_members;
mod reexports;
mod slot_types;
pub(in crate::lowering) mod test_tier;
mod tuple_writes;
mod type_declarations;

use super::ModuleBuilder;
use super::state::fn_ctx::FnCtx;
use super::support::is_implemented_overload_signature;
use crate::SmeltError;
use forward_arrows::ForwardArrowQueue;
use generic_functions::GenericFunctions;
use oxc::ast::ast::{Declaration, Program, Statement};
use oxc::span::GetSpan;
use phases::ModuleFacts;
use smelt_hir::{Body, Expr, ExprKind, Item, Language, Module, ModuleId, SourceFile, Span, Type};

impl ModuleBuilder<'_> {
    /// The module this builder lowers, with no item yet.
    fn empty_module(&self) -> Module {
        Module::new(
            "main",
            SourceFile {
                path: self.path.clone(),
                language: Language::TypeScript,
                file: self.file_id,
            },
        )
    }

    /// Read how the module uses its bindings, which decides the types its
    /// signatures and bodies are lowered at.
    fn read_usage_facts(&mut self, program: &Program<'_>) {
        self.literal_record_uses = super::literal_record_uses::LiteralRecordUses::collect(
            program,
            &self.module_key,
            &self.ctx.exported_literals,
        );
        self.presence_tests = super::presence_tested_locals::presence_tests(program);
        self.collect_object_positions(program);
        let any_written = super::any_written_locals::any_written_bindings(program);
        self.any_written_bindings = any_written.bindings;
        self.any_written_returns = any_written.returning_functions;
        self.unchecked_params = super::unchecked_params::unchecked_params(program);
        self.required_members =
            super::assertion_views::RequiredMembers::collect(program, &|start| {
                self.ts_facts
                    .is_some_and(|facts| facts.member_may_be_missing(&self.path, start))
            });
        self.function_names = super::function_names::function_names(program);
        if let Some(record) = self.ctx.module_graph.module(&self.module_key) {
            // Each name is renamed on its own, so the order does not matter.
            self.function_names.values_mut().for_each(|name| {
                if let Some(js_name) = record.js_names().get(name) {
                    name.clone_from(js_name);
                }
            });
        }
    }

    /// Lower a TypeScript program to HIR module.
    pub(super) fn program(&mut self, program: &Program<'_>) -> Result<ModuleId, Vec<SmeltError>> {
        let span = self.span(program.span.start, program.span.end);
        // Bodies this module lowers, for the int32 store proofs that run once
        // every signature they consult exists (see `finish_int32_bodies`).
        let first_body = self.ctx.krate.bodies.len();
        let mut body = Body::new(None, span);
        let mut errors = Vec::new();
        self.read_usage_facts(program);
        // Top-level code is the program's ENTRY POINT, so it may await: the
        // module body becomes the emitted `main`, which is a
        // `#[tokio::main] async fn` whenever it needs to be. Awaiting here was
        // rejected outright ("await expressions are only lowered inside async
        // functions"), which is not a rule any runtime has -- ES modules have
        // had top-level await since ES2022 and Node runs it.
        //
        // Restored after the body so a nested non-async function still rejects
        // `await` in its own body.
        let outer_fn_ctx = std::mem::replace(&mut self.fn_ctx, FnCtx::module());

        let mut module = self.empty_module();

        let mut before_each = Vec::new();
        let mut after_each = Vec::new();
        let mut top_level_test_setup = Vec::new();
        let imports = self.read_imports(program, &mut module);
        let types = self.declare_module_types(program, imports);
        let bindings = self.collect_module_bindings(program, &mut module, &mut errors, types);
        let class_scope = self.declare_class_scope(program, bindings);
        let (signatures, facts) = self.declare_signatures(program, &mut errors, class_scope);
        // Every binding a signature pass declared has its item now; its own
        // imports of them are bound (the rest as their statements declare them).
        self.bind_self_imports();
        let ModuleFacts {
            implemented_functions,
        } = facts;
        let mut forward_arrow_consts = self.forward_arrow_const_names(program);
        forward_arrow_consts.extend(Self::object_namespace_arrow_const_names(program));
        // An arrow that reads a module binding with REFERENCE IDENTITY cannot be
        // lifted: see `identity_bearing_module_binding_names`.
        self.retain_capturable_arrow_consts(program, &mut forward_arrow_consts);
        // Forward-referenced arrow consts are lowered BEFORE any body that may
        // call them, in dependency order. An EXPORTED arrow const is the same
        // lexical binding as a private one (`export` changes visibility, not
        // evaluation), so it joins the same queue: lowered in source order
        // instead, a function body calling an exported arrow declared further
        // down resolved the name before its item existed and bound a
        // default-returning placeholder (radash `retry` -> `tryit`).
        let pending_arrows = program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::VariableDeclaration(variable) => Some((variable.as_ref(), false)),
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(variable)
                        if Self::is_liftable_exported_arrow_const(
                            variable,
                            &forward_arrow_consts,
                        ) =>
                    {
                        Some((variable.as_ref(), true))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect::<Vec<_>>();
        // A lifted arrow body also reads the MEMBERS of this module's classes
        // (`req.header()`), and a class's field and method signatures exist only
        // once its declaration is lowered. So an arrow naming a module class
        // waits for that class instead of being hoisted above it: the queue is
        // drained once here and again after each class declaration below. See
        // `ForwardArrowQueue`.
        let mut arrow_queue = ForwardArrowQueue::new(
            pending_arrows,
            Self::module_class_spans(program),
            forward_arrow_consts,
            GenericFunctions::of(program, &implemented_functions, self),
            &signatures,
        );
        self.reserve_queued_arrows(&arrow_queue);
        self.drain_forward_arrow_queue(&mut arrow_queue, &mut module, &mut errors);
        // The previous top-level statement, examined once it is lowered
        // (`note_lowered_function`): the loop body leaves through `continue`s.
        let mut previous: Option<&Statement<'_>> = None;
        for statement in &program.body {
            if let Some(lowered) = previous.take() {
                self.note_lowered_function(lowered, &module.items);
            }
            if let Statement::ImportDeclaration(_) = statement {
                continue;
            }
            previous = Some(statement);
            self.test_plan
                .set_top_level_setup_len(top_level_test_setup.len());
            self.anchor_top_level_statement(
                self.span(statement.span().start, statement.span().end),
            );
            self.lower_generics_named_in(statement.span(), &mut arrow_queue, &module.items);
            // A queued arrow still waiting on a class is lowered no later than
            // its own source position, where every class above it is lowered.
            if let Some(start) = Self::variable_statement_start(statement) {
                self.lower_queued_forward_arrow_at(
                    &mut arrow_queue,
                    start,
                    &mut module,
                    &mut errors,
                );
            }
            if let Statement::VariableDeclaration(_) = statement {
                if !self.is_predeclared_arrow_const_statement(statement) {
                    top_level_test_setup.push(statement);
                }
                continue;
            }
            if let Statement::FunctionDeclaration(function) = statement {
                if function.declare {
                    continue;
                }
                if is_implemented_overload_signature(function, &implemented_functions) {
                    continue;
                }
                if self.is_module_constructor_function(function) {
                    if let Err(error) =
                        self.synthesize_constructor_function_class(function, &program.body)
                    {
                        errors.push(error);
                    }
                    continue;
                }
                match self.module_function_declaration(function, &mut arrow_queue) {
                    Ok(item) => module.items.push(item),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::ClassDeclaration(class) = statement {
                match self.class_declaration(class) {
                    Ok(item) => module.items.push(item),
                    Err(error) => errors.push(error),
                }
                if let Some(id) = &class.id {
                    arrow_queue.mark_class_lowered(id.name.as_str());
                }
                self.drain_forward_arrow_queue(&mut arrow_queue, &mut module, &mut errors);
                continue;
            }
            if let Statement::TSInterfaceDeclaration(interface) = statement {
                match self.interface_declaration(interface) {
                    Ok(item) => module.items.push(item),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::TSExternalModuleDeclaration(block) = statement {
                match self.interface_additions(block) {
                    Ok(items) => module.items.extend(items),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::TSGlobalDeclaration(global) = statement {
                match self.global_additions(&global.body.body) {
                    Ok(items) => module.items.extend(items),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::TSNamespaceDeclaration(module_decl) = statement {
                match self.type_namespace_declaration(module_decl) {
                    Ok(items) => module.items.extend(items),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::TSTypeAliasDeclaration(alias) = statement {
                match self.type_alias_declaration(alias) {
                    Ok(item) => module.items.push(item),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::ExpressionStatement(expr_stmt) = statement {
                match self.once_per_scope_hook(&expr_stmt.expression, &top_level_test_setup, &[]) {
                    Ok(Some(item)) => {
                        module.items.push(item);
                        continue;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        errors.push(error);
                        continue;
                    }
                }
            }
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && self.collect_lifecycle_hook(
                    &expr_stmt.expression,
                    &mut before_each,
                    &mut after_each,
                )
            {
                continue;
            }
            // `partial.placeholder = Symbol(…)` — a static property on a function
            // declaration, already recorded as a const item by the prepass above.
            // See `lowering::function_statics`.
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && self.function_static_property_recorded(&expr_stmt.expression)
            {
                continue;
            }
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && let Some(table_call) = self.table_test_call(&expr_stmt.expression)
            {
                match self.table_test_declarations(
                    table_call,
                    None,
                    &top_level_test_setup,
                    &before_each,
                    &after_each,
                    &[],
                ) {
                    Ok(items) => module.items.extend(items),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && self.dynamic_test_alias_call(&expr_stmt.expression)
                && let oxc::ast::ast::Expression::CallExpression(call) = &expr_stmt.expression
                && let Some(guard) = self.conditional_test_alias(call, &top_level_test_setup)
            {
                match self.guarded_test_case_declaration(
                    call,
                    None,
                    &top_level_test_setup,
                    &before_each,
                    &after_each,
                    &[],
                    guard.into_guard(),
                ) {
                    Ok(item) => module.items.push(item),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && let Some(test_call) = self.test_case_call(&expr_stmt.expression)
            {
                match self.test_case_declaration(
                    test_call,
                    None,
                    &top_level_test_setup,
                    &before_each,
                    &after_each,
                    &[],
                ) {
                    Ok(item) => module.items.push(item),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && let Some(describe_call) = self.describe_call(&expr_stmt.expression)
            {
                match self.describe_declaration(
                    describe_call,
                    &top_level_test_setup,
                    &before_each,
                    &after_each,
                ) {
                    Ok(items) => module.items.extend(items),
                    Err(error) => errors.push(error),
                }
                continue;
            }
            // Any other top-level expression statement of a test module is part
            // of the module evaluation every test runs after
            // (`Object.assign(global, { .. })` installing a host mock). It is
            // lowered into the module body below, which the generated test
            // runner evaluates ONCE, before the file's first test, as vitest
            // evaluates a test file once (`smelt_hir::TestPlan`); replaying it
            // in every test would repeat its effects on the module state the
            // tests share. A test-framework configuration call is the
            // exception (`is_test_framework_configuration`).
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && self.is_test_framework_configuration(&expr_stmt.expression)
            {
                top_level_test_setup.push(statement);
            }
            if let Statement::ExportDeclaration(export) = statement
                && let decl = &export.declaration
            {
                if let Declaration::FunctionDeclaration(function) = decl {
                    if function.declare {
                        continue;
                    }
                    if is_implemented_overload_signature(function, &implemented_functions) {
                        continue;
                    }
                    if self.is_module_constructor_function(function) {
                        // An exported constructor function is exported as the
                        // synthesized class, so the class item joins the module's
                        // items under the same source name.
                        match self.synthesize_constructor_function_class(function, &program.body) {
                            Ok(()) => {
                                if let Some(item) = function
                                    .id
                                    .as_ref()
                                    .and_then(|id| self.classes.item(id.name.as_str()))
                                {
                                    module.items.push(item);
                                }
                            }
                            Err(error) => errors.push(error),
                        }
                        continue;
                    }
                    match self.module_function_declaration(function, &mut arrow_queue) {
                        Ok(item) => module.items.push(item),
                        Err(error) => errors.push(error),
                    }
                } else if let Declaration::ClassDeclaration(class) = decl {
                    match self.class_declaration(class) {
                        Ok(item) => module.items.push(item),
                        Err(error) => errors.push(error),
                    }
                    if let Some(id) = &class.id {
                        arrow_queue.mark_class_lowered(id.name.as_str());
                    }
                    self.drain_forward_arrow_queue(&mut arrow_queue, &mut module, &mut errors);
                } else if let Declaration::TSInterfaceDeclaration(interface) = decl {
                    match self.interface_declaration(interface) {
                        Ok(item) => module.items.push(item),
                        Err(error) => errors.push(error),
                    }
                } else if let Declaration::TSTypeAliasDeclaration(alias) = decl {
                    match self.type_alias_declaration(alias) {
                        Ok(item) => module.items.push(item),
                        Err(error) => errors.push(error),
                    }
                } else if let Declaration::TSNamespaceDeclaration(module_decl) = decl {
                    match self.type_namespace_declaration(module_decl) {
                        Ok(items) => module.items.extend(items),
                        Err(error) => errors.push(error),
                    }
                } else if let Declaration::VariableDeclaration(variable) = decl {
                    // Already lowered by the forward-arrow queue above.
                    if arrow_queue.is_lifted_exported(variable.span.start) {
                        continue;
                    }
                    match self.const_item_declarations(variable) {
                        Ok(items) => module.items.extend(items),
                        Err(error) => errors.push(error),
                    }
                    self.alias_exported_function_consts(variable);
                    self.bind_declared_self_imports();
                }
            } else if let Statement::ExportFromDeclaration(export) = statement {
                self.reexport_from_declaration(export, &mut module);
            } else if let Statement::ExportAllDeclaration(export) = statement {
                self.reexport_all_declaration(export, &mut module);
            }
        }

        // A self-import whose declaration no item loop statement declared is
        // a binding only the module body holds.
        self.erase_unbound_self_imports();
        self.settle_module_instances(program);

        // A top-level binding a closure reads before its declaration completes
        // (`const h = setInterval(() => clearInterval(h), 1)`) needs its local
        // reserved first, as a function body does; otherwise the closure's read
        // resolved to no binding at all and fabricated an erased value.
        if let Err(error) = self.predeclare_forward_referenced_locals_where(
            &program.body,
            &mut body,
            true,
            None,
            |builder, statement| !builder.is_predeclared_arrow_const_statement(statement),
        ) {
            errors.push(error);
        }
        self.stage = super::Stage::ModuleBody;
        self.unmarked_bindings = self.early_bindings();
        // The loop body leaves through `continue`s, so what a statement declared
        // is marked when the next one starts. A variable declaration marks
        // each binding where its own declarator ends (`variable_declaration`).
        let mut evaluated: Option<&Statement<'_>> = None;
        let exported_declarators = Self::exported_declarators(program)
            .into_iter()
            .map(|declarator| declarator.span.start)
            .collect::<std::collections::HashSet<_>>();
        for statement in &program.body {
            if let Some(done) = evaluated.replace(statement) {
                self.mark_evaluated(done, &mut body);
            }
            self.mark_namespaces_started(statement, &mut body);
            self.check_base_class_early_read(statement, &mut body);
            self.anchor_top_level_statement(
                self.span(statement.span().start, statement.span().end),
            );
            // A class definition evaluates its static initializers here, in
            // source order, though the class item was lowered above.
            if let Some(class) = module_class_declaration(statement)
                && let Some(item) = self
                    .class_item_lowered_at(self.span(class.span.start, class.span.end))
                    .map(|(item, _)| item)
            {
                let root = body.root;
                self.touch_module_class_frame(item, &mut body, root);
                self.touch_class_static_initializers(item, &mut body, root);
            }
            // An exported binding's initializer, lowered with the module's
            // items, runs here, where the source evaluates it.
            let declared = match statement {
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(variable) => Some(variable),
                    _ => None,
                },
                Statement::VariableDeclaration(variable) => Some(variable),
                _ => None,
            };
            if let Some(variable) = declared {
                let root = body.root;
                for declarator in variable
                    .declarations
                    .iter()
                    .filter(|declarator| exported_declarators.contains(&declarator.span.start))
                {
                    let (Some(binding), Some(init)) =
                        (declarator.id.get_binding_identifier(), &declarator.init)
                    else {
                        continue;
                    };
                    match self.store_awaited_slot(binding, init, &mut body, root) {
                        Ok(true) => {}
                        Ok(false) => {
                            self.force_module_slot_init(
                                binding.name.as_str(),
                                binding.span,
                                &mut body,
                                root,
                            );
                            if let Err(error) =
                                self.force_const_identity_slot(binding, init, &mut body, root)
                            {
                                errors.push(error);
                            }
                        }
                        Err(error) => errors.push(error),
                    }
                }
            }
            if matches!(
                statement,
                Statement::FunctionDeclaration(_)
                    | Statement::ClassDeclaration(_)
                    | Statement::TSInterfaceDeclaration(_)
                    | Statement::TSNamespaceDeclaration(_)
                    // `declare module "x"` is its own node in oxc. Skip it rather than falling
                    // through to the unsupported-statement diagnostic.
                    | Statement::TSExternalModuleDeclaration(_)
                    | Statement::TSGlobalDeclaration(_)
                    | Statement::TSTypeAliasDeclaration(_)
                    // Enums are consumed during the collection phase
                    // (`collect_module_enums`): their members are const-folded
                    // rather than lowered into a statement, so skip them here.
                    | Statement::TSEnumDeclaration(_)
                    | Statement::ImportDeclaration(_)
                    // The oxc 0.147 export split: `export const x` is an
                    // `ExportDeclaration` and `export {a} from 'm'` an
                    // `ExportFromDeclaration`. All three were the one
                    // `ExportNamedDeclaration` node before, and all three are
                    // consumed by the item pass above.
                    | Statement::ExportDeclaration(_)
                    | Statement::ExportFromDeclaration(_)
                    | Statement::ExportNamedDeclaration(_)
                    | Statement::ExportAllDeclaration(_)
                    // `export default name`: every other default export was
                    // written as its declaration (`export_declarations`).
                    | Statement::ExportDefaultDeclaration(_)
            ) {
                continue;
            }
            if self.is_predeclared_arrow_const_statement(statement) {
                continue;
            }
            // A static property on a function declaration was already recorded as a
            // const item by the prepass; lowering the assignment again here would put
            // it back into the never-called module-init body, where MIR rejects the
            // member target outright.
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && self.function_static_property_recorded(&expr_stmt.expression)
            {
                continue;
            }

            // A top-level hook registration is the test plan's (a scope hook)
            // or each test's (inlined per test), never module evaluation: the
            // module body runs once before the file's first test, and running
            // the hook's callback there too would repeat it.
            if let Statement::ExpressionStatement(expr_stmt) = statement
                && self.is_lifecycle_hook_call(&expr_stmt.expression)
            {
                continue;
            }
            if let Err(error) = self.statement(statement, &mut body) {
                errors.push(error);
            }
        }

        if let Some(done) = evaluated {
            self.mark_evaluated(done, &mut body);
        }
        self.stage = super::Stage::Items;

        // A module-scope `fn.prop = value` claimed onto a function-typed *local*
        // is only ever restored by a callable-interface coercion; nothing else
        // consumes the module body's registry, so a leftover here is a write
        // that would vanish from the output.
        self.report_unconsumed_callable_props(&mut errors);
        self.report_unproven_reads(&mut errors);

        // TypeScript declarations are visible throughout their module. A class
        // may therefore implement an interface declared later in the file. Its
        // eager validation skips that not-yet-lowered shape; validate every
        // emitted module class once more after declaration lowering completes.
        for item_id in module.items.clone() {
            if matches!(self.item_ref(item_id), Item::Class(_))
                && let Err(error) = self.validate_implements(item_id)
            {
                errors.push(error);
            }
        }

        self.record_js_names();
        if errors.is_empty() {
            self.report_unfilled_reservations(&mut errors);
        }
        if !errors.is_empty() {
            return Err(errors);
        }

        if let Some(lowered) = previous.take() {
            self.note_lowered_function(lowered, &module.items);
        }
        module.items.append(&mut self.overload_body_items);
        self.close_unchecked_generic_returns(&module.items);
        self.record_module_exports(program, &module, signatures);

        self.fn_ctx = outer_fn_ctx;
        // The body needs the async runtime when it awaits, or when it starts
        // work the event loop must finish before the program exits: a floating
        // promise (`run();` on an async function, whose result nobody awaits)
        // or a timer. Without this the emitted `main` returned while the work
        // sat queued, and an async top-level program printed nothing at all.
        module.is_async = self.body_needs_async_runtime(&body);
        if module.is_async {
            self.append_module_exit_drain(&mut body, span);
            // Every async body carries its await-point metadata; the module
            // body is no exception, and MIR rejects an async body without it.
            body.finish_async();
        }
        let body_id = self.ctx.krate.push_body(body);
        module.body = Some(body_id);
        if let Some(plan) = std::mem::take(&mut self.test_plan).finish(module.body) {
            self.ctx.krate.test_plans.push(plan);
        }
        self.settle_slot_reads(first_body);
        self.finish_int32_bodies(first_body, &module.items)
            .map_err(|error| vec![error])?;
        Ok(self.ctx.krate.push_module(module))
    }

    /// Append the event-loop drain that runs before the program exits.
    ///
    /// JavaScript does not exit while work is queued: Node drains its microtask
    /// queue and runs due timers, which is why a floating promise
    /// (`run();` on an async function) still prints there. Smelt returned from
    /// `main` immediately, so such a program printed NOTHING.
    ///
    /// The drain is [`smelt_hir::AsyncOp::ExitDrain`] — the runtime's
    /// run-until-idle entry, which polls queued promise tasks and fires due
    /// timers until neither has anything left, AND THEN stays alive while a
    /// referenced handle is open. Lowering it as the body's last statement
    /// rather than wrapping the emitted `main` keeps it part of what the
    /// program does: it composes with the body's own return, and it is an
    /// ordinary awaited op, so the throwing analysis treats it like any other
    /// and `main`'s signature stays consistent with its body.
    ///
    /// Node keeps the process alive while a handle is open — a listening
    /// `http.Server` is one — so `createServer(..).listen(3000)` must not return
    /// from `main`. A mid-program `await sleep(0)` must NOT wait on handles, so
    /// the exit drain is an operation of its own rather than a flag on `Sleep`.
    ///
    /// A module body has no early `return` to skip it — `return` at module
    /// scope is not legal TypeScript — so appending once at the end is enough.
    fn append_module_exit_drain(&mut self, body: &mut Body, span: Span) {
        let none_ty = self.ctx.krate.types.intern(Type::UNDEFINED);
        let future_ty = self.ctx.krate.types.intern(Type::Future(none_ty));
        let sleep = body.push_expr(Expr {
            kind: ExprKind::AsyncOp {
                op: smelt_hir::AsyncOp::ExitDrain,
                args: Vec::new(),
            },
            ty: future_ty,
            span,
        });
        let awaited = body.push_expr(Expr {
            kind: ExprKind::Await(sleep),
            ty: none_ty,
            span,
        });
        // `push_stmt` adds to the root block, which is the module body itself.
        body.push_stmt(smelt_hir::Stmt::Expr(awaited));
    }

    /// Return whether a module body needs the async runtime.
    ///
    /// Three things put work on the event loop, and each means the entry point
    /// cannot be a plain synchronous `fn main`:
    ///
    /// * an `await` -- the body suspends;
    /// * a value of future type produced anywhere in it. A floating promise
    ///   (`run();` where `run` is `async`) is exactly this: nothing awaits the
    ///   future, so only a drain at exit can run it. Node drains its microtask
    ///   queue before exiting, which is why the same program prints there;
    /// * a timer, whose callback likewise runs on the loop.
    ///
    /// Deliberately a scan of the lowered body rather than a flag threaded
    /// through every lowering path: the question is "did anything in here reach
    /// the event loop", and a body that did cannot be missed by a scan of what
    /// it actually produced.
    fn body_needs_async_runtime(&self, body: &Body) -> bool {
        self.body_reaches_event_loop(body, &mut Vec::new())
    }

    /// Whether `body`, or a function it calls, puts work on the event loop.
    ///
    /// The module-body scan above only saw the body's OWN expressions, so a
    /// program whose top level calls a synchronous helper that starts a
    /// server (`serve({ fetch: app.fetch, port })`, with `createServer(..)`
    /// and `listen(..)` inside `serve`) emitted a synchronous `main`: no
    /// runtime for the accept loop's `spawn_local` (it panicked with "there is
    /// no reactor running") and no exit drain to keep the process serving.
    /// Every function item the body references is followed (a reference is
    /// how a call names its callee); closures are not, because defining one
    /// schedules nothing. `visited` stops recursion.
    fn body_reaches_event_loop(&self, body: &Body, visited: &mut Vec<smelt_hir::BodyId>) -> bool {
        let reaches_through_callee =
            |builder: &Self, seen: &mut Vec<smelt_hir::BodyId>, id: smelt_hir::BodyId| {
                if seen.contains(&id) {
                    return false;
                }
                seen.push(id);
                let Some(callee_body) = usize::try_from(id.0)
                    .ok()
                    .and_then(|index| builder.ctx.krate.bodies.get(index))
                else {
                    return false;
                };
                builder.body_reaches_event_loop(callee_body, seen)
            };
        for expr in &body.exprs {
            let nested = match &expr.kind {
                ExprKind::Item(item, _) => match usize::try_from(item.0)
                    .ok()
                    .and_then(|index| self.ctx.krate.items.get(index))
                {
                    Some(Item::Function(function)) => function.body,
                    _ => None,
                },
                _ => None,
            };
            if let Some(id) = nested
                && reaches_through_callee(self, visited, id)
            {
                return true;
            }
            // A closure that arms a timer or starts a server when called is
            // event-loop work the body can reach through a value: a first-class
            // `const schedule = setTimeout; schedule(f, 0)` is a closure
            // wrapping the timer op, and its timer never fired because `main`
            // stayed synchronous with no drain. Only scheduling ops count here
            // (see `body_schedules_work`), so DEFINING an `async` arrow, whose
            // awaits run on the caller's loop, does not make `main` async.
            let closure_body = match &expr.kind {
                ExprKind::Lambda {
                    body: lambda_body, ..
                } => Some(*lambda_body),
                ExprKind::Closure(closure) => Some(closure.body),
                _ => None,
            };
            if let Some(closure_body) = closure_body
                && self.body_schedules_work(closure_body, &mut Vec::new())
            {
                return true;
            }
        }
        body.exprs.iter().any(|expr| {
            // An `AsyncOp` covers the timers (`Sleep`, `SetTimeout`) as well as
            // the HTTP operations, so one arm answers for every op that reaches
            // the loop directly.
            if matches!(expr.kind, ExprKind::Await(_) | ExprKind::AsyncOp { .. }) {
                return true;
            }
            // A `node:http` server is event-loop work with no `await` in sight:
            // `createServer(handler).listen(3000)` is a complete Node program
            // that runs forever, and its accept loop is a spawned task. Without
            // this arm such a program emitted a SYNCHRONOUS `main` — no runtime
            // for `spawn_local` to attach to, and no exit drain to keep the
            // process alive — so it bound a socket and returned immediately.
            if matches!(
                expr.kind,
                ExprKind::HttpCreateServer { .. }
                    | ExprKind::HttpCreateFetchServer { .. }
                    | ExprKind::HttpServerOp { .. }
                    // `stream.write(text, callback)` queues its callback.
                    | ExprKind::ProcessStream { .. }
            ) {
                return true;
            }
            // A value of FUTURE type anywhere in the body is a promise that
            // something has to drive. The floating case is the one that was
            // silently dropped: `run();` on an async function produces a future
            // nobody awaits, and only a drain at exit runs it.
            matches!(self.ctx.krate.types.get(expr.ty), Some(Type::Future(_)))
        })
    }
}

impl ModuleBuilder<'_> {
    /// Whether the body `id`, or a closure inside it, starts work the event
    /// loop must run: a timer, an interval, a spawned task, a promise
    /// continuation, a fetch, or a `node:http` server. Awaits and futures are
    /// not counted: they suspend the caller rather than queue new work.
    fn body_schedules_work(
        &self,
        id: smelt_hir::BodyId,
        visited: &mut Vec<smelt_hir::BodyId>,
    ) -> bool {
        if visited.contains(&id) {
            return false;
        }
        visited.push(id);
        let Some(body) = usize::try_from(id.0)
            .ok()
            .and_then(|index| self.ctx.krate.bodies.get(index))
        else {
            return false;
        };
        body.exprs.iter().any(|expr| match &expr.kind {
            ExprKind::AsyncOp { op, .. } => matches!(
                op,
                smelt_hir::AsyncOp::SetTimeout
                    | smelt_hir::AsyncOp::SetInterval
                    | smelt_hir::AsyncOp::SpawnLocal
                    | smelt_hir::AsyncOp::Then
                    | smelt_hir::AsyncOp::Catch
                    | smelt_hir::AsyncOp::Finally
                    | smelt_hir::AsyncOp::HttpFetch
                    | smelt_hir::AsyncOp::HttpGetText
            ),
            ExprKind::HttpCreateServer { .. }
            | ExprKind::HttpCreateFetchServer { .. }
            | ExprKind::HttpServerOp { .. }
            | ExprKind::ProcessStream { .. } => true,
            ExprKind::Lambda {
                body: lambda_body, ..
            } => self.body_schedules_work(*lambda_body, visited),
            ExprKind::Closure(closure) => self.body_schedules_work(closure.body, visited),
            _ => false,
        })
    }
}

/// The class a module-level statement declares: `class C {}`, `export class
/// C {}` or `export default class C {}`.
fn module_class_declaration<'s, 'a>(
    statement: &'s Statement<'a>,
) -> Option<&'s oxc::ast::ast::Class<'a>> {
    match statement {
        Statement::ClassDeclaration(class) => Some(class),
        Statement::ExportDeclaration(export) => match &export.declaration {
            Declaration::ClassDeclaration(class) => Some(class),
            _ => None,
        },
        Statement::ExportDefaultDeclaration(export) => match &export.declaration {
            oxc::ast::ast::ExportDefaultDeclarationKind::ClassDeclaration(class) => Some(class),
            _ => None,
        },
        _ => None,
    }
}
