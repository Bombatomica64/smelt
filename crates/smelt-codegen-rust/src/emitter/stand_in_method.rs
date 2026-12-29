//! A method called on a record that stands in for an object of another type
//! (`crate::stray_storage::records`).
//!
//! ```ts
//! class Shape { constructor(public size: number) {} area() { return this.size ** 2; } }
//! view.shape = { size: 3, area() { return 100 + this.size; } };   // no `Shape`
//! holder.shape.area();                                            // 103
//! ```
//!
//! `holder.shape` is a `Shape` made for the read. The method JavaScript finds is the
//! kept object's own, so every method of `Shape` begins by asking whether its receiver
//! stands in for an object, and then calls that object's property of the same name. One
//! that has no such function throws a `TypeError`. A getter and a setter read and write
//! the property the same way.

use super::*;
use crate::class_proto::{GETTER_PREFIX, SETTER_PREFIX};
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// The statement by which the method `method` answers for the object its receiver
    /// stands in for. Empty for a class none of whose instances may.
    pub(super) fn own_method_prologue(&self, method: Symbol) -> Result<String, EmitError> {
        let HirOrigin::ClassMethod { class, .. } = self.function.origin else {
            return Ok(String::new());
        };
        if !self.context.strays().stands_in(class) {
            return Ok(String::new());
        }
        let name = self.symbol_source_name(method)?;
        let mut args = self.erased_arguments()?;
        let answer = if let Some(property) = name.strip_prefix(GETTER_PREFIX) {
            self.own_answer_of(
                method,
                &format!("smelt_get_unknown_field(&smelt_object, {property:?})"),
            )?
        } else if let Some(property) = name.strip_prefix(SETTER_PREFIX) {
            let written = args
                .pop()
                .unwrap_or_else(|| "SmeltUnknown::Undefined".into());
            format!("smelt_index_assign(&mut smelt_object.clone(), {property:?}, {written})")
        } else {
            let list = if self.function.rest.is_some() {
                let rest = args
                    .pop()
                    .unwrap_or_else(|| "SmeltUnknown::Undefined".into());
                format!("smelt_with_rest(vec![{}], {rest})", args.join(", "))
            } else {
                format!("vec![{}]", args.join(", "))
            };
            self.own_answer_of(
                method,
                &format!("smelt_own_method(&smelt_object, {name:?}, {list})"),
            )?
        };
        let answered = if self.call_is_throwing(self.function) {
            format!("Ok({answer})")
        } else {
            answer
        };
        Ok(format!(
            "    if let Some(smelt_object) = smelt_stood_for(&self.0) {{ return {answered}; }}\n"
        ))
    }

    /// The erased `value` at the type this method answers; one of another type throws.
    fn own_answer_of(&self, method: Symbol, value: &str) -> Result<String, EmitError> {
        let answer = self.own_answer();
        if matches!(self.mir.types.get(answer), Some(Type::None(_))) {
            return Ok(format!("{{ let _ = {value}; }}"));
        }
        let of_erased = |found: &str| {
            let scope = self.render_scope();
            self.extract_rendered(&RustExpr::atom(found), answer, &scope)
        };
        // A promise and an iterator check what they give when they give it.
        if matches!(
            self.mir.types.get(answer),
            Some(Type::Future(_) | Type::Generator { .. })
        ) {
            return Ok(of_erased(value)?.into_string());
        }
        let taken = of_erased("smelt_present")?;
        Ok(crate::stray_storage::held_text(
            self.mir,
            method,
            value,
            answer,
            &taken.into_string(),
        ))
    }

    /// This method's arguments, each erased at its parameter's type.
    pub(super) fn erased_arguments(&self) -> Result<Vec<String>, EmitError> {
        self.function
            .params
            .iter()
            .skip(1)
            .map(|param| {
                let ty = self.local_decl(*param)?.ty;
                let name = self.local_name(*param)?.into_owned();
                let erased = self.erase_rendered(&RustExpr::path(name).cloned_value(), ty)?;
                Ok(erased.into_string())
            })
            .collect()
    }
}
