//! What a `TypedDict` is written as: a class with a field for each key and the methods the
//! program's uses ask for.

use super::*;

/// The names of the fields and of the methods of the class `wanted` that `source` declares.
fn members(source: &str, wanted: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let mut ctx = HirCtx::new();
    let _module = lower_module(source, &mut ctx)?;
    let class = ctx
        .krate
        .items
        .iter()
        .find_map(|entry| {
            if let Item::Class(class) = entry {
                Some(class)
            } else {
                None
            }
            .filter(|class| symbol(&ctx, class.name) == Ok(wanted))
        })
        .ok_or_else(|| format!("no class {wanted}"))?;
    let fields = class
        .fields
        .iter()
        .map(|field| symbol(&ctx, field.name).map(str::to_owned));
    let mut methods = Vec::new();
    for method in &class.methods {
        if let Item::Function(function) = item(&ctx, *method)? {
            methods.push(symbol(&ctx, function.name)?.to_owned());
        }
    }
    Ok((fields.collect::<Result<_, _>>()?, methods))
}

/// A key is a field. Only a key that may be missing and may hold `None` has a `bool` beside
/// it, and without a value of no static type there is no place for a key the class does not
/// declare.
#[test]
fn typed_dict_has_a_field_for_each_key() -> TestResult {
    let (fields, methods) = members(
        py!(r#"
from typing import NotRequired, TypedDict

class Row(TypedDict):
    id: int
    name: NotRequired[str]
    note: NotRequired[str | None]

def show(row: Row) -> str:
    return row["name"]
"#),
        "Row",
    )?;
    ensure_eq(
        &fields.join(" "),
        &"id name note has_note smelt_order".to_owned(),
        "fields",
    )?;
    let of_keys = methods.iter().filter(|name| {
        ["get_", "set_", "remove_"]
            .iter()
            .any(|start| name.starts_with(start))
    });
    ensure_eq(
        &of_keys.cloned().collect::<Vec<_>>().join(" "),
        &"get_name".to_owned(),
        "methods of keys",
    )
}

/// A dictionary that a value of no static type can hold may get a key its class does not
/// declare.
#[test]
fn typed_dict_held_as_any_keeps_other_keys() -> TestResult {
    let (fields, _) = members(
        py!(r"
from typing import Any, TypedDict

class Row(TypedDict):
    id: int

def widen(row: Row) -> Any:
    return row
"),
        "Row",
    )?;
    ensure_eq(
        &fields.join(" "),
        &"id smelt_order smelt_rest".to_owned(),
        "fields",
    )
}

/// `**options: Unpack[Row]` is the dictionary itself, not one with a `Row` for each value.
#[test]
fn unpacked_typed_dict_is_the_type_of_the_keywords() -> TestResult {
    let mut ctx = HirCtx::new();
    let _module = lower_module(
        py!(r"
from typing import TypedDict, Unpack

class Row(TypedDict):
    id: int

def show(**options: Unpack[Row]) -> int:
    return options['id']

show(id=1)
"),
        &mut ctx,
    )?;
    ensure_signature(&ctx, "show", "show(options: Row) -> PyInt")
}
