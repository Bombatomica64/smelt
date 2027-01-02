//! Date options that a program writes once, as a constant, and uses by its name.
//!
//! `const DAY = { day: "numeric", month: "long" }` with `date.toLocaleDateString("it", DAY)`
//! asks for the same as the options written in the call, and is lowered as them: the
//! compiler then knows which patterns the program needs. That holds as long as nothing
//! can change the object, so every use of the name must be one that only reads it:
//!
//! - an argument of a call that reads date options (`new Intl.DateTimeFormat(…)`,
//!   `toLocaleDateString(…)` and its siblings);
//! - a spread into an object literal (`{ ...DAY, year: "numeric" }`);
//! - a read of one of its properties (`DAY.month`).
//!
//! The uses are those of the module that declares it and of every module that imports
//! it. A constant that code outside the program can import, or that a namespace object
//! holds, has uses nobody can list, and is known only when it is written `as const`:
//! its properties are then read-only for everyone.

use std::collections::HashMap;

use oxc::ast::AstKind;
use oxc::ast::ast::{
    Argument, BindingIdentifier, BindingPattern, Declaration, Expression, ObjectExpression,
    Program, Statement, VariableDeclarator,
};
use oxc::semantic::{NodeId, Scoping, Semantic, SymbolId};
use oxc::span::GetSpan;
use smelt_hir::DateFormatOption;

use super::js_text::js_str_text;
use super::literal_record_uses::ProgramUses;
use crate::context::{ModuleKey, QualifiedExport};

/// The value of an option that stands in the program's text.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::lowering) enum WrittenOption {
    /// `"numeric"`.
    Text(String),
    /// `3`.
    Number(f64),
    /// `true`.
    Bool(bool),
    /// `undefined`: as an option that is not there, but it takes the place of an earlier one.
    Absent,
}

/// Options that a program writes out, in the order it writes them.
pub(in crate::lowering) type WrittenOptions = Vec<(DateFormatOption, WrittenOption)>;

/// The constants of a program that hold date options, by the start of each use of their name.
#[derive(Debug, Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's context holds it, outside this private module"
)]
pub(crate) struct DateOptionConstants {
    uses: HashMap<ModuleKey, HashMap<u32, WrittenOptions>>,
}

impl DateOptionConstants {
    /// Find them in the modules of a program.
    pub(in crate::lowering) fn collect(program: &ProgramUses<'_, '_>) -> Self {
        let mut found = Self::default();
        let modules = program.modules();
        // A program without a format has no use for them, and no model is built for it.
        let formats: Vec<_> = modules
            .iter()
            .map(|module| {
                module.source.contains("DateTimeFormat") || module.source.contains("toLocale")
            })
            .collect();
        if !formats.contains(&true) {
            return found;
        }
        for (place, module) in modules.iter().enumerate() {
            if formats.get(place) == Some(&true) || declares_options(module.program) {
                found.read(program, place, &module.key);
            }
        }
        found
    }

    /// The constants that the module at `place` declares.
    fn read(&mut self, program: &ProgramUses<'_, '_>, place: usize, key: &ModuleKey) {
        let Some(semantic) = program.semantic(place) else {
            return;
        };
        for node in semantic.nodes().iter() {
            let AstKind::VariableDeclarator(declarator) = node.kind() else {
                continue;
            };
            let Some((name, options, read_only)) = declared_options(declarator) else {
                continue;
            };
            let Some(symbol) = name.symbol_id.get() else {
                continue;
            };
            if !semantic.scoping().symbol_flags(symbol).is_const_variable() {
                continue;
            }
            let mut uses = vec![(place, symbol)];
            let mut listed = true;
            if semantic.scoping().symbol_scope_id(symbol) == semantic.scoping().root_scope_id() {
                let binding = QualifiedExport {
                    module: key.clone(),
                    name: name.name.to_string(),
                };
                listed = !program.is_out_of_sight(&binding);
                for (importer, local) in program.importers(&binding) {
                    let imported = program
                        .semantic(importer)
                        .and_then(|semantic| semantic.scoping().get_root_binding(local.into()));
                    match imported {
                        Some(imported) => uses.push((importer, imported)),
                        None => listed = false,
                    }
                }
            }
            let uses: Vec<_> = uses
                .into_iter()
                .filter_map(|(place, symbol)| {
                    let semantic = program.semantic(place)?;
                    Some((place, semantic, references(semantic, symbol)))
                })
                .collect();
            let only_read = || {
                uses.iter().all(|(_, semantic, references)| {
                    references.iter().all(|id| only_reads(semantic, *id))
                })
            };
            if !read_only && !(listed && only_read()) {
                continue;
            }
            for (place, semantic, references) in uses {
                let Some(module) = program.modules().get(place) else {
                    continue;
                };
                self.uses.entry(module.key.clone()).or_default().extend(
                    references
                        .into_iter()
                        .map(|id| (semantic.nodes().kind(id).span().start, options.clone())),
                );
            }
        }
    }

    /// The options that the name `expression` stands for in `module`.
    pub(in crate::lowering) fn of(
        &self,
        module: &ModuleKey,
        expression: &Expression<'_>,
    ) -> Option<&WrittenOptions> {
        match expression.without_parentheses() {
            Expression::Identifier(name) => self.uses.get(module)?.get(&name.span.start),
            _ => None,
        }
    }
}

/// Whether `program` declares a constant with date options at its top level.
fn declares_options(program: &Program<'_>) -> bool {
    program.body.iter().any(|statement| {
        let variables = match statement {
            Statement::VariableDeclaration(variables) => Some(&**variables),
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::VariableDeclaration(variables) => Some(&**variables),
                _ => None,
            },
            _ => None,
        };
        variables.is_some_and(|variables| {
            variables
                .declarations
                .iter()
                .any(|declarator| declared_options(declarator).is_some())
        })
    })
}

/// The name of a variable that begins as an object of date options, with those and
/// whether the object is written `as const`.
fn declared_options<'e, 'src>(
    declarator: &'e VariableDeclarator<'src>,
) -> Option<(&'e BindingIdentifier<'src>, WrittenOptions, bool)> {
    let BindingPattern::BindingIdentifier(name) = &declarator.id else {
        return None;
    };
    let (object, read_only) = written_object(declarator.init.as_ref()?, false)?;
    let options = constant_options(object)?;
    (!options.is_empty()).then_some((name, options, read_only))
}

/// The places that use the value of `symbol`.
fn references(semantic: &Semantic<'_>, symbol: SymbolId) -> Vec<NodeId> {
    semantic
        .scoping()
        .get_resolved_references(symbol)
        .filter(|reference| !reference.is_type() && !reference.flags().is_value_as_type())
        .map(oxc::semantic::Reference::node_id)
        .collect()
}

/// The object literal that `init` is, and whether it is written `as const`.
fn written_object<'e, 'src>(
    init: &'e Expression<'src>,
    read_only: bool,
) -> Option<(&'e ObjectExpression<'src>, bool)> {
    match init {
        Expression::ObjectExpression(object) => Some((object, read_only)),
        Expression::ParenthesizedExpression(inner) => written_object(&inner.expression, read_only),
        Expression::TSSatisfiesExpression(inner) => written_object(&inner.expression, read_only),
        Expression::TSAsExpression(inner) => {
            let constant = inner.type_annotation.is_const_type_reference();
            written_object(&inner.expression, read_only || constant)
        }
        _ => None,
    }
}

/// The options of a literal whose properties are all options with a value written out.
fn constant_options(object: &ObjectExpression<'_>) -> Option<WrittenOptions> {
    super::stdlib::written_options(object)?
        .into_iter()
        .map(|(option, value)| Some((option, written_option(value)?)))
        .collect()
}

/// The value of an option, if it stands in the text.
fn written_option(value: &Expression<'_>) -> Option<WrittenOption> {
    match value.get_inner_expression() {
        Expression::StringLiteral(text) => {
            Some(WrittenOption::Text(js_str_text(text.value).into_owned()))
        }
        Expression::NumericLiteral(number) => Some(WrittenOption::Number(number.value)),
        Expression::BooleanLiteral(answer) => Some(WrittenOption::Bool(answer.value)),
        Expression::Identifier(name) if name.name == "undefined" => Some(WrittenOption::Absent),
        _ => None,
    }
}

/// Whether the use of the object at `id` only reads it.
fn only_reads(semantic: &Semantic<'_>, id: NodeId) -> bool {
    let (nodes, scoping) = (semantic.nodes(), semantic.scoping());
    let span = nodes.kind(id).span();
    let parent = nodes.parent_id(id);
    match nodes.kind(parent) {
        // Its importers are asked on their own.
        AstKind::ExportSpecifier(_) | AstKind::ExportDefaultDeclaration(_) => true,
        AstKind::SpreadElement(_) => {
            matches!(nodes.parent_kind(parent), AstKind::ObjectExpression(_))
        }
        AstKind::StaticMemberExpression(member) if member.object.span() == span => {
            !matches!(
                nodes.parent_kind(parent),
                AstKind::AssignmentExpression(assignment) if assignment.left.span() == member.span
            ) && !matches!(
                nodes.parent_kind(parent),
                AstKind::UpdateExpression(_)
                    | AstKind::UnaryExpression(_)
                    | AstKind::CallExpression(_)
                    | AstKind::ArrayAssignmentTarget(_)
                    | AstKind::AssignmentTargetWithDefault(_)
                    | AstKind::AssignmentTargetPropertyProperty(_)
                    | AstKind::ForInStatement(_)
                    | AstKind::ForOfStatement(_)
            )
        }
        AstKind::CallExpression(call) => {
            reads_date_options(&call.callee, scoping) && is_argument(&call.arguments, span)
        }
        AstKind::NewExpression(new) => {
            reads_date_options(&new.callee, scoping) && is_argument(&new.arguments, span)
        }
        _ => false,
    }
}

fn is_argument(arguments: &[Argument<'_>], span: oxc::span::Span) -> bool {
    arguments.iter().any(|argument| argument.span() == span)
}

/// Whether `callee` is `Intl.DateTimeFormat` or a method of a date with options.
///
/// A number has a `toLocaleString` too, which only reads its options as well.
fn reads_date_options(callee: &Expression<'_>, scoping: &Scoping) -> bool {
    let Expression::StaticMemberExpression(member) = callee.without_parentheses() else {
        return false;
    };
    match member.property.name.as_str() {
        "toLocaleString" | "toLocaleDateString" | "toLocaleTimeString" => true,
        "DateTimeFormat" => matches!(
            member.object.without_parentheses(),
            Expression::Identifier(name) if name.name == "Intl"
                && name.reference_id.get().is_some_and(|id| scoping.get_reference(id).symbol_id().is_none())
        ),
        _ => false,
    }
}
