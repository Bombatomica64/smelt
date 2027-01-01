// The operators of the mutable containers of `collections`:
// `d += items`, `ordered | {"a": 1}`, `Counter(a) & Counter(b)`.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Each is what the class does in CPython, written over its methods. The form
// that changes a container in place is the one there is: `one op other` is that
// form on a copy of `one`.

/// `one += other` of a deque.
const EXTENDED: &str = "__smelt_one.extend(__smelt_other)\n";
/// `one *= other` of a deque.
const REPEATED: &str = "if __smelt_other <= 0:\n    __smelt_one.clear()\nelse:\n    __smelt_one.extend(list(__smelt_one) * (__smelt_other - 1))\n";
/// `one |= other` of a mapping.
const UPDATED: &str = "__smelt_one.update(__smelt_other)\n";
/// `other | one` of a dictionary and a mapping of `collections`, whose class the
/// answer has, on a copy of `one`.
const UPDATED_AFTER: &str = "__smelt_last = __smelt_one.copy()\n__smelt_one.clear()\n__smelt_one.update(__smelt_other)\n__smelt_one.update(__smelt_last)\n";
/// `one += other` of a `Counter`, before it drops the counts that are not positive.
const COUNTS_ADDED: &str = "for __smelt_item, __smelt_count in list(__smelt_other.items()):\n    __smelt_one[__smelt_item] += __smelt_count\n";
/// `-=`, as [`COUNTS_ADDED`].
const COUNTS_TAKEN: &str = "for __smelt_item, __smelt_count in list(__smelt_other.items()):\n    __smelt_one[__smelt_item] -= __smelt_count\n";
/// `|=`, as [`COUNTS_ADDED`].
const COUNTS_RAISED: &str = "for __smelt_item, __smelt_count in list(__smelt_other.items()):\n    if __smelt_count > __smelt_one[__smelt_item]:\n        __smelt_one[__smelt_item] = __smelt_count\n";
/// `&=`, as [`COUNTS_ADDED`].
const COUNTS_LOWERED: &str = "for __smelt_item, __smelt_count in list(__smelt_one.items()):\n    if __smelt_other[__smelt_item] < __smelt_count:\n        __smelt_one[__smelt_item] = __smelt_other[__smelt_item]\n";
/// What each operator of a `Counter` ends with.
const POSITIVE_KEPT: &str = "for __smelt_item, __smelt_count in list(__smelt_one.items()):\n    if __smelt_count <= 0:\n        del __smelt_one[__smelt_item]\n";

impl ModuleBuilder<'_> {
    /// The value of `written` in `target op= written`, where `target` is of type `ty`: a
    /// display has the items that a list, a set or a dictionary takes.
    fn updating_value(&mut self, written: &Expr, ty: TypeId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        let hint = match (written, self.ctx.krate.types.get(ty)) {
            (Expr::List(_) | Expr::ListComp(_), Some(Type::List(_))) | (Expr::Set(_) | Expr::SetComp(_), Some(Type::Set(_))) | (Expr::Dict(_) | Expr::DictComp(_), Some(Type::Dict(..))) => Some(ty),
            _ => None,
        };
        self.expression_with_hint(written, body, hint)
    }

    /// Run `current op= other` in `block` where `current` is a container that the
    /// operator changes in place. Whether it is one.
    fn in_place_update(&mut self, op: Operator, (current, other): AskedPair, body: &mut Body, (span, block): (Span, smelt_hir::BlockId)) -> Result<bool, SmeltError> {
        let of_set = self.set_in_place_update(op, current, other, span, body)?;
        let of_either = if of_set.is_some() { of_set } else { self.dict_in_place_update(op, (current, other), span, body)? };
        if let Some(update) = of_either {
            body.push_stmt_to_block(block, HirStmt::Expr(update));
            return Ok(true);
        }
        Ok(self.list_in_place_update(op, current, other, span, body, block)? || self.collection_in_place_update(op, (current, other), body, (span, block))?)
    }

    /// The statements that `one op= other` runs for a container of `collections`.
    /// `None` for another container, and for an operator it does not have.
    fn collection_operator(&mut self, op: PythonArithmetic, (one, other): (TypeId, TypeId)) -> Option<String> {
        let class = self.py_collection_of(one)?.class;
        let given = self.py_collection_of(other).map(|found| found.class);
        let is_dict = || given.is_some_and(|found| found != PyCollectionClass::Deque) || matches!(self.ctx.krate.types.get(other), Some(Type::Dict(..)));
        let counted = |changed: &str| (given == Some(PyCollectionClass::Counter)).then(|| format!("{changed}{POSITIVE_KEPT}"));
        match (class, op) {
            (PyCollectionClass::Deque, PythonArithmetic::Plain(BinOp::Add)) => Some(EXTENDED.to_owned()),
            (PyCollectionClass::Deque, PythonArithmetic::Plain(BinOp::Mul)) => matches!(self.ctx.krate.types.get(other), Some(Type::PyInt | Type::Bool)).then(|| REPEATED.to_owned()),
            (PyCollectionClass::OrderedDict | PyCollectionClass::DefaultDict, PythonArithmetic::Bitwise(BinOp::BitOr)) => is_dict().then(|| UPDATED.to_owned()),
            (PyCollectionClass::Counter, PythonArithmetic::Plain(BinOp::Add)) => counted(COUNTS_ADDED),
            (PyCollectionClass::Counter, PythonArithmetic::Plain(BinOp::Sub)) => counted(COUNTS_TAKEN),
            (PyCollectionClass::Counter, PythonArithmetic::Bitwise(BinOp::BitOr)) => counted(COUNTS_RAISED),
            (PyCollectionClass::Counter, PythonArithmetic::Bitwise(BinOp::BitAnd)) => counted(COUNTS_LOWERED),
            _ => None,
        }
    }

    /// Run `one op= other` of a container of `collections` in `block`. Whether it is
    /// one that has the operator.
    fn collection_in_place_update(&mut self, op: Operator, operands: AskedPair, body: &mut Body, (span, block): (Span, smelt_hir::BlockId)) -> Result<bool, SmeltError> {
        let types = (Self::expr_ty(body, operands.0), Self::expr_ty(body, operands.1));
        let Some(source) = Self::python_arithmetic_op(op).and_then(|arithmetic| self.collection_operator(arithmetic, types)) else {
            return Ok(false);
        };
        self.with_block_scope(|this| this.run_on_operands(&source, operands, body, (span, block)).map(|_| true))
    }

    /// `one op other` where one of the two is a container of `collections`: a new
    /// one. `None` for any other operands.
    fn collection_operation(&mut self, op: PythonArithmetic, (one, other): AskedPair, span: Span, body: &mut Body) -> Result<Option<smelt_hir::ExprId>, SmeltError> {
        let types = (Self::expr_ty(body, one), Self::expr_ty(body, other));
        let is_deque = |this: &mut Self, ty| this.py_collection_of(ty).is_some_and(|found| found.class == PyCollectionClass::Deque);
        // `+=` takes any iterable, and `+` a deque.
        let is_refused = op == PythonArithmetic::Plain(BinOp::Add) && is_deque(self, types.0) && !is_deque(self, types.1);
        let (source, is_reflected) = match self.collection_operator(op, types).filter(|_| !is_refused) {
            Some(source) => (source, false),
            None => match self.collection_operator(op, (types.1, types.0)) {
                Some(_) if op == PythonArithmetic::Bitwise(BinOp::BitOr) => (UPDATED_AFTER.to_owned(), true),
                Some(source) if op == PythonArithmetic::Plain(BinOp::Mul) => (source, true),
                _ => return Ok(None),
            },
        };
        let block = body.push_block(span);
        self.with_block_scope(|this| {
            let mut held = |side| {
                let ty = Self::expr_ty(body, side);
                let local = this.bind_temporary(side, span, body, block);
                body.push_expr(HirExpr { kind: ExprKind::Local(local), ty, span })
            };
            // Python evaluates the operands as they are written.
            let (left, right) = (held(one), held(other));
            let (changed, given) = if is_reflected { (right, left) } else { (left, right) };
            let ty = Self::expr_ty(body, changed);
            let copy = Self::py_collection_op(smelt_hir::PyCollectionMethod::Copy, changed, Vec::new(), ty, span, body);
            let made = this.run_on_operands(&source, (copy, given), body, (span, block))?;
            let answer = body.push_expr(HirExpr { kind: ExprKind::Local(made), ty, span });
            Self::block_result(Some(block), answer, body).map(Some)
        })
    }

    /// Lower the statements `source` in `block`, over names for the two operands. Gives
    /// the local of the first.
    fn run_on_operands(&mut self, source: &str, (one, other): AskedPair, body: &mut Body, (span, block): (Span, smelt_hir::BlockId)) -> Result<smelt_hir::LocalId, SmeltError> {
        let range = TextRange::new(span.start.into(), span.end.into());
        let changed = self.bind_temporary(one, span, body, block);
        let given = self.bind_temporary(other, span, body, block);
        self.scope.locals.insert("__smelt_one".to_owned(), changed);
        self.scope.locals.insert("__smelt_other".to_owned(), given);
        let statements = Self::template_statements(source, range, span)?;
        self.with_builtins(|this| statements.iter().try_for_each(|statement| this.statement_in_block(statement, body, block)))?;
        Ok(changed)
    }
}
