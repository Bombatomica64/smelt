// The order in which the parts of an expression are evaluated, where the
// lowered form reads them in another order than the program writes them:
// `thing[i] = v` as `thing.__setitem__(i, v)`, `f(g, *pair())` as
// `f(g, held[0], held[1])`.
//
// Two parts may trade places when neither changes what the other gives. Where
// they may not, the one written first is held in a local.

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
