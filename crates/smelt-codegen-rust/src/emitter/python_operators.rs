//! The operators, `len` and `abs` of a program class whose instance a type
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

use smelt_hir::{PyArithmeticOp, Symbol, Type, TypeId};
use smelt_mir::{Mir, MirClass, MirFunction};

use super::{EmitContext, EmitError, FunctionEmitter};
use crate::bound_traits::{class_chain, method_named};

/// Each order: its Rust name, its method, the one Python reflects it to, and
/// the one that chooses between the two by the classes of the operands, which
/// the frontend gives a class where they decide.
const ORDERS: [(&str, &str, &str, &str); 4] = [
    ("Lt", "__lt__", "__gt__", "__smelt_lt"),
    ("Lte", "__le__", "__ge__", "__smelt_le"),
    ("Gt", "__gt__", "__lt__", "__smelt_gt"),
    ("Gte", "__ge__", "__le__", "__smelt_ge"),
];

/// Each measure: its Rust name, its method, and the trait's where a type
/// parameter asks it.
const MEASURES: [(&str, &str, Option<&str>); 9] = [
    ("Len", "__len__", Some("smelt_len")),
    ("Abs", "__abs__", Some("smelt_abs")),
    ("Neg", "__neg__", None),
    ("Pos", "__pos__", None),
    ("Invert", "__invert__", None),
    ("Int", "__int__", None),
    ("Float", "__float__", None),
    ("Index", "__index__", None),
    ("Truth", "__bool__", None),
];

/// Whose method answers an arithmetic operator, in the order of
/// [`PyArithmeticOp::methods`].
const SIDES: [&str; 3] = ["Left", "Right", "InPlace"];

/// How the methods of a class answer the operators, as Rust match arms.
#[derive(Debug, Default)]
pub(super) struct ClassOperators {
    /// `smelt_order` of two values of the class.
    typed_orders: Vec<String>,
    /// The order of an instance and a value of no static type.
    dynamic_orders: Vec<String>,
    /// The trait's `smelt_len` and `smelt_abs`.
    typed_measures: Vec<String>,
    /// `len`, `abs` and the unary operators of an instance in a slot of no
    /// static type.
    dynamic_measures: Vec<String>,
    /// The arithmetic of an instance and a value of no static type.
    arithmetic: Vec<String>,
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
        for (name, own, reflected, chosen) in ORDERS {
            if let Some((function, params, ret)) = method_named(mir, class, own)
                && params.len() == 1
                && let Some(Type::Optional(answer, smelt_hir::Absence::Declined)) =
                    mir.types.get(ret)
                && matches!(mir.types.get(*answer), Some(Type::Bool))
            {
                // One that may answer `NotImplemented`.
                let method = rust_name(mir, context, function)?;
                found.dynamic_orders.push(format!(
                    "SmeltPyOrder::{name} => {}",
                    declining_answer(function, &method, "smelt_told")
                ));
                if let Some((asked, operand)) = order(chosen) {
                    let asked_name = rust_name(mir, context, asked)?;
                    let other = argument(mir, context, (class, operand), "other")?;
                    let typed = as_result(asked, &format!("self.{asked_name}({other})"));
                    found
                        .typed_orders
                        .push(format!("SmeltPyOrder::{name} => {typed}"));
                }
            } else if let Some((function, param)) = order(own) {
                let (asked, operand) = order(chosen).unwrap_or((function, param));
                let asked_name = rust_name(mir, context, asked)?;
                let other = argument(mir, context, (class, operand), "other")?;
                let typed = as_result(asked, &format!("self.{asked_name}({other})"));
                found
                    .typed_orders
                    .push(format!("SmeltPyOrder::{name} => {typed}"));
                let method = rust_name(mir, context, function)?;
                let read = "SmeltPyTyped::from_py_value(smelt_other)?";
                let dynamic = as_result(function, &format!("smelt_value.{method}({read})"));
                found
                    .dynamic_orders
                    .push(format!("SmeltPyOrder::{name} => Some({dynamic})"));
            } else if let Some((function, param)) = order(reflected) {
                let method = rust_name(mir, context, function)?;
                let operand = argument(mir, context, (class, param), "self")?;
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
            if !params.is_empty() {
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
            if let Some(typed) = trait_method.filter(|_| is_count || name != "Len") {
                found.typed_measures.push(format!(
                "    fn {typed}(&self) -> Result<{output}, Box<dyn ::std::error::Error>> {{ {} }}\n",
                answer("self", name != "Len")
            ));
            }
            found.dynamic_measures.push(format!(
                "SmeltPyMeasure::{name} => Some({})",
                answer("smelt_value", true)
            ));
        }
        found.arithmetic = arithmetic(mir, context, class)?;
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
        let operate = if self.arithmetic.is_empty() {
            "|_, _, _, _| None".to_owned()
        } else {
            format!(
                "|smelt_value, smelt_op, smelt_side, smelt_other| match (smelt_op, smelt_side) {{ {}, _ => None }}",
                self.arithmetic.join(", ")
            )
        };
        format!(", operate: {operate}, order: {order}, measure: {measure}")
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

/// How `class` answers the arithmetic operators beside a value of no static
/// type: `None` for an operand the method does not take, or answers
/// `NotImplemented` for.
fn arithmetic(
    mir: &Mir,
    context: &EmitContext,
    class: &MirClass,
) -> Result<Vec<String>, EmitError> {
    let mut answers = Vec::new();
    for op in PyArithmeticOp::ALL {
        for (method, side) in op.methods().into_iter().zip(SIDES) {
            let Some((function, params, ret)) = method_named(mir, class, method) else {
                continue;
            };
            if params.len() != 1 {
                continue;
            }
            let name = rust_name(mir, context, function)?;
            let answer = dynamic_answer(mir, function, (&name, ret));
            let asked = format!("SmeltPyArithmetic::{op:?}, SmeltPySide");
            answers.push(format!("({asked}::{side}) => {answer}"));
            if side == "Right"
                && let Some(replaced) = classes_with_another(mir, class, method)
            {
                let tags =
                    FunctionEmitter::new(mir, context, function)?.py_class_tags_literal(&replaced);
                let above = tags.trim_start_matches('&');
                answers.push(format!(
                    "({asked}::Below) if smelt_other.class_names().first().is_some_and(|smelt_class| {above}.contains(smelt_class)) => {answer}"
                ));
            }
        }
    }
    Ok(answers)
}

/// What the arithmetic method `name` of an instance, of return type `ret`, answers
/// for an operand of no static type: `None` where it declines.
fn dynamic_answer(mir: &Mir, function: &MirFunction, (name, ret): (&str, TypeId)) -> String {
    // The method's own type parameters stand for any value.
    let own = vec!["SmeltPyValue"; function.type_params.len()].join(", ");
    let asked = if own.is_empty() {
        name.to_owned()
    } else {
        format!("{name}::<{own}>")
    };
    if matches!(
        mir.types.get(ret),
        Some(Type::Optional(_, smelt_hir::Absence::Declined))
    ) {
        return declining_answer(function, &asked, "SmeltPyTyped::into_py_value(smelt_told)");
    }
    let call = format!("smelt_value.{asked}(SmeltPyTyped::from_py_value(smelt_other)?)");
    if function.can_throw {
        format!("Some({call}.map(SmeltPyTyped::into_py_value))")
    } else {
        format!("Some(Ok(SmeltPyTyped::into_py_value({call})))")
    }
}

/// The answer of a method that may return `NotImplemented`, as `told` makes it from
/// `smelt_told`.
fn declining_answer(function: &MirFunction, method: &str, told: &str) -> String {
    let call = format!("smelt_value.{method}(SmeltPyTyped::from_py_value(smelt_other)?)");
    if function.can_throw {
        format!("{call}.transpose().map(|smelt_answer| smelt_answer.map(|smelt_told| {told}))")
    } else {
        format!("{call}.map(|smelt_told| Ok({told}))")
    }
}

/// The classes above `class` that `method` is another function of, or none.
fn classes_with_another(mir: &Mir, class: &MirClass, method: &str) -> Option<Vec<Symbol>> {
    let place = |level: &MirClass| {
        method_named(mir, level, method).map(|(function, ..)| std::ptr::from_ref(function))
    };
    let own = place(class);
    let mut above = class_chain(mir, class);
    above.retain(|level| level.name != class.name && place(level) != own);
    (!above.is_empty()).then(|| above.into_iter().map(|level| level.name).collect())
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
/// `param`: its class, one above it, or a type any value has.
fn argument(
    mir: &Mir,
    context: &EmitContext,
    (class, param): (&MirClass, TypeId),
    value: &str,
) -> Result<String, EmitError> {
    let held = format!("{value}.clone()");
    match mir.types.get(param) {
        Some(Type::Class { name, .. }) if *name == class.name => Ok(held),
        Some(Type::Class { name, .. }) if is_above(mir, *name, class) => {
            let at_param = super::bound_dispatch::at_the_bound(
                mir,
                context,
                class.name,
                param,
                (&held, false),
            )?;
            Ok(format!("{{ {at_param} }}"))
        }
        _ => Ok(format!("smelt_py_value_read(&{held}.into_py_value())?")),
    }
}

/// Whether `above` is a base of `class`, itself not among them.
fn is_above(mir: &Mir, above: Symbol, class: &MirClass) -> bool {
    class_chain(mir, class)
        .into_iter()
        .any(|level| level.name == above && level.name != class.name)
}

/// The type of each class of `mir` that inherits an order with that of the
/// operand the order takes, a class above it: comparing two instances where only
/// `SmeltPyTyped` knows them hands one to it.
pub(crate) fn operand_flows(mir: &Mir) -> Vec<(TypeId, TypeId)> {
    let mut flows = Vec::new();
    for class in &mir.classes {
        let Some(held) = mir.types.lookup(&Type::Class {
            name: class.name,
            args: Vec::new(),
        }) else {
            continue;
        };
        for (_, own, _, chosen) in ORDERS {
            for method in [own, chosen] {
                if let Some((_, params, _)) = method_named(mir, class, method)
                    && let [param] = params.as_slice()
                    && let Some(Type::Class { name, .. }) = mir.types.get(*param)
                    && is_above(mir, *name, class)
                {
                    flows.push((held, *param));
                }
            }
        }
    }
    flows
}
