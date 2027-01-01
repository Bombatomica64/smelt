// `e.__context__`: the exception that was being handled when `e` was raised.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// Only a program that names `__context__` keeps one. The exceptions being handled
// are a stack the runtime keeps, since a `raise` may be in a function the handler
// calls. A handler, an `except` clause, the `__exit__` of a `with` whose body
// raised or a `finally` an exception runs through, is on it from its start to
// every way out. A `raise` reads it. What the runtime raises itself reads it
// where the program can first see the exception: at an `except` that catches it,
// or where it leaves a handler.
//
// A coroutine runs above the handlers of what awaits it and a task above none:
// the runtime keeps what each is handling (`smelt-runtime`, `py_task.rs`).

/// How a program may read the arguments of an exception, by the names it writes. Each
/// keeps its text; one that is read as a value keeps that too.
#[derive(Debug, Default, Clone, Copy)]
struct ExceptionArgumentReads {
    /// Where an attribute `args` is more than shown.
    args: usize,
    /// Whether it reads an attribute `value`.
    value: bool,
    /// Whether it names `StopIteration` or `StopAsyncIteration`, which have a `value`.
    stop: bool,
}

impl ExceptionArgumentReads {
    /// Add what the expression `expr` reads, whose parts are read after it.
    fn read(&mut self, expr: &Expr) {
        let is_args = |part: &Expr| matches!(part, Expr::Attribute(attribute) if attribute.attr.as_str() == "args" && attribute.ctx.is_load());
        let shown = match expr {
            Expr::Call(call) if matches!(expr_simple_name(&call.func), Some("print" | "str" | "repr")) => call.arguments.args.iter().filter(|arg| is_args(arg)).count(),
            Expr::FString(text) => text.value.elements().filter_map(|part| part.as_interpolation()).filter(|part| is_args(&part.expression)).count(),
            _ => 0,
        };
        // A part that is only shown is taken off before it is counted.
        self.args = self.args.wrapping_sub(shown).wrapping_add(usize::from(is_args(expr)));
        self.value |= matches!(expr, Expr::Attribute(attribute) if attribute.attr.as_str() == "value");
        self.stop |= matches!(expr_simple_name(expr), Some("StopIteration" | "StopAsyncIteration"));
    }

    /// Add those of another module.
    const fn add(&mut self, other: Self) {
        self.args = self.args.wrapping_add(other.args);
        self.value |= other.value;
        self.stop |= other.stop;
    }
}

impl ModuleBuilder<'_> {
    /// Whether the program may read an argument of an exception as a value, and so every
    /// exception keeps its arguments.
    fn keeps_exception_arguments(&self) -> bool {
        let reads = self.program_classes.argument_reads;
        reads.args > 0 || reads.value && reads.stop
    }

    /// `value` as an argument that an exception keeps.
    fn kept_exception_argument(&mut self, value: smelt_hir::ExprId, body: &mut Body) -> Result<smelt_hir::ExprId, SmeltError> {
        if !self.keeps_exception_arguments() {
            return Ok(value);
        }
        let any = self.python_value(smelt_hir::ErasureReason::SourceUnknown, Self::expr_span(body, value), "an argument of an exception");
        self.at_dynamic_slot(value, any, body)
    }

    /// The arguments of `exception` as values: all of them, or the first, which is the
    /// `value` of a `StopIteration`.
    fn exception_argument_values(&mut self, exception: smelt_hir::ExprId, all: bool, span: Span, body: &mut Body) -> smelt_hir::ExprId {
        let any = self.python_value(smelt_hir::ErasureReason::SourceUnknown, span, "an argument of an exception");
        let ty = if all { self.intern_type(Type::List(any)) } else { any };
        let read = body.push_expr(HirExpr { kind: ExprKind::PyExceptionValue { exception, all }, ty, span });
        if !all {
            return read;
        }
        let whole = self.tuple_of_items(read, body);
        self.items_view(whole, None, body)
    }

    /// Whether the program reads the `__context__` of an exception.
    fn names_exception_context(&self) -> bool {
        self.program_classes.names_context
    }

    /// `step` of handling `exception`.
    fn handling_step(&mut self, step: smelt_hir::PyHandlingStep, exception: smelt_hir::ExprId, body: &mut Body) -> smelt_hir::ExprId {
        let span = Self::expr_span(body, exception);
        let ty = match step {
            smelt_hir::PyHandlingStep::Raised | smelt_hir::PyHandlingStep::Noted => self.py_exception_type(),
            smelt_hir::PyHandlingStep::Starts | smelt_hir::PyHandlingStep::Ends => self.intern_type(Type::UNDEFINED),
        };
        body.push_expr(HirExpr { kind: ExprKind::PyExceptionHandling { step, exception }, ty, span })
    }

    /// Append `step` of handling the exception in `caught` to `block`.
    fn push_handling_step(&mut self, step: smelt_hir::PyHandlingStep, caught: smelt_hir::LocalId, body: &mut Body, block: smelt_hir::BlockId) {
        let ty = self.py_exception_type();
        let span = self.block_span(body, block);
        let exception = body.push_expr(HirExpr { kind: ExprKind::Local(caught), ty, span });
        let done = self.handling_step(step, exception, body);
        body.push_stmt_to_block(block, HirStmt::Expr(done));
    }

    /// Note, at the start of `block`, which exception was being handled when the
    /// one it `caught` was raised.
    fn note_exception(&mut self, caught: smelt_hir::LocalId, body: &mut Body, block: smelt_hir::BlockId) {
        if self.names_exception_context() {
            self.push_handling_step(smelt_hir::PyHandlingStep::Noted, caught, body, block);
        }
    }

    /// The block for what handles the exception in `caught`, run by `outer`.
    fn handler_block(&mut self, caught: smelt_hir::LocalId, body: &mut Body, outer: smelt_hir::BlockId) -> smelt_hir::BlockId {
        if !self.names_exception_context() {
            return outer;
        }
        let span = self.block_span(body, outer);
        let ty = self.py_exception_type();
        self.push_handling_step(smelt_hir::PyHandlingStep::Starts, caught, body, outer);
        let inner = body.push_block(span);
        let left = body.push_local(self.synthetic_local("__smelt_exception", ty, false, span));
        let leaving = body.push_block(span);
        self.note_exception(left, body, leaving);
        self.push_handling_step(smelt_hir::PyHandlingStep::Ends, caught, body, leaving);
        let thrown = body.push_expr(HirExpr { kind: ExprKind::Local(left), ty, span });
        body.push_stmt_to_block(leaving, HirStmt::Throw(thrown));
        let leave_body = body.push_block(span);
        self.push_handling_step(smelt_hir::PyHandlingStep::Ends, caught, body, leave_body);
        body.push_stmt_to_block(outer, HirStmt::Managed { body: inner, caught: left, catch_body: leaving, leave_body });
        inner
    }

    /// Run `finally_body` after `guarded`, whatever ends that. It is a handler
    /// of the exception that was on its way:
    ///
    /// ```text
    /// pending = None
    /// try:
    ///     try: guarded
    ///     except e: pending = e; raise
    /// finally:
    ///     if pending is not None: pending starts being handled
    ///     finally_body
    ///     if pending is not None: pending ends, on every way out
    /// ```
    #[expect(clippy::too_many_arguments, reason = "one operation, its operands and its lowering position")]
    fn finally_while_raising(&mut self, guarded: smelt_hir::BlockId, finally_body: smelt_hir::BlockId, span: Span, body: &mut Body, block: smelt_hir::BlockId) {
        let ty = self.py_exception_type();
        let maybe = self.intern_type(Type::Optional(ty, smelt_hir::Absence::Undefined));
        let none_ty = self.intern_type(Type::UNDEFINED);
        let pending = body.push_local(self.synthetic_local("__smelt_pending", maybe, true, span));
        let none = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
        let pat = body.push_pattern(HirPattern::Binding(pending));
        body.push_stmt_to_block(block, HirStmt::Let { pat, ty: maybe, value: Some(none) });

        let [passing, raised] = ["__smelt_exception"; 2].map(|name| body.push_local(self.synthetic_local(name, ty, false, span)));
        let noting = body.push_block(span);
        self.note_exception(passing, body, noting);
        let target = body.push_expr(HirExpr { kind: ExprKind::Local(pending), ty: maybe, span });
        let value = body.push_expr(HirExpr { kind: ExprKind::Local(passing), ty, span });
        body.push_stmt_to_block(noting, HirStmt::Assign { target, value });
        let rethrown = body.push_expr(HirExpr { kind: ExprKind::Local(passing), ty, span });
        body.push_stmt_to_block(noting, HirStmt::Throw(rethrown));
        let noted = body.push_block(span);
        body.push_stmt_to_block(noted, HirStmt::TryCatch { body: guarded, catch_binding: Some(passing), catch_body: Some(noting), finally_body: None });

        let run = body.push_block(span);
        self.pending_step(smelt_hir::PyHandlingStep::Starts, pending, body, run);
        let leaving = body.push_block(span);
        self.note_exception(raised, body, leaving);
        self.pending_step(smelt_hir::PyHandlingStep::Ends, pending, body, leaving);
        let thrown = body.push_expr(HirExpr { kind: ExprKind::Local(raised), ty, span });
        body.push_stmt_to_block(leaving, HirStmt::Throw(thrown));
        let leave_body = body.push_block(span);
        self.pending_step(smelt_hir::PyHandlingStep::Ends, pending, body, leave_body);
        body.push_stmt_to_block(run, HirStmt::Managed { body: finally_body, caught: raised, catch_body: leaving, leave_body });
        body.push_stmt_to_block(block, HirStmt::TryCatch { body: noted, catch_binding: None, catch_body: None, finally_body: Some(run) });
    }

    /// Append `step` of handling the exception in `pending` to `block`, for when
    /// there is one.
    fn pending_step(&mut self, step: smelt_hir::PyHandlingStep, pending: smelt_hir::LocalId, body: &mut Body, block: smelt_hir::BlockId) {
        let span = self.block_span(body, block);
        let maybe = Self::local_ty(body, pending);
        let none_ty = self.intern_type(Type::UNDEFINED);
        let bool_ty = self.intern_type(Type::Bool);
        let lhs = body.push_expr(HirExpr { kind: ExprKind::Local(pending), ty: maybe, span });
        let rhs = body.push_expr(HirExpr { kind: ExprKind::Literal(Literal::None), ty: none_ty, span });
        let cond = body.push_expr(HirExpr { kind: ExprKind::BinOp { op: BinOp::NotEq, lhs, rhs }, ty: bool_ty, span });
        let then_block = body.push_block(span);
        self.push_handling_step(step, pending, body, then_block);
        body.push_stmt_to_block(block, HirStmt::If { cond, then_block, else_block: None });
    }

    /// Where `block` is written.
    fn block_span(&self, body: &Body, block: smelt_hir::BlockId) -> Span {
        usize::try_from(block.0).ok().and_then(|index| body.blocks.get(index)).map_or_else(|| Span::new(self.file_id, 0, 0), |found| found.span)
    }

    /// Give the exception root `target` what holds its `__context__`, in a
    /// program that names one. Gives the method that reads it.
    fn exception_context_member(&mut self, target: &MaterializedClassTarget<'_>, fields: &mut Vec<Field>) -> Option<ItemId> {
        if !self.names_exception_context() {
            return None;
        }
        let span = target.span;
        let class = self.intern_synthesized_name(smelt_stdlib::PY_EXCEPTION_CONTEXT_CLASS_NAME);
        let ty = self.intern_type(Type::Class { name: class, args: vec![] });
        let name = self.intern_synthesized_name("__smelt_context");
        let field = Field { name, ty, visibility: Visibility::Public, optional: false, span };
        self.class_fields.entry(target.name.to_owned()).or_default().push(field.clone());
        fields.push(field);
        let getter = self.synthesize_exception_method(target, "__smelt$context", ty, |_, body, receiver| {
            body.push_expr(HirExpr { kind: ExprKind::Field { receiver, field: name }, ty, span })
        });
        self.exception_context_getters.insert(target.name.to_owned(), getter);
        Some(getter)
    }
}
