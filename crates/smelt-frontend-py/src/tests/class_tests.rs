//! Class, method, dataclass, enum and type-declaration lowering tests, plus set,
//! tuple, dict-membership and string-split method lowering.
use super::*;

#[test]
fn class_single_inheritance_fields_and_methods_lower() -> TestResult {
    let source = py!(r"
class Base:
    x: int
    def value(self) -> int:
        return self.x

class Child(Base):
    y: int
    def total(self) -> int:
        return self.value() + self.y
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_class_shape(&ctx, "Base", "Base { x: Optional<PyInt> }")?;
    ensure_class_shape(&ctx, "Child", "Child: Base { y: Optional<PyInt> }")?;
    ensure_signature(&ctx, "total", "total(self: Child) -> PyInt")?;
    Ok(())
}

#[test]
fn abstract_base_class_method_implementation_lowers() -> TestResult {
    let source = py!(r"
from abc import ABC, abstractmethod

class Base(ABC):
    @abstractmethod
    def value(self) -> int:
        pass

class Child(Base):
    def value(self) -> int:
        return 1
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_abstract_methods(&ctx, "Base", &["value"])?;
    ensure_abstract_methods(&ctx, "Child", &[])?;
    Ok(())
}

#[test]
fn generic_marker_base_lowers_class_type_params() -> TestResult {
    let source = py!(r#"
import typing

T = typing.TypeVar("T")

class Box(typing.Generic[T]):
    value: T
    def __init__(self, value: T) -> None:
        self.value = value
"#);
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_class_shape(&ctx, "Box", "Box<T> { value: T }")?;
    Ok(())
}

#[test]
fn set_mutation_methods_lower() -> TestResult {
    let source = py!(r"
values: set[int] = {1, 2}
values.add(3)
values.discard(2)
values.remove(1)
copy: set[int] = values.copy()
values.clear()
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::SetAdd { .. })),
        "expected set.add lowering",
    )?;
    for expected in [SetRemoveOp::Discard, SetRemoveOp::Remove] {
        ensure(
            code.exprs()
                .any(|expr| matches!(expr.kind, ExprKind::SetRemove { op, .. } if op == expected)),
            "expected set remove/discard lowering",
        )?;
    }
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::SetCopy { .. })),
        "expected set.copy lowering",
    )?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::SetClear { .. })),
        "expected set.clear lowering",
    )
}

#[test]
fn set_algebra_methods_lower() -> TestResult {
    let source = py!(r"
left: set[int] = {1, 2}
right: set[int] = {2, 3}
merged: set[int] = left.union(right)
common: set[int] = left.intersection(right)
only_left: set[int] = left.difference(right)
exclusive: set[int] = left.symmetric_difference(right)
separate: bool = left.isdisjoint(right)
subset: bool = left.issubset(right)
superset: bool = left.issuperset(right)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    for expected in [
        SetBinaryOp::Union,
        SetBinaryOp::Intersection,
        SetBinaryOp::Difference,
        SetBinaryOp::SymmetricDifference,
    ] {
        ensure(
            code.exprs()
                .any(|expr| matches!(expr.kind, ExprKind::SetBinary { op, .. } if op == expected)),
            "expected set algebra lowering",
        )?;
    }
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::SetDisjoint { .. })),
        "expected set.isdisjoint() predicate lowering",
    )?;
    for expected in [SetRelationOp::IsSubset, SetRelationOp::IsSuperset] {
        ensure(
            code.exprs().any(
                |expr| matches!(expr.kind, ExprKind::SetRelation { op, .. } if op == expected),
            ),
            "expected set relation predicate lowering",
        )?;
    }
    Ok(())
}

#[test]
fn tuple_contains_comparison_lowers() -> TestResult {
    let source = py!(r"
values: tuple[int, int] = (1, 2)
has: bool = 2 in values
missing: bool = 4 not in values
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure_eq(
        &code
            .exprs()
            .filter(|expr| matches!(expr.kind, ExprKind::TupleContains { .. }))
            .count(),
        &2,
        "tuple contains count",
    )?;
    Ok(())
}

#[test]
fn tuple_index_and_slice_lower() -> TestResult {
    let source = py!(r#"
pair: tuple[str, int] = ("Ada", 1)
name: str = pair[0]
rank: int = pair[-1]
tail: tuple[int] = pair[1:]
empty: tuple[()] = pair[:0]
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure(
        code.exprs()
            .filter(|expr| matches!(expr.kind, ExprKind::TupleIndex { .. }))
            .count()
            >= 2,
        "expected tuple index lowering",
    )?;
    ensure(
        code.exprs()
            .filter(|expr| matches!(expr.kind, ExprKind::TupleSlice { .. }))
            .count()
            >= 2,
        "expected tuple slice lowering",
    )
}

/// Corrected expectation. Old: an index that is only known when it runs was
/// refused. New: the item is the union of the tuple's types. Evidence: Python
/// parity fixture `type_var_tuple_functions`.
#[test]
fn dynamic_tuple_index_reads_the_union_of_its_items() -> TestResult {
    let mut ctx = HirCtx::new();
    let module_id = lower_module(
        py!(r#"
pair: tuple[str, int] = ("Ada", 1)
i: int = 0
value: str | int = pair[i]
"#),
        &mut ctx,
    )?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .any(|expr| matches!(ctx.krate.types.get(expr.ty), Some(Type::Union(arms)) if arms.len() == 2)),
        "the item read at `i` is a `str` or an `int`",
    )
}

#[test]
fn dict_key_contains_comparison_lowers() -> TestResult {
    let source = py!(r#"
values: dict[str, int] = {"a": 1}
has: bool = "a" in values
missing: bool = "b" not in values
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    ensure_eq(
        &code
            .exprs()
            .filter(|expr| matches!(expr.kind, ExprKind::DictContainsKey { .. }))
            .count(),
        &2,
        "dict key contains count",
    )?;
    Ok(())
}

#[test]
fn string_split_method_lowers() -> TestResult {
    let source = py!(r#"
word: str = "a,b,c"
parts: list[str] = word.split(",")
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;

    // `str.split(sep)` follows CPython's rules (`""` is a `ValueError`)
    // through the `py_str` runtime, like every other `split` form.
    ensure(
        code.exprs().any(|expr| {
            matches!(
                expr.kind,
                ExprKind::PyStrCall {
                    op: smelt_hir::PyStrOp::Split,
                    ..
                }
            )
        }),
        "expected string split lowering",
    )?;
    Ok(())
}

#[test]
fn tuple_destructuring_assignment_lowers_to_pattern() -> TestResult {
    // One of the module's own is two assignments (`paired_assignments.rs`).
    let source = py!(r#"
def pair() -> int:
    left, right = (1, "two")
    return left
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let first = module(&ctx, module_id)?.items.first().copied();
    let Item::Function(pair) = item(&ctx, first.ok_or("expected an item")?)? else {
        return Err("expected the function".to_owned());
    };
    let body = body(&ctx, pair.body.ok_or_else(|| "expected a body".to_owned())?)?;

    let stmt = body
        .stmts
        .first()
        .ok_or_else(|| "expected destructuring let statement".to_owned())?;
    let Stmt::Let { pat, ty, value } = stmt else {
        return Err("expected destructuring let".to_owned());
    };
    ensure(value.is_some(), "expected initializer value")?;
    ensure(
        matches!(pattern(body, *pat)?, Pattern::Tuple(_)),
        "expected tuple pattern",
    )?;
    ensure(
        matches!(ctx.krate.types.get(*ty), Some(Type::Tuple(items)) if items.len() == 2),
        "expected tuple type of length 2",
    )?;
    Ok(())
}

#[test]
fn for_tuple_destructuring_target_lowers_to_pattern() -> TestResult {
    let source = py!(r#"
pairs: list[tuple[int, str]] = [(1, "one")]
for key, label in pairs:
    print(label)
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let body_id = module
        .body
        .ok_or_else(|| "expected module body".to_owned())?;
    let body = body(&ctx, body_id)?;

    let for_pattern_id = body.stmts.iter().find_map(|stmt| {
        if let Stmt::For { pat, .. } = stmt {
            Some(*pat)
        } else {
            None
        }
    });
    let pattern_id = for_pattern_id.ok_or_else(|| "expected for statement".to_owned())?;
    ensure(
        matches!(pattern(body, pattern_id)?, Pattern::Tuple(_)),
        "expected tuple pattern",
    )?;
    Ok(())
}

#[test]
fn plain_class_lowers() -> TestResult {
    let source = py!(r"
class Point:
    x: int
    y: int
    def __init__(self, x: int, y: int) -> None:
        self.x = x
        self.y = y
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .last()
        .copied()
        .ok_or_else(|| "expected class item".to_owned())?;
    if let Item::Class(c) = item(&ctx, class_item_id)? {
        ensure_eq(&symbol(&ctx, c.name)?, &"Point", "class name")?;
        ensure_eq(&c.fields.len(), &2, "field count")?;
        ensure(
            matches!(c.kind, smelt_hir::ClassKind::Plain),
            "expected plain class",
        )?;
        ensure(c.constructor.is_some(), "expected constructor")?;
    } else {
        return Err("expected Class item".to_owned());
    }
    Ok(())
}

#[test]
fn dataclass_lowers() -> TestResult {
    let source = py!(r"
from dataclasses import dataclass

@dataclass
class Point:
    x: int
    y: int
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .last()
        .copied()
        .ok_or_else(|| "expected class item".to_owned())?;
    if let Item::Class(c) = item(&ctx, class_item_id)? {
        ensure(
            matches!(
                c.kind,
                smelt_hir::ClassKind::DataclassLike { frozen: false, .. }
            ),
            "expected dataclass-like class",
        )?;
        ensure(c.constructor.is_some(), "should have synthesized __init__")?;
    } else {
        return Err("expected Class item".to_owned());
    }
    Ok(())
}

// Decorators resolve through the module's imports, so the source imports
// `dataclass`: a valid `@dataclass(frozen=True)` lowers as a frozen dataclass.
#[test]
fn frozen_dataclass_lowers() -> TestResult {
    let source = py!(r"
from dataclasses import dataclass

@dataclass(frozen=True)
class Immutable:
    value: int
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .last()
        .copied()
        .ok_or_else(|| "expected class item".to_owned())?;
    if let Item::Class(c) = item(&ctx, class_item_id)? {
        ensure(
            matches!(
                c.kind,
                smelt_hir::ClassKind::DataclassLike { frozen: true, .. }
            ),
            "expected frozen dataclass-like class",
        )?;
    } else {
        return Err("expected Class item".to_owned());
    }
    Ok(())
}

#[test]
fn optional_dataclass_field_lowers_as_optional() -> TestResult {
    // A dataclass field annotated `Optional[int]` (or `int | None`) must record
    // `optional: true` and intern its type as `Type::Optional`, while a plain
    // required field stays non-optional. This mirrors how TypeScript class fields
    // carry the `?` spelling and lets Rust codegen emit `Option<T>` for the
    // optional slot only.
    let source = py!(r"
from dataclasses import dataclass
from typing import Optional

@dataclass
class Point:
    x: int
    y: Optional[int] = None
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .last()
        .copied()
        .ok_or_else(|| "expected class item".to_owned())?;
    if let Item::Class(c) = item(&ctx, class_item_id)? {
        ensure_eq(&c.fields.len(), &2, "field count")?;
        let x = c
            .fields
            .iter()
            .find(|field| symbol(&ctx, field.name) == Ok("x"))
            .ok_or_else(|| "missing field x".to_owned())?;
        let y = c
            .fields
            .iter()
            .find(|field| symbol(&ctx, field.name) == Ok("y"))
            .ok_or_else(|| "missing field y".to_owned())?;
        ensure(!x.optional, "required field x must stay non-optional")?;
        ensure(
            !matches!(ctx.krate.types.get(x.ty), Some(Type::Optional(..))),
            "required field x must not be Type::Optional",
        )?;
        ensure(y.optional, "field y must be marked optional")?;
        ensure(
            matches!(ctx.krate.types.get(y.ty), Some(Type::Optional(..))),
            "field y must intern as Type::Optional",
        )?;
    } else {
        return Err("expected Class item".to_owned());
    }
    Ok(())
}

#[test]
fn pep604_optional_dataclass_field_lowers_as_optional() -> TestResult {
    // The PEP 604 `int | None` spelling must lower the same way as
    // `Optional[int]`: the field is optional and its type is `Type::Optional`.
    let source = py!(r"
from dataclasses import dataclass

@dataclass
class Config:
    name: str
    retries: int | None = None
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .last()
        .copied()
        .ok_or_else(|| "expected class item".to_owned())?;
    if let Item::Class(c) = item(&ctx, class_item_id)? {
        let retries = c
            .fields
            .iter()
            .find(|field| symbol(&ctx, field.name) == Ok("retries"))
            .ok_or_else(|| "missing field retries".to_owned())?;
        ensure(retries.optional, "field retries must be marked optional")?;
        ensure(
            matches!(ctx.krate.types.get(retries.ty), Some(Type::Optional(..))),
            "field retries must intern as Type::Optional",
        )?;
    } else {
        return Err("expected Class item".to_owned());
    }
    Ok(())
}

#[test]
fn int_enum_members_lower_as_integer_constants() -> TestResult {
    let source = py!(r#"
from enum import IntEnum

class codes(IntEnum):
    OK = 200
    CREATED = 201, "Created"
    ALSO_OK = codes.OK

ok: int = codes.OK
also_ok: int = codes.ALSO_OK
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::Literal(Literal::Int(200)))),
        "expected IntEnum member lookup to lower to integer literal",
    )?;
    let class = module
        .items
        .iter()
        .find_map(|item_id| match item(&ctx, *item_id).ok()? {
            Item::Class(class) => Some(class),
            _ => None,
        })
        .ok_or("expected codes class")?;
    ensure(
        class.protocols.iter().any(|protocol| {
            matches!(
                protocol,
                ClassProtocol::PyEnum {
                    also: Some(smelt_hir::PyEnumData::Int)
                }
            )
        }),
        "expected the members to be numbers",
    )
}

#[test]
fn classmethod_binds_cls_and_lowers_class_level_call() -> TestResult {
    let source = py!(r#"
class codes:
    @classmethod
    def get_reason_phrase(cls, value: int) -> str:
        return "OK" if value == 200 else ""

reason: str = codes.get_reason_phrase(200)
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let method = module
        .items
        .iter()
        .find_map(|item_id| match item(&ctx, *item_id).ok()? {
            Item::Function(function)
                if symbol(&ctx, function.name).ok()? == "get_reason_phrase" =>
            {
                Some(function)
            }
            _ => None,
        })
        .ok_or("expected classmethod item")?;
    let method_body = body(&ctx, method.body.ok_or("expected method body")?)?;
    ensure(
        method_body
            .locals
            .iter()
            .any(|local| local.name.and_then(|name| symbol(&ctx, name).ok()) == Some("cls")),
        "expected cls local binding",
    )?;
    let code = module_code(&ctx, module)?;
    ensure(
        code.exprs()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. })),
        "expected class-level classmethod call",
    )?;
    Ok(())
}

#[test]
fn int_enum_new_self_reference_lowers() -> TestResult {
    let source = py!(r#"
from enum import IntEnum

class codes(IntEnum):
    def __new__(cls, value: int, phrase: str = "") -> "codes":
        obj = int.__new__(cls, value)
        obj._value_ = value
        obj.phrase = phrase
        return obj

    OK = codes.__new__(200, "OK")
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let codes = module
        .items
        .iter()
        .find_map(|item_id| match item(&ctx, *item_id).ok()? {
            Item::Class(class) if symbol(&ctx, class.name).ok()? == "codes" => Some(class),
            _ => None,
        })
        .ok_or("expected codes class")?;
    ensure_eq(
        &codes.fields.len(),
        &3,
        "the name and the __new__-assigned fields",
    )?;
    ensure(
        codes.fields.iter().any(|field| {
            symbol(&ctx, field.name).ok() == Some("value")
                && matches!(ctx.krate.types.get(field.ty), Some(Type::PyInt))
        }),
        "expected the value to retain the int parameter type",
    )?;
    ensure(
        codes.fields.iter().any(|field| {
            symbol(&ctx, field.name).ok() == Some("phrase")
                && matches!(ctx.krate.types.get(field.ty), Some(Type::PyStr))
        }),
        "expected phrase to retain the string parameter type",
    )?;
    Ok(())
}

/// A `@staticmethod` lowers to a `ClassStaticMethod`-owned function
/// with no `self` binding, and a class-level variable lowers to a static field.
#[test]
fn staticmethod_and_class_var_lower_to_static_members() -> TestResult {
    let source = py!(r"
class MathUtils:
    LIMIT = 7

    @staticmethod
    def square(value: float) -> float:
        return value * value

def area(radius: float) -> float:
    return MathUtils.square(radius) * MathUtils.LIMIT
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class = module
        .items
        .iter()
        .find_map(|item_id| match item(&ctx, *item_id).ok()? {
            Item::Class(class) if symbol(&ctx, class.name).ok()? == "MathUtils" => Some(class),
            _ => None,
        })
        .ok_or("expected MathUtils class")?;

    // The static method is kept in `static_methods` and owns no `self` binding.
    ensure_eq(&class.static_methods.len(), &1, "static method count")?;
    let static_item = class
        .static_methods
        .first()
        .copied()
        .ok_or("missing static method item")?;
    let static_method = item(&ctx, static_item)?;
    let Item::Function(function) = static_method else {
        return Err("static method item is not a function".to_owned());
    };
    ensure(
        matches!(
            function.owner,
            smelt_hir::FunctionOwner::ClassStaticMethod { .. }
        ),
        "expected ClassStaticMethod owner",
    )?;
    let method_body = body(&ctx, function.body.ok_or("expected static method body")?)?;
    ensure(
        !method_body
            .locals
            .iter()
            .any(|local| local.name.and_then(|name| symbol(&ctx, name).ok()) == Some("self")),
        "static method must not bind self",
    )?;

    // The class variable becomes a materialized static field.
    ensure_eq(&class.static_fields.len(), &1, "static field count")?;
    let static_field = class.static_fields.first().ok_or("missing static field")?;
    ensure(
        matches!(static_field.value, Some(Literal::Int(7))),
        "expected concrete static field value",
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Method and non-top-level calls.
// ---------------------------------------------------------------------------

/// Return the body of the named function/method item in `module`.
fn method_body_named<'a>(ctx: &'a HirCtx, module: &Module, name: &str) -> Result<&'a Body, String> {
    let item_id = module
        .items
        .iter()
        .copied()
        .find(|item_id| match item(ctx, *item_id) {
            Ok(Item::Function(function)) => symbol(ctx, function.name).ok() == Some(name),
            _ => false,
        })
        .ok_or_else(|| format!("missing method '{name}'"))?;
    let Item::Function(function) = item(ctx, item_id)? else {
        return Err(format!("item '{name}' is not a function"));
    };
    body(ctx, function.body.ok_or("expected method body")?)
}

/// An instance method may call a sibling method declared *later* in the class
/// body: method items are pre-registered before any body is lowered, so the
/// forward reference resolves and lowers to a receiver method call.
#[test]
fn instance_method_forward_reference_lowers() -> TestResult {
    let source = py!(r"
class Counter:
    value: int
    def __init__(self, value: int) -> None:
        self.value = value
    def total(self) -> int:
        return self.doubled()
    def doubled(self) -> int:
        return self.value * 2
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let total = method_body_named(&ctx, module, "total")?;
    ensure(
        total
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Method { .. })),
        "expected self.doubled() to lower as a receiver method call",
    )?;
    Ok(())
}

/// Inside a `@classmethod`, `cls(args)` constructs the owning class and
/// `cls.helper()` dispatches to a sibling classmethod/staticmethod as a
/// receiver-free associated call.
#[test]
fn classmethod_cls_construction_and_dispatch_lower() -> TestResult {
    let source = py!(r#"
class Counter:
    value: int
    def __init__(self, value: int) -> None:
        self.value = value
    @classmethod
    def make(cls, start: int) -> "Counter":
        base = cls(start)
        return cls(base.value + cls.origin())
    @staticmethod
    def origin() -> int:
        return 0
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let make = method_body_named(&ctx, module, "make")?;
    // `cls(...)` lowers to class construction, not a receiver method call.
    ensure(
        make.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::New { .. })),
        "expected cls(args) to lower as class construction",
    )?;
    // `cls.origin()` (staticmethod) lowers to a receiver-free associated call.
    ensure(
        make.exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. })),
        "expected cls.origin() to lower as an associated call",
    )?;
    // No `cls.origin()` receiver method call was emitted for the associated call.
    // The classmethod itself dispatches receiver-free, so its owner is static.
    let Item::Function(make_fn) = item(
        &ctx,
        module
            .items
            .iter()
            .copied()
            .find(|item_id| {
                matches!(
                    item(&ctx, *item_id),
                    Ok(Item::Function(function)) if symbol(&ctx, function.name).ok() == Some("make")
                )
            })
            .ok_or("missing make item")?,
    )?
    else {
        return Err("make is not a function".to_owned());
    };
    ensure(
        matches!(
            make_fn.owner,
            smelt_hir::FunctionOwner::ClassStaticMethod { .. }
        ),
        "expected @classmethod to lower with a receiver-free (static) owner",
    )?;
    Ok(())
}

/// A `@classmethod` called qualified (`Class.make(..)`) lowers to a
/// receiver-free associated call, and a subsequent instance method on its
/// result chains correctly.
#[test]
fn classmethod_qualified_call_and_chain_lower() -> TestResult {
    let source = py!(r#"
class Counter:
    value: int
    def __init__(self, value: int) -> None:
        self.value = value
    def total(self) -> int:
        return self.value
    @classmethod
    def make(cls, start: int) -> "Counter":
        return cls(start)

def via_factory(start: int) -> int:
    return Counter.make(start).total()
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let factory = method_body_named(&ctx, module, "via_factory")?;
    // `Counter.make(start)` is an associated call; `.total()` is a method call.
    ensure(
        factory
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Call { .. })),
        "expected Counter.make(..) associated call",
    )?;
    ensure(
        factory
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::Method { .. })),
        "expected chained .total() receiver method call",
    )?;
    Ok(())
}

/// A `@staticmethod` may call a sibling declared later via `Class.helper()`.
#[test]
fn staticmethod_forward_reference_lowers() -> TestResult {
    let source = py!(r"
class Ops:
    @staticmethod
    def start() -> int:
        return Ops.base() + 1
    @staticmethod
    def base() -> int:
        return 10
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_signature(&ctx, "start", "start() -> PyInt")?;
    ensure_signature(&ctx, "base", "base() -> PyInt")?;
    ensure_owner_is_static(&ctx, "start")?;
    ensure_owner_is_static(&ctx, "base")?;
    Ok(())
}

/// A method call to a name the receiver class does not declare is rejected as
/// an unknown class member before call lowering can fabricate a receiver type.
#[test]
fn unknown_instance_method_rejects() -> TestResult {
    let source = py!(r"
class C:
    def m(self) -> int:
        return 1

def f(c: C) -> int:
    return c.nope()
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    let error = first_error(&errors)?;
    ensure(
        error.message.contains("unknown class field `nope`"),
        "expected the unknown-member diagnostic for an unknown method",
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Instance fields declared by assignment in `__init__`.
// ---------------------------------------------------------------------------

/// A field assigned from an `__init__` parameter is declared with that
/// parameter's type, so a method call through the field dispatches statically.
///
/// Without the implicit declaration the class lowers with no fields at all, so
/// `self.inner.a()` cannot recover `A` as the receiver type.
#[test]
fn constructor_assigned_field_supports_method_dispatch() -> TestResult {
    let source = py!(r"
class A:
    def a(self) -> int:
        return 1

class B:
    def __init__(self, inner: A) -> None:
        self.inner = inner
    def b(self) -> int:
        return self.inner.a()
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_class_shape(&ctx, "B", "B { inner: A }")?;
    ensure_eq(
        &method_receiver_types(&ctx, "b")?,
        &vec!["A".to_owned()],
        "receivers of `b`",
    )?;
    Ok(())
}

/// Reading an undeclared attribute is rejected even when the class is empty.
///
/// An unknown attribute has no type to report, and giving it the receiver's
/// own class would accept invalid Python and fabricate later method dispatch.
#[test]
fn fieldless_class_does_not_fabricate_unknown_field_types() -> TestResult {
    let source = py!(r"
class Empty:
    def missing(self) -> int:
        return self.not_declared
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    ensure(
        first_error(&errors)?
            .message
            .contains("unknown class field `not_declared`"),
        "expected an undeclared field diagnostic",
    )?;
    Ok(())
}

/// `left + right` of two instances is the call `left.__add__(right)`, of the type
/// the method declares.
#[test]
fn operator_of_instances_calls_its_method() -> TestResult {
    let source = py!(r#"
class Vector:
    def __init__(self, x: int) -> None:
        self.x = x
    def __add__(self, other: "Vector") -> "Vector":
        return Vector(self.x + other.x)

def combine(left: Vector, right: Vector) -> Vector:
    return left + right
"#);
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let combine = function_named(&ctx, "combine")?;
    let lowered = body(&ctx, combine.body.ok_or("combine has a body")?)?;
    let asks_method = lowered.exprs.iter().any(|expr| match &expr.kind {
        ExprKind::Method { method, .. } => {
            ctx.krate.symbols.get(*method) == Some("__add__") && expr.ty == combine.return_ty
        }
        _ => false,
    });
    let is_plain = lowered
        .exprs
        .iter()
        .any(|expr| matches!(expr.kind, ExprKind::BinOp { .. }));
    ensure(
        asks_method && !is_plain,
        "expected the typed call of `__add__` in place of the operator",
    )
}

/// The implicitly declared field carries the parameter's real type, not the
/// enclosing class's. Passing it to a function typed for the field's class must
/// type-check.
#[test]
fn constructor_assigned_field_has_the_parameter_type() -> TestResult {
    let source = py!(r"
class A:
    def a(self) -> int:
        return 1

def take(x: A) -> int:
    return x.a()

class B:
    def __init__(self, inner: A) -> None:
        self.inner = inner
    def b(self) -> int:
        return take(self.inner)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .iter()
        .rev()
        .find(|&&item_id| matches!(item(&ctx, item_id), Ok(Item::Class(_))))
        .copied()
        .ok_or("expected a class item")?;
    let Item::Class(class) = item(&ctx, class_item_id)? else {
        return Err("expected Class item".to_owned());
    };
    ensure_eq(&class.fields.len(), &1, "implicit field count")?;
    ensure_eq(
        &symbol(&ctx, class.fields[0].name)?,
        &"inner",
        "implicit field name",
    )?;
    Ok(())
}

/// An explicit class-level annotation still wins: the field is declared once,
/// with the annotated type, and the `__init__` assignment does not duplicate it.
#[test]
fn class_level_annotation_wins_over_constructor_assignment() -> TestResult {
    let source = py!(r"
class Point:
    x: int
    def __init__(self, x: int) -> None:
        self.x = x
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .iter()
        .rev()
        .find(|&&item_id| matches!(item(&ctx, item_id), Ok(Item::Class(_))))
        .copied()
        .ok_or("expected a class item")?;
    let Item::Class(class) = item(&ctx, class_item_id)? else {
        return Err("expected Class item".to_owned());
    };
    ensure_eq(&class.fields.len(), &1, "field count (no duplicate)")?;
    Ok(())
}

/// `self.<name>: T = <value>` inside `__init__` declares the field from its own
/// annotation, even when the value is not a plain parameter reference.
#[test]
fn annotated_constructor_assignment_declares_field() -> TestResult {
    let source = py!(r"
class A:
    def a(self) -> int:
        return 1

class B:
    def __init__(self) -> None:
        self.inner: A = A()
    def b(self) -> int:
        return self.inner.a()
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_class_shape(&ctx, "B", "B { inner: A }")?;
    ensure_eq(
        &method_receiver_types(&ctx, "b")?,
        &vec!["A".to_owned()],
        "receivers of `b`",
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// `super().__init__(...)` in a derived constructor.
// ---------------------------------------------------------------------------

/// A derived `__init__` may run its base's initialization via `super()`.
///
/// Rust has no class inheritance, so the call has no callee to defer to: it
/// lowers to constructing the base and copying its (flattened) slots onto
/// `self`, matching the TypeScript frontend's `super(...)` lowering.
#[test]
fn super_init_call_lowers_in_a_derived_constructor() -> TestResult {
    let source = py!(r"
class A:
    def __init__(self, x: int) -> None:
        self.x = x

class B(A):
    def __init__(self, x: int, y: int) -> None:
        super().__init__(x)
        self.y = y
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let has_base_construction = ctx.krate.bodies.iter().any(|candidate| {
        candidate
            .exprs
            .iter()
            .any(|expr| matches!(expr.kind, ExprKind::New { .. }))
    });
    ensure(
        has_base_construction,
        "expected super().__init__() to construct the base class",
    )?;
    let _ = module;
    Ok(())
}

/// `super()` outside a class that declares a base is rejected with a specific
/// message rather than the generic unsupported-call diagnostic.
#[test]
fn super_init_without_a_base_class_is_rejected() -> TestResult {
    let source = py!(r"
class A:
    def __init__(self, x: int) -> None:
        super().__init__()
        self.x = x
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    ensure(
        first_error(&errors)?.message.contains("base class"),
        "expected a specific diagnostic when the class declares no base",
    )?;
    Ok(())
}

/// `super().<method>()` targets the enclosing class's definer alias.
///
/// Corrected expectation: the call used to target one alias per class,
/// `__smelt$super$greet`, the base's `greet`. That alias is resolved on the
/// class that RUNS the body, so the body of a `B.greet` inherited by a
/// `C(B)` called `B.greet` itself again and recursed forever (`CPython` calls
/// `A.greet`: the definition after `B` in `C`'s MRO). The call now names the
/// definer, `__smelt$super$B$greet`, which every class running `B`'s bodies
/// defines as the definition following `B` (`reserve_super_call_aliases`);
/// the requirement, that the call reach the next definition of `greet` in the
/// MRO with its concrete signature, is unchanged, and `super_chains` checks it
/// at run time.
#[test]
fn super_method_call_lowers_to_a_base_alias() -> TestResult {
    let source = py!(r"
class A:
    def greet(self) -> int:
        return 1

class B(A):
    def greet(self) -> int:
        return super().greet() + 1
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure(
        ctx.krate.bodies.iter().any(|candidate| {
            candidate.exprs.iter().any(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::Method { method, .. }
                        if symbol(&ctx, method).ok() == Some("__smelt$super$B$greet")
                )
            })
        }),
        "expected super().greet() to target B's definer alias",
    )?;
    Ok(())
}

/// A subclass without an explicit `__init__` inherits its base constructor.
///
/// The synthesized derived constructor must keep the base parameter list;
/// replacing it with the ordinary zero-argument default makes the valid
/// `Child(7)` call lower to a non-existent `Child::new(7)` overload.
#[test]
fn subclass_without_init_inherits_base_constructor_signature() -> TestResult {
    let source = py!(r"
class Base:
    def __init__(self, value: int) -> None:
        self.value = value

class Child(Base):
    pass

def make() -> Child:
    return Child(7)
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let child = module
        .items
        .iter()
        .find_map(|&item_id| match item(&ctx, item_id) {
            Ok(Item::Class(class)) if symbol(&ctx, class.name).ok() == Some("Child") => Some(class),
            _ => None,
        })
        .ok_or("expected Child class")?;
    let constructor = child.constructor.ok_or("expected Child constructor")?;
    let Item::Function(function) = item(&ctx, constructor)? else {
        return Err("expected Child constructor function".to_owned());
    };
    ensure_eq(
        &function.params.len(),
        &1,
        "inherited constructor parameter count",
    )?;
    ensure_eq(
        &symbol(&ctx, function.params[0].name)?,
        &"value",
        "inherited constructor parameter name",
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Type-parameter declarations and `@property` getters.
// ---------------------------------------------------------------------------

/// `T = TypeVar("T")` is a type-system declaration, not a runtime call.
///
/// Python *requires* the statement — `Generic[T]` will not compile without it —
/// so rejecting it made the only correct spelling of a generic class an error.
#[test]
fn typevar_declaration_lowers_with_a_generic_class() -> TestResult {
    let source = py!(r#"
from typing import Generic, TypeVar

T = TypeVar("T")

class Box(Generic[T]):
    value: T
    def __init__(self, value: T) -> None:
        self.value = value
"#);
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_class_shape(&ctx, "Box", "Box<T> { value: T }")?;
    Ok(())
}

/// `ParamSpec` and `TypeVarTuple`, and the `typing.`-qualified spelling, are
/// the same kind of declaration and are skipped the same way.
#[test]
fn param_spec_and_qualified_type_param_declarations_lower() -> TestResult {
    let source = py!(r#"
import typing
from typing import ParamSpec, TypeVar, TypeVarTuple

P = ParamSpec("P")
Ts = TypeVarTuple("Ts")
U = typing.TypeVar("U")
V = TypeVar("V", bound=int)

def identity(value: V) -> V:
    return value
"#);
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure_signature(&ctx, "identity", "identity<V>(value: V) -> V")?;
    for name in ["P", "Ts", "U", "V"] {
        ensure(
            !has_module_binding(&ctx, name),
            format!("{name} is a type-level declaration, not a value"),
        )?;
    }
    Ok(())
}

/// A `@property` getter lowers as an instance method and registers a read-only
/// descriptor, so the property is readable through field syntax.
#[test]
fn property_getter_lowers_as_a_readable_descriptor() -> TestResult {
    let source = py!(r"
class Ok:
    def __init__(self, value: int) -> None:
        self._value = value

    @property
    def ok_value(self) -> int:
        return self._value

def read(o: Ok) -> int:
    return o.ok_value
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .iter()
        .find(|&&item_id| matches!(item(&ctx, item_id), Ok(Item::Class(_))))
        .copied()
        .ok_or("expected a class item")?;
    let Item::Class(class) = item(&ctx, class_item_id)? else {
        return Err("expected Class item".to_owned());
    };
    ensure_eq(&class.descriptors.len(), &1, "property descriptor count")?;
    ensure_eq(
        &symbol(&ctx, class.descriptors[0].name)?,
        &"ok_value",
        "descriptor name",
    )?;
    ensure(
        class.descriptors[0].getter.is_some(),
        "the descriptor must carry the source getter",
    )?;
    ensure(
        class.descriptors[0].write_ty.is_none() && !class.descriptors[0].data_descriptor,
        "a bare @property is read-only",
    )?;
    Ok(())
}

/// `__slots__` and `__match_args__` are `CPython` metadata, not class variables.
///
/// Both are tuples, so the class-variable rule (a single name bound to a
/// literal) rejected them and blocked any class that declares its layout the
/// idiomatic way.
#[test]
fn class_metadata_assignments_are_skipped() -> TestResult {
    let source = py!(r#"
class Ok:
    __match_args__ = ("ok_value",)
    __slots__ = ("_value",)

    def __init__(self, value: int) -> None:
        self._value = value

    @property
    def ok_value(self) -> int:
        return self._value
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let class_item_id = module
        .items
        .iter()
        .find(|&&item_id| matches!(item(&ctx, item_id), Ok(Item::Class(_))))
        .copied()
        .ok_or("expected a class item")?;
    let Item::Class(class) = item(&ctx, class_item_id)? else {
        return Err("expected Class item".to_owned());
    };
    ensure(
        class.static_fields.is_empty(),
        "class metadata must not materialize as static fields",
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Type aliases and union-receiver method dispatch.
// ---------------------------------------------------------------------------

/// All three type-alias spellings resolve to the type they name.
#[test]
fn type_alias_spellings_resolve() -> TestResult {
    for source in [
        // PEP 613: the explicit `TypeAlias` annotation.
        py!(r"
from typing import TypeAlias, Union

class Ok:
    def is_ok(self) -> bool:
        return True

class Err:
    def is_ok(self) -> bool:
        return False

Result: TypeAlias = Union[Ok, Err]

def check(r: Result) -> bool:
    return r.is_ok()
"),
        // Pre-3.12 idiom: a bare assignment of a type expression.
        py!(r"
class Ok:
    def is_ok(self) -> bool:
        return True

class Err:
    def is_ok(self) -> bool:
        return False

Result = Ok | Err

def check(r: Result) -> bool:
    return r.is_ok()
"),
        // PEP 695 statement form.
        py!(r"
class Ok:
    def is_ok(self) -> bool:
        return True

class Err:
    def is_ok(self) -> bool:
        return False

type Result = Ok | Err

def check(r: Result) -> bool:
    return r.is_ok()
"),
    ] {
        let mut ctx = HirCtx::new();
        lower_module(source, &mut ctx)?;
        ensure_signature(&ctx, "check", "check(r: Ok | Err) -> Bool")?;
        ensure(
            !has_module_binding(&ctx, "Result"),
            format!("a type alias binds no value: {source}"),
        )?;
    }
    Ok(())
}

/// An ordinary value assignment is not mistaken for a type alias.
///
/// A type alias is *skipped* during module-body lowering, so a false match would
/// silently delete the assignment. The module body must still bind the value.
#[test]
fn value_assignment_is_not_a_type_alias() -> TestResult {
    let source = py!(r"
LIMIT = 10
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    // The binding is a module global holding 10 (see `module_code`), and no
    // type alias is declared for it.
    ensure(
        module.items.iter().any(|item_id| {
            matches!(
                item(&ctx, *item_id),
                Ok(Item::MutableGlobal(global))
                    if symbol(&ctx, global.name).ok() == Some("LIMIT")
                        && matches!(global.init, smelt_hir::MutableGlobalInit::Literal(Literal::Int(10)))
            )
        }) && !module
            .items
            .iter()
            .any(|item_id| matches!(item(&ctx, *item_id), Ok(Item::TypeAlias(_)))),
        "a value assignment must still lower as a binding, not be skipped as an alias",
    )?;
    Ok(())
}

/// A parameterised alias substitutes its arguments positionally, so
/// `Pair[int, str]` really is `(int, str)` and not the declared placeholders.
#[test]
fn parameterised_type_alias_substitutes_arguments() -> TestResult {
    let source = py!(r#"
from typing import Tuple, TypeAlias, TypeVar

A = TypeVar("A")
B = TypeVar("B")

Pair: TypeAlias = Tuple[A, B]

def first(p: Pair[int, str]) -> int:
    return p[0]
"#);
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    let module = module(&ctx, module_id)?;
    let Item::Function(function) = item(
        &ctx,
        *module.items.last().ok_or("expected a function item")?,
    )?
    else {
        return Err("expected Function item".to_owned());
    };
    let param_ty = function
        .params
        .first()
        .map(|param| param.ty)
        .ok_or("expected a parameter")?;
    let Some(Type::Tuple(items)) = ctx.krate.types.get(param_ty) else {
        return Err("expected the alias to lower to a tuple".to_owned());
    };
    ensure_eq(&items.len(), &2, "tuple arity")?;
    ensure(
        matches!(ctx.krate.types.get(items[0]), Some(Type::PyInt))
            && matches!(ctx.krate.types.get(items[1]), Some(Type::PyStr)),
        "alias parameters must be replaced by the supplied arguments",
    )?;
    Ok(())
}

/// A union receiver dispatches when every arm declares the method, and is
/// refused when one does not.
#[test]
fn union_receiver_requires_every_arm_to_declare_the_method() -> TestResult {
    let source = py!(r"
class Ok:
    def is_ok(self) -> bool:
        return True

class Err:
    def other(self) -> bool:
        return False

def check(r: Ok | Err) -> bool:
    return r.is_ok()
");
    let mut ctx = HirCtx::new();
    let errors = lower_errors(source, &mut ctx)?;
    ensure(
        !errors.is_empty(),
        "a union arm missing the method must not dispatch",
    )?;
    Ok(())
}

/// Return the base-class name recorded on the class item named `class_name`.
fn class_base_name(ctx: &HirCtx, module_id: ModuleId, class_name: &str) -> Result<String, String> {
    let module = module(ctx, module_id)?;
    for item_id in &module.items {
        if let Item::Class(class) = item(ctx, *item_id)?
            && symbol(ctx, class.name)? == class_name
        {
            let base = class
                .base
                .ok_or_else(|| format!("expected '{class_name}' to have a base"))?;
            return Ok(symbol(ctx, base)?.to_owned());
        }
    }
    Err(format!("expected class item '{class_name}'"))
}

#[test]
fn dotted_base_class_resolves_through_its_import_binding() -> TestResult {
    // A dotted base denotes what its import binding makes it denote, whatever
    // the spelling: plain `import m`, a submodule import, and an aliased
    // module all record the same base as `from m import Name` would.
    let source = py!(r"
import unittest
import collections.abc
import collections.abc as cabc

class A(unittest.TestCase):
    pass

class B(collections.abc.MutableMapping):
    pass

class C(cabc.Mapping[str, int]):
    pass
");
    let mut ctx = HirCtx::new();
    let module_id = lower_module(source, &mut ctx)?;
    ensure_eq(
        &class_base_name(&ctx, module_id, "A")?.as_str(),
        &"TestCase",
        "A base",
    )?;
    ensure_eq(
        &class_base_name(&ctx, module_id, "B")?.as_str(),
        &"MutableMapping",
        "B base",
    )?;
    ensure_eq(
        &class_base_name(&ctx, module_id, "C")?.as_str(),
        &"Mapping",
        "C base",
    )?;
    Ok(())
}

#[test]
fn dotted_base_class_inherits_methods_from_a_project_module() -> TestResult {
    // `pkg.models.Base` reached through `import pkg.models` is the project
    // class `Base`: the child inherits its methods, so `self.value()` resolves.
    let mut ctx = HirCtx::new();
    lower_path_module(
        py!(r"
class Base:
    def value(self) -> int:
        return 1
"),
        "src/pkg/models.py",
        &mut ctx,
    )?;
    let module_id = lower_path_module(
        py!(r"
import pkg.models

class Child(pkg.models.Base):
    def doubled(self) -> int:
        return self.value() * 2
"),
        "src/pkg/views.py",
        &mut ctx,
    )?;
    ensure_eq(
        &class_base_name(&ctx, module_id, "Child")?.as_str(),
        &"Base",
        "Child base",
    )?;
    Ok(())
}

#[test]
fn dotted_base_class_without_a_single_import_meaning_is_rejected() -> TestResult {
    // The spelling's prefix is not trusted: `factory().Base` is no import
    // chain, and `m.Base` with `m` bound to a different module on each path
    // has no single meaning.
    for source in [
        py!(r"
def factory() -> int:
    return 1

class A(factory().Base):
    pass
"),
        py!(r"
import os
if os.name == 'nt':
    import ntpath as m
else:
    import posixpath as m

class A(m.Base):
    pass
"),
    ] {
        let mut ctx = HirCtx::new();
        let errors = lower_errors(source, &mut ctx)?;
        let error = first_error(&errors)?;
        ensure(
            error
                .message
                .contains("complex base class expression not supported"),
            format!("expected a complex-base rejection, got {error:?}"),
        )?;
    }
    Ok(())
}

/// Find the class item whose symbol is `name` anywhere in the crate.
fn class_item<'a>(ctx: &'a HirCtx, name: &str) -> Result<&'a smelt_hir::Class, String> {
    ctx.krate
        .items
        .iter()
        .find_map(|candidate| match candidate {
            Item::Class(class) if ctx.krate.symbols.get(class.name) == Some(name) => {
                Some(class.as_ref())
            }
            _ => None,
        })
        .ok_or_else(|| format!("expected class item '{name}'"))
}

#[test]
fn nested_class_hoists_to_a_qualified_module_level_type() -> TestResult {
    // `Outer.Inner` is a class object stored on `Outer`. It lowers to its own
    // type named by its qualified name, constructed and annotated through
    // that path; `Other.Inner` is a different class with the same short name.
    let source = py!(r"
class Outer:
    class Inner:
        def __init__(self, count: int) -> None:
            self.count = count

        def bump(self) -> int:
            return self.count + 1

    def __init__(self) -> None:
        self.root: Outer.Inner = Outer.Inner(0)

    def make(self, n: int) -> 'Outer.Inner':
        return Outer.Inner(n)

class Other:
    class Inner:
        def __init__(self, label: str) -> None:
            self.label = label

def run() -> int:
    return Outer().make(2).bump()
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    let inner = class_item(&ctx, "Outer.Inner")?;
    ensure(
        inner.constructor.is_some() && inner.methods.len() == 1,
        "expected Outer.Inner's constructor and bump method on the hoisted type",
    )?;
    ensure(
        inner
            .fields
            .iter()
            .any(|field| symbol(&ctx, field.name) == Ok("count")),
        "expected Outer.Inner.count",
    )?;
    let other = class_item(&ctx, "Other.Inner")?;
    ensure(
        other
            .fields
            .iter()
            .any(|field| symbol(&ctx, field.name) == Ok("label")),
        "expected Other.Inner to stay a separate type",
    )?;
    ensure(
        ctx.krate.items.iter().all(|candidate| {
            !matches!(candidate, Item::Class(class) if ctx.krate.symbols.get(class.name) == Some("Inner"))
        }),
        "a nested class must not lower under its bare name",
    )?;
    let outer = class_item(&ctx, "Outer")?;
    let root = outer
        .fields
        .iter()
        .find(|field| symbol(&ctx, field.name) == Ok("root"))
        .ok_or("expected Outer.root")?;
    let inner_sym = inner.name;
    ensure(
        matches!(ctx.krate.types.get(root.ty), Some(Type::Class { name, .. }) if *name == inner_sym),
        "expected Outer.root: Outer.Inner",
    )?;
    let constructs_inner = ctx.krate.bodies.iter().any(|candidate| {
        candidate
            .exprs
            .iter()
            .any(|expr| matches!(&expr.kind, ExprKind::New { class, .. } if *class == inner_sym))
    });
    ensure(
        constructs_inner,
        "expected `Outer.Inner(..)` to construct the hoisted class",
    )?;
    Ok(())
}

#[test]
fn nested_class_decorators_and_bases_run_in_the_enclosing_body() -> TestResult {
    // The nested statement's decorator resolves like any class decorator, and
    // a nested class may name a sibling nested class as its base.
    let source = py!(r"
from dataclasses import dataclass

class Outer:
    @dataclass
    class Point:
        x: int

    class Base:
        def value(self) -> int:
            return 1

    class Child(Base):
        def doubled(self) -> int:
            return self.value() * 2
");
    let mut ctx = HirCtx::new();
    lower_module(source, &mut ctx)?;
    ensure(
        matches!(
            class_item(&ctx, "Outer.Point")?.kind,
            smelt_hir::ClassKind::DataclassLike { .. }
        ),
        "expected the nested @dataclass to lower as a dataclass",
    )?;
    let base = class_item(&ctx, "Outer.Child")?
        .base
        .ok_or("expected Outer.Child base")?;
    ensure_eq(
        &symbol(&ctx, base)?,
        &"Outer.Base",
        "a sibling nested base keeps its qualified name",
    )?;
    Ok(())
}

/// A protocol, two conforming classes and one that does not conform.
const SHAPES: &str = r"
from typing import Protocol

class Named(Protocol):
    name: str

class Shape(Named, Protocol):
    def area(self) -> int: ...
    def label(self, prefix: str, suffix: str = '') -> str: ...

class Square:
    def __init__(self, side: int) -> None:
        self.side = side
        self.name = 'square'
    def area(self) -> int:
        return self.side * self.side
    def label(self, prefix: str, suffix: str = '') -> str:
        return prefix + self.name + suffix

class Blob:
    def __init__(self) -> None:
        self.name = 'blob'
    def area(self) -> str:
        return 'big'
    def label(self, prefix: str, suffix: str = '') -> str:
        return prefix
";

#[test]
fn protocol_lowers_to_an_interface_with_method_slots_and_parents() -> TestResult {
    let mut ctx = HirCtx::new();
    lower_module(
        &format!("{SHAPES}\ndef ok() -> int:\n    return 1\n"),
        &mut ctx,
    )?;
    let shape = ctx
        .krate
        .items
        .iter()
        .find_map(|item| match item {
            Item::Interface(interface)
                if ctx.krate.symbols.get(interface.name) == Some("Shape") =>
            {
                Some(interface)
            }
            _ => None,
        })
        .ok_or("expected the Shape interface")?;
    let names = |symbols: Vec<Symbol>| -> Result<Vec<String>, String> {
        symbols
            .into_iter()
            .map(|sym| symbol(&ctx, sym).map(ToOwned::to_owned))
            .collect()
    };
    ensure_eq(
        &names(shape.methods.iter().map(|method| method.name).collect())?,
        &vec!["area".to_owned(), "label".to_owned()],
        "methods",
    )?;
    ensure_eq(
        &names(shape.extends.iter().map(|parent| parent.parent).collect())?,
        &vec!["Named".to_owned()],
        "extends",
    )?;
    let label = shape.methods.get(1).ok_or("label")?;
    ensure_eq(&label.required_params, &Some(1), "suffix has a default")?;
    // Each method is also a function-typed slot, like a TypeScript interface.
    ensure(
        shape.fields.iter().any(|field| {
            symbol(&ctx, field.name) == Ok("label")
                && matches!(ctx.krate.types.get(field.ty), Some(Type::Function(_)))
        }),
        "expected the label slot",
    )
}

#[test]
fn conforming_class_is_accepted_where_the_protocol_is_expected() -> TestResult {
    let source = format!(
        "{SHAPES}
def describe(shape: Shape) -> str:
    return shape.label('a ', '!') + shape.name

def run() -> str:
    return describe(Square(2))
"
    );
    let mut ctx = HirCtx::new();
    lower_module(&source, &mut ctx)?;
    // `shape.label(..)` reads the interface slot and calls it.
    let calls_slot = ctx.krate.bodies.iter().any(|candidate| {
        candidate.exprs.iter().any(|expr| match &expr.kind {
            ExprKind::ClosureCall { callee, .. } => candidate
                .exprs
                .get(callee.0 as usize)
                .is_some_and(|callee_expr| matches!(callee_expr.kind, ExprKind::Field { .. })),
            _ => false,
        })
    });
    ensure(
        calls_slot,
        "expected the protocol method call to call the interface slot",
    )
}

#[test]
fn non_conforming_class_is_rejected_where_the_protocol_is_expected() -> TestResult {
    // `Blob.area` returns `str`, not `int`: structurally it is not a `Shape`.
    let source = format!(
        "{SHAPES}
def describe(shape: Shape) -> str:
    return shape.label('a ')

def run() -> str:
    return describe(Blob())
"
    );
    let mut ctx = HirCtx::new();
    let errors = lower_errors(&source, &mut ctx)?;
    ensure(
        errors
            .iter()
            .any(|error| error.message.contains("argument type does not match")),
        format!("expected a conformance rejection, got {errors:?}"),
    )
}

#[test]
fn protocol_members_must_be_stubs_and_parents_protocols() -> TestResult {
    for (source, expected) in [
        (
            "from typing import Protocol\nclass P(Protocol):\n    def f(self) -> int:\n        return 1\n",
            "has a default implementation",
        ),
        (
            "from typing import Protocol\nclass Base:\n    pass\nclass P(Base, Protocol):\n    def f(self) -> int: ...\n",
            "can only extend other protocols",
        ),
    ] {
        let mut ctx = HirCtx::new();
        let errors = lower_errors(source, &mut ctx)?;
        ensure(
            errors.iter().any(|error| error.message.contains(expected)),
            format!("expected '{expected}' for {source}, got {errors:?}"),
        )?;
    }
    Ok(())
}
