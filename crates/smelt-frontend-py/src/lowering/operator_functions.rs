// The functions of the module `operator`, as the lambdas they stand for:
// `operator.add` is `lambda a, b: a + b` and `itemgetter(1)` is
// `lambda row: row[1]`.

/// The lambda each function of `operator` is.
const OPERATOR_FUNCTIONS: &[(&str, &str)] = &[
    ("abs", "lambda __smelt_a: abs(__smelt_a)"),
    ("add", "lambda __smelt_a, __smelt_b: __smelt_a + __smelt_b"),
    ("and_", "lambda __smelt_a, __smelt_b: __smelt_a & __smelt_b"),
    ("concat", "lambda __smelt_a, __smelt_b: __smelt_a + __smelt_b"),
    ("contains", "lambda __smelt_a, __smelt_b: __smelt_b in __smelt_a"),
    ("eq", "lambda __smelt_a, __smelt_b: __smelt_a == __smelt_b"),
    ("floordiv", "lambda __smelt_a, __smelt_b: __smelt_a // __smelt_b"),
    ("ge", "lambda __smelt_a, __smelt_b: __smelt_a >= __smelt_b"),
    ("getitem", "lambda __smelt_a, __smelt_b: __smelt_a[__smelt_b]"),
    ("gt", "lambda __smelt_a, __smelt_b: __smelt_a > __smelt_b"),
    ("inv", "lambda __smelt_a: ~__smelt_a"),
    ("invert", "lambda __smelt_a: ~__smelt_a"),
    ("is_", "lambda __smelt_a, __smelt_b: __smelt_a is __smelt_b"),
    ("is_none", "lambda __smelt_a: __smelt_a is None"),
    ("is_not", "lambda __smelt_a, __smelt_b: __smelt_a is not __smelt_b"),
    ("is_not_none", "lambda __smelt_a: __smelt_a is not None"),
    ("le", "lambda __smelt_a, __smelt_b: __smelt_a <= __smelt_b"),
    ("lshift", "lambda __smelt_a, __smelt_b: __smelt_a << __smelt_b"),
    ("lt", "lambda __smelt_a, __smelt_b: __smelt_a < __smelt_b"),
    ("mod", "lambda __smelt_a, __smelt_b: __smelt_a % __smelt_b"),
    ("mul", "lambda __smelt_a, __smelt_b: __smelt_a * __smelt_b"),
    ("ne", "lambda __smelt_a, __smelt_b: __smelt_a != __smelt_b"),
    ("neg", "lambda __smelt_a: -__smelt_a"),
    ("not_", "lambda __smelt_a: not __smelt_a"),
    ("or_", "lambda __smelt_a, __smelt_b: __smelt_a | __smelt_b"),
    ("pos", "lambda __smelt_a: +__smelt_a"),
    ("pow", "lambda __smelt_a, __smelt_b: __smelt_a ** __smelt_b"),
    ("rshift", "lambda __smelt_a, __smelt_b: __smelt_a >> __smelt_b"),
    ("sub", "lambda __smelt_a, __smelt_b: __smelt_a - __smelt_b"),
    ("truediv", "lambda __smelt_a, __smelt_b: __smelt_a / __smelt_b"),
    ("truth", "lambda __smelt_a: bool(__smelt_a)"),
    ("xor", "lambda __smelt_a, __smelt_b: __smelt_a ^ __smelt_b"),
];

/// Whether `path` names a function [`ModuleBuilder::operator_lambda`] knows.
fn is_operator_function(path: &str) -> bool {
    path.strip_prefix("operator.").is_some_and(|name| matches!(name, "itemgetter" | "attrgetter" | "methodcaller") || OPERATOR_FUNCTIONS.iter().any(|(function, _)| *function == name))
}

impl ModuleBuilder<'_> {
    /// The lambda `expr` stands for, when it names a function of `operator` or
    /// makes one with `itemgetter`, `attrgetter` or `methodcaller`.
    fn operator_lambda(&self, expr: &Expr) -> Option<ruff_python_ast::ExprLambda> {
        let written = if let Expr::Call(call) = expr {
            return self.made_operator(call);
        } else {
            self.qualified_reference(expr)?
        };
        let name = written.strip_prefix("operator.")?;
        let (_, source) = OPERATOR_FUNCTIONS.iter().find(|(function, _)| *function == name)?;
        synthesized_expression(source, expr.range())?.lambda_expr()
    }

    /// The lambda of `itemgetter(1)`, `attrgetter("name")` or
    /// `methodcaller("strip", ".")`. A value other than a literal is computed
    /// once, where the call is, as a default of the lambda.
    fn made_operator(&self, call: &ruff_python_ast::ExprCall) -> Option<ruff_python_ast::ExprLambda> {
        let maker = self.qualified_callee(call)?;
        let (args, keywords) = (&call.arguments.args, &call.arguments.keywords);
        if args.iter().any(Expr::is_starred_expr) || keywords.iter().any(|keyword| keyword.arg.is_none()) {
            return None;
        }
        let mut held = Vec::new();
        let mut slot = |value: &Expr| {
            held.push(value.clone());
            format!("__smelt_held_{}", held.len())
        };
        let text = |value: &Expr| value.as_string_literal_expr().map(|literal| literal.value.to_str().to_owned());
        let parts = match (maker.as_str(), args.split_first()) {
            ("operator.itemgetter", Some(_)) if keywords.is_empty() => args.iter().map(|key| format!("__smelt_a[{}]", slot(key))).collect::<Vec<_>>(),
            ("operator.attrgetter", Some(_)) if keywords.is_empty() => args.iter().map(|path| Some(format!("__smelt_a.{}", text(path)?))).collect::<Option<Vec<_>>>()?,
            ("operator.methodcaller", Some((method, passed))) => {
                let mut given = passed.iter().map(&mut slot).collect::<Vec<_>>();
                for keyword in keywords {
                    given.push(format!("{}={}", keyword.arg.as_ref()?, slot(&keyword.value)));
                }
                vec![format!("__smelt_a.{}({})", text(method)?, given.join(", "))]
            }
            _ => return None,
        };
        let answer = if let [only] = parts.as_slice() { only.clone() } else { format!("({})", parts.join(", ")) };
        let is_literal = |value: &Expr| value.is_literal_expr() || matches!(value, Expr::UnaryOp(unary) if unary.operand.is_literal_expr());
        let own = held.iter().enumerate().filter(|(_, value)| !is_literal(value)).map(|(index, _)| format!(", __smelt_held_{}=None", index.saturating_add(1))).collect::<Vec<_>>().concat();
        let mut lambda = synthesized_expression(&format!("lambda __smelt_a{own}: {answer}"), call.range())?.lambda_expr()?;
        let (literals, computed): (Vec<_>, Vec<_>) = held.into_iter().enumerate().partition(|(_, value)| is_literal(value));
        if let Some(parameters) = lambda.parameters.as_mut() {
            for (parameter, (_, value)) in parameters.args.iter_mut().skip(1).zip(computed) {
                parameter.default = Some(Box::new(value));
            }
        }
        let written = literals.into_iter().map(|(index, value)| (format!("__smelt_held_{}", index.saturating_add(1)), value)).collect();
        ruff_python_ast::visitor::transformer::Transformer::visit_expr(&WrittenIn(written), &mut lambda.body);
        Some(lambda)
    }
}

/// Puts each value where its name is read.
struct WrittenIn(HashMap<String, Expr>);

impl ruff_python_ast::visitor::transformer::Transformer for WrittenIn {
    fn visit_expr(&self, expr: &mut Expr) {
        if let Some(value) = expr.as_name_expr().and_then(|name| self.0.get(name.id.as_str())) {
            *expr = value.clone();
            return;
        }
        ruff_python_ast::visitor::transformer::walk_expr(self, expr);
    }
}
