//! Module binding usage: which top-level bindings are written, read from a
//! hoisted item body, or called, as the AST visitors find them. These facts decide
//! which bindings become module slots.

use super::super::ModuleBuilder;
use super::inner_objects::{InnerRead, ReadStep};
use crate::lowering::js_text::js_str_text;
use oxc::ast::ast::{BindingPattern, Declaration, Expression, Program, Statement};
use std::collections::{HashMap, HashSet};

impl ModuleBuilder<'_> {
    /// Collect the names of every binding reassigned or updated inside a
    /// hoisted item body: top-level function declarations, class declarations,
    /// and `const` arrow/function initializers (all of which lower to items
    /// with no access to a module-body local).
    ///
    /// Mutations written directly in module-body statements — including inline
    /// callbacks such as `forEach` bodies — are deliberately NOT collected:
    /// there the binding lowers to an ordinary mutable module-body local and
    /// the existing assignment path already works, byte-identical to today.
    /// Within each scanned subtree the collection is a conservative
    /// over-approximation (it ignores inner shadowing scopes), which is
    /// sufficient to decide which module-level `let`/`var` bindings need the
    /// mutable-global lift.
    pub(super) fn collect_mutated_names(
        program: &Program<'_>,
    ) -> (HashSet<String>, HashSet<String>, HashSet<String>) {
        use oxc::ast_visit::Visit;
        let mut collector = MutatedNameCollector {
            names: HashSet::new(),
            mutated_through: HashSet::new(),
            mutated_through_nested: HashSet::new(),
        };
        for statement in &program.body {
            let declaration = match statement {
                Statement::FunctionDeclaration(function) => {
                    collector.visit_function(function, oxc::semantic::ScopeFlags::Function);
                    continue;
                }
                Statement::ClassDeclaration(class) => {
                    collector.visit_class(class);
                    continue;
                }
                Statement::VariableDeclaration(decl) => {
                    Self::collect_mutated_names_in_const_callables(&mut collector, decl);
                    continue;
                }
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                Statement::ExportDefaultDeclaration(_) => None,
                _ => None,
            };
            match declaration {
                Some(Declaration::FunctionDeclaration(function)) => {
                    collector.visit_function(function, oxc::semantic::ScopeFlags::Function);
                }
                Some(Declaration::ClassDeclaration(class)) => {
                    collector.visit_class(class);
                }
                Some(Declaration::VariableDeclaration(decl)) => {
                    Self::collect_mutated_names_in_const_callables(&mut collector, decl);
                }
                _ => {}
            }
        }
        (
            collector.names,
            collector.mutated_through,
            collector.mutated_through_nested,
        )
    }

    /// Collect every name assigned, updated, or written through ANYWHERE in the
    /// program — module-body statements included.
    ///
    /// [`Self::collect_mutated_names`] deliberately scans only hoisted item
    /// bodies, because a binding mutated only by module-body statements keeps an
    /// ordinary module-body local. That is right exactly until an item body
    /// READS the binding: then the write and the read have to meet in one
    /// storage location, which only a module slot provides. The caller
    /// intersects this set with the item-context reads to find those bindings.
    /// The scan ignores shadowing, so it over-approximates — a spurious entry
    /// costs a slot, which still holds the binding's one value.
    pub(super) fn collect_all_mutated_names(
        program: &Program<'_>,
    ) -> (HashSet<String>, HashSet<String>, HashSet<String>) {
        use oxc::ast_visit::Visit;
        let mut collector = MutatedNameCollector {
            names: HashSet::new(),
            mutated_through: HashSet::new(),
            mutated_through_nested: HashSet::new(),
        };
        collector.visit_program(program);
        (
            collector.names,
            collector.mutated_through,
            collector.mutated_through_nested,
        )
    }

    /// The names `statements` write anywhere, at any depth (nested functions
    /// included): an assignment or update target, or a write through the
    /// binding at any depth (`name[k] = v`, `name.push(v)`, `name.a.b = v`).
    /// Shadowing is ignored, so the set over-approximates.
    pub(in crate::lowering) fn statements_written_names(
        statements: &[Statement<'_>],
    ) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut collector = MutatedNameCollector {
            names: HashSet::new(),
            mutated_through: HashSet::new(),
            mutated_through_nested: HashSet::new(),
        };
        for statement in statements {
            collector.visit_statement(statement);
        }
        let mut written = collector.names;
        written.extend(collector.mutated_through);
        written.extend(collector.mutated_through_nested);
        written
    }

    /// The free names `expression` reads.
    pub(in crate::lowering) fn expression_free_names(
        expression: &Expression<'_>,
    ) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut collector = ReadNameCollector {
            names: HashSet::new(),
            bound: HashSet::new(),
        };
        collector.visit_expression(expression);
        collector.into_free_names()
    }

    /// The free names `class` reads: what it extends, and what its members read.
    pub(in crate::lowering) fn class_free_names(
        class: &oxc::ast::ast::Class<'_>,
    ) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut collector = ReadNameCollector {
            names: HashSet::new(),
            bound: HashSet::new(),
        };
        collector.visit_class(class);
        collector.into_free_names()
    }

    /// The free names of the functions written inside `expression`.
    pub(super) fn nested_functions_free_names(expression: &Expression<'_>) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut collector = FunctionReadCollector {
            names: HashSet::new(),
        };
        collector.visit_expression(expression);
        collector.names
    }

    /// Collect every module binding read from a body lowered SEPARATELY from
    /// the module body, closed over module-slot initializers.
    ///
    /// The seed is [`Self::collect_hoisted_body_reads`]: function and class
    /// declarations, `const` arrow/function initializers and replayed
    /// object/array literals. A module binding in that set cannot be read
    /// through a module-body local, so it becomes a module slot unless a folded
    /// value is provably identical — and a slot's initializer is itself lowered
    /// into a synthesized nullary function item (see
    /// [`Self::lower_pending_mutable_global_init`]), which has no module-body
    /// locals either. So the free names of every such binding's initializer
    /// are item-context reads too, and the set is closed to a fixed point:
    ///
    /// ```ts
    /// const double = (n: number) => n * 2;
    /// const table: Record<string, number> = { four: double(2) };
    /// function lookup(key: string) { return table[key]; }
    /// ```
    ///
    /// `table` is read by `lookup`, so its initializer runs in an item context,
    /// so `double` is read from one — and must be an item or a slot, never a
    /// default-returning stub.
    ///
    /// Over-approximation (an initializer whose binding ends up folded after
    /// all) only adds names that must then be folded or lifted themselves,
    /// which is always correct.
    ///
    /// In a test module the test and hook callbacks are such bodies too: each
    /// test lowers to its own function, and every test of a file runs in ONE
    /// module instance (vitest's per-file isolation, which the generated test
    /// runner reproduces), so a module binding a test reads is module state
    /// the file's tests share, never a per-test copy. `test_module` adds the
    /// top-level expression statements (`test(..)`, `describe(..)`, hooks) to
    /// the seed.
    pub(in crate::lowering) fn collect_item_context_reads(
        program: &Program<'_>,
        test_module: bool,
    ) -> HashSet<String> {
        let mut reads = Self::collect_hoisted_body_reads(program, test_module);
        for statement in &program.body {
            // An exported constant is an item of its own.
            if let Statement::ExportDeclaration(export) = statement
                && let Declaration::VariableDeclaration(variable) = &export.declaration
                && !variable.declare
            {
                for init in variable
                    .declarations
                    .iter()
                    .filter(|declarator| declarator.id.is_binding_identifier())
                    .filter_map(|declarator| declarator.init.as_ref())
                {
                    reads.extend(Self::expression_free_names(init));
                }
            }
        }
        Self::close_over_initializers(program, reads)
    }

    /// `names`, with every name that the initializer of one of them reads, and so on.
    pub(super) fn close_over_initializers(
        program: &Program<'_>,
        mut names: HashSet<String>,
    ) -> HashSet<String> {
        let initializers = program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::VariableDeclaration(variable) => Some(variable),
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(variable) => Some(variable),
                    _ => None,
                },
                _ => None,
            })
            .filter(|variable| !variable.declare)
            .flat_map(|variable| &variable.declarations)
            .filter_map(|declarator| match (&declarator.id, &declarator.init) {
                (BindingPattern::BindingIdentifier(binding), Some(init)) => {
                    Some((binding.name.as_str(), init))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut expanded: HashSet<&str> = HashSet::new();
        loop {
            let mut changed = false;
            for (name, init) in &initializers {
                if names.contains(*name) && expanded.insert(name) {
                    let known = names.len();
                    names.extend(Self::expression_free_names(init));
                    changed |= names.len() != known;
                }
            }
            if !changed {
                return names;
            }
        }
    }

    /// Names of the module-level identifier bindings declared WITH an
    /// initializer (ambient declarations excluded).
    pub(super) fn initialized_module_binding_names(program: &Program<'_>) -> HashSet<String> {
        let mut names = HashSet::new();
        for statement in &program.body {
            let variable = match statement {
                Statement::VariableDeclaration(variable) => variable,
                Statement::ExportDeclaration(export) => {
                    let Declaration::VariableDeclaration(variable) = &export.declaration else {
                        continue;
                    };
                    variable
                }
                _ => continue,
            };
            if variable.declare {
                continue;
            }
            for declarator in &variable.declarations {
                if let BindingPattern::BindingIdentifier(binding) = &declarator.id
                    && declarator.init.is_some()
                {
                    names.insert(binding.name.as_str().to_owned());
                }
            }
        }
        names
    }

    /// The names the module's exported variable declarations bind.
    pub(super) fn exported_variable_names(program: &Program<'_>) -> HashSet<String> {
        program
            .body
            .iter()
            .filter_map(|statement| match statement {
                Statement::ExportDeclaration(export) => match &export.declaration {
                    Declaration::VariableDeclaration(variable) if !variable.declare => {
                        Some(&variable.declarations)
                    }
                    _ => None,
                },
                _ => None,
            })
            .flatten()
            .flat_map(|declarator| declarator.id.get_binding_identifiers())
            .map(|binding| binding.name.to_string())
            .collect()
    }

    /// Fold each never-mutated module `let`/`var` with a literal initializer
    /// exactly like a `const`.
    ///
    /// A binding no statement anywhere assigns is a constant in all but
    /// spelling, so its literal is provably the one value every reader sees.
    /// Only `const` was folded before, and an item body reading `let greeting =
    /// 'hello'` fabricated the declared type's default (`""`) instead.
    pub(super) fn fold_unmutated_module_let_literals(
        &mut self,
        program: &Program<'_>,
        mutated_anywhere: &HashSet<String>,
        item_reads: &HashSet<String>,
    ) {
        for statement in &program.body {
            let variable = match statement {
                Statement::VariableDeclaration(variable) => variable,
                Statement::ExportDeclaration(export) => {
                    let Declaration::VariableDeclaration(variable) = &export.declaration else {
                        continue;
                    };
                    variable
                }
                _ => continue,
            };
            if variable.declare || variable.kind == oxc::ast::ast::VariableDeclarationKind::Const {
                continue;
            }
            for declarator in &variable.declarations {
                let BindingPattern::BindingIdentifier(binding) = &declarator.id else {
                    continue;
                };
                let name = binding.name.as_str();
                // Only an item-read binding needs the fold: a module-body read
                // already reads the binding's own local.
                if !item_reads.contains(name)
                    || mutated_anywhere.contains(name)
                    || self.consts.literal(name).is_some()
                {
                    continue;
                }
                let Some(init) = &declarator.init else {
                    continue;
                };
                // The folded literal must carry the binding's recorded type, so
                // an item-body read sees the type a module-body read does.
                if let Ok(value) = self.literal_const_expression(init)
                    && self
                        .module_globals
                        .get(name)
                        .is_some_and(|recorded| *recorded == value.ty)
                {
                    self.consts.set_literal(name.to_owned(), value);
                }
            }
        }
    }

    /// Collect every name the program reads as a VALUE whose identity can be
    /// observed, anywhere (module body and items alike).
    ///
    /// A folded object/array/collection const is replayed at each item-context
    /// read: every read builds a new object holding the literal's contents.
    /// That is the source's value only while no reader can tell two reads
    /// apart. A bare read hands out the object itself (`return items`, `const
    /// alias = items`, `f(items)`, `x === items`, `{ items }`), after which a
    /// write through the received handle, or an identity comparison, sees a
    /// different object than the next read. Those bindings need the one
    /// storage a module slot gives them.
    ///
    /// Reads that only look INTO the object do not hand it out: a member access
    /// or method call on it (`items.length`, `items[0]`, `items.map(f)`), the
    /// iterable of a `for...of`, a spread (`[...items]` copies), and `typeof
    /// items`. They are returned apart, as paths ([`InnerRead`]), because the
    /// value they reach can be an object of its own. A write through it lifts the
    /// binding on its own (see [`Self::collect_mutated_names`]). The scan
    /// ignores shadowing, so it over-approximates; a spurious entry costs a
    /// slot, which still holds the binding's one value.
    pub(super) fn collect_identity_observed_names(
        program: &Program<'_>,
    ) -> (HashSet<String>, Vec<InnerRead>) {
        use oxc::ast_visit::Visit;
        let mut collector = IdentityReadCollector {
            names: HashSet::new(),
            inner: Vec::new(),
        };
        collector.visit_program(program);
        (collector.names, collector.inner)
    }

    /// The module bindings a separately lowered body reads though it stands
    /// ABOVE the binding's declaration: a function or class declaration
    /// (exported or not), or a `const` arrow/function initializer,
    /// that names a top-level `const`/`let`/`var` declared further down.
    ///
    /// Such a body is lowered before the declaration's own statement, so it
    /// cannot read an item that statement creates (an exported constant's
    /// const item): it must read the binding through a slot that exists from
    /// the start. JavaScript resolves the name when the body RUNS, so where
    /// the body stands says nothing about the value it reads; only Smelt's
    /// source-ordered lowering makes the position matter. The module's import of
    /// its own export names the declaration too.
    pub(super) fn collect_reads_above_declarations(
        &self,
        program: &Program<'_>,
    ) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut declared_at: HashMap<&str, usize> = HashMap::new();
        for (index, statement) in program.body.iter().enumerate() {
            let variable = match statement {
                Statement::VariableDeclaration(variable) => variable,
                Statement::ExportDeclaration(export) => {
                    let Declaration::VariableDeclaration(variable) = &export.declaration else {
                        continue;
                    };
                    variable
                }
                _ => continue,
            };
            if variable.declare {
                continue;
            }
            for declarator in &variable.declarations {
                if let BindingPattern::BindingIdentifier(binding) = &declarator.id {
                    declared_at.entry(binding.name.as_str()).or_insert(index);
                }
            }
        }
        let mut above = HashSet::new();
        for (index, statement) in program.body.iter().enumerate() {
            let mut collector = ReadNameCollector {
                names: HashSet::new(),
                bound: HashSet::new(),
            };
            let declaration = match statement {
                Statement::ExportDeclaration(export) => &export.declaration,
                other => match other.as_declaration() {
                    Some(declaration) => declaration,
                    None => continue,
                },
            };
            match declaration {
                Declaration::FunctionDeclaration(function) => {
                    collector.visit_function(function, oxc::semantic::ScopeFlags::Function);
                }
                Declaration::ClassDeclaration(class) => collector.visit_class(class),
                Declaration::VariableDeclaration(decl) => {
                    Self::collect_hoisted_reads_in_const_callables(&mut collector, decl);
                }
                _ => continue,
            }
            let mut names = collector.into_free_names();
            self.add_self_import_targets(&mut names);
            Self::declared_below(names, &declared_at, index, &mut above);
        }
        above
    }

    /// The `names` read at statement `index` whose top-level declaration comes
    /// after it.
    fn declared_below(
        names: HashSet<String>,
        declared_at: &HashMap<&str, usize>,
        index: usize,
        above: &mut HashSet<String>,
    ) {
        #[expect(clippy::iter_over_hash_type, reason = "set union")]
        for name in names {
            if declared_at.get(name.as_str()).is_some_and(|at| *at > index) {
                above.insert(name);
            }
        }
    }

    /// Collect every identifier name read inside a hoisted item body.
    ///
    /// Same statement dispatch as [`Self::collect_mutated_names`] — top-level
    /// function and class declarations, exported or not, plus `const`
    /// arrow/function initializers — because "positions that lower to an item"
    /// is the same set for reads as for writes. Statements of the module body
    /// itself are NOT visited: a binding used only there keeps its ordinary
    /// module-body local and lowers byte-identically to before. A test
    /// module's other top-level statements are (`test_module`): they register
    /// tests and hooks, which lower to functions of their own.
    fn collect_hoisted_body_reads(program: &Program<'_>, test_module: bool) -> HashSet<String> {
        use oxc::ast_visit::Visit;
        let mut collector = ReadNameCollector {
            names: HashSet::new(),
            bound: HashSet::new(),
        };
        for statement in &program.body {
            let declaration = match statement {
                Statement::FunctionDeclaration(function) => {
                    collector.visit_function(function, oxc::semantic::ScopeFlags::Function);
                    continue;
                }
                Statement::ClassDeclaration(class) => {
                    collector.visit_class(class);
                    continue;
                }
                Statement::VariableDeclaration(decl) => {
                    Self::collect_hoisted_reads_in_const_callables(&mut collector, decl);
                    continue;
                }
                Statement::ExportDeclaration(export) => Some(&export.declaration),
                Statement::ExportDefaultDeclaration(_) => None,
                // A test module's other top-level statements register tests
                // and hooks (directly, or under an `if` or a loop), whose
                // callbacks lower to separate functions (see
                // `collect_item_context_reads`).
                other if test_module => {
                    collector.visit_statement(other);
                    continue;
                }
                _ => None,
            };
            match declaration {
                Some(Declaration::FunctionDeclaration(function)) => {
                    collector.visit_function(function, oxc::semantic::ScopeFlags::Function);
                }
                Some(Declaration::ClassDeclaration(class)) => {
                    collector.visit_class(class);
                }
                Some(Declaration::VariableDeclaration(decl)) => {
                    Self::collect_hoisted_reads_in_const_callables(&mut collector, decl);
                }
                _ => {}
            }
        }
        collector.into_free_names()
    }

    /// Scan module `const` initializers that are REPLAYED inside item bodies.
    ///
    /// Two shapes qualify, and for one reason: their initializer expression is
    /// re-lowered at each use site rather than evaluated once into a
    /// module-body local, so an identifier it reads is read from wherever that
    /// use site is — inside a hoisted item body, where there is no module-body
    /// local to read through.
    ///
    /// * an arrow/function initializer, whose body runs at each call;
    /// * an object or array/`as const` literal, which `self.consts` records and
    ///   rebuilds per use (`const DATA = { view: VIEW }` read by
    ///   `Object.values(DATA)` from another item rebuilds the literal there, and
    ///   with it the read of `VIEW`).
    ///
    /// Missing the second shape is what made a module-level
    /// `const VIEW = new Uint8Array(1)` referenced from an exported object
    /// literal report the class-typed-module-binding blocker: the slot pass
    /// declined the binding because it saw no item-body read, and then the read
    /// happened in an item body anyway.
    fn collect_hoisted_reads_in_const_callables(
        collector: &mut ReadNameCollector,
        decl: &oxc::ast::ast::VariableDeclaration<'_>,
    ) {
        use oxc::ast_visit::Visit;
        if decl.kind != oxc::ast::ast::VariableDeclarationKind::Const {
            return;
        }
        for declarator in &decl.declarations {
            if let Some(
                init @ (Expression::ArrowFunctionExpression(_)
                | Expression::FunctionExpression(_)
                | Expression::ObjectExpression(_)
                | Expression::ArrayExpression(_)
                | Expression::TSAsExpression(_)),
            ) = &declarator.init
            {
                collector.visit_expression(init);
            }
        }
    }

    /// Scan `const name = <arrow/function>` initializers for mutation targets.
    ///
    /// Const arrow/function bindings lift to items, so their bodies, like
    /// function declarations, have no module-body local to assign through and
    /// need the global lift.
    fn collect_mutated_names_in_const_callables(
        collector: &mut MutatedNameCollector,
        decl: &oxc::ast::ast::VariableDeclaration<'_>,
    ) {
        use oxc::ast_visit::Visit;
        if decl.kind != oxc::ast::ast::VariableDeclarationKind::Const {
            return;
        }
        for declarator in &decl.declarations {
            if let Some(
                init @ (Expression::ArrowFunctionExpression(_) | Expression::FunctionExpression(_)),
            ) = &declarator.init
            {
                collector.visit_expression(init);
            }
        }
    }
}

/// Collects the names read as values whose identity a reader can observe; see
/// [`ModuleBuilder::collect_identity_observed_names`].
struct IdentityReadCollector {
    /// Names read as bare values.
    names: HashSet<String>,
    /// The reads that look into a name.
    inner: Vec<InnerRead>,
}

impl IdentityReadCollector {
    /// Record a read of a part of the value `expression` names, continued by
    /// `step` when there is one, and walk what the chain computes. `false`
    /// when `expression` names no part of a binding, for the caller to walk.
    fn read_into(&mut self, expression: &Expression<'_>, step: Option<ReadStep>) -> bool {
        let Some(read) = InnerRead::of(expression) else {
            return false;
        };
        self.inner.push(match step {
            Some(last) => read.then(last),
            None => read,
        });
        self.visit_computed_keys(expression);
        true
    }

    /// Walk the keys a chain of member accesses computes.
    fn visit_computed_keys(&mut self, chain: &Expression<'_>) {
        use oxc::ast_visit::Visit;
        match chain {
            Expression::StaticMemberExpression(member) => self.visit_computed_keys(&member.object),
            Expression::ComputedMemberExpression(member) => {
                self.visit_computed_keys(&member.object);
                self.visit_expression(&member.expression);
            }
            _ => {}
        }
    }
}

impl<'a> oxc::ast_visit::Visit<'a> for IdentityReadCollector {
    /// Records every identifier read the overrides below do not skip.
    fn visit_identifier_reference(&mut self, identifier: &oxc::ast::ast::IdentifierReference<'a>) {
        self.names.insert(identifier.name.as_str().to_owned());
    }

    /// `items.k` reads into `items`; any other receiver is walked as usual.
    fn visit_static_member_expression(
        &mut self,
        member: &oxc::ast::ast::StaticMemberExpression<'a>,
    ) {
        let step = ReadStep::Member(member.property.name.to_string());
        if !self.read_into(&member.object, Some(step)) {
            oxc::ast_visit::walk::walk_static_member_expression(self, member);
        }
    }

    /// `items[i]` reads into `items`; the key is still walked.
    fn visit_computed_member_expression(
        &mut self,
        member: &oxc::ast::ast::ComputedMemberExpression<'a>,
    ) {
        let step = match &member.expression {
            Expression::StringLiteral(key) => ReadStep::Member(js_str_text(key.value).into_owned()),
            _ => ReadStep::AnyMember,
        };
        if self.read_into(&member.object, Some(step)) {
            self.visit_expression(&member.expression);
        } else {
            oxc::ast_visit::walk::walk_computed_member_expression(self, member);
        }
    }

    /// `for (.. of items)` reads the elements of `items`.
    fn visit_for_of_statement(&mut self, statement: &oxc::ast::ast::ForOfStatement<'a>) {
        self.visit_for_statement_left(&statement.left);
        if !self.read_into(&statement.right, Some(ReadStep::AnyMember)) {
            self.visit_expression(&statement.right);
        }
        self.visit_statement(&statement.body);
    }

    /// `const { a } = items` / `const [x] = items` read INTO `items`; the
    /// pattern (its defaults, its computed keys) is walked as usual.
    fn visit_variable_declarator(&mut self, declarator: &oxc::ast::ast::VariableDeclarator<'a>) {
        if !matches!(declarator.id, BindingPattern::BindingIdentifier(_))
            && let Some(init) = &declarator.init
            && let Some(read) = InnerRead::of(init)
        {
            read.bound_by(&declarator.id, &mut self.inner);
            self.visit_computed_keys(init);
            self.visit_binding_pattern(&declarator.id);
        } else {
            oxc::ast_visit::walk::walk_variable_declarator(self, declarator);
        }
    }

    /// `...items` copies the elements out.
    fn visit_spread_element(&mut self, spread: &oxc::ast::ast::SpreadElement<'a>) {
        if !self.read_into(&spread.argument, Some(ReadStep::AnyMember)) {
            oxc::ast_visit::walk::walk_spread_element(self, spread);
        }
    }

    /// `typeof items` reads only its kind.
    fn visit_unary_expression(&mut self, unary: &oxc::ast::ast::UnaryExpression<'a>) {
        if unary.operator == oxc::syntax::operator::UnaryOperator::Typeof
            && InnerRead::of(&unary.argument).is_some()
        {
            self.visit_computed_keys(&unary.argument);
        } else {
            oxc::ast_visit::walk::walk_unary_expression(self, unary);
        }
    }

    /// An export list (`export { items }`) names bindings without reading them.
    fn visit_export_named_declaration(
        &mut self,
        _export: &oxc::ast::ast::ExportNamedDeclaration<'a>,
    ) {
    }
}

/// Collects the identifiers READ inside a hoisted item body that the item does
/// not bind itself.
///
/// The mirror of [`MutatedNameCollector`] for the read direction, and driven by
/// the same hoisted-body traversal: a module-level binding read from a position
/// that lowers to an ITEM (a function or class declaration, or a `const`
/// arrow/function initializer) has no module-body local to read through, which
/// is the condition [`ModuleBuilder::collect_class_value_globals`] lifts on.
///
/// # Shadowing
///
/// `bound` records every name the item introduces anywhere inside itself — a
/// parameter, a `let`/`const`/`var`, a catch binding, a nested function's name
/// — and [`Self::into_free_names`] subtracts it from the reads. A function
/// whose PARAMETER happens to share a module binding's name does not read that
/// module binding, and counting it would lift a binding nothing outside the
/// module body ever looks at.
///
/// Bindings are subtracted per lexical scope: each function and block keeps its
/// own, and what stays free in it reaches the enclosing scope. A parameter of one
/// function says nothing about what its neighbour reads.
struct ReadNameCollector {
    /// Identifier names referenced inside the item.
    names: HashSet<String>,
    /// Names the item binds itself, at any depth.
    bound: HashSet<String>,
}

impl ReadNameCollector {
    /// Run `visit` as one lexical scope: what it leaves free joins this scope's
    /// reads, and what it binds stays inside.
    fn in_own_scope(&mut self, visit: impl FnOnce(&mut Self)) {
        let names = std::mem::take(&mut self.names);
        let bound = std::mem::take(&mut self.bound);
        visit(self);
        let inner = std::mem::replace(self, Self { names, bound });
        self.names.extend(inner.into_free_names());
    }

    /// The names read but not bound by the item.
    fn into_free_names(self) -> HashSet<String> {
        let Self { names, bound } = self;
        names.difference(&bound).cloned().collect()
    }
}

impl<'a> oxc::ast_visit::Visit<'a> for ReadNameCollector {
    /// Records the name of each identifier reference.
    fn visit_identifier_reference(&mut self, identifier: &oxc::ast::ast::IdentifierReference<'a>) {
        self.names.insert(identifier.name.as_str().to_owned());
    }

    fn visit_binding_identifier(&mut self, binding: &oxc::ast::ast::BindingIdentifier<'a>) {
        self.bound.insert(binding.name.as_str().to_owned());
    }

    fn visit_function(
        &mut self,
        function: &oxc::ast::ast::Function<'a>,
        flags: oxc::semantic::ScopeFlags,
    ) {
        self.in_own_scope(|this| oxc::ast_visit::walk::walk_function(this, function, flags));
    }

    fn visit_arrow_function_expression(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'a>,
    ) {
        self.in_own_scope(|this| {
            oxc::ast_visit::walk::walk_arrow_function_expression(this, arrow);
        });
    }

    fn visit_block_statement(&mut self, block: &oxc::ast::ast::BlockStatement<'a>) {
        self.in_own_scope(|this| oxc::ast_visit::walk::walk_block_statement(this, block));
    }
}

/// Collects the free names of each outermost function it meets.
struct FunctionReadCollector {
    /// The names those functions read and do not bind.
    names: HashSet<String>,
}

impl FunctionReadCollector {
    /// Add what `visit` leaves free.
    fn read_by(&mut self, visit: impl FnOnce(&mut ReadNameCollector)) {
        let mut reads = ReadNameCollector {
            names: HashSet::new(),
            bound: HashSet::new(),
        };
        visit(&mut reads);
        self.names.extend(reads.into_free_names());
    }
}

impl<'a> oxc::ast_visit::Visit<'a> for FunctionReadCollector {
    fn visit_function(
        &mut self,
        function: &oxc::ast::ast::Function<'a>,
        flags: oxc::semantic::ScopeFlags,
    ) {
        self.read_by(|reads| reads.visit_function(function, flags));
    }

    fn visit_arrow_function_expression(
        &mut self,
        arrow: &oxc::ast::ast::ArrowFunctionExpression<'a>,
    ) {
        self.read_by(|reads| reads.visit_arrow_function_expression(arrow));
    }
}

/// The names a module's statements assign to, and how deeply.
///
/// One pass collects all three sets so a module-level binding's treatment --
/// a reassigned cell, a write THROUGH a cell, or a write inside a container the
/// cell holds -- is decided from the whole module rather than per statement.
struct MutatedNameCollector {
    /// Names observed as an assignment or update target.
    names: HashSet<String>,
    /// Names observed as the DIRECT base of a member or index assignment
    /// target — `name[key] = …`, `name.field = …`, one projection deep.
    ///
    /// Tracked separately from [`Self::names`] because the two need different
    /// treatments for a mutable global: reassigning the binding replaces the
    /// cell's whole value (`GlobalSet`), while writing *through* it mutates the
    /// value the cell holds. `Place::Global` lowers exactly this one-deep shape
    /// by naming the cell as the assignment root.
    mutated_through: HashSet<String>,
    /// Names reached as the base of a NESTED assignment target — `name[a][b] =
    /// …`, `name.a.b = …`.
    ///
    /// Kept apart for the one container on the way that is no shared handle, a
    /// tuple (`ModuleBuilder::refuse_tuple_write_inside_binding`).
    mutated_through_nested: HashSet<String>,
}

impl MutatedNameCollector {
    /// Record the root identifier of a member/index assignment target's object,
    /// unwrapping the type-level wrappers that never change the value.
    fn record_write_through_base(&mut self, object: &Expression<'_>, direct: bool) {
        match object {
            Expression::Identifier(identifier) => {
                let name = identifier.name.as_str().to_owned();
                if direct {
                    self.mutated_through.insert(name);
                } else {
                    self.mutated_through_nested.insert(name);
                }
            }
            // Type-level wrappers never change the value, so they do not make a
            // direct write nested.
            Expression::ParenthesizedExpression(parenthesized) => {
                self.record_write_through_base(&parenthesized.expression, direct);
            }
            Expression::TSAsExpression(as_expr) => {
                self.record_write_through_base(&as_expr.expression, direct);
            }
            Expression::TSSatisfiesExpression(satisfies) => {
                self.record_write_through_base(&satisfies.expression, direct);
            }
            Expression::TSNonNullExpression(non_null) => {
                self.record_write_through_base(&non_null.expression, direct);
            }
            // A nested base (`a[b][c] = …`, `a.b.c = …`) still bottoms out at a
            // root identifier, and that root is the binding being mutated.
            Expression::ComputedMemberExpression(member) => {
                self.record_write_through_base(&member.object, false);
            }
            Expression::StaticMemberExpression(member) => {
                self.record_write_through_base(&member.object, false);
            }
            _ => {}
        }
    }
}

impl<'a> oxc::ast_visit::Visit<'a> for MutatedNameCollector {
    /// A MUTATING builtin method called directly on a binding
    /// (`seen.push(x)`, `cache.set(k, v)`) writes through it exactly like an
    /// index assignment does, so the binding is module state.
    fn visit_call_expression(&mut self, call: &oxc::ast::ast::CallExpression<'a>) {
        if let Expression::StaticMemberExpression(member) = &call.callee
            && matches!(
                member.property.name.as_str(),
                "push"
                    | "pop"
                    | "shift"
                    | "unshift"
                    | "splice"
                    | "sort"
                    | "reverse"
                    | "fill"
                    | "copyWithin"
                    | "set"
                    | "add"
                    | "delete"
                    | "clear"
            )
        {
            self.record_write_through_base(&member.object, true);
        }
        oxc::ast_visit::walk::walk_call_expression(self, call);
    }

    /// `delete conf.width` takes a property off the one object, as an
    /// assignment puts one on it.
    fn visit_unary_expression(&mut self, unary: &oxc::ast::ast::UnaryExpression<'a>) {
        if unary.operator == oxc::syntax::operator::UnaryOperator::Delete {
            match unary.argument.get_inner_expression() {
                Expression::StaticMemberExpression(member) => {
                    self.record_write_through_base(&member.object, true);
                }
                Expression::ComputedMemberExpression(member) => {
                    self.record_write_through_base(&member.object, true);
                }
                _ => {}
            }
        }
        oxc::ast_visit::walk::walk_unary_expression(self, unary);
    }

    fn visit_simple_assignment_target(
        &mut self,
        target: &oxc::ast::ast::SimpleAssignmentTarget<'a>,
    ) {
        match target {
            oxc::ast::ast::SimpleAssignmentTarget::AssignmentTargetIdentifier(identifier) => {
                self.names.insert(identifier.name.as_str().to_owned());
            }
            oxc::ast::ast::SimpleAssignmentTarget::ComputedMemberExpression(member) => {
                self.record_write_through_base(&member.object, true);
            }
            oxc::ast::ast::SimpleAssignmentTarget::StaticMemberExpression(member) => {
                self.record_write_through_base(&member.object, true);
            }
            _ => {}
        }
        oxc::ast_visit::walk::walk_simple_assignment_target(self, target);
    }
}
