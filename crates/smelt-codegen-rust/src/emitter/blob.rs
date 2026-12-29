//! Rust emission for the WHATWG `Blob`/`File` value.
//!
//! Every member lands on a real method of the concrete `SmeltBlob` emitted by
//! `smelt-runtime`'s `blob.rs`, so `blob.size` is `blob.size()` typed `f64` and
//! `await blob.text()` is a real future over the blob's bytes — no tagged
//! record and no runtime member lookup in between.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Emit `new Blob(parts?, options?)` / `new File(parts, name, options?)`.
    ///
    /// `BlobPart` is `Blob | BufferSource | string`, and two of the three arms
    /// are modeled concretely — so the parts array arrives already typed as a
    /// list of strings or a list of blobs whenever the source spelled one of
    /// those, and each gets its own typed constructor. Only a genuinely
    /// heterogeneous array (mixed arms, or a `BufferSource`, still the erased
    /// byte-backed host record family) arrives erased and goes through the
    /// boundary adapter `SmeltBlob::from_parts_unknown`, which is also the one
    /// the reflected host constructor uses.
    pub(super) fn blob_new_expr(
        &self,
        parts: &Operand,
        blob_type: &Operand,
        name: Option<&Operand>,
        last_modified: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let parts_text = self.operand_expr(parts)?;
        let rendered_type = self.operand_expr(blob_type)?;
        let parts_ty = self.operand_ty(parts)?;
        let concrete_constructor = match self.mir.types.get(parts_ty) {
            Some(&Type::List(item)) => {
                if matches!(self.mir.types.get(item), Some(Type::String | Type::PyStr)) {
                    Some("from_string_parts")
                } else if self.is_blob_class_type(item)? {
                    Some("from_blob_parts")
                } else {
                    None
                }
            }
            _ => None,
        };
        let name_text = match name {
            Some(name_operand) => format!(
                "Some({})",
                self.operand_expr(name_operand)?.cloned_value().delimited()
            ),
            None => "None::<String>".to_owned(),
        };
        let last_modified_text = match last_modified {
            Some(operand) => format!("Some(({}) as f64)", self.operand_expr(operand)?.delimited()),
            None => "None".to_owned(),
        };
        if let Some(constructor) = concrete_constructor {
            return Ok(RustExpr::opaque(format!(
                "SmeltBlob::{constructor}({parts}, {rendered_type}, {name_text}, {last_modified_text})",
                parts = parts_text.cloned_value().postfix(".into()").delimited(),
                rendered_type = rendered_type.cloned_value().delimited()
            )));
        }
        Ok(RustExpr::atom(format!(
            "SmeltBlob::from_parts_unknown({parts}, {rendered_type}, {name_text}, {last_modified_text})",
            parts = parts_text.cloned_value().delimited(),
            rendered_type = rendered_type.cloned_value().delimited()
        )))
    }

    /// Emit one `Blob`/`File` member as a method call.
    pub(super) fn blob_op_expr(
        &self,
        op: smelt_hir::BlobOp,
        blob: &Operand,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver = self.operand_expr(blob)?.read_in_place();
        match op {
            smelt_hir::BlobOp::Size => {
                let float_ty = self.type_id(Type::Float)?;
                self.rendered_at_type(&receiver.postfix(".size()"), float_ty, dest_ty, &self.render_scope())
            }
            smelt_hir::BlobOp::LastModified => {
                let float_ty = self.type_id(Type::Float)?;
                self.rendered_at_type(&receiver.postfix(".last_modified()"), float_ty, dest_ty, &self.render_scope())
            }
            smelt_hir::BlobOp::Type => {
                let string_ty = self.type_id(Type::String)?;
                self.rendered_at_type(&receiver.postfix(".blob_type()"), string_ty, dest_ty, &self.render_scope())
            }
            smelt_hir::BlobOp::Name => {
                let string_ty = self.type_id(Type::String)?;
                self.rendered_at_type(&receiver.postfix(".file_name()"), string_ty, dest_ty, &self.render_scope())
            }
            // The body readers are `async` in the spec even though a blob's
            // bytes are already in memory: the source awaits them, so the value
            // has to be a real future or the `await` has nothing to poll.
            smelt_hir::BlobOp::Text => Ok(RustExpr::atom(format!(
                "{{ let smelt_blob = {receiver}; SmeltFuture::from_future(Box::pin(async move {{ Ok::<_, {ERROR_BOX}>(JsString::from(smelt_blob.to_text())) }})) }}", receiver = receiver.cloned_value().tight()
            ))),
            smelt_hir::BlobOp::ArrayBuffer => Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
                "{{ let smelt_blob = {receiver}; SmeltFuture::from_future(Box::pin(async move {{ Ok::<_, {ERROR_BOX}>(SmeltArrayBuffer::from_bytes(smelt_blob.to_bytes())) }})) }}", receiver = receiver.cloned_value().tight()
            )))),
            smelt_hir::BlobOp::Bytes => Ok(RustExpr::atom(format!(
                "{{ let smelt_blob = {receiver}; SmeltFuture::from_future(Box::pin(async move {{ Ok::<_, {ERROR_BOX}>(SmeltTypedArray::from_bytes(smelt_blob.to_bytes())) }})) }}", receiver = receiver.cloned_value().tight()
            ))),
            smelt_hir::BlobOp::Slice => {
                let float_ty = self.type_id(Type::Float)?;
                let string_ty = self.type_id(Type::String)?;
                let range = |index: usize| -> Result<String, EmitError> {
                    match args.get(index) {
                        None => Ok("None".to_owned()),
                        Some(arg) => Ok(format!("Some({})", self.value_at_type(arg, float_ty)?.delimited())),
                    }
                };
                let content_type = match args.get(2) {
                    None => "None".to_owned(),
                    Some(arg) => format!("Some(({}).to_string())", self.value_at_type(arg, string_ty)?.delimited()),
                };
                Ok(receiver.postfix(format!(
                    ".slice({}, {}, {content_type})",
                    range(0)?,
                    range(1)?
                )))
            }
        }
    }

    /// Return whether a type names the generated `SmeltBlob` type.
    pub(super) fn is_blob_class_type(&self, ty: TypeId) -> Result<bool, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return Ok(false);
        };
        Ok(self
            .stdlib_class_of_symbol(*name)?
            .is_some_and(smelt_stdlib::StdlibClass::is_blob_runtime_type))
    }
}
