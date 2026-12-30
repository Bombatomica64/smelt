// The regular expressions a program writes: what the compiler knows of one, and
// how a function of `re` gets the pattern it is given.
// Included into lowering.rs via include!, so this file uses plain comments.

/// The value of `flags` where the program writes it: `re.I | re.M`.
fn written_flags(builder: &ModuleBuilder<'_>, flags: &Expr) -> Option<u32> {
    match flags {
        Expr::NumberLiteral(number) => match &number.value {
            Number::Int(value) => value.as_i64().and_then(|bits| u32::try_from(bits).ok()),
            _ => None,
        },
        Expr::BinOp(either) if either.op == Operator::BitOr => Some(written_flags(builder, &either.left)? | written_flags(builder, &either.right)?),
        _ => match smelt_stdlib::py_library_constant(&builder.qualified_reference(flags)?)? {
            smelt_stdlib::PyLibraryConstant::Int(value) => u32::try_from(value).ok(),
            smelt_stdlib::PyLibraryConstant::Str(_) => None,
        },
    }
}

/// The values given to each name of one function or module, for the names whose
/// every store is a value written there.
type NamedValues = HashMap<String, Vec<Expr>>;

impl ModuleBuilder<'_> {
    /// The values `stmts` give to the names they alone bind. A name a loop
    /// binds has the iterable, whose items it takes.
    fn named_values(params: &[&str], stmts: &[Stmt]) -> NamedValues {
        /// Collects the values given to names.
        #[derive(Default)]
        struct Values<'a> {
            /// The values of each name.
            given: HashMap<&'a str, Vec<&'a Expr>>,
            /// How many of them a comprehension gives, whose stores are its own.
            comprehended: HashMap<&'a str, usize>,
            /// The names a lambda takes as parameters.
            taken: HashSet<&'a str>,
        }
        impl<'a> Values<'a> {
            /// `target` is given `value`.
            fn give(&mut self, target: &'a Expr, value: &'a Expr) {
                if let Expr::Name(name) = target {
                    self.given.entry(name.id.as_str()).or_default().push(value);
                }
            }
        }
        impl<'a> ruff_python_ast::visitor::Visitor<'a> for Values<'a> {
            fn visit_stmt(&mut self, stmt: &'a Stmt) {
                match stmt {
                    Stmt::FunctionDef(_) | Stmt::ClassDef(_) => return,
                    Stmt::Assign(assign) => assign.targets.iter().for_each(|target| self.give(target, &assign.value)),
                    Stmt::AnnAssign(assign) => assign.value.iter().for_each(|value| self.give(&assign.target, value)),
                    Stmt::For(walk) => self.give(&walk.target, &walk.iter),
                    _ => {}
                }
                ruff_python_ast::visitor::walk_stmt(self, stmt);
            }
            fn visit_expr(&mut self, expr: &'a Expr) {
                match expr {
                    Expr::Named(named) => self.give(&named.target, &named.value),
                    Expr::Lambda(lambda) => self.taken.extend(lambda.parameters.iter().flat_map(|parameters| parameters.iter()).map(|parameter| parameter.name().as_str())),
                    _ => {}
                }
                ruff_python_ast::visitor::walk_expr(self, expr);
            }
            fn visit_comprehension(&mut self, comprehension: &'a ruff_python_ast::Comprehension) {
                if let Expr::Name(name) = &comprehension.target {
                    let count = self.comprehended.entry(name.id.as_str()).or_default();
                    *count = count.saturating_add(1);
                }
                self.give(&comprehension.target, &comprehension.iter);
                ruff_python_ast::visitor::walk_comprehension(self, comprehension);
            }
        }
        let mut values = Values::default();
        for stmt in stmts {
            ruff_python_ast::visitor::Visitor::visit_stmt(&mut values, stmt);
        }
        let own = Self::own_name_stores(stmts).0;
        let declared = Self::name_stores(stmts).1;
        let is_known = |name: &str, given: usize| {
            let stores = own.get(name).copied().unwrap_or(0).saturating_add(values.comprehended.get(name).copied().unwrap_or(0));
            given == stores && !declared.contains(name) && !values.taken.contains(name) && !params.contains(&name)
        };
        values.given.iter().filter(|(name, given)| is_known(name, given.len())).map(|(name, given)| ((*name).to_owned(), given.iter().map(|value| (*value).clone()).collect())).collect()
    }

    /// The groups of the pattern `expr` is, when the program writes it: a text,
    /// a call of `re.compile`, or a module's name for one. `flags` are those of
    /// the call that takes a text.
    fn pattern_groups(&self, expr: &Expr, flags: Option<&Expr>) -> Result<Option<PatternGroups>, SmeltError> {
        match expr {
            Expr::StringLiteral(text) => {
                let Some(bits) = flags.map_or(Some(0), |given| written_flags(self, given)) else { return Ok(None) };
                smelt_runtime::python_pattern::read(text.value.to_str(), bits)
                    .map_err(|reason| SmeltError::unsupported(self.span(text.range), format!("this regular expression is not supported: Smelt's engine cannot run {reason}")))
            }
            // A name bound once, or the module's: what another store gives it
            // could be another pattern.
            Expr::Name(name) => match self.values_of_name(name.id.as_str()) {
                [value @ Expr::Call(_)] => self.pattern_groups(value, None),
                _ => Ok(None),
            },
            Expr::Call(call) if self.library_function_name(&call.func).as_deref() == Some("re.compile") => {
                let compiled = call.arguments.find_argument_value("pattern", 0);
                compiled.map_or(Ok(None), |pattern| self.pattern_groups(pattern, call.arguments.find_argument_value("flags", 1)))
            }
            _ => Ok(None),
        }
    }

    /// The values given to a name, none when some of them are not known.
    fn values_of_name(&self, name: &str) -> &[Expr] {
        let is_local = self.scope.locals.contains_key(name);
        let values = if is_local { &self.scope.named_values } else { &self.module_named_values };
        values.get(name).map_or(&[], Vec::as_slice)
    }

    /// The groups of the pattern every match `expr` can be is one of. A group
    /// takes part in each when it does in those of all patterns.
    fn match_groups(&self, expr: &Expr) -> Option<PatternGroups> {
        match expr {
            Expr::Name(name) => {
                let mut values = self.values_of_name(name.id.as_str()).iter().filter(|value| !value.is_none_literal_expr());
                let first = self.match_groups(values.next()?)?;
                values.try_fold(first, |known, value| {
                    let other = self.match_groups(value)?;
                    (known.names == other.names).then(|| PatternGroups { always: known.always.iter().zip(&other.always).map(|(one, two)| *one && *two).collect(), names: known.names })
                })
            }
            Expr::Named(named) => self.match_groups(&named.value),
            Expr::Call(call) => {
                let rows = self.pattern_rows(call)?;
                let answers = |member: &str| matches!(member, "search" | "match" | "fullmatch" | "finditer");
                rows.first().filter(|row| answers(row.row().member()))?;
                self.call_pattern_groups(&rows, call).ok().flatten()
            }
            _ => None,
        }
    }

    /// The rows of the function of `re`, or method of a known pattern, `call`
    /// calls.
    fn pattern_rows(&self, call: &ruff_python_ast::ExprCall) -> Option<Vec<smelt_hir::PyLibraryFunction>> {
        if let Some(name) = self.library_function_name(&call.func) {
            return name.starts_with("re.").then(|| smelt_stdlib::py_library_functions(&name).collect());
        }
        let Expr::Attribute(method) = call.func.as_ref() else { return None };
        self.pattern_groups(&method.value, None).ok().flatten()?;
        Some(Self::library_members(smelt_stdlib::PyLibraryClass::Pattern.row(), method.attr.as_str()).collect())
    }

    /// The groups a call of one of `functions` is about: those of the pattern
    /// it runs, or of the match it asks.
    fn call_pattern_groups(&self, functions: &[smelt_hir::PyLibraryFunction], call: &ruff_python_ast::ExprCall) -> Result<Option<PatternGroups>, SmeltError> {
        let Some(row) = functions.first().map(|function| function.row()) else { return Ok(None) };
        let receiver = match call.func.as_ref() {
            Expr::Attribute(method) => Some(method.value.as_ref()),
            _ => None,
        };
        if row.name.starts_with("re.Match.") {
            return Ok(receiver.and_then(|found| self.match_groups(found)));
        }
        if row.name.starts_with("re.Pattern.") {
            return receiver.map_or(Ok(None), |pattern| self.pattern_groups(pattern, None));
        }
        // The rows of one function take the pattern and its flags at the same places.
        let takes_pattern = |signature: &&str| signature.contains("CompiledPattern");
        let Some(declared) = functions.iter().map(|function| function.row().signature).find(takes_pattern).and_then(library_declaration) else { return Ok(None) };
        let flags_at = declared.parameters.iter_non_variadic_params().position(|parameter| parameter.name() == "flags");
        let (pattern, flags) = (call.arguments.find_argument_value("pattern", 0), call.arguments.find_argument_value("flags", flags_at.unwrap_or(usize::MAX)));
        pattern.map_or(Ok(None), |given| self.pattern_groups(given, flags))
    }

    /// Whether the group `argument` names takes part in every match.
    fn is_group_taken(pattern: Option<&PatternGroups>, argument: &Expr) -> bool {
        let Some(groups) = pattern else { return false };
        let at = match argument {
            Expr::NumberLiteral(number) => match &number.value {
                Number::Int(value) => value.as_i64().and_then(|number| usize::try_from(number).ok()).and_then(|number| number.checked_sub(1)),
                _ => None,
            },
            Expr::StringLiteral(name) => groups.names.iter().position(|known| known.as_deref() == Some(name.value.to_str())),
            _ => None,
        };
        at.and_then(|place| groups.always.get(place)).copied().unwrap_or(false)
    }

    /// What `re.findall` lists for a pattern of so many groups, as an
    /// annotation. A pattern only the run knows gives texts or tuples.
    fn group_texts(groups: Option<&PatternGroups>) -> String {
        // As many as the runtime has tuples of texts for.
        const MOST: usize = 8;
        match groups.map(|known| known.names.len()) {
            Some(0 | 1) => "str".to_owned(),
            Some(count) if count <= MOST => format!("tuple[{}]", vec!["str"; count].join(", ")),
            _ => "object".to_owned(),
        }
    }

    /// `value`, a text or a pattern, as the pattern a function of `re` runs.
    fn compiled_pattern(&mut self, value: smelt_hir::ExprId, flags: Option<&Expr>, span: Span, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let ty = Self::expr_ty(body, value);
        if matches!(self.ctx.krate.types.get(ty), Some(Type::Union(_))) {
            return self.union_member_dispatch(value, span, body, |this, member, inner| this.compiled_pattern(member, flags, span, inner));
        }
        let is_pattern = self.library_class_of(ty).is_some_and(|class| class.class == smelt_stdlib::PyLibraryClass::Pattern);
        let is_written_zero = flags.is_none_or(|given| written_flags(self, given) == Some(0));
        if is_pattern && is_written_zero {
            return Ok(value);
        }
        let Some(function) = smelt_stdlib::py_library_functions("re.compile").nth(usize::from(is_pattern)) else {
            return Err(SmeltError::unsupported(span, "internal error: `re.compile` has a row for a text and one for a pattern"));
        };
        let text = self.intern_type(Type::PyStr);
        let Some(pattern) = (if is_pattern { Some(value) } else { self.read_at_type(value, text, body)? }) else {
            return Err(SmeltError::unsupported(span, "a regular expression must be a `str` or an `re.Pattern`"));
        };
        let int = self.intern_type(Type::PyInt);
        let bits = match flags {
            Some(written) => {
                let given = self.expression_with_hint(written, body, Some(int))?;
                self.read_at_type(given, int, body)?.ok_or_else(|| SmeltError::unsupported(span, "the flags of a regular expression must be an `int`"))?
            }
            None => body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::Int(0)), ty: int, span }),
        };
        self.library_method_op(function, vec![pattern, bits], span, body)
    }

    /// The variable of a library module `expr` names: `re.I`, `sys.argv`.
    fn library_variable(&mut self, expr: &Expr, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let Some(name) = self.qualified_reference(expr) else { return Ok(None) };
        let span = self.span(expr.range());
        let Some(constant) = smelt_stdlib::py_library_constant(&name) else {
            let variable = smelt_stdlib::py_library_variable(&name);
            return variable.map(|known| self.library_method_op(known, Vec::new(), span, body)).transpose();
        };
        let (literal, ty) = match constant {
            smelt_stdlib::PyLibraryConstant::Int(value) => (Literal::Int(value), self.intern_type(Type::PyInt)),
            smelt_stdlib::PyLibraryConstant::Str(text) => (Literal::String(text.to_owned()), self.intern_type(Type::PyStr)),
        };
        Ok(Some(body.push_expr(HirExpr { kind: ExprKind::Literal(literal), ty, span })))
    }
}
