//! The pattern of `split`, `replace` and `replaceAll`: a text or a `RegExp`,
//! as the value the operand holds says.

use super::*;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// The name a held `RegExp` is bound to.
const HELD_REGEXP: &str = "smelt_regexp";

impl FunctionEmitter<'_> {
    /// `haystack.replace(pattern, replacement)`, or `replaceAll`, where the
    /// pattern may hold a `RegExp` or a text.
    ///
    /// JavaScript converts the receiver, then the pattern, then the replacement,
    /// and a conversion can run a `toString` of the program. Each is written
    /// once: an operand both branches read is bound before them, in that order.
    pub(super) fn pattern_replace_expr(
        &self,
        op: smelt_hir::StringReplaceOp,
        haystack: &Operand,
        pattern: &Operand,
        replacement: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "string replace")?;
        let pattern_text = self.pattern_text_expr(pattern, "string replace")?;
        let replacement_text = self.string_like_operand_expr(replacement, "string replace")?;
        if !self.may_hold_regexp(pattern)? {
            return Ok(self.text_replace_expr(
                op,
                &haystack_text,
                &pattern_text,
                &replacement_text,
            ));
        }
        let by_regexp = |receiver: &RustExpr, by: &RustExpr| {
            format!(
                "{HELD_REGEXP}.replace_string({receiver}, {by})",
                receiver = receiver.looked_at().delimited(),
                by = by.looked_at().delimited()
            )
        };
        let (bound, receiver) = self.bound_receiver(haystack, haystack_text)?;
        if self.is_text_operand(replacement)? {
            let by_text = self.text_replace_expr(op, &receiver, &pattern_text, &replacement_text);
            let answer =
                self.by_held_regexp(pattern, &by_regexp(&receiver, &replacement_text), &by_text)?;
            return Ok(after_binding(&bound, answer));
        }
        let held = self.by_held_regexp(
            pattern,
            &format!("Ok({HELD_REGEXP})"),
            &RustExpr::chain(format!("Err({})", pattern_text.delimited())),
        )?;
        let by = RustExpr::path("smelt_replacement");
        let by_text = self.text_replace_expr(op, &receiver, &RustExpr::path("smelt_text"), &by);
        Ok(RustExpr::atom(format!(
            "{{ {bound}let smelt_pattern = {held}; let smelt_replacement = {converted}; match smelt_pattern {{ Ok({HELD_REGEXP}) => {by_regexp}, Err(smelt_text) => {by_text} }} }}",
            held = held.delimited(),
            converted = replacement_text.delimited(),
            by_regexp = by_regexp(&receiver, &by),
            by_text = by_text.delimited()
        )))
    }

    /// The pattern of `replaceAll` or `matchAll` as it is, or the `TypeError` of
    /// a `RegExp` in it without the `g` flag (`smelt_global_regexp`).
    pub(super) fn global_pattern_expr(
        &self,
        method: smelt_hir::GlobalPatternMethod,
        pattern: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let held = self.operand_expr(pattern)?;
        if self.is_regexp_type(self.operand_ty(pattern)?)? {
            return Ok(RustExpr::atom(format!(
                "smelt_global_regexp({held}, {method:?})",
                held = held.cloned_value().delimited(),
                method = method.text()
            )));
        }
        let kept = held.cloned_value();
        self.by_held_regexp(
            pattern,
            &format!(
                "smelt_global_regexp({HELD_REGEXP}.clone(), {method:?}).map(|_| {kept})",
                method = method.text(),
                kept = kept.delimited()
            ),
            &RustExpr::chain(format!("Ok({})", kept.delimited())),
        )
    }

    /// The statement that binds a receiver needing a conversion to text, or
    /// nothing, and the expression both branches then read it by.
    fn bound_receiver(
        &self,
        haystack: &Operand,
        haystack_text: RustExpr,
    ) -> Result<(String, RustExpr), EmitError> {
        if self.is_text_operand(haystack)? {
            return Ok((String::new(), haystack_text));
        }
        Ok((
            format!("let smelt_haystack = {}; ", haystack_text.delimited()),
            RustExpr::path("smelt_haystack"),
        ))
    }

    /// Whether `operand` is a string already, so that reading it converts
    /// nothing.
    fn is_text_operand(&self, operand: &Operand) -> Result<bool, EmitError> {
        let ty = self.operand_ty(operand)?;
        Ok(self.mir.types.get(ty).is_some_and(Type::is_text))
    }

    /// The pieces of `haystack.split(separator)` where the separator may hold a
    /// `RegExp`, a text or, for the whole string in one piece, `undefined`.
    pub(super) fn pattern_split_expr(
        &self,
        haystack: &Operand,
        separator: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "string split")?;
        let separator_ty = self.operand_ty(separator)?;
        let may_be_absent = matches!(
            self.mir.types.get(separator_ty),
            Some(Type::Optional(..) | Type::None(_))
        );
        if !may_be_absent && !self.may_hold_regexp(separator)? {
            let separator_text = self.pattern_text_expr(separator, "string split")?;
            return Ok(self.text_split_expr(&haystack_text, &separator_text));
        }
        let (bound, receiver) = self.bound_receiver(haystack, haystack_text)?;
        let whole = format!("vec![{}]", receiver.delimited());
        let undefined = self.indexes_utf16()
            && self.optional_absence(separator_ty) == smelt_hir::Absence::Undefined;
        let by_text = match self.mir.types.get(separator_ty) {
            Some(Type::None(_)) if undefined => {
                return Ok(after_binding(&bound, RustExpr::atom(whole)));
            }
            Some(Type::Optional(inner, _)) if undefined && self.is_regexp_type(*inner)? => {
                RustExpr::atom(whole)
            }
            separator_type => {
                let separator_text = self.pattern_text_expr(separator, "string split")?;
                let pieces = self.text_split_expr(&receiver, &separator_text);
                if undefined && matches!(separator_type, Some(Type::Optional(..))) {
                    RustExpr::atom(format!(
                        "if {place}.is_none() {{ {whole} }} else {{ {pieces} }}",
                        place = self.operand_borrow_expr(separator)?.tight(),
                        pieces = pieces.delimited()
                    ))
                } else {
                    pieces
                }
            }
        };
        let by_regexp = format!(
            "{HELD_REGEXP}.split_string({receiver})",
            receiver = receiver.looked_at().delimited()
        );
        let answer = self.by_held_regexp(separator, &by_regexp, &by_text)?;
        Ok(after_binding(&bound, answer))
    }

    /// Whether `pattern` can hold a `RegExp`, in a declared arm or erased.
    fn may_hold_regexp(&self, pattern: &Operand) -> Result<bool, EmitError> {
        let pattern_ty = self.operand_ty(pattern)?;
        if self.regexp_arm(pattern_ty)?.is_some() {
            return Ok(true);
        }
        let value_ty = match self.mir.types.get(pattern_ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => pattern_ty,
        };
        Ok(self.renders_erased(value_ty)? && self.context.demand().has(Need::DepRegress))
    }

    /// `by_regexp` when `pattern` holds a `RegExp`, else `by_text`.
    ///
    /// `by_regexp` reads the expression as [`HELD_REGEXP`]. A declared union or
    /// optional is tested by a Rust pattern on its own arms; only an erased
    /// value is asked at run time (`smelt_held_regexp`), and only in a program
    /// that has a `RegExp` at all.
    fn by_held_regexp(
        &self,
        pattern: &Operand,
        by_regexp: &str,
        by_text: &RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let pattern_ty = self.operand_ty(pattern)?;
        let place = self.operand_borrow_expr(pattern)?;
        if let Some(arm) = self.regexp_arm(pattern_ty)? {
            return Ok(RustExpr::atom(format!(
                "(if let {arm} = {place} {{ {by_regexp} }} else {{ {by_text} }})",
                place = place.looked_at().delimited(),
                by_text = by_text.delimited()
            )));
        }
        if !self.may_hold_regexp(pattern)? {
            return Ok(by_text.clone());
        }
        let optional = matches!(self.mir.types.get(pattern_ty), Some(Type::Optional(..)));
        let held = if optional {
            format!("{}.as_ref().and_then(smelt_held_regexp)", place.tight())
        } else {
            format!("smelt_held_regexp(&{})", place.tight())
        };
        Ok(RustExpr::atom(format!(
            "(if let Some({HELD_REGEXP}) = {held} {{ {by_regexp} }} else {{ {by_text} }})",
            by_text = by_text.delimited()
        )))
    }

    /// `call` on the `RegExp` that `pattern` holds, which it searches `haystack` with.
    ///
    /// An arm of a declared union is matched where it is. Any other value is converted
    /// to a `RegExp` first, and so is a union if the haystack is one whose conversion
    /// to text can run code of the program: it may assign the variable of the union.
    pub(super) fn on_regexp(
        &self,
        pattern: &Operand,
        haystack: &Operand,
        call: impl Fn(&RustExpr) -> RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let converted = call(&self.regexp_operand_expr(pattern)?);
        let types = &self.mir.types;
        let is_union = matches!(types.get(self.operand_ty(pattern)?), Some(Type::Union(_)));
        let is_text = types
            .get(self.operand_ty(haystack)?)
            .is_some_and(Type::is_text);
        if !is_union || !is_text || self.regexp_arm(self.operand_ty(pattern)?)?.is_none() {
            return Ok(converted);
        }
        let held = call(&RustExpr::path(HELD_REGEXP.to_owned()));
        self.by_held_regexp(pattern, &held.delimited().to_string(), &converted)
    }

    /// The text of a pattern that holds no `RegExp`.
    fn pattern_text_expr(&self, pattern: &Operand, context: &str) -> Result<RustExpr, EmitError> {
        let pattern_ty = self.operand_ty(pattern)?;
        // Without its `RegExp`, an optional `RegExp` is only the absent value.
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(pattern_ty)
            && self.is_regexp_type(*inner)?
        {
            return Ok(self.text_literal(self.absent_text_of(pattern_ty)));
        }
        self.string_like_operand_expr(pattern, context)
    }

    /// The Rust pattern that matches the values of `ty` holding a `RegExp`,
    /// binding it; `None` when no declared arm of `ty` holds one.
    fn regexp_arm(&self, ty: TypeId) -> Result<Option<String>, EmitError> {
        if self.is_regexp_type(ty)? {
            return Ok(Some(HELD_REGEXP.to_owned()));
        }
        if let Some(Type::Optional(inner, _)) = self.mir.types.get(ty) {
            return Ok(self.regexp_arm(*inner)?.map(|arm| format!("Some({arm})")));
        }
        let mut arms = Vec::new();
        for (index, member) in self
            .concrete_union_members(ty)
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            if let Some(arm) = self.regexp_arm(*member)? {
                arms.push(format!("{}::M{index}({arm})", self.union_name(ty)));
            }
        }
        Ok((!arms.is_empty()).then(|| arms.join(" | ")))
    }

    /// Whether `ty` is the runtime's own `RegExp`.
    fn is_regexp_type(&self, ty: TypeId) -> Result<bool, EmitError> {
        match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) => self.is_regexp_class_symbol(*name),
            _ => Ok(false),
        }
    }
}

/// `answer` after the statement `bound`, or alone when nothing is bound.
fn after_binding(bound: &str, answer: RustExpr) -> RustExpr {
    if bound.is_empty() {
        return answer;
    }
    RustExpr::atom(format!("{{ {bound}{} }}", answer.delimited()))
}
