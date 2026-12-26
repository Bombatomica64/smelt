//! The public stub (`.pyi`) of a Python module: its own source without what a
//! caller does not see.
//!
//! A signature keeps the text its author wrote, so everything a checker knows
//! about the module it knows from the stub too: `[T: (int, str)]`, `*args:
//! P.args`, `@overload`, protocols and aliases. What the source leaves to
//! inference (`total = 0`, `self.items = []`) is filled in from the program's
//! types ([`InferredTypes`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ruff_python_ast::visitor::{Visitor, walk_stmt};
use ruff_python_ast::{Expr, Parameters, Stmt, StmtClassDef, StmtFunctionDef};
use ruff_text_size::{Ranged, TextRange, TextSize};

/// The types that a module's source does not write, as Python spells them.
#[derive(Clone, Debug, Default)]
pub struct InferredTypes {
    /// Of the module's variables.
    pub variables: BTreeMap<String, String>,
    /// Of what the functions (`f`) and methods (`C.m`) answer.
    pub results: BTreeMap<String, String>,
    /// Of the attributes that instances of each class hold.
    pub attributes: BTreeMap<String, BTreeMap<String, String>>,
}

/// The stub of the module `source`, or `None` when it does not parse.
#[must_use]
pub fn python_stub(source: &str, inferred: &InferredTypes) -> Option<String> {
    let parsed = ruff_python_parser::parse_module(source).ok()?;
    let mut writer = StubWriter {
        source,
        inferred,
        out: String::new(),
    };
    let body = &parsed.syntax().body;
    let imports_typing = body.iter().filter_map(Stmt::as_import_stmt).any(|import| {
        let mut names = import.names.iter();
        names.any(|alias| alias.name.as_str() == "typing" && alias.asname.is_none())
    });
    let future = body
        .iter()
        .take_while(|stmt| {
            let from = stmt.as_import_from_stmt();
            let is_docstring = stmt.as_expr_stmt().is_some();
            is_docstring
                || from
                    .and_then(|import| import.module.as_ref())
                    .is_some_and(|name| name == "__future__")
        })
        .count();
    let (first, rest) = body.split_at_checked(future).unwrap_or_default();
    writer.statements(first);
    let head = std::mem::take(&mut writer.out);
    writer.statements(rest);
    // What is filled in may be spelled `typing.Callable[..]`.
    let import = if !imports_typing && writer.out.contains("typing.") {
        "import typing\n"
    } else {
        ""
    };
    Some(format!("{head}{import}{}", writer.out))
}

/// Writes the stub of one module.
struct StubWriter<'source> {
    /// The module's text.
    source: &'source str,
    /// What the text leaves out.
    inferred: &'source InferredTypes,
    /// The stub so far.
    out: String,
}

impl<'source> StubWriter<'source> {
    /// The text at `range`.
    fn text(&self, range: TextRange) -> &'source str {
        self.source
            .get(std::ops::Range::<usize>::from(range))
            .unwrap_or_default()
    }

    /// Write `text` on a line of its own, indented as the statement that starts
    /// at `place` is.
    fn line(&mut self, place: TextSize, text: &str) {
        let before = self.source.get(..usize::from(place)).unwrap_or_default();
        let line = before.rsplit('\n').next().unwrap_or_default();
        let indent: String = line
            .chars()
            .take_while(|character| character.is_whitespace())
            .collect();
        self.out.push_str(&indent);
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// Write what `stmts`, the body of the module or of a condition in it,
    /// declare.
    fn statements(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            match stmt {
                Stmt::Import(_) | Stmt::ImportFrom(_) | Stmt::TypeAlias(_) => {
                    self.line(stmt.start(), self.text(stmt.range()));
                }
                Stmt::FunctionDef(function) => self.function(function, None),
                Stmt::ClassDef(class) => self.class(class),
                Stmt::AnnAssign(assign) if assign.target.is_name_expr() => {
                    let end = if is_alias(&assign.annotation) {
                        assign.end()
                    } else {
                        assign.annotation.end()
                    };
                    self.line(stmt.start(), self.text(TextRange::new(stmt.start(), end)));
                }
                Stmt::Assign(assign) => self.variables(stmt, &assign.targets),
                Stmt::If(branch) if !is_main_guard(&branch.test) => self.condition(branch),
                Stmt::Try(attempt) => {
                    self.statements_in_block(stmt.start(), "try:", &attempt.body);
                    for handler in &attempt.handlers {
                        let ruff_python_ast::ExceptHandler::ExceptHandler(caught) = handler;
                        let head = caught.type_.as_deref().map_or_else(
                            || "except:".to_owned(),
                            |ty| format!("except {}:", self.text(ty.range())),
                        );
                        self.statements_in_block(stmt.start(), &head, &caught.body);
                    }
                }
                _ => {}
            }
        }
    }

    /// Write `head`, at the depth of `place`, over what `stmts` declare.
    fn statements_in_block(&mut self, place: TextSize, head: &str, stmts: &[Stmt]) {
        self.line(place, head);
        let written = self.out.len();
        self.statements(stmts);
        if self.out.len() == written
            && let Some(first) = stmts.first()
        {
            self.line(first.start(), "pass");
        }
    }

    /// Write a module-level `if`, which may choose between definitions.
    fn condition(&mut self, branch: &ruff_python_ast::StmtIf) {
        let clauses = std::iter::once(("if", Some(branch.test.as_ref()), &branch.body)).chain(
            branch.elif_else_clauses.iter().map(|clause| {
                let word = if clause.test.is_some() {
                    "elif"
                } else {
                    "else"
                };
                (word, clause.test.as_ref(), &clause.body)
            }),
        );
        for (word, test, body) in clauses {
            let head = test.map_or_else(
                || format!("{word}:"),
                |tested| format!("{word} {}:", self.text(tested.range())),
            );
            self.statements_in_block(branch.start(), &head, body);
        }
    }

    /// Write the variables that the module-level assignment `stmt` sets: each
    /// with its type, or the assignment itself when it makes a type.
    fn variables(&mut self, stmt: &Stmt, targets: &[Expr]) {
        let mut names = Vec::new();
        for target in targets {
            collect_names(target, &mut names);
        }
        let known = names
            .iter()
            .map(|name| Some((*name, self.inferred.variables.get(*name)?)))
            .collect::<Option<Vec<_>>>();
        let Some(typed) = known.filter(|found| !found.is_empty()) else {
            if !names.is_empty() {
                self.line(stmt.start(), self.text(stmt.range()));
            }
            return;
        };
        for (name, ty) in typed {
            self.line(stmt.start(), &format!("{name}: {ty}"));
        }
    }

    /// Write the signature of `function`, a method of `class` or one of the
    /// module's.
    fn function(&mut self, function: &StmtFunctionDef, class: Option<&str>) {
        for decorator in &function.decorator_list {
            self.line(function.start(), self.text(decorator.range()));
        }
        // An async generator is called without `await`, which a stub says by
        // leaving `async` out.
        let word = if function.is_async && !yields(&function.body) {
            "async def"
        } else {
            "def"
        };
        let head = self.text(TextRange::new(
            function.name.start(),
            function.parameters.start(),
        ));
        let taken = self.parameters(&function.parameters);
        let name = function.name.as_str();
        let place = class.map_or_else(|| name.to_owned(), |owner| format!("{owner}.{name}"));
        let answered = function
            .returns
            .as_deref()
            .map(|written| self.text(written.range()))
            .or_else(|| self.inferred.results.get(&place).map(String::as_str))
            .or_else(|| (name == "__init__").then_some("None"));
        let mut signature = format!("{word} {head}{taken}");
        if let Some(ty) = answered {
            let _infallible = write!(signature, " -> {ty}");
        }
        signature.push_str(": ...");
        self.line(function.start(), &signature);
    }

    /// The parameters as they are written, where a default that is no literal
    /// is `...`.
    fn parameters(&self, parameters: &Parameters) -> String {
        let mut taken = String::new();
        let mut from = parameters.start();
        let computed = parameters
            .iter_non_variadic_params()
            .filter_map(|param| param.default.as_deref())
            .filter(|default| !is_literal(default));
        for default in computed {
            taken.push_str(self.text(TextRange::new(from, default.start())));
            taken.push_str("...");
            from = default.end();
        }
        taken.push_str(self.text(TextRange::new(from, parameters.end())));
        taken
    }

    /// Write `class` with its attributes and the signatures of its methods.
    fn class(&mut self, class: &StmtClassDef) {
        for decorator in &class.decorator_list {
            self.line(class.start(), self.text(decorator.range()));
        }
        let end = class.arguments.as_deref().map_or_else(
            || {
                class
                    .type_params
                    .as_deref()
                    .map_or_else(|| class.name.end(), Ranged::end)
            },
            Ranged::end,
        );
        let head = self.text(TextRange::new(class.name.start(), end));
        self.line(class.start(), &format!("class {head}:"));
        let written = self.out.len();
        let place = class
            .body
            .first()
            .map_or_else(|| class.start(), Ranged::start);
        for (name, ty) in self.instance_attributes(class) {
            self.line(place, &format!("{name}: {ty}"));
        }
        for stmt in &class.body {
            match stmt {
                Stmt::FunctionDef(method) => self.function(method, Some(class.name.as_str())),
                Stmt::ClassDef(inner) => self.class(inner),
                Stmt::Assign(_) | Stmt::AnnAssign(_) => {
                    self.line(stmt.start(), self.text(stmt.range()));
                }
                _ => {}
            }
        }
        if self.out.len() == written {
            self.line(place, "...");
        }
    }

    /// The attributes that the methods of `class` give their instance and its
    /// body does not declare, each with its type.
    fn instance_attributes(&self, class: &StmtClassDef) -> Vec<(String, String)> {
        let known = self.inferred.attributes.get(class.name.as_str());
        let mut declared = declared_in_body(class);
        let mut found = Vec::new();
        for method in class.body.iter().filter_map(Stmt::as_function_def_stmt) {
            let Some(receiver) = method.parameters.iter_non_variadic_params().next() else {
                continue;
            };
            let mut stores = AttributeStores {
                receiver: receiver.name().as_str(),
                found: Vec::new(),
            };
            stores.visit_body(&method.body);
            for (name, store) in stores.found {
                let written = match store {
                    AttributeStore::Annotated(annotation) => Some(annotation),
                    AttributeStore::Given(Expr::Name(value)) => method
                        .parameters
                        .iter_non_variadic_params()
                        .find(|param| param.name().as_str() == value.id.as_str())
                        .and_then(|param| param.parameter.annotation.as_deref()),
                    AttributeStore::Given(_) => None,
                };
                let inferred = known.and_then(|types| types.get(name));
                // One the program's class does not have is its base's.
                if known.is_some() && inferred.is_none() || !declared.insert(name) {
                    continue;
                }
                let ty = written.map(|annotation| self.text(annotation.range()));
                if let Some(spelled) = ty.or_else(|| inferred.map(String::as_str)) {
                    found.push((name.to_owned(), spelled.to_owned()));
                }
            }
        }
        found
    }
}

/// The names that the body of `class` binds.
fn declared_in_body(class: &StmtClassDef) -> BTreeSet<&str> {
    let mut names = Vec::new();
    for stmt in &class.body {
        match stmt {
            Stmt::Assign(assign) => {
                for target in &assign.targets {
                    collect_names(target, &mut names);
                }
            }
            Stmt::AnnAssign(assign) => collect_names(&assign.target, &mut names),
            Stmt::FunctionDef(function) => names.push(function.name.as_str()),
            _ => {}
        }
    }
    names.into_iter().collect()
}

/// Add to `names` those that the assignment target `target` binds.
fn collect_names<'ast>(target: &'ast Expr, names: &mut Vec<&'ast str>) {
    match target {
        Expr::Name(name) => names.push(name.id.as_str()),
        Expr::Tuple(tuple) => tuple
            .elts
            .iter()
            .for_each(|part| collect_names(part, names)),
        Expr::List(list) => list.elts.iter().for_each(|part| collect_names(part, names)),
        Expr::Starred(starred) => collect_names(&starred.value, names),
        _ => {}
    }
}

/// Whether `annotation` is `TypeAlias`, so that its value is what the stub says.
fn is_alias(annotation: &Expr) -> bool {
    match annotation {
        Expr::Name(name) => matches!(name.id.as_str(), "TypeAlias" | "Final"),
        Expr::Attribute(attribute) => matches!(attribute.attr.as_str(), "TypeAlias" | "Final"),
        _ => false,
    }
}

/// Whether `test` is `__name__ == "__main__"`.
fn is_main_guard(test: &Expr) -> bool {
    test.as_compare_expr()
        .and_then(|compared| compared.operands.first()?.as_name_expr())
        .is_some_and(|name| name.id.as_str() == "__name__")
}

/// Whether `default` is a literal, which a stub repeats.
fn is_literal(default: &Expr) -> bool {
    match default {
        Expr::UnaryOp(unary) => unary.operand.is_number_literal_expr(),
        other => other.is_literal_expr(),
    }
}

/// Whether `body` is a generator's.
fn yields(body: &[Stmt]) -> bool {
    /// Looks for a `yield` outside the functions inside.
    #[derive(Default)]
    struct Yields(bool);
    impl<'ast> Visitor<'ast> for Yields {
        fn visit_stmt(&mut self, stmt: &'ast Stmt) {
            if !matches!(stmt, Stmt::FunctionDef(_) | Stmt::ClassDef(_)) {
                walk_stmt(self, stmt);
            }
        }

        fn visit_expr(&mut self, expr: &'ast Expr) {
            match expr {
                Expr::Yield(_) | Expr::YieldFrom(_) => self.0 = true,
                Expr::Lambda(_) => {}
                other => ruff_python_ast::visitor::walk_expr(self, other),
            }
        }
    }
    let mut found = Yields::default();
    found.visit_body(body);
    found.0
}

/// What a method gives an attribute of its instance.
enum AttributeStore<'ast> {
    /// A declared type: `self.items: list[int] = []`.
    Annotated(&'ast Expr),
    /// A value: `self.name = name`.
    Given(&'ast Expr),
}

/// Collects the attributes that a method sets on its receiver.
struct AttributeStores<'ast> {
    /// The receiver's name.
    receiver: &'ast str,
    /// Each attribute, in order.
    found: Vec<(&'ast str, AttributeStore<'ast>)>,
}

impl<'ast> AttributeStores<'ast> {
    /// The attribute of the receiver that `target` is.
    fn own<'expr>(&self, target: &'expr Expr) -> Option<&'expr str> {
        let attribute = target.as_attribute_expr()?;
        let of = attribute.value.as_name_expr()?;
        (of.id.as_str() == self.receiver).then(|| attribute.attr.as_str())
    }
}

impl<'ast> Visitor<'ast> for AttributeStores<'ast> {
    fn visit_stmt(&mut self, stmt: &'ast Stmt) {
        match stmt {
            Stmt::Assign(assign) => {
                for target in &assign.targets {
                    if let Some(name) = self.own(target) {
                        self.found
                            .push((name, AttributeStore::Given(&assign.value)));
                    } else if let Expr::Tuple(tuple) = target {
                        let own = tuple.elts.iter().filter_map(|part| self.own(part));
                        let given = own
                            .map(|name| (name, AttributeStore::Given(&assign.value)))
                            .collect::<Vec<_>>();
                        self.found.extend(given);
                    }
                }
            }
            Stmt::AnnAssign(assign) => {
                if let Some(name) = self.own(&assign.target) {
                    self.found
                        .push((name, AttributeStore::Annotated(&assign.annotation)));
                }
            }
            Stmt::FunctionDef(_) | Stmt::ClassDef(_) => {}
            other => walk_stmt(self, other),
        }
    }
}
