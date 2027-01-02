//! The published JavaScript of a package, typed by the declarations beside it.
//!
//! ```js
//! export function clamp(value, bounds) { return Math.min(value, bounds.end); }
//! ```
//! ```ts
//! export interface Bounds { end: number }
//! export declare function clamp(value: number, bounds: Bounds): number;
//! ```
//!
//! is compiled as the module its author wrote:
//!
//! ```ts
//! export function clamp(value: number, bounds: Bounds): number { return Math.min(value, bounds.end); }
//! export interface Bounds { end: number }
//! ```
//!
//! The code is what runs, and its declarations are a claim about it. So nothing of
//! the code is changed, and what no declaration names is `any`: a parameter of a
//! function that is not exported, a variable that starts as an empty object.
//!
//! Every text added goes on the line it belongs to, or behind the last one: a
//! diagnostic names the line of the published file.

use std::collections::{HashMap, HashSet};

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    Class, ClassElement, Declaration, ExportDefaultDeclarationKind, ExportSpecifier, Expression,
    FormalParameters, Function, ImportDeclaration, ImportDeclarationSpecifier,
    MethodDefinitionKind, Program, PropertyKey, SimpleAssignmentTarget, Statement, TSType,
    TSTypeAnnotation, VariableDeclaration, VariableDeclarator,
};
use oxc::ast_visit::{Visit, walk};
use oxc::parser::{ParseOptions, Parser};
use oxc::span::{GetSpan, SourceType, Span};
use oxc::syntax::operator::UnaryOperator;

/// The module `javascript` with the types `declarations`, the `.d.ts` that belongs to
/// it, gives its values, and the types it declares.
///
/// A text that does not parse is left as it is: compiling it says what is wrong.
#[must_use]
pub fn published_module_text(javascript: &str, declarations: Option<&str>) -> String {
    let allocator = Allocator::default();
    let Some(code) = parsed(&allocator, javascript) else {
        return javascript.to_owned();
    };
    let declared_program = declarations.and_then(|text| parsed(&allocator, text));
    let declared = declared_program
        .as_ref()
        .zip(declarations)
        .map_or_else(Declared::default, |(program, text)| {
            Declared::of(program, text)
        });
    let mut writer = Writer {
        code: javascript,
        declared,
        edits: Vec::new(),
        assigned: AssignedNames::of(&code),
    };
    for statement in &code.body {
        writer.statement(statement);
    }
    let types = writer.declared.types_behind(&Bound::of(&code));
    let mut written = applied(javascript, writer.edits);
    written.push_str(&types);
    written
}

/// `text` as a TypeScript module: a declaration file parses as one, and so does the
/// JavaScript a build writes.
fn parsed<'a>(allocator: &'a Allocator, text: &'a str) -> Option<Program<'a>> {
    let parsed = Parser::new(allocator, text, SourceType::ts())
        .with_options(ParseOptions::default())
        .parse();
    parsed.diagnostics.is_empty().then_some(parsed.program)
}

/// The length of the keyword `class`.
const CLASS: u32 = 5;

/// A piece of text to write at an offset of the code, in place of what stands from
/// there to `end`.
struct Edit {
    /// Where it starts.
    start: u32,
    /// Where what it replaces ends.
    end: u32,
    /// What is written.
    text: String,
}

/// `code` with `edits`. Those of one place stay in the order they were made.
fn applied(code: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|edit| edit.start);
    let mut written = String::with_capacity(code.len());
    let mut at = 0;
    for edit in edits {
        written.push_str(Span::new(at, edit.start).source_text(code));
        written.push_str(&edit.text);
        at = edit.end;
    }
    let rest = usize::try_from(at).ok().and_then(|at| code.get(at..));
    written.push_str(rest.unwrap_or_default());
    written
}

/// The text of `span`, on one line.
fn on_one_line(text: &str, span: Span) -> String {
    let source = span.source_text(text);
    if !source.contains('\n') {
        return source.to_owned();
    }
    // A line comment would take what follows it.
    source
        .lines()
        .map(|line| match line.find("//") {
            Some(at) if !line.contains(['"', '\'', '`']) => &line[..at],
            _ => line,
        })
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ")
}

/// How a declaration file says a function is called.
#[derive(Clone, Copy)]
struct Signature<'a> {
    /// Its type parameter list.
    types: Option<Span>,
    /// Its parameters.
    params: &'a FormalParameters<'a>,
    /// Its result.
    result: Option<Span>,
}

impl<'a> Signature<'a> {
    /// That of `function`.
    fn of(function: &'a Function<'a>) -> Self {
        let result = function.return_type.as_ref();
        Self {
            types: function.type_parameters.as_ref().map(|list| list.span),
            params: &function.params,
            result: result.map(|result| result.type_annotation.span()),
        }
    }

    /// Whether a function with the parameters `params` is called in no other way when
    /// these are typed: it has a place for every argument.
    fn types_all_of(&self, params: &FormalParameters<'_>) -> bool {
        self.params.items.len() <= params.items.len()
            && self.params.rest.is_some() == params.rest.is_some()
    }
}

/// What a declaration file says about the values of its module.
#[derive(Default)]
struct Declared<'a> {
    /// The declaration file.
    text: &'a str,
    /// The signatures of each function, in order.
    functions: HashMap<&'a str, Vec<Signature<'a>>>,
    /// The variables with a type.
    variables: HashMap<&'a str, Span>,
    /// The classes.
    classes: HashMap<&'a str, &'a Class<'a>>,
    /// Every statement of the file.
    statements: &'a [Statement<'a>],
}

impl<'a> Declared<'a> {
    /// What `program`, the declaration file `text`, says.
    fn of(program: &'a Program<'a>, text: &'a str) -> Self {
        let mut declared = Self {
            text,
            statements: &program.body,
            ..Self::default()
        };
        for statement in &program.body {
            match declaration_of(statement) {
                Some(Declaration::VariableDeclaration(variables)) => {
                    for variable in &variables.declarations {
                        if let Some(name) = variable.id.get_identifier_name()
                            && let Some(annotation) = &variable.type_annotation
                        {
                            let ty = &annotation.type_annotation;
                            if let TSType::TSFunctionType(function) = ty {
                                let signature = Signature {
                                    types: function.type_parameters.as_ref().map(|list| list.span),
                                    params: &function.params,
                                    result: Some(function.return_type.type_annotation.span()),
                                };
                                declared.functions.insert(name.as_str(), vec![signature]);
                            }
                            declared.variables.insert(name.as_str(), ty.span());
                        }
                    }
                }
                Some(Declaration::FunctionDeclaration(function)) => {
                    declared.add_function(function);
                }
                Some(Declaration::ClassDeclaration(class)) => declared.add_class(class),
                _ => {}
            }
            if let Statement::ExportDefaultDeclaration(export) = statement {
                match &export.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                        declared.add_function(function);
                    }
                    ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                        declared.add_class(class);
                    }
                    _ => {}
                }
            }
        }
        declared
    }

    /// Adds a signature of `function`.
    fn add_function(&mut self, function: &'a Function<'a>) {
        if let Some(id) = &function.id {
            self.functions
                .entry(id.name.as_str())
                .or_default()
                .push(Signature::of(function));
        }
    }

    /// Adds `class`.
    fn add_class(&mut self, class: &'a Class<'a>) {
        if let Some(id) = &class.id {
            self.classes.insert(id.name.as_str(), class);
        }
    }

    /// The text of `span` in the declaration file, on one line.
    fn line(&self, span: Span) -> String {
        on_one_line(self.text, span)
    }

    /// The types the file declares and names, as statements behind a code that binds
    /// `bound`.
    fn types_behind(&self, bound: &Bound<'_>) -> String {
        let mut types = String::new();
        for statement in self.statements {
            if let Some(text) = self.type_statement(statement, bound) {
                types.push('\n');
                types.push_str(&text);
            }
        }
        types
    }

    /// `statement` as far as it declares or names types the code has no value for.
    fn type_statement(&self, statement: &Statement<'_>, bound: &Bound<'_>) -> Option<String> {
        let whole = || statement.span().source_text(self.text).to_owned();
        match statement {
            Statement::ImportDeclaration(import) => self.type_import(import, bound),
            Statement::ExportAllDeclaration(export) => {
                let source = export.source.span.source_text(self.text);
                let same = bound
                    .forwarded
                    .contains(module_stem(export.source.value.as_str()?));
                (!same || export.exported.is_some()).then(|| {
                    let name = (export.exported.as_ref()).map_or_else(String::new, |name| {
                        format!(" as {}", self.line(name.span()))
                    });
                    format!("export type *{name} from {source};")
                })
            }
            Statement::ExportNamedDeclaration(export) => {
                let names = self.type_exports(&export.specifiers, bound)?;
                Some(format!("export type {{ {names} }};"))
            }
            Statement::ExportFromDeclaration(export) => {
                let names = self.type_exports(&export.specifiers, bound)?;
                let source = export.source.span.source_text(self.text);
                Some(format!("export type {{ {names} }} from {source};"))
            }
            Statement::ExportDefaultDeclaration(export) => {
                let is_type = matches!(
                    export.declaration,
                    ExportDefaultDeclarationKind::TSInterfaceDeclaration(_)
                );
                is_type.then(whole)
            }
            _ => {
                let declaration = declaration_of(statement)?;
                let ambient = |name: Option<&str>| {
                    let is_new = name.is_some_and(|name| !bound.names.contains(name));
                    // One the code lacks has a type others can name.
                    (is_new && !matches!(statement, Statement::ExportDeclaration(_))).then(whole)
                };
                match declaration {
                    Declaration::TSTypeAliasDeclaration(_)
                    | Declaration::TSInterfaceDeclaration(_)
                    | Declaration::TSNamespaceDeclaration(_)
                    | Declaration::TSExternalModuleDeclaration(_)
                    | Declaration::TSGlobalDeclaration(_)
                    | Declaration::TSImportEqualsDeclaration(_) => Some(whole()),
                    Declaration::TSEnumDeclaration(declared) => {
                        ambient(Some(declared.id.name.as_str()))
                    }
                    Declaration::FunctionDeclaration(function) => {
                        ambient(function.id.as_ref().map(|id| id.name.as_str()))
                    }
                    Declaration::ClassDeclaration(class) => {
                        ambient(class.id.as_ref().map(|id| id.name.as_str()))
                    }
                    Declaration::VariableDeclaration(variables) => {
                        let first = variables.declarations.first()?;
                        let name = first.id.get_identifier_name();
                        ambient(name.as_deref())
                    }
                }
            }
        }
    }

    /// The names of `import` that the code doesn't bind, imported as types.
    fn type_import(&self, import: &ImportDeclaration<'_>, bound: &Bound<'_>) -> Option<String> {
        let source = import.source.span.source_text(self.text);
        let mut lines = Vec::new();
        let mut named = Vec::new();
        for specifier in import.specifiers.as_ref()? {
            if bound.names.contains(specifier.local().name.as_str()) {
                continue;
            }
            let local = specifier.local().name.as_str();
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                    let imported = self.line(specifier.imported.span());
                    named.push(if imported == local {
                        imported
                    } else {
                        format!("{imported} as {local}")
                    });
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
                    lines.push(format!("import type {local} from {source};"));
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => {
                    lines.push(format!("import type * as {local} from {source};"));
                }
            }
        }
        if !named.is_empty() {
            lines.push(format!(
                "import type {{ {} }} from {source};",
                named.join(", ")
            ));
        }
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// Those of `specifiers` that the code doesn't export.
    fn type_exports(
        &self,
        specifiers: &[ExportSpecifier<'_>],
        bound: &Bound<'_>,
    ) -> Option<String> {
        let names = specifiers
            .iter()
            .filter(|specifier| !bound.exports.contains(specifier.exported.name().as_str()))
            .map(|specifier| {
                let local = self.line(specifier.local.span());
                let exported = self.line(specifier.exported.span());
                if local == exported {
                    local
                } else {
                    format!("{local} as {exported}")
                }
            })
            .collect::<Vec<_>>();
        (!names.is_empty()).then(|| names.join(", "))
    }
}

/// What `statement` declares, exported or not.
fn declaration_of<'s, 'a>(statement: &'s Statement<'a>) -> Option<&'s Declaration<'a>> {
    match statement {
        Statement::ExportDeclaration(export) => Some(&export.declaration),
        other => other.as_declaration(),
    }
}

/// `specifier` without its extension: `./a.js` and `./a.ts` are one module.
fn module_stem(specifier: &str) -> &str {
    let extensions = [".js", ".mjs", ".cjs", ".d.ts", ".ts", ".mts", ".cts"];
    extensions
        .iter()
        .find_map(|extension| specifier.strip_suffix(extension))
        .unwrap_or(specifier)
}

/// The names a module binds and exports.
#[derive(Default)]
struct Bound<'a> {
    /// What it declares and imports at its top level.
    names: HashSet<&'a str>,
    /// What it exports by name.
    exports: HashSet<&'a str>,
    /// The modules all of whose exports it exports, by [`module_stem`].
    forwarded: HashSet<&'a str>,
}

impl<'a> Bound<'a> {
    /// The names `program` binds.
    fn of(program: &'a Program<'a>) -> Self {
        let mut bound = Self::default();
        for statement in &program.body {
            match statement {
                Statement::ImportDeclaration(import) => {
                    let locals = import.specifiers.iter().flatten();
                    bound
                        .names
                        .extend(locals.map(|local| local.local().name.as_str()));
                }
                Statement::ExportAllDeclaration(export) if export.exported.is_none() => {
                    bound
                        .forwarded
                        .extend(export.source.value.as_str().map(module_stem));
                }
                Statement::ExportNamedDeclaration(export) => {
                    bound.add_exports(&export.specifiers);
                }
                Statement::ExportFromDeclaration(export) => bound.add_exports(&export.specifiers),
                _ => {}
            }
            let Some(declaration) = declaration_of(statement) else {
                continue;
            };
            let mut names = Vec::new();
            match declaration {
                Declaration::VariableDeclaration(variables) => {
                    for variable in &variables.declarations {
                        let declared = variable.id.get_binding_identifiers();
                        names.extend(declared.iter().map(|name| name.name.as_str()));
                    }
                }
                Declaration::FunctionDeclaration(function) => {
                    names.extend(function.id.as_ref().map(|id| id.name.as_str()));
                }
                Declaration::ClassDeclaration(class) => {
                    names.extend(class.id.as_ref().map(|id| id.name.as_str()));
                }
                _ => {}
            }
            if matches!(statement, Statement::ExportDeclaration(_)) {
                bound.exports.extend(names.iter().copied());
            }
            bound.names.extend(names);
        }
        bound
    }

    /// Adds the names `specifiers` export.
    fn add_exports(&mut self, specifiers: &'a [ExportSpecifier<'a>]) {
        let names = specifiers.iter().map(|specifier| specifier.exported.name());
        self.exports.extend(names.map(|name| name.as_str()));
    }
}

/// The names a code assigns after their declaration.
#[derive(Default)]
struct AssignedNames(HashSet<String>);

impl AssignedNames {
    /// Those of `program`, in any scope.
    fn of(program: &Program<'_>) -> Self {
        let mut assigned = Self::default();
        assigned.visit_program(program);
        assigned
    }
}

impl<'a> Visit<'a> for AssignedNames {
    fn visit_simple_assignment_target(&mut self, target: &SimpleAssignmentTarget<'a>) {
        if let SimpleAssignmentTarget::AssignmentTargetIdentifier(name) = target {
            self.0.insert(name.name.as_str().to_owned());
        }
        walk::walk_simple_assignment_target(self, target);
    }
}

/// The type of what nothing declares and starts as `start`, where the start does not say
/// what it will hold: TypeScript's own rule for a JavaScript file.
fn open_start(start: Option<&Expression<'_>>) -> Option<&'static str> {
    match start.map(Expression::get_inner_expression) {
        None | Some(Expression::NullLiteral(_)) => Some("any"),
        Some(Expression::ObjectExpression(object)) if object.properties.is_empty() => Some("any"),
        Some(Expression::ArrayExpression(array)) if array.elements.is_empty() => Some("any[]"),
        Some(Expression::UnaryExpression(void)) if void.operator == UnaryOperator::Void => {
            Some("any")
        }
        Some(Expression::Identifier(name)) if name.name == "undefined" => Some("any"),
        Some(_) => None,
    }
}

/// What a class member is called, with whether it is static.
type MemberName<'a> = (bool, &'a str);

/// The members of a declared class, by name.
#[derive(Default)]
struct DeclaredMembers<'a> {
    /// The signatures of the methods, accessors and constructors: a getter and a
    /// setter share a name.
    methods: HashMap<MemberName<'a>, Vec<(MethodDefinitionKind, &'a Function<'a>)>>,
    /// The type of each field that has one.
    fields: HashMap<MemberName<'a>, Span>,
}

impl<'a> DeclaredMembers<'a> {
    /// The members of `class` in the declaration file `text`.
    fn of(class: &'a Class<'a>, text: &'a str) -> Self {
        let mut members = Self {
            methods: HashMap::new(),
            fields: HashMap::new(),
        };
        for element in &class.body.body {
            match element {
                ClassElement::MethodDefinition(method) => {
                    let name = (method.r#static, key_text(&method.key, text));
                    let signatures = members.methods.entry(name).or_default();
                    signatures.push((method.kind, &method.value));
                }
                ClassElement::PropertyDefinition(field) => {
                    if let Some(annotation) = &field.type_annotation {
                        let name = (field.r#static, key_text(&field.key, text));
                        members
                            .fields
                            .insert(name, annotation.type_annotation.span());
                    }
                }
                _ => {}
            }
        }
        members
    }
}

/// How the member key `key` is written in `text`.
fn key_text<'a>(key: &PropertyKey<'_>, text: &'a str) -> &'a str {
    key.span().source_text(text)
}

/// What stands around the parameters of a function in the code.
struct Head {
    /// Where a type parameter list goes: in front of the parameters.
    params: Span,
    /// Whether the parameters are in parentheses (`x => x` has none).
    in_parentheses: bool,
    /// The result of the function while nothing says more.
    result: &'static str,
    /// Where an overload goes, and how it starts (`export function pick`,
    /// `static of`), for a function that can have some.
    overload: Option<(u32, String)>,
}

/// The type of any result `function` can have.
const fn open_result(function: &Function<'_>) -> &'static str {
    match (function.r#async, function.generator) {
        (false, false) => "any",
        (true, false) => "Promise<any>",
        (false, true) => "Generator<any, any, any>",
        (true, true) => "AsyncGenerator<any, any, any>",
    }
}

/// Writes the types into a code.
struct Writer<'a> {
    /// The code.
    code: &'a str,
    /// What its declaration file says.
    declared: Declared<'a>,
    /// The texts to write.
    edits: Vec<Edit>,
    /// The names the code assigns.
    assigned: AssignedNames,
}

impl<'a> Writer<'a> {
    /// Writes `text` at `at`.
    fn insert(&mut self, at: u32, text: impl Into<String>) {
        self.replace(Span::new(at, at), text);
    }

    /// Writes `text` in place of `span`.
    fn replace(&mut self, span: Span, text: impl Into<String>) {
        self.edits.push(Edit {
            start: span.start,
            end: span.end,
            text: text.into(),
        });
    }

    /// Types what `statement` declares.
    fn statement(&mut self, statement: &'a Statement<'a>) {
        let start = statement.span().start;
        if let Statement::ExportDefaultDeclaration(export) = statement {
            match &export.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    self.function_declaration(function, start, "export default ");
                }
                ExportDefaultDeclarationKind::ClassDeclaration(class) => self.class(class),
                _ => {}
            }
            return;
        }
        let prefix = if matches!(statement, Statement::ExportDeclaration(_)) {
            "export "
        } else {
            ""
        };
        match declaration_of(statement) {
            Some(Declaration::FunctionDeclaration(function)) => {
                self.function_declaration(function, start, prefix);
            }
            Some(Declaration::ClassDeclaration(class)) => self.class(class),
            Some(Declaration::VariableDeclaration(variables)) => self.variables(variables),
            _ => {}
        }
    }

    /// Types the declaration of `function`, a statement from `start` on that begins
    /// with `prefix`.
    fn function_declaration(&mut self, function: &'a Function<'a>, start: u32, prefix: &str) {
        let name = function.id.as_ref().map_or("", |id| id.name.as_str());
        let signatures = self
            .declared
            .functions
            .get(name)
            .cloned()
            .unwrap_or_default();
        let head = Head {
            params: function.params.span,
            in_parentheses: true,
            result: open_result(function),
            overload: Some((start, format!("{prefix}function {name}"))),
        };
        self.function(&function.params, &head, &signatures);
    }

    /// Types the variables of `variables`.
    fn variables(&mut self, variables: &'a VariableDeclaration<'a>) {
        let alone = variables.declarations.len() == 1;
        for variable in &variables.declarations {
            let Some(name) = variable.id.get_identifier_name() else {
                continue;
            };
            self.variable(
                variable,
                name.as_str(),
                alone.then_some(variables.span.start),
            );
        }
    }

    /// Types `variable`, called `name`. `start` is where its declaration starts, when
    /// it has no other variable.
    fn variable(&mut self, variable: &'a VariableDeclarator<'a>, name: &str, start: Option<u32>) {
        let is_assigned = self.assigned.0.contains(name);
        // `var Hono = class Hono { .. }` is how a bundler writes the class `Hono`.
        if let Some(Expression::ClassExpression(class)) = &variable.init
            && let Some(at) = start
            && !is_assigned
            && class.id.as_ref().is_none_or(|id| id.name == name)
        {
            let keyword = Span::new(at, class.span.start.saturating_add(CLASS));
            self.replace(keyword, "class");
            if class.id.is_none() {
                self.insert(keyword.end, format!(" {name}"));
            }
            self.class_called(class, name);
            return;
        }
        let place = variable.id.span().end;
        let signatures = self
            .declared
            .functions
            .get(name)
            .cloned()
            .unwrap_or_default();
        let declared = self.declared.variables.get(name).copied();
        // One that is called in no other way has its type from its parameters and result.
        let is_typed_by = |params: &FormalParameters<'_>| match signatures.as_slice() {
            [] => declared.is_none(),
            [only] => !is_assigned && only.types_all_of(params),
            _ => false,
        };
        match &variable.init {
            Some(Expression::ArrowFunctionExpression(arrow)) if is_typed_by(&arrow.params) => {
                let head = Head {
                    params: arrow.params.span,
                    in_parentheses: arrow.params.span.source_text(self.code).starts_with('('),
                    result: if arrow.r#async { "Promise<any>" } else { "any" },
                    overload: None,
                };
                self.function(&arrow.params, &head, &signatures);
            }
            Some(Expression::FunctionExpression(function)) if is_typed_by(&function.params) => {
                let head = Head {
                    params: function.params.span,
                    in_parentheses: true,
                    result: open_result(function),
                    overload: None,
                };
                self.function(&function.params, &head, &signatures);
            }
            _ if let Some(ty) = declared => {
                let text = self.declared.line(ty);
                self.insert(place, format!(": {text}"));
                let rest = match &variable.init {
                    Some(Expression::ArrowFunctionExpression(arrow)) => arrow.params.rest.as_ref(),
                    Some(Expression::FunctionExpression(function)) => function.params.rest.as_ref(),
                    _ => None,
                };
                if let Some(rest) = rest {
                    self.insert(rest.rest.argument.span().end, ": any[]");
                }
            }
            _ if !signatures.is_empty() => {
                let overloads = signatures
                    .iter()
                    .map(|signature| self.signature(*signature))
                    .collect::<Vec<_>>();
                self.insert(place, format!(": {{ {} }}", overloads.join("; ")));
            }
            // What it holds later is not what it starts with.
            _ if is_assigned => self.insert(place, ": any"),
            first => {
                // One that starts with nothing has the type TypeScript evolves for it.
                let open = first.as_ref().and_then(|first| open_start(Some(first)));
                if let Some(open) = open {
                    self.insert(place, format!(": {open}"));
                }
            }
        }
    }

    /// How `signature` is declared: its type parameters, parameters and result.
    fn signature(&self, signature: Signature<'_>) -> String {
        let types = (signature.types).map_or_else(String::new, |list| self.declared.line(list));
        let params = self.declared.line(signature.params.span);
        format!("{types}{params}: {}", self.result(signature))
    }

    /// The declared result of `signature`.
    fn result(&self, signature: Signature<'_>) -> String {
        (signature.result).map_or_else(|| "any".to_owned(), |result| self.declared.line(result))
    }

    /// Types the function with the parameters `params` by its declared `signatures`.
    ///
    /// Several, and one with more parameters than it has, are written in front of it, and
    /// its own parameters then take what any of them does.
    fn function(
        &mut self,
        params: &FormalParameters<'_>,
        head: &Head,
        signatures: &[Signature<'a>],
    ) {
        let only = match signatures {
            [only] if head.overload.is_none() || only.types_all_of(params) => Some(*only),
            [] => None,
            several => {
                if let Some((at, start)) = &head.overload {
                    for signature in several {
                        let overload = format!("{start}{}; ", self.signature(*signature));
                        self.insert(*at, overload);
                    }
                }
                None
            }
        };
        if let Some(types) = only.and_then(|signature| signature.types) {
            let text = self.declared.line(types);
            self.insert(head.params.start, text);
        }
        if !head.in_parentheses {
            self.insert(head.params.start, "(");
        }
        self.parameters(params, only.map(|signature| signature.params));
        if !head.in_parentheses {
            self.insert(head.params.end, ")");
        }
        if let Some(signature) = only {
            let result = self.result(signature);
            self.insert(head.params.end, format!(": {result}"));
        } else if !signatures.is_empty() {
            self.insert(head.params.end, format!(": {}", head.result));
        }
    }

    /// Types `params` as those of `declared`, and what that leaves as `any`.
    fn parameters(
        &mut self,
        params: &FormalParameters<'_>,
        declared: Option<&FormalParameters<'_>>,
    ) {
        let written = |annotation: Option<&oxc::allocator::Box<'_, TSTypeAnnotation<'_>>>| {
            annotation.map(|annotation| self.declared.line(annotation.type_annotation.span()))
        };
        let rest = declared.and_then(|declared| declared.rest.as_ref());
        let rest = written(rest.and_then(|rest| rest.type_annotation.as_ref()));
        let typed = (params.items.iter().enumerate())
            .map(|(index, _)| {
                let given = declared.and_then(|declared| declared.items.get(index));
                // A name of its own for one of the declared `...rest`.
                let item = || rest.as_ref().map(|rest| format!("({rest})[number]"));
                given
                    .map_or_else(item, |given| written(given.type_annotation.as_ref()))
                    .unwrap_or_else(|| "any".to_owned())
            })
            .collect::<Vec<_>>();
        for ((index, param), ty) in params.items.iter().enumerate().zip(typed) {
            let given = declared.and_then(|declared| declared.items.get(index));
            // One the declaration does not name is for the package's own calls.
            let may_be_left_out = given.map_or_else(|| declared.is_some(), |given| given.optional);
            let mark = if may_be_left_out && param.initializer.is_none() {
                "?"
            } else {
                ""
            };
            self.insert(param.pattern.span().end, format!("{mark}: {ty}"));
        }
        if let Some(own) = &params.rest {
            let ty = rest.unwrap_or_else(|| "any[]".to_owned());
            self.insert(own.rest.argument.span().end, format!(": {ty}"));
        }
    }

    /// Types `class` by the declared class of its name.
    fn class(&mut self, class: &'a Class<'a>) {
        let name = class.id.as_ref().map_or("", |id| id.name.as_str());
        self.class_called(class, name);
    }

    /// Types `class` by the declared class `name`.
    fn class_called(&mut self, class: &'a Class<'a>, name: &str) {
        let Some(declared) = self.declared.classes.get(name).copied() else {
            self.members(class, &DeclaredMembers::default());
            return;
        };
        if let Some(types) = &declared.type_parameters {
            let at = class
                .id
                .as_ref()
                .map_or_else(|| class.span.start.saturating_add(CLASS), |id| id.span.end);
            let text = self.declared.line(types.span);
            self.insert(at, text);
        }
        if let Some(arguments) = declared
            .heritage
            .as_ref()
            .and_then(|heritage| heritage.type_arguments.as_ref())
            && let Some(heritage) = &class.heritage
        {
            let text = self.declared.line(arguments.span);
            self.insert(heritage.expression.span().end, text);
        }
        self.members(class, &DeclaredMembers::of(declared, self.declared.text));
    }

    /// Types the members of `class` by `declared`, and declares the fields only that
    /// names: the constructor sets them.
    fn members(&mut self, class: &'a Class<'a>, declared: &DeclaredMembers<'a>) {
        let mut written = HashSet::new();
        for element in &class.body.body {
            match element {
                ClassElement::MethodDefinition(method) => {
                    let key = key_text(&method.key, self.code);
                    let name = (method.r#static, key);
                    written.insert(name);
                    let signatures = (declared.methods.get(&name).into_iter().flatten())
                        .filter(|(kind, _)| *kind == method.kind)
                        .map(|(_, signature)| Signature::of(signature))
                        .collect::<Vec<_>>();
                    let mark = if method.r#static { "static " } else { "" };
                    let head = Head {
                        params: method.value.params.span,
                        in_parentheses: true,
                        result: open_result(&method.value),
                        overload: Some((method.span.start, format!("{mark}{key}"))),
                    };
                    match method.kind {
                        // Neither has a result to declare.
                        MethodDefinitionKind::Constructor | MethodDefinitionKind::Set => {
                            self.resultless(&method.value.params, &head, &signatures);
                        }
                        MethodDefinitionKind::Get | MethodDefinitionKind::Method => {
                            self.function(&method.value.params, &head, &signatures);
                        }
                    }
                }
                ClassElement::PropertyDefinition(field) => {
                    let name = (field.r#static, key_text(&field.key, self.code));
                    written.insert(name);
                    let ty = declared.fields.get(&name).map_or_else(
                        || open_start(field.value.as_ref()).map(str::to_owned),
                        |ty| Some(self.declared.line(*ty)),
                    );
                    if let Some(text) = ty {
                        self.insert(field.key.span().end, format!(": {text}"));
                    }
                }
                _ => {}
            }
        }
        let mut unwritten = declared
            .fields
            .iter()
            .filter(|(name, _)| !written.contains(*name))
            .collect::<Vec<_>>();
        unwritten.sort_by_key(|(_, ty)| ty.start);
        for ((is_static, name), ty) in unwritten {
            let mark = if *is_static { "static " } else { "" };
            let text = format!(" declare {mark}{name}: {};", self.declared.line(*ty));
            self.insert(class.body.span.start + 1, text);
        }
    }

    /// Types a constructor or a setter: [`Self::function`] without a result.
    fn resultless(
        &mut self,
        params: &FormalParameters<'_>,
        head: &Head,
        signatures: &[Signature<'a>],
    ) {
        if let [only] = signatures
            && only.types_all_of(params)
        {
            self.parameters(params, Some(only.params));
            return;
        }
        if let Some((at, start)) = &head.overload {
            for signature in signatures {
                let given = self.declared.line(signature.params.span);
                self.insert(*at, format!("{start}{given}; "));
            }
        }
        self.parameters(params, None);
    }
}
