//! Rendering of bound traits and of the member reads that dispatch through
//! them (`Rvalue::BoundMethod`, `Rvalue::BoundField`).
//!
//! [`crate::bound_traits`] plans, from MIR alone, which trait each class or
//! interface bound gets. This module turns a plan into Rust:
//!
//! * [`emit_bound_traits`] writes `trait AnimalLike { .. }` and one `impl` per
//!   implementor, each member delegating to what a call on a value of that
//!   static type already does: the class's own (or inherited) method, the
//!   function stored in a virtual slot or interface method property, or a
//!   stored field read;
//! * [`FunctionEmitter::bound_method_expr`] / [`FunctionEmitter::bound_field_expr`]
//!   render one member access. When the receiver's type parameter is a real
//!   Rust generic in scope the access goes through the trait (`a.speak()`);
//!   otherwise the parameter erased at this function — no trait, a use that
//!   needs the erased value — and the access is the
//!   dynamic member lookup on the erased carrier, converted to the bound's
//!   declared result type.

use crate::rust::RustExpr;
use crate::rust::RustType;
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{LocalId, Mir, Operand, Rvalue};

use std::collections::HashMap;

use super::call::RenderedCall;
use super::callback_signature::ParameterPassing;
use super::{EmitContext, EmitError, FunctionEmitter};
use crate::bound_traits::{BoundMember, BoundMemberKind, BoundTrait, MemberImpl};
use crate::param_scopes::{ParamOwner, declaration_in};
use crate::type_substitution::TypeSubstitution;

/// The error type every generated `Result` carries.
const ERROR_TYPE: &str = crate::thrown::ERROR_BOX;

/// Write every planned bound trait and its implementations.
///
/// Emitted at crate level next to the class `impl` blocks, so the inherent
/// methods each `impl` delegates to are in the same module.
pub(crate) fn emit_bound_traits(mir: &Mir, context: &EmitContext) -> Result<String, EmitError> {
    let mut out = String::new();
    for (bound, planned) in context.bound_traits.traits() {
        if !planned.members.is_empty() || is_stated(mir, context, bound) {
            out.push_str(&trait_text(mir, context, planned)?);
            if context.bound_traits.is_given_the_carrier(bound)
                || context.demand().has(crate::runtime_demand::Need::Unknown)
                    && (is_run_on_erased_arguments(mir, context, bound)
                        || is_called_at_the_carrier(mir, context, bound))
            {
                out.push_str(&erased_impl_text(mir, context, planned)?);
            }
        }
    }
    Ok(out)
}

/// Whether some emitted generic states the trait of `bound`.
fn is_stated(mir: &Mir, context: &EmitContext, bound: Symbol) -> bool {
    context.bound_traits.is_stated_by_a_class(bound)
        || mir.functions.iter().any(|function| {
            let lifted = context.lifted_type_params(function.id);
            crate::bound_traits::declared_bounds(mir, &function.type_params)
                .iter()
                .any(|(param, known)| *known == bound && lifted.contains(param))
        })
}

/// Whether some call makes a function generic over a parameter `bound` bounds
/// at the erased carrier: it gives a value that is not of one type with the
/// trait.
fn is_called_at_the_carrier(mir: &Mir, context: &EmitContext, bound: Symbol) -> bool {
    context.erased_callees().any(|callee| {
        let lifted = context.lifted_type_params(callee);
        mir.function(callee).is_some_and(|function| {
            crate::bound_traits::declared_bounds(mir, &function.type_params)
                .iter()
                .any(|(param, known)| *known == bound && lifted.contains(param))
        })
    })
}

/// Whether an erased view of some instance runs a method that is generic over a
/// parameter `bound` bounds: it is given what the caller holds.
fn is_run_on_erased_arguments(mir: &Mir, context: &EmitContext, bound: Symbol) -> bool {
    mir.functions.iter().any(|function| {
        let smelt_mir::HirOrigin::ClassMethod { class: owner, .. } = function.origin else {
            return false;
        };
        let lifted = context.lifted_type_params(function.id);
        crate::bound_traits::declared_bounds(mir, &function.type_params)
            .iter()
            .any(|(param, known)| *known == bound && lifted.contains(param))
            && mir.classes.iter().any(|class| {
                crate::classes::is_self_or_ancestor(mir, owner, class.name)
                    && crate::class_proto::class_has_proto_entries(mir, context, class)
                    && crate::class_proto::method_is_proto_eligible(
                        mir, context, class.name, function,
                    )
            })
    })
}

/// Render a type at crate level, outside any generic scope.
fn crate_type(mir: &Mir, context: &EmitContext, ty: TypeId) -> Result<RustType, EmitError> {
    FunctionEmitter::rust_type_with_scoped_type_params(
        mir,
        context,
        ty,
        &TypeSubstitution::lexical(&std::collections::HashSet::new()),
    )
}

/// The `fn name(&self, ..) -> R` signature of one trait member.
fn member_signature(
    mir: &Mir,
    context: &EmitContext,
    member: &BoundMember,
) -> Result<String, EmitError> {
    match &member.kind {
        BoundMemberKind::Method {
            params,
            ret,
            throws,
        } => {
            let mut parts = vec!["&self".to_owned()];
            for (index, param) in params.iter().enumerate() {
                parts.push(format!(
                    "smelt_arg_{index}: {}",
                    crate_type(mir, context, *param)?
                ));
            }
            let value_text = crate_type(mir, context, *ret)?;
            let ret_text = if *throws {
                format!("Result<{value_text}, {ERROR_TYPE}>")
            } else {
                value_text.into_string()
            };
            Ok(format!(
                "fn {}({}) -> {ret_text}",
                member.rust_name,
                parts.join(", ")
            ))
        }
        BoundMemberKind::Field { ty } => Ok(format!(
            "fn {}(&self) -> {}",
            member.rust_name,
            crate_type(mir, context, *ty)?
        )),
        BoundMemberKind::Upcast { ty } => Ok(format!(
            "fn {}(&self) -> {}",
            member.rust_name,
            crate_type(mir, context, *ty)?
        )),
        BoundMemberKind::Store { ty } => Ok(format!(
            "fn {}(&self, smelt_value: {})",
            member.rust_name,
            crate_type(mir, context, *ty)?
        )),
    }
}

/// The trait declaration and every implementation of one planned trait.
fn trait_text(mir: &Mir, context: &EmitContext, planned: &BoundTrait) -> Result<String, EmitError> {
    let mut out = format!(
        "\n/// What generic code reads through the `{}` bound (bounded-generics plan).\ntrait {} {{\n",
        planned
            .implementors
            .first()
            .and_then(|bound| mir.symbols.get(bound.name))
            .unwrap_or("?"),
        planned.trait_name
    );
    for member in &planned.members {
        out.push_str(&format!(
            "    {};\n",
            member_signature(mir, context, member)?
        ));
    }
    out.push_str("}\n");
    for implementor in &planned.implementors {
        let type_name = context.names().type_name(implementor.name)?;
        let reference = context.is_reference_class(implementor.name);
        // A view target reads its properties through its accessors
        // (`crate::structural_views`): each stored field's getter, by the
        // field's Rust name.
        let view_getters: Option<HashMap<String, String>> = context
            .structural_views()
            .is_target(implementor.name)
            .then(|| crate::structural_views::is_viewable_shape(mir, implementor.name))
            .flatten()
            .map(|shape| {
                let fields = crate::classes::effective_interface_fields(mir, shape);
                crate::structural_views::accessor_names(mir, context, implementor.name, &fields)
                    .into_iter()
                    .map(|(field, accessors)| {
                        (
                            context.names().field_text(mir, field),
                            accessors.read_call("self"),
                        )
                    })
                    .collect()
            });
        out.push_str(&format!("impl {} for {type_name} {{\n", planned.trait_name));
        for (member, how) in planned.members.iter().zip(&implementor.members) {
            let accessor =
                crate::accessor_prelude::is_accessor_field(mir, implementor.name, member.name);
            let own_body = member_body(
                (mir, context, implementor.name),
                member,
                how,
                &member_arguments(mir, context, member, how)?,
                (reference, accessor),
                view_getters.as_ref(),
            )?;
            let body = match (how, &member.kind) {
                (
                    MemberImpl::Method {
                        answers: Some(answered),
                        ..
                    },
                    BoundMemberKind::Method { ret, throws, .. },
                ) => at_the_bound(mir, context, *answered, *ret, (&own_body, *throws))?,
                (MemberImpl::Upcast, BoundMemberKind::Upcast { ty }) => {
                    at_the_bound(mir, context, implementor.name, *ty, (&own_body, false))?
                }
                _ => own_body,
            };
            out.push_str(&format!(
                "    {} {{ {body} }}\n",
                member_signature(mir, context, member)?
            ));
        }
        out.push_str("}\n");
    }
    Ok(out)
}

/// The implementation of `planned` for the erased carrier, which a parameter is
/// given where its type is not known: each member is looked up by its name.
fn erased_impl_text(
    mir: &Mir,
    context: &EmitContext,
    planned: &BoundTrait,
) -> Result<String, EmitError> {
    let Some(host) = mir.functions.first() else {
        return Ok(String::new());
    };
    let emitter =
        FunctionEmitter::for_generated_item(mir, context, host, std::collections::HashSet::new())?;
    let unknown = mir.types.intern_late(Type::Unknown);
    let carrier = emitter.carrier()?;
    let mut out = format!("impl {} for SmeltUnknown {{\n", planned.trait_name);
    for member in &planned.members {
        let name = emitter.symbol_name(member.name)?;
        let body = match &member.kind {
            BoundMemberKind::Store { ty } => {
                let given = emitter.erase_rendered(&RustExpr::path("smelt_value"), *ty)?;
                let on_the_instance = if context.erased_view_write_through() {
                    format!(" smelt_object_write_through(smelt_map, {name:?}, &smelt_value);")
                } else {
                    String::new()
                };
                emitter.carrier_format(
                    carrier,
                    format_args!(
                        "if let SmeltUnknown::Object(smelt_map) = self {{ let smelt_value = {}; smelt_object_put(smelt_map, {name:?}.to_owned(), smelt_value.clone());{on_the_instance} }}",
                        given.delimited()
                    ),
                )
            }
            BoundMemberKind::Upcast { ty } => {
                let held = RustExpr::chain("self.clone()");
                emitter
                    .rendered_at_type(&held, unknown, *ty, &emitter.render_scope())?
                    .into_string()
            }
            BoundMemberKind::Field { ty } => {
                let read = RustExpr::chain(emitter.carrier_format(
                    carrier,
                    format_args!("smelt_get_unknown_field(self, {name:?})"),
                ));
                emitter
                    .rendered_at_type(&read, unknown, *ty, &emitter.render_scope())?
                    .into_string()
            }
            BoundMemberKind::Method {
                params,
                ret,
                throws,
            } => {
                let args = params
                    .iter()
                    .enumerate()
                    .map(|(index, param)| {
                        let given = RustExpr::path(format!("smelt_arg_{index}"));
                        Ok(emitter.erase_rendered(&given, *param)?.into_string())
                    })
                    .collect::<Result<Vec<_>, EmitError>>()?
                    .join(", ");
                let propagate = if *throws {
                    "?"
                } else {
                    ".unwrap_or_else(|error| smelt_panic_throw(error))"
                };
                let call = RustExpr::atom(emitter.carrier_format(
                    carrier,
                    format_args!("{}", looked_up_call("self", name, &args, propagate)),
                ));
                let answer =
                    emitter.rendered_at_type(&call, unknown, *ret, &emitter.render_scope())?;
                if *throws {
                    format!("Ok({})", answer.delimited())
                } else {
                    answer.into_string()
                }
            }
        };
        out.push_str(&format!(
            "    {} {{ {body} }}\n",
            member_signature(mir, context, member)?
        ));
    }
    out.push_str("}\n");
    Ok(out)
}

/// The call of `method` on the erased value behind the reference `receiver`: the
/// member is looked up by its name. A property is one entry under its own name,
/// whose read runs the getter and whose write runs the setter.
fn looked_up_call(receiver: &str, method: &str, args: &str, propagate: &str) -> String {
    if let Some(property) = method.strip_prefix(crate::class_proto::GETTER_PREFIX) {
        return format!("smelt_get_unknown_field({receiver}, {property:?})");
    }
    if let Some(property) = method.strip_prefix(crate::class_proto::SETTER_PREFIX) {
        return format!(
            "{{ if let SmeltUnknown::Object(smelt_map) = {receiver} {{ smelt_object_put(smelt_map, {property:?}.to_owned(), {args}); }} SmeltUnknown::Undefined }}"
        );
    }
    format!(
        "match smelt_get_unknown_field({receiver}, {method:?}) {{ SmeltUnknown::Function(smelt_method) => (smelt_method)(vec![{args}]){propagate}, _ => SmeltUnknown::Undefined }}"
    )
}

/// `body`, a call that answers a `class` deriving from the type `ret` the bound
/// declares, at `ret`: the same instance held as the base. The flag of `body` is
/// whether the call returns a `Result`.
pub(super) fn at_the_bound(
    mir: &Mir,
    context: &EmitContext,
    class: Symbol,
    ret: TypeId,
    body: (&str, bool),
) -> Result<String, EmitError> {
    let (text, throws) = body;
    let (Some(own), Some(host)) = (
        crate::classes::class_self_type(mir, class),
        mir.functions.first(),
    ) else {
        return Ok(text.to_owned());
    };
    if own == ret {
        return Ok(text.to_owned());
    }
    let emitter =
        FunctionEmitter::for_generated_item(mir, context, host, std::collections::HashSet::new())?;
    let answered = RustExpr::path("smelt_answered");
    let at_ret = emitter.rendered_at_type(&answered, own, ret, &emitter.render_scope())?;
    let held = at_ret.delimited();
    Ok(if throws {
        format!("({text}).map(|smelt_answered| {held})")
    } else {
        format!("let smelt_answered = {text}; {held}")
    })
}

/// The trait method's arguments, as the implementor's own function takes them:
/// a parameter that function only borrows is lent, whether the function is a
/// method or a value stored in a field.
fn member_arguments(
    mir: &Mir,
    context: &EmitContext,
    member: &BoundMember,
    how: &MemberImpl,
) -> Result<String, EmitError> {
    let BoundMemberKind::Method { params, .. } = &member.kind else {
        return Ok(String::new());
    };
    let own = match how {
        MemberImpl::Method { function, .. } => mir.function(*function),
        MemberImpl::FunctionField { ty, .. } => {
            return stored_function_arguments(mir, context, *ty);
        }
        MemberImpl::Field | MemberImpl::Store | MemberImpl::Upcast => None,
    };
    let Some(function) = own else {
        let names = (0..params.len()).map(|index| format!("smelt_arg_{index}"));
        return Ok(names.collect::<Vec<_>>().join(", "));
    };
    let emitter = FunctionEmitter::for_generated_item(
        mir,
        context,
        function,
        std::collections::HashSet::new(),
    )?;
    let lent = function
        .params
        .iter()
        .skip(1)
        .enumerate()
        .map(|(index, param)| {
            Ok(match emitter.parameter_passing(*param)? {
                ParameterPassing::MutableReference => format!("&mut {{ smelt_arg_{index} }}"),
                ParameterPassing::BorrowedCallback => emitter
                    .lent_function(
                        &RustExpr::path(format!("smelt_arg_{index}")),
                        emitter.local_decl(*param)?.ty,
                        &emitter.render_scope(),
                    )?
                    .into_string(),
                ParameterPassing::Reference => format!("&smelt_arg_{index}"),
                ParameterPassing::Owned => format!("smelt_arg_{index}"),
            })
        })
        .collect::<Result<Vec<_>, EmitError>>()?;
    Ok(lent.join(", "))
}

/// The trait method's arguments as a stored function of type `ty` takes them.
fn stored_function_arguments(
    mir: &Mir,
    context: &EmitContext,
    ty: TypeId,
) -> Result<String, EmitError> {
    let (Some(Type::Function(function)), Some(host)) = (mir.types.get(ty), mir.functions.first())
    else {
        return Ok(String::new());
    };
    let emitter =
        FunctionEmitter::for_generated_item(mir, context, host, std::collections::HashSet::new())?;
    let lent = function.params.iter().enumerate().map(|(index, param)| {
        if emitter.param_passed_by_mut_ref(function, index) {
            format!("&mut {{ smelt_arg_{index} }}")
        } else if emitter.callback_param_is_shared_reference(function, index, *param) {
            format!("&smelt_arg_{index}")
        } else {
            format!("smelt_arg_{index}")
        }
    });
    Ok(lent.collect::<Vec<_>>().join(", "))
}

/// The body of one member in one implementor's `impl`, given `args`
/// ([`member_arguments`]).
///
/// `reference` selects the handle representation (`self.0.borrow().x`) over the
/// by-value struct (`self.x`), and `accessor` says that the field keeps a getter,
/// which a read runs (`crate::accessor_prelude`); `view_getters` are the accessors
/// of a view target
/// (`(*self.0.x())`). A stored function is cloned out of the cell
/// before it is called, so the call may borrow the instance again.
fn member_body(
    (mir, context, implementor): (&Mir, &EmitContext, Symbol),
    member: &BoundMember,
    how: &MemberImpl,
    args: &str,
    (reference, accessor): (bool, bool),
    view_getters: Option<&HashMap<String, String>>,
) -> Result<String, EmitError> {
    let field_access = |name: &str| {
        // A view's accessor answers the value, and runs a getter itself.
        if let Some(getter) = view_getters.and_then(|getters| getters.get(name)) {
            return format!("(*{getter}).clone()");
        }
        let slot = if reference {
            crate::record_cell::read_place(mir, context, implementor, "self.0", member.name)
        } else {
            format!("self.{name}")
        };
        // The getter runs on a copy of the slot, so it may borrow the instance.
        if accessor {
            crate::accessor_prelude::read_shared_expr(&RustExpr::path(slot)).into_string()
        } else if reference && context.cell_fields().holds(implementor, member.name) {
            slot
        } else {
            format!("{slot}.clone()")
        }
    };
    let trait_throws = matches!(member.kind, BoundMemberKind::Method { throws: true, .. });
    let wrap = |call: String, impl_throws: bool| {
        if trait_throws && !impl_throws {
            format!("Ok({call})")
        } else {
            call
        }
    };
    Ok(match how {
        MemberImpl::Field => field_access(&member.field_name),
        MemberImpl::Store => crate::record_cell::store(
            mir,
            context,
            implementor,
            "self.0",
            (member.name, "smelt_value"),
        ),
        MemberImpl::Upcast => "self.clone()".to_owned(),
        MemberImpl::FunctionField { throws, .. } => format!(
            "let smelt_callable = {}; {}",
            field_access(&member.field_name),
            wrap(format!("(smelt_callable)({args})"), *throws)
        ),
        MemberImpl::Method { throws, .. } => {
            // The implementor's method of this symbol: instance methods are
            // named once crate-wide, so it is the trait member's planned name.
            let rust_name = &member.rust_name;
            let receiver_and_args = if args.is_empty() {
                "self".to_owned()
            } else {
                format!("self, {args}")
            };
            wrap(format!("Self::{rust_name}({receiver_and_args})"), *throws)
        }
    })
}

impl FunctionEmitter<'_> {
    /// The bound trait member a receiver of type parameter `receiver_ty`
    /// dispatches `member` through, when that parameter is a real generic in
    /// this function; `None` when the access must take the erased path.
    pub(super) fn bound_trait_member(
        &self,
        receiver_ty: TypeId,
        bound: Symbol,
        member: Symbol,
    ) -> Option<&BoundMember> {
        self.dispatched_trait(receiver_ty, bound)?.member(member)
    }

    /// The trait of `bound`, when a value of type `receiver_ty` has it here.
    pub(super) fn dispatched_trait(
        &self,
        receiver_ty: TypeId,
        bound: Symbol,
    ) -> Option<&BoundTrait> {
        let planned = self.context.bound_traits.trait_for(bound)?;
        let has_trait = match self.mir.types.get(receiver_ty) {
            Some(Type::TypeParam { name }) => self.stated_bounds().contains_key(name),
            // The copy of a generic class's method in a class that gives the
            // parameter a type.
            _ => planned.implemented_by(self.mir, receiver_ty),
        };
        has_trait.then_some(planned)
    }

    /// Whether the Rust type of `ty` has the trait a generic bounded by `bound`
    /// states: it implements it, or is a generic here that states it too.
    pub(super) fn has_bound(&self, ty: TypeId, bound: Symbol) -> bool {
        if let Some(Type::TypeParam { name }) = self.mir.types.get(ty) {
            return self.stated_bounds().get(name) == Some(&bound);
        }
        match self.context.bound_traits.trait_for(bound) {
            Some(planned) => planned.implemented_by(self.mir, ty),
            // The bound of a `Date`, which `DateLike` states.
            None => matches!(self.mir.types.get(ty), Some(Type::Class { name, args })
                if *name == bound && args.is_empty()),
        }
    }

    /// Render a value of a bounded type parameter held as its bound
    /// (`Rvalue::BoundValue`).
    pub(super) fn bound_value_expr(
        &self,
        value: &Operand,
        bound: Symbol,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let value_ty = self.operand_ty(value)?;
        let upcast = self
            .dispatched_trait(value_ty, bound)
            .and_then(BoundTrait::upcast);
        let (held, held_ty) = match upcast {
            Some((member, ty)) => (
                RustExpr::chain(self.trait_call_text(value, bound, (&member.rust_name, ""))?),
                ty,
            ),
            None => (
                self.erase_rendered(&self.operand_expr(value)?, value_ty)?,
                self.type_id(Type::Unknown)?,
            ),
        };
        self.rendered_at_type(&held, held_ty, dest_ty, &self.render_scope())
    }

    /// The member of its bound's trait that stores the field `field` of a value of
    /// type `base`, and the type it takes; `None` where that is not a type
    /// parameter that has one.
    pub(super) fn bound_store(
        &self,
        base: TypeId,
        field: Symbol,
    ) -> Option<(&BoundMember, TypeId)> {
        let Some(Type::TypeParam { name }) = self.mir.types.get(base) else {
            return None;
        };
        self.stated_bounds()
            .get(name)
            .and_then(|bound| self.context.bound_traits.trait_for(*bound))?
            .store(field)
    }

    /// Write `value` to the field `field` of the local `base` through its bound's
    /// trait; `None` where that is not a type parameter that has one.
    pub(super) fn bound_store_statement(
        &self,
        base: LocalId,
        field: Symbol,
        value: &Rvalue,
    ) -> Result<Option<String>, EmitError> {
        let Some((member, ty)) = self.bound_store(self.local_decl(base)?.ty, field) else {
            return Ok(None);
        };
        let given = self.rvalue_expr_for_dest(value, ty)?;
        Ok(Some(format!(
            "    {}.{}({});\n",
            self.local_value(base)?.tight(),
            member.rust_name,
            given.delimited()
        )))
    }

    /// The type parameters in scope that carry their bound's trait, with the bound.
    /// A member of any other is looked up on the erased value.
    pub(super) fn stated_bounds(&self) -> HashMap<Symbol, Symbol> {
        if let super::emit_role::EmitRole::Closure(scope) = &self.role {
            return scope.stated_bounds.clone();
        }
        self.current_function_type_params()
            .into_iter()
            .filter_map(|name| {
                let (owner, param) = declaration_in(self.mir, self.function, name)?;
                let bound = crate::bound_traits::constraint_bound(self.mir, param.constraint)?;
                let is_stated = match owner {
                    ParamOwner::Function => true,
                    ParamOwner::Class(class) => self
                        .context
                        .bound_traits
                        .class_param_trait(class.name, name)
                        .is_some(),
                };
                is_stated.then_some((name, bound))
            })
            .collect()
    }

    /// The receiver of a call through the trait of `bound`, with the operator
    /// that names the member. The trait is named for a type of its own, whose
    /// method of that name answers first.
    fn trait_call_text(
        &self,
        receiver: &Operand,
        bound: Symbol,
        (member, args): (&str, &str),
    ) -> Result<String, EmitError> {
        let receiver_text = self.bound_receiver_expr(receiver)?;
        let is_param = matches!(
            self.mir.types.get(self.operand_ty(receiver)?),
            Some(Type::TypeParam { .. })
        );
        let planned = self.context.bound_traits.trait_for(bound);
        Ok(match planned.filter(|_| !is_param) {
            Some(own) => {
                let separator = if args.is_empty() { "" } else { ", " };
                format!(
                    "{}::{member}(&{}{separator}{args})",
                    own.trait_name,
                    receiver_text.tight()
                )
            }
            None => format!("{}.{member}({args})", receiver_text.tight()),
        })
    }

    /// The receiver of a member looked up by name, erased: a value of a class's own
    /// type parameter is still typed.
    fn erased_bound_receiver(&self, receiver: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(receiver)?;
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name })
                if self.current_function_type_params().contains(name)
                    && !self.stated_bounds().contains_key(name) =>
            {
                self.erase_rendered(&self.operand_expr(receiver)?, ty)
            }
            _ => self.bound_receiver_expr(receiver),
        }
    }

    /// Render `receiver.method(args)` where the receiver's type is a bounded
    /// type parameter (`Rvalue::BoundMethod`).
    pub(super) fn bound_method_expr(
        &self,
        receiver: &Operand,
        bound: Symbol,
        method: Symbol,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if let Some((call, ret)) = self.bound_trait_call(receiver, bound, method, args)? {
            let value = call.into_expression();
            return self.answer_at_type(&value, ret, dest_ty);
        }
        // The parameter erased here: look the method up on the erased value,
        // as JavaScript does, and call it through the erased call ABI.
        let receiver_text = self.erased_bound_receiver(receiver)?;
        let erased_args = self.erased_bound_arguments(args)?;
        let method_name = self.symbol_name(method)?;
        let propagate = if self.function.can_throw && self.bound_method_may_throw(bound, method) {
            "?"
        } else {
            ".unwrap_or_else(|error| smelt_panic_throw(error))"
        };
        let receiver_ref = format!("&{}", receiver_text.tight());
        let call = RustExpr::atom(self.carrier_format(
            self.carrier()?,
            format_args!(
                "{}",
                looked_up_call(&receiver_ref, method_name, &erased_args, propagate)
            ),
        ));
        // MIR interns `unknown` for every program with a bound member read
        //.
        let unknown_ty = self.type_id(Type::Unknown)?;
        self.rendered_at_type(&call, unknown_ty, dest_ty, &self.render_scope())
    }

    /// `receiver.method(args)` through the bound's trait, with the type it
    /// answers; `None` where the receiver's parameter is erased.
    fn bound_trait_call(
        &self,
        receiver: &Operand,
        bound: Symbol,
        method: Symbol,
        args: &[Operand],
    ) -> Result<Option<(RenderedCall, TypeId)>, EmitError> {
        let Some(member) = self.bound_trait_member(self.operand_ty(receiver)?, bound, method)
        else {
            return Ok(None);
        };
        let BoundMemberKind::Method {
            params,
            ret,
            throws,
        } = &member.kind
        else {
            return Ok(None);
        };
        let args_text = args
            .iter()
            .zip(params)
            .map(|(arg, param)| self.value_at_type(arg, *param))
            .collect::<Result<Vec<_>, _>>()?
            .join(", ");
        let call = RustExpr::opaque(self.trait_call_text(
            receiver,
            bound,
            (&member.rust_name, &args_text),
        )?);
        Ok(Some((RenderedCall::propagating_if(call, *throws), *ret)))
    }

    /// The arguments of a bound call through the erased call ABI.
    fn erased_bound_arguments(&self, args: &[Operand]) -> Result<String, EmitError> {
        Ok(args
            .iter()
            .map(|arg| self.erase_rendered(&self.operand_expr(arg)?, self.operand_ty(arg)?))
            .collect::<Result<Vec<_>, _>>()?
            .join(", "))
    }

    /// A bound method call a `try` surrounds, and the type of its value.
    ///
    /// The callee's `Result` is kept apart from the call, because the `try`
    /// matches on it: a `?` cannot stand in the closure that catches a panic.
    pub(super) fn bound_method_attempt(
        &self,
        receiver: &Operand,
        bound: Symbol,
        method: Symbol,
        args: &[Operand],
    ) -> Result<(RenderedCall, TypeId), EmitError> {
        if let Some(call) = self.bound_trait_call(receiver, bound, method, args)? {
            return Ok(call);
        }
        let receiver_text = self.erased_bound_receiver(receiver)?;
        let erased_args = self.erased_bound_arguments(args)?;
        let method_name = self.symbol_name(method)?;
        let receiver_ref = format!("&{}", receiver_text.tight());
        let is_accessor = method_name.starts_with(crate::class_proto::GETTER_PREFIX)
            || method_name.starts_with(crate::class_proto::SETTER_PREFIX);
        let text = if is_accessor {
            let answer = looked_up_call(&receiver_ref, method_name, &erased_args, "");
            format!("Ok::<SmeltUnknown, {ERROR_TYPE}>({answer})")
        } else {
            format!(
                "match smelt_get_unknown_field({receiver_ref}, {method_name:?}) {{ SmeltUnknown::Function(smelt_method) => (smelt_method)(vec![{erased_args}]), _ => Ok(SmeltUnknown::Undefined) }}"
            )
        };
        let call = RustExpr::atom(self.carrier_format(self.carrier()?, format_args!("{text}")));
        Ok((
            RenderedCall::propagating(call),
            self.type_id(Type::Unknown)?,
        ))
    }

    /// Render `receiver.field` where the receiver's type is a bounded type
    /// parameter (`Rvalue::BoundField`).
    pub(super) fn bound_field_expr(
        &self,
        receiver: &Operand,
        bound: Symbol,
        field: Symbol,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver_ty = self.operand_ty(receiver)?;
        if let Some(member) = self.bound_trait_member(receiver_ty, bound, field)
            && let BoundMemberKind::Field { ty } = &member.kind
        {
            let read =
                RustExpr::chain(self.trait_call_text(receiver, bound, (&member.rust_name, ""))?);
            return self.rendered_at_type(&read, *ty, dest_ty, &self.render_scope());
        }
        let receiver_text = self.erased_bound_receiver(receiver)?;
        let field_name = self.symbol_name(field)?;
        let read = RustExpr::chain(format!(
            "smelt_get_unknown_field(&{receiver_text}, {field_name:?})",
            receiver_text = receiver_text.tight()
        ))
        .owned();
        let unknown_ty = self.type_id(Type::Unknown)?;
        self.rendered_at_type(&read, unknown_ty, dest_ty, &self.render_scope())
    }

    /// The receiver of a bound member access, borrowed in place: both the
    /// trait method (`&self`) and the erased lookup (`&SmeltUnknown`) only
    /// borrow it, so a whole-local operand is read without the copy
    /// `operand_expr` would render for it.
    fn bound_receiver_expr(&self, receiver: &Operand) -> Result<RustExpr, EmitError> {
        match receiver {
            Operand::Copy(smelt_mir::Place::Local(local))
            | Operand::Move(smelt_mir::Place::Local(local)) => self.local_value(*local),
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => self.operand_expr(receiver),
        }
    }

    /// Whether a method called through `bound` can throw: the planned trait's
    /// answer when there is one, otherwise conservatively yes (MIR's
    /// `bound_method_can_throw` decided the caller's `can_throw` the same way).
    fn bound_method_may_throw(&self, bound: Symbol, method: Symbol) -> bool {
        self.context
            .bound_traits
            .trait_for(bound)
            .and_then(|planned| planned.member(method))
            .is_none_or(|member| {
                matches!(member.kind, BoundMemberKind::Method { throws: true, .. })
            })
    }
}
