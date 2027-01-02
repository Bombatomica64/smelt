// Notes which declarations of a module state a union of string literals
// (`smelt_hir::literal_texts`): `Mode = Literal["fast", "slow"]`, `mode: Mode`.
// Included into lowering.rs via include!, so this file uses plain comments.

impl ModuleBuilder<'_> {
    /// Note the literal unions that the declarations of `module` state.
    fn note_literal_texts(&mut self, module: &ModModule) {
        let mut declared = AnnotatedDeclarations::default();
        ruff_python_ast::visitor::Visitor::visit_body(&mut declared, &module.body);
        // What calling an `async` function gives holds what its annotation says.
        let answer = |annotation, is_async| {
            let stated = self.stated_texts(annotation);
            if is_async { LiteralTexts::around([stated]) } else { stated }
        };
        let values = declared.found.iter().map(|(range, annotation, is_async)| (*range, answer(*annotation, *is_async)));
        let methods = declared.protocol_methods.iter().map(|function| {
            let parameters = function.parameters.iter_non_variadic_params().skip(1);
            let parameters = parameters.map(|parameter| parameter.parameter.annotation.as_deref().map(|own| self.stated_texts(own)));
            let returned = function.returns.as_deref().map(|own| answer(own, function.is_async));
            (function.range, LiteralTexts::around(parameters.chain([returned]).map(Option::unwrap_or_default)))
        });
        let noted: Vec<_> = values.chain(methods).filter(|(_, texts)| !texts.is_empty()).map(|(range, texts)| LiteralTextNote { span: self.span(range), body: NotedBody::Every, texts }).collect();
        self.ctx.krate.literal_texts.extend(noted);
    }

    /// The unions of string literals that `annotation` states, alone, beside `None` or
    /// as a part of another type.
    fn stated_texts(&self, annotation: &Expr) -> LiteralTexts {
        if let Expr::StringLiteral(quoted) = annotation {
            let parsed = ruff_python_parser::parse_expression(quoted.value.to_str());
            return parsed.map_or_default(|own| self.stated_texts(&own.syntax().body));
        }
        let aliased = dotted_name(annotation).and_then(|name| self.type_aliases.get(&name));
        if let Some(alias) = aliased.or_else(|| self.type_aliases.get(expr_type_name(annotation)?)) {
            return alias.texts.clone();
        }
        let mut parts = Vec::new();
        collect_bitor_parts(annotation, &mut parts);
        if let [single] = *parts.as_slice() {
            let Some((name, Some(slice))) = typing_name(single) else {
                return LiteralTexts::default();
            };
            parts = match (name, slice) {
                ("Literal", _) => return LiteralTexts { own: self.listed_texts(slice), inside: Vec::new() },
                ("Annotated", Expr::Tuple(own)) => own.elts.iter().take(1).collect(),
                ("Union", Expr::Tuple(members)) => members.elts.iter().collect(),
                ("Optional" | "Union" | "Final" | "ClassVar" | "Required" | "NotRequired" | "ReadOnly", _) => vec![slice],
                // Its members are those of a `set`, which it holds.
                ("frozenset" | "FrozenSet", _) => return LiteralTexts::around([LiteralTexts::around([self.stated_texts(slice)])]),
                ("Callable", Expr::Tuple(own)) => return self.texts_inside(own.elts.iter().flat_map(listed_types)),
                (_, Expr::Tuple(own)) => return self.texts_inside(own.elts.iter().filter(|part| !matches!(part, Expr::EllipsisLiteral(_)))),
                _ => return self.texts_inside([slice]),
            };
        }
        parts.retain(|part| !matches!(part, Expr::NoneLiteral(_)));
        if let [single] = *parts.as_slice() {
            return self.stated_texts(single);
        }
        LiteralTexts { own: joined_texts(&parts, |part| self.stated_texts(part).own), inside: Vec::new() }
    }

    /// The unions in the type that is made of `parts`.
    fn texts_inside<'part>(&self, parts: impl IntoIterator<Item = &'part Expr>) -> LiteralTexts {
        LiteralTexts::around(parts.into_iter().map(|part| self.stated_texts(part)))
    }

    /// The texts of `Literal[values]`, if it lists nothing else but `None`.
    fn listed_texts(&self, values: &Expr) -> Option<TextUnion> {
        let listed = if let Expr::Tuple(several) = values { several.elts.as_slice() } else { std::slice::from_ref(values) };
        let texts: Vec<_> = listed.iter().filter(|value| !matches!(value, Expr::NoneLiteral(_))).collect();
        joined_texts(&texts, |value| match value {
            Expr::StringLiteral(text) => TextUnion::new(None, vec![text.value.to_str().to_owned()]),
            nested => self.stated_texts(nested).own,
        })
    }
}

/// The types in the list `part`, or `part` alone: the parameters of `Callable[[A, B], C]`.
fn listed_types(part: &Expr) -> &[Expr] {
    if let Expr::List(listed) = part { &listed.elts } else { std::slice::from_ref(part) }
}

/// The union of what `texts` says of each of `parts`. That of a single part keeps
/// its name.
fn joined_texts(parts: &[&Expr], texts: impl Fn(&Expr) -> Option<TextUnion>) -> Option<TextUnion> {
    if let [single] = parts {
        return texts(single);
    }
    let unions = parts.iter().map(|part| texts(part)).collect::<Option<Vec<_>>>()?;
    TextUnion::new(None, unions.iter().flat_map(TextUnion::texts).cloned().collect())
}

/// The annotated declarations of a module: the range HIR gives what each declares, its
/// annotation, and whether that is of what an `async` function returns.
#[derive(Default)]
struct AnnotatedDeclarations<'module> {
    /// Those found so far.
    found: Vec<(TextRange, &'module Expr, bool)>,
    /// The methods of the protocols. Each is noted as the function type it declares.
    protocol_methods: Vec<&'module StmtFunctionDef>,
}

impl<'module> ruff_python_ast::visitor::Visitor<'module> for AnnotatedDeclarations<'module> {
    fn visit_stmt(&mut self, stmt: &'module Stmt) {
        match stmt {
            Stmt::AnnAssign(assign) => {
                // A field of a class body has the range of the whole statement, an attribute
                // or a variable that of its name.
                self.found.extend([assign.range, assign.target.range()].map(|range| (range, assign.annotation.as_ref(), false)));
            }
            Stmt::ClassDef(class) if class.bases().iter().any(|base| matches!(typing_name(base), Some(("Protocol", _)))) => {
                for member in &class.body {
                    if let Stmt::FunctionDef(method) = member {
                        self.protocol_methods.push(method);
                    } else {
                        self.visit_stmt(member);
                    }
                }
                return;
            }
            Stmt::FunctionDef(function) => {
                self.found.extend(function.returns.as_deref().map(|returned| (function.range, returned, function.is_async)));
                let parameters = function.parameters.iter_non_variadic_params().map(|parameter| &parameter.parameter);
                let annotated: Vec<_> = parameters.filter_map(|parameter| Some((parameter, parameter.annotation.as_deref()?))).collect();
                self.found.extend(annotated.iter().map(|(parameter, annotation)| (parameter.range, *annotation, false)));
                // `self.mode = mode` declares the attribute as the parameter is.
                let stores = AttributeStores::of(function).into_iter();
                self.found.extend(stores.filter_map(|store| {
                    let given = expr_simple_name(store.value?)?;
                    let (_, annotation) = annotated.iter().find(|(parameter, _)| parameter.name.as_str() == given)?;
                    Some((store.target, *annotation, false))
                }));
            }
            _ => {}
        }
        ruff_python_ast::visitor::walk_stmt(self, stmt);
    }
}
