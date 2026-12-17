//! Object literal arguments judged against the parameters an overload declares.
//!
//! Overload selection probes each argument without a hint, and an object
//! literal lowered that way is a record of its property values: `range(1, {
//! end: 20, step: 5 })` probes as `(number, Record<string, number>)`, which is
//! no `RangeOptions`. TypeScript checks a literal against each overload's own
//! parameter instead, so a literal naming the properties an interface declares
//! is that interface there.
//!
//! The answer is asked only when no overload matched the probed types, so it
//! never changes a selection they decide.

use crate::OverloadSignature;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::{Argument, ObjectExpression, ObjectPropertyKind};
use smelt_hir::{Type, TypeId};

impl ModuleBuilder<'_> {
    /// The probed argument types `probed` as `signature` reads them: an object
    /// literal that spells an interface its parameter admits has that type.
    /// `None` when no argument changes.
    pub(in crate::lowering) fn argument_types_at_interface_params(
        &self,
        signature: &OverloadSignature,
        arguments: &[Argument<'_>],
        probed: &[TypeId],
    ) -> Option<Vec<TypeId>> {
        let fixed = signature.rest.unwrap_or(signature.params.len());
        let mut types = probed.to_vec();
        let mut changed = false;
        for ((param, argument), ty) in signature
            .params
            .iter()
            .take(fixed)
            .zip(arguments)
            .zip(&mut types)
        {
            if let Argument::ObjectExpression(object) = argument
                && let Some(interface) = self.interface_the_literal_spells(*param, object)
            {
                *ty = interface;
                changed = true;
            }
        }
        changed.then_some(types)
    }

    /// The declared interface among `param` and its optional or union arms
    /// whose properties `object` spells: every property of the literal is one
    /// it declares, and every required one is there.
    fn interface_the_literal_spells(
        &self,
        param: TypeId,
        object: &ObjectExpression<'_>,
    ) -> Option<TypeId> {
        match self.ctx.krate.types.get(param)? {
            Type::Optional(inner, _) => self.interface_the_literal_spells(*inner, object),
            Type::Union(arms) => arms
                .iter()
                .find_map(|arm| self.interface_the_literal_spells(*arm, object)),
            Type::Class { name, .. } => {
                let interface = self.find_interface(*name)?;
                // Inherited members and methods are not in `fields`.
                if !interface.extends.is_empty() || !interface.methods.is_empty() {
                    return None;
                }
                let mut spelled = Vec::with_capacity(object.properties.len());
                for property in &object.properties {
                    let ObjectPropertyKind::ObjectProperty(property) = property else {
                        return None;
                    };
                    spelled.push(property.key.static_name()?.into_cow_str()?.into_owned());
                }
                let declared = interface
                    .fields
                    .iter()
                    .map(|field| Some((self.ctx.krate.symbols.get(field.name)?, field.optional)))
                    .collect::<Option<Vec<_>>>()?;
                let all_declared = spelled
                    .iter()
                    .all(|key| declared.iter().any(|(property, _)| *property == key));
                let none_missing = declared.iter().all(|(property, optional)| {
                    *optional || spelled.iter().any(|key| key == property)
                });
                (all_declared && none_missing).then_some(param)
            }
            _ => None,
        }
    }
}
