//! Module globals: the type of each top-level binding a function body may read,
//! inferred from its annotation or initializer before bodies are lowered.

use super::super::{ConstCollection, InitializerLowering, ModuleBuilder};
use crate::SmeltError;
use crate::lowering::state::const_registry::ConstRegexp;
use oxc::ast::ast::{
    BindingIdentifier, BindingPattern, Declaration, Expression, Program, Statement,
};
use oxc::span::GetSpan;
use smelt_hir::{Body, ErasureReason, Item, Type};
use std::collections::{HashMap, HashSet};

impl ModuleBuilder<'_> {
    /// Collect typed top-level variables that functions may read or write.
    pub(in crate::lowering) fn collect_module_globals(&mut self, program: &Program<'_>) {
        for statement in &program.body {
            match statement {
                Statement::VariableDeclaration(variable) => {
                    self.collect_module_global_decl(variable);
                }
                Statement::ExportDeclaration(export) => {
                    if let Declaration::VariableDeclaration(variable) = &export.declaration {
                        self.collect_module_global_decl(variable);
                    }
                }
                _ => {}
            }
        }
    }

    /// Register annotated and inferred module-level variables for later function-body lookup.
    pub(in crate::lowering) fn collect_module_global_decl(
        &mut self,
        decl: &oxc::ast::ast::VariableDeclaration<'_>,
    ) {
        // `declare let process: …` says the HOST provides `process`. The
        // declaration still contributes the name's TYPE — that is all a
        // `declare` is — but recording it as an ordinary module global made
        // every read resolve through `module_global_expression`, which
        // fabricates the declared type's default value (`None`, `false`, `0`,
        // `""`, `{}`, `[]`) for a global whose initializer never ran, turning a
        // host lookup into a wrong compile-time constant. Recording the name
        // here lets `expr::references` consult the host/ambient-global path
        // first; see `ambient_value_declarations`.
        if decl.declare {
            for declarator in &decl.declarations {
                Self::collect_ambient_declaration_names(
                    &declarator.id,
                    &mut self.ambient_value_declarations,
                );
            }
        }
        for declarator in &decl.declarations {
            let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                if matches!(
                    decl.kind,
                    oxc::ast::ast::VariableDeclarationKind::Const
                        | oxc::ast::ast::VariableDeclarationKind::Let
                ) {
                    let span = self.span(declarator.span.start, declarator.span.end);
                    let ty = self.erase_at(
                        ErasureReason::DynamicOperator,
                        span,
                        "module-level destructuring",
                    );
                    Self::collect_module_global_pattern_bindings(
                        &declarator.id,
                        ty,
                        &mut self.module_globals,
                    );
                }
                continue;
            };
            // A binding whose initializer IS the ambient global object (the bare
            // alias, or the portable `(typeof globalThis === 'object' &&
            // globalThis) || ...` detection chain) names the global object, not a
            // value of its own. Recording the alias in this PREPASS is what makes
            // every body see it — including a function lowered before the
            // declaration — and stops the annotated-global path below from
            // registering the name with its declared type, whose reads fabricate
            // that type's default (an empty record for `any`) instead of
            // resolving against the modeled global.
            if let Some(init) = &declarator.init
                && (self.expr_is_global_alias(init) || self.expr_folds_to_global_alias(init))
            {
                self.imports
                    .mark_global_object_alias(binding.name.as_str().to_owned());
                continue;
            }
            // The class a call makes has its type before the call is lowered.
            if let Some(ty) = self.kept_class_type(&binding.name, binding.span.start) {
                self.module_globals.insert(binding.name.to_string(), ty);
                continue;
            }
            let folds = declarator
                .init
                .as_ref()
                .is_some_and(|init| !self.holds_function_of_module(init));
            if folds
                && decl.kind == oxc::ast::ast::VariableDeclarationKind::Const
                && let Some(init) = &declarator.init
                && let Some(object) = Self::object_const_initializer(init)
                && let declared = declarator
                    .type_annotation
                    .as_ref()
                    .and_then(|annotation| self.ts_type_to_hir(&annotation.type_annotation).ok())
                && let Ok(mut value) = {
                    // The declared annotation types the folded metadata, so a
                    // body that recreates the const (`paths[p][1]`) reads the
                    // declared tuple/list shapes rather than the literal's
                    // erased inference.
                    // Unannotated, the literal takes the type TypeScript
                    // inferred for the binding (`checker_literal_binding_type`).
                    let type_hint = declared.or_else(|| {
                        self.checker_literal_binding_type(binding.span.start, binding.span.end)
                    });
                    self.object_const_from_expression(object, type_hint)
                }
                && declared
                    .is_none_or(|ty| ty == value.ty || !self.binding_may_change(&binding.name))
            {
                if let Some(collection) = self.const_collection_from_object_const(&value) {
                    self.consts.set_object_value_collection(
                        binding.name.as_str().to_owned(),
                        collection.clone(),
                    );
                    self.publish_export(
                        |ctx| &mut ctx.object_value_collections,
                        binding.name.as_str().to_owned(),
                        collection,
                    );
                }
                value.site = Some(self.span(object.span.start, object.span.end));
                self.consts
                    .set_object(binding.name.as_str().to_owned(), value);
            } else if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const
                && let Some(init) = &declarator.init
                && let Some(object) = Self::object_const_initializer(init)
                && let Some(collection) = self.const_unknown_value_collection_from_object(object)
            {
                self.consts.set_object_value_collection(
                    binding.name.as_str().to_owned(),
                    collection.clone(),
                );
                self.publish_export(
                    |ctx| &mut ctx.object_value_collections,
                    binding.name.as_str().to_owned(),
                    collection,
                );
            }
            if matches!(
                decl.kind,
                oxc::ast::ast::VariableDeclarationKind::Const
                    | oxc::ast::ast::VariableDeclarationKind::Let
                    | oxc::ast::ast::VariableDeclarationKind::Var
            ) && let Some(init) = &declarator.init
                && let Expression::RegExpLiteral(literal) = init
            {
                let pattern = Self::regex_literal_pattern_text_without_flags(literal);
                let flags = literal.regex.flags.to_string();
                let ty = self.regexp_type();
                self.module_globals
                    .insert(binding.name.as_str().to_owned(), ty);
                if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const {
                    let site = self.span(literal.span.start, literal.span.end);
                    self.consts.set_regexp(
                        binding.name.as_str().to_owned(),
                        ConstRegexp {
                            pattern,
                            flags,
                            ty,
                            site,
                            is_shared: false,
                        },
                    );
                }
            }
            if matches!(
                decl.kind,
                oxc::ast::ast::VariableDeclarationKind::Const
                    | oxc::ast::ast::VariableDeclarationKind::Let
                    | oxc::ast::ast::VariableDeclarationKind::Var
            ) && let Some(init) = &declarator.init
                && let Ok(value) = self.literal_const_expression(init)
            {
                self.module_globals
                    .insert(binding.name.as_str().to_owned(), value.ty);
                if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const {
                    self.consts
                        .set_literal(binding.name.as_str().to_owned(), value);
                }
            }
            let Some(annotation) = &declarator.type_annotation else {
                if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const
                    && let Some(Expression::ArrowFunctionExpression(arrow)) = &declarator.init
                    && let Ok(ty) = self.local_arrow_function_type(arrow, None)
                {
                    self.module_globals
                        .insert(binding.name.as_str().to_owned(), ty);
                }
                if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const
                    && let Some(init) = &declarator.init
                    && (self.is_module_global_array_initializer(init)
                        || Self::object_const_initializer(init).is_some())
                {
                    let ty = self.unannotated_global_type(init, binding);
                    self.module_globals
                        .insert(binding.name.as_str().to_owned(), ty);
                    if let Some(mut collection) = self.const_collection_from_initializer(init, ty) {
                        collection.site = Some(self.span(init.span().start, init.span().end));
                        self.consts
                            .set_collection(binding.name.as_str().to_owned(), collection.clone());
                        self.publish_export(
                            |ctx| &mut ctx.const_collections,
                            binding.name.as_str().to_owned(),
                            collection,
                        );
                    }
                }
                if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const
                    && let Some(init) = &declarator.init
                    && !matches!(init, Expression::ArrowFunctionExpression(_))
                {
                    let ty = self.unannotated_global_type(init, binding);
                    self.module_globals
                        .insert(binding.name.as_str().to_owned(), ty);
                }
                continue;
            };
            if let Ok(ty) = self.ts_type_to_hir(&annotation.type_annotation) {
                self.module_globals
                    .insert(binding.name.as_str().to_owned(), ty);
                if decl.kind == oxc::ast::ast::VariableDeclarationKind::Const
                    && let Some(init) = &declarator.init
                    && let Some(mut collection) = self.declared_const_collection(init, ty)
                {
                    collection.site = Some(self.span(init.span().start, init.span().end));
                    self.consts
                        .set_collection(binding.name.as_str().to_owned(), collection.clone());
                    self.publish_export(
                        |ctx| &mut ctx.const_collections,
                        binding.name.as_str().to_owned(),
                        collection,
                    );
                }
            }
        }
    }

    /// Whether the initializer `init` holds a function that reads what the
    /// module declares.
    ///
    /// Such an initializer has no folded value: folding lowers the function
    /// now, before the module's bindings have their slots and its functions
    /// their items, so the function would read a copy of its own of `store` in
    /// `const api = { add: (s) => { store.list.push(s); } }`. A constant
    /// holding a primitive is its value wherever it is read.
    fn holds_function_of_module(&self, init: &Expression<'_>) -> bool {
        self.ctx
            .module_graph
            .module(&self.module_key)
            .is_some_and(|module| {
                Self::nested_functions_free_names(init)
                    .iter()
                    .any(|name| module.declares_value(name) && self.consts.literal(name).is_none())
            })
    }

    /// The type of an unannotated module `const`, before the module's
    /// functions are lowered: its initializer's own type, else (the
    /// initializer calls a function declared further down) the checker's.
    fn unannotated_global_type(
        &mut self,
        init: &Expression<'_>,
        binding: &BindingIdentifier<'_>,
    ) -> smelt_hir::TypeId {
        if let Ok(ty) = self.infer_module_global_literal_type(init, binding) {
            return ty;
        }
        let checked = self.checker_binding_type(binding.span.start, binding.span.end);
        checked
            .filter(|ty| self.ctx.krate.types.get(*ty) != Some(&Type::Unknown))
            .or_else(|| self.type_before_slots(init))
            .unwrap_or_else(|| {
                let span = self.span(init.span().start, init.span().end);
                self.erase_at(
                    ErasureReason::MissingAnnotation,
                    span,
                    "module global initializer",
                )
            })
    }

    /// The type of the initializer `init` when it reads a binding of the module
    /// that has no slot yet (`{ n: 0, get next() { calls += 1; .. } }`, a type the
    /// checker has no name for): what such a read answers has its recorded type,
    /// and nothing lowered here is kept.
    fn type_before_slots(&mut self, init: &Expression<'_>) -> Option<smelt_hir::TypeId> {
        let outer = std::mem::replace(
            &mut self.initializer_lowering,
            InitializerLowering::TypeOnly,
        );
        let ty = self.infer_module_global_initializer_type(init).ok();
        self.initializer_lowering = outer;
        ty.filter(|found| self.ctx.krate.types.get(*found) != Some(&Type::Unknown))
    }

    /// Drop folded collection metadata for bindings lifted to mutable globals.
    ///
    /// `collect_module_globals` folds an annotated `const xs: T[] = [...]`
    /// before it is known whether the module writes through `xs`. A written
    /// binding lifts to a `MutableGlobal` slot, and every read must see that
    /// slot: a folded copy of the initializer would silently read the stale
    /// initial elements.
    pub(super) fn forget_lifted_const_collections(&mut self) {
        let lifted: Vec<String> = self.mutable_global_items.keys().cloned().collect();
        for name in lifted {
            if self.consts.forget_collection(&name) {
                let key = self.export_key(name);
                self.ctx.const_collections.write().remove(&key);
            }
        }
    }

    /// Drop the folded object or collection value of `name`, which is being
    /// lifted to a module slot so every read sees its one object.
    pub(super) fn forget_folded_aggregate(&mut self, name: &str) {
        self.consts.forget_object(name);
        if self.consts.forget_collection(name) {
            let key = self.export_key(name.to_owned());
            self.ctx.const_collections.write().remove(&key);
        }
    }

    /// Fold an ANNOTATED module-level array/`Set` const into collection metadata.
    ///
    /// An unannotated `const xs = [1]` already records its literal elements so
    /// function and closure bodies recreate the value; an annotated
    /// `const xs: number[] = [1]` recorded only its type, and every body read
    /// then fabricated the declared type's default (`[]`, or an erased `none`
    /// inside a closure). This gives the annotated spelling the same metadata,
    /// typed by the annotation, but only when each folded element's own type is
    /// exactly the declared element type — an element that would need a
    /// coercion (`(number | undefined)[]` holding `1`) is left unfolded.
    fn declared_const_collection(
        &mut self,
        init: &Expression<'_>,
        declared_ty: smelt_hir::TypeId,
    ) -> Option<ConstCollection> {
        let element_ty = match self.ctx.krate.types.get(declared_ty)? {
            Type::List(element_ty) | Type::Set(element_ty) => *element_ty,
            _ => return None,
        };
        let mut collection = self.const_collection_from_initializer(init, declared_ty)?;
        collection.ty = declared_ty;
        let set_ty = matches!(self.ctx.krate.types.get(declared_ty), Some(Type::Set(_)));
        (collection.is_set == set_ty && collection.items.iter().all(|item| item.ty == element_ty))
            .then_some(collection)
    }

    /// Record every name an ambient declaration's binding pattern introduces.
    ///
    /// Destructuring an ambient declaration is legal TypeScript, so the whole
    /// pattern is walked rather than only the plain identifier form.
    fn collect_ambient_declaration_names(
        pattern: &BindingPattern<'_>,
        names: &mut HashSet<String>,
    ) {
        match pattern {
            BindingPattern::BindingIdentifier(binding) => {
                names.insert(binding.name.as_str().to_owned());
            }
            BindingPattern::ObjectPattern(object) => {
                for property in &object.properties {
                    Self::collect_ambient_declaration_names(&property.value, names);
                }
                if let Some(rest) = &object.rest {
                    Self::collect_ambient_declaration_names(&rest.argument, names);
                }
            }
            BindingPattern::ArrayPattern(array) => {
                for element in array.elements.iter().flatten() {
                    Self::collect_ambient_declaration_names(element, names);
                }
                if let Some(rest) = &array.rest {
                    Self::collect_ambient_declaration_names(&rest.argument, names);
                }
            }
            BindingPattern::AssignmentPattern(assignment) => {
                Self::collect_ambient_declaration_names(&assignment.left, names);
            }
        }
    }

    /// Register simple names from a non-identifier module-level binding pattern.
    pub(in crate::lowering) fn collect_module_global_pattern_bindings(
        pattern: &BindingPattern<'_>,
        ty: smelt_hir::TypeId,
        module_globals: &mut HashMap<String, smelt_hir::TypeId>,
    ) {
        match pattern {
            BindingPattern::BindingIdentifier(binding) => {
                module_globals.insert(binding.name.as_str().to_owned(), ty);
            }
            BindingPattern::ObjectPattern(object) => {
                for property in &object.properties {
                    Self::collect_module_global_pattern_bindings(
                        &property.value,
                        ty,
                        module_globals,
                    );
                }
                if let Some(rest) = &object.rest {
                    Self::collect_module_global_pattern_bindings(
                        &rest.argument,
                        ty,
                        module_globals,
                    );
                }
            }
            BindingPattern::ArrayPattern(array) => {
                for element in array.elements.iter().flatten() {
                    Self::collect_module_global_pattern_bindings(element, ty, module_globals);
                }
                if let Some(rest) = &array.rest {
                    Self::collect_module_global_pattern_bindings(
                        &rest.argument,
                        ty,
                        module_globals,
                    );
                }
            }
            BindingPattern::AssignmentPattern(assignment) => {
                Self::collect_module_global_pattern_bindings(&assignment.left, ty, module_globals);
            }
        }
    }

    /// Return true for const array initializers whose values must be visible in functions.
    pub(in crate::lowering) fn is_module_global_array_initializer(
        &self,
        init: &Expression<'_>,
    ) -> bool {
        match init {
            Expression::ArrayExpression(_) => true,
            Expression::NewExpression(new_expr) => matches!(
                &new_expr.callee,
                Expression::Identifier(callee)
                    if self.host_global_named(callee.name.as_str()).is_some_and(|host| matches!(host.name(), "Set" | "Map"))
                        || smelt_stdlib::is_typed_array_class_name(callee.name.as_str())
            ),
            Expression::CallExpression(call) => {
                self.object_values_identifier_argument(call).is_some()
            }
            Expression::TSAsExpression(as_expr) => {
                self.is_module_global_array_initializer(&as_expr.expression)
            }
            Expression::TSSatisfiesExpression(satisfies) => {
                self.is_module_global_array_initializer(&satisfies.expression)
            }
            Expression::TSNonNullExpression(non_null) => {
                self.is_module_global_array_initializer(&non_null.expression)
            }
            Expression::ParenthesizedExpression(parenthesized) => {
                self.is_module_global_array_initializer(&parenthesized.expression)
            }
            _ => false,
        }
    }

    /// The type of the unannotated constant `binding`: the one TypeScript
    /// inferred, when the literal it holds lowers as that record
    /// (`checker_literal_binding_type`), as the binding's own declaration takes
    /// it, else its initializer's.
    pub(super) fn infer_module_global_literal_type(
        &mut self,
        init: &Expression<'_>,
        binding: &BindingIdentifier<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        if let Some(ty) = self.checker_literal_binding_type(binding.span.start, binding.span.end) {
            return Ok(ty);
        }
        let inferred = self.infer_module_global_initializer_type(init)?;
        Ok(self
            .instance_type_arguments(inferred, binding)
            .unwrap_or(inferred))
    }

    /// The type of the constant `binding` with its type arguments, when
    /// `inferred` is an instance without any: `const s = new Stack<number>()`
    /// is typed before the class is lowered, when nothing says yet that it takes
    /// one. TypeScript knows.
    fn instance_type_arguments(
        &mut self,
        inferred: smelt_hir::TypeId,
        binding: &BindingIdentifier<'_>,
    ) -> Option<smelt_hir::TypeId> {
        let class_of = |builder: &Self, ty| match builder.ctx.krate.types.get(ty) {
            Some(Type::Class { name, args }) => Some((*name, args.is_empty())),
            _ => None,
        };
        let (class, true) = class_of(self, inferred)? else {
            return None;
        };
        let checked = self.checker_binding_type(binding.span.start, binding.span.end)?;
        (class_of(self, checked) == Some((class, false))).then_some(checked)
    }

    /// Infer the type of a top-level constant initializer for later test-body reads.
    ///
    /// The initializer is lowered into a scratch body only to read its type,
    /// and the lowering is rolled back afterwards: a closure inside it
    /// (`const server = serve({ fetch: async (r) => .. })`) allocates a real
    /// body in the crate, and leaving that orphan behind made MIR lower a body
    /// no expression refers to — for an async closure, one whose `await`s sit
    /// in a function never marked async, which failed the whole build. The real
    /// lowering of the declaration builds the closure again where it belongs.
    pub(in crate::lowering) fn infer_module_global_initializer_type(
        &mut self,
        init: &Expression<'_>,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        // An alias of an earlier module binding (`const amap = lmap`) has that
        // binding's recorded type. Probing the read instead would type it by
        // the binding's folded replay, which spells a folded `Map` as a record.
        if let Expression::Identifier(target) = init.without_parentheses()
            && let Some(ty) = self.module_globals.get(target.name.as_str()).copied()
        {
            return Ok(ty);
        }
        let mut body = Body::new(None, self.expression_span(init));
        let mark = self.speculation_mark(&body);
        let result = self
            .expression_with_hint(init, &mut body, None)
            .map(|expr| Self::expr_ty(&body, expr));
        self.roll_back_to(mark, &mut body);
        result
    }

    /// The type of a declaration with no annotation, from its initializer, for
    /// one that is only declared yet; `binding` is the name the checker types
    /// (`export default f()` has none, so the initializer's own type is asked).
    ///
    /// The initializer may read what has not lowered yet, or a variable of the
    /// function around ([`Self::reads_enclosing_variable`]), and then only the
    /// checker knows its type.
    pub(in crate::lowering) fn declared_initializer_type(
        &mut self,
        init: &Expression<'_>,
        binding: oxc::span::Span,
    ) -> Result<smelt_hir::TypeId, SmeltError> {
        let inferred = (!self.reads_enclosing_variable(init))
            .then(|| self.infer_module_global_initializer_type(init));
        if let Some(Ok(ty)) = inferred
            && !matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown))
        {
            return Ok(ty);
        }
        let span = init.without_parentheses().span();
        self.checker_binding_type(binding.start, binding.end)
            .or_else(|| self.checker_binding_type(span.start, span.end))
            .map(Ok)
            .or(inferred)
            .unwrap_or_else(|| Ok(self.erase_with(ErasureReason::ByName, "enclosing variable")))
    }

    /// Whether `init` reads a variable of the function around it.
    ///
    /// The scratch body that types an initializer holds none of them, and a
    /// local's number says another one there: in `(late = (x: number) => n)` the
    /// first local of the function around, `n`, would be the arrow's own `x`.
    fn reads_enclosing_variable(&self, init: &Expression<'_>) -> bool {
        Self::expression_free_names(init)
            .iter()
            .any(|name| self.scope.is_bound(name))
    }

    /// Re-infer, from its initializer, the type of every unannotated module
    /// `const` that `collect_module_globals` recorded as `Unknown`.
    ///
    /// That pass runs before function items are predeclared (its types feed
    /// the signatures, `typeof x` among them), so an initializer that CALLS a
    /// module function (`const job = makeJob(..)`) cannot be typed there. Run
    /// once the signatures exist, the same probe types it.
    ///
    /// Only a binding the earlier passes did not commit to an erased shape is
    /// refined: one that became a module slot (whose item type is updated with
    /// it) or one no separately lowered body reads. A binding read from an item
    /// context WITHOUT a slot is the erased-call path (`const validate =
    /// wrap(fn)` called as `validate(x)`; see `collect_mutable_globals`), which
    /// relies on its `Unknown` type, so it is left as it was.
    pub(super) fn refine_unknown_module_global_types(
        &mut self,
        program: &Program<'_>,
        item_reads: &HashSet<String>,
    ) {
        // Compared by shape, not by interning `Unknown`: the type table is
        // what decides whether the erased runtime is emitted, so a pass that
        // only LOOKS for erased bindings must not add the type itself.
        let is_unknown = |builder: &Self, ty: smelt_hir::TypeId| {
            matches!(builder.ctx.krate.types.get(ty), Some(Type::Unknown))
        };
        for statement in &program.body {
            let variable = match statement {
                Statement::VariableDeclaration(variable) => variable,
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(variable) => variable,
                    _ => continue,
                },
                _ => continue,
            };
            if variable.declare || variable.kind != oxc::ast::ast::VariableDeclarationKind::Const {
                continue;
            }
            for declarator in &variable.declarations {
                let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                    continue;
                };
                let name = binding.name.as_str();
                let Some(init) = &declarator.init else {
                    continue;
                };
                let Some(&recorded) = self.module_globals.get(name) else {
                    continue;
                };
                let slot = self.mutable_global_items.get(name).copied();
                let span = self.span(binding.span.start, binding.span.end);
                if let Some(item) = slot
                    && self.reserved_item(name, span).is_none()
                {
                    self.view_claim_in_slot(item, recorded, init);
                }
                if declarator.type_annotation.is_some()
                    || matches!(init, Expression::ArrowFunctionExpression(_))
                    || !is_unknown(self, recorded)
                {
                    continue;
                }
                if slot.is_none() && item_reads.contains(name) {
                    continue;
                }
                let Ok(ty) = self.infer_module_global_initializer_type(init) else {
                    continue;
                };
                if is_unknown(self, ty) {
                    continue;
                }
                self.module_globals.insert(name.to_owned(), ty);
                if let Some(item) = slot
                    && !self.ctx.assertion_view_slots.contains_key(&item)
                    && let Some(Item::MutableGlobal(global)) = self
                        .ctx
                        .krate
                        .items
                        .get_mut(usize::try_from(item.0).unwrap_or(usize::MAX))
                    && matches!(self.ctx.krate.types.get(global.ty), Some(Type::Unknown))
                {
                    global.ty = ty;
                }
            }
        }
    }
}
