//! `argparse` with a type for every option.
//!
//! What `parse_args` answers has the attributes the calls of `add_argument` name, so a
//! person porting a script writes a record with a typed field for each, and for each
//! argument the code that stores its words there. This pass writes both, as Python,
//! before anything else reads the module:
//!
//! ```python
//! parser.add_argument("--out", type=Path, required=True)
//! options = parser.parse_args()
//! ```
//!
//! becomes
//!
//! ```python
//! class Namespace:
//!     out: Path
//!
//! def store(options: Namespace, words: list[str], flag: str) -> None:
//!     try:
//!         value = Path(words[0])
//!     except (TypeError, ValueError):
//!         raise ArgumentTypeError(f"invalid Path value: {words[0]!r}")
//!     options.out = value
//!
//! parser.<argument>(["--out"], "out", …, store, None)
//! options = parser.<parse>(None, Namespace())
//! ```
//!
//! The parser itself, which matches the words and writes the help, is the runtime's
//! `py_argparse.rs`. A call this pass does not know keeps its form, and the library table
//! then refuses it by name.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the crate root and the lowering read this private module"
)]

use ruff_python_ast::{
    Expr, ExprCall, Stmt, StmtFunctionDef, Suite,
    name::Name,
    visitor::{Visitor, transformer, transformer::Transformer, walk_stmt},
};
use ruff_text_size::{Ranged, TextRange};
use std::collections::{HashMap, HashSet};

/// The name of the record in the program; a number follows it in each module after the
/// first that reads a command line.
pub(crate) const RECORD: &str = "__smelt_Namespace";

/// What the module calls `argparse` and what is in it.
#[derive(Default)]
struct Imports {
    /// The names bound to the module.
    modules: HashSet<Name>,
    /// The names bound to a member of it.
    members: HashMap<Name, Name>,
    /// The functions of the module, for the types of what they answer.
    functions: HashMap<Name, StmtFunctionDef>,
    /// Whether some help shows every default.
    shows_defaults: bool,
    /// The values the module gives its variables and attributes.
    assigned: Vec<(Expr, Expr)>,
    /// The variables that hold a parser, a group of its arguments or its commands.
    parsers: HashSet<Name>,
    /// The attributes that do.
    parser_attributes: HashSet<Name>,
}

impl<'a> Visitor<'a> for Imports {
    fn visit_stmt(&mut self, stmt: &'a Stmt) {
        match stmt {
            Stmt::Import(import) => {
                let ours = import
                    .names
                    .iter()
                    .filter(|alias| alias.name.as_str() == "argparse");
                self.modules.extend(
                    ours.map(|alias| alias.asname.as_ref().unwrap_or(&alias.name).id.clone()),
                );
            }
            Stmt::ImportFrom(import)
                if import
                    .module
                    .as_ref()
                    .is_some_and(|module| module.as_str() == "argparse") =>
            {
                self.members.extend(import.names.iter().map(|alias| {
                    (
                        alias.asname.as_ref().unwrap_or(&alias.name).id.clone(),
                        alias.name.id.clone(),
                    )
                }));
            }
            Stmt::FunctionDef(function) => {
                self.functions
                    .insert(function.name.id.clone(), function.clone());
            }
            Stmt::Assign(assign) => self.assigned.extend(
                assign
                    .targets
                    .iter()
                    .map(|target| (target.clone(), assign.value.as_ref().clone())),
            ),
            Stmt::AnnAssign(declared) => {
                if let Some(value) = &declared.value {
                    self.assigned
                        .push((declared.target.as_ref().clone(), value.as_ref().clone()));
                }
            }
            _ => {}
        }
        walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        self.shows_defaults |= matches!(expr, Expr::Attribute(attribute) if attribute.attr.as_str() == "ArgumentDefaultsHelpFormatter")
            || matches!(expr, Expr::Name(name) if name.id.as_str() == "ArgumentDefaultsHelpFormatter");
        ruff_python_ast::visitor::walk_expr(self, expr);
    }
}

impl Imports {
    /// The member of `argparse` that `expr` names.
    fn member<'a>(&'a self, expr: &'a Expr) -> Option<&'a str> {
        match expr {
            Expr::Name(name) => self.members.get(&name.id).map(Name::as_str),
            Expr::Attribute(attribute) => matches!(attribute.value.as_ref(), Expr::Name(module) if self.modules.contains(&module.id)).then(|| attribute.attr.as_str()),
            _ => None,
        }
    }

    /// Whether `annotation` is the class of a parser, a group or the commands.
    fn is_parser_class(&self, annotation: &Expr) -> bool {
        let class = match annotation {
            Expr::Subscript(generic) => generic.value.as_ref(),
            _ => annotation,
        };
        matches!(
            self.member(class),
            Some(
                "ArgumentParser"
                    | "_SubParsersAction"
                    | "_ArgumentGroup"
                    | "_MutuallyExclusiveGroup"
            )
        )
    }

    /// Whether `expr` holds a parser, a group of its arguments or its commands. Another
    /// object may have a method `error` or `add_argument` too.
    fn is_parser(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Name(name) => self.parsers.contains(&name.id),
            Expr::Attribute(attribute) => self.parser_attributes.contains(&attribute.attr.id),
            Expr::Call(call) if self.is_parser_class(&call.func) => true,
            Expr::Call(call) => match call.func.as_ref() {
                Expr::Name(name) => self.functions.get(&name.id).is_some_and(|function| {
                    function
                        .returns
                        .as_deref()
                        .is_some_and(|returned| self.is_parser_class(returned))
                }),
                Expr::Attribute(method) => {
                    matches!(
                        method.attr.as_str(),
                        "add_parser"
                            | "add_subparsers"
                            | "add_argument_group"
                            | "add_mutually_exclusive_group"
                    ) && self.is_parser(&method.value)
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// Finds what holds a parser: a parameter declared as one, and what is given one.
    fn find_parsers(&mut self) {
        let declared: Vec<Name> = self
            .functions
            .values()
            .flat_map(|function| function.parameters.iter())
            .filter(|param| {
                param
                    .annotation()
                    .is_some_and(|annotation| self.is_parser_class(annotation))
            })
            .map(|param| param.name().id.clone())
            .collect();
        self.parsers.extend(declared);
        // One may be given what another holds.
        loop {
            let known = self
                .parsers
                .len()
                .saturating_add(self.parser_attributes.len());
            for (target, value) in std::mem::take(&mut self.assigned) {
                match &target {
                    Expr::Name(name) if self.is_parser(&value) => {
                        self.parsers.insert(name.id.clone());
                    }
                    Expr::Attribute(attribute) if self.is_parser(&value) => {
                        self.parser_attributes.insert(attribute.attr.id.clone());
                    }
                    _ => self.assigned.push((target, value)),
                }
            }
            if self
                .parsers
                .len()
                .saturating_add(self.parser_attributes.len())
                == known
            {
                return;
            }
        }
    }
}

/// Gives every expression of a template the place of the call it stands for.
struct Place(TextRange);

impl Transformer for Place {
    fn visit_expr(&self, expr: &mut Expr) {
        ruff_python_ast::relocate::relocate_expr(expr, self.0);
    }
}

/// The keywords of `add_argument` that have a translation.
const ARGUMENT_OPTIONS: [&str; 11] = [
    "action", "nargs", "const", "default", "type", "choices", "required", "help", "metavar",
    "dest", "version",
];

/// The keyword for which a call of `add_argument` was left as the program writes it: one
/// with no translation, or one whose value must be written in the call.
pub(crate) fn refused_argument(call: &ExprCall) -> Option<&str> {
    let given = keywords(call)?;
    let is_constant = |value: &Expr, name: &str| match value {
        Expr::Name(constant) => constant.id.as_str() == name,
        Expr::Attribute(constant) => constant.attr.as_str() == name,
        _ => false,
    };
    let is_left = |name: &str, value: &Expr| match name {
        "action" => !value.is_string_literal_expr() && !is_constant(value, "BooleanOptionalAction"),
        "nargs" => {
            !value.is_string_literal_expr()
                && !value.is_number_literal_expr()
                && !value.is_none_literal_expr()
                && !is_constant(value, "REMAINDER")
        }
        "dest" => !value.is_string_literal_expr(),
        _ => !ARGUMENT_OPTIONS.contains(&name),
    };
    let written = call.arguments.keywords.iter();
    written
        .filter_map(|keyword| keyword.arg.as_ref())
        .map(ruff_python_ast::Identifier::as_str)
        .find(|name| given.get(name).is_some_and(|value| is_left(name, value)))
}

/// Puts expressions of the program where a template names them.
struct Fill<'a>(&'a [(&'static str, Expr)]);

impl Transformer for Fill<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        let given = match expr {
            Expr::Name(name) => self.0.iter().find(|(hole, _)| *hole == name.id.as_str()),
            _ => None,
        };
        match given {
            Some((_, value)) => *expr = value.clone(),
            None => transformer::walk_expr(self, expr),
        }
    }
}

/// The statements of `source` at `range`, with `values` for the names that stand for
/// them. Nothing when `source`, which this file writes, is no Python.
fn written(source: &str, range: TextRange, values: &[(&'static str, Expr)]) -> Vec<Stmt> {
    let Ok(parsed) = ruff_python_parser::parse_module(source) else {
        return Vec::new();
    };
    let mut body = parsed.into_syntax().body;
    for stmt in &mut body {
        Place(range).visit_stmt(stmt);
        Fill(values).visit_stmt(stmt);
    }
    body.into_iter().collect()
}

/// The one expression `source` is.
fn expression(source: &str, range: TextRange, values: &[(&'static str, Expr)]) -> Option<Expr> {
    match written(source, range, values).pop()? {
        Stmt::Expr(statement) => Some(*statement.value),
        _ => None,
    }
}

/// A Python text literal of `text`.
fn quoted(text: &str) -> String {
    let escaped: String = text
        .chars()
        .map(|letter| match letter {
            '\\' => "\\\\".to_owned(),
            '"' => "\\\"".to_owned(),
            '\n' => "\\n".to_owned(),
            '\r' => "\\r".to_owned(),
            other => other.to_string(),
        })
        .collect();
    format!("\"{escaped}\"")
}

/// A Python list of the texts `words`.
fn quoted_list<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let listed: Vec<_> = words.into_iter().map(quoted).collect();
    format!("[{}]", listed.join(", "))
}

/// The text `expr` is, when it is written.
fn text_of(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::StringLiteral(text) => Some(text.value.to_str()),
        _ => None,
    }
}

/// The type of a value written there: a text, a number, `True`.
fn written_type(value: &Expr) -> Option<&'static str> {
    Some(match value {
        Expr::StringLiteral(_) | Expr::FString(_) => "str",
        Expr::BooleanLiteral(_) => "bool",
        Expr::NumberLiteral(number) => match number.value {
            ruff_python_ast::Number::Int(_) => "int",
            ruff_python_ast::Number::Float(_) => "float",
            ruff_python_ast::Number::Complex { .. } => return None,
        },
        Expr::UnaryOp(signed) => return written_type(&signed.operand),
        _ => return None,
    })
}

/// How the words of an argument are read: `nargs`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    /// One word.
    One,
    /// `?`.
    AtMostOne,
    /// A list of them.
    List,
}

/// The keywords of a call, by name; `None` when one is spread (`**given`).
fn keywords(call: &ExprCall) -> Option<HashMap<&str, &Expr>> {
    call.arguments
        .keywords
        .iter()
        .map(|keyword| Some((keyword.arg.as_ref()?.as_str(), &keyword.value)))
        .collect()
}

/// Writes the record and the calls that fill it.
struct Writer<'a> {
    /// What the module calls the parts of `argparse`.
    imports: &'a Imports,
    /// The type of each attribute, in the order they are named first.
    fields: Vec<(String, Vec<Expr>)>,
    /// How many names this pass has made.
    made: usize,
    /// The name of the record.
    record: &'a str,
}

impl Writer<'_> {
    /// Rewrites the statements of `body` and the blocks in it.
    fn block(&mut self, body: &mut Suite) {
        for mut stmt in std::mem::take(body) {
            for block in crate::chained_assignment::blocks_of(&mut stmt) {
                self.block(block);
            }
            let mut before = Vec::new();
            if let Some(replaced) = self.statement(&stmt, &mut before) {
                stmt = replaced;
            }
            Calls(self.imports, self.record).visit_stmt(&mut stmt);
            body.extend(before);
            body.push(stmt);
        }
    }

    /// What stands for `stmt`, with the functions it needs in `before`.
    fn statement(&mut self, stmt: &Stmt, before: &mut Vec<Stmt>) -> Option<Stmt> {
        let (value, target) = match stmt {
            Stmt::Expr(statement) => (&statement.value, None),
            Stmt::Assign(assign) => (&assign.value, Some(assign)),
            _ => return None,
        };
        let Expr::Call(call) = value.as_ref() else {
            return None;
        };
        let Expr::Attribute(method) = call.func.as_ref() else {
            return None;
        };
        let owner = method.value.as_ref();
        if !self.imports.is_parser(owner) {
            return None;
        }
        let mut written = match method.attr.as_str() {
            "add_argument" if target.is_none() => self.argument(owner, call, before)?,
            "set_defaults" if target.is_none() => self.defaults(owner, call, before)?,
            "add_subparsers" => self.commands(owner, call, before)?,
            // Neither returns.
            "error" | "exit" if target.is_none() => {
                let text = if method.attr.as_str() == "error" {
                    "raise __smelt_parser.__smelt_error__"
                } else {
                    "raise __smelt_parser.__smelt_exit__"
                };
                let mut raised =
                    written(text, call.range(), &[("__smelt_parser", owner.clone())]).pop()?;
                if let Stmt::Raise(raise) = &mut raised
                    && let Some(function) = raise.exc.take()
                {
                    raise.exc = Some(Box::new(Expr::Call(ExprCall {
                        func: function,
                        ..call.clone()
                    })));
                }
                return Some(raised);
            }
            _ => return None,
        };
        let last = written.pop()?;
        before.append(&mut written);
        match (target, last) {
            (Some(assign), Stmt::Expr(answer)) => Some(Stmt::Assign(ruff_python_ast::StmtAssign {
                value: answer.value,
                ..assign.clone()
            })),
            (None, only) => Some(only),
            _ => None,
        }
    }

    /// A name no other has.
    fn name(&mut self, what: &str) -> String {
        self.made = self.made.saturating_add(1);
        format!("__smelt_{what}_{}", self.made)
    }

    /// Says that the attribute `name` holds a value of type `ty`.
    fn field(&mut self, name: &str, ty: Expr) {
        let Some((_, types)) = self.fields.iter_mut().find(|(known, _)| known == name) else {
            self.fields.push((name.to_owned(), vec![ty]));
            return;
        };
        let is_known = types.iter().any(|known| {
            ruff_python_ast::comparable::ComparableExpr::from(known)
                == ruff_python_ast::comparable::ComparableExpr::from(&ty)
        });
        if !is_known {
            types.push(ty);
        }
    }

    /// The type of what `convert`, the `type` of an argument, answers.
    fn converted_type(&self, convert: Option<&Expr>, range: TextRange) -> Option<Expr> {
        match convert {
            None => expression("str", range, &[]),
            Some(Expr::Name(name)) if self.imports.functions.contains_key(&name.id) => {
                let returns = self.imports.functions.get(&name.id)?.returns.as_deref();
                returns
                    .cloned()
                    .or_else(|| expression("object", range, &[]))
            }
            Some(class @ (Expr::Name(_) | Expr::Attribute(_))) => Some(class.clone()),
            Some(_) => expression("object", range, &[]),
        }
    }

    /// `name`, or a variable that holds `value` when naming it twice could run it twice.
    fn held(&mut self, what: &str, value: &Expr, before: &mut Vec<Stmt>) -> Option<Expr> {
        if value.is_literal_expr()
            || matches!(value, Expr::Name(_))
            || matches!(value, Expr::UnaryOp(signed) if signed.operand.is_literal_expr())
        {
            return Some(value.clone());
        }
        let name = self.name(what);
        before.extend(written(
            &format!("{name} = __smelt_value"),
            value.range(),
            &[("__smelt_value", value.clone())],
        ));
        expression(&name, value.range(), &[])
    }

    /// `parser.add_argument(...)`.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm for each action of `argparse`"
    )]
    fn argument(
        &mut self,
        owner: &Expr,
        call: &ExprCall,
        before: &mut Vec<Stmt>,
    ) -> Option<Vec<Stmt>> {
        let range = call.range();
        let given = keywords(call)?;
        if given.keys().any(|name| !ARGUMENT_OPTIONS.contains(name)) {
            return None;
        }
        let names = call
            .arguments
            .args
            .iter()
            .map(text_of)
            .collect::<Option<Vec<_>>>()?;
        let is_option = names.first().is_some_and(|name| name.starts_with('-'));
        let dest = match given.get("dest").copied() {
            Some(dest) => text_of(dest)?.to_owned(),
            None if is_option => names
                .iter()
                .find(|name| name.starts_with("--"))
                .or_else(|| names.first())?
                .trim_start_matches('-')
                .replace('-', "_"),
            None => (*names.first()?).to_owned(),
        };
        let action = match given.get("action").copied() {
            None => "store",
            Some(Expr::StringLiteral(action)) => action.value.to_str(),
            Some(class) if self.imports.member(class) == Some("BooleanOptionalAction") => "boolean",
            Some(_) => return None,
        };
        let is_suppressed = |value: &Expr| self.imports.member(value) == Some("SUPPRESS");
        let is_hidden = given.get("help").is_some_and(|help| is_suppressed(help));
        let none = || expression("None", range, &[]);
        let help = match given.get("help").copied() {
            Some(help) if !is_hidden => help.clone(),
            _ => none()?,
        };
        let flags = quoted_list(if is_option { names.clone() } else { Vec::new() });
        let parser = ("__smelt_parser", owner.clone());
        if matches!(action, "help" | "version") {
            let version = match given.get("version").copied() {
                Some(version) => version.clone(),
                None => none()?,
            };
            let source = format!(
                "__smelt_parser.__smelt_{action}__({flags}, __smelt_help{})",
                if action == "version" {
                    ", __smelt_version"
                } else {
                    ""
                }
            );
            return Some(written(
                &source,
                range,
                &[parser, ("__smelt_help", help), ("__smelt_version", version)],
            ));
        }
        let nargs = match given.get("nargs").copied() {
            None => None,
            Some(Expr::NoneLiteral(_)) => None,
            Some(Expr::StringLiteral(text)) => Some(text.value.to_str().to_owned()),
            Some(Expr::NumberLiteral(number)) => match &number.value {
                ruff_python_ast::Number::Int(count) => Some(count.as_u64()?.to_string()),
                _ => return None,
            },
            Some(rest) if self.imports.member(rest) == Some("REMAINDER") => Some("...".to_owned()),
            Some(_) => return None,
        };
        let takes = match nargs.as_deref() {
            None => Takes::One,
            Some("?") => Takes::AtMostOne,
            Some(_) => Takes::List,
        };
        let convert = given.get("type").copied().filter(|convert| {
            !matches!(convert, Expr::Name(name) if name.id.as_str() == "str")
                && !convert.is_none_literal_expr()
        });
        let choices = match given.get("choices").copied() {
            Some(choices) if !choices.is_none_literal_expr() => {
                Some(self.held("choices", choices, before)?)
            }
            _ => None,
        };
        let written_default = given.get("default").copied();
        let is_absent = written_default.is_some_and(is_suppressed);
        let default = written_default.filter(|_| !is_absent);
        let is_required = given.get("required").copied();
        let is_always_given = if is_option {
            is_required.is_some_and(
                |required| matches!(required, Expr::BooleanLiteral(literal) if literal.value),
            )
        } else {
            takes == Takes::One || nargs.as_deref() == Some("+")
        };

        // What the words become.
        let ty = self.converted_type(convert, range)?;
        let mut values: Vec<(&'static str, Expr)> = vec![("__smelt_type", ty)];
        values.extend(convert.map(|function| ("__smelt_convert", function.clone())));
        values.extend(choices.clone().map(|held| ("__smelt_choices", held)));
        let kind_name = match convert {
            Some(Expr::Name(name)) => name.id.to_string(),
            Some(Expr::Attribute(attribute)) => attribute.attr.to_string(),
            _ => "<lambda>".to_owned(),
        };
        let read = |word: &str, indent: &str, is_checked: bool| {
            let made = if convert.is_some() {
                format!(
                    "{indent}try:\n{indent}    value = __smelt_convert({word})\n{indent}except (TypeError, ValueError):\n{indent}    raise __smelt_argparse.ArgumentTypeError(f\"invalid {kind_name} value: {{{word}!r}}\")\n"
                )
            } else {
                format!("{indent}value = {word}\n")
            };
            let checked = if choices.is_some() && is_checked {
                let listed = "', '.join([f'{f\"{one}\"!r}' for one in __smelt_choices])";
                format!(
                    "{indent}if value not in __smelt_choices:\n{indent}    listed = {listed}\n{indent}    raise __smelt_argparse.ArgumentTypeError(f\"invalid choice: {{f'{{value}}'!r}} (choose from {{listed}})\")\n"
                )
            } else {
                String::new()
            };
            [made, checked].concat()
        };
        let read_all = format!(
            "    values: list[__smelt_type] = []\n    for word in words:\n{}        values.append(value)\n",
            read("word", "        ", nargs.as_deref() != Some("..."))
        );
        let constant = given.get("const").copied();
        let constant_value = match constant {
            Some(value) => self.held("const", value, before)?,
            None => none()?,
        };
        let from_constant = match constant {
            // A text goes through `type`, as a word does.
            Some(text) if text.is_string_literal_expr() && convert.is_some() => {
                read("__smelt_const", "        ", false)
            }
            _ => "        value = __smelt_const\n".to_owned(),
        };
        let value_of_words = match takes {
            Takes::One => format!("{}    given = value\n", read("words[0]", "    ", true)),
            Takes::AtMostOne if is_option => format!(
                "    if len(words) == 0:\n{}        given = value\n    else:\n{}        given = value\n",
                from_constant,
                read("words[0]", "        ", true)
            ),
            Takes::AtMostOne => format!("{}    given = value\n", read("words[0]", "    ", true)),
            Takes::List => format!("{read_all}    given = values\n"),
        };
        let field = format!("options.{dest}");
        let has_default_list = default.is_some_and(|value| !value.is_none_literal_expr());
        let added = |added: &str| {
            if has_default_list {
                format!("    {field} = [*{field}, {added}]\n")
            } else {
                format!(
                    "    held = {field}\n    {field} = [{added}] if held is None else [*held, {added}]\n"
                )
            }
        };
        let store = match action {
            "store" => value_of_words.replace("given = ", &format!("{field} = ")),
            "append" => format!("{value_of_words}{}", added("given")),
            "extend" => format!("{read_all}{}", added("*values")),
            "store_const" => format!("    {field} = __smelt_const\n"),
            "append_const" => added("__smelt_const"),
            "store_true" => format!("    {field} = True\n"),
            "store_false" => format!("    {field} = False\n"),
            "count" if has_default_list => format!("    {field} = {field} + 1\n"),
            "count" => {
                format!("    held = {field}\n    {field} = 1 if held is None else held + 1\n")
            }
            "boolean" => format!("    {field} = not flag.startswith(\"--no-\")\n"),
            _ => return None,
        };

        // The type of the attribute.
        let constant_type = |value: Option<&Expr>| value.map_or(Some("None"), written_type);
        let own = match action {
            "store" if takes == Takes::List => "list[__smelt_type]".to_owned(),
            "store" => "__smelt_type".to_owned(),
            "append" if takes == Takes::List => "list[list[__smelt_type]]".to_owned(),
            "append" | "extend" => "list[__smelt_type]".to_owned(),
            "store_const" => constant_type(constant).unwrap_or("object").to_owned(),
            "append_const" => format!("list[{}]", constant_type(constant).unwrap_or("object")),
            "store_true" | "store_false" | "boolean" => "bool".to_owned(),
            _ => "int".to_owned(),
        };
        self.field(&dest, expression(&own, range, &values)?);
        let is_switch = matches!(action, "store_true" | "store_false");
        let is_list = own.starts_with("list[");
        let gives_empty_list = !is_option && nargs.as_deref() == Some("*");
        let is_plain_none = default.is_none_or(Expr::is_none_literal_expr)
            && !is_absent
            && !is_switch
            && !is_always_given
            && !gives_empty_list;
        let has_none_constant =
            action == "store" && takes == Takes::AtMostOne && is_option && constant.is_none();
        if is_plain_none || has_none_constant {
            self.field(&dest, none()?);
        }
        let default_value = match default {
            Some(value) => Some(self.held("default", value, before)?),
            None => None,
        };
        if let Some(value) = default
            && !(value.is_string_literal_expr() && convert.is_some())
            && let Some(kind) = written_type(value)
            && !(kind == "str" && convert.is_none() && !is_list)
        {
            self.field(&dest, expression(kind, range, &[])?);
        }
        let unset = match (&default_value, action) {
            _ if is_absent => "    pass\n".to_owned(),
            (Some(Expr::StringLiteral(_)), _) if convert.is_some() => format!(
                "{}    {field} = value\n",
                read("__smelt_default", "    ", false)
            ),
            (Some(_), _) => format!("    {field} = __smelt_default\n"),
            (None, "store_true") => format!("    {field} = False\n"),
            (None, "store_false") => format!("    {field} = True\n"),
            (None, _) if gives_empty_list => format!("    {field} = []\n"),
            // An argument that must be given has no default to store.
            (None, _) if is_always_given => "    pass\n".to_owned(),
            (None, _) => format!("    {field} = None\n"),
        };
        let has_choice_list = choices.is_some();
        values.extend([
            parser,
            ("__smelt_help", help.clone()),
            ("__smelt_const", constant_value),
        ]);
        let switch_default = expression(
            if action == "store_false" {
                "True"
            } else {
                "False"
            },
            range,
            &[],
        )?;
        let shown_default =
            default_value.unwrap_or(if is_switch { switch_default } else { none()? });
        values.push(("__smelt_default", shown_default));
        values.push((
            "__smelt_required",
            match is_required {
                Some(required) => required.clone(),
                None => expression("False", range, &[])?,
            },
        ));
        let metavar = match given.get("metavar").copied() {
            None => "None".to_owned(),
            Some(Expr::Tuple(parts)) => {
                quoted_list(parts.iter().map(text_of).collect::<Option<Vec<_>>>()?)
            }
            Some(metavar) => {
                values.push(("__smelt_metavar", metavar.clone()));
                "[__smelt_metavar]".to_owned()
            }
        };
        // What the help may show of it: `%(default)s`, `%(type)s`.
        let is_shown = help.is_string_literal_expr()
            && text_of(&help).is_some_and(|text| !text.contains("%("))
            && !self.imports.shows_defaults;
        let shown = if is_shown || help.is_none_literal_expr() && !self.imports.shows_defaults {
            "[]".to_owned()
        } else {
            let of_type = if convert.is_some() {
                quoted(&kind_name)
            } else {
                "\"None\"".to_owned()
            };
            format!(
                "[f\"{{__smelt_default}}\", f\"{{__smelt_default!r}}\", {of_type}, f\"{{__smelt_const}}\"]"
            )
        };
        let (store_name, default_name) = (self.name("store"), self.name("unset"));
        let kind = match action {
            "store" => "store",
            "append" | "extend" => "add",
            "count" | "append_const" => "add flag",
            "boolean" => "boolean flag",
            _ => "flag",
        };
        let record = self.record;
        let source = format!(
            "def {store_name}(options: {record}, words: list[str], flag: str) -> None:\n{store}\ndef {default_name}(options: {record}) -> None:\n{unset}\n__smelt_parser.__smelt_argument__({flags}, {}, {}, {metavar}, {}, __smelt_help, {}, __smelt_required, \"{kind}\", {shown}, {store_name}, {default_name})\n",
            quoted(&dest),
            quoted(nargs.as_deref().unwrap_or("")),
            if has_choice_list {
                "[f\"{one}\" for one in __smelt_choices]"
            } else {
                "None"
            },
            if is_hidden { "True" } else { "False" },
        );
        Some(written(&source, range, &values))
    }

    /// `parser.set_defaults(name=value)`.
    fn defaults(
        &mut self,
        owner: &Expr,
        call: &ExprCall,
        before: &mut Vec<Stmt>,
    ) -> Option<Vec<Stmt>> {
        let range = call.range();
        let mut statements = Vec::new();
        if !call.arguments.args.is_empty() {
            return None;
        }
        for (dest, value) in call
            .arguments
            .keywords
            .iter()
            .map(|keyword| Some((keyword.arg.as_ref()?, &keyword.value)))
            .collect::<Option<Vec<_>>>()?
        {
            let ty = match value {
                Expr::Name(name) if self.imports.functions.contains_key(&name.id) => {
                    self.function_type(&name.id, range)?
                }
                _ => expression(
                    written_type(value).unwrap_or_else(|| {
                        if value.is_none_literal_expr() {
                            "None"
                        } else {
                            "object"
                        }
                    }),
                    range,
                    &[],
                )?,
            };
            self.field(dest.as_str(), ty);
            let held = self.held("default", value, before)?;
            let name = self.name("unset");
            let record = self.record;
            let source = format!(
                "def {name}(options: {record}) -> None:\n    options.{dest} = __smelt_default\n__smelt_parser.__smelt_default__({}, {name})\n",
                quoted(dest.as_str())
            );
            statements.extend(written(
                &source,
                range,
                &[("__smelt_parser", owner.clone()), ("__smelt_default", held)],
            ));
        }
        Some(statements)
    }

    /// The type of the function `name`, as its annotations say.
    fn function_type(&self, name: &Name, range: TextRange) -> Option<Expr> {
        let function = self.imports.functions.get(name)?;
        let annotated = |annotation: Option<&Expr>| {
            annotation.map_or_else(
                || expression("object", range, &[]),
                |written| Some(written.clone()),
            )
        };
        let params = function
            .parameters
            .iter_non_variadic_params()
            .map(|param| annotated(param.annotation()))
            .collect::<Option<Vec<_>>>()?;
        let mut ty = expression(
            "__smelt_callable[[], __smelt_returns]",
            range,
            &[("__smelt_returns", annotated(function.returns.as_deref())?)],
        )?;
        if let Expr::Subscript(callable) = &mut ty
            && let Expr::Tuple(shape) = callable.slice.as_mut()
            && let Some(Expr::List(taken)) = shape.elts.first_mut()
        {
            taken.elts = params.into_iter().collect();
        }
        Some(ty)
    }

    /// `parser.add_subparsers(...)`.
    fn commands(
        &mut self,
        owner: &Expr,
        call: &ExprCall,
        _before: &mut Vec<Stmt>,
    ) -> Option<Vec<Stmt>> {
        const KNOWN: [&str; 7] = [
            "dest",
            "required",
            "help",
            "title",
            "description",
            "metavar",
            "prog",
        ];
        let range = call.range();
        let given = keywords(call)?;
        if !call.arguments.args.is_empty() || given.keys().any(|name| !KNOWN.contains(name)) {
            return None;
        }
        let or_none = |name: &str| {
            given.get(name).map_or_else(
                || expression("None", range, &[]),
                |value| Some((*value).clone()),
            )
        };
        let required = given.get("required").map_or_else(
            || expression("False", range, &[]),
            |value| Some((*value).clone()),
        )?;
        let is_required = matches!(&required, Expr::BooleanLiteral(literal) if literal.value);
        let dest = match given.get("dest").copied() {
            Some(dest) => Some(text_of(dest)?.to_owned()),
            None => None,
        };
        let (store_name, default_name) = (self.name("store"), self.name("unset"));
        let (store, unset) = match &dest {
            Some(name) => {
                self.field(name, expression("str", range, &[])?);
                if !is_required {
                    self.field(name, expression("None", range, &[])?);
                }
                (
                    format!("options.{name} = words[0]"),
                    if is_required {
                        "pass".to_owned()
                    } else {
                        format!("options.{name} = None")
                    },
                )
            }
            None => ("pass".to_owned(), "pass".to_owned()),
        };
        let record = self.record;
        let source = format!(
            "def {store_name}(options: {record}, words: list[str], flag: str) -> None:\n    {store}\ndef {default_name}(options: {record}) -> None:\n    {unset}\n__smelt_parser.__smelt_commands__({}, __smelt_required, __smelt_help, __smelt_title, __smelt_description, __smelt_metavar, __smelt_prog, {store_name}, {default_name})\n",
            dest.as_deref().map_or_else(|| "None".to_owned(), quoted),
        );
        let values = [
            ("__smelt_parser", owner.clone()),
            ("__smelt_required", required),
            ("__smelt_help", or_none("help")?),
            ("__smelt_title", or_none("title")?),
            ("__smelt_description", or_none("description")?),
            ("__smelt_metavar", or_none("metavar")?),
            ("__smelt_prog", or_none("prog")?),
        ];
        Some(written(&source, range, &values))
    }
}

/// Rewrites what only changes in its place: the calls that parse, the class of the help,
/// and the type of the options.
struct Calls<'a>(&'a Imports, &'a str);

impl Transformer for Calls<'_> {
    fn visit_expr(&self, expr: &mut Expr) {
        transformer::walk_expr(self, expr);
        let range = expr.range();
        if self.0.member(expr) == Some("Namespace") {
            if let Some(record) = expression(self.1, range, &[]) {
                *expr = record;
            }
            return;
        }
        let Expr::Call(call) = expr else { return };
        for keyword in &mut call.arguments.keywords {
            let is_format = keyword
                .arg
                .as_ref()
                .is_some_and(|name| name.as_str() == "formatter_class");
            if is_format
                && let Some(class) = self.0.member(&keyword.value)
                && let Some(text) = expression(&quoted(class), keyword.value.range(), &[])
            {
                keyword.value = text;
            }
        }
        let Expr::Attribute(method) = call.func.as_ref() else {
            return;
        };
        if !self.0.is_parser(&method.value) {
            return;
        }
        let parse = match method.attr.as_str() {
            "parse_args" => "__smelt_parse__",
            "parse_known_args" => "__smelt_parse_known__",
            _ => return,
        };
        let words = match (&*call.arguments.args, &*call.arguments.keywords) {
            ([], []) => None,
            ([words], []) => Some(words.clone()),
            ([], [keyword])
                if keyword
                    .arg
                    .as_ref()
                    .is_some_and(|name| name.as_str() == "args") =>
            {
                Some(keyword.value.clone())
            }
            _ => return,
        };
        let Some(words) = words.or_else(|| expression("None", range, &[])) else {
            return;
        };
        let record = self.1;
        let source = format!("__smelt_parser.{parse}(__smelt_words, {record}())");
        if let Some(parsed) = expression(
            &source,
            range,
            &[
                ("__smelt_parser", method.value.as_ref().clone()),
                ("__smelt_words", words),
            ],
        ) {
            *expr = parsed;
        }
    }
}

/// Write the record of the module's options and the code that fills it.
pub(crate) fn declare(body: &mut Suite, record_name: &str) {
    let mut imports = Imports::default();
    imports.visit_body(body);
    imports.find_parsers();
    if imports.modules.is_empty() && imports.members.is_empty() {
        return;
    }
    let mut writer = Writer {
        imports: &imports,
        fields: Vec::new(),
        made: 0,
        record: record_name,
    };
    writer.block(body);
    let mut record = format!("import argparse as __smelt_argparse\nclass {record_name}:\n");
    if writer.fields.is_empty() {
        record.push_str("    pass\n");
    }
    for (name, types) in &writer.fields {
        record.extend([
            "    ",
            name,
            ": ",
            &vec!["None"; types.len()].join(" | "),
            "\n",
        ]);
    }
    let start = body
        .iter()
        .position(|stmt| !is_opening(stmt))
        .unwrap_or(body.len());
    let range = body.get(start).map_or_else(TextRange::default, |stmt| {
        TextRange::empty(stmt.range().start())
    });
    let mut declared = written(&record, range, &[]);
    if let Some(Stmt::ClassDef(class)) = declared.last_mut() {
        for (field, (_, types)) in class.body.iter_mut().zip(writer.fields) {
            if let Stmt::AnnAssign(declaration) = field {
                put_types(&mut declaration.annotation, &mut types.into_iter().rev());
                Calls(&imports, record_name).visit_expr(&mut declaration.annotation);
            }
        }
    }
    body.splice(start..start, declared);
}

/// The name of the record that [`declare`] put in the module `body`.
pub(crate) fn record_of(body: &[Stmt]) -> Option<String> {
    body.iter().find_map(|stmt| match stmt {
        Stmt::ClassDef(class) if class.name.starts_with(RECORD) => Some(class.name.to_string()),
        _ => None,
    })
}

/// Puts `types` for the operands of the union `slot`, the last first.
fn put_types(slot: &mut Expr, types: &mut impl Iterator<Item = Expr>) {
    if let Expr::BinOp(union) = slot {
        if let Some(ty) = types.next() {
            *union.right = ty;
        }
        put_types(&mut union.left, types);
    } else if let Some(ty) = types.next() {
        *slot = ty;
    }
}

/// Whether `stmt` may stand before the record: the text of the module and its imports.
fn is_opening(stmt: &Stmt) -> bool {
    matches!(stmt, Stmt::Import(_) | Stmt::ImportFrom(_))
        || matches!(stmt, Stmt::Expr(text) if text.value.is_string_literal_expr())
}
