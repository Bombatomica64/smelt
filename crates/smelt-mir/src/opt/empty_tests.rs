//! Ask whether a value is empty instead of counting it.
//!
//! ```text
//! %1 = len xs;  %2 = %1 == 0    =>   %2 = is_empty xs
//! %1 = len xs;  %2 = %1 > 0     =>   %2 = is_not_empty xs
//! ```
//!
//! A length is a non-negative integer, so each of `== 0`, `< 1` and `<= 0` says
//! there is no element, and each of `!= 0`, `> 0` and `>= 1` that there is one.
//! The two statements must follow each other and nothing else may read the
//! length, so the value is looked at where it was before.
//!
//! Only strings, lists and sets: the Rust types they become have `is_empty()`.
//!
//! Runs last: [`super::IntegerRange`] and [`super::InBoundsReads`] learn from
//! the length and its comparison.

use smelt_hir::{BinOp, Type, TypeInterner};

use super::Pass;
use super::captured_operands::{FieldTypes, place_ty, plain_fields};
use crate::{BasicBlock, Body, Constant, LocalId, Mir, Operand, Rvalue, Statement};

/// See the module docs.
#[derive(Debug, Default)]
pub struct EmptyTests;

impl Pass for EmptyTests {
    fn run(&self, mir: &mut Mir) -> bool {
        let fields = plain_fields(mir);
        let sites: Vec<Vec<Site>> = mir
            .bodies()
            .map(|body| tests_in(&mir.types, &fields, body.view()))
            .collect();
        let changed = sites.iter().any(|sites| !sites.is_empty());
        for (body, sites) in mir.bodies_mut().zip(sites) {
            rewrite(body.blocks, sites);
        }
        changed
    }
}

/// A length and its test: the block, the position of the length, and the
/// statement that replaces both.
type Site = (usize, usize, Statement);

/// The tests of one body, in order.
fn tests_in(types: &TypeInterner, fields: &FieldTypes, body: Body<'_>) -> Vec<Site> {
    let single_use = body.single_use_temps();
    let of_ty = |operand: &Operand| match operand {
        Operand::Copy(place) | Operand::Move(place) => place_ty(types, fields, body.locals, place),
        Operand::Const(_) => None,
    };
    let counted = |operand: &Operand| {
        matches!(
            of_ty(operand).and_then(|ty| types.get(ty)),
            Some(Type::String | Type::PyStr | Type::List(_) | Type::Set(_))
        )
    };
    let is_bool = |local: LocalId| {
        body.local_decl(local).and_then(|decl| types.get(decl.ty)) == Some(&Type::Bool)
    };
    let mut sites = Vec::new();
    for (index, block) in body.blocks.iter().enumerate() {
        for (position, pair) in block.statements.windows(2).enumerate() {
            let [
                Statement::Assign {
                    dest: length,
                    value: Rvalue::Len { operand },
                },
                Statement::Assign {
                    dest,
                    value: Rvalue::Binary { op, lhs, rhs },
                },
            ] = pair
            else {
                continue;
            };
            if single_use.contains(length)
                && is_bool(*dest)
                && counted(operand)
                && let Some(negated) = tests_empty(*length, *op, lhs, rhs)
            {
                let value = Rvalue::IsEmpty {
                    operand: operand.clone(),
                    negated,
                };
                sites.push((index, position, Statement::Assign { dest: *dest, value }));
            }
        }
    }
    sites
}

/// What comparing `length` says about emptiness: `Some(false)` when it holds
/// for an empty value only, `Some(true)` when for any other, `None` when it is
/// not such a comparison.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a whitelist: any other comparison is not a test for emptiness"
)]
fn tests_empty(length: LocalId, op: BinOp, lhs: &Operand, rhs: &Operand) -> Option<bool> {
    let (op, bound) = if lhs.local() == Some(length) {
        (op, small(rhs)?)
    } else if rhs.local() == Some(length) {
        (mirrored(op), small(lhs)?)
    } else {
        return None;
    };
    match (op, bound) {
        (BinOp::Eq | BinOp::StrictEq | BinOp::JsStrictEq | BinOp::JsLooseEq | BinOp::Lte, 0)
        | (BinOp::Lt, 1) => Some(false),
        (
            BinOp::NotEq
            | BinOp::StrictNotEq
            | BinOp::JsStrictNotEq
            | BinOp::JsLooseNotEq
            | BinOp::Gt,
            0,
        )
        | (BinOp::Gte, 1) => Some(true),
        _ => None,
    }
}

/// The comparison with its sides exchanged.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "only an ordering depends on the side its operands are on"
)]
const fn mirrored(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Lte => BinOp::Gte,
        BinOp::Gt => BinOp::Lt,
        BinOp::Gte => BinOp::Lte,
        other => other,
    }
}

/// The constant zero or one an operand is, as an integer or a `number`.
fn small(operand: &Operand) -> Option<u8> {
    match operand {
        Operand::Const(Constant::Int(0)) => Some(0),
        Operand::Const(Constant::Int(1)) => Some(1),
        Operand::Const(Constant::Float(value)) if *value == 0.0_f64 => Some(0),
        Operand::Const(Constant::Float(value)) if value.to_bits() == 1.0_f64.to_bits() => Some(1),
        Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => None,
    }
}

/// Put each replacement where its length was and drop the comparison.
fn rewrite(blocks: &mut [BasicBlock], sites: Vec<Site>) {
    // Later statements first, so the positions of the earlier ones hold.
    for (block, position, statement) in sites.into_iter().rev() {
        if let Some(block) = blocks.get_mut(block) {
            block
                .statements
                .splice(position..=position.saturating_add(1), [statement]);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Which comparisons of a length become a test for emptiness.

    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    use crate::{format_compact, lower_hir, opt};

    /// Optimize `function f(<param>): boolean { return <test>; }` and check
    /// that the returned test reads `expected`.
    fn check_test(param: &str, test: &str, expected: &str) -> Result<(), String> {
        let source = format!("export function f({param}): boolean {{ return {test}; }}\n");
        let mut ctx = HirCtx::new();
        to_hir(&source, FileId(0), &mut ctx).map_err(|error| format!("{error:?}"))?;
        let mut mir = lower_hir(&ctx.krate).map_err(|errors| format!("{errors:?}"))?;
        opt::try_optimize(&mut mir).map_err(|error| error.to_string())?;
        let text = format_compact(&mir);
        if text.contains(expected) {
            Ok(())
        } else {
            Err(format!("no `{expected}` for `{param}`: {test}\n{text}"))
        }
    }

    #[test]
    fn length_compared_with_nothing_asks_is_empty() -> Result<(), String> {
        for param in ["v: number[]", "v: string"] {
            for test in ["v.length === 0", "v.length < 1", "0 >= v.length"] {
                check_test(param, test, "is_empty ")?;
            }
            for test in ["v.length !== 0", "v.length > 0", "1 <= v.length"] {
                check_test(param, test, "is_not_empty ")?;
            }
        }
        check_test("v: Set<number>", "v.size === 0", "is_empty ")
    }

    #[test]
    fn other_comparisons_keep_the_length() -> Result<(), String> {
        for test in [
            "v.length === 1",
            "v.length > 1",
            "v.length < 0",
            "v.length <= 1",
            "0 < v.length - 1",
        ] {
            check_test("v: number[]", test, "= len ")?;
        }
        Ok(())
    }

    #[test]
    fn types_that_cannot_be_asked_keep_the_length() -> Result<(), String> {
        check_test("v: Map<string, number>", "v.size === 0", "= len ")?;
        check_test("v: [number, number?]", "v.length > 0", "= len ")
    }
}
