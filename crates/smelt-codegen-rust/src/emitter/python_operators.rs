//! The orders, `len` and `abs` of a program class whose instance a type
//! parameter or a slot of no static type holds.
//!
//! ```python
//! class Version:
//!     def __lt__(self, other: "Version") -> bool: ...
//!
//! def oldest[T: Ordered](a: T, b: T) -> T:
//!     return a if a < b else b
//! ```
//!
//! `oldest` stays generic and asks its `T` (`SmeltPyTyped::smelt_order`). The
//! class answers with its own methods, and Python's reflected ones.

use smelt_hir::{Type, TypeId};
use smelt_mir::{Mir, MirClass, MirFunction};

use super::{EmitContext, EmitError, FunctionEmitter};
use crate::bound_traits::method_named;

/// Each order: its Rust name, its method, and the one Python reflects it to.
const ORDERS: [(&str, &str, &str); 4] = [
    ("Lt", "__lt__", "__gt__"),
    ("Lte", "__le__", "__ge__"),
    ("Gt", "__gt__", "__lt__"),
    ("Gte", "__ge__", "__le__"),
];

/// Each measure: its Rust name, its method and the trait's.
const MEASURES: [(&str, &str, &str); 2] = [
    ("Len", "__len__", "smelt_len"),
    ("Abs", "__abs__", "smelt_abs"),
];

/// How the methods of a class answer the operators, as Rust match arms.
#[derive(Debug, Default)]
pub(super) struct ClassOperators {
    /// `smelt_order` of two values of the class.
    typed_orders: Vec<String>,
    /// The order of an instance and a value of no static type.
    dynamic_orders: Vec<String>,
    /// The trait's `smelt_len` and `smelt_abs`.
    typed_measures: Vec<String>,
    /// `len` and `abs` of an instance in a slot of no static type.
    dynamic_measures: Vec<String>,
}

/// `call`, of a method that may raise or not, as a `Result`.
fn as_result(function: &MirFunction, call: &str) -> String {
    if function.can_throw {
        call.to_owned()
    } else {
        format!("Ok({call})")
    }
}

impl ClassOperators {
    /// The operators of `class`.
    pub(super) fn of(
        mir: &Mir,
        context: &EmitContext,
        class: &MirClass,
    ) -> Result<Self, EmitError> {
        let mut found = Self::default();
        let order = |method: &str| {
            method_named(mir, class, method).and_then(|(function, params, ret)| {
                let [param] = params.as_slice() else {
                    return None;
                };
                matches!(mir.types.get(ret), Some(Type::Bool)).then_some((function, *param))
            })
        };
        for (name, own, reflected) in ORDERS {
            if let Some((function, param)) = order(own) {
                let method = rust_name(mir, context, function)?;
                let other = argument(mir, class, param, "other");
                let typed = as_result(function, &format!("self.{method}({other})"));
                found
                    .typed_orders
                    .push(format!("SmeltPyOrder::{name} => {typed}"));
                let read = "SmeltPyTyped::from_py_value(smelt_other)?";
                let dynamic = as_result(function, &format!("smelt_value.{method}({read})"));
                found
                    .dynamic_orders
                    .push(format!("SmeltPyOrder::{name} => Some({dynamic})"));
            } else if let Some((function, param)) = order(reflected) {
                let method = rust_name(mir, context, function)?;
                let operand = argument(mir, class, param, "self");
                let typed = as_result(function, &format!("other.{method}({operand})"));
                found
                    .typed_orders
                    .push(format!("SmeltPyOrder::{name} => {typed}"));
            }
        }
        for (name, own, trait_method) in MEASURES {
            let Some((function, params, ret)) = method_named(mir, class, own) else {
                continue;
            };
            let is_count = matches!(mir.types.get(ret), Some(Type::PyInt));
            if !params.is_empty() || (name == "Len" && !is_count) {
                continue;
            }
            let method = rust_name(mir, context, function)?;
            let answer = |receiver: &str, is_stored: bool| {
                let call = format!("{receiver}.{method}()");
                match (is_stored, function.can_throw) {
                    (false, _) => as_result(function, &call),
                    (true, true) => format!("{call}.map(SmeltPyTyped::into_py_value)"),
                    (true, false) => format!("Ok({call}.into_py_value())"),
                }
            };
            let output = if is_count && name == "Len" {
                "SmeltPyInt"
            } else {
                "SmeltPyValue"
            };
            found.typed_measures.push(format!(
                "    fn {trait_method}(&self) -> Result<{output}, Box<dyn ::std::error::Error>> {{ {} }}\n",
                answer("self", name != "Len")
            ));
            found.dynamic_measures.push(format!(
                "SmeltPyMeasure::{name} => Some({})",
                answer("smelt_value", true)
            ));
        }
        Ok(found)
    }

    /// The fields of the `SmeltPyInstance` that holds an instance.
    pub(super) fn dynamic_fields(&self) -> String {
        let order = if self.dynamic_orders.is_empty() {
            "|_, _, _| None".to_owned()
        } else {
            format!(
                "|smelt_value, smelt_order, smelt_other| match smelt_order {{ {} }}",
                arms(&self.dynamic_orders, ORDERS.len(), "None")
            )
        };
        let measure = if self.dynamic_measures.is_empty() {
            "|_, _| None".to_owned()
        } else {
            format!(
                "|smelt_value, smelt_measure| match smelt_measure {{ {} }}",
                arms(&self.dynamic_measures, MEASURES.len(), "None")
            )
        };
        format!(", order: {order}, measure: {measure}")
    }

    /// The methods of the class's `impl SmeltPyTyped`.
    pub(super) fn typed_methods(&self) -> String {
        let mut text = self.typed_measures.concat();
        if !self.typed_orders.is_empty() {
            let any = "smelt_py_order(order, &self.clone().into_py_value(), &other.clone().into_py_value())";
            text.push_str(&format!(
                "    fn smelt_order(&self, order: SmeltPyOrder, other: &Self) -> Result<bool, Box<dyn ::std::error::Error>> {{ match order {{ {} }} }}\n",
                arms(&self.typed_orders, ORDERS.len(), any)
            ));
        }
        text
    }
}

/// The arms `written`, and `rest` for the cases of `all` that have none.
fn arms(written: &[String], all: usize, rest: &str) -> String {
    let mut text = written.join(", ");
    if written.len() < all {
        text.push_str(&format!(", _ => {rest}"));
    }
    text
}

/// The Rust name of the method `function`.
fn rust_name(
    mir: &Mir,
    context: &EmitContext,
    function: &MirFunction,
) -> Result<String, EmitError> {
    FunctionEmitter::new(mir, context, function)?.method_rust_name(function.name)
}

/// `value`, an instance of `class` held by reference, for a parameter of type
/// `param`.
fn argument(mir: &Mir, class: &MirClass, param: TypeId, value: &str) -> String {
    match mir.types.get(param) {
        Some(Type::Class { name, .. }) if *name == class.name => format!("{value}.clone()"),
        _ => format!("smelt_py_value_read(&{value}.clone().into_py_value())?"),
    }
}
