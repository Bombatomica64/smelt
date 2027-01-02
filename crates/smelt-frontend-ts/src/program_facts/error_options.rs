//! Whether the program gives an error class without a constructor the options of `Error`.
//!
//! ```ts
//! class NotFound extends Error {}
//! new NotFound("no such page");               // the message only
//! new NotFound("no such page", { cause });    // the options too
//! ```
//!
//! The constructor such a class has takes both, and the `cause` of the options may be
//! anything. A program that never gives the options gets one that takes the message.
//! Where code this does not read can import the class (a Python module, the users of a
//! library), a class it can reach may be given them.

use std::collections::{HashMap, HashSet};

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    Argument, CallExpression, Class, ClassElement, Declaration, ExportDefaultDeclarationKind,
    Expression, IdentifierReference, MethodDefinitionKind, NewExpression, Program, Statement,
    StaticMemberExpression,
};
use oxc::ast_visit::{Visit, walk};
use oxc::parser::Parser;
use oxc::span::{GetSpan, SourceType};
use smelt_ts_model::{TsTypeFacts, TsTypeKind};

use super::classes::{ClassKey, symbol_key};

/// Whether an error class without a constructor may be given the options of `Error`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorOptions {
    /// No place of the program gives one a second argument.
    Unused,
    /// Some place may.
    #[default]
    MaybeGiven,
}

/// Decides [`ErrorOptions`] for the modules `sources` (path, text).
///
/// Without checker facts it is not known which class a `new` makes one of.
/// `is_imported_elsewhere` tells that code which is not among `sources` can import what they
/// export.
#[must_use]
pub fn analyze_error_options(
    sources: &[(&str, &str)],
    facts: Option<&TsTypeFacts>,
    is_imported_elsewhere: bool,
) -> ErrorOptions {
    let Some(facts) = facts else {
        return ErrorOptions::MaybeGiven;
    };
    let mut classes = Classes::default();
    let mut given = Given::default();
    for (path, text) in sources {
        let allocator = Allocator::default();
        let source_type = SourceType::default().with_typescript(true);
        let parsed = Parser::new(&allocator, text, source_type).parse();
        if !parsed.diagnostics.is_empty() || !facts.has_file(path) {
            return ErrorOptions::MaybeGiven;
        }
        let mut module = Module {
            facts,
            path,
            classes: &mut classes,
            given: &mut given,
            kept: kept_classes(&parsed.program),
            bases: Vec::new(),
        };
        module.visit_program(&parsed.program);
    }
    let errors = classes.errors_without_constructor();
    let is_of_program = |file: &str| sources.iter().any(|(path, _)| *path == file);
    let is_imported =
        is_imported_elsewhere && errors.iter().any(|class| classes.exported.contains(*class));
    if is_imported || !errors.is_empty() && given.may_reach(&classes, &errors, &is_of_program) {
        ErrorOptions::MaybeGiven
    } else {
        ErrorOptions::Unused
    }
}

/// Where the classes of `program` start that no other module can get hold of: those it
/// declares for itself, at its top, and names in no export.
fn kept_classes(program: &Program<'_>) -> HashSet<u32> {
    let mut named = Names::default();
    for statement in &program.body {
        match statement {
            Statement::ExportNamedDeclaration(export) => {
                let locals = export.specifiers.iter().map(|one| one.local.name());
                named.0.extend(locals.map(|name| name.to_string()));
            }
            Statement::ExportDeclaration(export) => {
                if let Declaration::VariableDeclaration(variables) = &export.declaration {
                    let values = variables
                        .declarations
                        .iter()
                        .filter_map(|one| one.init.as_ref());
                    values
                        .filter(|value| !value.is_function())
                        .for_each(|value| named.visit_expression(value));
                }
            }
            Statement::TSExportAssignment(export) => named.visit_expression(&export.expression),
            Statement::ExportDefaultDeclaration(export) => {
                if let ExportDefaultDeclarationKind::Identifier(name) = &export.declaration {
                    named.visit_identifier_reference(name);
                }
            }
            _ => {}
        }
    }
    (program.body.iter())
        .filter_map(|statement| match statement {
            Statement::ClassDeclaration(class) => Some(class),
            _ => None,
        })
        .filter(|class| (class.id.as_ref()).is_some_and(|id| !named.0.contains(id.name.as_str())))
        .map(|class| class.span.start)
        .collect()
}

/// The names an expression uses.
#[derive(Default)]
struct Names(HashSet<String>);

impl<'a> Visit<'a> for Names {
    fn visit_identifier_reference(&mut self, name: &IdentifierReference<'a>) {
        self.0.insert(name.name.to_string());
    }
}

/// The classes of a program.
#[derive(Default)]
struct Classes {
    /// Their names.
    names: HashMap<ClassKey, String>,
    /// Those that extend something and declare no constructor, with what the checker
    /// says they extend.
    without_constructor: HashMap<ClassKey, Option<ClassKey>>,
    /// Those another module may get hold of ([`kept_classes`] are the rest).
    exported: HashSet<ClassKey>,
}

impl Classes {
    /// Those whose constructor may be the one of `Error`: what each extends is no class
    /// of the program, or is one of these itself.
    fn errors_without_constructor(&self) -> HashSet<&ClassKey> {
        let takes_options = |class: &ClassKey| {
            let mut seen = HashSet::new();
            let mut current = class;
            while seen.insert(current) {
                match self.without_constructor.get(current) {
                    Some(Some(base)) => current = base,
                    Some(None) => return true,
                    None => return !self.names.contains_key(current),
                }
            }
            false
        };
        let own = self.without_constructor.keys();
        own.filter(|class| takes_options(class)).collect()
    }
}

/// The constructor a place of the program calls.
#[derive(Clone, Default)]
struct Called {
    /// The class the checker says it makes one of, where it names one.
    class: Option<ClassKey>,
    /// Whether the source calls it by the name the class is declared with. `new Made(..)`
    /// makes an `Error` where `Made` is a variable, which may hold any class below it.
    by_own_name: bool,
}

/// The places that give a constructor a second argument.
#[derive(Default)]
struct Given {
    /// What each calls.
    places: Vec<Called>,
    /// The names `bind` is called on: it may give arguments a later `new` does not show.
    bound: HashSet<String>,
    /// Whether the program has a member `construct`, as `Reflect.construct` is.
    has_construct: bool,
}

impl Given {
    /// Whether one may be the constructor of one of `errors`. `is_of_program` tells the
    /// files of the program, whose interfaces are no class.
    fn may_reach(
        &self,
        classes: &Classes,
        errors: &HashSet<&ClassKey>,
        is_of_program: &dyn Fn(&str) -> bool,
    ) -> bool {
        let is_another = |called: &Called| {
            called.by_own_name
                && called.class.as_ref().is_some_and(|class| {
                    !errors.contains(class)
                        && (classes.names.contains_key(class) || !is_of_program(&class.0))
                })
        };
        self.has_construct
            || (errors.iter())
                .filter_map(|class| classes.names.get(*class))
                .any(|name| self.bound.contains(name))
            || !self.places.iter().all(is_another)
    }
}

/// Visits one module.
struct Module<'own> {
    /// The checker's types.
    facts: &'own TsTypeFacts,
    /// The module's path in them.
    path: &'own str,
    /// Where its classes go.
    classes: &'own mut Classes,
    /// Where the places it gives a second argument go.
    given: &'own mut Given,
    /// Where its classes start that no other module can get hold of.
    kept: HashSet<u32>,
    /// What each class around the current node extends, innermost last.
    bases: Vec<Called>,
}

impl Module<'_> {
    /// The class the checker names at `node`, and the name it is declared with.
    fn class_at(&self, node: &impl GetSpan) -> Option<(ClassKey, &str)> {
        let span = node.span();
        let ty = self.facts.type_at(self.path, span.start, span.end)?;
        let symbol = match &ty.kind {
            TsTypeKind::Named { symbol, .. } => symbol,
            TsTypeKind::Object(object) => object.symbol.as_ref()?,
            _ => return None,
        };
        Some((symbol_key(symbol)?, &symbol.name))
    }

    /// The constructor `callee`, of the class the checker names at `node`.
    fn called(&self, node: &impl GetSpan, callee: &Expression<'_>) -> Called {
        let name = name_of(callee);
        let (class, declared) = self.class_at(node).unzip();
        Called {
            class,
            by_own_name: declared.is_some() && name.as_deref() == declared,
        }
    }
}

/// The name `expression` is, where it is one.
fn name_of(expression: &Expression<'_>) -> Option<String> {
    let name = expression.get_identifier_reference()?.name;
    Some(name.to_string())
}

/// Whether `arguments` may hold a second one.
fn gives_second(arguments: &[Argument<'_>]) -> bool {
    arguments.len() > 1 || arguments.iter().any(Argument::is_spread)
}

impl<'a> Visit<'a> for Module<'_> {
    fn visit_class(&mut self, class: &Class<'a>) {
        let base = (class.heritage.as_ref())
            .map(|heritage| self.called(&heritage.expression, &heritage.expression));
        let key = (class.id.as_ref())
            .and_then(|id| Some(self.class_at(id)?.0))
            .unwrap_or_else(|| (format!("{}#anonymous", self.path), class.span.start));
        let name = class.id.as_ref().map(|id| id.name.to_string());
        let has_constructor = class.body.body.iter().any(|element| {
            matches!(element, ClassElement::MethodDefinition(method)
                if method.kind == MethodDefinitionKind::Constructor)
        });
        if let Some(extended) = &base
            && !has_constructor
        {
            (self.classes.without_constructor).insert(key.clone(), extended.class.clone());
        }
        if !self.kept.contains(&class.span.start) {
            self.classes.exported.insert(key.clone());
        }
        self.classes.names.insert(key, name.unwrap_or_default());
        self.bases.push(base.unwrap_or_default());
        walk::walk_class(self, class);
        self.bases.pop();
    }

    fn visit_new_expression(&mut self, made: &NewExpression<'a>) {
        if gives_second(&made.arguments) {
            self.given.places.push(self.called(made, &made.callee));
        }
        walk::walk_new_expression(self, made);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        if matches!(call.callee, Expression::Super(_)) && gives_second(&call.arguments) {
            let base = self.bases.last().cloned().unwrap_or_default();
            self.given.places.push(base);
        }
        walk::walk_call_expression(self, call);
    }

    fn visit_static_member_expression(&mut self, member: &StaticMemberExpression<'a>) {
        match member.property.name.as_str() {
            "construct" => self.given.has_construct = true,
            "bind" => self.given.bound.extend(name_of(&member.object)),
            _ => {}
        }
        walk::walk_static_member_expression(self, member);
    }
}
