//! Methods that keep how many arguments a call gives them.
//!
//! ```ts
//! class Base { say(text: string, times?: number) { .. } }
//! class Other extends Base { override say(...all: any[]) { return all.length; } }
//! function run(b: Base) { return b.say("a"); }     // 1 for an `Other`
//! ```
//!
//! `Base::say(&self, text, times)` forwards to the override
//! ([`super::polymorphic_cast`]) and cannot tell `b.say("a")` from
//! `b.say("a", undefined)`. A call that omits arguments of a method with such an
//! override below goes to a second method, which takes only those it gives
//! (`__smelt_say_given_1(&self, text)`). It forwards to the overrides that count
//! their arguments, and calls the method itself for every other instance.
//!
//! A method kept in a slot of its instance needs none: the function in the slot
//! remembers the whole method ([`super::counted_calls`]).
//!
//! # Requirements
//!
//! Behavior: an override that counts its arguments receives as many as the call
//! writes. Type preservation: every parameter keeps the method's type. A program
//! without such an override, or without such a call, has none of these methods.

use std::collections::BTreeSet;

use smelt_hir::{Symbol, Type};
use smelt_mir::{HirOrigin, Mir, MirFunction, Operand};

use super::FunctionEmitter;
use super::counted_calls::counts_arguments;
use crate::EmitError;
use crate::class_polymorphism::{concrete_classes, implementing_method};

/// How many arguments the calls of the method `method` give, where they give
/// fewer than the method they name takes.
fn given_counts(mir: &Mir, method: Symbol) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    for body in mir.bodies() {
        for block in body.blocks {
            let Some(smelt_mir::Terminator::Call {
                callee: smelt_mir::Callee::Static(id, _),
                args,
                ..
            }) = &block.terminator
            else {
                continue;
            };
            let is_shorter = mir.function(*id).is_some_and(|function| {
                matches!(function.origin, HirOrigin::ClassMethod { method: called, .. }
                    if called == method)
                    && args.len() < function.params.len()
            });
            if is_shorter && let Some(given) = args.len().checked_sub(1) {
                found.insert(given);
            }
        }
    }
    found
}

impl FunctionEmitter<'_> {
    /// Whether a call of `function`, the method an instance of `owner` runs, with
    /// `given` arguments goes to the method that keeps their number.
    fn keeps_given_count(&self, owner: Symbol, function: &MirFunction, given: usize) -> bool {
        let HirOrigin::ClassMethod { method, .. } = function.origin else {
            return false;
        };
        let omitted = function.params.iter().skip(given.saturating_add(1));
        function.rest.is_none()
            && given.saturating_add(1) < function.params.len()
            && self.context.is_polymorphic_class(owner)
            && !omitted
                .clone()
                .any(|param| self.parameter_needs_mutable_reference_in(function, *param))
            && concrete_classes(self.mir, self.context.polymorphic_classes(), owner)
                .into_iter()
                .filter(|concrete| *concrete != owner)
                .filter_map(|concrete| implementing_method(self.mir, concrete, method))
                .filter_map(|id| self.function_by_id(id))
                .any(counts_arguments)
    }

    /// The method a call of `function` on `receiver` with `given` arguments goes
    /// to, where an override can count them.
    pub(super) fn given_method_call(
        &self,
        function: &MirFunction,
        receiver: &Operand,
        given: usize,
    ) -> Result<Option<String>, EmitError> {
        let entered = self.entered_method(function, receiver);
        let copied = receiver
            .local()
            .and_then(|local| self.copied_receiver_class(local));
        let owner = match (copied, self.mir.types.get(self.operand_ty(receiver)?)) {
            (Some(class), _) => class,
            (None, Some(Type::Class { name, .. })) => *name,
            (None, _) => return Ok(None),
        };
        let HirOrigin::ClassMethod { method, .. } = entered.origin else {
            return Ok(None);
        };
        if !self.keeps_given_count(owner, entered, given) {
            return Ok(None);
        }
        self.given_method_name(method, given).map(Some)
    }

    /// The name of the method `method` for a call with `given` arguments.
    fn given_method_name(&self, method: Symbol, given: usize) -> Result<String, EmitError> {
        let name = self.method_rust_name(method)?;
        let plain = name.strip_prefix("r#").unwrap_or(&name);
        Ok(format!("__smelt_{plain}_given_{given}"))
    }

    /// Those of this method, one for each number of arguments a call gives.
    pub(super) fn given_methods_text(&self) -> Result<String, EmitError> {
        let (HirOrigin::ClassMethod { method, .. }, Some(owner), None) = (
            self.function.origin,
            self.method_impl_owner(),
            &self.method_name,
        ) else {
            return Ok(String::new());
        };
        if self.function.rest.is_some() || self.function.params.len() < 2 {
            return Ok(String::new());
        }
        let mut text = String::new();
        for given in given_counts(self.mir, method) {
            if self.keeps_given_count(owner, self.function, given) {
                text.push_str(&self.given_method_text(method, given)?);
            }
        }
        Ok(text)
    }

    /// The one for `given` arguments.
    fn given_method_text(&self, method: Symbol, given: usize) -> Result<String, EmitError> {
        let mut declared = vec!["&self".to_owned()];
        let mut handed = Vec::new();
        for (index, param) in self.function.params.iter().skip(1).enumerate() {
            if index < given {
                let name = self.local_name(*param)?;
                declared.push(format!("{name}: {}", self.parameter_decl_type(*param)?));
                handed.push(name.into_owned());
            } else {
                let ty = self.function_local_decl(self.function, *param)?.ty;
                handed.push(self.missing_argument_value(ty)?.into_string());
            }
        }
        let settled = self.function.return_ty;
        let answer = if self.function.is_async && !self.function.is_generator {
            format!("SmeltFuture<{}>", self.rendered_type(settled)?)
        } else {
            self.return_type(settled)?.into_string()
        };
        Ok(format!(
            "    #[allow(dead_code)]\n    fn {name}{generics}({declared}) -> {answer} {{\n{dispatch}    self.{method}({handed})\n    }}\n",
            name = self.given_method_name(method, given)?,
            generics = self.method_own_generics_text()?,
            declared = declared.join(", "),
            dispatch = self.override_dispatch(Some(given))?,
            method = self.method_rust_name(method)?,
            handed = handed.join(", "),
        ))
    }
}
