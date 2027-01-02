//! Lowering of the op table's transcribed group.
//!
//! A transcribed operation lowers each child in field order into the one rvalue
//! of the same name, assigned to a temporary or, when the op can throw, carried
//! by a call terminator; this module is that rule, once, for every entry of
//! `smelt_hir::for_each_transcribed_op!`.

use smelt_hir::{Expr, ExprId, ExprKind, Span, Step, Type, TypeId, type_normalize::peel_optional};

use crate::{Callee, MirListSpliceItem, Operand, Place, Rvalue, Terminator};

use super::LowerError;
use super::context::LoweringCtx;

/// Lowers one op field from its HIR form to its MIR form.
macro_rules! lower_op_field {
    ($ctx:ident, one, $field:ident @ CALLED) => {
        $ctx.lower_called(*$field)?
    };
    ($ctx:ident, one, $field:ident $(@ $role:tt)?) => {
        $ctx.lower_expr(*$field)?
    };
    ($ctx:ident, opt, $field:ident @ CALLED) => {
        $field
            .as_ref()
            .map(|child| $ctx.lower_called(*child))
            .transpose()?
    };
    ($ctx:ident, opt, $field:ident $(@ $role:tt)?) => {
        $field
            .as_ref()
            .map(|child| $ctx.lower_expr(*child))
            .transpose()?
    };
    ($ctx:ident, many, $field:ident $(@ $role:tt)?) => {
        $field
            .iter()
            .map(|child| $ctx.lower_expr(*child))
            .collect::<Result<Vec<_>, _>>()?
    };
    ($ctx:ident, splice, $field:ident $(@ $role:tt)?) => {
        $field
            .iter()
            .map(|item| {
                Ok(MirListSpliceItem {
                    value: $ctx.lower_expr(item.value)?,
                    spread: item.spread,
                })
            })
            .collect::<Result<Vec<_>, LowerError>>()?
    };
    ($ctx:ident, symbol_pairs, $field:ident $(@ $role:tt)?) => {
        lower_op_field!($ctx, { _ }, $field)
    };
    ($ctx:ident, { $key:ty }, $field:ident $(@ $role:tt)?) => {
        $field
            .iter()
            .map(|(key, value)| Ok((key.clone(), $ctx.lower_expr(*value)?)))
            .collect::<Result<Vec<_>, LowerError>>()?
    };
    ($ctx:ident, [$data:ty], $field:ident $(@ $role:tt)?) => {
        $field.clone()
    };
    ($ctx:ident, (sym $label:literal), $field:ident $(@ $role:tt)?) => {
        *$field
    };
    ($ctx:ident, (ty), $field:ident $(@ $role:tt)?) => {
        *$field
    };
}

/// Expands, in pattern position, to every transcribed [`ExprKind`] variant.
macro_rules! transcribed_op_kinds {
    ($(
        $name:ident $({ $($field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        $(ExprKind::$name $({ $($field: _),* })?)|*
    };
}

/// [`transcribed_op_kinds`] as a parameterless pattern for `lower_expr`'s match.
macro_rules! transcribed_op_pattern {
    () => {
        smelt_hir::for_each_transcribed_op!($crate::lower::transcribe::transcribed_op_kinds)
    };
}

pub(super) use {transcribed_op_kinds, transcribed_op_pattern};

/// Generates [`LoweringCtx::lower_transcribed_op`] from the transcribed group.
macro_rules! define_lower_transcribed_op {
    ($(
        $name:ident $({ $($field:ident : $kind:tt $(@ $role:tt)?),* $(,)? })?
        $($fact:ident $fact_value:tt)*
        => $display:tt;
    )*) => {
        impl LoweringCtx<'_> {
            /// Lowers a transcribed operation: each child in field order, then
            /// one rvalue placed by [`LoweringCtx::finish_op`].
            ///
            /// `lower_expr` admits only [`transcribed_op_pattern`] here, so the
            /// last arm is unreachable from source.
            pub(super) fn lower_transcribed_op(
                &mut self,
                expr: &Expr,
            ) -> Result<Operand, LowerError> {
                let value = match &expr.kind {
                    $(
                        ExprKind::$name $({ $($field),* })? => {
                            $($(let $field = lower_op_field!(self, $kind, $field $(@ $role)?);)*)?
                            Rvalue::$name $({ $($field),* })?
                        }
                    )*
                    _ => {
                        return Err(self.error(
                            "expression is not a transcribed operation",
                            Some(expr.span),
                        ));
                    }
                };
                self.finish_op(expr, value)
            }
        }
    };
}

smelt_hir::for_each_transcribed_op!(define_lower_transcribed_op);

impl LoweringCtx<'_> {
    /// Lowers a value an operation calls. A method read off an instance
    /// (`list.map(one.show)`) is a function made there, so it is stored at its
    /// type first, as `const show = one.show` stores it.
    pub(super) fn lower_called(&mut self, called: ExprId) -> Result<Operand, LowerError> {
        let value = self.lower_expr(called)?;
        let Some(Place::Field { base, field }) = value.place() else {
            return Ok(value);
        };
        let Some(Type::Class { name, .. }) = self.krate.types.get(self.mir_local(*base)?.ty) else {
            return Ok(value);
        };
        let stored = self.hir_class(*name).is_none()
            || self.class_mro(*name).into_iter().any(|class| {
                self.hir_class(class)
                    .is_some_and(|item| item.fields.iter().any(|held| held.name == *field))
            });
        if stored {
            return Ok(value);
        }
        let read = self.hir_expr(called)?;
        let (ty, span) = (read.ty, read.span);
        self.assign_temp(ty, span, Rvalue::Use(value))
    }

    /// Places a lowered operation: an assignment, or for an op that can throw a
    /// call terminator.
    ///
    /// A `Statement::Assign` has no unwind edge, so a throwing op there could
    /// never reach an enclosing `try`: the catch block would have no predecessor
    /// and MIR would drop the handler the source wrote. With no handler active,
    /// the throwing pass sees the same terminator and marks the function.
    ///
    /// An `instanceof` against a host class the crate reassigns is marked
    /// `rebound` here, the one place that sees the whole crate's writes, which
    /// makes it fallible.
    pub(super) fn finish_op(
        &mut self,
        expr: &Expr,
        mut value: Rvalue,
    ) -> Result<Operand, LowerError> {
        if let Rvalue::InstanceOf { class, rebound, .. } = &mut value
            && self.rebound_host_classes.contains(class)
        {
            *rebound = true;
        }
        if self.narrows_union(expr) {
            return self.place_source_call_op(expr.ty, expr.span, value);
        }
        if !value.is_fallible() {
            return self.place_callback_op(expr.ty, expr.span, value);
        }
        self.finish_fallible_op(expr.ty, expr.span, value)
    }

    /// Places an op that can throw into a temporary of type `ty`, with the
    /// active handler as its unwind edge.
    pub(super) fn finish_fallible_op(
        &mut self,
        ty: TypeId,
        span: Span,
        value: Rvalue,
    ) -> Result<Operand, LowerError> {
        let dest = self.push_temp(ty, span);
        let target = self.function.push_block(span);
        self.terminate(Terminator::Call {
            callee: Callee::Op(Box::new(value), None),
            args: Vec::new(),
            dest,
            target,
            unwind: self.current_exception_handler(),
        })?;
        self.switch_to(target);
        Ok(Operand::Copy(Place::Local(dest)))
    }

    /// Places an op that cannot throw by itself: an assignment, unless it runs a
    /// function value, evaluates a module, asserts a value present, checks a
    /// `repeat` count, formats a date for a locale or prints inside a `try`. A throw leaves through such an op, so there it takes a call
    /// terminator for the handler's unwind edge.
    pub(super) fn place_callback_op(
        &mut self,
        ty: TypeId,
        span: Span,
        value: Rvalue,
    ) -> Result<Operand, LowerError> {
        if !self.takes_function(&value)
            && !self.converts_to_record(&value)
            && !self.asks_equality_method(&value, ty)
            && !self.iterates_erased(&value)
            && !matches!(
                value,
                Rvalue::PresentValue { .. }
                    | Rvalue::PyWrite { .. }
                    | Rvalue::Use(Operand::Copy(Place::Index {
                        bounds: crate::IndexBounds::Required(_),
                        ..
                    }))
                    | Rvalue::ListResize {
                        length_checked: true,
                        ..
                    }
                    | Rvalue::ListFromLength {
                        length_checked: true,
                        ..
                    }
                    | Rvalue::NumericFormat {
                        digits_checked: true,
                        ..
                    }
                    | Rvalue::StringNormalizeTo { .. }
                    | Rvalue::DateFormatNew { .. }
                    | Rvalue::DateFormatLocales { .. }
                    | Rvalue::DateFormatOp {
                        op: smelt_hir::DateFormatOp::Format
                            | smelt_hir::DateFormatOp::Parts
                            | smelt_hir::DateFormatOp::Range
                            | smelt_hir::DateFormatOp::RangeParts,
                        ..
                    }
                    | Rvalue::AsyncOp {
                        op: smelt_hir::AsyncOp::EvaluateModule(_),
                        ..
                    }
                    | Rvalue::StringRepeat {
                        count_checked: true,
                        ..
                    }
            )
        {
            return self.assign_temp(ty, span, value);
        }
        self.place_source_call_op(ty, span, value)
    }

    /// Places an op that runs source code: inside a `try`, a call terminator
    /// whose unwind edge is the handler; elsewhere an assignment.
    pub(super) fn place_source_call_op(
        &mut self,
        ty: TypeId,
        span: Span,
        value: Rvalue,
    ) -> Result<Operand, LowerError> {
        let Some(unwind) = self.current_exception_handler() else {
            return self.assign_temp(ty, span, value);
        };
        let dest = self.push_temp(ty, span);
        let target = self.function.push_block(span);
        self.terminate(Terminator::Call {
            callee: Callee::Op(Box::new(value), Some(ty)),
            args: Vec::new(),
            dest,
            target,
            unwind: Some(unwind),
        })?;
        self.switch_to(target);
        Ok(Operand::Copy(Place::Local(dest)))
    }

    /// Whether `value` converts an erased value to a record, which throws when
    /// the value does not have the record's shape; inside a `try` it needs the
    /// handler's unwind edge like any op that can run source code.
    fn converts_to_record(&self, value: &Rvalue) -> bool {
        matches!(value, Rvalue::UnknownCast { target, .. } if self.type_holds_record(*target))
    }

    /// Whether `value` iterates a value whose type is only known at run time
    /// (`[...x]`, `for (const item of x)`), which runs its iterator and throws when it has none.
    fn iterates_erased(&self, value: &Rvalue) -> bool {
        if matches!(
            value,
            Rvalue::ErasedArrayLike { .. } | Rvalue::ErasedIterate { .. }
        ) {
            return true;
        }
        matches!(value, Rvalue::ListCopy { list } if list.local().is_some_and(|local| {
            self.function
                .locals
                .get(usize::try_from(local.0).unwrap_or(usize::MAX))
                .is_some_and(|decl| self.krate.types.get(decl.ty) == Some(&Type::Unknown))
        }))
    }

    /// Whether `expr` casts a union value to a narrower type, which throws a
    /// `TypeError` when the value sits in an arm the target excludes; inside a
    /// `try` it needs the handler's unwind edge.
    fn narrows_union(&self, expr: &Expr) -> bool {
        let ExprKind::UnknownCast { value, target } = &expr.kind else {
            return false;
        };
        self.hir_expr(*value)
            .is_ok_and(|source| self.union_drops_arm(source.ty, *target))
    }

    /// Whether converting a value of `from` to `to` can find it in an arm `to`
    /// excludes: `from` is a union, optional or not, and `to` is neither
    /// the carrier, nor Python's `object`, nor a union holding each of its arms. Only such a conversion
    /// can throw.
    pub(super) fn union_drops_arm(&self, from: TypeId, to: TypeId) -> bool {
        let (held_by, ..) = peel_optional(&self.krate.types, from);
        let (asked, ..) = peel_optional(&self.krate.types, to);
        let Some(Type::Union(arms)) = self.krate.types.get(held_by) else {
            return false;
        };
        held_by != asked
            && match self.krate.types.get(asked) {
                Some(Type::Unknown | Type::PyValue) => false,
                Some(Type::Union(held)) => !arms.iter().all(|arm| held.contains(arm)),
                _ => true,
            }
    }

    /// Whether a value of `ty` is, or directly contains, a generated record.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn type_holds_record(&self, ty: TypeId) -> bool {
        self.krate.types.search(ty, |_, kind| match kind {
            Type::Class { .. } => Step::Found,
            Type::Function(_) => Step::Past,
            _ => Step::Into,
        })
    }

    /// `value` at `to`: inside a `try`, an erased value bound where a record is
    /// declared, or a union value bound at a narrower type (whose excluded arms
    /// throw a `TypeError`), converts HERE, on a call terminator, so that its
    /// throw reaches the handler. Elsewhere the coercion at the assignment does
    /// it.
    pub(super) fn erased_conversion_in_try(
        &mut self,
        value: Operand,
        from: TypeId,
        to: TypeId,
        span: Span,
    ) -> Result<Operand, LowerError> {
        let erased_record =
            self.krate.types.get(from) == Some(&Type::Unknown) && self.type_holds_record(to);
        let union_narrowed = self.union_drops_arm(from, to);
        if self.current_exception_handler().is_none() || !(erased_record || union_narrowed) {
            return Ok(value);
        }
        self.place_source_call_op(to, span, Rvalue::UnknownCast { value, target: to })
    }

    /// Whether `value` reads a local holding a function.
    fn takes_function(&self, value: &Rvalue) -> bool {
        // A bind makes a function and runs none.
        if matches!(value, Rvalue::BindThis { .. } | Rvalue::BindOwnThis { .. }) {
            return false;
        }
        let mut takes_function = false;
        value.reads(|operand| {
            takes_function |= operand
                .local()
                .and_then(|local| {
                    self.function
                        .locals
                        .get(usize::try_from(local.0).unwrap_or(usize::MAX))
                })
                .is_some_and(|decl| {
                    matches!(self.krate.types.get(decl.ty), Some(Type::Function(_)))
                });
        });
        takes_function
    }
}
