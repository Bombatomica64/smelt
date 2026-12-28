//! `Object.defineProperty` and its kin, and the descriptors that read a property's
//! attributes back.
//!
//! The runtime keeps the attributes by the object's identity, so every operation here
//! takes the object erased, whatever its own type: `any` is also the type TypeScript
//! gives the `value` of a descriptor.

use crate::SmeltError;
use oxc::ast::ast::{Argument, CallExpression, Expression, ObjectPropertyKind};
use smelt_hir::{Absence, Body, ErasureReason, Expr, ExprId, ExprKind, Span, Type, TypeId};

use crate::lowering::ModuleBuilder;
use crate::lowering::erasure::NotNewErasure;

/// Whether a property `descriptor` describes may refuse a write or a deletion: only one
/// that says it is writable (or an accessor, whose write runs code) and configurable
/// does not.
pub(crate) fn descriptor_restricts(descriptor: Option<&Expression<'_>>) -> bool {
    let Some(Expression::ObjectExpression(literal)) =
        descriptor.map(Expression::get_inner_expression)
    else {
        return true;
    };
    let gives = |name: &str| {
        literal.properties.iter().any(|property| {
            let ObjectPropertyKind::ObjectProperty(field) = property else {
                return false;
            };
            field.key.is_specific_static_name(name)
                && (matches!(name, "get" | "set")
                    || matches!(&field.value, Expression::BooleanLiteral(flag) if flag.value))
        })
    };
    let is_known = literal.properties.iter().all(
        |property| matches!(property, ObjectPropertyKind::ObjectProperty(field) if !field.computed),
    );
    !(is_known && gives("configurable") && (gives("writable") || gives("get") || gives("set")))
}

/// Whether a property the table `descriptors` describes may ([`descriptor_restricts`]).
pub(crate) fn descriptors_restrict(descriptors: Option<&Expression<'_>>) -> bool {
    let Some(Expression::ObjectExpression(table)) =
        descriptors.map(Expression::get_inner_expression)
    else {
        return true;
    };
    table.properties.iter().any(|property| match property {
        ObjectPropertyKind::ObjectProperty(field) => descriptor_restricts(Some(&field.value)),
        ObjectPropertyKind::SpreadProperty(_) => true,
    })
}

/// Whether the call `callee(arguments)` defines a property that may refuse a change;
/// `None` for a call that defines none.
pub(crate) fn definition_restricts(call: &CallExpression<'_>) -> Option<bool> {
    let Expression::StaticMemberExpression(member) = &call.callee else {
        return None;
    };
    let Expression::Identifier(object) = &member.object else {
        return None;
    };
    let argument = |index: usize| call.arguments.get(index).and_then(Argument::as_expression);
    match (object.name.as_str(), member.property.name.as_str()) {
        ("Object" | "Reflect", "defineProperty") => Some(descriptor_restricts(argument(2))),
        ("Object", "defineProperties") => Some(descriptors_restrict(argument(1))),
        ("Object", "create") if call.arguments.len() > 1 => Some(descriptors_restrict(argument(1))),
        _ => None,
    }
}

impl ModuleBuilder<'_> {
    /// The function of the host's `Object` or `Reflect` that `call` calls, as the object
    /// and the function's name.
    fn object_function_called<'call>(
        &self,
        call: &'call CallExpression<'_>,
    ) -> Option<(&'static str, &'call str)> {
        let Expression::StaticMemberExpression(member) = &call.callee else {
            return None;
        };
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        let host = ["Object", "Reflect"]
            .into_iter()
            .find(|host| self.names_host(object.name.as_str(), host))?;
        let is_host = !self.classes.contains(host)
            && !self.builtin_call_identifier_is_shadowed(object.name.as_str());
        is_host.then_some((host, member.property.name.as_str()))
    }

    /// `Object.defineProperty`, `Object.defineProperties` and `Reflect.defineProperty`.
    pub(in crate::lowering) fn define_properties_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some((host, name)) = self.object_function_called(call) else {
            return Ok(None);
        };
        let span = self.span(call.span.start, call.span.end);
        let restricts = definition_restricts(call).unwrap_or(true);
        match (name, call.arguments.as_slice()) {
            ("defineProperties", [target, descriptors]) if host == "Object" => {
                let target = self.argument(target, body)?;
                let descriptors = self.argument(descriptors, body)?;
                let ty = self.erase_with(ErasureReason::UntypedBuiltin, "Object.defineProperties");
                let kind = ExprKind::DefineProperties {
                    target,
                    descriptors,
                    restricts,
                };
                Ok(Some(body.push_expr(Expr { kind, ty, span })))
            }
            ("defineProperty", [target, key, descriptor]) => {
                let target = self.argument(target, body)?;
                let key = self.argument(key, body)?;
                let key = self.property_key_operand(key, span, body);
                let descriptor = self.argument(descriptor, body)?;
                Ok(Some(self.define_property(
                    [target, key, descriptor],
                    (host == "Reflect", restricts),
                    span,
                    body,
                )))
            }
            _ => Ok(None),
        }
    }

    /// The definition of one property: the target, its key and its descriptor.
    /// `reflects` is `Reflect.defineProperty`, which answers whether it was admitted.
    pub(in crate::lowering) fn define_property(
        &mut self,
        [target, key, descriptor]: [ExprId; 3],
        (reflects, restricts): (bool, bool),
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        let ty = if reflects {
            self.ctx.krate.types.intern(Type::Bool)
        } else {
            self.erase_with(ErasureReason::UntypedBuiltin, "Object.defineProperty")
        };
        body.push_expr(Expr {
            kind: ExprKind::DefineProperty {
                target,
                key,
                descriptor,
                reflects,
                restricts,
            },
            ty,
            span,
        })
    }

    /// `key` as an operand that names a property: text, a number and a symbol do; any
    /// other value is converted when the program runs.
    fn property_key_operand(&mut self, key: ExprId, span: Span, body: &mut Body) -> ExprId {
        let names_one = matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, key)),
            Some(
                Type::String
                    | Type::Float
                    | Type::Int
                    | Type::Symbol
                    | Type::PropKey
                    | Type::Unknown
            )
        );
        if names_one {
            return key;
        }
        // not a new erasure: the key is only read by the runtime's `ToPropertyKey`.
        let unknown = self.unknown_type(NotNewErasure::RuntimeHelperSignature);
        Self::erase_to_unknown(key, unknown, span, body)
    }

    /// `Object.getOwnPropertyDescriptor(s)` and `Reflect.getOwnPropertyDescriptor`.
    pub(in crate::lowering) fn property_descriptor_call(
        &mut self,
        call: &CallExpression<'_>,
        body: &mut Body,
    ) -> Result<Option<ExprId>, SmeltError> {
        let Some((host, name)) = self.object_function_called(call) else {
            return Ok(None);
        };
        let span = self.span(call.span.start, call.span.end);
        match (name, call.arguments.as_slice()) {
            ("getOwnPropertyDescriptor", [object, key]) => {
                let object = self.argument(object, body)?;
                let key = self.argument(key, body)?;
                let key = self.property_key_operand(key, span, body);
                Ok(Some(self.property_descriptor(
                    object,
                    Some(key),
                    host == "Reflect",
                    span,
                    body,
                )))
            }
            ("getOwnPropertyDescriptors", [object]) if host == "Object" => {
                let object = self.argument(object, body)?;
                Ok(Some(
                    self.property_descriptor(object, None, false, span, body),
                ))
            }
            _ => Ok(None),
        }
    }

    /// The descriptor of the property `key` of `object`, or with `None` of every one.
    pub(in crate::lowering) fn property_descriptor(
        &mut self,
        object: ExprId,
        key: Option<ExprId>,
        reflects: bool,
        span: Span,
        body: &mut Body,
    ) -> ExprId {
        // The runtime builds an erased object; `value` is `any` in TypeScript's own lib.
        let unknown = self.erase_with(ErasureReason::ExternalType, "PropertyDescriptor.value");
        let answered = body.push_expr(Expr {
            kind: ExprKind::PropertyDescriptor {
                object,
                key,
                reflects,
            },
            ty: unknown,
            span,
        });
        let target = self.property_descriptor_type(key.is_some());
        body.push_expr(Expr {
            kind: ExprKind::UnknownCast {
                value: answered,
                target,
            },
            ty: target,
            span,
        })
    }

    /// The type of a descriptor, a dictionary of untyped fields that may be absent, or
    /// where it is not `of_one` property that of a dictionary of descriptors.
    pub(in crate::lowering) fn property_descriptor_type(&mut self, of_one: bool) -> TypeId {
        // not a new erasure: see `property_descriptor`.
        let unknown = self.unknown_type(NotNewErasure::ErasedUpstream);
        let types = &mut self.ctx.krate.types;
        let string_ty = types.intern(Type::String);
        let record = types.intern(Type::Dict(string_ty, unknown));
        if of_one {
            types.intern(Type::Optional(record, Absence::Undefined))
        } else {
            types.intern(Type::Dict(string_ty, record))
        }
    }
}
