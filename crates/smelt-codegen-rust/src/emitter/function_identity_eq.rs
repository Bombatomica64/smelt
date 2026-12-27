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
//! * a class instance's identity is its cell's address, the key a record built
//!   from it names;
//! * a token record's identity is its token's key, else (a record no function
//!   built) the record's own: its cell address for a reference record, none
//!   (`0`) for a by-value record, which then equals nothing but is never
//!   compared by identity otherwise either.
//!
//! Either side may be absent (`k.self === k.owner` with `owner?: Knot`): the
//! keys are then compared as `Option`s, so nothing is converted to the other
//! side's type to be compared. `includes` and `indexOf` compare each element
//! by the same keys.
//!
//! With the identity registry present (`Need::FunctionIdentity`), function keys go
//! through `smelt_function_identity_of`, so an adapter of the function
//! (`smelt_link_function_identity`) is the same function here too.

use super::operators::FunctionKeyForm;
use super::*;
use crate::rust::RustExpr;

/// How the identity key of one side is spelled, which both sides share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeyShape {
    /// `usize`: neither side can be absent.
    Key,
    /// `Option<usize>`: `None` for an absent value.
    Optional,
    /// `Option<Option<usize>>`: `None` for `undefined`, `Some(None)` for
    /// `null`, which `===` tells apart.
    Apart,
}

impl KeyShape {
    /// `key` in this shape.
    fn present(self, key: &str) -> String {
        match self {
            Self::Key => key.to_owned(),
            Self::Optional => format!("Some({key})"),
            Self::Apart => format!("Some(Some({key}))"),
        }
    }
}

/// How two values compare by the keys of what they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TokenRule {
    /// The shape of both keys.
    shape: KeyShape,
    /// Whether a side may be a record nothing built, whose key `0` is equal to
    /// no other.
    may_lack_key: bool,
}

/// The name the reference to a present value is bound to while its key is read.
const HELD: &str = "smelt_held";

impl FunctionEmitter<'_> {
    /// How `lhs op rhs` compares by identity, when one side is a record that
    /// names what it was built from and the other a function, a class instance or
    /// another such record, either of which may be absent. `None` for every other
    /// pair.
    ///
    /// An absent value equals an absent one only, and `===` tells `null` from
    /// `undefined`.
    pub(super) fn token_rule(
        &self,
        op: smelt_hir::BinOp,
        left: TypeId,
        right: TypeId,
    ) -> Option<TokenRule> {
        if !op.is_equality() || !self.is_token_pair(left, right) {
            return None;
        }
        let loose = matches!(
            op,
            smelt_hir::BinOp::JsLooseEq | smelt_hir::BinOp::JsLooseNotEq
        );
        let shape = self.key_shape(left, right, loose);
        // `toEqual` compares two values that may be absent by their contents.
        if shape != KeyShape::Key && matches!(op, smelt_hir::BinOp::Eq | smelt_hir::BinOp::NotEq) {
            return None;
        }
        Some(TokenRule {
            shape,
            may_lack_key: self.is_keyless_type(left) || self.is_keyless_type(right),
        })
    }

    /// Writes the equality `rule` decides, or its negation.
    pub(super) fn write_tokens(
        &self,
        rule: TokenRule,
        lhs: &Operand,
        rhs: &Operand,
        negated: bool,
    ) -> Result<RustExpr, EmitError> {
        let (left, right) = (
            self.identity_side(lhs, rule.shape)?,
            self.identity_side(rhs, rule.shape)?,
        );
        if rule.may_lack_key {
            let equal = format!(
                "{{ let (smelt_left, smelt_right) = ({left}, {right}); smelt_left == smelt_right && smelt_left != {none} }}",
                none = rule.shape.present("0")
            );
            return Ok(if negated {
                RustExpr::loose(format!("!{equal}"))
            } else {
                RustExpr::atom(equal)
            });
        }
        let sign = if negated { "!=" } else { "==" };
        Ok(RustExpr::loose(format!("{left} {sign} {right}")))
    }

    /// The search of a list of `item_ty` for `needle` by identity, as
    /// `includes` and `indexOf` search it: the needle's key to bind as
    /// `smelt_needle`, and the test that `smelt_item`, a reference to an
    /// element, has it. `None` for a pair
    /// [`Self::token_rule`] does not compare.
    pub(super) fn token_member_search(
        &self,
        item_ty: TypeId,
        needle: &Operand,
    ) -> Result<Option<(String, String)>, EmitError> {
        let needle_ty = self.operand_ty(needle)?;
        if !self.indexes_utf16() || !self.is_token_pair(item_ty, needle_ty) {
            return Ok(None);
        }
        let shape = self.key_shape(item_ty, needle_ty, false);
        let item = self.reference_side("smelt_item", item_ty, shape)?;
        let test = if self.is_keyless_type(item_ty) || self.is_keyless_type(needle_ty) {
            format!(
                "smelt_needle != {none} && {item} == smelt_needle",
                none = shape.present("0")
            )
        } else {
            format!("{item} == smelt_needle")
        };
        Ok(Some((self.identity_side(needle, shape)?, test)))
    }

    /// Whether values of these two types, when present, compare by the identity
    /// a record names: one is such a record, and the other a function, a class
    /// instance a record may have been built from (a reference class: its cell
    /// is its identity), or another such record.
    fn is_token_pair(&self, left_ty: TypeId, right_ty: TypeId) -> bool {
        let (left, right) = (self.present_type(left_ty), self.present_type(right_ty));
        let is_origin = |ty: TypeId| {
            matches!(self.mir.types.get(ty), Some(Type::Function(_)))
                || self.instance_cell_class(ty)
                || self.token_record(ty).is_some()
        };
        (self.token_record(left).is_some() && is_origin(right))
            || (self.token_record(right).is_some() && is_origin(left))
    }

    /// `ty` without the optional layers around it.
    fn present_type(&self, ty: TypeId) -> TypeId {
        smelt_hir::type_normalize::peel_optional(&self.mir.types, ty).0
    }

    /// The shape the keys of two values of these types compare in.
    fn key_shape(&self, left_ty: TypeId, right_ty: TypeId, loose: bool) -> KeyShape {
        let absences = |ty: TypeId| {
            let (_, undefined, null) =
                smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
            (undefined, null)
        };
        let (left, right) = (absences(left_ty), absences(right_ty));
        let (undefined, null) = (left.0 || right.0, left.1 || right.1);
        if !undefined && !null {
            KeyShape::Key
        } else if undefined && null && !loose {
            KeyShape::Apart
        } else {
            KeyShape::Optional
        }
    }

    /// Whether converting a value of type `source` to `target` keeps which
    /// object it is: the record is seen in place (`crate::structural_views`),
    /// or a class instance becomes a record that names it.
    pub(super) fn keeps_identity_at(&self, source: TypeId, target: TypeId) -> bool {
        self.sees_in_place(source, target)
            || (self.token_record(target).is_some() && self.instance_cell_class(source))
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

    /// Whether a value of type `ty`, when present, may have no key: a record
    /// held by value that nothing built, whose key reads `0`.
    fn is_keyless_type(&self, ty: TypeId) -> bool {
        self.token_record(self.present_type(ty))
            .is_some_and(|record| !self.context.is_reference_class(record))
    }

    /// `key` resolved through the identity registry, when the program has one.
    fn canonical_key(&self, key: &str) -> String {
        if self.context.demand().has(Need::FunctionIdentity) {
            format!("smelt_function_identity_of({key})")
        } else {
            key.to_owned()
        }
    }

    /// The address of the object `held`, a record of type `ty`.
    fn held_address(&self, held: &str, ty: TypeId) -> Result<String, EmitError> {
        match self.mir.types.get(ty) {
            Some(Type::Class { name, .. }) => Ok(crate::structural_views::cases::address_text(
                self.context,
                *name,
                held,
            )),
            _ => Err(EmitError::new("a value with a cell is no record")),
        }
    }

    /// The identity key of the value `held`, the name of a reference to a
    /// present value of type `ty` (see the module docs).
    fn held_key(&self, held: &str, ty: TypeId) -> Result<String, EmitError> {
        let field = crate::function_identity::FUNCTION_IDENTITY_FIELD;
        let Some(record) = self.token_record(ty) else {
            return if self.instance_cell_class(ty) {
                // The address of the instance's cell is the key a record built
                // from it holds.
                self.held_address(held, ty)
            } else {
                Ok(self.canonical_key(&self.function_reference_key(&RustExpr::path(held), ty)?))
            };
        };
        let mapped = self.canonical_key("smelt_key");
        let is_plain_key = mapped == "smelt_key";
        Ok(if self.context.is_reference_class(record) {
            let address = self.held_address(held, ty)?;
            let read = format!("let smelt_key = {held}.0.borrow().{field}.key();");
            if is_plain_key {
                format!("{{ {read} smelt_key.unwrap_or({address}) }}")
            } else {
                format!("{{ {read} smelt_key.map_or({address}, |smelt_key| {mapped}) }}")
            }
        } else if is_plain_key {
            format!("{held}.{field}.key().unwrap_or(0)")
        } else {
            format!("{held}.{field}.key().map_or(0, |smelt_key| {mapped})")
        })
    }

    /// The identity key of what `reference`, a reference to a value of type
    /// `ty`, holds, in `shape`.
    fn reference_side(
        &self,
        reference: &str,
        ty: TypeId,
        shape: KeyShape,
    ) -> Result<String, EmitError> {
        let (present, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        if !undefined && !null {
            return Ok(shape.present(&self.held_key(reference, present)?));
        }
        let key = self.held_key(HELD, present)?;
        let mapped = format!("{reference}.as_ref().map(|{HELD}| {key})");
        Ok(match (shape, undefined && null) {
            (KeyShape::Apart, true) => format!(
                "{reference}.as_ref().map(|smelt_slot| smelt_slot.as_ref().map(|{HELD}| {key}))"
            ),
            (KeyShape::Apart, false) if undefined => format!("{mapped}.map(Some)"),
            (KeyShape::Apart, false) => format!("Some({mapped})"),
            (_, true) => {
                format!("{reference}.as_ref().and_then(Option::as_ref).map(|{HELD}| {key})")
            }
            (_, false) => mapped,
        })
    }

    /// The identity key of `operand` in `shape`.
    fn identity_side(&self, operand: &Operand, shape: KeyShape) -> Result<String, EmitError> {
        let ty = self.operand_ty(operand)?;
        let (present, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.mir.types, ty);
        if undefined || null {
            let place = self.operand_value_place_expr(operand)?;
            return self.reference_side(&place.tight(), ty, shape);
        }
        // A function may be a borrowed parameter, with no handle to read.
        if matches!(self.mir.types.get(present), Some(Type::Function(_))) {
            let key = self.function_identity_key_text(operand, FunctionKeyForm::Key)?;
            return Ok(shape.present(&self.canonical_key(&key)));
        }
        let text = self.operand_expr(operand)?;
        Ok(shape.present(&if self.instance_cell_class(present)
            && self.token_record(present).is_none()
        {
            self.held_key(&text.tight(), present)?
        } else {
            // Parenthesized: a block that starts a statement ends it.
            format!(
                "({{ let {HELD} = &{text}; {key} }})",
                text = text.tight(),
                key = self.held_key(HELD, present)?
            )
        }))
    }
}
