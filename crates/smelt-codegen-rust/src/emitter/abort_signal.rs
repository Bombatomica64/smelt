//! Emission of the operations of `AbortController` and `AbortSignal`, over the
//! runtime handles `SmeltAbortController` and `SmeltAbortSignal` (`abort.rs`).

use smelt_hir::AbortOp;

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// One operation that does not throw, at `dest_ty`.
    pub(super) fn abort_op_expr(
        &self,
        op: AbortOp,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let call = self.abort_call(op, args)?;
        let ty = if op == AbortOp::Dispatch {
            self.type_id(Type::Bool)?
        } else {
            dest_ty
        };
        self.rendered_at_type(&call, ty, dest_ty, &self.render_scope())
    }

    /// The runtime call of `op`. The methods of an instance take it as their first
    /// argument; that of [`AbortOp::Check`] answers a `Result`.
    pub(super) fn abort_call(&self, op: AbortOp, args: &[Operand]) -> Result<RustExpr, EmitError> {
        let given = |at: usize| {
            args.get(at)
                .ok_or_else(|| EmitError::new(format!("abort operation `{op}` lacks an operand")))
        };
        let erased = |at: usize| match args.get(at) {
            Some(value) => Ok(self.erase(value)?.delimited().to_string()),
            None => Ok("SmeltUnknown::Undefined".to_owned()),
        };
        let built = |name: &str, argument: String| {
            RustExpr::chain(format!("SmeltAbortSignal::{name}({argument})")).owned()
        };
        let method = |name: &str, arguments: String| {
            let object = self.operand_expr(given(0)?)?.read_in_place();
            Ok::<_, EmitError>(object.postfix(format!(".{name}({arguments})")))
        };
        let listener = |name: &str| {
            let kind = self.value_at_type(given(1)?, self.type_id(Type::String)?)?;
            method(
                name,
                format!("{}, {}", kind.looked_at().tight(), erased(2)?),
            )
        };
        Ok(match op {
            AbortOp::Controller => RustExpr::atom("SmeltAbortController::new()").owned(),
            AbortOp::Aborted => built("aborted_with", erased(0)?),
            AbortOp::Timeout => {
                let ms = self.value_at_type(given(0)?, self.type_id(Type::Float)?)?;
                built("timeout", ms.delimited().to_string())
            }
            AbortOp::Any => {
                let signals = self.operand_expr(given(0)?)?.cloned_value();
                built("any", format!("{}.into_vec()", signals.tight()))
            }
            AbortOp::Fire => method("abort", erased(1)?)?,
            AbortOp::Listen => listener("add_event_listener")?,
            AbortOp::Unlisten => listener("remove_event_listener")?,
            AbortOp::Dispatch => method("dispatch_event", erased(1)?)?,
            AbortOp::Check => method("throw_if_aborted", String::new())?,
        })
    }
}
