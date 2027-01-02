//! Expression lowering: the core [`LoweringCtx::lower_expr`] dispatcher.
//!
//! [`LoweringCtx::lower_expr`] is the heart of HIR-to-MIR lowering: a single
//! exhaustive `match` over every [`ExprKind`] variant that translates each into
//! MIR operands, statements, and (for calls/awaits) block terminators. The vast
//! majority of arms follow one shape — build an [`Rvalue`] and hand it to
//! [`LoweringCtx::assign_temp`], which allocates a temporary, emits the
//! `Assign`, and returns an [`Operand`] reading it. The remaining helpers in
//! this module resolve call targets and class methods, and materialize
//! operands into MIR locals so they can serve as place bases or mutable
//! collection receivers.

use smelt_hir::{
    BinOp, Expr, ExprId, ExprKind, Span, Symbol, Type, TypeId, UnaryOp,
    type_normalize::{is_checked_at_once, peel_optional},
};

use crate::{
    BuiltinFn, Callee, ConsoleArgs, Constant, FuncId, LocalId, Operand, Place, Rvalue, Statement,
    Terminator,
};

use super::context::LoweringCtx;
use super::late_check::IndexedReceiver;
use super::transcribe::transcribed_op_pattern;
use super::{
    LowerError, LoweredMutationReceiver, MutationWriteback, ReadConversion, lower_literal,
    lower_literal_as,
};
use crate::AbsentSpelling;
use crate::NegativeIndex;
use crate::getter_names::ReadKey;

/// A lookup in a record: the record read and the key.
type RecordLookup = (ExprId, ExprId);

/// The constant that `op` makes of `operand`, when it is the minus sign of a number: `-4`
/// is the operator on `4` in the source, and a number like any other after this. `-0`
/// stays `-0`.
const fn negated_constant(op: UnaryOp, operand: &Operand) -> Option<Operand> {
    if let (UnaryOp::Neg, Operand::Const(Constant::Float(number))) = (op, operand) {
        Some(Operand::Const(Constant::Float(-*number)))
    } else {
        None
    }
}

/// Whether every value of the type `shape` is there: it has no absence, and is
/// neither erased nor a type parameter or a union, which may have one.
const fn has_no_absence(shape: Option<&Type>) -> bool {
    matches!(
        shape,
        Some(
            Type::Bool
                | Type::Int
                | Type::Float
                | Type::String
                | Type::List(_)
                | Type::Set(_)
                | Type::Dict(..)
                | Type::JsMap(..)
                | Type::Tuple(_)
                | Type::Class { .. }
                | Type::Function(_)
        )
    )
}

impl LoweringCtx<'_> {
    /// Lowers a HIR expression to an operand, allocating temporaries as needed.
    pub(super) fn lower_expr(&mut self, expr_id: ExprId) -> Result<Operand, LowerError> {
        if let Some(operand) = self.exprs.get(&expr_id) {
            return Ok(operand.clone());
        }

        let expr = self.hir_expr(expr_id)?.clone();
        let operand = match &expr.kind {
            ExprKind::Literal(literal) => {
                Operand::Const(lower_literal_as(literal, self.krate.types.get(expr.ty)))
            }
            kind if let Some(listed) = self.listed_range(kind, expr.ty, expr.span)? => listed,
            ExprKind::Local(local) => {
                if self.volatile_locals.contains(self.body.id, *local) {
                    // Not cached: each evaluation is its own read. The snapshot has
                    // the type of what it reads, so a read at a narrowed type is
                    // no conversion and forwarding can remove it.
                    let read = self.local_read(*local, &expr)?;
                    if read.local() != self.locals.get(local).copied() {
                        // Unwrapped into a temporary, or known to be absent.
                        return Ok(read);
                    }
                    let ty = match read.local() {
                        Some(read_local) => self.mir_local(read_local)?.ty,
                        None => expr.ty,
                    };
                    return self.assign_temp(ty, expr.span, Rvalue::Use(read));
                }
                self.local_read(*local, &expr)?
            }
            ExprKind::Call { callee, args } => {
                let callee_id = self.lower_callee(*callee)?;
                let ExprKind::Item(function, _) = self.hir_expr(*callee)?.kind else {
                    return Err(self.error("a direct call names a function", Some(expr.span)));
                };
                let lowered_args = self.lower_call_arguments(function, args)?;
                let dest = self.push_temp(expr.ty, expr.span);
                let target = self.function.push_block(expr.span);
                self.terminate(Terminator::Call {
                    callee: callee_id,
                    args: lowered_args,
                    dest,
                    target,
                    unwind: self.current_exception_handler(),
                })?;
                self.switch_to(target);
                Operand::Copy(Place::Local(dest))
            }
            ExprKind::Item(_, _) => {
                return Err(self.error(
                    "item expressions can only be used as callees",
                    Some(expr.span),
                ));
            }
            ExprKind::GlobalGet { item } => {
                let global = self.global_index(*item, expr.span)?;
                self.assign_temp(expr.ty, expr.span, Rvalue::GlobalGet { global })?
            }
            ExprKind::GlobalSet { item, value } => {
                let global = self.global_index(*item, expr.span)?;
                let value_operand = self.lower_expr(*value)?;
                self.assign_temp(
                    expr.ty,
                    expr.span,
                    Rvalue::GlobalSet {
                        global,
                        value: value_operand,
                    },
                )?
            }
            ExprKind::BinOp { op, lhs, rhs }
                if self.volatile_locals.is_branch(self.body.id, expr_id) =>
            {
                let arms = if *op == BinOp::And {
                    [Some(*rhs), None]
                } else {
                    [None, Some(*rhs)]
                };
                self.lower_branch(*lhs, arms, &expr)?
            }
            ExprKind::BinOp { op, lhs, rhs } => {
                let [lhs_operand, rhs_operand] = self.lower_converted_pair([*lhs, *rhs])?;
                let value = Rvalue::Binary {
                    op: *op,
                    lhs: lhs_operand,
                    rhs: rhs_operand,
                };
                self.place_comparison(expr.ty, expr.span, value)?
            }
            ExprKind::PrimitiveCast { op, operand } if op.converts_objects() => {
                self.lower_object_conversion(*op, *operand, &expr)?
            }
            ExprKind::PrimitiveCast { op, operand } if op.gives_js_number() => {
                let value = self.number_conversion_operand(*operand)?;
                let lowered_operand = self.lower_expr(value)?;
                self.assign_temp(
                    expr.ty,
                    expr.span,
                    Rvalue::PrimitiveCast {
                        op: *op,
                        operand: lowered_operand,
                    },
                )?
            }
            ExprKind::UnaryOp { op, operand } => {
                let lowered_operand = self.lower_expr(*operand)?;
                // A constant has the type of a number, so a negation of another type keeps
                // the local that holds it.
                let is_number = self.krate.types.get(expr.ty) == Some(&Type::Float);
                if is_number && let Some(negated) = negated_constant(*op, &lowered_operand) {
                    negated
                } else {
                    self.assign_temp(
                        expr.ty,
                        expr.span,
                        Rvalue::Unary {
                            op: *op,
                            operand: lowered_operand,
                        },
                    )?
                }
            }
            ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            } => self.lower_branch(*cond, [Some(*then_expr), Some(*else_expr)], &expr)?,
            ExprKind::ListLit(items) => {
                let lowered_items = items
                    .iter()
                    .map(|item| self.lower_expr(*item))
                    .collect::<Result<Vec<_>, _>>()?;
                self.assign_temp(expr.ty, expr.span, Rvalue::List(lowered_items))?
            }
            ExprKind::SetLit(items) => {
                let lowered_items = items
                    .iter()
                    .map(|item| self.lower_expr(*item))
                    .collect::<Result<Vec<_>, _>>()?;
                self.place_comparison(expr.ty, expr.span, Rvalue::Set(lowered_items))?
            }
            ExprKind::DictLit(entries) => {
                let lowered_entries = entries
                    .iter()
                    .map(|(key, value)| Ok((self.lower_expr(*key)?, self.lower_expr(*value)?)))
                    .collect::<Result<Vec<_>, _>>()?;
                self.place_comparison(expr.ty, expr.span, Rvalue::Dict(lowered_entries))?
            }
            ExprKind::TupleLit(items) => {
                let lowered_items = items
                    .iter()
                    .map(|item| self.lower_expr(*item))
                    .collect::<Result<Vec<_>, _>>()?;
                self.assign_temp(expr.ty, expr.span, Rvalue::Tuple(lowered_items))?
            }
            ExprKind::Field { receiver, field } => {
                // Inside a `try`, a read through a GETTER is a call that can
                // throw, and the throw has to reach the handler: lowering it as
                // a place read gave the `try` no throwing call at all, so its
                // `catch` was dropped as unreachable and the getter's error
                // escaped (Hono's `try { c.executionCtx } catch {}`).
                if self.current_exception_handler().is_some()
                    && let Some(getter) = self.getter_function_of_field(*receiver, *field)
                {
                    let receiver_operand = self.lower_expr(*receiver)?;
                    let dest = self.push_temp(expr.ty, expr.span);
                    let target = self.function.push_block(expr.span);
                    self.terminate(Terminator::Call {
                        callee: Callee::Static(getter, smelt_hir::TypeArguments::SYNTHESIZED_USE),
                        args: vec![receiver_operand],
                        dest,
                        target,
                        unwind: self.current_exception_handler(),
                    })?;
                    self.switch_to(target);
                    let answered = Operand::Copy(Place::Local(dest));
                    self.exprs.insert(expr_id, answered.clone());
                    return Ok(answered);
                }
                let receiver_operand = match self.erased_optional_field_base(*receiver)? {
                    Some(stored) => stored,
                    None => self.lower_expr(*receiver)?,
                };
                let receiver_ty = self.hir_expr(*receiver)?.ty;
                if let Some(bound) = self.type_param_bound(receiver_ty) {
                    let value = self.bound_read(receiver_operand, bound, *field);
                    let runs_getter = matches!(value, Rvalue::BoundMethod { .. })
                        || self.may_run_accessor(&expr.kind)?;
                    let read = self.place_source_call_op(expr.ty, expr.span, value)?;
                    // The getter runs once for all the uses of the expression.
                    if runs_getter {
                        self.exprs.insert(expr_id, read.clone());
                    }
                    return Ok(read);
                }
                let base =
                    self.materialize_operand_local(receiver_operand, receiver_ty, expr.span)?;
                // `o.m.f(x)` reads `o.m` once, for the member and for the `this`
                // of the call.
                let receiver_kind = self.hir_expr(*receiver)?.kind.clone();
                if self.may_run_untold_getter(&receiver_kind)? {
                    self.exprs
                        .insert(*receiver, Operand::Copy(Place::Local(base)));
                }
                let place = Place::Field {
                    base,
                    field: *field,
                };
                Operand::Copy(place)
            }
            ExprKind::Index { receiver, index } => {
                let IndexedReceiver {
                    receiver: receiver_operand,
                    index: index_operand,
                } = self.lower_indexed_receiver(*receiver, *index)?;
                // `record[key]` with a `keyof` key names a declared field, so
                // it is a read of that field, whose absence is the field's
                // own value, and not a lookup that can miss.
                let names_a_field = self
                    .krate
                    .reads_a_named_field(self.hir_expr(*receiver)?.ty, expr.ty);
                let optional = matches!(self.krate.types.get(expr.ty), Some(Type::Optional(..)));
                let required = self.body.required_elements.contains_key(&expr_id.0);
                if !names_a_field && optional && !required {
                    let dest = self.push_temp(expr.ty, expr.span);
                    let from_end = matches!(
                        self.negative_index_policy(expr.span),
                        NegativeIndex::FromEnd
                    );
                    self.block_mut()?.statements.push(Statement::Assign {
                        dest,
                        value: Rvalue::OptionalIndex {
                            receiver: receiver_operand,
                            index: index_operand,
                            from_end,
                        },
                    });
                    let read = Operand::Copy(Place::Local(dest));
                    if self.may_run_untold_getter(&expr.kind)? {
                        self.exprs.insert(expr_id, read.clone());
                    }
                    return Ok(read);
                }
                let receiver_ty = self.hir_expr(*receiver)?.ty;
                let base =
                    self.materialize_operand_local(receiver_operand, receiver_ty, expr.span)?;
                let place = Place::Index {
                    base,
                    index: Box::new(index_operand),
                    negative: self.negative_index_policy(expr.span),
                    bounds: self.element_bounds(expr_id),
                };
                // An optional element is read before the check of its own absence.
                if place.requires_element()
                    && (optional || self.current_exception_handler().is_some())
                {
                    Operand::Copy(Place::Local(
                        self.read_place_into_temp(&place, expr.ty, expr.span)?,
                    ))
                } else {
                    Operand::Copy(place)
                }
            }
            // A record lookup asserted present is one read of the entry, not a
            // lookup held in a temporary and then checked.
            ExprKind::PresentValue { value, message }
                if let Some((receiver, index)) = self.record_entry_lookup(*value)? =>
            {
                let receiver_operand = self.lower_expr(receiver)?;
                let index_operand = self.lower_expr(index)?;
                let receiver_ty = self.hir_expr(receiver)?.ty;
                let base =
                    self.materialize_operand_local(receiver_operand, receiver_ty, expr.span)?;
                let entry = Operand::Copy(Place::Index {
                    base,
                    index: Box::new(index_operand),
                    negative: self.negative_index_policy(expr.span),
                    bounds: crate::IndexBounds::Total,
                });
                self.place_callback_op(
                    expr.ty,
                    expr.span,
                    Rvalue::PresentValue {
                        value: entry,
                        message: message.clone(),
                    },
                )?
            }
            ExprKind::OptionalMethod {
                receiver,
                method,
                type_args,
                args,
            } => self.lower_optional_method(
                *receiver,
                &super::optional_call::MethodCall {
                    method: *method,
                    type_args,
                    args,
                    returns: expr.ty,
                    span: expr.span,
                },
            )?,
            ExprKind::OptionalCoalesce { optional, fallback } => {
                let element = self.lower_tested_element(*optional, *fallback)?;
                let is_element = element.is_some();
                let lowered_optional = match element {
                    Some(read) => read,
                    None => self.lower_expr(*optional)?,
                };
                if let Some(result) = self.lower_short_circuit_coalesce(
                    (*optional, &lowered_optional, is_element),
                    *fallback,
                    &Constant::None,
                    &expr,
                )? {
                    result
                } else {
                    let lowered_fallback = self.lower_expr(*fallback)?;
                    self.assign_temp(
                        expr.ty,
                        expr.span,
                        Rvalue::OptionalCoalesce {
                            optional: lowered_optional,
                            fallback: lowered_fallback,
                        },
                    )?
                }
            }
            ExprKind::OptionalDefault { optional, fallback } => {
                let left_out = match self.krate.types.get(self.hir_expr(*optional)?.ty) {
                    Some(Type::Optional(_, smelt_hir::Absence::Declined)) => Constant::Declined,
                    _ => Constant::Undefined,
                };
                let element = self.lower_tested_element(*optional, *fallback)?;
                let is_element = element.is_some();
                let lowered_optional = match element {
                    Some(read) => read,
                    None => self.lower_expr(*optional)?,
                };
                if let Some(result) = self.lower_short_circuit_coalesce(
                    (*optional, &lowered_optional, is_element),
                    *fallback,
                    &left_out,
                    &expr,
                )? {
                    result
                } else {
                    let lowered_fallback = self.lower_expr(*fallback)?;
                    self.assign_temp(
                        expr.ty,
                        expr.span,
                        Rvalue::OptionalDefault {
                            optional: lowered_optional,
                            fallback: lowered_fallback,
                        },
                    )?
                }
            }
            // The optional it unwraps may be absent whatever the source asserts.
            ExprKind::TypeAssert { value }
                if self.body.flow_narrowed(expr_id).is_none()
                    && let Some(message) = self.body.required_elements.get(&expr_id.0).cloned() =>
            {
                let present = self.lower_expr(*value)?;
                self.place_callback_op(
                    expr.ty,
                    expr.span,
                    Rvalue::PresentValue {
                        value: present,
                        message: message.into(),
                    },
                )?
            }
            ExprKind::TypeAssert { value } => {
                let mut source_ty = self.hir_expr(*value)?.ty;
                let mut lowered_value = self.lower_expr(*value)?;
                // An assertion that drops a union arm throws on it; inside a
                // `try` that throw needs the handler's unwind edge.
                // So does one of an erased value to a list, which runs its
                // iterator.
                let drops_arm = self.union_drops_arm(source_ty, expr.ty);
                let erased = self.krate.types.get(source_ty) == Some(&Type::Unknown);
                let iterates =
                    erased && matches!(self.krate.types.get(expr.ty), Some(Type::List(_)));
                // So does one that nobody wrote, of an erased value to a primitive.
                // An erased value holds the absence of an optional one too.
                let answered = peel_optional(&self.krate.types, source_ty).0;
                let claimed = self.krate.types.get(answered) == Some(&Type::Unknown)
                    && self.body.flow_narrowed(expr_id).is_some()
                    && is_checked_at_once(&self.krate.types, expr.ty);
                if claimed && answered != source_ty {
                    lowered_value =
                        self.assign_temp(answered, expr.span, Rvalue::Use(lowered_value))?;
                    source_ty = answered;
                }
                let read = if claimed {
                    Rvalue::ClaimedRead {
                        value: lowered_value,
                        target: expr.ty,
                        missing: self.body.required_elements.get(&expr_id.0).cloned(),
                        adds: false,
                    }
                } else if self.current_exception_handler().is_some() && (drops_arm || iterates) {
                    Rvalue::UnknownCast {
                        value: lowered_value,
                        target: expr.ty,
                    }
                } else {
                    Rvalue::Use(lowered_value)
                };
                let narrowed = if self.current_exception_handler().is_some()
                    && !matches!(read, Rvalue::Use(_))
                {
                    self.place_source_call_op(expr.ty, expr.span, read)?
                } else {
                    self.assign_temp(expr.ty, expr.span, read)?
                };
                if (claimed || (drops_arm && self.body.flow_narrowed(expr_id).is_some()))
                    && let Some(temp) = narrowed.local()
                {
                    self.reads.narrowed.push((temp, source_ty));
                }
                narrowed
            }
            ExprKind::MethodReceiver {
                receiver,
                method,
                callee,
            } => {
                let value = self.lower_expr(*receiver)?;
                // The check and the operation read one value.
                let value = if value.local().is_some() {
                    value
                } else {
                    self.assign_temp(expr.ty, expr.span, Rvalue::Use(value))?
                };
                let called = (method.clone(), callee.clone());
                self.check_method(value.clone(), called, expr.span)?;
                value
            }
            ExprKind::ListPush { list, item } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let item_operand = self.lower_expr(*item)?;
                self.assign_temp_with_writeback(
                    expr.ty,
                    expr.span,
                    Rvalue::ListPush {
                        list: list_operand,
                        item: item_operand,
                    },
                    writeback,
                )?
            }
            ExprKind::GeneratorYield { value } => {
                let operand = self.lower_expr(*value)?;
                self.assign_temp(
                    expr.ty,
                    expr.span,
                    Rvalue::GeneratorYield {
                        value: operand,
                        unwind: self.current_exception_handler(),
                        cleanup: self.current_generator_cleanup(),
                        delegate: None,
                    },
                )?
            }
            ExprKind::GeneratorYieldDelegated { delegate, value } => {
                let delegate_operand = self.lower_expr(*delegate)?;
                let operand = self.lower_expr(*value)?;
                self.assign_temp(
                    expr.ty,
                    expr.span,
                    Rvalue::GeneratorYield {
                        value: operand,
                        unwind: self.current_exception_handler(),
                        cleanup: self.current_generator_cleanup(),
                        delegate: Some(delegate_operand),
                    },
                )?
            }
            ExprKind::ListExtend { list, other } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let other_operand = self.lower_expr(*other)?;
                self.assign_temp_with_writeback(
                    expr.ty,
                    expr.span,
                    Rvalue::ListExtend {
                        list: list_operand,
                        other: other_operand,
                    },
                    writeback,
                )?
            }
            ExprKind::ListInsert { list, index, item } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let index_operand = self.lower_expr(*index)?;
                let item_operand = self.lower_expr(*item)?;
                self.assign_temp_with_writeback(
                    expr.ty,
                    expr.span,
                    Rvalue::ListInsert {
                        list: list_operand,
                        index: index_operand,
                        item: item_operand,
                    },
                    writeback,
                )?
            }
            ExprKind::ListUnshift { list, items } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let inserted = items
                    .iter()
                    .map(|item| {
                        Ok(crate::MirListSpliceItem {
                            value: self.lower_expr(item.value)?,
                            spread: item.spread,
                        })
                    })
                    .collect::<Result<Vec<_>, LowerError>>()?;
                self.assign_temp_with_writeback(
                    expr.ty,
                    expr.span,
                    Rvalue::ListUnshift {
                        list: list_operand,
                        items: inserted,
                    },
                    writeback,
                )?
            }
            ExprKind::ListReverse { list } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                self.assign_temp_with_writeback(
                    expr.ty,
                    expr.span,
                    Rvalue::ListReverse { list: list_operand },
                    writeback,
                )?
            }
            ExprKind::ListFill {
                list,
                value,
                start,
                end,
            } => {
                let (receiver, writeback) = self.lower_mutation_receiver(*list)?;
                let fill = Rvalue::ListFill {
                    list: receiver,
                    value: self.lower_expr(*value)?,
                    start: start.map(|from| self.lower_expr(from)).transpose()?,
                    end: end.map(|to| self.lower_expr(to)).transpose()?,
                };
                self.assign_temp_with_writeback(expr.ty, expr.span, fill, writeback)?
            }
            ExprKind::ListCopyWithin {
                list,
                target,
                start,
                end,
            } => {
                let (receiver, writeback) = self.lower_mutation_receiver(*list)?;
                let copy = Rvalue::ListCopyWithin {
                    list: receiver,
                    target: self.lower_expr(*target)?,
                    start: self.lower_expr(*start)?,
                    end: end.map(|to| self.lower_expr(to)).transpose()?,
                };
                self.assign_temp_with_writeback(expr.ty, expr.span, copy, writeback)?
            }
            ExprKind::ListClear { list } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                self.assign_temp_with_writeback(
                    expr.ty,
                    expr.span,
                    Rvalue::ListClear { list: list_operand },
                    writeback,
                )?
            }
            // `del xs[a:b:c]`: a fallible in-place mutation (a zero step
            // raises), lowered as `ListRemove` is.
            ExprKind::PythonSliceDelete {
                list,
                start,
                end,
                step,
            } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let start_operand = start.map(|bound| self.lower_expr(bound)).transpose()?;
                let end_operand = end.map(|bound| self.lower_expr(bound)).transpose()?;
                let step_operand = step.map(|bound| self.lower_expr(bound)).transpose()?;
                let deleted = self.finish_op(
                    &expr,
                    Rvalue::PythonSliceDelete {
                        list: list_operand,
                        start: start_operand,
                        end: end_operand,
                        step: step_operand,
                    },
                )?;
                self.write_back_mutation_receiver(writeback)?;
                deleted
            }
            // `xs[a:b:c] = items`: a fallible in-place mutation, as `del` is.
            ExprKind::PythonSliceAssign {
                list,
                start,
                end,
                step,
                items,
            } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let start_operand = start.map(|bound| self.lower_expr(bound)).transpose()?;
                let end_operand = end.map(|bound| self.lower_expr(bound)).transpose()?;
                let step_operand = step.map(|bound| self.lower_expr(bound)).transpose()?;
                let items_operand = self.lower_expr(*items)?;
                let assigned = self.finish_op(
                    &expr,
                    Rvalue::PythonSliceAssign {
                        list: list_operand,
                        start: start_operand,
                        end: end_operand,
                        step: step_operand,
                        items: items_operand,
                    },
                )?;
                self.write_back_mutation_receiver(writeback)?;
                assigned
            }
            ExprKind::ListRemove { list, item } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let item_operand = self.lower_expr(*item)?;
                let removed = self.finish_op(
                    &expr,
                    Rvalue::ListRemove {
                        list: list_operand,
                        item: item_operand,
                    },
                )?;
                self.write_back_mutation_receiver(writeback)?;
                removed
            }
            ExprKind::PyListSort { list, key, reverse } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let key_operand = key.map(|key_expr| self.lower_expr(key_expr)).transpose()?;
                let sorted = self.finish_op(
                    &expr,
                    Rvalue::PyListSort {
                        list: list_operand,
                        key: key_operand,
                        reverse: *reverse,
                    },
                )?;
                self.write_back_mutation_receiver(writeback)?;
                sorted
            }
            ExprKind::ListSort {
                list,
                comparator,
                key,
                reverse,
            } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let comparator_operand = comparator
                    .map(|comparator_expr| self.lower_called(comparator_expr))
                    .transpose()?;
                let key_operand = key.map(|key_expr| self.lower_expr(key_expr)).transpose()?;
                let sorted = self.place_callback_op(
                    expr.ty,
                    expr.span,
                    Rvalue::ListSort {
                        list: list_operand,
                        comparator: comparator_operand,
                        key: key_operand,
                        reverse: *reverse,
                    },
                )?;
                self.write_back_mutation_receiver(writeback)?;
                sorted
            }
            ExprKind::ListPop {
                list,
                raises_when_empty,
            } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let value = Rvalue::ListPop {
                    list: list_operand,
                    raises_when_empty: *raises_when_empty,
                };
                let popped = self.finish_op(&expr, value)?;
                self.write_back_mutation_receiver(writeback)?;
                popped
            }
            // `del xs[i]`: a fallible in-place removal, lowered as `xs.pop(i)` is.
            ExprKind::PyListDeleteAt { list, index } => {
                let index_operand = self.lower_expr(*index)?;
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let value = Rvalue::PyListDeleteAt {
                    list: list_operand,
                    index: index_operand,
                };
                let deleted = self.finish_op(&expr, value)?;
                self.write_back_mutation_receiver(writeback)?;
                deleted
            }
            ExprKind::PyFormat { value, spec } => {
                let formatted = self.lower_expr(*value)?;
                self.finish_op(
                    &expr,
                    Rvalue::PyFormat {
                        value: formatted,
                        spec: spec.clone(),
                    },
                )?
            }
            ExprKind::PyFormatDynamic { value, spec } => {
                let formatted = self.lower_expr(*value)?;
                let spec_text = self.lower_expr(*spec)?;
                self.finish_op(
                    &expr,
                    Rvalue::PyFormatDynamic {
                        value: formatted,
                        spec: spec_text,
                    },
                )?
            }
            ExprKind::PyListPopAt { list, index } => {
                let index_operand = self.lower_expr(*index)?;
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                let value = Rvalue::PyListPopAt {
                    list: list_operand,
                    index: index_operand,
                };
                let popped = self.finish_op(&expr, value)?;
                self.write_back_mutation_receiver(writeback)?;
                popped
            }
            ExprKind::ListShift { list } => {
                let (list_operand, writeback) = self.lower_mutation_receiver(*list)?;
                self.assign_temp_with_writeback(
                    expr.ty,
                    expr.span,
                    Rvalue::ListShift { list: list_operand },
                    writeback,
                )?
            }
            ExprKind::Method {
                receiver,
                method,
                type_args,
                args,
            } => {
                let receiver_operand = self.lower_expr(*receiver)?;
                let receiver_ty = self.hir_expr(*receiver)?.ty;
                self.lower_method_call(
                    &super::optional_call::MethodCall {
                        method: *method,
                        type_args,
                        args,
                        returns: expr.ty,
                        span: expr.span,
                    },
                    receiver_operand,
                    receiver_ty,
                    self.receiver_reads_through_getter(*receiver),
                )?
            }
            ExprKind::New {
                class,
                type_args,
                args,
            } => {
                let constructor = self.hir_class(*class).and_then(|found| found.constructor);
                let lowered_args = match constructor {
                    Some(function) => self.lower_call_arguments(function, args)?,
                    None => args
                        .iter()
                        .map(|arg| self.lower_expr(*arg))
                        .collect::<Result<Vec<_>, _>>()?,
                };
                let Some(callee_id) = self.resolve_constructor(*class, expr.span)? else {
                    let dest = self.push_temp(expr.ty, expr.span);
                    self.block_mut()?.statements.push(Statement::Assign {
                        dest,
                        value: Rvalue::ExternalClassInstance {
                            class: *class,
                            args: lowered_args,
                        },
                    });
                    let instance = Operand::Copy(Place::Local(dest));
                    self.exprs.insert(expr_id, instance.clone());
                    return Ok(instance);
                };
                let dest = self.push_temp(expr.ty, expr.span);
                let target = self.function.push_block(expr.span);
                self.terminate(Terminator::Call {
                    callee: Callee::Static(callee_id, type_args.clone()),
                    args: lowered_args,
                    dest,
                    target,
                    unwind: self.current_exception_handler(),
                })?;
                self.switch_to(target);
                Operand::Copy(Place::Local(dest))
            }
            ExprKind::BaseConstructorInit {
                base,
                receiver,
                args,
            } => {
                // The receiver leads the argument list, then the base
                // constructor's own arguments; the call answers the
                // (initialised) receiver, which the derived constructor's
                // `this = super-init(this, ..)` then stores.
                let mut lowered_args = vec![self.lower_expr(*receiver)?];
                for arg in args {
                    lowered_args.push(self.lower_expr(*arg)?);
                }
                let callee_id = self.resolve_base_initializer(*base, expr.span)?;
                let dest = self.push_temp(expr.ty, expr.span);
                let target = self.function.push_block(expr.span);
                self.terminate(Terminator::Call {
                    callee: Callee::BaseInit(callee_id),
                    args: lowered_args,
                    dest,
                    target,
                    unwind: self.current_exception_handler(),
                })?;
                self.switch_to(target);
                Operand::Copy(Place::Local(dest))
            }
            ExprKind::Await(future) => {
                let lowered_future = self.lower_expr(*future)?;
                let dest = self.push_temp(expr.ty, expr.span);
                if self.current_exception_handler().is_some() {
                    let target = self.function.push_block(expr.span);
                    self.terminate(Terminator::Await {
                        future: lowered_future,
                        dest,
                        target,
                        unwind: self.current_exception_handler(),
                    })?;
                    self.switch_to(target);
                } else {
                    self.block_mut()?.statements.push(Statement::Assign {
                        dest,
                        value: Rvalue::Await(lowered_future),
                    });
                }
                Operand::Copy(Place::Local(dest))
            }
            ExprKind::Closure(closure) => self.lower_closure_expr(closure, expr.ty, expr.span)?,
            // It runs source code (the function `call`/`apply` resolves to),
            // so inside a `try` it takes the call terminator whose unwind
            // edge reaches the handler, as a dynamic `ClosureCall` does.
            ExprKind::ErasedFunctionMethodCall {
                receiver,
                method,
                args,
            } => {
                let receiver_operand = self.lower_expr(*receiver)?;
                let lowered_args = args
                    .iter()
                    .map(|arg| self.lower_expr(*arg))
                    .collect::<Result<Vec<_>, _>>()?;
                self.place_source_call_op(
                    expr.ty,
                    expr.span,
                    Rvalue::ErasedFunctionMethodCall {
                        receiver: receiver_operand,
                        method: *method,
                        args: lowered_args,
                    },
                )?
            }
            ExprKind::ClosureCall { callee, args } => {
                if let Some(result) =
                    self.lower_optional_closure_call(*callee, args, expr.ty, expr.span)?
                {
                    self.exprs.insert(expr_id, result.clone());
                    return Ok(result);
                }
                let callee_ty = self.hir_expr(*callee)?.ty;
                let super::optional_call::CalledValue {
                    callee: callee_operand,
                    args: lowered_args,
                } = self.lower_called_value(*callee, args, expr.span)?;
                let dest = self.push_temp(expr.ty, expr.span);
                // A throwing callee is routed through the terminator call path so
                // its `?`/unwind is modeled. An optional callee (`f?.(..)` typed
                // `Option<Fn>`) whose inner function throws must take the same
                // path: the emitter's `optional_indirect_call_expr_for_dest`
                // short-circuits an absent callee to `None` while propagating the
                // throw of a present one.
                let inner_throws = match self.krate.types.get(callee_ty) {
                    Some(Type::Function(function)) => function.may_throw,
                    Some(Type::Optional(inner, _)) => matches!(
                        self.krate.types.get(*inner),
                        Some(Type::Function(function)) if function.may_throw
                    ),
                    _ => false,
                };
                // A callee whose value is a promise does not reject at the call:
                // an async function returns its future normally and the rejection
                // surfaces at the `await`, which has its own unwind edge (see the
                // `ExprKind::Await` arm). Routing it through the terminator form
                // would attach the handler to the wrong point.
                let callee_returns_future = |ty| {
                    matches!(
                        self.krate.types.get(ty),
                        Some(Type::Function(function))
                            if function.is_async
                                || matches!(
                                    self.krate.types.get(function.return_ty),
                                    Some(Type::Future(_))
                                )
                    )
                };
                let callee_is_async = match self.krate.types.get(callee_ty) {
                    Some(Type::Optional(inner, _)) => callee_returns_future(*inner),
                    _ => callee_returns_future(callee_ty),
                };
                // Whenever a `try` is active the call needs the unwind-carrying
                // terminator form, not only when the callee type is statically
                // known to throw. A callback parameter of unknown provenance has
                // `may_throw == false` — yet the source wrapped the call in `try`
                // precisely *because* its throw behaviour is not statically
                // known. Taking the statement form there discarded the active
                // handler outright, so `try { cb(..) } catch { .. }` could never
                // observe a callback throw.
                let needs_unwind_edge =
                    !callee_is_async && self.current_exception_handler().is_some();
                if inner_throws || needs_unwind_edge {
                    let target = self.function.push_block(expr.span);
                    self.terminate(Terminator::Call {
                        callee: Callee::Indirect(callee_operand),
                        args: lowered_args,
                        dest,
                        target,
                        unwind: self.current_exception_handler(),
                    })?;
                    self.switch_to(target);
                    let answered = Operand::Copy(Place::Local(dest));
                    self.exprs.insert(expr_id, answered.clone());
                    return Ok(answered);
                }
                self.block_mut()?.statements.push(Statement::Assign {
                    dest,
                    value: Rvalue::ClosureCall {
                        callee: callee_operand,
                        args: lowered_args,
                    },
                });
                Operand::Copy(Place::Local(dest))
            }
            ExprKind::Block(block_id) => {
                // Execute the block's statements in the current control flow,
                // then yield the block's tail expression (or `None`) as the
                // block-expression value. Used by comprehension lowering.
                let tail = self.hir_block(*block_id)?.tail;
                self.lower_block_stmts(*block_id)?;
                // Nothing runs after a block that only raises: what would read
                // its value is lowered where no edge leads.
                if tail.is_none() && self.is_terminated()? {
                    let unreached = self.function.push_block(expr.span);
                    self.switch_to(unreached);
                }
                match tail {
                    Some(tail_expr) => self.lower_expr(tail_expr)?,
                    None => Operand::Const(Constant::None),
                }
            }
            ExprKind::Lambda { .. } => {
                return Err(self.error(
                    "expression kind is not implemented in MIR yet",
                    Some(expr.span),
                ));
            }
            ExprKind::DictAssign {
                target,
                sources,
                merge: smelt_hir::RecordMerge::Literal { own },
            } => self.lower_spread_literal(&expr, (*target, sources, own))?,
            transcribed_op_pattern!() => self.lower_transcribed_op(&expr)?,
        };
        if let Some(erased) = self.body.written_cast(expr_id)
            && let Some(temp) = operand.local()
        {
            let source_ty = self.hir_expr(erased)?.ty;
            self.reads.narrowed.push((temp, source_ty));
        }

        // A place operand is read by whatever consumes it, after every sibling
        // and as often as the consumer spells it. One that may run a getter is
        // read here, once.
        let operand = if matches!(
            operand.place(),
            Some(Place::Field { .. } | Place::Index { .. })
        ) && (self.volatile_locals.is_early_read(self.body.id, expr_id)
            || self.may_run_accessor(&expr.kind)?)
        {
            self.assign_temp(expr.ty, expr.span, Rvalue::Use(operand))?
        } else {
            operand
        };
        self.exprs.insert(expr_id, operand.clone());
        Ok(operand)
    }

    /// The stored local a field read takes its receiver from, when the
    /// receiver is a read of an `unknown | undefined` local at its narrowed
    /// `unknown`; `None` for any other receiver.
    ///
    /// A field read of an erased value erases its base anyway (an absent one
    /// reads as `undefined`), so the unwrap [`Self::local_read`] would spill
    /// for the narrowing is not a value of its own: `constructor.prototype`
    /// after `typeof constructor === "function"` reads the field off the
    /// stored local. A volatile local keeps its per-evaluation snapshot.
    fn erased_optional_field_base(&self, receiver: ExprId) -> Result<Option<Operand>, LowerError> {
        let receiver_expr = self.hir_expr(receiver)?.clone();
        let ExprKind::Local(local) = receiver_expr.kind else {
            return Ok(None);
        };
        if self.volatile_locals.contains(self.body.id, local)
            || !matches!(self.krate.types.get(receiver_expr.ty), Some(Type::Unknown))
        {
            return Ok(None);
        }
        let Some(local_id) = self.locals.get(&local).copied() else {
            return Ok(None);
        };
        let stored_ty = self.mir_local(local_id)?.ty;
        Ok(matches!(self.krate.types.get(stored_ty), Some(Type::Optional(inner, _)) if *inner == receiver_expr.ty)
            .then_some(Operand::Copy(Place::Local(local_id))))
    }

    /// The operand reading HIR local `local` at the type of `expr`.
    fn local_read(
        &mut self,
        local: smelt_hir::LocalId,
        expr: &Expr,
    ) -> Result<Operand, LowerError> {
        let local_id = self.locals.get(&local).copied().ok_or_else(|| {
            self.error(
                "local expression references an unknown local",
                Some(expr.span),
            )
        })?;
        let operand = Operand::Copy(Place::Local(local_id));
        let local_ty = self.mir_local(local_id)?.ty;
        // A read narrowed to `None` (`if (!r) return r;` with `r: T | null`
        // and `T` always truthy, or `if (r === null)`) can only see the
        // absent value, so it IS that constant. Copying the `Option<T>`
        // local instead kept the payload type `T` in the read: returned where
        // `Option<U>` is declared, it needed a `T` -> `U` conversion that a
        // generic `T`/`U` cannot have.
        if matches!(self.krate.types.get(local_ty), Some(Type::Optional(..)))
            && matches!(self.krate.types.get(expr.ty), Some(Type::None(_)))
        {
            return Ok(Operand::Const(lower_literal(&smelt_hir::Literal::None)));
        }
        // A read narrowed to the payload of a local holding optional layers
        // (`if (x) x.length` on a `T | null | undefined`). The temporary at
        // the narrowed type is where the emitter unwraps the `Option`s. A
        // read narrowed to fewer layers but still optional (`x !== null`
        // leaves `T | undefined`) reads the local itself; its consumer
        // reshapes it at the use, with no extra binding.
        if self.drops_absence(local_ty, expr.ty)
            || matches!(self.krate.types.get(local_ty), Some(Type::Optional(inner, _)) if *inner == expr.ty)
        {
            let dest = self.push_temp(expr.ty, expr.span);
            self.block_mut()?.statements.push(Statement::Assign {
                dest,
                value: Rvalue::Use(operand),
            });
            // A closure may have made it absent since the test.
            if self.volatile_locals.contains(self.body.id, local) {
                self.reads.narrowed.push((dest, local_ty));
            }
            return Ok(Operand::Copy(Place::Local(dest)));
        }
        Ok(operand)
    }

    /// Whether a read at `read_ty` of a value of `stored_ty` leaves out its
    /// absent cases (`T | null | undefined` read at `T`).
    fn drops_absence(&self, stored_ty: TypeId, read_ty: TypeId) -> bool {
        matches!(self.krate.types.get(stored_ty), Some(Type::Optional(..)))
            && !matches!(self.krate.types.get(read_ty), Some(Type::Optional(..)))
            && peel_optional(&self.krate.types, stored_ty).0 == read_ty
    }

    /// The arguments of a call to the source function `function`.
    fn lower_call_arguments(
        &mut self,
        function: smelt_hir::ItemId,
        args: &[ExprId],
    ) -> Result<Vec<Operand>, LowerError> {
        let mut lowered = Vec::with_capacity(args.len());
        for (position, arg) in args.iter().enumerate() {
            let operand = match self.unwrapped_by_parameter(function, position, *arg)? {
                Some(stored) => stored,
                None => self.lower_expr(*arg)?,
            };
            lowered.push(operand);
        }
        Ok(lowered)
    }

    /// The optional local that argument `arg` of `function` reads narrowed to
    /// its payload, when the parameter takes the bare payload.
    ///
    /// The argument's conversion to the parameter then unwraps the optional
    /// itself (`f(x.expect(..))`), so the payload needs no binding of its own.
    /// A parameter that can hold an absent value converts one differently from
    /// the payload, and a receiver is borrowed rather than converted: those
    /// take the narrowed value [`Self::local_read`] binds.
    fn unwrapped_by_parameter(
        &self,
        function: smelt_hir::ItemId,
        position: usize,
        arg: ExprId,
    ) -> Result<Option<Operand>, LowerError> {
        let arg_expr = self.hir_expr(arg)?;
        let ExprKind::Local(local) = arg_expr.kind else {
            return Ok(None);
        };
        let smelt_hir::Item::Function(callee) = self.hir_item(function)? else {
            return Ok(None);
        };
        let Some(param) = callee.params.get(position) else {
            return Ok(None);
        };
        // A function value keeps its own argument rules (it may be borrowed).
        let takes_payload = !matches!(
            self.krate.types.get(param.ty),
            None | Some(
                Type::Unknown
                    | Type::TypeParam { .. }
                    | Type::Union(_)
                    | Type::Mapped(_)
                    | Type::Optional(..)
                    | Type::None(_)
                    | Type::Function(_)
            )
        );
        let is_receiver = self.krate.symbols.get(param.name) == Some("this");
        // An absent argument of a parameter with a default means the default,
        // which the presence proven here rules out.
        let may_be_omitted = callee
            .required_params
            .is_some_and(|required| position >= required);
        if !takes_payload
            || is_receiver
            || may_be_omitted
            || callee.rest == Some(position)
            || self.volatile_locals.contains(self.body.id, local)
        {
            return Ok(None);
        }
        let Some(stored) = self.locals.get(&local).copied() else {
            return Ok(None);
        };
        Ok(self
            .drops_absence(self.mir_local(stored)?.ty, arg_expr.ty)
            .then_some(Operand::Copy(Place::Local(stored))))
    }

    /// Resolve a mutable-global HIR item to its `Mir::globals` index.
    fn global_index(&self, item: smelt_hir::ItemId, span: Span) -> Result<u32, LowerError> {
        self.global_ids.get(&item).copied().ok_or_else(|| {
            self.error(
                "mutable-global reference does not resolve to a lowered global",
                Some(span),
            )
        })
    }

    /// Lowers a callee expression to a MIR callee.
    pub(super) fn lower_callee(&self, expr_id: ExprId) -> Result<Callee, LowerError> {
        let expr = self.hir_expr(expr_id)?.clone();
        let ExprKind::Item(item_id, type_args) = expr.kind else {
            return Err(self.error(
                "only direct item calls can lower to MIR yet",
                Some(expr.span),
            ));
        };
        let item = self.hir_item(item_id)?;
        let smelt_hir::Item::Function(function) = item else {
            return Err(self.error(
                "only function item calls can lower to MIR yet",
                Some(expr.span),
            ));
        };
        let Some(name) = self.krate.symbols.get(function.name) else {
            return Err(self.error("callee has an unknown symbol", Some(expr.span)));
        };
        let console = match name {
            smelt_hir::CONSOLE_LOG_SYMBOL => Some((false, ConsoleArgs::Printed)),
            smelt_hir::CONSOLE_ERROR_SYMBOL => Some((true, ConsoleArgs::Printed)),
            smelt_hir::CONSOLE_FORMAT_SYMBOL => Some((false, ConsoleArgs::Format)),
            smelt_hir::CONSOLE_ERROR_FORMAT_SYMBOL => Some((true, ConsoleArgs::Format)),
            smelt_hir::CONSOLE_SPREAD_SYMBOL => Some((false, ConsoleArgs::Spread)),
            smelt_hir::CONSOLE_ERROR_SPREAD_SYMBOL => Some((true, ConsoleArgs::Spread)),
            _ => None,
        };
        if let Some((stderr, args)) = console {
            Ok(Callee::Builtin(BuiltinFn::ConsoleLog {
                absent: AbsentSpelling::of(self.source_language(expr.span)),
                stderr,
                args,
            }))
        } else if name == smelt_hir::CONSOLE_WRITE_SYMBOL {
            Ok(Callee::Builtin(BuiltinFn::ConsoleWrite))
        } else if name == smelt_hir::CONSOLE_ERROR_WRITE_SYMBOL {
            Ok(Callee::Builtin(BuiltinFn::ConsoleErrorWrite))
        } else if name == smelt_hir::PANIC_THROW_SYMBOL {
            Ok(Callee::Builtin(BuiltinFn::PanicThrow))
        } else if name == smelt_hir::ADD_PROTOTYPE_MEMBER_SYMBOL {
            Ok(Callee::Builtin(BuiltinFn::AddPrototypeMember))
        } else if name == smelt_hir::REMOVE_PROTOTYPE_MEMBER_SYMBOL {
            Ok(Callee::Builtin(BuiltinFn::RemovePrototypeMember))
        } else if name == smelt_hir::LISTED_PROTOTYPE_MEMBERS_SYMBOL {
            Ok(Callee::Builtin(BuiltinFn::ListedPrototypeMembers))
        } else if let Some(function_id) = self.item_functions.get(&item_id).copied() {
            Ok(Callee::Static(function_id, type_args))
        } else {
            Err(self.error(
                format!("function `{name}` is not resolvable to MIR yet"),
                Some(expr.span),
            ))
        }
    }

    /// Resolves a class constructor to its function ID.
    pub(super) fn resolve_constructor(
        &self,
        class: Symbol,
        span: Span,
    ) -> Result<Option<FuncId>, LowerError> {
        for item in &self.krate.items {
            if let smelt_hir::Item::Class(class_item) = item
                && class_item.name == class
            {
                if matches!(class_item.kind, smelt_hir::ClassKind::Abstract) {
                    let name = self.krate.symbols.get(class).unwrap_or("<unknown>");
                    return Err(self.error(
                        format!("abstract class `{name}` cannot be constructed"),
                        Some(span),
                    ));
                }
                if let Some(constructor) = class_item.constructor
                    && let Some(func) = self.item_functions.get(&constructor)
                {
                    return Ok(Some(*func));
                }
            }
        }
        if self
            .krate
            .types
            .all()
            .iter()
            .any(|ty| matches!(ty, Type::Class { name, .. } if *name == class))
        {
            return Ok(None);
        }
        let name = self.krate.symbols.get(class).unwrap_or("<unknown>");
        Err(self.error(
            format!("class `{name}` has no resolvable constructor"),
            Some(span),
        ))
    }

    /// The HIR class named `name`.
    pub(super) fn hir_class(&self, name: Symbol) -> Option<&smelt_hir::Class> {
        self.krate.items.iter().find_map(|item| {
            if let smelt_hir::Item::Class(found) = item
                && found.name == name
            {
                Some(found.as_ref())
            } else {
                None
            }
        })
    }

    /// The method resolution order of class `class` (C3 over every program
    /// base; the base chain under single inheritance).
    pub(super) fn class_mro(&self, class: Symbol) -> Vec<Symbol> {
        // A chain of single bases is its own MRO; only a class with several
        // bases needs the C3 merge.
        let mut chain = vec![class];
        let mut current = self.hir_class(class);
        while let Some(found) = current {
            if !found.extra_bases.is_empty() {
                chain.clear();
                break;
            }
            match found.base {
                Some(base) if !chain.contains(&base) => {
                    chain.push(base);
                    current = self.hir_class(base);
                }
                Some(_) | None => break,
            }
        }
        if !chain.is_empty() {
            return chain;
        }
        let bases_of = |name: Symbol| {
            self.hir_class(name)
                .map_or_default(smelt_hir::Class::program_bases)
        };
        smelt_hir::mro::linearize(class, &bases_of).unwrap_or_else(|_| vec![class])
    }

    /// Returns whether reading `receiver` runs a source getter.
    ///
    /// A member read `obj.x` where `x` is a class accessor (`get x() { .. }`,
    /// recorded as a [`smelt_hir::Descriptor`] with a getter on `obj`'s class
    /// or one of its bases) is a CALL, not a storage read: the place
    /// `obj.field(x)` is emitted as `obj.__smelt_get_x()` every time it is
    /// read. JavaScript evaluates a method-call receiver exactly once, so a
    /// caller that already materialized such a receiver must pass that local
    /// instead of re-reading the place — otherwise `c.req.header(..)` runs the
    /// getter twice and any side effect in it (a counter, a lazily-built
    /// cache) is observed twice.
    /// The instance getter function behind `object.field`, when the field is
    /// a getter-backed descriptor of the object's class or one of its bases.
    pub(super) fn getter_function_of_field(&self, object: ExprId, field: Symbol) -> Option<FuncId> {
        let object_expr = self.hir_expr(object).ok()?;
        let Some(Type::Class { name, .. }) = self.krate.types.get(object_expr.ty) else {
            return None;
        };
        let getter = self.getter_of_class(*name, field)?;
        self.item_functions.get(&getter).copied()
    }

    /// The getter that a read of `field` on an instance of `class` runs, its own
    /// or an inherited one.
    pub(super) fn getter_of_class(
        &self,
        class: Symbol,
        field: Symbol,
    ) -> Option<smelt_hir::ItemId> {
        for class_name in self.class_mro(class) {
            let class_item = self.krate.items.iter().find_map(|item| {
                if let smelt_hir::Item::Class(class_item) = item
                    && class_item.name == class_name
                {
                    Some(class_item)
                } else {
                    None
                }
            })?;
            if let Some(getter) = class_item.descriptors.iter().find_map(|descriptor| {
                (descriptor.name == field && !descriptor.is_static)
                    .then_some(descriptor.getter)
                    .flatten()
            }) {
                return Some(getter);
            }
            if class_item.fields.iter().any(|item| item.name == field) {
                return None;
            }
        }
        None
    }

    /// The instance setter function behind a store to `object.field`, when
    /// the field is a setter-backed descriptor of the object's class or one
    /// of its bases (the counterpart of [`Self::getter_function_of_field`]).
    pub(super) fn setter_function_of_field(
        &self,
        object: ExprId,
        field: Symbol,
    ) -> Option<(FuncId, TypeId)> {
        let object_expr = self.hir_expr(object).ok()?;
        let Some(Type::Class { name, .. }) = self.krate.types.get(object_expr.ty) else {
            return None;
        };
        let (setter, function) = self.setter_of_class(*name, field)?;
        let id = self.item_functions.get(&setter).copied()?;
        Some((id, function.return_ty))
    }

    /// The setter that a store to `field` on an instance of `class` runs, its own
    /// or an inherited one.
    pub(super) fn setter_of_class(
        &self,
        class: Symbol,
        field: Symbol,
    ) -> Option<(smelt_hir::ItemId, &smelt_hir::Function)> {
        for class_name in self.class_mro(class) {
            let class_item = self.krate.items.iter().find_map(|item| {
                if let smelt_hir::Item::Class(class_item) = item
                    && class_item.name == class_name
                {
                    Some(class_item)
                } else {
                    None
                }
            })?;
            if let Some(setter) = class_item.descriptors.iter().find_map(|descriptor| {
                (descriptor.name == field && !descriptor.is_static)
                    .then_some(descriptor.setter)
                    .flatten()
            }) {
                let smelt_hir::Item::Function(function) = self.hir_item(setter).ok()? else {
                    return None;
                };
                return Some((setter, function));
            }
            if class_item.fields.iter().any(|item| item.name == field) {
                return None;
            }
        }
        None
    }

    pub(super) fn receiver_reads_through_getter(&self, receiver: ExprId) -> bool {
        let Ok(receiver_expr) = self.hir_expr(receiver) else {
            return false;
        };
        let ExprKind::Field {
            receiver: object,
            field,
        } = &receiver_expr.kind
        else {
            return false;
        };
        let Ok(object_expr) = self.hir_expr(*object) else {
            return false;
        };
        let Some(Type::Class { name, .. }) = self.krate.types.get(object_expr.ty) else {
            return false;
        };
        for class_name in self.class_mro(*name) {
            let Some(class_item) = self.krate.items.iter().find_map(|item| {
                if let smelt_hir::Item::Class(class_item) = item
                    && class_item.name == class_name
                {
                    Some(class_item)
                } else {
                    None
                }
            }) else {
                return false;
            };
            if class_item.descriptors.iter().any(|descriptor| {
                descriptor.name == *field && descriptor.getter.is_some() && !descriptor.is_static
            }) {
                return true;
            }
            if class_item.fields.iter().any(|item| item.name == *field) {
                return false;
            }
        }
        false
    }

    /// Resolves the constructor a derived `super(..)` runs as an initializer.
    ///
    /// Unlike [`Self::resolve_constructor`], an ABSTRACT base is accepted: it is
    /// never constructed on its own here, only its initialization runs over a
    /// concrete derived instance — exactly what `super(..)` to an abstract base
    /// does in TypeScript.
    pub(super) fn resolve_base_initializer(
        &self,
        base: Symbol,
        span: Span,
    ) -> Result<FuncId, LowerError> {
        self.krate
            .items
            .iter()
            .find_map(|item| match item {
                smelt_hir::Item::Class(class_item) if class_item.name == base => class_item
                    .constructor
                    .and_then(|constructor| self.item_functions.get(&constructor).copied()),
                smelt_hir::Item::Function(_)
                | smelt_hir::Item::Class(_)
                | smelt_hir::Item::Interface(_)
                | smelt_hir::Item::TypeAlias(_)
                | smelt_hir::Item::Const(_)
                | smelt_hir::Item::MutableGlobal(_) => None,
            })
            .ok_or_else(|| {
                let name = self.krate.symbols.get(base).unwrap_or("<unknown>");
                self.error(
                    format!("base class `{name}` has no constructor to run for `super(..)`"),
                    Some(span),
                )
            })
    }

    /// The class or interface bounding `receiver_ty`, when it is a type
    /// parameter in scope with such a bound (see
    /// [`LoweringCtx::type_param_bounds`]).
    ///
    /// A member access on such a receiver is typed by the bound in HIR and
    /// lowers to `Rvalue::BoundField` / `Rvalue::BoundMethod`.
    pub(super) fn type_param_bound(&self, receiver_ty: TypeId) -> Option<Symbol> {
        let Some(Type::TypeParam { name }) = self.krate.types.get(receiver_ty) else {
            return None;
        };
        self.type_param_bounds.get(name).copied()
    }

    /// Whether `kind` reads a property of a type parameter's bound. What its getter
    /// answers is a value of its own, never a place to write to.
    pub(super) fn is_bound_property(&self, kind: &ExprKind) -> Result<bool, LowerError> {
        let ExprKind::Field { receiver, field } = kind else {
            return Ok(false);
        };
        let bound = self.type_param_bound(self.hir_expr(*receiver)?.ty);
        Ok(bound.is_some_and(|class| self.getter_of_class(class, *field).is_some()))
    }

    /// The read of `field` through `bound`: a property of the bound is a call of its
    /// getter, which each class may define again and which can raise.
    pub(super) fn bound_read(&self, receiver: Operand, bound: Symbol, field: Symbol) -> Rvalue {
        let getter = self.getter_of_class(bound, field).and_then(|getter| {
            let smelt_hir::Item::Function(function) = self.hir_item(getter).ok()? else {
                return None;
            };
            Some(function.name)
        });
        match getter {
            Some(method) => Rvalue::BoundMethod {
                receiver,
                bound,
                method,
                type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
                args: Vec::new(),
            },
            None => Rvalue::BoundField {
                receiver,
                bound,
                field,
            },
        }
    }

    /// Resolves a method call to its function ID based on the receiver type.
    pub(super) fn resolve_method(
        &self,
        receiver_ty: TypeId,
        method: Symbol,
        span: Span,
    ) -> Result<FuncId, LowerError> {
        let Some(Type::Class { name, .. }) = self.krate.types.get(receiver_ty) else {
            return Err(self.error("method receiver must be a class value", Some(span)));
        };
        self.resolve_method_on_class(*name, method, span)
    }

    /// Resolves a method call along the class's method resolution order
    /// (its base chain under single inheritance).
    pub(super) fn resolve_method_on_class(
        &self,
        class: Symbol,
        method: Symbol,
        span: Span,
    ) -> Result<FuncId, LowerError> {
        for ancestor in self.class_mro(class) {
            for item in &self.krate.items {
                if let smelt_hir::Item::Class(class_item) = item
                    && class_item.name == ancestor
                {
                    for method_item in &class_item.methods {
                        if let smelt_hir::Item::Function(function) = self.hir_item(*method_item)?
                            && function.name == method
                            && let Some(func) = self.item_functions.get(method_item)
                        {
                            return Ok(*func);
                        }
                    }
                }
            }
        }
        let method_name = self.krate.symbols.get(method).unwrap_or("<unknown>");
        Err(self.error(
            format!("class method `{method_name}` is not resolvable"),
            Some(span),
        ))
    }

    /// Materializes an `Rvalue` into a fresh temporary and returns an operand reading it.
    ///
    /// This captures the shape shared by the large majority of `lower_expr` arms:
    /// allocate a temp of the expression's type, push a `Statement::Assign` that
    /// stores `value` into it, and hand back `Operand::Copy` of the temp. Each arm
    /// only has to build its `Rvalue`; the temp bookkeeping lives here.
    /// Lower `optional ?? fallback` with the fallback evaluated only when it
    /// is selected, or answer `None` to keep the single-rvalue form.
    ///
    /// JavaScript's `??` short-circuits: `res ?? this.#notFoundHandler(c)`
    /// calls the handler only for a nullish `res`. The single
    /// [`Rvalue::OptionalCoalesce`] takes both operands already lowered, so
    /// every statement of the fallback ran unconditionally — Hono's dispatch
    /// rendered a full not-found response on every request it had already
    /// answered. When the fallback can do work
    /// ([`Self::hir_expr_is_eager_safe`] is false) this lowers
    ///
    /// ```text
    /// if optional == absent { dest = fallback }
    /// else                  { dest = optional }
    /// ```
    ///
    /// with the fallback lowered inside the first arm only. The second is a plain
    /// read, which the emitter narrows (`Optional<T>` to `T` or to the erased
    /// value, or the value as is). Where the result is wider than `T` (the union
    /// `T | F`), it reads the `T` first, which then enters the result as itself.
    /// An element whose type has no absence is read as an optional one
    /// ([`Self::lower_tested_element`]). A value of a type that has none is tested
    /// where it is stored: only a hole of a `number[]` is missing.
    ///
    /// `absent` names the operation: `null` (either absence) for `??`,
    /// `undefined` for a parameter default. `selected` is the operand tested, as
    /// written and as lowered, and whether it is such an element.
    fn lower_short_circuit_coalesce(
        &mut self,
        selected: (ExprId, &Operand, bool),
        fallback: ExprId,
        absent: &Constant,
        expr: &Expr,
    ) -> Result<Option<Operand>, LowerError> {
        let (ty, span) = (expr.ty, expr.span);
        let (written, optional, is_element) = selected;
        if !is_element && self.fallback_can_run_early(written, fallback)? {
            return Ok(None);
        }
        // The present arm of an erased result erases the value it reads.
        let erases = self.krate.types.get(ty) == Some(&Type::Unknown);
        // Only a stored value is read twice (by the test and by an arm) for free,
        // and so never moved.
        let (read, optional_ty) = match optional {
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => (
                Operand::Copy(Place::Local(*local)),
                self.mir_local(*local)?.ty,
            ),
            Operand::Copy(Place::Field { .. }) => (optional.clone(), self.hir_expr(written)?.ty),
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => return Ok(None),
        };
        let optional_shape = self.krate.types.get(optional_ty);
        // The type the present arm reads before the value enters a wider result.
        let mut narrowed = None;
        if is_element {
            let element_ty = self.hir_expr(written)?.ty;
            narrowed = (element_ty != ty && !erases).then_some(element_ty);
        } else if let Some(Type::Optional(inner, _)) = optional_shape {
            if !(*inner == ty || optional_ty == ty || erases) {
                let base = peel_optional(&self.krate.types, optional_ty).0;
                if self.krate.types.get(base) == Some(&Type::Unknown) {
                    return Ok(None);
                }
                narrowed = (base != ty).then_some(base);
            }
        } else if !has_no_absence(optional_shape)
            && (optional_shape != Some(&Type::Unknown) || !erases)
        {
            return Ok(None);
        }
        let bool_ty = self.loop_bool_ty;
        let cond = self.assign_temp(
            bool_ty,
            span,
            Rvalue::Binary {
                op: if matches!(absent, Constant::Undefined) {
                    BinOp::JsStrictEq
                } else {
                    BinOp::Eq
                },
                lhs: read.clone(),
                rhs: Operand::Const(absent.clone()),
            },
        )?;
        let dest = self.push_temp(ty, span);
        let nullish_block = self.function.push_block(span);
        let present_block = self.function.push_block(span);
        self.terminate(Terminator::Switch {
            cond,
            then_block: nullish_block,
            else_block: present_block,
        })?;

        self.switch_to(nullish_block);
        let lowered_fallback = self.lower_expr(fallback)?;
        self.block_mut()?.statements.push(Statement::Assign {
            dest,
            value: Rvalue::Use(lowered_fallback),
        });
        let nullish_tail = self
            .block()?
            .terminator
            .is_none()
            .then_some(self.current_block);

        self.switch_to(present_block);
        let present = match narrowed {
            Some(base) => self.assign_temp(base, span, Rvalue::Use(read))?,
            None => read,
        };
        self.block_mut()?.statements.push(Statement::Assign {
            dest,
            value: Rvalue::Use(present),
        });
        let present_tail = self.current_block;

        // Allocated after both arms, as `ExprKind::Conditional` does, so every
        // `goto join_block` is a forward edge for the Rust emitter.
        let join_block = self.function.push_block(span);
        if let Some(tail) = nullish_tail {
            self.switch_to(tail);
            self.terminate(Terminator::Goto(join_block))?;
        }
        self.switch_to(present_tail);
        self.terminate(Terminator::Goto(join_block))?;
        self.switch_to(join_block);
        Ok(Some(Operand::Copy(Place::Local(dest))))
    }

    /// Whether nothing tells when `fallback` is evaluated, after `selected` was.
    fn fallback_can_run_early(
        &self,
        selected: ExprId,
        fallback: ExprId,
    ) -> Result<bool, LowerError> {
        let passed = self.checks_passed_by(selected)?;
        self.hir_expr_is_eager_safe_after(fallback, &passed)
    }

    /// The element `selected` names, read as an optional value, when its own type
    /// has no absence and `fallback` has to wait for the test of it.
    ///
    /// `counts[key]` is a `number` whether the key is there or not. Held in a
    /// temporary of that type a missing one is a `0`, which no test can tell from a
    /// stored `0`.
    fn lower_tested_element(
        &mut self,
        selected: ExprId,
        fallback: ExprId,
    ) -> Result<Option<Operand>, LowerError> {
        let element = self.hir_expr(selected)?.clone();
        let ExprKind::Index { receiver, index } = element.kind else {
            return Ok(None);
        };
        let Some(optional_ty) = self.element_absences.get(&element.ty).copied() else {
            return Ok(None);
        };
        let receiver_ty = self.hir_expr(receiver)?.ty;
        let names_a_field = self.krate.reads_a_named_field(receiver_ty, element.ty);
        let is_held = self.volatile_locals.is_early_read(self.body.id, selected);
        if names_a_field || !is_held && self.fallback_can_run_early(selected, fallback)? {
            return Ok(None);
        }
        let read = self.lower_indexed_receiver(receiver, index)?;
        let from_end = matches!(
            self.negative_index_policy(element.span),
            NegativeIndex::FromEnd
        );
        self.assign_temp(
            optional_ty,
            element.span,
            Rvalue::OptionalIndex {
                receiver: read.receiver,
                index: read.index,
                from_end,
            },
        )
        .map(Some)
    }

    /// The value of `expr`, which is that of the first of `arms` where `cond`
    /// holds and of the second where it does not. An arm without an expression
    /// answers `cond` itself.
    fn lower_branch(
        &mut self,
        cond: ExprId,
        arms: [Option<ExprId>; 2],
        expr: &Expr,
    ) -> Result<Operand, LowerError> {
        let cond_operand = self.lower_expr(cond)?;
        let dest = self.push_temp(expr.ty, expr.span);
        let then_block = self.function.push_block(expr.span);
        let else_block = self.function.push_block(expr.span);
        self.terminate(Terminator::Switch {
            cond: cond_operand,
            then_block,
            else_block,
        })?;
        // Where each arm falls through, if it does not diverge.
        let mut tails = Vec::with_capacity(arms.len());
        for ((block, holds), arm) in [(then_block, true), (else_block, false)]
            .into_iter()
            .zip(arms)
        {
            self.switch_to(block);
            let value = match arm {
                Some(value) => self.lower_expr(value)?,
                None => Operand::Const(Constant::Bool(holds)),
            };
            self.block_mut()?.statements.push(Statement::Assign {
                dest,
                value: Rvalue::Use(value),
            });
            if self.block()?.terminator.is_none() {
                tails.push(self.current_block);
            }
        }
        // Allocated after both arms, so that its id ranks above every block an
        // arm added (an arm may be a branch itself): the emitter takes a `goto`
        // to a lower id for a loop's back edge.
        let join_block = self.function.push_block(expr.span);
        for tail in tails {
            self.switch_to(tail);
            self.terminate(Terminator::Goto(join_block))?;
        }
        self.switch_to(join_block);
        Ok(Operand::Copy(Place::Local(dest)))
    }

    /// Whether evaluating `expr_id` eagerly is unobservable: it reads values
    /// and builds literals, calls nothing, and asserts nothing that can fail.
    ///
    /// The whitelist is deliberately small; anything outside it (a call, a
    /// method, a construction, a block) counts as work that a short-circuiting
    /// operator must not perform when its operand is not selected.
    fn hir_expr_is_eager_safe(&self, expr_id: ExprId) -> Result<bool, LowerError> {
        self.hir_expr_is_eager_safe_after(expr_id, &[])
    }

    /// The locals whose presence evaluating `expr_id` has always checked: the `m`
    /// of `m![k]`, where `k` calls nothing that could replace it.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every expression kind not named here checks no local for certain"
    )]
    fn checks_passed_by(&self, expr_id: ExprId) -> Result<Vec<smelt_hir::LocalId>, LowerError> {
        let mut passed = Vec::new();
        let mut next = Some(expr_id);
        while let Some(at) = next {
            next = match self.hir_expr(at)?.kind {
                ExprKind::TypeAssert { value } | ExprKind::PresentValue { value, .. } => {
                    if let ExprKind::Local(local) = self.hir_expr(value)?.kind {
                        passed.push(local);
                    }
                    Some(value)
                }
                ExprKind::Field { receiver, .. } => Some(receiver),
                ExprKind::Index {
                    receiver, index, ..
                } if self.hir_expr_is_eager_safe(index)? => Some(receiver),
                _ => None,
            };
        }
        Ok(passed)
    }

    /// [`Self::hir_expr_is_eager_safe`] where the presence of each of `passed` was
    /// checked just before: asserting it again cannot fail.
    fn hir_expr_is_eager_safe_after(
        &self,
        expr_id: ExprId,
        passed: &[smelt_hir::LocalId],
    ) -> Result<bool, LowerError> {
        let expr = self.hir_expr(expr_id)?;
        let kind = expr.kind.clone();
        // A getter is code of the program, which runs only where it is read.
        if self.may_run_accessor(&kind)? || self.may_run_untold_getter(&kind)? {
            return Ok(false);
        }
        let checked = |value: ExprId| -> Result<bool, LowerError> {
            Ok(
                matches!(self.hir_expr(value)?.kind, ExprKind::Local(local) if passed.contains(&local)),
            )
        };
        if let ExprKind::PresentValue { value, .. } = kind {
            return checked(value);
        }
        // An assertion that narrows an absent or erased value (`b!`, `x as T`
        // over `unknown`) is a runtime check that can fail, not a free read.
        if let ExprKind::TypeAssert { value } = kind {
            let from = self.hir_expr(value)?.ty;
            if from != expr.ty
                && !checked(value)?
                && matches!(
                    self.krate.types.get(from),
                    Some(Type::Optional(..) | Type::Unknown | Type::Union(_))
                )
            {
                return Ok(false);
            }
        }
        // A member of an erased value: the read throws when the value is
        // absent (`x && !!x[k]`).
        if let ExprKind::Field { receiver, .. } | ExprKind::Index { receiver, .. } = kind
            && self
                .volatile_locals
                .erased_receivers()
                .member_read_can_throw(&self.krate.types, self.hir_expr(receiver)?.ty)
        {
            return Ok(false);
        }
        let leaf_or_read = matches!(
            kind,
            ExprKind::Literal(_)
                | ExprKind::Local(_)
                | ExprKind::Item(_, _)
                | ExprKind::GlobalGet { .. }
                | ExprKind::Closure(_)
                | ExprKind::Lambda { .. }
                | ExprKind::Field { .. }
                | ExprKind::OptionalField { .. }
                | ExprKind::Index { .. }
                | ExprKind::OptionalIndex { .. }
                | ExprKind::TypeAssert { .. }
                | ExprKind::UnknownCast { .. }
                | ExprKind::ListLit(_)
                | ExprKind::TupleLit(_)
                | ExprKind::DictLit(_)
                | ExprKind::SetLit(_)
                | ExprKind::BinOp { .. }
                | ExprKind::UnaryOp { .. }
                | ExprKind::Conditional { .. }
                | ExprKind::OptionalCoalesce { .. }
                | ExprKind::OptionalDefault { .. }
                | ExprKind::Len { .. }
        );
        if !leaf_or_read {
            return Ok(false);
        }
        let mut children = Vec::new();
        // The mapper is used only to visit the children; its rebuilt kind is
        // discarded.
        drop(kind.try_map_child_exprs(&mut |child| {
            children.push(child);
            Ok::<_, ()>(child)
        }));
        for child in children {
            if !self.hir_expr_is_eager_safe_after(child, passed)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Assign `value` to a fresh temporary of type `ty` in the current block
    /// and return an operand reading it.
    pub(super) fn assign_temp(
        &mut self,
        ty: TypeId,
        span: Span,
        value: Rvalue,
    ) -> Result<Operand, LowerError> {
        let dest = self.push_temp(ty, span);
        self.block_mut()?
            .statements
            .push(Statement::Assign { dest, value });
        Ok(Operand::Copy(Place::Local(dest)))
    }

    /// Like [`Self::assign_temp`] but flushes a mutable-receiver writeback afterwards.
    ///
    /// Collection-mutation arms (list push/pop/sort, and so on) lower their receiver
    /// through [`Self::lower_mutation_receiver`], which may hand back a `writeback`
    /// that must be replayed once the mutation statement has been emitted. Keeping
    /// that ordering here lets those arms stay a single call.
    pub(super) fn assign_temp_with_writeback(
        &mut self,
        ty: TypeId,
        span: Span,
        value: Rvalue,
        writeback: Option<MutationWriteback>,
    ) -> Result<Operand, LowerError> {
        let operand = self.assign_temp(ty, span, value)?;
        self.write_back_mutation_receiver(writeback)?;
        Ok(operand)
    }

    /// Lowers a mutable collection receiver and records non-local place writeback.
    pub(super) fn lower_mutation_receiver(
        &mut self,
        expr_id: ExprId,
    ) -> Result<LoweredMutationReceiver, LowerError> {
        let expr = self.hir_expr(expr_id)?.clone();
        // The mutation has to reach the local, so this is no read to snapshot,
        // unless a later operand replaces the object the local holds.
        if let ExprKind::Local(local) = expr.kind
            && !self.volatile_locals.is_replaced(self.body.id, expr_id)
        {
            return Ok((self.local_read(local, &expr)?, None));
        }
        if !matches!(
            expr.kind,
            ExprKind::Field { .. }
                | ExprKind::Index { .. }
                | ExprKind::TupleIndex { .. }
                | ExprKind::TypeAssert { .. }
                | ExprKind::UnknownCast { .. }
                | ExprKind::PresentValue { .. }
        ) || !self.asserted_place_root(expr_id)?
            || self.is_bound_property(&expr.kind)?
        {
            return Ok((self.lower_expr(expr_id)?, None));
        }

        let (place, writebacks) = self.lower_mutated_place(expr_id)?;
        // A bare local is mutated in place -- unless the receiver ASSERTS it
        // at another type (`callbacks.push(..)` on an `Optional<List<T>>` local
        // proved present), in which case it takes the copy-and-write-back
        // route below like any projection, so the mutation runs on a value of
        // the asserted type.
        if let Place::Local(local) = place
            && usize::try_from(local.0)
                .ok()
                .and_then(|index| self.function.locals.get(index))
                .is_none_or(|decl| decl.ty == expr.ty)
        {
            return Ok((Operand::Copy(place), None));
        }

        // A field of a record in a module slot (`config.items.push(1)`) is read
        // the way any read of it is, out of the cell; the write back below
        // stores it into the cell again. A field projection evaluates nothing,
        // so reading it a second time runs no code twice.
        let local = if matches!(
            place,
            Place::Global {
                projection: crate::GlobalProjection::Field(_),
                ..
            }
        ) {
            let read = self.lower_expr(expr_id)?;
            let local = self.push_temp(expr.ty, expr.span);
            self.block_mut()?.statements.push(Statement::Assign {
                dest: local,
                value: Rvalue::Use(read),
            });
            local
        } else {
            self.mutated_place_copy(&expr, &place)?
        };
        // The place's own type, when the receiver asserts another one.
        let mut place_expr = &expr;
        while let ExprKind::TypeAssert { value }
        | ExprKind::UnknownCast { value, .. }
        | ExprKind::MethodReceiver {
            receiver: value, ..
        }
        | ExprKind::PresentValue { value, .. } = &place_expr.kind
        {
            place_expr = self.hir_expr(*value)?;
        }
        let asserted_from = Some(place_expr.ty).filter(|ty| *ty != expr.ty);
        Ok((
            Operand::Copy(Place::Local(local)),
            Some(MutationWriteback {
                place,
                local,
                asserted_from,
                outer: writebacks,
            }),
        ))
    }

    /// A temporary holding the value at `place`, which the mutation receiver
    /// `receiver` names, at the receiver's type. A receiver that must be present
    /// (`record[key].push(x)`) throws here when the place holds nothing.
    fn mutated_place_copy(
        &mut self,
        receiver: &Expr,
        place: &Place,
    ) -> Result<LocalId, LowerError> {
        // `(erased as number[]).push(x)`: the value is checked to have the method first.
        if let ExprKind::UnknownCast { value, target } = receiver.kind
            && let checked = self.hir_expr(value)?.clone()
            && let ExprKind::MethodReceiver { method, callee, .. } = checked.kind
        {
            let local = self.read_place_into_temp(place, checked.ty, checked.span)?;
            let held = Operand::Copy(Place::Local(local));
            self.check_method(held.clone(), (method, callee), checked.span)?;
            let cast = self.place_source_call_op(
                target,
                receiver.span,
                Rvalue::UnknownCast {
                    value: held,
                    target,
                },
            )?;
            return self.materialize_operand_local(cast, target, receiver.span);
        }
        let ExprKind::PresentValue { value, message } = &receiver.kind else {
            return self.read_place_into_temp(place, receiver.ty, receiver.span);
        };
        let held = if self.is_record_entry(place) {
            place.clone()
        } else {
            let held_ty = self.hir_expr(*value)?.ty;
            let held = self.push_temp(held_ty, receiver.span);
            self.block_mut()?.statements.push(Statement::Assign {
                dest: held,
                value: Rvalue::Use(Operand::Copy(place.clone())),
            });
            Place::Local(held)
        };
        let present = self.place_source_call_op(
            receiver.ty,
            receiver.span,
            Rvalue::PresentValue {
                value: Operand::Copy(held),
                message: message.clone(),
            },
        )?;
        self.materialize_operand_local(present, receiver.ty, receiver.span)
    }

    /// Throws the `TypeError` of calling `method` on `receiver` (`callee` in the source)
    /// where it has none.
    fn check_method(
        &mut self,
        receiver: Operand,
        (method, callee): (String, String),
        span: Span,
    ) -> Result<(), LowerError> {
        let nothing = self.krate.types.intern_late(Type::UNDEFINED);
        let check = Rvalue::MethodCheck {
            receiver,
            method,
            callee,
        };
        self.place_source_call_op(nothing, span, check).map(drop)
    }

    /// The record and the key of `value`, when it is a lookup in a record.
    pub(super) fn record_entry_lookup(
        &self,
        value: ExprId,
    ) -> Result<Option<RecordLookup>, LowerError> {
        let ExprKind::Index { receiver, index } = self.hir_expr(value)?.kind else {
            return Ok(None);
        };
        let record = self.krate.types.get(self.hir_expr(receiver)?.ty);
        Ok(matches!(record, Some(Type::Dict(..))).then_some((receiver, index)))
    }

    /// Whether `place` is an entry of a record.
    fn is_record_entry(&self, place: &Place) -> bool {
        let Place::Index { base, .. } = place else {
            return false;
        };
        usize::try_from(base.0)
            .ok()
            .and_then(|index| self.function.locals.get(index))
            .is_some_and(|decl| matches!(self.krate.types.get(decl.ty), Some(Type::Dict(..))))
    }

    /// Whether `expr_id`, seen through the transparent `TypeAssert` /
    /// `UnknownCast` wrappers, is rooted at something `lower_place` can
    /// write: a local, a projection or a module global.
    ///
    /// An asserted VALUE (`m.get(k)!.push(x)`: a non-null assertion over a
    /// map read) is not: it is mutated as the value it reads, as a call's
    /// result (`f().push(x)`) is. That is the write JavaScript makes when the
    /// receiver is a shared handle (a list, a map, a set, a class instance:
    /// the read answers the stored object itself); nothing is stored back.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every expression kind not named here is a value, never a place root"
    )]
    fn asserted_place_root(&self, expr_id: ExprId) -> Result<bool, LowerError> {
        let expr = self.hir_expr(expr_id)?;
        Ok(match &expr.kind {
            ExprKind::TypeAssert { value }
            | ExprKind::UnknownCast { value, .. }
            | ExprKind::MethodReceiver {
                receiver: value, ..
            }
            | ExprKind::PresentValue { value, .. } => self.asserted_place_root(*value)?,
            ExprKind::Local(_)
            | ExprKind::Field { .. }
            | ExprKind::Index { .. }
            | ExprKind::TupleIndex { .. }
            | ExprKind::OptionalField { .. }
            | ExprKind::OptionalIndex { .. }
            | ExprKind::GlobalGet { .. } => true,
            _ => false,
        })
    }

    /// Commits the copied projections of a place write back through their own
    /// places, INNERMOST FIRST, up to the first shared handle that is the object
    /// its place holds.
    ///
    /// `PlaceWritebacks` explains which copies are committed. Innermost first is
    /// what makes a nested receiver work: committing `a.b` before `a.b.c` would
    /// store a stale `a.b`.
    pub(super) fn write_back_place_receivers(
        &mut self,
        writebacks: super::PlaceWritebacks,
    ) -> Result<(), LowerError> {
        for (target, local) in writebacks.into_iter().rev() {
            let copy = Operand::Copy(Place::Local(local));
            let is_shared = self.is_shared_local(local);
            let conversion = self.target_conversion(&target);
            let value = match conversion {
                ReadConversion::Never if is_shared => break,
                ReadConversion::ThroughView if is_shared => Rvalue::StoreBack(copy),
                // The program did not write the property: a setter does not
                // run, and a getter answered a value of its own.
                ReadConversion::Never | ReadConversion::ThroughView | ReadConversion::Always
                    if self.target_may_have_accessor(&target) =>
                {
                    Rvalue::StoreBack(copy)
                }
                ReadConversion::Never | ReadConversion::ThroughView | ReadConversion::Always => {
                    Rvalue::Use(copy)
                }
            };
            self.reads.stored_back.insert(local);
            self.commit_copy(target, local, value)?;
        }
        Ok(())
    }

    /// [`Self::write_back_place_receivers`] after an assignment to `place`.
    ///
    /// A module binding assigned as a whole is assigned through a copy
    /// (`lower_place`), which then holds another object: it is stored whatever
    /// its type shares.
    pub(super) fn commit_assignment(
        &mut self,
        place: &Place,
        mut writebacks: super::PlaceWritebacks,
    ) -> Result<(), LowerError> {
        if let Some((target, copy)) =
            writebacks.pop_if(|(_, copy)| matches!(place, Place::Local(root) if root == copy))
        {
            self.commit_copy(target, copy, Rvalue::Use(Operand::Copy(Place::Local(copy))))?;
        }
        self.write_back_place_receivers(writebacks)
    }

    /// Whether the expression `kind` reads a declared property a getter may
    /// answer.
    pub(super) fn may_run_accessor(&self, kind: &ExprKind) -> Result<bool, LowerError> {
        let (ExprKind::Field { receiver, field } | ExprKind::OptionalField { receiver, field }) =
            kind
        else {
            return Ok(false);
        };
        let receiver_ty = self.hir_expr(*receiver)?.ty;
        Ok(self.volatile_locals.getters().declared_read_may_run(
            &self.krate.types,
            receiver_ty,
            *field,
        ))
    }

    /// Whether the expression `kind` reads a property whose getter its
    /// receiver's type does not tell of.
    fn may_run_untold_getter(&self, kind: &ExprKind) -> Result<bool, LowerError> {
        let (receiver, key) = if let ExprKind::Field { receiver, field }
        | ExprKind::OptionalField { receiver, field } = kind
        {
            (*receiver, ReadKey::Named(*field))
        } else if let ExprKind::Index { receiver, index }
        | ExprKind::OptionalIndex {
            receiver, index, ..
        } = kind
        {
            let index_ty = self.hir_expr(*index)?.ty;
            (
                *receiver,
                ReadKey::of_index(&self.krate.types, Some(index_ty)),
            )
        } else {
            return Ok(false);
        };
        Ok(self.volatile_locals.getters().may_run_untold_getter(
            &self.krate.types,
            self.hir_expr(receiver)?.ty,
            key,
        ))
    }

    /// Whether `target` is a property an accessor may answer.
    fn target_may_have_accessor(&self, target: &super::WritebackTarget) -> bool {
        let super::WritebackTarget::Place(Place::Field { base, field }) = target else {
            return false;
        };
        self.function.locals.get(base.index()).is_some_and(|decl| {
            self.volatile_locals.getters().member_may_be_accessor(
                &self.krate.types,
                decl.ty,
                *field,
            )
        })
    }

    /// How reading `target` handed out the copy that commits to it.
    fn target_conversion(&self, target: &super::WritebackTarget) -> ReadConversion {
        let types = &self.krate.types;
        let super::WritebackTarget::Place(Place::Field { base, .. } | Place::Index { base, .. }) =
            target
        else {
            return ReadConversion::Never;
        };
        let Some(decl) = self.function.locals.get(base.index()) else {
            return ReadConversion::Never;
        };
        let base_ty = peel_optional(types, decl.ty).0;
        if self
            .volatile_locals
            .erased_receivers()
            .member_read_can_throw(types, base_ty)
        {
            ReadConversion::Always
        } else if crate::shared_storage::may_be_view(types, base_ty) {
            ReadConversion::ThroughView
        } else {
            ReadConversion::Never
        }
    }

    /// Stores `value`, the copy `local` of what `target` held, into `target`.
    fn commit_copy(
        &mut self,
        target: super::WritebackTarget,
        local: LocalId,
        value: Rvalue,
    ) -> Result<(), LowerError> {
        match target {
            super::WritebackTarget::Place(place) => {
                self.block_mut()?
                    .statements
                    .push(Statement::AssignPlace { place, value });
            }
            super::WritebackTarget::Global(global) => {
                let decl =
                    self.function.locals.get(local.index()).ok_or_else(|| {
                        self.error("a global writeback names an unknown local", None)
                    })?;
                let (ty, span) = (decl.ty, decl.span);
                self.assign_temp(
                    ty,
                    span,
                    Rvalue::GlobalSet {
                        global,
                        value: Operand::Copy(Place::Local(local)),
                    },
                )?;
            }
        }
        Ok(())
    }

    /// Whether a write through `local`, a copy, reaches the value it copies.
    fn is_shared_local(&self, local: LocalId) -> bool {
        self.function
            .locals
            .get(local.index())
            .is_some_and(|decl| crate::shared_storage::is_shared_handle(&self.krate.types, decl.ty))
    }

    /// Makes a mutation of a temporary collection reach its original place.
    pub(super) fn write_back_mutation_receiver(
        &mut self,
        writeback: Option<MutationWriteback>,
    ) -> Result<(), LowerError> {
        let Some(MutationWriteback {
            place,
            local,
            asserted_from,
            mut outer,
        }) = writeback
        else {
            return Ok(());
        };
        // A list mutated through an assertion at another element type
        // (`(xs as number[]).push(9)` on an `unknown[]`) ran on a converted
        // copy. JavaScript has one array, so the place keeps its storage and
        // takes the copy's elements back, converted to its own element type:
        // `xs.splice(0, xs.length, ...copy)`. Rebinding the place to a new
        // list would leave every other handle on the old one.
        if let Some(place_ty) = asserted_from
            && let Some(Type::List(_)) = self.krate.types.get(place_ty)
            && let Some(local_decl) = usize::try_from(local.0)
                .ok()
                .and_then(|index| self.function.locals.get(index))
            && matches!(self.krate.types.get(local_decl.ty), Some(Type::List(_)))
        {
            let span = local_decl.span;
            let converted = self.assign_temp(
                place_ty,
                span,
                Rvalue::Use(Operand::Copy(Place::Local(local))),
            )?;
            let receiver = self.assign_temp(place_ty, span, Rvalue::Use(Operand::Copy(place)))?;
            self.assign_temp(
                place_ty,
                span,
                Rvalue::ListSplice {
                    list: receiver,
                    start: Operand::Const(Constant::Float(0.0)),
                    delete_count: None,
                    items: vec![crate::MirListSpliceItem {
                        value: converted,
                        spread: true,
                    }],
                    mutate: true,
                },
            )?;
            return self.write_back_place_receivers(outer);
        }
        // The same, through an assertion of an ERASED value
        // (`(er as unknown[]).push(x)` with `er: unknown`): the erased array
        // takes the elements in place.
        if let Some(place_ty) = asserted_from
            && matches!(
                self.krate.types.get(place_ty),
                Some(Type::Unknown | Type::TypeParam { .. })
            )
            && let Some(local_decl) = usize::try_from(local.0)
                .ok()
                .and_then(|index| self.function.locals.get(index))
            && matches!(self.krate.types.get(local_decl.ty), Some(Type::List(_)))
        {
            let span = local_decl.span;
            let erased = self.krate.types.intern_late(Type::Unknown);
            let receiver = self.assign_temp(erased, span, Rvalue::Use(Operand::Copy(place)))?;
            let dest = self.push_temp(self.krate.types.intern_late(Type::UNDEFINED), span);
            let target = self.function.push_block(span);
            self.terminate(Terminator::Call {
                callee: Callee::Builtin(BuiltinFn::ErasedListWriteBack),
                args: vec![receiver, Operand::Copy(Place::Local(local))],
                dest,
                target,
                unwind: self.current_exception_handler(),
            })?;
            self.switch_to(target);
            return self.write_back_place_receivers(outer);
        }
        // Asserted at another type than the present value of the place's own, the
        // temporary is a converted copy, whatever its representation.
        let is_converted = asserted_from.is_some_and(|place_ty| {
            let present = peel_optional(&self.krate.types, place_ty).0;
            self.function
                .locals
                .get(local.index())
                .is_none_or(|decl| decl.ty != present)
        });
        if is_converted {
            let copy = Operand::Copy(Place::Local(local));
            let target = super::WritebackTarget::Place(place.clone());
            let value = if self.target_may_have_accessor(&target) {
                Rvalue::StoreBack(copy)
            } else {
                Rvalue::Use(copy)
            };
            self.reads.stored_back.insert(local);
            self.block_mut()?.statements.push(Statement::AssignPlace {
                place: place.clone(),
                value,
            });
            return self.commit_assignment(&place, outer);
        }
        outer.push((super::WritebackTarget::Place(place), local));
        self.write_back_place_receivers(outer)
    }

    /// Materializes an operand into a local so it can be used as a MIR place base.
    pub(super) fn materialize_operand_local(
        &mut self,
        operand: Operand,
        ty: TypeId,
        span: Span,
    ) -> Result<LocalId, LowerError> {
        if let Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) = operand {
            return Ok(local);
        }
        let local = self.push_temp(ty, span);
        self.block_mut()?.statements.push(Statement::Assign {
            dest: local,
            value: Rvalue::Use(operand),
        });
        Ok(local)
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{dump_of_f, optimized};
    use crate::{Constant, Operand, Rvalue, Statement};

    /// The number constants that `f` lists, in a program that has one list literal.
    fn listed(source: &str) -> Vec<f64> {
        let mir = optimized(source);
        let statements = mir.functions.iter().flat_map(|function| &function.blocks);
        statements
            .flat_map(|block| &block.statements)
            .filter_map(Statement::value)
            .filter_map(|value| {
                if let Rvalue::List(items) = value {
                    Some(items)
                } else {
                    None
                }
            })
            .flatten()
            .filter_map(|item| match item {
                Operand::Const(Constant::Float(number)) => Some(*number),
                _ => None,
            })
            .collect()
    }

    /// `-4` is a constant where it stands, with no local that holds it, and `-0` keeps its
    /// sign.
    #[test]
    fn a_negative_number_is_a_constant() {
        let numbers = listed("export function f(): number[] { return [4, -4, -0.5, -0]; }\n");
        let bits: Vec<u64> = numbers.iter().map(|number| number.to_bits()).collect();
        let expected = [4.0_f64, -4.0_f64, -0.5_f64, -0.0_f64].map(f64::to_bits);
        assert_eq!(bits, expected, "{numbers:?}");
    }

    /// In a slot that takes more than a number, it is the same constant, which the slot
    /// converts as it converts `4`.
    #[test]
    fn a_negative_number_in_a_wider_slot_is_lowered_as_a_positive_one() {
        for slot in ["number | null", "number | string", "unknown", "-4 | 4"] {
            let of = |number: &str| {
                let source = format!(
                    "export function f(): {slot} {{ const x: {slot} = {number}; return x; }}\n"
                );
                dump_of_f(&optimized(&source))
            };
            assert_eq!(of("-4").replace("-4", "4"), of("4"), "{slot}");
        }
    }
}
