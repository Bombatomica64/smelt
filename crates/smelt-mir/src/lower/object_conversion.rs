//! `ToPrimitive` of the operands of a binary operator, and whether the program
//! has an object it matters for.

use smelt_hir::{
    Crate, Expr, ExprId, ExprKind, Item, Literal, PrimitiveCastOp, Stmt, Symbol, Type,
};
use smelt_stdlib::runtime_symbols::markers::SMELT_SYMBOL_ITERATOR;

use super::LowerError;
use super::context::LoweringCtx;
use crate::program_code::makes_primitive;
use crate::{ObjectProtocols, Operand, Rvalue};

/// What the runtime may call on an object of `krate`.
///
/// Some object may answer `ToPrimitive` itself where a class or
/// interface declares a `toString`, a `valueOf` or a `[Symbol.toPrimitive]`,
/// or a string literal or a member write names one (an object literal's key,
/// `Object.defineProperty`, `o.toString = f`).
///
/// A program with none cannot tell the erased conversion from the inherited
/// one: no object it builds has a member the conversion would call.
///
/// Iterating an untyped value may run code of `krate` where it has a generator, or
/// where some object may have a method that makes an iterator.
pub(super) fn object_protocols(krate: &Crate) -> ObjectProtocols {
    ObjectProtocols {
        convert: spells_member(krate, makes_primitive),
        iterate: krate.bodies.iter().any(smelt_hir::Body::is_generator)
            || spells_member(krate, |name| {
                matches!(name, SMELT_SYMBOL_ITERATOR | "__iter__" | "__getitem__")
            }),
    }
}

/// Whether a class or an interface of `krate` declares a member that `counts`, or a
/// string literal or a member write names one.
fn spells_member(krate: &Crate, counts: fn(&str) -> bool) -> bool {
    let named = |symbol: Symbol| krate.symbols.source(symbol).is_some_and(counts);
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
            |held| matches!(&held.kind, ExprKind::Literal(Literal::String(text)) if counts(text)),
        ) || body.stmts.iter().any(|stmt| {
            matches!(stmt, Stmt::Assign { target, .. }
            if expr(*target).is_some_and(
                |held| matches!(&held.kind, ExprKind::Field { field, .. } if named(*field)),
            ))
        })
        })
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
    /// a primitive, so a conversion that answers the text of an object runs
    /// after both. Any other conversion is the operator's own: it takes the
    /// value as it is.
    pub(super) fn lower_converted_pair(
        &mut self,
        operands: [ExprId; 2],
    ) -> Result<[Operand; 2], LowerError> {
        let [lhs, rhs] = operands;
        let left = self.pending_operand(lhs)?;
        let right = self.pending_operand(rhs)?;
        let lhs_value = self.lower_expr(left.value)?;
        let rhs_value = self.lower_expr(right.value)?;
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
        let cast = match (self.objects_convert_themselves, self.answers_text(expr)) {
            (true, _) => op,
            (false, true) => PrimitiveCastOp::ToString,
            (false, false) => return Ok(value),
        };
        self.assign_temp(
            expr.ty,
            expr.span,
            Rvalue::PrimitiveCast {
                op: cast,
                operand: value,
            },
        )
    }

    /// Whether the conversion `node` answers the text of the primitive, which
    /// is all a concatenation reads of it.
    fn answers_text(&self, node: &Expr) -> bool {
        self.krate.types.get(node.ty) == Some(&Type::String)
    }

    /// The value `Number(operand)` reads: the number conversion asks an erased
    /// object for its primitive itself.
    pub(super) fn number_conversion_operand(&self, operand: ExprId) -> Result<ExprId, LowerError> {
        if let ExprKind::PrimitiveCast { op, operand: value } = self.hir_expr(operand)?.kind
            && op.converts_objects()
        {
            return Ok(value);
        }
        Ok(operand)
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
                conversion: (self.objects_convert_themselves && self.answers_text(node))
                    .then(|| (op, node.clone())),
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
