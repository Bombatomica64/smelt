//! Equality between a function and a record built from it
//! ([`crate::function_identity`], design decision C1).
//!
//! `const n: Named = hello; n === hello` is `true` in JavaScript: the record is
//! the function. A record carrying the function-identity token answers for
//! the function it was built from, so every equality operator (`===`, `==`,
//! `Object.is` and their negations; on objects they all compare references)
//! between such a record and a function, or between two such records,
//! compares identities:
//!
//! * a function's identity is its key (`function_identity_key_text`);
//! * a token record's identity is its token's key, else (a record no function
//!   built) the record's own: its cell address for a reference record, none
//!   for a by-value record, which then equals nothing but is never compared
//!   by identity otherwise either.
//!
//! A side that may be absent (`handlers[0]`, an optional record) has no
//! identity when it is, so it equals no function; two absences of one kind are
//! equal, and `==` takes `null` and `undefined` for one kind.
//!
//! With the identity registry present (`Need::FunctionIdentity`), function keys go
//! through `smelt_function_identity_of`, so an adapter of the function
//! (`smelt_link_function_identity`) is the same function here too.

use super::binary_ops::FunctionKeyForm;
use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// `lhs op rhs` by function identity when one side is a record carrying
    /// the function-identity token and the other is a function value or
    /// another such record. `None` for every other pair.
    pub(super) fn function_token_equality_expr(
        &self,
        op: smelt_hir::BinOp,
        lhs: &Operand,
        rhs: &Operand,
    ) -> Result<Option<RustExpr>, EmitError> {
        if !op.is_equality() {
            return Ok(None);
        }
        let peeled = |operand: &Operand| {
            self.operand_ty(operand)
                .map(|ty| smelt_hir::type_normalize::peel_optional(&self.mir.types, ty))
        };
        let (lhs_ty, lhs_undefined, lhs_null) = peeled(lhs)?;
        let (rhs_ty, rhs_undefined, rhs_null) = peeled(rhs)?;
        let (lhs_record, rhs_record) = (self.token_record(lhs_ty), self.token_record(rhs_ty));
        // The other side is a function, or a class instance a record may
        // have been built from (a reference class: its cell is its identity).
        let is_origin = |ty: TypeId| {
            matches!(self.mir.types.get(ty), Some(Type::Function(_)))
                || self.instance_cell_class(ty)
        };
        let applies = match (lhs_record, rhs_record) {
            (Some(_), Some(_)) => true,
            (Some(_), None) => is_origin(rhs_ty),
            (None, Some(_)) => is_origin(lhs_ty),
            (None, None) => false,
        };
        if !applies {
            return Ok(None);
        }
        let left = self.function_identity_side(lhs, lhs_record)?;
        let right = self.function_identity_side(rhs, rhs_record)?;
        let absent = self.both_absent_test(
            op,
            (lhs, (lhs_undefined, lhs_null)),
            (rhs, (rhs_undefined, rhs_null)),
        )?;
        let equal = format!(
            "{{ let (smelt_left, smelt_right): (Option<usize>, Option<usize>) = ({left}, {right}); smelt_left.is_some() && smelt_left == smelt_right{absent} }}"
        );
        Ok(Some(if op.is_negated_equality() {
            RustExpr::loose(format!("!{equal}"))
        } else {
            RustExpr::atom(equal)
        }))
    }

    /// The rest of an equality ` || ..` that holds when both sides are absent
    /// alike, each given with whether it may be `undefined` and `null`; empty
    /// when they cannot be.
    fn both_absent_test(
        &self,
        op: smelt_hir::BinOp,
        (lhs, (lhs_undefined, lhs_null)): (&Operand, (bool, bool)),
        (rhs, (rhs_undefined, rhs_null)): (&Operand, (bool, bool)),
    ) -> Result<String, EmitError> {
        if !(lhs_undefined || lhs_null) || !(rhs_undefined || rhs_null) {
            return Ok(String::new());
        }
        let (left, right) = (
            self.operand_value_place_expr(lhs)?,
            self.operand_value_place_expr(rhs)?,
        );
        let (left, right) = (left.tight(), right.tight());
        if matches!(
            op,
            smelt_hir::BinOp::JsLooseEq | smelt_hir::BinOp::JsLooseNotEq
        ) {
            let absent = |text: &str, both: bool| {
                if both {
                    format!("!matches!({text}, Some(Some(_)))")
                } else {
                    format!("{text}.is_none()")
                }
            };
            return Ok(format!(
                " || ({} && {})",
                absent(&left, lhs_undefined && lhs_null),
                absent(&right, rhs_undefined && rhs_null)
            ));
        }
        // `null` is the inner `None` beside an `undefined`, and the only one alone.
        let is_null = |text: &str, beside_undefined: bool| {
            if beside_undefined {
                format!("matches!({text}, Some(None))")
            } else {
                format!("{text}.is_none()")
            }
        };
        let mut test = String::new();
        if lhs_undefined && rhs_undefined {
            test.push_str(&format!(" || ({left}.is_none() && {right}.is_none())"));
        }
        if lhs_null && rhs_null {
            test.push_str(&format!(
                " || ({} && {})",
                is_null(&left, lhs_undefined),
                is_null(&right, rhs_undefined)
            ));
        }
        Ok(test)
    }

    /// Whether `ty` is a reference class: a class instance with a shared cell,
    /// whose address is its identity.
    fn instance_cell_class(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Class { name, .. })
            if self.mir.has_class(*name) && self.context.is_reference_class(*name))
    }

    /// The record `ty` names when its values carry the function-identity
    /// token, or `None`.
    fn token_record(&self, ty: TypeId) -> Option<Symbol> {
        match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) if self.context.carries_function_identity(*name) => {
                Some(*name)
            }
            _ => None,
        }
    }

    /// The identity of `operand` as an `Option<usize>` expression: a
    /// function's key, or a token record's (see the module docs).
    fn function_identity_side(
        &self,
        operand: &Operand,
        record: Option<Symbol>,
    ) -> Result<String, EmitError> {
        let operand_ty = self.operand_ty(operand)?;
        let (base, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, operand_ty);
        if undefined || null {
            // The present value's identity; an absent one has none.
            let present = if undefined && null {
                ".as_ref().and_then(|smelt_value| smelt_value.as_ref())"
            } else {
                ".as_ref()"
            };
            let value = RustExpr::path("smelt_value");
            let key = if let Some(record_name) = record {
                self.token_record_key(&value, record_name)
            } else if self.instance_cell_class(base) {
                Self::instance_cell_key(&value)
            } else {
                let key = self.function_reference_key(&value, base)?;
                format!("Some({})", self.canonical_function_key(&key))
            };
            return Ok(format!(
                "{operand}{present}.and_then(|smelt_value| {key})",
                operand = self.operand_value_place_expr(operand)?.tight()
            ));
        }
        if let Some(record_name) = record {
            return Ok(self.token_record_key(&self.operand_expr(operand)?, record_name));
        }
        if self.instance_cell_class(base) {
            return Ok(Self::instance_cell_key(&self.operand_expr(operand)?));
        }
        let key = self.function_identity_key_text(operand, FunctionKeyForm::Key)?;
        Ok(format!("Some({})", self.canonical_function_key(&key)))
    }

    /// The identity of the class instance `text`: its cell's address, the key a
    /// record built from it holds.
    fn instance_cell_key(text: &RustExpr) -> String {
        format!(
            "Some(::std::rc::Rc::as_ptr(&{text}.0) as *const () as usize)",
            text = text.tight()
        )
    }

    /// The identity of `text`, a value of the token record `record_name`.
    fn token_record_key(&self, text: &RustExpr, record_name: Symbol) -> String {
        let field = crate::function_identity::FUNCTION_IDENTITY_FIELD;
        let mapped = self.canonical_function_key("smelt_key");
        if self.context.is_reference_class(record_name) {
            format!(
                "{{ let smelt_record = &{text}.0; Some(smelt_record.borrow().{field}.key().map_or(::std::rc::Rc::as_ptr(smelt_record) as *const () as usize, |smelt_key| {mapped})) }}",
                text = text.tight()
            )
        } else {
            format!(
                "{text}.{field}.key().map(|smelt_key| {mapped})",
                text = text.tight()
            )
        }
    }

    /// The function key `key`, or the one of the function it adapts.
    fn canonical_function_key(&self, key: &str) -> String {
        if self.context.demand().has(Need::FunctionIdentity) {
            format!("smelt_function_identity_of({key})")
        } else {
            key.to_owned()
        }
    }
}
