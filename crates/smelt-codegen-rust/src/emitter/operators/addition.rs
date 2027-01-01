//! `+`: an addition, a concatenation, or whichever the values ask for.
//!
//! ECMAScript's `+` converts both operands with `ToPrimitive` and concatenates as
//! soon as one of the two is a string; only when neither is does it add. The
//! types say which, unless an operand is erased and the result with it.

use smelt_hir::{BinOp, Type, TypeId};
use smelt_mir::{Operand, Place};

use super::super::FunctionEmitter;
use crate::EmitError;
use crate::runtime_demand::Need;
use crate::rust::RustExpr;

/// A `+` that concatenates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) struct Concatenation {
    /// How the left operand becomes text.
    pub(in crate::emitter) left: Piece,
    /// How the right operand does.
    pub(in crate::emitter) right: Piece,
    /// Whether the text goes to a slot of another type: `buffer[0] += text` of a
    /// `(string | Promise<string>)[]`.
    pub(in crate::emitter) is_converted: bool,
}

/// How an operand becomes the text it adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::emitter) enum Piece {
    /// By its string form.
    Text,
    /// By the string form of its primitive, which the runtime asks it for.
    Primitive,
}

impl FunctionEmitter<'_> {
    /// Whether `op` is a `+` that adds or concatenates by the values: the
    /// result is erased and an operand is.
    pub(super) fn adds_by_value(
        &self,
        op: BinOp,
        left: TypeId,
        right: TypeId,
        dest_ty: TypeId,
    ) -> bool {
        op == BinOp::Add
            && self.mir.types.get(dest_ty) == Some(&Type::Unknown)
            && (self.may_be_dynamic(left) || self.may_be_dynamic(right))
    }

    /// Whether the value of an operand decides what a `+` does with it: it is
    /// erased, or it is an erased value that may be absent, as the `k` of
    /// `const [k, v] = untyped` is.
    fn may_be_dynamic(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => self.may_be_dynamic(*inner),
            _ => self.has_dynamic_shape(ty),
        }
    }

    /// The concatenation `op` is, if it is one.
    ///
    /// The destination says so when it is a string. One of another type is
    /// where a compound assignment writes its result back: then an operand that
    /// is, or may be, a string does. A number the frontend typed as one is an
    /// addition whatever the operands look like.
    pub(super) fn concatenation(
        &self,
        op: BinOp,
        left: TypeId,
        right: TypeId,
        dest_ty: TypeId,
    ) -> Option<Concatenation> {
        let is_text = self.is_text_type(dest_ty);
        let concatenates = is_text
            || (!self.is_numeric_type(dest_ty)
                && (self.may_be_text(left) || self.may_be_text(right)));
        if op != BinOp::Add || !concatenates {
            return None;
        }
        // `+` converts an object under its own hint. A concatenation whose
        // result is text says so by a conversion of the operand.
        let piece = |ty| {
            if !is_text && self.may_convert_itself(ty) {
                Piece::Primitive
            } else {
                Piece::Text
            }
        };
        Some(Concatenation {
            left: piece(left),
            right: piece(right),
            is_converted: !is_text,
        })
    }

    /// Whether a value of type `ty` is, or may be, a string, as the frontend's
    /// `has_static_string_type` says.
    ///
    /// A union with one string arm may: TypeScript types the whole `+` as
    /// `string` for it. Nothing is known of an `unknown` or a type parameter, so
    /// they answer `false`.
    fn may_be_text(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::String | Type::PyStr) => true,
            Some(Type::Optional(inner, _)) => self.may_be_text(*inner),
            Some(Type::Union(items)) => items.iter().any(|item| self.may_be_text(*item)),
            _ => false,
        }
    }

    /// Writes the concatenation of `lhs` and `rhs`.
    pub(super) fn write_concatenation(
        &self,
        concatenation: Concatenation,
        lhs: &Operand,
        rhs: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let string_ty = || self.type_id(Type::String);
        let primitive = |operand: &Operand| {
            self.primitive_cast_expr(
                smelt_hir::PrimitiveCastOp::ToPrimitive,
                operand,
                string_ty()?,
            )
        };
        let left = match concatenation.left {
            Piece::Primitive => primitive(lhs)?,
            Piece::Text => self.string_like_operand_expr(lhs, "string addition")?,
        };
        let right = match concatenation.right {
            Piece::Primitive => RustExpr::loose(format!("&{}", primitive(rhs)?.tight())),
            Piece::Text => self.appended_text_borrow(rhs)?,
        };
        let text = RustExpr::loose(format!("{} + {}", left.as_binary_operand(), right.as_str()));
        if !concatenation.is_converted {
            return Ok(text);
        }
        self.rendered_at_type(&text, string_ty()?, dest_ty, &self.render_scope())
    }

    /// The text `piece` adds to a string, borrowed: the right side of a
    /// concatenation and the argument of `push_str`.
    ///
    /// The text is only read, so a copied place (`&s.clone()`) borrows the place
    /// itself. A `name: &T` parameter's copy keeps its `.clone()`: dropping it
    /// would borrow the reference (`&&T`).
    pub(in crate::emitter) fn appended_text_borrow(
        &self,
        piece: &Operand,
    ) -> Result<RustExpr, EmitError> {
        if let Some(units) = self.code_unit_view(piece)? {
            return Ok(units);
        }
        if let Some(field) = self.lent_text_field(piece)? {
            return Ok(field.looked_at());
        }
        let text = self.string_like_operand_expr(piece, "string addition")?;
        Ok(
            if text.has_clone_tail() && !self.operand_renders_as_shared_reference(piece) {
                text.borrowed_value()
            } else {
                text.looked_at()
            },
        )
    }

    /// The view of a piece whose code units are in a plain array
    /// ([`super::super::code_unit_locals`]).
    fn code_unit_view(&self, piece: &Operand) -> Result<Option<RustExpr>, EmitError> {
        let Some(local) = piece
            .local()
            .filter(|local| self.code_unit_locals.contains_key(local))
        else {
            return Ok(None);
        };
        Ok(Some(RustExpr::atom(format!(
            "JsStr::from_units(&{units})",
            units = self.local_value(local)?.tight()
        ))))
    }

    /// A piece that is a text in an object, lent from its cell, also through the guard
    /// that the accessor of a view answers.
    fn lent_text_field(&self, piece: &Operand) -> Result<Option<RustExpr>, EmitError> {
        match piece.place() {
            Some(place) if self.is_text_type(self.operand_ty(piece)?) => {
                self.borrowed_field_expr(place)
            }
            _ => Ok(None),
        }
    }

    /// The texts of `pieces` after one another, each only looked at.
    pub(in crate::emitter) fn text_concat_expr(
        &self,
        pieces: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let view = |piece| {
            if let Some(units) = self.code_unit_view(piece)? {
                return Ok(units);
            }
            let text = match self.lent_text_field(piece)? {
                Some(field) => field,
                None => self
                    .string_like_operand_expr(piece, "text concatenation")?
                    .inspected(),
            };
            Ok(text)
        };
        let borrow = |piece| self.appended_text_borrow(piece);
        let is_js = self.indexes_utf16();
        let texts: Result<Vec<RustExpr>, EmitError> = if is_js {
            pieces.iter().map(view).collect()
        } else {
            pieces.iter().map(borrow).collect()
        };
        let texts: Vec<String> = texts?.into_iter().map(RustExpr::into_string).collect();
        let listed = texts.join(", ");
        Ok(RustExpr::chain(if is_js {
            format!("smelt_concat!({listed})")
        } else {
            format!("<[&str]>::concat(&[{listed}])")
        }))
    }

    /// The statement adding `piece` at the end of a string: `push` writes it from
    /// the borrowed text it is handed.
    ///
    /// `push` may take a cell's mutable borrow before it evaluates its argument.
    /// A piece that reads a cell of its own (`this.text += other.text`, where
    /// `other` can be `this`) is therefore read first, by a `let`.
    pub(in crate::emitter) fn text_append_statement(
        &self,
        piece: &Operand,
        push: impl FnOnce(&str) -> String,
    ) -> Result<String, EmitError> {
        let holds_no_borrow = match piece {
            Operand::Const(_) => true,
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                self.local_shared_cell(*local)?.is_none()
                    && self
                        .mir
                        .types
                        .get(self.local_decl(*local)?.ty)
                        .is_some_and(|ty| ty.is_text() || matches!(ty, Type::Float | Type::Int))
            }
            Operand::Copy(_) | Operand::Move(_) => false,
        };
        if holds_no_borrow {
            let text = self.appended_text_borrow(piece)?;
            return Ok(format!("{};", push(text.delimited())));
        }
        let text = self.string_like_operand_expr(piece, "string addition")?;
        Ok(format!(
            "{{ let smelt_piece = {text}; {push}; }}",
            text = text.delimited(),
            push = push("&smelt_piece")
        ))
    }

    /// Writes `lhs + rhs` of two values of which one is erased, for an erased
    /// result (ECMA-262 `ApplyStringOrNumericBinaryOperator`).
    ///
    /// An operand that is a string or an object (whose primitive is a string)
    /// makes `+` concatenate the two texts; two bigints add as bigints, a bigint
    /// beside a number is a `TypeError`, a symbol is a `TypeError`, and anything
    /// else adds the two numbers.
    pub(super) fn write_dynamic_addition(
        &self,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let (lhs_ty, rhs_ty) = (self.operand_ty(lhs)?, self.operand_ty(rhs)?);
        // Both operands are evaluated before either is converted. A primitive
        // is its own conversion.
        let converts = self.may_convert_itself(lhs_ty) || self.may_convert_itself(rhs_ty);
        // A `Number` object adds as the number it holds.
        let out_of_box = |value: RustExpr, ty| {
            if !converts
                && self.has_dynamic_shape(ty)
                && self.context.demand().has(Need::BoxedPrimitives)
            {
                RustExpr::chain(format!("smelt_out_of_box({})", value.delimited()))
            } else {
                value
            }
        };
        let lhs_text = out_of_box(self.erase(lhs)?, lhs_ty);
        let rhs_text = out_of_box(self.erase(rhs)?, rhs_ty);
        let mut to_primitives = String::new();
        let mut bound_name = |ty, value: &'static str, primitive: &'static str| {
            let already_primitive = matches!(
                self.mir.types.get(ty),
                Some(
                    Type::Float
                        | Type::Int
                        | Type::FixedInt(_)
                        | Type::BigInt
                        | Type::Variants(_)
                        | Type::String
                        | Type::Bool
                )
            );
            if !converts || already_primitive {
                return primitive;
            }
            to_primitives.push_str(&format!(
                "let {primitive} = smelt_erased_to_primitive({value}, \"default\"); "
            ));
            value
        };
        let lhs_name = bound_name(lhs_ty, "smelt_add_left", "smelt_add_lhs");
        let rhs_name = bound_name(rhs_ty, "smelt_add_right", "smelt_add_rhs");
        let to_text = self.js_string_coercion_match_expr(
            &RustExpr::path("smelt_add_operand"),
            self.absent_spelling(),
            true,
        )?;
        let bigint_arms = self.bigint_unknown_arm(
            "(SmeltUnknown::BigInt(smelt_left), SmeltUnknown::BigInt(smelt_right)) => SmeltUnknown::BigInt(smelt_left + smelt_right), \
             (SmeltUnknown::BigInt(_), _) | (_, SmeltUnknown::BigInt(_)) => smelt_add_type_error(\"Cannot mix BigInt and other types, use explicit conversions\"),",
        );
        Ok(RustExpr::atom(self.carrier_format(self.carrier()?, format_args!(
            "{{ let {lhs_name}: SmeltUnknown = {lhs_text}; let {rhs_name}: SmeltUnknown = {rhs_text}; {to_primitives}\
             let smelt_add_type_error = |smelt_message: &str| -> SmeltUnknown {{ smelt_panic_throw(smelt_throw(SmeltUnknown::Object(SmeltObject::new(::std::vec::Vec::from([(\"__smelt_error\".to_owned(), SmeltUnknown::String(\"TypeError\".into())), (\"message\".to_owned(), SmeltUnknown::String(smelt_message.into())), (\"stack\".to_owned(), SmeltUnknown::Undefined), (\"cause\".to_owned(), SmeltUnknown::Undefined)]))))) }}; \
             let smelt_add_concatenates = |smelt_value: &SmeltUnknown| matches!(smelt_value, SmeltUnknown::String(_) | SmeltUnknown::Array(_) | SmeltUnknown::Object(_) | SmeltUnknown::Function(_) | SmeltUnknown::Promise(_)); \
             let smelt_add_strings = smelt_add_concatenates(&smelt_add_lhs) || smelt_add_concatenates(&smelt_add_rhs); \
             if matches!(smelt_add_lhs, SmeltUnknown::Symbol(_)) || matches!(smelt_add_rhs, SmeltUnknown::Symbol(_)) {{ \
             smelt_add_type_error(if smelt_add_strings {{ \"Cannot convert a Symbol value to a string\" }} else {{ \"Cannot convert a Symbol value to a number\" }}) \
             }} else if smelt_add_strings {{ \
             let smelt_add_text = |smelt_add_operand: SmeltUnknown| -> JsString {{ {to_text} }}; \
             let mut smelt_sum = smelt_add_text(smelt_add_lhs); smelt_sum += &smelt_add_text(smelt_add_rhs); SmeltUnknown::String(smelt_sum) \
             }} else {{ match (smelt_add_lhs, smelt_add_rhs) {{ {bigint_arms}(smelt_left, smelt_right) => SmeltUnknown::Number(smelt_unknown_to_number(&smelt_left) + smelt_unknown_to_number(&smelt_right)) }} }} }}",
            lhs_text = lhs_text.delimited(),
            rhs_text = rhs_text.delimited(),
            to_text = to_text.delimited(),
        ))))
    }
}
