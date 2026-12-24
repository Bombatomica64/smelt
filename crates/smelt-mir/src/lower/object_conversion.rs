//! `ToPrimitive` of the operands of a binary operator, and whether the program
//! has an object it matters for.

use smelt_hir::{
    Crate, Expr, ExprId, ExprKind, Item, Literal, PrimitiveCastOp, Stmt, Symbol, Type, TypeId,
    TypeInterner,
};

use super::LowerError;
use super::context::LoweringCtx;
use crate::{Operand, Rvalue};

/// Whether some object of `krate` may answer `ToPrimitive` itself: a class or
/// interface declares a `toString`, a `valueOf` or a `[Symbol.toPrimitive]`,
/// or a string literal or a member write names one (an object literal's key,
/// `Object.defineProperty`, `o.toString = f`).
///
/// A program with none cannot tell the erased conversion from the inherited
/// one: no object it builds has a member the conversion would call.
pub(super) fn objects_convert_themselves(krate: &Crate) -> bool {
    let converts = |name: &str| {
        matches!(name, "toString" | "valueOf")
            || name == smelt_stdlib::runtime_symbols::markers::SMELT_SYMBOL_TO_PRIMITIVE
    };
    let named = |symbol: Symbol| krate.symbols.source(symbol).is_some_and(converts);
    let declared = krate.items.iter().any(|item| {
        if let Item::Class(class) = item {
            class.fields.iter().any(|field| named(field.name))
                || class.descriptors.iter().any(|member| named(member.name))
                || class.methods.iter().any(|method| {
                    let found = usize::try_from(method.0)
                        .ok()
                        .and_then(|index| krate.items.get(index));
                    matches!(found, Some(Item::Function(function)) if named(function.name))
                })
        } else if let Item::Interface(interface) = item {
            interface.fields.iter().any(|field| named(field.name))
                || interface.methods.iter().any(|method| named(method.name))
        } else {
            false
        }
    });
    declared
        || krate.bodies.iter().any(|body| {
            let expr = |id: ExprId| {
                usize::try_from(id.0)
                    .ok()
                    .and_then(|index| body.exprs.get(index))
            };
            body.exprs.iter().any(
            |held| matches!(&held.kind, ExprKind::Literal(Literal::String(text)) if converts(text)),
        ) || body.stmts.iter().any(|stmt| {
            matches!(stmt, Stmt::Assign { target, .. }
            if expr(*target).is_some_and(
                |held| matches!(&held.kind, ExprKind::Field { field, .. } if named(*field)),
            ))
        })
        })
}

/// Whether the operator `op`, whose result has type `result`, asks an erased
/// operand for its primitive itself. A `+` that only concatenates does not: the
/// text of its operand depends on the hint, which its conversion says.
pub(super) fn operator_converts_objects(
    types: &TypeInterner,
    op: smelt_hir::BinOp,
    result: TypeId,
) -> bool {
    op != smelt_hir::BinOp::Add || types.get(result) == Some(&Type::Unknown)
}

/// An operand of a binary operator before its object conversion runs.
struct PendingOperand {
    /// The value the operator evaluates.
    value: ExprId,
    /// The conversion waiting for the other operand, and the node it answers.
    conversion: Option<(PrimitiveCastOp, Expr)>,
}

impl LoweringCtx<'_> {
    /// Lower both operands of a binary operator.
    ///
    /// JavaScript evaluates the right operand before it converts either one to
    /// a primitive, so an object conversion on an operand runs after both. An
    /// operator that converts its operands itself (`operator_converts`) takes
    /// the values as they are.
    pub(super) fn lower_converted_pair(
        &mut self,
        operands: [ExprId; 2],
        operator_converts: bool,
    ) -> Result<[Operand; 2], LowerError> {
        let [lhs, rhs] = operands;
        let left = self.pending_operand(lhs)?;
        let right = self.pending_operand(rhs)?;
        let lhs_value = self.lower_expr(left.value)?;
        let rhs_value = self.lower_expr(right.value)?;
        if operator_converts {
            return Ok([lhs_value, rhs_value]);
        }
        Ok([
            self.apply_conversion(lhs_value, left.conversion)?,
            self.apply_conversion(rhs_value, right.conversion)?,
        ])
    }

    /// Lower the object conversion `op` of `operand`, the node `expr`.
    ///
    /// With no object that converts itself, the value is its own primitive as
    /// far as the operation that follows can tell; a conversion that answers
    /// the primitive's text is then the ordinary string conversion.
    pub(super) fn lower_object_conversion(
        &mut self,
        op: PrimitiveCastOp,
        operand: ExprId,
        expr: &Expr,
    ) -> Result<Operand, LowerError> {
        let value = self.lower_expr(operand)?;
        let answers_text = self.krate.types.get(expr.ty) == Some(&Type::String);
        let op = match (self.objects_convert_themselves, answers_text) {
            (true, _) => op,
            (false, true) => PrimitiveCastOp::ToString,
            (false, false) => return Ok(value),
        };
        self.assign_temp(
            expr.ty,
            expr.span,
            Rvalue::PrimitiveCast { op, operand: value },
        )
    }

    /// The value `Number(operand)` reads: the number conversion asks an erased
    /// object for its primitive itself.
    pub(super) fn number_conversion_operand(&self, operand: ExprId) -> Result<ExprId, LowerError> {
        Ok(match self.hir_expr(operand)?.kind {
            ExprKind::PrimitiveCast { op, operand: value } if op.converts_objects() => value,
            _ => operand,
        })
    }

    /// The value `expr` converts, and the conversion when the program can
    /// observe it; `expr` itself when it is no object conversion.
    fn pending_operand(&self, expr: ExprId) -> Result<PendingOperand, LowerError> {
        let node = self.hir_expr(expr)?;
        if let ExprKind::PrimitiveCast { op, operand } = node.kind
            && op.converts_objects()
        {
            return Ok(PendingOperand {
                value: operand,
                conversion: self.objects_convert_themselves.then(|| (op, node.clone())),
            });
        }
        Ok(PendingOperand {
            value: expr,
            conversion: None,
        })
    }

    /// `value` after its pending `conversion`.
    fn apply_conversion(
        &mut self,
        value: Operand,
        conversion: Option<(PrimitiveCastOp, Expr)>,
    ) -> Result<Operand, LowerError> {
        match conversion {
            Some((op, node)) => self.assign_temp(
                node.ty,
                node.span,
                Rvalue::PrimitiveCast { op, operand: value },
            ),
            None => Ok(value),
        }
    }
}
