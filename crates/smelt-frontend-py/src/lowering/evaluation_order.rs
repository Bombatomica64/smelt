// The order in which the parts of an expression are evaluated, where the
// lowered form reads them in another order than the program writes them:
// `thing[i] = v` as `thing.__setitem__(i, v)`, `f(g, *pair())` as
// `f(g, held[0], held[1])`.
//
// Two parts may trade places when neither changes what the other gives. Where
// they may not, the one written first is held in a local.

/// The methods of Python's containers that change them.
const CHANGING_METHODS: &[&str] = &[
    "add", "append", "appendleft", "clear", "discard", "extend", "extendleft", "insert", "move_to_end", "pop", "popitem", "popleft", "remove", "reverse", "rotate", "setdefault", "sort", "subtract", "update",
];

impl ModuleBuilder<'_> {
    /// Whether `one` and `other` give the same values and do the same whichever
    /// is evaluated first.
    fn may_swap(&self, one: &Expr, other: &Expr) -> bool {
        self.is_untouched_by(one, other) && self.is_untouched_by(other, one)
    }

    /// Whether evaluating `other` leaves what `expr` gives as it is.
    fn is_untouched_by(&self, expr: &Expr, other: &Expr) -> bool {
        match expr {
            Expr::Name(name) => !self.may_rebind(other, name.id.as_str()),
            Expr::List(list) => list.elts.iter().all(|item| self.is_untouched_by(item, other)),
            Expr::Tuple(tuple) => tuple.elts.iter().all(|item| self.is_untouched_by(item, other)),
            Expr::Dict(dict) if dict.items.is_empty() => true,
            Expr::UnaryOp(unary) if unary.operand.is_literal_expr() => true,
            _ => expr.is_literal_expr() || expr.is_lambda_expr() || !self.has_effects(other),
        }
    }

    /// Whether evaluating `expr` may bind `name` again: it runs a function of the
    /// program, and one of this module declares `name` to be `global` or
    /// `nonlocal`.
    fn may_rebind(&self, expr: &Expr, name: &str) -> bool {
        self.names_bound_from_inside.contains(name) && self.runs_program_code(expr)
    }

    /// Whether evaluating `expr` may do more than give a value.
    fn has_effects(&self, expr: &Expr) -> bool {
        self.runs_program_code(expr) || ruff_python_ast::helpers::any_over_expr(expr, Expr::is_call_expr)
    }

    /// Evaluate the arguments `args` of a `print`, lowered as `values`, in the block this
    /// answers, up to the last one that may change what an earlier one shows. Python
    /// asks no argument for its text before it has them all. `None` where the order does
    /// not show: no value for which `is_asked` holds comes before one that may change it.
    fn held_before_text(&mut self, args: &[Expr], values: &mut [smelt_hir::ExprId], is_asked: impl Fn(&Self, TypeId) -> bool, body: &mut Body) -> Option<smelt_hir::BlockId> {
        let last = args.iter().rposition(|arg| self.may_change_others(arg))?;
        if !values.iter().take(last).any(|value| is_asked(self, Self::expr_ty(body, *value))) {
            return None;
        }
        let block = body.push_block(Self::expr_span(body, *values.first()?));
        for (index, (arg, value)) in args.iter().zip(values).enumerate().take(last.saturating_add(1)) {
            // A name gives the same object after the others are evaluated.
            let mut later = args.iter().take(last.saturating_add(1)).skip(index.saturating_add(1));
            if index == last || !later.all(|other| self.is_untouched_by(arg, other)) {
                *value = self.held_value(*value, block, body);
            }
        }
        Some(block)
    }

    /// Whether `expr` has a call that may change an object that something else shows. The
    /// methods Python calls for an operator, a text or a property are taken not to.
    fn may_change_others(&self, expr: &Expr) -> bool {
        ruff_python_ast::helpers::any_over_expr(expr, |part| match part {
            Expr::Call(call) => {
                self.may_run_program_code(call) && !self.only_makes_a_record(call)
                    || match call.func.as_ref() {
                        Expr::Attribute(method) => CHANGING_METHODS.contains(&method.attr.as_str()),
                        called => matches!(called, Expr::Name(name) if name.id.as_str() == "next"),
                    }
            }
            Expr::Await(_) => true,
            _ => false,
        })
    }

    /// Whether `call` makes an instance of a class that writes nothing to run for it.
    fn only_makes_a_record(&self, call: &ruff_python_ast::ExprCall) -> bool {
        let Expr::Name(called) = call.func.as_ref() else {
            return false;
        };
        let class = called.id.as_str();
        let is_written = |method| self.program_classes.function_giver(class, method).is_some();
        self.program_classes.sketches.contains_key(class) && !["__new__", "__init__", "__post_init__"].into_iter().any(is_written)
    }

    /// Evaluate `value` in `block` and make it a read of the local that holds
    /// the result, whose name is added to `held`. Of `*items` that is the list
    /// of the items: they are walked here.
    fn hold_in_place(&mut self, value: &mut Expr, (held, block): (&mut Vec<String>, smelt_hir::BlockId), type_hint: Option<TypeId>, body: &mut Body) -> Result<(), SmeltError> {
        let place = if let Expr::Starred(starred) = value {
            let walked = Expr::Starred(starred.clone());
            *starred.value = Expr::List(ruff_python_ast::ExprList { node_index: ruff_python_ast::AtomicNodeIndex::default(), range: starred.range, elts: vec![walked], ctx: ruff_python_ast::ExprContext::Load });
            starred.value.as_mut()
        } else {
            value
        };
        held.push(self.hold_typed(place, type_hint, block, body)?.0);
        Ok(())
    }
}
