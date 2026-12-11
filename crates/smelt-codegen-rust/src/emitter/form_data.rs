//! Rust emission for the WHATWG `FormData` value.
//!
//! Every member lands on a real method of the concrete `SmeltFormData` emitted
//! by `smelt-runtime`'s `form_data.rs`, so `form.get("name")` is
//! `form.get("name")` typed `Option<..>` and `form.getAll(..)` a real list —
//! no tagged record and no runtime member lookup in between.
//!
//! ## The one seam: the entry value
//!
//! A form entry's value is `string | File` in the source, which the emitter
//! renders as a **generated union** (`SmeltUnionNNNN`), while the runtime type
//! stores the concrete two-arm `SmeltFormDataValue`. Both are concrete, so the
//! seam is a `match` in either direction rather than an erasure, and the arm
//! wrapping goes through the ordinary union injection
//! (`inject_union_value`) so the generated union's arm numbering is never
//! spelled here.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Emit one `FormData` member as a method call on a concrete receiver.
    pub(super) fn form_data_op_expr(
        &self,
        op: smelt_hir::FormDataOp,
        form: &Operand,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver = self.operand_expr(form)?;
        let string_ty = self.type_id(Type::String)?;
        let name = |index: usize| -> Result<String, EmitError> {
            let Some(argument) = args.get(index) else {
                return Err(EmitError::new("a FormData name argument is missing"));
            };
            self.value_at_type(argument, string_ty)
                .map(RustExpr::into_string)
        };
        match op {
            smelt_hir::FormDataOp::Has => {
                let bool_ty = self.type_id(Type::Bool)?;
                self.rendered_at_type(
                    &receiver.postfix(format!(".has(&{})", name(0)?)),
                    bool_ty,
                    dest_ty,
                    &self.render_scope(),
                )
            }
            smelt_hir::FormDataOp::Delete => {
                Ok(receiver.postfix(format!(".delete(&{})", name(0)?)))
            }
            smelt_hir::FormDataOp::Set | smelt_hir::FormDataOp::Append => {
                let method = if matches!(op, smelt_hir::FormDataOp::Set) {
                    "set"
                } else {
                    "append"
                };
                let value = self.form_data_entry_value(args.get(1), args.get(2))?;
                Ok(receiver.postfix(format!(
                    ".{method}(&{}, {value})",
                    name(0)?,
                    value = value.delimited()
                )))
            }
            smelt_hir::FormDataOp::Keys => {
                let list_ty = self.type_id(Type::List(string_ty))?;
                self.rendered_at_type(
                    &RustExpr::atom(format!("SmeltList::new({receiver}.keys().into_iter().map(JsString::from).collect::<Vec<_>>())", receiver = receiver.tight())),
                    list_ty,
                    dest_ty,
                    &self.render_scope(),
                )
            }
            smelt_hir::FormDataOp::Get => {
                let value_ty = self.form_data_value_type_id()?;
                let source_ty = self.type_id(Type::Optional(value_ty, smelt_hir::Absence::Null))?;
                let arm =
                    self.form_data_value_to_union_expr(&RustExpr::path("smelt_entry"), value_ty)?;
                self.rendered_at_type(
                    &receiver.postfix(format!(
                        ".get(&{}).map(|smelt_entry| {arm})",
                        name(0)?,
                        arm = arm.delimited()
                    )),
                    source_ty,
                    dest_ty,
                    &self.render_scope(),
                )
            }
            smelt_hir::FormDataOp::GetAll | smelt_hir::FormDataOp::Values => {
                let value_ty = self.form_data_value_type_id()?;
                let source_ty = self.type_id(Type::List(value_ty))?;
                let arm =
                    self.form_data_value_to_union_expr(&RustExpr::path("smelt_entry"), value_ty)?;
                let call = if matches!(op, smelt_hir::FormDataOp::GetAll) {
                    format!(
                        "{receiver}.get_all(&{})",
                        name(0)?,
                        receiver = receiver.tight()
                    )
                } else {
                    format!("{receiver}.values()", receiver = receiver.tight())
                };
                self.rendered_at_type(
                    &RustExpr::atom(format!(
                        "SmeltList::new({call}.into_iter().map(|smelt_entry| {arm}).collect::<Vec<_>>())", arm = arm.delimited()
                    )),
                    source_ty,
                    dest_ty,
                    &self.render_scope(),
                )
            }
            smelt_hir::FormDataOp::Entries => {
                // The DESTINATION's own pair type wins when it has one. The
                // frontend interned `List<(String, string | File)>` at the use
                // site, so reading the pair back out of it cannot disagree with
                // the table — whereas RECONSTRUCTING
                // `Tuple([String, <the union>])` depends on finding the same
                // union id the frontend used, and an equal union interned twice
                // has two of them. That is not hypothetical: Hono's
                // `convertFormDataToBodyData` reached this arm with a
                // `Tuple([TypeId(5), TypeId(154)])` the table did not hold,
                // stopping the whole crate in the emitter.
                let (pair_ty, value_ty) = self.form_data_entry_pair_types(dest_ty)?;
                let source_ty = self.type_id(Type::List(pair_ty))?;
                let arm =
                    self.form_data_value_to_union_expr(&RustExpr::path("smelt_entry"), value_ty)?;
                self.rendered_at_type(
                    &RustExpr::atom(format!(
                        "SmeltList::new({receiver}.entries_in_order().into_iter().map(|(smelt_name, smelt_entry)| (JsString::from(smelt_name), {arm})).collect::<Vec<_>>())", receiver = receiver.tight(), arm = arm.delimited()
                    )),
                    source_ty,
                    dest_ty,
                    &self.render_scope(),
                )
            }
            // The one callback member on this surface. It walks the same
            // insertion-ordered entry list `entries()` answers and calls back
            // with the spec's `(value, name, form)`, forwarding as many of the
            // three as the callback declares — a one-parameter callback is
            // called with one argument, exactly as JavaScript does.
            smelt_hir::FormDataOp::ForEach => self.form_data_for_each_expr(&receiver, args),
        }
    }

    /// Emit `FormData.forEach(callback)`.
    ///
    /// The entry list is the one `entries()` answers, so the two members cannot
    /// disagree about order or about what a form holds; each entry's value
    /// crosses into the `string | File` union through the same adapter every
    /// other member uses.
    ///
    /// The callback's DECLARED parameter count decides how many of
    /// `(value, name, form)` are forwarded, the way the array-callback emitters
    /// forward `(item, index, array)`: JavaScript passes all three and a
    /// callback that declares one takes one, and a generated Rust closure has a
    /// fixed arity, so the argument list has to match what was declared.
    fn form_data_for_each_expr(
        &self,
        receiver: &RustExpr,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let Some(callback) = args.first() else {
            return Err(EmitError::new("`FormData.forEach` requires a callback"));
        };
        let callback_ty = self.operand_ty(callback)?;
        let Some(Type::Function(function_ty)) = self.mir.types.get(callback_ty).cloned() else {
            return Err(EmitError::new(
                "`FormData.forEach` requires a callback with a function type",
            ));
        };
        let closure_expr = match self.closure_operand_expr_for_declared_type(callback) {
            Ok(text) => text,
            Err(_) => self.operand_expr(callback)?,
        };
        let value_ty = self.form_data_value_type_id()?;
        let value_arm =
            self.form_data_value_to_union_expr(&RustExpr::path("smelt_entry"), value_ty)?;
        let available = [
            "smelt_value".to_owned(),
            "smelt_name.clone()".to_owned(),
            format!("{receiver}", receiver = receiver.cloned_value().tight()),
        ];
        let forwarded = available
            .iter()
            .take(function_ty.params.len().min(available.len()))
            .cloned()
            .collect::<Vec<_>>();
        let call_text = self.callback_invocation_expr(&function_ty, &forwarded.join(", "));
        Ok(RustExpr::atom(format!(
            "{{ let smelt_callback = {closure_expr}; for (smelt_name, smelt_entry) in {receiver}.entries_in_order() {{ let smelt_name = JsString::from(smelt_name); let smelt_value = {value_arm}; let _ = {call_text}; }} () }}",
            closure_expr = closure_expr.delimited(),
            receiver = receiver.tight(),
            value_arm = value_arm.delimited(),
            call_text = call_text.delimited()
        )))
    }

    /// Emit a `set`/`append` value argument as a `SmeltFormDataValue`.
    ///
    /// The spec's `FormDataEntryValue` is `string | Blob`, and the optional
    /// third `filename` argument replaces a blob value's name. Each accepted
    /// static shape maps to one arm:
    ///
    /// * a `string` is a text entry, and `filename` is meaningless for it (the
    ///   spec forbids passing one);
    /// * a `Blob`/`File` becomes a file entry through
    ///   `smelt_form_data_file_value`, which applies the spec's naming rule;
    /// * a union of the two decides per arm, at runtime, with no erasure.
    ///
    /// Anything else is a named blocker: accepting it would mean stringifying a
    /// value the source did not ask to stringify.
    fn form_data_entry_value(
        &self,
        value: Option<&Operand>,
        filename: Option<&Operand>,
    ) -> Result<RustExpr, EmitError> {
        let Some(value) = value else {
            return Err(EmitError::new("a FormData value argument is missing"));
        };
        let string_ty = self.type_id(Type::String)?;
        let filename_text = match filename {
            None => "None::<String>".to_owned(),
            Some(operand) => format!(
                "Some({})",
                self.value_at_type(operand, string_ty)?.delimited()
            ),
        };
        let value_ty = self.operand_ty(value)?;
        let value_text = self.operand_expr(value)?;
        if matches!(
            self.mir.types.get(value_ty),
            Some(Type::String | Type::PyStr)
        ) {
            return Ok(RustExpr::atom(format!(
                "SmeltFormDataValue::Text(({value_text}).to_string())",
                value_text = value_text.delimited()
            )));
        }
        if self.is_blob_class_type(value_ty)? {
            return Ok(RustExpr::chain(format!(
                "smelt_form_data_file_value(({value_text}).clone(), {filename_text})",
                value_text = value_text.delimited()
            )));
        }
        if let Some(members) = self.concrete_union_members(value_ty) {
            let members = members.to_vec();
            let mut arms = Vec::new();
            for (index, member) in members.iter().enumerate() {
                let arm = if matches!(
                    self.mir.types.get(*member),
                    Some(Type::String | Type::PyStr)
                ) {
                    "SmeltFormDataValue::Text(smelt_entry.to_string())".to_owned()
                } else if self.is_blob_class_type(*member)? {
                    format!("smelt_form_data_file_value(smelt_entry, {filename_text})")
                } else {
                    return Err(EmitError::new(
                        "a FormData value must be a string or a Blob/File",
                    ));
                };
                arms.push(format!(
                    "{}::M{index}(smelt_entry) => {arm}",
                    union::union_name(value_ty)
                ));
            }
            return Ok(RustExpr::atom(format!(
                "match ({value_text}).clone() {{ {} }}",
                arms.join(", "),
                value_text = value_text.delimited()
            )));
        }
        Err(EmitError::new(
            "a FormData value must be a string or a Blob/File",
        ))
    }

    /// Emit the `SmeltFormDataValue` -> generated-union conversion.
    ///
    /// `value_text` names a `SmeltFormDataValue` binding. Each arm is injected
    /// into the union through the shared union injection, so the arm indices
    /// come from the union's own member order rather than from an assumption
    /// spelled here.
    fn form_data_value_to_union_expr(
        &self,
        value_text: &RustExpr,
        union_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let string_ty = self.type_id(Type::String)?;
        let Some(members) = self.concrete_union_members(union_ty) else {
            return Err(EmitError::new(
                "the FormData entry value type is not a concrete union",
            ));
        };
        let file_ty = members
            .iter()
            .copied()
            .find(|member| self.is_blob_class_type(*member).unwrap_or(false))
            .ok_or_else(|| EmitError::new("the FormData entry value union has no File member"))?;
        let text_arm = self
            .inject_union_value(
                &RustExpr::chain("JsString::from(smelt_text)"),
                string_ty,
                union_ty,
                &self.render_scope(),
            )?
            .ok_or_else(|| EmitError::new("the FormData entry value has no string member"))?;
        let file_arm = self
            .inject_union_value(
                &RustExpr::path("smelt_file"),
                file_ty,
                union_ty,
                &self.render_scope(),
            )?
            .ok_or_else(|| EmitError::new("the FormData entry value has no File member"))?;
        Ok(RustExpr::atom(format!(
            "match {value_text} {{ SmeltFormDataValue::Text(smelt_text) => {text_arm}, SmeltFormDataValue::File(smelt_file) => {file_arm} }}",
            value_text = value_text.delimited(),
            text_arm = text_arm.delimited(),
            file_arm = file_arm.delimited()
        )))
    }

    /// The `(name, value)` pair type an entries projection answers, and the
    /// value type inside it.
    ///
    /// Prefers the destination's own shape — a `List` of a two-element tuple is
    /// exactly the type the frontend interned for this projection — and falls
    /// back to reconstructing it from the scanned entry-value union for a
    /// destination that is erased or otherwise not that list.
    fn form_data_entry_pair_types(&self, dest_ty: TypeId) -> Result<(TypeId, TypeId), EmitError> {
        if let Some(Type::List(item)) = self.mir.types.get(dest_ty)
            && let Some(Type::Tuple(members)) = self.mir.types.get(*item)
            && let [_, value_ty] = members.as_slice()
        {
            return Ok((*item, *value_ty));
        }
        let value_ty = self.form_data_value_type_id()?;
        let string_ty = self.type_id(Type::String)?;
        let pair_ty = self.type_id(Type::Tuple(Vec::from([string_ty, value_ty])))?;
        Ok((pair_ty, value_ty))
    }

    /// Find the interned `string | File` entry value union.
    ///
    /// Structural rather than by symbol: the frontend interns this union in one
    /// place (`form_data_value_type`) whenever a form member is lowered, so a
    /// two-member union of a string and the blob runtime class identifies it
    /// without the emitter having to reconstruct the `File` symbol.
    fn form_data_value_type_id(&self) -> Result<TypeId, EmitError> {
        for (index, ty) in self.mir.types.all().iter().enumerate() {
            let Type::Union(members) = ty else { continue };
            if members.len() != 2 {
                continue;
            }
            let has_string = members.iter().any(|member| {
                matches!(
                    self.mir.types.get(*member),
                    Some(Type::String | Type::PyStr)
                )
            });
            let mut has_file = false;
            for member in members {
                if self.is_blob_class_type(*member)? {
                    has_file = true;
                }
            }
            if has_string && has_file {
                return Ok(TypeId(u32::try_from(index).unwrap_or(u32::MAX)));
            }
        }
        Err(EmitError::new(
            "type table does not contain the FormData `string | File` entry value union",
        ))
    }
}
