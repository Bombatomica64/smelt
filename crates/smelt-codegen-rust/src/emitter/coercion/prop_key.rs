//! `ToPropertyKey` at the coercion seam: any value flowing into a
//! [`Type::PropKey`] slot (the key of a property-key record) is converted.
//!
//! A property-key record's Rust key type is the runtime `SmeltPropKey`, whose
//! only constructor is the `SmeltToPropKey` conversion, so a key that skipped
//! this rule would not type-check. Every key position reaches it through
//! [`FunctionEmitter::rendered_at_type`] / [`FunctionEmitter::value_at_type`]:
//! reads, writes, `in`, `delete`, an entry push and literal entries alike.

use super::*;

impl FunctionEmitter<'_> {
    /// Whether `ty`'s Rust rendering implements `SmeltToPropKey` itself: a
    /// string, number, boolean, symbol or key, an optional of one, a type
    /// parameter bounded by keys, or the erased value. Anything else (a
    /// generated union, an object) is erased first, and the erased value's
    /// conversion applies `ToPropertyKey` to the tag it holds.
    pub(in crate::emitter) fn converts_to_prop_key_directly(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(
                Type::String
                | Type::Float
                | Type::Int
                | Type::Bool
                | Type::Symbol
                | Type::PropKey
                | Type::Unknown,
            ) => true,
            // `i32`, `i64` and `usize` all carry the conversion.
            Some(Type::FixedInt(_)) => true,
            Some(Type::Optional(inner, _)) => self.converts_to_prop_key_directly(*inner),
            // A key-bounded type parameter (`K extends PropertyKey`) carries
            // `SmeltToPropKey` as its bound when it lifts, and renders as the
            // erased carrier, which implements it too, when it does not.
            Some(Type::TypeParam { name }) => {
                crate::bound_traits::type_param_is_key_bounded(self.mir, self.function, *name)
            }
            _ => false,
        }
    }

    /// Whether `ty` is a union of strings, numbers and symbols, with a symbol
    /// among them: each value of it names one property.
    pub(super) fn is_union_of_keys(&self, ty: TypeId) -> bool {
        let kind = |member: &TypeId| self.mir.types.get(*member);
        self.concrete_union_members(ty).is_some_and(|members| {
            members.iter().all(|member| {
                matches!(
                    kind(member),
                    Some(Type::String | Type::Float | Type::Int | Type::FixedInt(_) | Type::Symbol)
                )
            }) && members
                .iter()
                .any(|member| kind(member) == Some(&Type::Symbol))
        })
    }

    /// A `string | number | symbol` value at a `string` slot: each arm as the
    /// string key it names.
    ///
    /// Smelt lowers TypeScript's `keyof T` to `string`, while the keys it
    /// denotes may be numbers and symbols too (`[...Object.keys(o),
    /// ...getSymbols(o)] as Array<keyof T>`). A string-keyed record stores a
    /// number key as its canonical string and a symbol key under its reserved
    /// storage spelling, so that is what each arm becomes here: the value
    /// still indexes the same property it named.
    pub(super) fn key_of_union(
        &self,
        value_text: &RustExpr,
        source: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let union_name = self.union_name(source);
        let arms = self
            .concrete_union_members(source)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(index, member)| {
                let key =
                    self.property_key_to_string_expr(&RustExpr::bound("smelt_value"), *member)?;
                Ok(format!(
                    "{union_name}::M{index}(smelt_value) => {key}",
                    key = key.delimited()
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(RustExpr::atom(format!(
            "match {value_text} {{ {} }}",
            arms.join(", "),
            value_text = value_text.delimited()
        )))
    }
}
