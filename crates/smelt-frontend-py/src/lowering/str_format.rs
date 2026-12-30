// `str.format` on a string literal: `"{} {:>5} {name!r}".format(a, b, name=c)`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// The format string is a literal, so its replacement fields are parsed here,
// with `str.format`'s grammar: `{{` / `}}` are literal braces, and a field is
// `{[name][!conversion][:spec]}` where `name` is empty (the next positional
// argument), a decimal index, or a keyword argument's name. Each field's text
// is what an f-string interpolation with the same conversion and spec writes
// (`interpolation_text`), and the pieces fold like an f-string's.
//
// Python evaluates every argument once, in source order, before formatting,
// whether a field names it zero or several times; so each argument is bound
// to a temporary in a block whose tail is the formatted text. How many a
// `*xs` or `**names` passes is known when the call runs: a field reads the
// list or the dictionary, and raises what `CPython` does when it has no such
// item.
//
// Refused, with a diagnostic: a non-literal format string, a field naming an
// attribute or an item (`{0.x}`, `{0[1]}`), a nested field in a spec
// (`{:{w}}`), and format strings `CPython` itself rejects at run time
// (mixed automatic and manual numbering, an index past the arguments, an
// unknown keyword, an unmatched brace).

/// One literal-text or lowered piece of a formatted string.
enum TextSegment {
    /// Literal text.
    Literal(String),
    /// A lowered `str` expression.
    Expr(smelt_hir::ExprId),
}

/// Which argument a replacement field names.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FormatArgRef {
    /// A positional argument, by index.
    Positional(usize),
    /// A keyword argument, by name.
    Keyword(String),
}

/// One piece of a parsed format string.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FormatPiece {
    /// Literal text, braces unescaped.
    Text(String),
    /// A replacement field.
    Field {
        /// The argument it formats.
        arg: FormatArgRef,
        /// Its conversion (`!r`, `!s`, `!a`), if any.
        conversion: ruff_python_ast::ConversionFlag,
        /// Its format spec, if not empty.
        spec: Option<String>,
    },
}

/// Parse a `str.format` format string into pieces, or the reason it is
/// refused.
fn parse_format_string(text: &str) -> Result<Vec<FormatPiece>, String> {
    let mut pieces = Vec::new();
    let mut literal = String::new();
    let mut chars = text.chars().peekable();
    let mut next_auto = 0_usize;
    let mut numbering: Option<bool> = None; // Some(true) = automatic
    while let Some(ch) = chars.next() {
        match ch {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                literal.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                literal.push('}');
            }
            '}' => return Err("single '}' encountered in format string".to_owned()),
            '{' => {
                let mut field = String::new();
                let mut closed = false;
                for inner in chars.by_ref() {
                    match inner {
                        '}' => {
                            closed = true;
                            break;
                        }
                        '{' => return Err("a nested replacement field in a format spec is not supported".to_owned()),
                        other => field.push(other),
                    }
                }
                if !closed {
                    return Err("single '{' encountered in format string".to_owned());
                }
                let (head, spec) = field.split_once(':').map_or((field.as_str(), None), |(head, spec)| (head, Some(spec)));
                let (name, conversion) = match head.split_once('!') {
                    None => (head, ruff_python_ast::ConversionFlag::None),
                    Some((name, "r")) => (name, ruff_python_ast::ConversionFlag::Repr),
                    Some((name, "s")) => (name, ruff_python_ast::ConversionFlag::Str),
                    Some((name, "a")) => (name, ruff_python_ast::ConversionFlag::Ascii),
                    Some(_) => return Err("unknown conversion specifier in format string".to_owned()),
                };
                if name.contains(['.', '[']) {
                    return Err("a format field naming an attribute or an item is not supported".to_owned());
                }
                let arg = if name.is_empty() {
                    if numbering == Some(false) {
                        return Err("cannot switch from manual field specification to automatic field numbering".to_owned());
                    }
                    numbering = Some(true);
                    let index = next_auto;
                    next_auto = next_auto.saturating_add(1);
                    FormatArgRef::Positional(index)
                } else if let Ok(index) = name.parse::<usize>() {
                    if numbering == Some(true) {
                        return Err("cannot switch from automatic field numbering to manual field specification".to_owned());
                    }
                    numbering = Some(false);
                    FormatArgRef::Positional(index)
                } else {
                    FormatArgRef::Keyword(name.to_owned())
                };
                if !literal.is_empty() {
                    pieces.push(FormatPiece::Text(std::mem::take(&mut literal)));
                }
                pieces.push(FormatPiece::Field {
                    arg,
                    conversion,
                    spec: spec.filter(|written| !written.is_empty()).map(str::to_owned),
                });
            }
            other => literal.push(other),
        }
    }
    if !literal.is_empty() {
        pieces.push(FormatPiece::Text(literal));
    }
    Ok(pieces)
}

/// The arguments of a `str.format` call, each held in a local.
#[derive(Default)]
struct FormatArguments {
    /// The names that read the positional ones before any `*xs`.
    positional: Vec<String>,
    /// The name of the list of the others, when there is a `*xs`.
    items: Option<String>,
    /// The name that reads each keyword.
    keywords: HashMap<String, String>,
    /// The names of the dictionaries passed as `**extra`.
    unpacked: Vec<String>,
}

impl FormatArguments {
    /// The Python expression that reads what the field `field` names.
    fn source(&self, field: &FormatArgRef) -> Result<String, String> {
        match field {
            FormatArgRef::Positional(index) => match (self.positional.get(*index), &self.items) {
                (Some(held), _) => Ok(held.clone()),
                (None, Some(items)) => Ok(format!("{items}[{}]", index.saturating_sub(self.positional.len()))),
                (None, None) => Err(format!("replacement index {index} out of range for positional args tuple")),
            },
            FormatArgRef::Keyword(name) => {
                if let Some(held) = self.keywords.get(name) {
                    return Ok(held.clone());
                }
                let (last, others) = self.unpacked.split_last().ok_or_else(|| format!("format field `{name}` names no keyword argument"))?;
                let mut reads = Vec::new();
                for dict in others {
                    reads.push(format!("{dict}[{name:?}] if {name:?} in {dict}"));
                }
                reads.push(format!("{last}[{name:?}]"));
                Ok(format!("({})", reads.join(" else ")))
            }
        }
    }
}

impl ModuleBuilder<'_> {
    /// Evaluate the arguments of `call`, a `str.format`, in `block`, and check
    /// there that a `*xs` has the items `fields` ask for.
    fn format_arguments<'field>(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        fields: impl Iterator<Item = &'field FormatArgRef>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<FormatArguments, SmeltError> {
        let (args, range, span) = (&call.arguments.args, call.range(), self.span(call.range()));
        let mut bound = FormatArguments::default();
        let start = args.iter().position(Expr::is_starred_expr).unwrap_or(args.len());
        for arg in args.iter().take(start) {
            let value = self.expression(arg, body)?;
            bound.positional.push(self.held_argument(value, body, block));
        }
        let rest = args.get(start..).unwrap_or_default();
        if !rest.is_empty() {
            let list = self.expression(&Self::list_display(rest.to_vec(), range), body)?;
            bound.items = Some(self.held_argument(list, body, block));
        }
        let string = self.intern_type(Type::PyStr);
        let strings = self.intern_type(Type::List(string));
        let may_repeat = call.arguments.keywords.len() > 1 && call.arguments.keywords.iter().any(|keyword| keyword.arg.is_none());
        let mut passed = PassedNames::default();
        for keyword in &call.arguments.keywords {
            let given = self.expression(&keyword.value, body)?;
            let value = if keyword.arg.is_none() { self.plain_dict(given, body)? } else { given };
            let ty = Self::expr_ty(body, value);
            let held = self.held_argument(value, body, block);
            let added = if let Some(name) = &keyword.arg {
                bound.keywords.insert(name.to_string(), held);
                let text = self.string_literal_expr(name.as_str(), keyword.range, body);
                body.push_expr(HirExpr { kind: ExprKind::ListLit(vec![text]), ty: strings, span })
            } else {
                if !matches!(self.ctx.krate.types.get(ty), Some(Type::Dict(key, _)) if *key == string) {
                    return Err(SmeltError::unsupported(self.span(keyword.range), "the argument after `**` must be a dictionary with string keys"));
                }
                let names = self.argument_expression(&format!("list({held})"), range, body)?;
                bound.unpacked.push(held);
                names
            };
            if may_repeat {
                self.pass_names(&mut passed, added, "str.format", body, block);
            }
        }
        if let Some(items) = &bound.items {
            for field in fields {
                if let FormatArgRef::Positional(index) = field
                    && let Some(at) = index.checked_sub(bound.positional.len())
                {
                    let check = format!("if len({items}) <= {at}:\n    raise IndexError(\"Replacement index {index} out of range for positional args tuple\")");
                    let checked = self.synthesized_stmt(&check, range)?;
                    self.with_builtins(|this| this.statement_in_block(&checked, body, block))?;
                }
            }
        }
        Ok(bound)
    }

    /// Lower `"<literal>".format(args)` (see the file header), or `None`
    /// when `call` is not a `format` call on a string literal.
    fn str_format_call_expression(
        &mut self,
        call: &ruff_python_ast::ExprCall,
        body: &mut Body,
    ) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Expr::Attribute(attr) = call.func.as_ref() else {
            return Ok(None);
        };
        if attr.attr.as_str() != "format" {
            return Ok(None);
        }
        let Expr::StringLiteral(format_literal) = attr.value.as_ref() else {
            return Ok(None);
        };
        let span = self.span(call.range());
        let pieces = parse_format_string(format_literal.value.to_str())
            .map_err(|reason| SmeltError::unsupported(self.span(format_literal.range), reason))?;
        let spread = self.spread_tuples(call, body);
        let displayed = Self::spread_displays(spread.as_ref().unwrap_or(call));
        let given = displayed.as_ref().or(spread.as_ref()).unwrap_or(call);

        // Every argument once, in source order, into a temporary.
        let block = body.push_block(span);
        let fields = pieces.iter().filter_map(|piece| match piece {
            FormatPiece::Field { arg, .. } => Some(arg),
            FormatPiece::Text(_) => None,
        });
        let bound = self.format_arguments(given, fields, body, block)?;

        let mut segments = Vec::new();
        for piece in &pieces {
            match piece {
                FormatPiece::Text(text) => segments.push(TextSegment::Literal(text.clone())),
                FormatPiece::Field { arg, conversion, spec } => {
                    let source = bound.source(arg).map_err(|reason| SmeltError::unsupported(span, reason))?;
                    let read = self.argument_expression(&source, call.range(), body)?;
                    let text = self.interpolation_text(read, *conversion, spec.clone(), span, body)?;
                    segments.push(TextSegment::Expr(text));
                }
            }
        }
        let text = self.fold_text_segments(segments, span, body);
        let block_index = usize::try_from(block.0).map_err(|error| SmeltError::unsupported(span, error.to_string()))?;
        body.blocks[block_index].tail = Some(text);
        let ty = self.intern_type(Type::PyStr);
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Block(block), ty, span })))
    }
}

#[cfg(test)]
mod str_format_parse_tests {
    use super::{FormatArgRef, FormatPiece, parse_format_string};
    use ruff_python_ast::ConversionFlag;

    #[test]
    #[expect(clippy::literal_string_with_formatting_args, reason = "the literal is a Python format string under test")]
    fn fields_escapes_and_specs_parse_as_str_format_reads_them() -> Result<(), String> {
        let pieces = parse_format_string("{{x}} {} {:>5} {name!r:^7}|")?;
        let field = |arg, conversion, spec: Option<&str>| FormatPiece::Field { arg, conversion, spec: spec.map(str::to_owned) };
        let expected = vec![
                FormatPiece::Text("{x} ".to_owned()),
                field(FormatArgRef::Positional(0), ConversionFlag::None, None),
                FormatPiece::Text(" ".to_owned()),
                field(FormatArgRef::Positional(1), ConversionFlag::None, Some(">5")),
                FormatPiece::Text(" ".to_owned()),
                field(FormatArgRef::Keyword("name".to_owned()), ConversionFlag::Repr, Some("^7")),
                FormatPiece::Text("|".to_owned()),
        ];
        if pieces == expected { Ok(()) } else { Err(format!("{pieces:?}")) }
    }

    #[test]
    fn format_strings_cpython_rejects_are_refused() -> Result<(), String> {
        for text in ["{} {0}", "{0} {}", "a } b", "{0", "{0.x}", "{0[1]}", "{:{w}}", "{!q}"] {
            if parse_format_string(text).is_ok() {
                return Err(format!("`{text}` parsed"));
            }
        }
        Ok(())
    }
}
