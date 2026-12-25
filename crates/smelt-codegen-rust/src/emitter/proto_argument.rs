//! Arguments the erased prototype adapter (`class_proto`) passes to a typed
//! method, for the parameters the blanket `SmeltFromUnknown` cannot rebuild.
//!
//! A method read off an erased instance is called through the erased call
//! ABI, which hands the adapter a `Vec<SmeltUnknown>`. A data parameter is
//! rebuilt through `SmeltFromUnknown`; a CALLBACK parameter (`otherwise(handler:
//! (value: unknown) => unknown)`), a REST parameter (`with(...args)`) and one the
//! body changes in place (`&mut`) have no such impl. The method's own emitter knows how each such parameter is spelled
//! in its signature (`parameter_decl_type`: a borrowed `&dyn Fn`, a generic
//! `&F0`, an owned `Rc<dyn Fn>`, `&mut`), so it renders the argument at exactly
//! that type.

use super::FunctionEmitter;
use super::callback_signature::ParameterPassing;
use crate::EmitError;
use crate::rust::RustExpr;
use smelt_mir::LocalId;

impl FunctionEmitter<'_> {
    /// Whether the method's signature takes `param` as `&mut`: its body
    /// changes the argument in place (`add(into: A[]) { into.push(this) }`).
    pub(crate) fn takes_mutable_reference(&self, param: LocalId) -> Result<bool, EmitError> {
        Ok(matches!(
            self.parameter_passing(param)?,
            ParameterPassing::MutableReference
        ))
    }

    /// The argument for the method parameter `param`, extracted from the erased
    /// value `erased` (an expression of type `SmeltUnknown`) and borrowed the
    /// way the method's signature takes it.
    ///
    /// A callback extracts to an owned `Rc<dyn Fn ..>` that calls the erased
    /// function (`extract_function`); a borrowed callback parameter takes
    /// `&*` of it, which a `&dyn Fn` and a `&F0` (`F0: Fn + ?Sized`) both
    /// accept. A rest list extracts element-wise from the erased array the
    /// adapter packs the remaining arguments into. `convert` wraps the
    /// extraction, which an adapter that adopts untyped containers brackets.
    pub(crate) fn erased_proto_argument(
        &self,
        param: LocalId,
        erased: &str,
        convert: impl FnOnce(String) -> String,
    ) -> Result<String, EmitError> {
        let ty = self.local_decl(param)?.ty;
        let scope = self.render_scope();
        let extracted = self.extract_rendered(&RustExpr::atom(erased), ty, &scope)?;
        let value = RustExpr::atom(convert(extracted.into_string()));
        Ok(match self.parameter_passing(param)? {
            ParameterPassing::MutableReference => {
                format!("&mut ({value})", value = value.delimited())
            }
            // The extracted callback is an owned `Rc<dyn Fn ..>`; `&*` of it
            // binds both a `&dyn Fn` and a generic `&F0` (`F0: Fn + ?Sized`).
            ParameterPassing::BorrowedCallback => {
                format!("&*({value})", value = value.delimited())
            }
            ParameterPassing::Owned => value.into_string(),
        })
    }
}
