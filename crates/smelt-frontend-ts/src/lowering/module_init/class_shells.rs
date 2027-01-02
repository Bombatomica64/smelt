//! Class shells: a class read before its declaration lowers.
//!
//! JavaScript creates a class binding before any code of its scope runs, so a
//! function may name a class declared further down, or in a module an import
//! cycle evaluates later: `Tree.count`, `Tree.make()`, `const C = Tree`,
//! `class Sub extends Tree`. Lowering such a function first needs the class's
//! item with its statics and the signatures of its members.
//!
//! A *shell* is that item: the ordinary class lowering, run with
//! [`ModuleBuilder::declaring_class`] true, which gives each member an item
//! without a body. The item of the class and of each member is reserved, and the
//! class's own lowering, where the declaration is, fills them
//! ([`ModuleBuilder::declare_item`]). Both runs are the same code, so a shell
//! cannot describe another class than the one that replaces it; a type only an
//! initializer gives is taken from the shell.

use std::collections::{BTreeSet, HashSet};

use oxc::ast::AstKind;
use oxc::ast::ast::{
    Class, Declaration, Expression, Program, Statement, TSClassImplements, TSInterfaceDeclaration,
    TSType,
};
use oxc::ast_visit::Visit;
use smelt_hir::{Class as ClassItem, Item, ItemId, Span, StaticField, Symbol, TypeId};

use super::super::ModuleBuilder;
use super::forward_arrows::ConstFunction;
use crate::SmeltError;
use crate::context::QualifiedExport;
use crate::lowering::peel::{Wrappers, peel};

impl ModuleBuilder<'_> {
    /// Declare a shell of each class of this module in `names`, and of the
    /// classes of this module they extend.
    ///
    /// Reports a class that cannot be declared in `errors`.
    pub(super) fn declare_class_shells(
        &mut self,
        program: &Program<'_>,
        names: &BTreeSet<String>,
        errors: &mut Vec<SmeltError>,
    ) {
        let classes = program
            .body
            .iter()
            .filter_map(module_class)
            .collect::<Vec<_>>();
        let mut wanted = names.clone();
        // A base is declared above its subclass.
        for (name, class) in classes.iter().rev() {
            if wanted.contains(*name)
                && let Some(heritage) = &class.heritage
                && let Expression::Identifier(base) = heritage.expression.without_parentheses()
            {
                wanted.insert(base.name.to_string());
            }
        }
        let makers = (classes.iter())
            .filter(|(name, _)| wanted.contains(*name))
            .filter_map(|(_, class)| base_maker(program, class))
            .map(str::to_owned)
            .collect();
        self.declare_made_classes(program, &makers);
        let mut waiting = HashSet::new();
        for (name, class) in classes {
            if !wanted.contains(name) || self.classes.contains(name) {
                continue;
            }
            let waits = self.waits_for_its_base(class, &waiting);
            if waits {
                waiting.insert(name);
            }
            // A module lowered before such a class refuses to read it.
            if waits
                || self.has_computed_base(class) && self.heritage_statics_owner(class).is_none()
            {
                let binding = self.own_binding(name);
                self.ctx.computed_base_classes.insert(binding);
                continue;
            }
            let declared =
                self.only_declaring(|this| this.class_declaration_named(class, Some(name), None));
            errors.extend(declared.err());
        }
    }

    /// Whether `class` extends what a call makes for a `const`, and that call is not
    /// lowered yet, or one of `waiting`, which do.
    fn waits_for_its_base(&self, class: &Class<'_>, waiting: &HashSet<&str>) -> bool {
        let extends_one = (class.heritage.as_ref()).is_some_and(|heritage| {
            matches!(heritage.expression.without_parentheses(), Expression::Identifier(base)
                if waiting.contains(base.name.as_str()))
        });
        let place = (class.span.start, class.span.end);
        extends_one
            || (self.ctx.class_copies.made_base(&self.module_key, place)).is_some()
                && self.heritage_statics_owner(class).is_none()
    }

    /// Declares the classes that `function` of `program`, a copy for them
    /// (`crate::class_copies`), names and that are not declared yet: one that extends
    /// what another copy makes can be only when that copy is lowered.
    pub(super) fn declare_given_classes(
        &mut self,
        function: &oxc::ast::ast::Function<'_>,
        program: &Program<'_>,
    ) {
        let Some(id) = &function.id else {
            return;
        };
        let given = (self.ctx.class_copies)
            .given_to(&self.module_key, id.name.as_str())
            .to_vec();
        for (class, local) in given {
            if self.classes.contains(&local) {
                continue;
            }
            if class.module == self.module_key {
                // The class's own lowering reports what is wrong with it.
                let names = BTreeSet::from([class.name]);
                self.declare_class_shells(program, &names, &mut Vec::new());
            } else {
                super::super::declare_given_class(&class, self.ctx, self.ts_facts, self.trust);
                self.bind_declaration(&class, &local);
            }
        }
    }

    /// Whether a call computes the base of `class`, or of a class it extends.
    fn has_computed_base(&self, class: &Class<'_>) -> bool {
        let Some(heritage) = &class.heritage else {
            return false;
        };
        match heritage.expression.without_parentheses() {
            Expression::CallExpression(_) => true,
            Expression::Identifier(base) => {
                let base = self.own_binding(base.name.as_str());
                self.ctx.computed_base_classes.contains(&base)
            }
            _ => false,
        }
    }

    /// This module's top-level binding `name`.
    fn own_binding(&self, name: &str) -> QualifiedExport {
        QualifiedExport {
            module: self.module_key.clone(),
            name: name.to_owned(),
        }
    }

    /// Refuse an `expression` that reads a class as a value before the call that
    /// computes its base is lowered. An instance of it, and a type, need only its
    /// name.
    pub(in crate::lowering) fn refuse_computed_base_read(
        &self,
        expression: &Expression<'_>,
    ) -> Result<(), SmeltError> {
        if self.ctx.computed_base_classes.is_empty() {
            return Ok(());
        }
        let read = match peel(expression, Wrappers::Transparent) {
            Expression::StaticMemberExpression(member) => &member.object,
            Expression::ComputedMemberExpression(member) => &member.object,
            Expression::CallExpression(call) => match &call.callee {
                Expression::StaticMemberExpression(member) => &member.object,
                _ => return Ok(()),
            },
            value => value,
        };
        let Some(path) = self.module_binding_path(read) else {
            return Ok(());
        };
        let is_computed = !self.scope.is_bound(&path)
            && !self.classes.contains(&path)
            && self
                .ctx
                .module_graph
                .imported_declaration(&self.module_key, &path)
                .is_some_and(|class| self.ctx.computed_base_classes.contains(&class));
        if !is_computed {
            return Ok(());
        }
        Err(SmeltError::unsupported(
            self.expression_span(expression),
            format!(
                "the value of class `{path}` cannot be read here yet: a call computes its base class, and the called function is lowered after this module"
            ),
        ))
    }

    /// [`Self::declare_class_shells`] of the functions of this module that it
    /// uses as constructors.
    pub(super) fn declare_constructor_function_shells(
        &mut self,
        program: &Program<'_>,
        names: &BTreeSet<String>,
        errors: &mut Vec<SmeltError>,
    ) {
        let constructors = Self::module_constructor_function_names(program);
        for function in Self::module_function_declarations(program) {
            let Some(name) = function.id.as_ref().map(|id| id.name.as_str()) else {
                continue;
            };
            if names.contains(name)
                && constructors.contains(name)
                && let Err(error) = self.only_declaring(|this| {
                    this.synthesize_constructor_function_class(function, &program.body)?;
                    this.classes.item(name).ok_or_else(|| {
                        let span = this.span(function.span.start, function.span.end);
                        SmeltError::unsupported(span, "the constructor function has no class")
                    })
                })
            {
                errors.push(error);
            }
        }
    }

    /// The classes of this module that a statement above their declaration reads
    /// as a value (`C.count`, `const D = C`). `new C()`, `instanceof C` and a type
    /// need only the name.
    pub(super) fn classes_read_above(program: &Program<'_>) -> BTreeSet<String> {
        let mut pending = program
            .body
            .iter()
            .filter_map(module_class)
            .map(|(name, _)| name)
            .collect::<HashSet<_>>();
        let mut read = BTreeSet::new();
        for statement in &program.body {
            if pending.is_empty() {
                break;
            }
            let own = module_class(statement).map(|(name, _)| name);
            if let Some(name) = own {
                pending.remove(name);
            }
            let mut reads = ClassValueReads {
                classes: &pending,
                nominal: HashSet::new(),
                read: &mut read,
            };
            reads.visit_statement(statement);
        }
        read
    }

    /// What `lower` makes of a class or a function that is only declared: the items it
    /// adds have no bodies and are reserved for the declaration's own lowering.
    pub(super) fn only_declaring<T>(
        &mut self,
        lower: impl FnOnce(&mut Self) -> Result<T, SmeltError>,
    ) -> Result<T, SmeltError> {
        // The declaration's own lowering logs the erasure of its types again.
        let erasures = self.ctx.krate.erasures.len();
        let (items, bodies) = (self.ctx.krate.items.len(), self.ctx.krate.bodies.len());
        self.stage = super::super::Stage::ClassShell;
        let lowered = lower(self);
        self.stage = super::super::Stage::Items;
        self.ctx.krate.erasures.truncate(erasures);
        let declared = std::mem::take(&mut self.only_declared);
        // An item of another kind keeps its body.
        if self.ctx.krate.items.len() == items.saturating_add(declared.len()) {
            self.ctx.krate.bodies.truncate(bodies);
        }
        for (name, item) in declared.into_iter().filter(|_| lowered.is_ok()) {
            if let Some(Item::Function(function)) =
                (usize::try_from(item.0).ok()).and_then(|index| self.ctx.krate.items.get_mut(index))
            {
                function.body = None;
            }
            self.reserve_item(&name, item);
        }
        lowered
    }

    /// Declare the classes that the functions `names` of this module make.
    ///
    /// ```ts
    /// export function size() { return Tree.size; }          // lowered first
    /// function of(n: number) { return class { static size = n; }; }
    /// class Tree extends of(3) {}
    /// ```
    pub(super) fn declare_made_classes(&mut self, program: &Program<'_>, names: &BTreeSet<String>) {
        for (name, function) in module_functions(program) {
            if !names.contains(name) || !function.makes_class() {
                continue;
            }
            // The module's own lowering reports what is wrong with the function.
            match function {
                ConstFunction::Arrow(arrow) => {
                    let known = self.items.get(name).copied();
                    drop(self.only_declaring(|this| {
                        this.arrow_function_const_declaration(name, arrow, None)
                    }));
                    match known {
                        Some(item) => self.items.insert(name.to_owned(), item),
                        None => self.items.remove(name),
                    };
                }
                ConstFunction::Expression(function) => {
                    drop(self.only_declaring(|this| {
                        this.lower_function_declaration(function, name, None)
                    }));
                }
            }
        }
    }

    /// Add the item of a class member, filling the one its class's shell reserved.
    pub(in crate::lowering) fn declare_class_member(&mut self, item: Item) -> ItemId {
        let symbol = match &item {
            Item::Function(function) => function.name,
            Item::MutableGlobal(global) => global.name,
            _ => return self.ctx.krate.push_item(item),
        };
        let name = self.symbol_text(symbol);
        self.declare_item(&name, item)
    }

    /// The text of `symbol`.
    fn symbol_text(&self, symbol: Symbol) -> String {
        self.ctx
            .krate
            .symbols
            .get(symbol)
            .unwrap_or_default()
            .to_owned()
    }

    /// The shell reserved for the class declared as `name` at `span`.
    pub(in crate::lowering) fn class_shell(&self, name: &str, span: Span) -> Option<&ClassItem> {
        match self.item_ref(self.reserved_item(name, span)?) {
            Item::Class(shell) if !self.declaring_class() => Some(shell),
            _ => None,
        }
    }

    /// The type the shell of the class gave its field `name`, which earlier
    /// readers already read it at.
    pub(in crate::lowering) fn shell_field_type(
        shell: Option<&ClassItem>,
        name: Symbol,
    ) -> Option<TypeId> {
        shell?
            .fields
            .iter()
            .find(|field| field.name == name)
            .map(|field| field.ty)
    }

    /// The type the shell of the class gave its own static `name`.
    pub(in crate::lowering) fn shell_static_type(
        shell: Option<&ClassItem>,
        name: Symbol,
    ) -> Option<TypeId> {
        let own = |field: &&StaticField| field.name == name && field.inherited.is_none();
        shell?.static_fields.iter().find(own).map(|field| field.ty)
    }
}

/// The class a module statement declares, with its name.
fn module_class<'a>(statement: &'a Statement<'a>) -> Option<(&'a str, &'a Class<'a>)> {
    let declaration = match statement {
        Statement::ExportDeclaration(export) => &export.declaration,
        other => other.as_declaration()?,
    };
    match declaration {
        Declaration::ClassDeclaration(class) if !class.declare => {
            Some((class.id.as_ref()?.name.as_str(), class))
        }
        _ => None,
    }
}

/// The functions `program` declares or holds in a `const`, with their names.
fn module_functions<'a>(
    program: &'a Program<'a>,
) -> impl Iterator<Item = (&'a str, ConstFunction<'a, 'a>)> {
    let declared = ModuleBuilder::module_function_declarations(program).filter_map(|function| {
        let name = function.id.as_ref()?.name.as_str();
        (function.body.is_some()).then_some((name, ConstFunction::Expression(function)))
    });
    let held = module_constants(program)
        .filter_map(|(name, init)| Some((name, ConstFunction::of(Some(init))?)));
    declared.chain(held)
}

/// The names `program` declares with `const`, with what each holds.
fn module_constants<'a>(
    program: &'a Program<'a>,
) -> impl Iterator<Item = (&'a str, &'a Expression<'a>)> {
    (program.body.iter())
        .filter_map(|statement| {
            let declaration = match statement {
                Statement::ExportDeclaration(export) => &export.declaration,
                other => other.as_declaration()?,
            };
            match declaration {
                Declaration::VariableDeclaration(variable) if variable.kind.is_const() => {
                    Some(&variable.declarations)
                }
                _ => None,
            }
        })
        .flatten()
        .filter_map(|declarator| {
            let name = declarator.id.get_identifier_name()?;
            Some((name.as_str(), declarator.init.as_ref()?))
        })
}

/// The function a call of which gives the class that `class` extends.
fn base_maker<'a>(program: &'a Program<'a>, class: &'a Class<'a>) -> Option<&'a str> {
    let mut base = class.heritage.as_ref()?.expression.without_parentheses();
    if let Expression::Identifier(held) = base {
        let (_, init) = module_constants(program).find(|(name, _)| held.name == *name)?;
        base = init.without_parentheses();
    }
    match base {
        Expression::CallExpression(call) => match &call.callee {
            Expression::Identifier(maker) => Some(maker.name.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// Finds the classes read as values; see [`ModuleBuilder::classes_read_above`].
struct ClassValueReads<'a, 'b> {
    /// The classes to look for.
    classes: &'b HashSet<&'a str>,
    /// Where an identifier only names its class.
    nominal: HashSet<u32>,
    /// The classes found.
    read: &'b mut BTreeSet<String>,
}

impl<'a> Visit<'a> for ClassValueReads<'a, '_> {
    fn visit_ts_type(&mut self, _: &TSType<'a>) {}

    fn visit_ts_interface_declaration(&mut self, _: &TSInterfaceDeclaration<'a>) {}

    fn visit_ts_class_implements(&mut self, _: &TSClassImplements<'a>) {}

    fn enter_node(&mut self, kind: AstKind<'a>) {
        let named = match kind {
            AstKind::NewExpression(new) => Some(&new.callee),
            AstKind::BinaryExpression(binary) if binary.operator.is_instance_of() => {
                Some(&binary.right)
            }
            _ => None,
        };
        if let Some(Expression::Identifier(identifier)) = named {
            self.nominal.insert(identifier.span.start);
        }
        if let AstKind::IdentifierReference(identifier) = kind
            && !self.nominal.contains(&identifier.span.start)
            && self.classes.contains(identifier.name.as_str())
        {
            self.read.insert(identifier.name.to_string());
        }
    }
}
