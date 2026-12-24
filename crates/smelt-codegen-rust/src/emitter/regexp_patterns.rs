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
    pub(super) fn pattern_replace_expr(
        &self,
        op: smelt_hir::StringReplaceOp,
        haystack: &Operand,
        pattern: &Operand,
        replacement: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let haystack_text = self.string_like_operand_expr(haystack, "string replace")?;
        let replacement_text = self.string_like_operand_expr(replacement, "string replace")?;
        let force_all = matches!(op, smelt_hir::StringReplaceOp::All);
        let by_regexp = format!(
            "{HELD_REGEXP}.replace_string(&{haystack}, &{replacement}, {force_all})",
            haystack = haystack_text.tight(),
            replacement = replacement_text.tight()
        );
        let pattern_text = self.pattern_text_expr(pattern, "string replace")?;
        let by_text = self.text_replace_expr(op, &haystack_text, &pattern_text, &replacement_text);
        self.by_held_regexp(pattern, &by_regexp, by_text)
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
        let whole = format!("vec![{}]", haystack_text.delimited());
        let undefined = self.indexes_utf16()
            && self.optional_absence(separator_ty) == smelt_hir::Absence::Undefined;
        let by_text = match self.mir.types.get(separator_ty) {
            Some(Type::None(_)) if undefined => return Ok(RustExpr::atom(whole)),
            Some(Type::Optional(inner, _)) if undefined && self.is_regexp_type(*inner)? => {
                RustExpr::atom(whole)
            }
            separator_type => {
                let separator_text = self.pattern_text_expr(separator, "string split")?;
                let pieces = self.text_split_expr(&haystack_text, &separator_text);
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
            "{HELD_REGEXP}.split_string(&{haystack})",
            haystack = haystack_text.tight()
        );
        self.by_held_regexp(separator, &by_regexp, by_text)
    }

    /// `by_regexp` when `pattern` holds a `RegExp`, else `by_text`.
    ///
    /// `by_regexp` reads the expression as [`HELD_REGEXP`]. A declared union or
    /// optional is tested by a Rust pattern on its own arms; only an erased
    /// value is asked for the marker its `RegExp` carries, and only in a
    /// program that has a `RegExp` at all.
    fn by_held_regexp(
        &self,
        pattern: &Operand,
        by_regexp: &str,
        by_text: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let pattern_ty = self.operand_ty(pattern)?;
        let place = self.operand_borrow_expr(pattern)?;
        if let Some(arm) = self.regexp_arm(pattern_ty)? {
            return Ok(RustExpr::atom(format!(
                "(if let {arm} = &{place} {{ {by_regexp} }} else {{ {by_text} }})",
                place = place.tight(),
                by_text = by_text.delimited()
            )));
        }
        let (value_ty, optional) = match self.mir.types.get(pattern_ty) {
            Some(Type::Optional(inner, _)) => (*inner, true),
            _ => (pattern_ty, false),
        };
        if !self.renders_erased(value_ty)? || !self.context.demand().has(Need::DepRegress) {
            return Ok(by_text);
        }
        let object = "smelt_pattern @ SmeltUnknown::Object(smelt_object)";
        let arm = if optional {
            format!("Some({object})")
        } else {
            object.to_owned()
        };
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "(match &{place} {{ {arm} if smelt_object.contains_key(\"__smelt_regexp\") => {{ let {HELD_REGEXP} = <SmeltRegExp as SmeltFromUnknown>::smelt_from_unknown(smelt_pattern.clone()); {by_regexp} }}, _ => {{ {by_text} }} }})",
            place = place.tight(),
            by_text = by_text.delimited()
        ))))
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
                arms.push(format!("{}::M{index}({arm})", union::union_name(ty)));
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
