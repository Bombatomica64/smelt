//! Concrete Rust representation and conversions for HIR union types.
//!
//! A union whose members all retain concrete Rust storage lowers to one
//! canonical tagged enum. Truly dynamic members (`unknown`, unscoped type
//! parameters, or erased host shapes) continue to use `SmeltUnknown`.

use super::*;
use crate::rust::RustExpr;
use crate::rust::RustType;
use crate::union_arm_fit::{ArmFit, LiteralTest};
use smelt_hir::{Absence, type_normalize::peel_optional};
use std::collections::BTreeSet;

/// The method of a generated enum that names the arm it holds.
const UNION_ARM_NAME: &str = "type_name";

/// An arm of a target union that TypeScript assigns a value to.
struct EnteredArm {
    /// The arm, and what the value has to hold to enter it.
    fit: ArmFit,
    /// Whether the value enters as itself, not as a copy.
    kept: bool,
}

/// Whether every value enters one of `entered`: the last asks nothing of it.
fn every_value_enters(entered: &[EnteredArm]) -> bool {
    entered.last().is_some_and(|arm| arm.fit.tests.is_empty())
}

/// One union member's method, as a call on that member sees it.
struct UnionMemberMethod {
    /// The types of its parameters, without the receiver.
    params: Vec<TypeId>,
    /// The type it returns.
    return_ty: TypeId,
    /// Whether it can throw.
    can_throw: bool,
}

impl FunctionEmitter<'_> {
    /// Render a concrete union storage type at a use site of the current
    /// function, with its generic arguments resolved in this function's
    /// lexical type-parameter scope (see [`Self::union_type_text_in`]).
    pub(super) fn union_rust_type(&self, ty: TypeId) -> Result<RustType, EmitError> {
        self.union_type_text_in(ty, &self.render_scope().substitution())
            .map(RustType::from)
    }

    /// Render a concrete union storage type at a use site, resolving each of
    /// the generated enum's type parameters through `substitution`.
    ///
    /// The enum `SmeltUnionN<T, ..>` declares every free type parameter its
    /// members mention (in [`Self::union_type_params`] order), and a use site
    /// passes one argument per declared parameter. Each argument is the
    /// parameter rendered like any other `Type::TypeParam` at this position:
    /// spelled when the enclosing item declares it, bound when a call site
    /// pinned it, and `SmeltUnknown` when it is free here. A parameter is free
    /// at a use site when it is bound by something the Rust item cannot
    /// declare: the own type parameter of a callable TYPE
    /// (`newRouter: <T>() => Router<T>`, a polymorphic value no `Rc<dyn Fn>`
    /// can carry) or of an item whose generics are erased (a lifted generic
    /// arrow, a method). Spelling the raw name there referenced a type the
    /// item never declares (E0425 `cannot find type T`).
    pub(super) fn union_type_text_in(
        &self,
        ty: TypeId,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<String, EmitError> {
        self.union_rust_type_in(ty, substitution)
            .map(RustType::into_string)
    }

    /// The generated enum of a concrete union, with its arguments resolved
    /// through `substitution`.
    pub(super) fn union_rust_type_in(
        &self,
        ty: TypeId,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<RustType, EmitError> {
        let arguments = self.union_type_args(ty)?;
        if arguments.is_empty() {
            return Ok(RustType::raw(self.union_name(ty)));
        }
        let policies = self.union_policies(ty)?;
        let mut args = Vec::with_capacity(arguments.len());
        for (index, argument) in arguments.into_iter().enumerate() {
            args.push(self.union_argument(argument, substitution)?);
            if policies.get(index) == Some(&true) {
                let policy = self.policy_in(argument, substitution, &mut BTreeSet::new())?;
                args.push(RustType::raw(policy));
            }
        }
        let text = args
            .iter()
            .map(RustType::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        Ok(RustType::composed(
            format!("{}<{text}>", self.union_name(ty)),
            &args,
        ))
    }

    /// The type each parameter of the enum that stores the union `ty` stands
    /// for, in the order the enum declares them.
    pub(super) fn union_type_args(&self, ty: TypeId) -> Result<Vec<TypeId>, EmitError> {
        let instance = self.context.union_instance(self.mir, ty);
        self.union_type_params(instance.as_ref().map_or(ty, |of| of.generic))?
            .into_iter()
            .map(|name| match &instance {
                Some(bound) => bound
                    .argument(name)
                    .ok_or_else(|| EmitError::new("union instance leaves a parameter unbound")),
                None => self
                    .mir
                    .types
                    .lookup(&Type::TypeParam { name })
                    .ok_or_else(|| EmitError::new("union type parameter is not interned")),
            })
            .collect()
    }

    /// An argument of a union's enum, resolved through `substitution`.
    ///
    /// A union gathers its parameters from its arms, which may come from a
    /// scope a call site's bindings do not describe (a callback slot of a
    /// generic record bound at its own arguments): such a parameter is no
    /// binding of this substitution, and renders as the erased carrier, as an
    /// unbound parameter does.
    fn union_argument(
        &self,
        argument: TypeId,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<RustType, EmitError> {
        let mut params = Vec::new();
        self.collect_union_type_params(argument, &mut params)?;
        if params
            .iter()
            .any(|param| substitution.resolve(*param).is_err())
        {
            return Ok(RustType::from("SmeltUnknown".to_owned()));
        }
        self.rust_type(argument, false, substitution)
    }

    /// Spell a concrete union with the generated enum's OWN declared
    /// parameter names (`SmeltUnionN<T>`), for the enum's definition and impl
    /// blocks, where those names are in scope by construction.
    pub(super) fn union_declared_type(&self, ty: TypeId) -> Result<RustType, EmitError> {
        let params = self.union_type_params(ty)?;
        if params.is_empty() {
            return Ok(RustType::from(self.union_name(ty)));
        }
        let args = self.union_listed_params(ty)?.join(", ");
        Ok(RustType::raw(format!("{}<{args}>", self.union_name(ty))))
    }

    /// Collect free type parameters retained by a concrete union's members.
    pub(super) fn union_type_params(&self, ty: TypeId) -> Result<Vec<Symbol>, EmitError> {
        let Some(members) = self.concrete_union_members(ty) else {
            return Ok(Vec::new());
        };
        let mut params = Vec::new();
        for member in members {
            self.collect_union_type_params(*member, &mut params)?;
        }
        Ok(params)
    }

    /// Walk one union member type and retain each free parameter once.
    fn collect_union_type_params(
        &self,
        ty: TypeId,
        params: &mut Vec<Symbol>,
    ) -> Result<(), EmitError> {
        let Some(kind) = self.mir.types.get(ty) else {
            return Err(EmitError::new("union member references an unknown type"));
        };
        if let Type::TypeParam { name } = kind {
            if !params.contains(name) {
                params.push(*name);
            }
        } else {
            for child in kind.children() {
                self.collect_union_type_params(child, params)?;
            }
        }
        Ok(())
    }

    /// The overrides a union with an arm that can be absent has of
    /// `IntoSmeltUnknown`'s `smelt_is_nullish` and `smelt_is_undefined`: each
    /// such arm is asked, and every other one is present. Empty for a union
    /// without such an arm, and in a program that asks neither.
    fn union_absence_tests(&self, members: &[TypeId]) -> Result<String, EmitError> {
        let mut asked = Vec::new();
        for (index, member) in members.iter().enumerate() {
            let is_type_param = matches!(self.mir.types.get(*member), Some(Type::TypeParam { .. }));
            if is_type_param || self.can_be_absent(*member) || self.renders_erased(*member)? {
                asked.push(index);
            }
        }
        let rest = if asked.len() == members.len() {
            ""
        } else {
            ", _ => false"
        };
        let demand = self.context.demand();
        let mut tests = String::new();
        for (need, test) in [
            (Need::NullishTest, "smelt_is_nullish"),
            (Need::NestedAbsence, "smelt_is_undefined"),
        ] {
            if asked.is_empty() || !demand.has(need) {
                continue;
            }
            let arms = asked
                .iter()
                .map(|index| format!("Self::M{index}(value) => value.{test}()"))
                .collect::<Vec<_>>()
                .join(", ");
            tests.push_str(&format!(
                "    fn {test}(&self) -> bool {{ match self {{ {arms}{rest} }} }}\n"
            ));
        }
        Ok(tests)
    }

    /// For each parameter of the enum that stores the union `ty`, whether the
    /// enum lists its policy after it: an arm is a record that spells it
    /// ([`record_absence`]).
    fn union_policies(&self, ty: TypeId) -> Result<Vec<bool>, EmitError> {
        let instance = self.context.union_instance(self.mir, ty);
        let generic = instance.map_or(ty, |of| of.generic);
        let mut spelled = HashSet::new();
        for member in self.concrete_union_members(generic).unwrap_or_default() {
            spelled.extend(self.policies_spelled_by(*member));
        }
        let params = self.union_type_params(generic)?;
        Ok(params.iter().map(|param| spelled.contains(param)).collect())
    }

    /// The parameters of the enum that stores the union `ty` as its declaration
    /// lists them.
    pub(super) fn union_listed_params(&self, ty: TypeId) -> Result<Vec<String>, EmitError> {
        self.union_type_params(ty)?
            .into_iter()
            .zip(self.union_policies(ty)?)
            .map(|(param, listed)| {
                let ident = self.union_type_param_name(param)?;
                if !listed {
                    return Ok(ident);
                }
                let policy = absence_policy::policy_param(self.mir, param)?;
                Ok(format!("{ident}, {policy}"))
            })
            .collect()
    }

    /// The bounded generics of the impls of the enum that stores the union `ty`
    /// (`<T: Clone + ..>`), empty without any.
    pub(super) fn union_impl_generics(&self, ty: TypeId) -> Result<String, EmitError> {
        let params = self.union_listed_params(ty)?;
        if params.is_empty() {
            return Ok(String::new());
        }
        let bounds = crate::classes::generated_type_param_bounds(self.context.demand());
        let bounded = params
            .iter()
            .map(|listed| record_absence::bounded_param(listed, bounds))
            .collect::<Vec<_>>();
        Ok(format!("<{}>", bounded.join(", ")))
    }

    /// Render one union type parameter as a Rust identifier.
    pub(super) fn union_type_param_name(&self, param: Symbol) -> Result<String, EmitError> {
        Ok(crate::names::type_param(self.symbol_name(param)?).into_string())
    }

    /// Emit a statically typed method call shared by every concrete union arm.
    ///
    /// TypeScript permits a union method call when every member exposes that
    /// method. Concrete unions are represented as generated tagged enums, so
    /// dispatch must project the active payload before invoking the Rust
    /// method; erasing the receiver would lose useful generic return shape.
    pub(super) fn union_method_expr(
        &self,
        receiver: &Operand,
        method: Symbol,
        args: &[Operand],
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver_ty = self.operand_ty(receiver)?;
        let Some(members) = self.concrete_union_members(receiver_ty) else {
            return Err(EmitError::new(
                "union method call requires a concrete tagged union receiver",
            ));
        };
        let receiver_text = self.operand_expr(receiver)?;
        let method_name = self.method_rust_name(method)?;
        let union = self.union_name(receiver_ty);
        let mut arms = Vec::with_capacity(members.len());
        for (index, member) in members.iter().copied().enumerate() {
            let UnionMemberMethod {
                params,
                return_ty,
                can_throw,
            } = self.union_member_method(member, method)?;
            // Each arm declares its own parameters, so each converts the
            // arguments to them, and takes `None` for a trailing parameter the
            // call leaves to its default.
            let omitted = params
                .iter()
                .skip(args.len())
                .filter(|param| matches!(self.mir.types.get(**param), Some(Type::Optional(..))))
                .map(|_| Ok(RustExpr::atom("None")));
            let args_text = args
                .iter()
                .enumerate()
                .map(|(position, arg)| self.union_method_argument(arg, params.get(position)))
                .chain(omitted)
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            // An arm's method that can throw returns `Result`. Its error leaves
            // as a panic, which the enclosing `try` catches (the call has an
            // unwind edge there) or the caller's channel carries on.
            let thrown = if can_throw {
                ".unwrap_or_else(|error| smelt_panic_throw(error))"
            } else {
                ""
            };
            let call = RustExpr::chain(format!("value.{method_name}({args_text}){thrown}"));
            let converted = self.answer_at_type(&call, return_ty, dest_ty)?;
            arms.push(format!(
                "{union}::M{index}(value) => {converted}",
                converted = converted.delimited()
            ));
        }
        Ok(RustExpr::atom(format!(
            "match {receiver_text} {{ {} }}",
            arms.join(", "),
            receiver_text = receiver_text.delimited()
        )))
    }

    /// The answer of `call`, of type `returned`, stored at `dest_ty`. A method
    /// that returns nothing still runs where its caller stores an `undefined`
    /// (`sink?.close()`): only the value is converted, never the call.
    pub(super) fn answer_at_type(
        &self,
        call: &RustExpr,
        returned: TypeId,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if returned == dest_ty || !matches!(self.mir.types.get(returned), Some(Type::None(_))) {
            return self.rendered_at_type(call, returned, dest_ty, &self.render_scope());
        }
        let nothing = self.rendered_at_type(
            &RustExpr::path("()"),
            returned,
            dest_ty,
            &self.render_scope(),
        )?;
        Ok(RustExpr::atom(format!(
            "{{ {}; {} }}",
            call.tight(),
            nothing.tight()
        )))
    }

    /// An argument of a union method call, at the type `param` one arm's method
    /// declares for it.
    fn union_method_argument(
        &self,
        arg: &Operand,
        param: Option<&TypeId>,
    ) -> Result<RustExpr, EmitError> {
        let text = self.operand_expr(arg)?;
        let source = self.operand_ty(arg)?;
        match param {
            Some(slot) if *slot != source => {
                self.rendered_at_type(&text, source, *slot, &self.render_scope())
            }
            _ => Ok(text),
        }
    }

    /// Resolve and instantiate one union member's declared method.
    fn union_member_method(
        &self,
        member_ty: TypeId,
        method: Symbol,
    ) -> Result<UnionMemberMethod, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(member_ty) else {
            return Err(EmitError::new("union method member must be a class value"));
        };
        let class = crate::classes::find_class(self.mir, *name)
            .ok_or_else(|| EmitError::new("union method class is not materialized"))?;
        // The member's own method, or the one it inherits: the nearest class
        // up its base chain that declares it (`Dog` in `Animal | Dog` answers
        // `sound` from `Animal`), as a call on the member resolves it.
        // Along the MRO (the base chain under single inheritance).
        let function = self
            .mir
            .class_mro(class.name)
            .into_iter()
            .filter_map(|ancestor| crate::classes::find_class(self.mir, ancestor))
            .find_map(|current| {
                current
                    .methods
                    .iter()
                    .filter_map(|id| self.mir.functions.get(id.0 as usize))
                    .find(|function| function.name == method)
            })
            .ok_or_else(|| EmitError::new("union member does not implement method"))?;
        let substitutions = class
            .type_params
            .iter()
            .zip(args.iter().copied())
            .map(|(param, arg)| (param.name, arg))
            .collect::<HashMap<_, _>>();
        let instantiated =
            |ty| crate::generic_bindings::substitute_existing_type(self.mir, ty, &substitutions);
        Ok(UnionMemberMethod {
            // The first parameter is the receiver.
            params: function
                .params
                .iter()
                .skip(1)
                .filter_map(|param| function.locals.get(param.index()))
                .map(|decl| instantiated(decl.ty))
                .collect(),
            return_ty: instantiated(function.return_ty),
            can_throw: function.can_throw,
        })
    }

    /// The arms of a union with fully concrete Rust storage, in the order its
    /// enum declares them: the position of an arm here is its variant's number.
    pub(super) fn concrete_union_members(&self, ty: TypeId) -> Option<&[TypeId]> {
        let Type::Union(items) = self.mir.types.get(ty)? else {
            return None;
        };
        self.context
            .is_stored_union(self.mir, ty)
            .then(|| self.context.arms_as_stored(self.mir, ty, items))
    }

    /// The union arm `member` at the bindings of the call whose result is
    /// being converted (`call_result_at`): its type parameters, bare or
    /// inside the arm (`Some<a>` of `Option<a>`), are the bound types.
    /// `member` itself outside such a conversion.
    fn call_bound_member(&self, member: TypeId) -> TypeId {
        self.context
            .union_return
            .borrow()
            .as_ref()
            .and_then(|call| {
                crate::generic_bindings::substituted_type_id_interning(
                    self.mir,
                    member,
                    &call.bindings,
                )
            })
            .unwrap_or(member)
    }

    /// Whether `ty`, a part of the call result being converted
    /// (`call_result_at`), holds a generic union the call binds to other
    /// types than its declaration spells. `either(b, a)` inside `turned<A,
    /// B>` returns `A | B` at `A = B, B = A`: the caller's `A | B` is the
    /// same MIR type and another Rust type, so its arms still convert.
    pub(super) fn call_rebinds(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::Union(members)) => members
                .iter()
                .any(|member| self.call_bound_member(*member) != *member),
            Some(kind) => {
                crate::generic_bindings::converts_element_by_element(kind)
                    && kind.children().any(|child| self.call_rebinds(child))
            }
            None => false,
        }
    }

    /// Renders part `index` of `container`, a part of the call result being
    /// converted: outside the call's bindings when the callee declares no
    /// generic union there. In `(T, T | int)` at `T = T | int` both parts are
    /// one MIR type, the first the caller's union and the second the callee's.
    pub(super) fn at_call_part(
        &self,
        container: TypeId,
        index: usize,
        render: impl FnOnce() -> Result<RustExpr, EmitError>,
    ) -> Result<RustExpr, EmitError> {
        let callers = self
            .context
            .union_return
            .borrow()
            .as_ref()
            .is_some_and(|call| {
                self.declares_union_at(call, call.declared, container, index) == Some(false)
            });
        if !callers {
            return render();
        }
        let call = self.context.union_return.replace(None);
        let rendered = render();
        self.context.union_return.replace(call);
        rendered
    }

    /// Whether the callee declares a generic union in part `index` of the
    /// container that is `container` at the call's bindings, searched in
    /// `declared`. `None` when no part of `declared` is that container.
    fn declares_union_at(
        &self,
        call: &UnionReturn,
        declared: TypeId,
        container: TypeId,
        index: usize,
    ) -> Option<bool> {
        let kind = self.mir.types.get(declared)?;
        if !crate::generic_bindings::converts_element_by_element(kind) {
            return None;
        }
        let bound = crate::generic_bindings::substituted_around_unions(
            self.mir,
            declared,
            &call.bindings,
            &|ty| self.is_generic_union(ty),
        );
        if declared == container || bound == Some(container) {
            return kind
                .children()
                .nth(index)
                .map(|part| self.returns_generic_union(part));
        }
        kind.children()
            .find_map(|part| self.declares_union_at(call, part, container, index))
    }

    /// Whether the call whose result converts binds an arm of the generic
    /// union `ty` to an optional.
    pub(super) fn binds_optional_arm(&self, ty: TypeId) -> bool {
        self.concrete_union_members(ty).is_some_and(|members| {
            members.iter().any(|member| {
                let bound = self.call_bound_member(*member);
                bound != *member && matches!(self.mir.types.get(bound), Some(Type::Optional(..)))
            })
        })
    }

    /// A call's generic union at `target`, when it binds an arm to a union or
    /// an optional: `T | int` at `T = int | float` is `int | float`, the two
    /// levels flattened, so that arm holds a value of any arm of `target` and
    /// converts as the union it is. `None` for every other source.
    fn flattened_arms(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(members) = self.concrete_union_members(source) else {
            return Ok(None);
        };
        let layered = members.iter().any(|member| {
            let bound = self.call_bound_member(*member);
            bound != *member
                && matches!(
                    self.mir.types.get(bound),
                    Some(Type::Union(_) | Type::Optional(..))
                )
        });
        if !layered
            || members
                .iter()
                .any(|member| self.call_arm_erased_ty(*member).is_some())
            || (self.concrete_union_members(target).is_none()
                && !matches!(self.mir.types.get(target), Some(Type::Optional(..))))
        {
            return Ok(None);
        }
        let bound = members
            .iter()
            .map(|member| self.call_bound_member(*member))
            .collect::<Vec<_>>();
        // The arms hold the caller's types: the call's bindings say nothing
        // about a parameter these spell.
        let call = self.context.union_return.replace(None);
        let arms = bound
            .iter()
            .enumerate()
            .map(|(index, member)| {
                let converted = self.rendered_at_type(
                    &RustExpr::path("value"),
                    *member,
                    target,
                    &self.render_scope(),
                )?;
                Ok(format!(
                    "{}::M{index}(value) => {}",
                    self.union_name(source),
                    converted.delimited()
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>();
        self.context.union_return.replace(call);
        Ok(Some(RustExpr::atom(format!(
            "match {} {{ {} }}",
            value_text.delimited(),
            arms?.join(", ")
        ))))
    }

    /// The type the callee arm `member` of the call whose result converts
    /// really holds, when it mentions a type parameter the call binds
    /// `Erased` (the callee renders it `SmeltUnknown`, see `call_result_at`):
    /// `unknown` for a bare `T` arm, `unknown[]` for a `T[]` arm. `None` for an
    /// arm that mentions no erased parameter.
    ///
    /// Such an arm's value is whatever the callee produced at run time, which
    /// may be any member of the destination, so it converts into the
    /// destination by its run-time tag; it is never an arm the program
    /// narrowed away.
    fn call_arm_erased_ty(&self, member: TypeId) -> Option<TypeId> {
        let held = self.context.union_return.borrow();
        let bindings = &held.as_ref()?.bindings;
        let mut names = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, member, &mut names);
        let erased = names.iter().any(|name| {
            bindings.get(*name).is_some_and(|binding| {
                !matches!(
                    binding,
                    crate::generic_bindings::TypeParamBinding::Concrete(_)
                )
            })
        });
        if !erased {
            return None;
        }
        let carrier = self.mir.types.intern_late(Type::Unknown);
        crate::generic_bindings::substituted_type_id_interning(
            self.mir,
            member,
            &bindings.erased_pinned_to(carrier),
        )
    }

    /// The type a union arm's value is read back from when a guard narrows
    /// the union past it: the erased type of an arm at a call's `Erased`
    /// binding ([`Self::call_arm_erased_ty`]), or a bare type-parameter arm
    /// itself. A `T` may hold a value of any kind, so a kind guard
    /// (`Array.isArray`, `typeof`) never rules it out statically; its run-time
    /// value is converted to the narrowed type instead (`T & any[]` read at the
    /// `[keyof T, unknown]` arm). `None` for an arm a guard can exclude.
    fn arm_read_by_value(&self, member: TypeId) -> Option<TypeId> {
        // A call's bindings decide what the arm holds (`T` bound to `f64`
        // is an `f64` arm a guard can exclude); only a parameter still free
        // after them may be any kind.
        self.call_arm_erased_ty(member).or_else(|| {
            // A mapped arm (`Partial<T>`) holds `T`'s values.
            let held = self.mir.types.stored(self.call_bound_member(member));
            matches!(self.mir.types.get(held), Some(Type::TypeParam { .. })).then_some(held)
        })
    }

    /// The value of an arm holding `arm_ty` (an arm that mentions an erased
    /// type parameter, [`Self::call_arm_erased_ty`]) at `target`: a bare
    /// erased value is recovered at `target` directly, any other one crosses
    /// the carrier, so that its run-time tag picks the target's arm.
    fn erased_arm_at(&self, arm_ty: TypeId, target: TypeId) -> Result<RustExpr, EmitError> {
        let value = RustExpr::path("value");
        let scope = self.render_scope();
        let carrier = self.mir.types.intern_late(Type::Unknown);
        if arm_ty == target {
            return Ok(value);
        }
        if arm_ty == carrier {
            return self.rendered_at_type(&value, carrier, target, &scope);
        }
        let erased = self.rendered_at_type(&value, arm_ty, carrier, &scope)?;
        if target == carrier {
            return Ok(erased);
        }
        self.rendered_at_type(&erased, carrier, target, &scope)
    }

    /// The name of the generated enum that stores the union `ty`.
    pub(super) fn union_name(&self, ty: TypeId) -> String {
        self.context.union_name(self.mir, ty)
    }

    /// Erase `value_text` to `SmeltUnknown` when its type is a concrete union.
    ///
    /// A concrete union stores a tagged `SmeltUnion…` enum, but JavaScript value
    /// operations (string coercion, structural `match`/`matches!`, `typeof`,
    /// property-key stringification) are emitted against `SmeltUnknown`. The
    /// generated `into_smelt_unknown()` conversion projects the tagged enum back
    /// to the erased value those operations expect.
    ///
    /// The projection is cloned first because every caller erases a value in
    /// order to INSPECT it, and inspecting must not consume the source.
    /// `into_smelt_unknown` takes `self` by value, so erasing a place read moved
    /// out of it: `const first = table['a']` read twice — once indexed, once for
    /// `.length` — emitted `first.into_smelt_unknown()` at both sites and the
    /// second was a use-after-move (E0382). A `SmeltUnion…` is not `Copy`, and
    /// the source expression is a place read as often as it is a temporary, so
    /// the clone belongs here rather than at each call site. Cloning a
    /// temporary is redundant but harmless; moving a place is a hard error.
    pub(super) fn erase_concrete_union_expr(
        &self,
        value_text: &RustExpr,
        ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        if self.concrete_union_members(ty).is_none() {
            return Ok(value_text.to_owned());
        }
        self.erased_union(ty, &value_text.cloned_value())
    }

    /// Wrap a concrete value in the matching variant of a target union.
    pub(super) fn inject_union_value(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
        scope: &RenderScope,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some(members) = self.concrete_union_members(target) else {
            return Ok(None);
        };
        // `number | T` and `T | number` are two spellings of one enum.
        if source != target && self.concrete_union_members(source) == Some(members) {
            return Ok(Some(value_text.clone()));
        }
        if let Some(index) = members.iter().position(|member| *member == source) {
            return Ok(Some(RustExpr::opaque(format!(
                "{}::M{index}({value_text})",
                self.union_name(target),
                value_text = value_text.delimited()
            ))));
        }
        // An `async` function is the function returning its promise: `const
        // slow: Later = async (input) => input` keeps the async flag in its
        // type, and the union's `Later` arm (`(input: string) =>
        // Promise<string>`) is that same value. The flag does not change the
        // emitted callable, so the one arm equal to the source but for it
        // holds the value, converted to the arm's spelling.
        if let Some(Type::Function(function)) = self.mir.types.get(source)
            && function.is_async
            && let [index] = members
                .iter()
                .enumerate()
                .filter(|(_, member)| {
                    matches!(
                        self.mir.types.get(**member),
                        Some(Type::Function(arm)) if !arm.is_async
                            && smelt_hir::FunctionType { is_async: true, ..arm.clone() } == *function
                    )
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
                .as_slice()
            && let Some(arm) = members.get(*index).copied()
        {
            let coerced = self.rendered_at_type(value_text, source, arm, scope)?;
            return Ok(Some(RustExpr::opaque(format!(
                "{}::M{index}({coerced})",
                self.union_name(target),
                coerced = coerced.delimited()
            ))));
        }
        // A member that is itself a generated union (`number | ResponseOrInit`
        // where `ResponseOrInit = ResponseInit | Response`, kept as its own
        // enum) holds the source as one of ITS exact arms: wrap twice. Only an
        // exact nested arm counts, and only when exactly one member union has
        // it, so the choice stays as unambiguous as the direct match above.
        let nested = members
            .iter()
            .enumerate()
            .filter(|(_, member)| {
                self.concrete_union_members(**member)
                    .is_some_and(|inner| inner.contains(&source))
            })
            .map(|(index, member)| (index, *member))
            .collect::<Vec<_>>();
        if let [(index, member)] = nested.as_slice()
            && let Some(inner) = self.inject_union_value(value_text, source, *member, scope)?
        {
            return Ok(Some(RustExpr::opaque(format!(
                "{}::M{index}({inner})",
                self.union_name(target),
                inner = inner.delimited()
            ))));
        }
        // An integer value (`Date.now()`, a `length`) is a JavaScript number:
        // with no `Int` arm it belongs in the union's one `Float` arm,
        // converted. Without this rule `constructFrom(d, Date.now())` passed an
        // `i64` where `Date | number | string` was expected (E0308).
        if matches!(
            self.mir.types.get(source),
            Some(Type::Int | Type::FixedInt(_))
        ) && let [index] = members
            .iter()
            .enumerate()
            .filter(|(_, member)| matches!(self.mir.types.get(**member), Some(Type::Float)))
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
            .as_slice()
            && let Some(float_member) = members.get(*index).copied()
        {
            let coerced = self.rendered_at_type(value_text, source, float_member, scope)?;
            return Ok(Some(RustExpr::opaque(format!(
                "{}::M{index}({coerced})",
                self.union_name(target),
                coerced = coerced.delimited()
            ))));
        }
        // Structural injection: the source is not an exact member but shares a
        // single member's collection shape (for example an empty
        // `SmeltList<SmeltUnknown>` default flowing into a `SmeltList<String>`
        // union arm). Coerce the value into that member's element types, then
        // wrap it in the variant. Requiring a unique shape-compatible member
        // keeps the choice unambiguous.
        //
        // An object of a declared type states its fields and literals, so the
        // arm it enters as itself is the one TypeScript assigns it to.
        if matches!(self.mir.types.get(source), Some(Type::Class { .. }))
            && let [EnteredArm { fit, kept: true }] = self.entered_arms(source, members)?.as_slice()
            && fit.tests.is_empty()
        {
            let coerced = self.rendered_at_type(value_text, source, fit.arm, scope)?;
            return Ok(Some(RustExpr::opaque(format!(
                "{}::M{index}({coerced})",
                self.union_name(target),
                index = fit.index,
                coerced = coerced.delimited()
            ))));
        }
        let mut structural: Vec<usize> = members
            .iter()
            .enumerate()
            .filter(|(_, member)| {
                self.union_member_shape_matches_source(source, **member)
                    && !self.are_disjoint_records(source, **member)
            })
            .map(|(index, _)| index)
            .collect();
        // A union of object shapes (`{ a: number } | { b: string }`) leaves
        // several members shape-compatible, which the uniqueness rule above
        // would reject outright. Narrow by *field* compatibility first: keep
        // only the members every one of whose required fields the source can
        // actually populate. An object literal typed `Dict(String, number)`
        // fits `{ a: number }` and not `{ b: string }`, so the choice becomes
        // unambiguous again on the same "one compatible member" rule.
        if structural.len() > 1 {
            let fitted: Vec<usize> = structural
                .iter()
                .copied()
                .filter_map(|index| members.get(index).copied().map(|member| (index, member)))
                .filter(|(_, member)| self.record_member_accepts_source_fields(source, *member))
                .map(|(index, _)| index)
                .collect();
            if !fitted.is_empty() {
                structural = fitted;
            }
        }
        if let [index] = structural.as_slice() {
            let coerced = self.rendered_at_type(value_text, source, members[*index], scope)?;
            return Ok(Some(RustExpr::opaque(format!(
                "{}::M{index}({coerced})",
                self.union_name(target),
                coerced = coerced.delimited()
            ))));
        }
        // A string-keyed record that fits several object arms (`{ done,
        // hasNext: false }` against `LazyEmpty | LazyNext<T>`, whose literal
        // field types HIR stores as `Bool`) cannot pick its arm statically: the
        // deciding values live in the record. When the arms' structural guards
        // tell them apart (required keys, literal-typed fields; see
        // `interface_member_structural_guard`), the record is routed through
        // the enum's runtime recovery, which tests exactly those fields — the
        // decision TypeScript's discriminated-union check makes. Without
        // guards the choice would be a guess, so the site keeps declining.
        if structural.len() > 1
            && matches!(self.mir.types.get(source), Some(Type::Dict(key, _)) if matches!(self.mir.types.get(*key), Some(Type::String | Type::PyStr)))
            && structural
                .iter()
                .filter(|index| {
                    self.union_member_structural_guard(members[**index], members, **index, "value")
                        .is_none()
                })
                .count()
                <= 1
        {
            let erased = self.erase_rendered(value_text, source)?;
            return Ok(Some({
                let receiver = self.union_name(target);
                RustExpr::atom_on(
                    &receiver,
                    format!(
                        "{receiver}::from_smelt_unknown({erased})",
                        erased = erased.delimited()
                    ),
                )
            }));
        }
        // An erased source (object-field read, erased return, nullish default)
        // carries a `SmeltUnknown`; reconstruct the concrete union by routing the
        // runtime value to its matching variant. `value_text` must be an owned
        // `SmeltUnknown` expression (the reconstruction consumes it).
        // A source typed as a type parameter the emitting function lifts (a
        // `K extends PropertyKey` handed to a `PropertyKey` parameter) is a
        // Rust generic, not the carrier: it crosses through the
        // `IntoSmeltUnknown` bound every lifted parameter declares. (`scope`
        // is the target slot's spelling; the source is rendered in the
        // function's own.)
        if matches!(
            self.mir.types.get(source),
            Some(Type::TypeParam { name }) if self.current_function_has_type_param(*name)
        ) {
            let receiver = self.union_name(target);
            return Ok(Some(RustExpr::atom_on(
                &receiver,
                format!(
                    "{receiver}::from_smelt_unknown(({value_text}).into_smelt_unknown())",
                    value_text = value_text.delimited()
                ),
            )));
        }
        if matches!(
            self.mir.types.get(source),
            Some(Type::Unknown | Type::TypeParam { .. })
        ) {
            return Ok(Some({
                let receiver = self.union_name(target);
                RustExpr::atom_on(
                    &receiver,
                    format!(
                        "{receiver}::from_smelt_unknown({value_text})",
                        value_text = value_text.delimited()
                    ),
                )
            }));
        }
        // A value no arm names, injected into a generic union whose
        // type-parameter arm this position renders as the erased carrier (an
        // erased-ABI callee's `T | (..) => T` parameter, `SmeltUnionN<
        // SmeltUnknown>`): the value is that `T`, erased into its arm, exactly
        // as it was erased whole when the union itself rendered erased. A
        // value already of this very union is no such value: it is at the
        // target, and wrapping it again would nest the union in its own `T`
        // arm (`SmeltUnionN::M0(<SmeltUnionN value>.into_smelt_unknown())`).
        if source != target
            && let Some(index) = members.iter().position(|member| {
            matches!(self.mir.types.get(*member), Some(Type::TypeParam { name }) if !scope.spells(*name))
        }) {
            let erased = self.erase_rendered(value_text, source)?;
            return Ok(Some(RustExpr::opaque(format!(
                "{}::M{index}({erased})",
                self.union_name(target),
                erased = erased.delimited()
            ))));
        }
        Ok(None)
    }

    /// The single union arm a LIST LITERAL of `len` elements can be built at.
    ///
    /// A list literal fits a `List` arm (any element type — the elements coerce
    /// into it) and a `Tuple` arm of the same arity. `None` when the target is
    /// not a concrete union, when no arm is a collection, or when more than one
    /// arm is: the literal's own element types cannot break that tie, so the
    /// caller keeps its erased path rather than guessing an arm.
    ///
    /// Answering here rather than in `inject_union_value` is deliberate: a
    /// literal has no single source type to inject FROM, so the arm has to be
    /// chosen before the value is rendered, and the render then happens at the
    /// arm's own type.
    pub(super) fn union_collection_arm_for_list_literal(
        &self,
        union_ty: TypeId,
        len: usize,
    ) -> Option<(usize, TypeId)> {
        let members = self.concrete_union_members(union_ty)?;
        let candidates = members
            .iter()
            .enumerate()
            .filter(|(_, member)| match self.mir.types.get(**member) {
                Some(Type::List(_)) => true,
                Some(Type::Tuple(items)) => items.len() == len,
                _ => false,
            })
            .map(|(index, member)| (index, *member))
            .collect::<Vec<_>>();
        match candidates.as_slice() {
            [single] => Some(*single),
            _ => None,
        }
    }

    /// Whether every required field of an object-shaped union `member` can be
    /// populated from `source`.
    ///
    /// Used only to break a tie between several shape-compatible members (see
    /// [`Self::inject_union_value`]). A member with no known fields, or a
    /// source that is not an object shape, answers `false` so the tie-break
    /// simply does not fire and the previous "unique shape match" rule stands.
    fn record_member_accepts_source_fields(&self, source: TypeId, member: TypeId) -> bool {
        let Some(fields) = self.structural_record_fields(member) else {
            return false;
        };
        if fields.is_empty() {
            return false;
        }
        // A string-keyed dictionary offers ONE value type for every key, so a
        // member fits when that value type can render at each required field.
        // A record/class source instead offers its own named fields, which the
        // field-wise adapter already checks.
        match self.mir.types.get(source) {
            Some(Type::Dict(key, value))
                if matches!(self.mir.types.get(*key), Some(Type::String | Type::PyStr)) =>
            {
                let value_ty = *value;
                fields.iter().all(|field| {
                    matches!(self.mir.types.get(field.ty), Some(Type::Optional(..)))
                        || self.dict_value_fits_field(value_ty, field.ty)
                })
            }
            Some(Type::Class { .. }) => self.structural_record_adapter_available(source, member),
            _ => false,
        }
    }

    /// Whether `source` shares `member`'s collection shape while differing only
    /// in element types.
    ///
    /// Used to inject a structurally-compatible value (such as an empty list
    /// default whose element type erased to `SmeltUnknown`) into a concrete
    /// union arm by coercing its elements, rather than requiring an exact type
    /// match. Only collection, object, callback and promise shapes are considered so
    /// that unrelated scalar members are never selected.
    pub(super) fn union_member_shape_matches_source(&self, source: TypeId, member: TypeId) -> bool {
        if source == member {
            return false;
        }
        matches!(
            (self.mir.types.get(source), self.mir.types.get(member)),
            (Some(Type::List(_)), Some(Type::List(_)))
                | (Some(Type::Set(_)), Some(Type::Set(_)))
                | (Some(Type::Dict(_, _)), Some(Type::Dict(_, _)))
                // An object literal (a string-keyed `Dict`/`SmeltRecord`, or a
                // structural record) injected into a union arm that is itself an
                // object-shaped type (a declared `Class`/interface such as
                // `RetryOptions`, or another record). The field-wise coercion is
                // emitted by `rendered_at_type`'s record adapters. Requiring a
                // single shape-compatible member keeps the arm choice
                // unambiguous, so a `number | RetryOptions` union routes the
                // options object to `RetryOptions` rather than the scalar arm.
                | (
                    Some(Type::Dict(_, _) | Type::Class { .. }),
                    Some(Type::Class { .. }),
                )
                | (Some(Type::Class { .. }), Some(Type::Dict(_, _)))
                // A callback injected into a union's function arm (`ExFn | Ex`
                // receiving `() => new Ex(..)`). TypeScript admits a callback
                // with FEWER parameters than the arm declares, so the source is
                // a different function type; the ordinary function-to-function
                // coercion adapts the arity once the arm is chosen, and the
                // unique-shape rule keeps a union of two callbacks ambiguous.
                | (Some(Type::Function(_)), Some(Type::Function(_)))
                // A promise injected into a union's promise arm (an `async`
                // handler returning `Promise<unknown>` into a
                // `Response | Promise<Response>` result). The future-to-future
                // coercion re-types the awaited output once the arm is chosen.
                | (Some(Type::Future(_)), Some(Type::Future(_)))
        )
    }

    /// The single arm of `targets` that instantiates the same named class or
    /// interface as `member` with different type arguments, if exactly one
    /// does.
    fn union_member_same_nominal(
        &self,
        member: TypeId,
        targets: &[TypeId],
    ) -> Option<(usize, TypeId)> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(member) else {
            return None;
        };
        let mut found = targets.iter().enumerate().filter(|(_, target)| {
            **target != member
                && matches!(self.mir.types.get(**target), Some(Type::Class { name: other, .. }) if other == name)
        });
        let (index, target) = found.next()?;
        found.next().is_none().then_some((index, *target))
    }

    /// `value`, an instance of the class `member`, at the class `target` above
    /// it; `None` when `target` is not one.
    fn upcast_member(&self, member: TypeId, target: TypeId) -> Result<Option<RustExpr>, EmitError> {
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(member), self.mir.types.get(target))
        else {
            return Ok(None);
        };
        if from == to || !self.mir.has_class(*to) || !self.mir.class_derives_from(*from, *to) {
            return Ok(None);
        }
        let value = RustExpr::path("value");
        self.rendered_at_type(&value, member, target, &self.render_scope())
            .map(Some)
    }

    /// `value`, an instance of the class `member`, at the arm of `targets`
    /// that is the nearest class above it, with that arm's index.
    fn upcast_into_a_member(
        &self,
        member: TypeId,
        targets: &[TypeId],
    ) -> Result<Option<(usize, RustExpr)>, EmitError> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(member) else {
            return Ok(None);
        };
        for ancestor in self.mir.class_mro(*name) {
            for (index, target) in targets.iter().enumerate() {
                if matches!(self.mir.types.get(*target), Some(Type::Class { name: above, .. }) if *above == ancestor)
                    && let Some(upcast) = self.upcast_member(member, *target)?
                {
                    return Ok(Some((index, upcast)));
                }
            }
        }
        Ok(None)
    }

    /// `value`, held at the class `member`, at the one arm of the union `target`
    /// that is a class below it: the same instance when it is one of that class,
    /// else JavaScript's `TypeError`. `None` without such an arm.
    fn downcast_into_a_member(
        &self,
        member: TypeId,
        target: TypeId,
    ) -> Result<Option<String>, EmitError> {
        let mut found = None;
        for (index, arm) in self
            .concrete_union_members(target)
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            if let Some(downcast) = self.polymorphic_downcast_expr(member, *arm)?
                && found.replace((index, downcast)).is_some()
            {
                return Ok(None);
            }
        }
        let Some((index, downcast)) = found else {
            return Ok(None);
        };
        self.context.note_emitted_need(Need::UnionArmExcluded);
        Ok(Some(format!(
            "{{ let smelt_struct_value = value; match {downcast} {{ Some(smelt_downcast) => {}::M{index}(smelt_downcast), None => smelt_throw_union_arm(\"{}\", \"{}\") }} }}",
            self.union_name(target),
            self.js_type_name(target).escape_default(),
            self.js_type_name(member).escape_default(),
        )))
    }

    /// The arms of `targets` a value of type `member` enters
    /// (`crate::union_arm_fit`), each with whether it does as the value it is.
    fn entered_arms(
        &self,
        member: TypeId,
        targets: &[TypeId],
    ) -> Result<Vec<EnteredArm>, EmitError> {
        crate::union_arm_fit::fitting_arms(self.mir, &self.context.record_facts, member, targets)
            .into_iter()
            .map(|fit| {
                let kept = self.keeps_the_value(member, fit.arm)?;
                Ok(EnteredArm { fit, kept })
            })
            .collect()
    }

    /// Whether every value enters one of `entered` as itself or as a declared
    /// object, whose conversion its declaration spells. At any other type
    /// (`unknown`, an optional) the caller converts the union whole.
    fn converts_by_itself(&self, entered: &[EnteredArm]) -> bool {
        every_value_enters(entered)
            && entered.iter().all(|EnteredArm { fit, kept }| {
                *kept || matches!(self.mir.types.get(fit.arm), Some(Type::Class { .. }))
            })
    }

    /// Whether a value of type `source` converted to `target` is still that
    /// value: a number is, and an object when the conversion shares it
    /// ([`Self::shared_object_expr`]).
    fn keeps_the_value(&self, source: TypeId, target: TypeId) -> Result<bool, EmitError> {
        if matches!(self.mir.types.get(target), Some(Type::Float)) {
            return Ok(true);
        }
        Ok(self
            .shared_object_expr(&RustExpr::path("value"), source, target)?
            .is_some())
    }

    /// The `match` arms of arm `index` of the union `source_name`, a value of
    /// type `member`, for each of `entered`: converted as a value of type
    /// `member` alone is in a slot of that type, and spelled by `wrap`.
    fn converted_arms(
        &self,
        (source_name, index, member): (&str, usize, TypeId),
        entered: &[EnteredArm],
        wrap: impl Fn(&ArmFit, &str) -> String,
    ) -> Result<String, EmitError> {
        let value = RustExpr::path("value");
        let arms = entered
            .iter()
            .map(|EnteredArm { fit, .. }| {
                let tests = fit
                    .tests
                    .iter()
                    .map(|test| self.literal_test(&value, member, test))
                    .collect::<Result<Vec<_>, EmitError>>()?;
                let guard = if tests.is_empty() {
                    String::new()
                } else {
                    format!(" if {}", tests.join(" && "))
                };
                let converted =
                    self.rendered_at_type(&value, member, fit.arm, &self.render_scope())?;
                Ok(format!(
                    "{source_name}::M{index}(value){guard} => {}",
                    wrap(fit, converted.delimited())
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(arms.join(", "))
    }

    /// Whether the property `wanted` names, of `value` stored as `owner`, holds
    /// one of its literals.
    fn literal_test(
        &self,
        value: &RustExpr,
        owner: TypeId,
        wanted: &LiteralTest,
    ) -> Result<String, EmitError> {
        let place = if self.is_reference_class_type(owner) {
            self.reference_field_read_place(value.delimited(), owner, wanted.field)?
        } else {
            let field = value.postfix(format!(
                ".{}",
                self.context.names().field_text(self.mir, wanted.field)
            ));
            if crate::presence_storage::is_presence_field_of_type(self.mir, owner, wanted.field) {
                crate::presence_storage::read_place(&field)
                    .delimited()
                    .to_owned()
            } else {
                field.delimited().to_owned()
            }
        };
        let (held, read) = match self.mir.types.get(wanted.ty) {
            Some(Type::Optional(inner, _)) => (*inner, "*smelt_literal".to_owned()),
            _ => (wanted.ty, place.clone()),
        };
        let comparisons = wanted
            .literals
            .iter()
            .filter_map(|literal| match literal {
                smelt_hir::Literal::String(text) => Some(format!("{read} == {text:?}")),
                smelt_hir::Literal::StringUnits(units) => {
                    Some(format!("{read}.units() == {units:?}"))
                }
                smelt_hir::Literal::Bool(true) => Some(read.clone()),
                smelt_hir::Literal::Bool(false) => Some(format!("!{read}")),
                smelt_hir::Literal::Float(number) => Some(format!("{read} == {number:?}_f64")),
                smelt_hir::Literal::Int(number) => Some(format!("{read} == {number}_f64")),
                smelt_hir::Literal::BigInt(_)
                | smelt_hir::Literal::Symbol(_)
                | smelt_hir::Literal::Undefined
                | smelt_hir::Literal::None => None,
            })
            .collect::<Vec<_>>();
        // A literal no emitted value compares to is never held.
        let options = match comparisons.as_slice() {
            [] => "false".to_owned(),
            [only] => only.clone(),
            several => format!("({})", several.join(" || ")),
        };
        Ok(if held == wanted.ty {
            options
        } else {
            format!("({place}).as_ref().is_none_or(|smelt_literal| {options})")
        })
    }

    /// The conversion of the element at `smelt_index` of an untyped array to
    /// `item`, the element type of the list type `list`, when the list stores a
    /// tuple and two arms of its elements look alike at run time; `None` when
    /// what an element is says its arm.
    ///
    /// `[]` is a `number[]` and a `string[]`, and `[1, 2]` a `number[]` and a
    /// `[number, number]`: the place in the tuple says which of them it is read
    /// as. A type the place has is a hint (`TypeInterner::note_tuple_list`), so
    /// the element is asked whether it fits; `otherwise` converts one that does
    /// not, and every one past the tuple's end.
    pub(super) fn placed_items(
        &self,
        list: TypeId,
        item: TypeId,
        otherwise: &str,
        scope: &RenderScope,
    ) -> Result<Option<String>, EmitError> {
        let mut placed = Vec::new();
        for (index, arm) in self.placed_arms(list, item) {
            let fits = self.erased_shape_test(arm, "smelt_value", 0);
            let extracted = self.extract_rendered(&RustExpr::path("smelt_value"), arm, scope)?;
            let stored = self.rendered_at_type(&extracted, arm, item, scope)?;
            placed.push(format!(
                "{index} if {fits} => {stored}",
                stored = stored.delimited()
            ));
        }
        Ok((!placed.is_empty()).then(|| {
            format!(
                "match smelt_index {{ {}, _ => {otherwise} }}",
                placed.join(", ")
            )
        }))
    }

    /// Each arm of `item`, the element type of the list type `list`, that a place
    /// of a tuple stored as the list has and that looks like another arm at run
    /// time, with that place.
    pub(super) fn placed_arms(&self, list: TypeId, item: TypeId) -> Vec<(usize, TypeId)> {
        let types = &self.mir.types;
        let (whole, ..) = peel_optional(types, item);
        let Some(members) = self.concrete_union_members(whole) else {
            return Vec::new();
        };
        let looks_like_another = |ty: TypeId| {
            let pattern = self.union_member_unknown_pattern(ty);
            members.contains(&ty)
                && members.iter().any(|other| {
                    *other != ty && self.union_member_unknown_pattern(*other) == pattern
                })
        };
        let mut placed = Vec::new();
        for (index, held) in types.tuple_list_positions(list).into_iter().enumerate() {
            for ty in held {
                let present = peel_optional(types, ty).0;
                match types.get(present) {
                    Some(Type::Union(arms)) => {
                        placed.extend(arms.iter().map(|arm| (index, *arm)));
                    }
                    _ => placed.push((index, present)),
                }
            }
        }
        placed.retain(|(_, arm)| looks_like_another(*arm));
        placed
    }

    /// The test whether the untyped value `binder` has the shape of `ty`, as far
    /// as its type says one.
    fn erased_shape_test(&self, ty: TypeId, binder: &str, depth: usize) -> String {
        const DEEPEST: usize = 4;
        let deeper = depth.saturating_add(1);
        let array = |test: String| {
            self.guard_format(format_args!(
                "matches!(&{binder}, SmeltUnknown::Array(smelt_items) if {test})"
            ))
        };
        match self.mir.types.get(ty) {
            _ if depth > DEEPEST => "true".to_owned(),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)) | None => {
                "true".to_owned()
            }
            Some(Type::List(item)) => {
                let element = self.erased_shape_test(*item, "smelt_element", deeper);
                array(format!(
                    "smelt_items.clone().into_vec().into_iter().all(|smelt_element| {element})"
                ))
            }
            Some(Type::Tuple(items)) => {
                let mut tests = vec![format!("smelt_items.len() == {}", items.len())];
                for (index, item) in items.iter().enumerate() {
                    let element = self.erased_shape_test(*item, "smelt_element", deeper);
                    tests.push(format!(
                        "smelt_items.get({index}).cloned().is_some_and(|smelt_element| {element})"
                    ));
                }
                array(tests.join(" && "))
            }
            Some(Type::Dict(_, value)) => {
                let element = self.erased_shape_test(*value, "smelt_element", deeper);
                self.guard_format(format_args!(
                    "matches!(&{binder}, SmeltUnknown::Object(smelt_fields) if smelt_fields.values().into_iter().all(|smelt_element| {element}))"
                ))
            }
            Some(Type::Set(_)) => self.erased_marker_test(binder, "__smelt_set"),
            Some(Type::JsMap(..)) => self.erased_marker_test(binder, "__smelt_map"),
            Some(Type::Generator { .. }) => {
                self.erased_marker_test(binder, "__smelt_method:__smelt_generator")
            }
            Some(Type::Union(arms)) => {
                let tests = arms
                    .iter()
                    .map(|arm| self.erased_shape_test(*arm, binder, deeper))
                    .collect::<Vec<_>>();
                format!("({})", tests.join(" || "))
            }
            Some(Type::Optional(present, _)) => {
                let present_test = self.erased_shape_test(*present, binder, deeper);
                self.guard_format(format_args!(
                    "(matches!(&{binder}, SmeltUnknown::Null | SmeltUnknown::Undefined) || {present_test})"
                ))
            }
            Some(Type::Class { name, .. })
                if let Some(interface) = self.mir.interface_named(*name) =>
            {
                let mut tests = Vec::new();
                for field in crate::classes::effective_interface_fields(self.mir, interface) {
                    if !matches!(self.mir.types.get(field.ty), Some(Type::Optional(..)))
                        && let Ok(key) = self.symbol_source_name(field.name)
                    {
                        tests.push(format!(" && smelt_map.contains_key({key:?})"));
                    }
                }
                self.guard_format(format_args!(
                    "matches!(&{binder}, SmeltUnknown::Object(smelt_map) if true{})",
                    tests.concat()
                ))
            }
            Some(_) => {
                let pattern = self.union_member_unknown_pattern(ty);
                format!("matches!(&{binder}, {pattern})")
            }
        }
    }

    /// The test whether the untyped value `binder` is the built-in object whose
    /// erased form carries `marker`.
    fn erased_marker_test(&self, binder: &str, marker: &str) -> String {
        self.guard_format(format_args!(
            "matches!(&{binder}, SmeltUnknown::Object(smelt_object) if smelt_object.contains_key({marker:?}))"
        ))
    }

    /// Whether no value of `left` is one of `right`, by what each is at run time.
    fn are_disjoint(&self, left: TypeId, right: TypeId) -> bool {
        let types = &self.mir.types;
        let (from, from_undefined, from_null) = peel_optional(types, left);
        let (to, to_undefined, to_null) = peel_optional(types, right);
        if from_undefined && to_undefined || from_null && to_null {
            return false;
        }
        match (types.get(from), types.get(to)) {
            (Some(Type::Union(arms)), _) => arms.iter().all(|arm| self.are_disjoint(*arm, to)),
            (_, Some(Type::Union(arms))) => arms.iter().all(|arm| self.are_disjoint(from, *arm)),
            (Some(held), Some(wanted)) => held
                .runtime_kind()
                .zip(wanted.runtime_kind())
                .is_some_and(|(one, other)| one != other),
            _ => false,
        }
    }

    /// Whether `left` and `right` are records keyed by name of which only an
    /// empty one is both: `Record<string, string>` and
    /// `Record<string, string[]>`.
    fn are_disjoint_records(&self, left: TypeId, right: TypeId) -> bool {
        let types = &self.mir.types;
        matches!(
            (types.get(left), types.get(right)),
            (Some(Type::Dict(key, held)), Some(Type::Dict(to_key, wanted)))
                if key == to_key
                    && types.get(*key) == Some(&Type::String)
                    && self.are_disjoint(*held, *wanted)
        )
    }

    /// `value`, held at the arm `member` of a union, as the array or record type
    /// `arm` that can hold the same elements, with the test whether it does.
    ///
    /// A tuple read out of an untyped array can be in another arm than the one
    /// its place names: the two say the same of the value. So can an empty
    /// array, and an empty record. `None` when no value is both.
    fn value_as_another(
        &self,
        member: TypeId,
        arm: TypeId,
    ) -> Result<Option<(Option<String>, RustExpr)>, EmitError> {
        let value = RustExpr::path("value");
        let types = &self.mir.types;
        let guard = match (types.get(member), types.get(arm)) {
            (Some(Type::List(held)), Some(Type::Tuple(wanted)))
                if wanted
                    .iter()
                    .all(|item| self.elements_may_agree(*held, *item)) =>
            {
                Some(format!("value.len() == {}", wanted.len()))
            }
            (Some(Type::Tuple(held)), Some(Type::List(wanted)))
                if held
                    .iter()
                    .all(|item| self.elements_may_agree(*item, *wanted)) =>
            {
                None
            }
            (Some(Type::Tuple(held)), Some(Type::Tuple(wanted)))
                if held.len() == wanted.len()
                    && held
                        .iter()
                        .zip(wanted)
                        .all(|(from, to)| self.elements_may_agree(*from, *to)) =>
            {
                None
            }
            (Some(Type::List(held)), Some(Type::List(wanted))) => {
                if !self.elements_may_agree(*held, *wanted) {
                    let item = self
                        .rust_type(*wanted, false, &self.render_scope().substitution())?
                        .into_string();
                    return Ok(Some((
                        Some("value.is_empty()".to_owned()),
                        RustExpr::atom(format!(
                            "SmeltList::with_id(value.id(), Vec::<{item}>::new())"
                        )),
                    )));
                }
                None
            }
            _ if self.are_disjoint_records(member, arm) => {
                return Ok(Some((
                    Some("value.len() == 0".to_owned()),
                    RustExpr::atom("SmeltRecord::with_id_from_entries(value.id, [])"),
                )));
            }
            _ => return Ok(None),
        };
        let converted = self.rendered_at_type(&value, member, arm, &self.render_scope())?;
        Ok(Some((guard, converted)))
    }

    /// Whether some value is of both element types: they are one type, or one of
    /// them is a union with an arm that agrees, or two arrays whose elements do.
    fn elements_may_agree(&self, held: TypeId, wanted: TypeId) -> bool {
        let peel = |ty| peel_optional(&self.mir.types, ty).0;
        let (from, to) = (peel(held), peel(wanted));
        if from == to {
            return true;
        }
        match (self.mir.types.get(from), self.mir.types.get(to)) {
            (Some(Type::Union(arms)), _) => {
                arms.iter().any(|arm| self.elements_may_agree(*arm, to))
            }
            (_, Some(Type::Union(arms))) => {
                arms.iter().any(|arm| self.elements_may_agree(from, *arm))
            }
            (Some(Type::List(from_item)), Some(Type::List(to_item))) => {
                self.elements_may_agree(*from_item, *to_item)
            }
            _ => false,
        }
    }

    /// Project a guarded union value into a concrete member or narrower union.
    pub(super) fn project_union_value(
        &self,
        value_text: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        if source == target && !self.call_rebinds(source) {
            return Ok(None);
        }
        let Some(source_members) = self.concrete_union_members(source) else {
            return Ok(None);
        };
        let source_name = self.union_name(source);
        // `await` over `T | Promise<T>`: every arm becomes a future of the same
        // awaited type, the promise arms as themselves and the value arms as an
        // already-resolved handle, each seen at the awaited type
        // (`false | Promise<number>` awaits to `false | number`). Falling through
        // to the single-member projection below would pick the promise arm and
        // `unreachable!` the value arm, which is a wrong value for exactly the
        // half of the union that needs no waiting -- Hono's
        // `await this.#dispatch(..)` on `Response | Promise<Response>` is that
        // shape.
        if let Some(&Type::Future(awaited)) = self.mir.types.get(target)
            && source_members
                .iter()
                .any(|member| matches!(self.mir.types.get(*member), Some(Type::Future(_))))
        {
            let held = RustExpr::atom("value");
            let arms = source_members
                .iter()
                .enumerate()
                .map(|(index, member)| {
                    let scope = self.render_scope();
                    let future = if matches!(self.mir.types.get(*member), Some(Type::Future(_))) {
                        self.rendered_at_type(&held, *member, target, &scope)?
                    } else {
                        let value = self.rendered_at_type(&held, *member, awaited, &scope)?;
                        RustExpr::chain(format!(
                            "SmeltFuture::<{}>::resolved({})",
                            self.rendered_type(awaited)?,
                            value.delimited()
                        ))
                    };
                    Ok(format!(
                        "{source_name}::M{index}(value) => {}",
                        future.delimited()
                    ))
                })
                .collect::<Result<Vec<_>, EmitError>>()?;
            return Ok(Some(RustExpr::atom(format!(
                "match {value_text} {{ {} }}",
                arms.join(", "),
                value_text = value_text.delimited()
            ))));
        }
        if let Some(flattened) = self.flattened_arms(value_text, source, target)? {
            return Ok(Some(flattened));
        }
        if let Some(target_members) = self.concrete_union_members(target) {
            let target_name = self.union_name(target);
            let one_enum = self.context.union_instance(self.mir, source).is_some()
                && source_name == target_name;
            let mut arms = Vec::new();
            // Arms only a free type parameter's run-time value converts, by
            // their place in `arms`: rendered once some other arm converts.
            let mut free_param_reads = Vec::new();
            // Arms another arm of the target takes, by their place in `arms`:
            // rendered once the whole projection is decided.
            let mut fitted = Vec::new();
            // Arms of which only some values are taken.
            let mut guarded = Vec::new();
            for (source_index, declared_member) in source_members.iter().enumerate() {
                let member = &self.call_bound_member(*declared_member);
                // One enum stores both unions, at two arguments: a variant stays
                // the variant it is, and what it holds converts.
                if one_enum && let Some(target_member) = target_members.get(source_index) {
                    let converted = self.rendered_at_type(
                        &RustExpr::path("value"),
                        *member,
                        *target_member,
                        &self.render_scope(),
                    )?;
                    arms.push(format!(
                        "{source_name}::M{source_index}(value) => {target_name}::M{source_index}({converted})",
                        converted = converted.delimited()
                    ));
                    continue;
                }
                if let Some(target_index) = target_members
                    .iter()
                    .position(|target_member| target_member == member)
                {
                    arms.push(format!(
                        "{source_name}::M{source_index}(value) => {target_name}::M{target_index}(value)"
                    ));
                    continue;
                }
                // An arm mentioning a type parameter the call binds `Erased`,
                // or a bare type-parameter arm (`T` may be any kind, so no
                // guard excludes it): its run-time value picks the target arm.
                if let Some(arm_ty) = self.arm_read_by_value(*declared_member) {
                    if self.call_arm_erased_ty(*declared_member).is_none() {
                        free_param_reads.push((arms.len(), source_index, arm_ty));
                        arms.push(String::new());
                        continue;
                    }
                    let converted = self.erased_arm_at(arm_ty, target)?;
                    arms.push(format!(
                        "{source_name}::M{source_index}(value) => {converted}",
                        converted = converted.delimited()
                    ));
                    continue;
                }
                // The same generic record at another instantiation
                // (`LazyNext<SmeltUnknown>` from an erased generic call into
                // the caller's `LazyNext<f64>`): the arm is the same source
                // type, so the value converts into it instead of being
                // treated as excluded.
                if let Some((target_index, target_member)) =
                    self.union_member_same_nominal(*member, target_members)
                {
                    let converted = self.rendered_at_type(
                        &RustExpr::path("value"),
                        *member,
                        target_member,
                        &self.render_scope(),
                    )?;
                    arms.push(format!(
                        "{source_name}::M{source_index}(value) => {target_name}::M{target_index}({converted})", converted = converted.delimited()
                    ));
                    continue;
                }
                // A subclass arm where the target has a class above it: the
                // instance is one of that class.
                if let Some((target_index, upcast)) =
                    self.upcast_into_a_member(*member, target_members)?
                {
                    arms.push(format!(
                        "{source_name}::M{source_index}(value) => {target_name}::M{target_index}({upcast})",
                        upcast = upcast.delimited()
                    ));
                    continue;
                }
                // A class arm above a class of the target: an instance of the
                // class below is that arm.
                if let Some(downcast) = self.downcast_into_a_member(*member, target)? {
                    arms.push(format!(
                        "{source_name}::M{source_index}(value) => {downcast}"
                    ));
                    continue;
                }
                // A string-keyed RECORD arm (`cond ? { .. } : SKIP_ITEM`) is
                // an object literal the target can still hold: it injects the
                // way a lone record would, through the target arms' literal
                // discriminants. Any other unmatched arm is one the program
                // narrowed away and stays excluded.
                if matches!(self.mir.types.get(*member), Some(Type::Dict(key, _)) if matches!(self.mir.types.get(*key), Some(Type::String | Type::PyStr)))
                    && let Some(injected) = self.inject_union_value(
                        &RustExpr::path("value"),
                        *member,
                        target,
                        &self.render_scope(),
                    )?
                {
                    arms.push(format!(
                        "{source_name}::M{source_index}(value) => {injected}",
                        injected = injected.delimited()
                    ));
                    continue;
                }
                // An arm of another type that TypeScript assigns to an arm of
                // the target (`{ k: "s"; w: string; note: string }` where the
                // target has a `{ k: "s"; w: string }`).
                let entered = self.entered_arms(*member, target_members)?;
                if !entered.is_empty() {
                    fitted.push((arms.len(), source_index, *member, entered));
                    arms.push(String::new());
                    continue;
                }
                for (target_index, target_member) in target_members.iter().enumerate() {
                    let Some((guard, converted)) =
                        self.value_as_another(*member, *target_member)?
                    else {
                        continue;
                    };
                    let always = guard.is_none();
                    let condition = guard.map_or_else(String::new, |test| format!(" if {test}"));
                    arms.push(format!(
                        "{source_name}::M{source_index}(value){condition} => {target_name}::M{target_index}({converted})",
                        converted = converted.delimited()
                    ));
                    if always {
                        break;
                    }
                    guarded.push(source_index);
                }
            }
            // When every converted arm is a free type parameter read by its
            // value, the whole union erased once and recovered at the target
            // is the same conversion: the caller does that. Decided before
            // those arms render, so a conversion never spelled records no
            // erasure. The same holds when the only other arms are ones that
            // fit an arm of another type, unless each converts by itself.
            let settled = arms
                .len()
                .saturating_sub(free_param_reads.len())
                .saturating_sub(fitted.len());
            let all_enter = fitted.len() == source_members.len()
                && fitted
                    .iter()
                    .all(|(_, _, _, entered)| self.converts_by_itself(entered));
            if settled == 0 && !all_enter {
                return Ok(None);
            }
            let mut open = guarded;
            for (slot, source_index, member, entered) in fitted {
                if !every_value_enters(&entered) {
                    open.push(source_index);
                }
                let converted = self.converted_arms(
                    (&source_name, source_index, member),
                    &entered,
                    |fit, value| format!("{target_name}::M{index}({value})", index = fit.index),
                )?;
                if let Some(arm) = arms.get_mut(slot) {
                    *arm = converted;
                }
            }
            for (slot, source_index, arm_ty) in free_param_reads {
                let converted = self.erased_arm_at(arm_ty, target)?;
                if let Some(arm) = arms.get_mut(slot) {
                    *arm = format!(
                        "{source_name}::M{source_index}(value) => {converted}",
                        converted = converted.delimited()
                    );
                }
            }
            let fallback = self.excluded_union_arms(
                source,
                source_members,
                |index| {
                    let pattern = format!("{source_name}::M{index}(");
                    !open.contains(&index) && arms.iter().any(|arm| arm.starts_with(&pattern))
                },
                target,
            )?;
            return Ok(Some(RustExpr::atom(format!(
                "match {value_text} {{ {}{fallback} }}",
                arms.join(", "),
                value_text = value_text.delimited()
            ))));
        }
        // A union of functions called through the one signature their
        // shared parameters give (`Sync | Later` called as `(input: string)
        // => string | Promise<string>`, see the frontend's
        // `shared_parameters_call_signature`): whichever arm the value holds
        // converts to that signature, its answer injected into the result
        // union. No arm is excluded.
        if let Some(Type::Function(target_function)) = self.mir.types.get(target)
            && source_members.iter().all(|member| {
                matches!(
                    self.mir.types.get(*member),
                    Some(Type::Function(arm)) if arm.params == target_function.params
                        && arm.rest == target_function.rest
                )
            })
        {
            let arms = source_members
                .iter()
                .enumerate()
                .map(|(index, member)| {
                    let converted = self.rendered_at_type(
                        &RustExpr::path("value"),
                        *member,
                        target,
                        &self.render_scope(),
                    )?;
                    Ok(format!(
                        "{source_name}::M{index}(value) => {converted}",
                        converted = converted.delimited()
                    ))
                })
                .collect::<Result<Vec<_>, EmitError>>()?;
            return Ok(Some(RustExpr::atom(format!(
                "match {value_text} {{ {} }}",
                arms.join(", "),
                value_text = value_text.delimited()
            ))));
        }
        // Every arm that is the target: itself, or a callee arm at the
        // bindings of the call whose result this is (`run<T>(..): T | number`
        // at `T = number` gives two `f64` arms).
        let matching = source_members
            .iter()
            .enumerate()
            .filter(|(_, member)| self.call_bound_member(**member) == target)
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        // An arm of a class below the target is the target too.
        let mut upcasts = Vec::new();
        for (index, member) in source_members.iter().enumerate() {
            if !matching.contains(&index)
                && let Some(upcast) = self.upcast_member(self.call_bound_member(*member), target)?
            {
                upcasts.push((index, upcast));
            }
        }
        let is_upcast = |index: usize| upcasts.iter().any(|(found, _)| *found == index);
        // An arm of another type TypeScript assigns to the target.
        let fitted = source_members
            .iter()
            .enumerate()
            .filter(|(index, member)| {
                !matching.contains(index)
                    && !is_upcast(*index)
                    && self.arm_read_by_value(**member).is_none()
            })
            .map(|(index, declared)| {
                let member = self.call_bound_member(*declared);
                Ok((index, member, self.entered_arms(member, &[target])?))
            })
            .filter(|found| !matches!(found, Ok((_, _, entered)) if entered.is_empty()))
            .collect::<Result<Vec<_>, EmitError>>()?;
        let is_fitted = |index: usize| {
            fitted
                .iter()
                .any(|(found, _, entered)| *found == index && every_value_enters(entered))
        };
        let all_enter = fitted.len() == source_members.len()
            && fitted
                .iter()
                .all(|(_, _, entered)| self.converts_by_itself(entered));
        // No arm is the target, and none holds the erased carrier
        // (`Self::call_arm_erased_ty`): the only arms that could convert are
        // free type parameters read by their value, so the caller erases the
        // whole union and recovers the target once, the same conversion.
        // Decided before the target is rendered: rendering an erased target
        // records its erasure at this caller, for a conversion that never
        // spells it.
        if matching.is_empty()
            && upcasts.is_empty()
            && !all_enter
            && source_members
                .iter()
                .all(|member| self.call_arm_erased_ty(*member).is_none())
        {
            return Ok(None);
        }
        // Arms holding the erased carrier read the target back from their
        // run-time value, and so does a free type-parameter arm a guard
        // narrowed past. At an erased target the caller erases the whole
        // union instead (`into_smelt_unknown`), which every arm reaches the
        // same way.
        let target_erased = self.renders_erased(target)?;
        let call_erased = source_members
            .iter()
            .enumerate()
            .filter(|(index, member)| {
                !matching.contains(index)
                    && !is_upcast(*index)
                    && if target_erased {
                        self.call_arm_erased_ty(**member).is_some()
                    } else {
                        self.arm_read_by_value(**member).is_some()
                    }
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        // Once some arm is taken, at an erased target (`pick<T>(..): T |
        // string` called with an `any`, so TypeScript types the result `any`
        // or `string | any`, which renders as the carrier) every other arm
        // erases into it too: none is one the program narrowed away.
        let erased = if target_erased {
            (0..source_members.len())
                .filter(|index| !matching.contains(index))
                .collect::<Vec<_>>()
        } else {
            call_erased
        };
        let recovered = |index: usize| -> Result<String, EmitError> {
            let member = source_members.get(index).copied().unwrap_or(target);
            let arm_ty = match self.arm_read_by_value(member) {
                Some(arm_ty) => arm_ty,
                None => self.call_bound_member(member),
            };
            Ok(self.erased_arm_at(arm_ty, target)?.delimited().to_owned())
        };
        // Python's numeric tower at a `float` slot: an `int | float` value
        // stored where a `float` is declared holds a `float`, its `int`
        // member widened (`docs/design/python-numeric-tower.md`). `int` is
        // `SmeltPyInt`, which only Python crates have.
        let widened = if matches!(self.mir.types.get(target), Some(Type::Float)) {
            source_members
                .iter()
                .enumerate()
                .filter(|(_, member)| matches!(self.mir.types.get(**member), Some(Type::PyInt)))
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let fitted_arms = fitted
            .iter()
            .filter(|(index, ..)| !erased.contains(index))
            .map(|(index, member, entered)| {
                self.converted_arms((&source_name, *index, *member), entered, |_, value| {
                    value.to_owned()
                })
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        let erased_arms = erased
            .iter()
            .map(|index| {
                Ok(format!(
                    "{source_name}::M{index}(value) => {}",
                    recovered(*index)?
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        // An array or an empty record that the untyped value it was read from put in
        // another arm.
        let mut others = Vec::new();
        let mut always_other = Vec::new();
        for (index, member) in source_members.iter().enumerate() {
            if matching.contains(&index)
                || widened.contains(&index)
                || is_upcast(index)
                || is_fitted(index)
                || erased.contains(&index)
            {
                continue;
            }
            if let Some((guard, converted)) =
                self.value_as_another(self.call_bound_member(*member), target)?
            {
                if guard.is_none() {
                    always_other.push(index);
                }
                others.push(format!(
                    "{source_name}::M{index}(value){guard} => {converted}",
                    guard = guard.map_or_else(String::new, |test| format!(" if {test}")),
                    converted = converted.delimited()
                ));
            }
        }
        let arms = matching
            .iter()
            .map(|index| format!("{source_name}::M{index}(value) => value"))
            .chain(
                widened
                    .iter()
                    .map(|index| format!("{source_name}::M{index}(value) => value.to_f64_lossy()")),
            )
            .chain(upcasts.iter().map(|(index, upcast)| {
                format!("{source_name}::M{index}(value) => {}", upcast.delimited())
            }))
            .chain(fitted_arms)
            .chain(erased_arms)
            .chain(others)
            .collect::<Vec<_>>()
            .join(", ");
        let fallback = self.excluded_union_arms(
            source,
            source_members,
            |index| {
                matching.contains(&index)
                    || widened.contains(&index)
                    || is_upcast(index)
                    || is_fitted(index)
                    || erased.contains(&index)
                    || always_other.contains(&index)
            },
            target,
        )?;
        Ok(Some(RustExpr::atom(format!(
            "match {value_text} {{ {arms}{fallback} }}",
            value_text = value_text.delimited()
        ))))
    }

    /// The match arms of a union value the projection to `target` excludes
    /// (every arm `covered` rejects), each throwing JavaScript's `TypeError`
    /// through `smelt_throw_union_arm` with the target's and the arm's
    /// JavaScript type names. Empty when every arm is covered.
    ///
    /// One excluded arm is named in place. Several share an arm that asks the
    /// value for its name ([`Self::union_arm_names`]): a `switch` over n arms
    /// projects n times, and would otherwise spell n - 1 names in each.
    ///
    /// Every projection of a union spells its excluded arms here. A narrowing
    /// the program proved never reaches them; a cast nothing proved does (a
    /// record field a callee merged a value of another type into, still read
    /// at the type TypeScript declares), and the program can catch the error
    /// as it would the one JavaScript throws at the value's first use.
    pub(super) fn excluded_union_arms(
        &self,
        source: TypeId,
        source_members: &[TypeId],
        covered: impl Fn(usize) -> bool,
        target: TypeId,
    ) -> Result<String, EmitError> {
        let mut excluded = source_members
            .iter()
            .enumerate()
            .filter(|(index, _)| !covered(*index));
        let Some((index, member)) = excluded.next() else {
            return Ok(String::new());
        };
        self.context.note_emitted_need(Need::UnionArmExcluded);
        let expected_name = self.js_type_name(target);
        let expected = expected_name.escape_default();
        if excluded.next().is_some() {
            self.union_arm_names(source, source_members)?;
            return Ok(format!(
                ", smelt_excluded => smelt_throw_union_arm(\"{expected}\", smelt_excluded.{UNION_ARM_NAME}())"
            ));
        }
        let actual_name = self.js_type_name(*member);
        Ok(format!(
            ", {}::M{index}(_) => smelt_throw_union_arm(\"{expected}\", \"{}\")",
            self.union_name(source),
            actual_name.escape_default()
        ))
    }

    /// Mints the method of the generated enum of `stored` that answers the
    /// JavaScript type name of the arm a value holds.
    fn union_arm_names(&self, stored: TypeId, members: &[TypeId]) -> Result<(), EmitError> {
        let instance = self.context.union_instance(self.mir, stored);
        let union = instance.map_or(stored, |of| of.generic);
        let minted = &self.context.minted.union_arm_names;
        if minted.borrow().contains_key(&union.0) {
            return Ok(());
        }
        let params = self.union_listed_params(union)?;
        let generics = if params.is_empty() {
            String::new()
        } else {
            format!("<{}>", params.join(", "))
        };
        let names = members
            .iter()
            .enumerate()
            .map(|(index, member)| {
                format!(
                    "Self::M{index}(_) => \"{}\"",
                    self.js_type_name(*member).escape_default()
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let method = format!(
            "impl{generics} {}{generics} {{\n    /// The JavaScript type name of the value held.\n    pub(crate) const fn {UNION_ARM_NAME}(&self) -> &'static str {{ match self {{ {names} }} }}\n}}\n",
            self.union_name(union)
        );
        minted.borrow_mut().insert(union.0, method);
        Ok(())
    }

    /// The JavaScript name of what a value of `ty` is, for an error message:
    /// its `typeof` answer, `array` for a list, `null` or `undefined` for an
    /// absence, and the arms of a union or optional joined with ` | `.
    pub(super) fn js_type_name(&self, ty: TypeId) -> String {
        match self.mir.types.get(ty) {
            Some(Type::Union(members)) => members
                .iter()
                .map(|member| self.js_type_name(*member))
                .collect::<Vec<_>>()
                .join(" | "),
            Some(Type::Optional(inner, absence)) => {
                format!("{} | {}", self.js_type_name(*inner), absence.js_text())
            }
            Some(Type::None(absence)) => absence.js_text().to_owned(),
            // A declared class or interface by its source name; a record the
            // compiler named for an object literal is just an object.
            Some(Type::Class { name, .. })
                if let Some(source) = self.mir.symbols.get(*name)
                    && !source.starts_with("Smelt")
                    && !source.starts_with("__") =>
            {
                source.to_owned()
            }
            Some(other) => match other.runtime_kind() {
                Some(smelt_hir::UnknownKind::Array) => "array".to_owned(),
                Some(kind) => kind.typeof_name().to_owned(),
                None => "value".to_owned(),
            },
            None => "value".to_owned(),
        }
    }

    /// Emit a discriminant check for concrete union members of one JS kind.
    pub(super) fn concrete_union_tag_check(
        &self,
        value_text: &RustExpr,
        union_ty: TypeId,
        kind: smelt_hir::UnknownKind,
    ) -> Result<Option<String>, EmitError> {
        let Some(members) = self.concrete_union_members(union_ty) else {
            return Ok(None);
        };
        let union_enum_name = self.union_name(union_ty);
        let patterns = members
            .iter()
            .enumerate()
            .filter(|(_, member)| self.union_member_matches_kind(**member, kind))
            .map(|(index, _)| format!("{union_enum_name}::M{index}(_)"))
            .collect::<Vec<_>>();
        // A type-parameter arm (`T` of `T | [string, unknown]`) may hold a
        // value of any kind, so its value answers: `Array.isArray(p)` is true
        // for a `T` that is an array, as in JavaScript, not only for the
        // tuple arm.
        let erased_arm = RustExpr::atom("smelt_arm.clone().into_smelt_unknown()");
        let mut dynamic = Vec::new();
        for (index, member) in members.iter().enumerate() {
            if matches!(self.mir.types.get(*member), Some(Type::TypeParam { .. })) {
                let check = self.tag_check_raw(&erased_arm, kind)?;
                dynamic.push(format!("{union_enum_name}::M{index}(smelt_arm) => {check}"));
            }
        }
        if !dynamic.is_empty() {
            let fixed = if patterns.is_empty() {
                String::new()
            } else {
                format!("{} => true, ", patterns.join(" | "))
            };
            return Ok(Some(format!(
                "match &{value_text} {{ {fixed}{}, _ => false }}",
                dynamic.join(", "),
                value_text = value_text.delimited()
            )));
        }
        Ok(Some(if patterns.is_empty() {
            "false".to_owned()
        } else {
            format!(
                "matches!({value_text}, {})",
                patterns.join(" | "),
                value_text = value_text.delimited()
            )
        }))
    }

    /// Renders [`Rvalue::UnionArmTest`]: whether a concrete union value holds
    /// one of `arms` (`matches!(x, SmeltUnion3::M0(_) | SmeltUnion3::M2(_))`),
    /// or, for an optional, whether it is absent (`None` among `arms`) or
    /// present with a passing payload.
    pub(super) fn union_arm_test_expr(
        &self,
        value: &Operand,
        arms: &[TypeId],
    ) -> Result<RustExpr, EmitError> {
        let value_ty = self.operand_ty(value)?;
        // `matches!` with `_` payloads and `is_some`/`as_ref` only borrow.
        let text = self.operand_borrow_expr(value)?;
        let none_passes = arms
            .iter()
            .any(|arm| matches!(self.mir.types.get(*arm), Some(Type::None(_))));
        let (payload_ty, optional) = match self.mir.types.get(value_ty) {
            Some(Type::Optional(inner, _)) => (*inner, true),
            _ => (value_ty, false),
        };
        let payload_check = |payload: &RustExpr| -> Result<String, EmitError> {
            if arms.contains(&payload_ty) {
                return Ok("true".to_owned());
            }
            // A union stored erased (an arm is a type parameter of the class) is
            // told by the shape of the value.
            if let Some(Type::Union(_)) = self.mir.types.get(payload_ty)
                && self.concrete_union_members(payload_ty).is_none()
            {
                let tests = arms
                    .iter()
                    .map(|arm| self.erased_shape_test(*arm, "smelt_held", 0))
                    .collect::<Vec<_>>();
                return Ok(format!(
                    "{{ let smelt_held = &{}; {} }}",
                    payload.tight(),
                    tests.join(" || ")
                ));
            }
            let members = self.concrete_union_members(payload_ty).ok_or_else(|| {
                EmitError::new("a union arm test needs a concrete union or an optional")
            })?;
            let union_enum_name = self.union_name(payload_ty);
            let patterns = members
                .iter()
                .enumerate()
                .filter(|(_, member)| arms.contains(member))
                .map(|(index, _)| format!("{union_enum_name}::M{index}(_)"))
                .collect::<Vec<_>>();
            Ok(if patterns.is_empty() {
                "false".to_owned()
            } else {
                format!(
                    "matches!({}, {})",
                    payload.delimited(),
                    patterns.join(" | ")
                )
            })
        };
        if !optional {
            return Ok(RustExpr::atom(payload_check(&text)?));
        }
        let present = payload_check(&RustExpr::path("smelt_value"))?;
        let check = match (none_passes, present.as_str()) {
            (true, "true") => "true".to_owned(),
            (false, "true") => format!("{}.is_some()", text.tight()),
            (true, "false") => format!("{}.is_none()", text.tight()),
            (false, "false") => "false".to_owned(),
            (true, _) => format!(
                "{}.as_ref().is_none_or(|smelt_value| {present})",
                text.tight()
            ),
            (false, _) => format!(
                "{}.as_ref().is_some_and(|smelt_value| {present})",
                text.tight()
            ),
        };
        Ok(RustExpr::atom(check))
    }

    /// Return the `SmeltUnknown` variant pattern a concrete member reconstructs from.
    ///
    /// Reconstruction (`from_smelt_unknown`) routes an erased value to the union
    /// arm whose runtime JavaScript category matches, so each member maps to the
    /// `SmeltUnknown` discriminant its values carry at runtime.
    fn union_member_unknown_pattern(&self, member: TypeId) -> &'static str {
        use smelt_hir::UnknownKind as Kind;

        match self.mir.types.get(member).and_then(Type::runtime_kind) {
            Some(Kind::Bool) => "SmeltUnknown::Bool(_)",
            Some(Kind::Number) => "SmeltUnknown::Number(_)",
            Some(Kind::BigInt) => "SmeltUnknown::BigInt(_)",
            Some(Kind::String) => "SmeltUnknown::String(_)",
            Some(Kind::Function) => "SmeltUnknown::Function(_)",
            Some(Kind::Array) => "SmeltUnknown::Array(_)",
            Some(Kind::Promise) => "SmeltUnknown::Promise(_)",
            Some(Kind::Object) => "SmeltUnknown::Object(_)",
            Some(Kind::Symbol | Kind::Null | Kind::Undefined) | None => {
                "SmeltUnknown::Null | SmeltUnknown::Undefined"
            }
        }
    }

    /// Build the body of a union's `from_smelt_unknown` reconstruction.
    ///
    /// Erased values (object-field reads, erased returns, nullish-coalescing
    /// defaults) reach a concrete-union destination and must be projected back
    /// into the matching tagged variant. Each present value is routed by its
    /// runtime discriminant to the member sharing that JavaScript category, then
    /// extracted into the member's concrete Rust storage. The final member is the
    /// total fallback so the reconstruction is exhaustive (tsc has already proven
    /// the value inhabits the union).
    /// The runtime tag is only a discriminator when the arms disagree about it.
    /// Two object-shaped arms share `SmeltUnknown::Object(_)`, and in source
    /// order the FIRST of them therefore claimed every object -- and its
    /// extraction then retyped the recovered value's leaves to that arm's field
    /// types, so an `A & B`-shaped value forced into arm `A` came back with
    /// `age: 36` rewritten as the string `"36"`. Silent data corruption, not a
    /// mis-typing.
    ///
    /// So ambiguous arms are ordered by how much evidence their guard actually
    /// checks: an arm with a structural key check (a class, whose declared
    /// fields are known) is tried before one with only the shared tag, and
    /// among the rest an arm whose extraction is lossless -- a record or list of
    /// erased values, which keeps every leaf as it arrived -- is preferred over
    /// one that would retype. That makes "no arm matched" resolve to keeping the
    /// erased value rather than to rewriting it.
    /// Build the `from_smelt_unknown` body with the enum's own type parameters
    /// spellable.
    ///
    /// A member that mentions one of them cannot be rebuilt field by field here:
    /// the recovery is written against concrete field types, and `T` has none
    /// until the enum is instantiated. It delegates to that member's own
    /// `SmeltFromUnknown` instead, which the enum's `impl` bound already
    /// requires of every declared parameter — so `ResponseInit<T>` recovers
    /// through `ResponseInit`'s implementation with `T`'s recovery inside it,
    /// rather than through a field-by-field rebuild that assumed
    /// `Option<SmeltUnknown>` where the struct declares `Option<T>` (E0308).
    /// Members that mention no parameter keep the field-by-field recovery
    /// unchanged, so every non-generic union emits exactly the bytes it did --
    /// a non-generic union declares no parameters, so `substitution.spells`
    /// answers `false` for every member and this reduces to the original body.
    pub(super) fn union_from_smelt_unknown_body_in_scope(
        &self,
        members: &[TypeId],
        member_scope: &HashSet<Symbol>,
    ) -> Result<String, EmitError> {
        let substitution = &TypeSubstitution::callee_emission(member_scope);
        let order = self.union_recovery_order(members);
        let mut body = String::new();
        // A modeled host class (a `ReadableStream` body, a `Blob`, a typed
        // array) erases to an object whose ORIGIN slot holds the live value,
        // and all of them share the `Object` tag, so the tag guards below cannot
        // tell them apart: the first object arm caught every one, and Hono's
        // `new Response(res.body)` rebuilt the body as an empty typed array.
        // The origin's Rust type decides exactly, so those arms are asked first
        // and hand back the original value. Anything without an origin falls
        // through to the guards unchanged.
        for (index, &member) in members.iter().enumerate() {
            let Some(Type::Class { name, .. }) = self.mir.types.get(member) else {
                continue;
            };
            let host_adapter = crate::stdlib::stdlib_class_of_class_symbol(self.mir, *name)
                .is_some_and(smelt_stdlib::StdlibClass::erases_through_adapter);
            let shares_tag = members.iter().enumerate().any(|(other, ty)| {
                other != index
                    && self.union_member_unknown_pattern(*ty)
                        == self.union_member_unknown_pattern(member)
            });
            if !host_adapter || !shares_tag {
                continue;
            }
            let member_text = self.rust_type(member, false, substitution)?.into_string();
            body.push_str(&self.carrier_format(self.carrier()?, format_args!(
                "        if let SmeltUnknown::Object(smelt_host) = &value {{ if let Some(smelt_origin) = smelt_host.smelt_origin::<{member_text}>() {{ return Self::M{index}(smelt_origin); }} }}\n"
            )));
        }
        for (position, &index) in order.iter().enumerate() {
            let Some(&member) = members.get(index) else {
                continue;
            };
            let mut member_params = Vec::new();
            self.collect_union_type_params(member, &mut member_params)?;
            // A callable member has no `SmeltFromUnknown` impl (an
            // `Rc<dyn Fn>` is rebuilt as an adapter closure around the erased
            // function), so it takes the value-extraction path rendered in the
            // enum's own scope, which spells its parameters like the trait
            // path does.
            let is_callable = matches!(self.mir.types.get(member), Some(Type::Function(_)));
            let extracted = if is_callable {
                self.extract_rendered(
                    &RustExpr::path("value"),
                    member,
                    &RenderScope::lexical(member_scope.clone()),
                )?
            } else if member_params
                .iter()
                .any(|param| substitution.spells(*param))
            {
                let member_text = self.rust_type(member, false, substitution)?.into_string();
                RustExpr::loose(self.carrier_format(
                    self.carrier()?,
                    format_args!("<{member_text} as SmeltFromUnknown>::smelt_from_unknown(value)"),
                ))
            } else {
                self.extract_rendered(&RustExpr::path("value"), member, &self.render_scope())?
            };
            if Some(position) == order.len().checked_sub(1) {
                body.push_str(&format!(
                    "        Self::M{index}({extracted})\n",
                    extracted = extracted.delimited()
                ));
            } else {
                let pattern = self.union_member_unknown_pattern(member);
                let guard =
                    match self.union_member_structural_guard(member, members, index, "value") {
                        Some(structural) => format!("matches!(value, {pattern}) && {structural}"),
                        None => format!("matches!(value, {pattern})"),
                    };
                body.push_str(&format!(
                    "        if {guard} {{ return Self::M{index}({extracted}); }}\n",
                    extracted = extracted.delimited()
                ));
            }
        }
        Ok(body)
    }

    /// Order the member indexes by how much evidence their recovery guard has.
    ///
    /// Arms whose runtime tag is unique to them keep source order — the tag
    /// alone decides, so nothing is ambiguous. Arms that share a tag with
    /// another arm are ranked: structurally checkable first, then lossless
    /// (nothing is retyped when this arm is the one that catches the value),
    /// then the remainder. The last entry becomes the unconditional fallback.
    ///
    /// An arm with no runtime tag of its own (a type parameter, `T` of `T |
    /// Promise<T>` or `T | string`) can hold a value of any tag, so it is the
    /// fallback: every tagged arm is asked first, and what none claims is the
    /// `T`. Asked first, it would claim only `null`/`undefined` and leave a
    /// `T` value to whichever tagged arm came last, recovering a number as a
    /// promise already fulfilled with it.
    fn union_recovery_order(&self, members: &[TypeId]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..members.len()).collect();
        let tag_of = |index: usize| {
            members
                .get(index)
                .map(|member| self.union_member_unknown_pattern(*member))
        };
        let shares_tag = |index: usize| {
            (0..members.len()).any(|other| other != index && tag_of(other) == tag_of(index))
        };
        order.sort_by_key(|&index| {
            let Some(&member) = members.get(index) else {
                return (u8::MAX, index);
            };
            if self
                .mir
                .types
                .get(member)
                .is_some_and(|ty| matches!(ty, Type::TypeParam { .. }))
            {
                return (u8::MAX - 1, index);
            }
            if !shares_tag(index) {
                return (0_u8, index);
            }
            let rank = if self
                .union_member_structural_guard(member, members, index, "value")
                .is_some()
            {
                1
            } else if self.union_member_extraction_is_lossless(member) {
                2
            } else {
                3
            };
            (rank, index)
        });
        order
    }

    /// Renders one test of a union arm's structural guard.
    ///
    /// A guard's text both decides (does this arm have a guard at all?) and is
    /// emitted inside the union's `from_smelt_unknown` recovery, whose own
    /// emitter holds the carrier. So it records the carrier use for the generic
    /// trial, as [`Self::carrier_format`] does, without asking for the
    /// `CarrierUse` proof a decision-only render has no reason to hold.
    fn guard_format(&self, template: std::fmt::Arguments<'_>) -> String {
        self.context.note_carrier_use();
        template.to_string()
    }

    /// Build a structural guard that separates `member` from the arms it shares
    /// a runtime tag with, if its declared shape allows one.
    ///
    /// Two shapes carry enough static evidence to discriminate:
    ///
    /// * a TUPLE states its arity, so a length test decides — used when no
    ///   same-tag sibling has the same arity;
    /// * a CLASS states its field names, so key presence decides — the guard
    ///   asserts every field this arm declares that at least one same-tag
    ///   sibling does not.
    ///
    /// Everything else returns `None`: a record is `Dict(String, V)` and states
    /// no keys, a list states no length, so there is nothing to test. Those arms
    /// still recover on the tag alone, which is all their type supports.
    fn union_member_structural_guard(
        &self,
        member: TypeId,
        members: &[TypeId],
        index: usize,
        binder: &str,
    ) -> Option<String> {
        let tag = self.union_member_unknown_pattern(member);
        let siblings = members
            .iter()
            .enumerate()
            .filter(|(other, ty)| *other != index && self.union_member_unknown_pattern(**ty) == tag)
            .map(|(_, ty)| *ty)
            .collect::<Vec<_>>();
        if siblings.is_empty() {
            return None;
        }
        // A TUPLE's arity is part of its type, so when tag-sharing siblings
        // disagree on length the length IS the discriminant — the same kind of
        // static evidence the class branch below gets from field names.
        //
        // Without this, `Pair | Triple` (both `[string, number, ...]`, so both
        // tagged `SmeltUnknown::Array`) recovered on the tag alone: the first
        // arm won every time, and `table['b'] = ['y', 2, true]` came back as the
        // 2-tuple with its third element silently dropped —
        // `['y',2,true].length` answered 2 where Node answers 3, with nothing
        // reported. Only emitted when no tag-sharing sibling has the same
        // arity, so the check is decisive rather than merely narrowing.
        if let Some(Type::Tuple(items)) = self.mir.types.get(member) {
            let arity = items.len();
            let ambiguous = siblings.iter().any(|sibling| {
                matches!(self.mir.types.get(*sibling), Some(Type::Tuple(other)) if other.len() == arity)
            });
            return if ambiguous {
                self.tuple_element_kind_guard(items, &siblings, binder)
            } else {
                Some(self.guard_format(format_args!(
                    "(matches!(&{binder}, SmeltUnknown::Array(smelt_arms) if smelt_arms.len() == {arity}))"
                )))
            };
        }
        if let Some(Type::List(item)) = self.mir.types.get(member) {
            return self.list_element_guard(*item, &siblings, binder);
        }
        if let Some(Type::Dict(_, value)) = self.mir.types.get(member) {
            return self.record_value_guard(*value, &siblings, binder);
        }
        let Some(Type::Class { name, .. }) = self.mir.types.get(member) else {
            return None;
        };
        if let Some(interface) = self.mir.interface_named(*name) {
            return self.interface_member_structural_guard(interface, &siblings, binder);
        }
        let fields = crate::classes::find_class(self.mir, *name).map(|class| {
            class
                .fields
                .iter()
                .filter_map(|field| self.symbol_name(field.name).ok())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })?;
        let distinguishing = fields
            .into_iter()
            .filter(|field| {
                siblings
                    .iter()
                    .any(|sibling| !self.union_member_has_field(*sibling, field))
            })
            .map(|field| {
                self.guard_format(format_args!(
                    "matches!(&{binder}, SmeltUnknown::Object(smelt_map) if smelt_map.contains_key({field:?}))"
                ))
            })
            .collect::<Vec<_>>();
        if distinguishing.is_empty() {
            None
        } else {
            Some(format!("({})", distinguishing.join(" && ")))
        }
    }

    /// The guard of a list arm that shares the array tag with sibling list
    /// arms (`{ other: boolean }[] | ({ some: string } | string)[]`): every
    /// element passes the guard this arm's ITEM type has against the sibling
    /// arms' item types (a union item contributes each of its members), so the
    /// arm claims an array only when its elements are of its kind. An empty
    /// array passes every arm, and every arm reads it alike.
    ///
    /// `None` when the item type has no structural guard against those items:
    /// the arm then recovers on its tag, as before. Without it the first list
    /// arm claimed every array and its element conversion demanded fields the
    /// elements do not have (ts-pattern's exhaustive `lists` spec threw
    /// `expected boolean, got undefined at ...[0].other`).
    ///
    /// `binder` is the expression of type `SmeltUnknown` the guard tests; the
    /// element guard tests the closure's own `smelt_element` binder, passed
    /// down rather than substituted into rendered text, so a nested list guard
    /// or a string literal that happens to spell `&value,` is never rewritten.
    fn list_element_guard(
        &self,
        item: TypeId,
        siblings: &[TypeId],
        binder: &str,
    ) -> Option<String> {
        let mut items = vec![item];
        for sibling in siblings {
            let Some(Type::List(other)) = self.mir.types.get(*sibling) else {
                continue;
            };
            match self.mir.types.get(*other) {
                Some(Type::Union(members)) => items.extend(members.iter().copied()),
                _ => items.push(*other),
            }
        }
        if items.len() < 2 {
            return None;
        }
        // Each element is tested under the reserved closure binder, so no
        // program local can shadow it.
        let element_guard = self.collection_element_guard(item, &items)?;
        Some(self.guard_format(format_args!(
            "(matches!(&{binder}, SmeltUnknown::Array(smelt_items) if smelt_items.clone().into_vec().into_iter().all(|smelt_element| {element_guard})))"
        )))
    }

    /// The guard of a string-keyed record arm that shares the object tag with
    /// sibling record arms (`Record<string, string> | Record<string, number>`):
    /// every property value passes the guard this arm's VALUE type has against
    /// the sibling records' value types, exactly as [`Self::list_element_guard`]
    /// does for list items. An empty object passes every arm, and every arm
    /// reads it alike.
    ///
    /// `None` when a sibling is not a record or the value type has no decisive
    /// guard: the arm then recovers on its tag, as before. Without it the first
    /// record arm claimed every object and its value conversion retyped the
    /// leaves: Hono's `RegExpRouter` result `['label', { id: 1 }]`, read through
    /// `[string, ParamIndexMap] | [string, Params]`, came back as
    /// `{ id: '1' }`, and a later narrowing to the number record panicked.
    fn record_value_guard(
        &self,
        value: TypeId,
        siblings: &[TypeId],
        binder: &str,
    ) -> Option<String> {
        let mut values = vec![value];
        for sibling in siblings {
            let Some(Type::Dict(_, other)) = self.mir.types.get(*sibling) else {
                return None;
            };
            match self.mir.types.get(*other) {
                Some(Type::Union(members)) => values.extend(members.iter().copied()),
                _ => values.push(*other),
            }
        }
        let element_guard = self.collection_element_guard(value, &values)?;
        Some(self.guard_format(format_args!(
            "(matches!(&{binder}, SmeltUnknown::Object(smelt_fields) if smelt_fields.values().into_iter().all(|smelt_element| {element_guard})))"
        )))
    }

    /// The test one element of a collection arm (a list item, a record value)
    /// must pass to belong to `item` rather than to the other element types
    /// in `items` (`items[0]` is `item`), spelled against the reserved
    /// `smelt_element` binder.
    ///
    /// The runtime tag decides alone when no other element type shares it
    /// (`string` against `number`); a shared tag needs `item`'s structural
    /// guard on top. `None` when neither decides, or when `item` has no runtime
    /// kind of its own (a type parameter, an erased value), whose values can
    /// carry any tag.
    fn collection_element_guard(&self, item: TypeId, items: &[TypeId]) -> Option<String> {
        self.mir.types.get(item).and_then(Type::runtime_kind)?;
        let pattern = self.union_member_unknown_pattern(item);
        let shared = items
            .iter()
            .skip(1)
            .any(|other| self.union_member_unknown_pattern(*other) == pattern);
        if !shared {
            return Some(format!("matches!(smelt_element, {pattern})"));
        }
        let structural = self.union_member_structural_guard(item, items, 0, "smelt_element")?;
        Some(format!(
            "matches!(smelt_element, {pattern}) && {structural}"
        ))
    }

    /// The guard of a tuple arm that shares its arity with a tag-sharing
    /// sibling: the arity plus the runtime kind of each element whose kind its
    /// type fixes (`[1, number] | ['two', string] | [3, boolean]`), emitted
    /// only when it is decisive, i.e. every same-arity sibling disagrees with
    /// this arm on some fixed element kind. Otherwise the arms cannot be told
    /// apart at run time and the arm keeps recovering on its tag.
    ///
    /// Without it the first tuple arm claimed every array of that length, and
    /// its extraction retyped the elements: `['two', 'x']` recovered into
    /// `[1, number]` read `[null, null]` (ts-pattern's tuple-union specs).
    fn tuple_element_kind_guard(
        &self,
        items: &[TypeId],
        siblings: &[TypeId],
        binder: &str,
    ) -> Option<String> {
        let fixed = |ty: TypeId| {
            let pattern = self.union_member_unknown_pattern(ty);
            (pattern != "SmeltUnknown::Null | SmeltUnknown::Undefined").then_some(pattern)
        };
        let kinds = items.iter().map(|item| fixed(*item)).collect::<Vec<_>>();
        let same_arity = siblings
            .iter()
            .filter_map(|sibling| match self.mir.types.get(*sibling) {
                Some(Type::Tuple(other)) if other.len() == items.len() => Some(other.as_slice()),
                _ => None,
            })
            .collect::<Vec<_>>();
        // Where both elements have the same runtime kind, the element's own
        // structural guard can still separate them (`[string, Record<string,
        // number>] | [string, Record<string, string>]`, Hono's RegExpRouter
        // result): the element test then checks the shape, not just the kind.
        let shape_guard = |index: usize, others: &[TypeId]| {
            let item = *items.get(index)?;
            let mut elements = vec![item];
            for other in others {
                match self.mir.types.get(*other) {
                    Some(Type::Union(members)) => elements.extend(members.iter().copied()),
                    _ => elements.push(*other),
                }
            }
            let pattern = self.union_member_unknown_pattern(item);
            let shares_kind = elements
                .iter()
                .skip(1)
                .any(|other| self.union_member_unknown_pattern(*other) == pattern);
            shares_kind
                .then(|| self.collection_element_guard(item, &elements))
                .flatten()
        };
        let decisive = same_arity.iter().all(|other| {
            other
                .iter()
                .zip(&kinds)
                .enumerate()
                .any(
                    |(index, (other_item, kind))| match (kind, fixed(*other_item)) {
                        (Some(mine), Some(theirs)) if *mine != theirs => true,
                        (Some(_), Some(_)) => shape_guard(index, &[*other_item]).is_some(),
                        _ => false,
                    },
                )
        });
        if !decisive {
            return None;
        }
        let arity = items.len();
        let element_tests = kinds
            .iter()
            .enumerate()
            .filter_map(|(index, kind)| {
                let others = same_arity
                    .iter()
                    .filter_map(|other| other.get(index).copied())
                    .collect::<Vec<_>>();
                if let Some(shape) = shape_guard(index, &others) {
                    return Some(format!(
                        " && smelt_arms.get({index}).is_some_and(|smelt_element| {shape})"
                    ));
                }
                kind.map(|element_kind| {
                    format!(" && matches!(smelt_arms.get({index}), Some({element_kind}))")
                })
            })
            .collect::<String>();
        Some(self.guard_format(format_args!(
            "(matches!(&{binder}, SmeltUnknown::Array(smelt_arms) if smelt_arms.len() == {arity}{element_tests}))"
        )))
    }

    /// The structural guard of an object-shaped (interface) union arm.
    ///
    /// An interface states two kinds of evidence a runtime object can be
    /// tested against:
    ///
    /// * a REQUIRED field that some same-tag sibling does not declare (key
    ///   presence, as for classes);
    /// * a required field whose type is a LITERAL (`hasNext: false`,
    ///   `kind: "circle"`), recorded by the frontend as
    ///   [`smelt_hir::FieldDecodeFacts::literals`] because HIR stores the field
    ///   as its primitive. It discriminates against a sibling that declares
    ///   the same field with disjoint literals.
    ///
    /// The guard is the conjunction of every such test. Each one is a
    /// necessary condition for a value of this arm, so a value that fails it
    /// is not this arm; this is what TypeScript's discriminated-union
    /// narrowing decides from the same declarations.
    fn interface_member_structural_guard(
        &self,
        interface: &smelt_mir::MirInterface,
        siblings: &[TypeId],
        binder: &str,
    ) -> Option<String> {
        let fields = crate::classes::effective_interface_fields(self.mir, interface);
        let mut tests = Vec::new();
        for field in &fields {
            let Ok(key) = self.symbol_source_name(field.name) else {
                continue;
            };
            if matches!(self.mir.types.get(field.ty), Some(Type::Optional(..))) {
                continue;
            }
            let literals = interface
                .decode_facts
                .iter()
                .find(|facts| facts.name == field.name && !facts.may_be_absent)
                .map_or_default(|facts| facts.literals.as_slice());
            let absent_somewhere = siblings
                .iter()
                .any(|sibling| !self.union_member_declares_field(*sibling, field.name));
            let literal_disjoint = !literals.is_empty()
                && siblings.iter().any(|sibling| {
                    self.union_member_field_literals(*sibling, field.name)
                        .is_some_and(|other| other.iter().all(|value| !literals.contains(value)))
                });
            if absent_somewhere {
                tests.push(self.guard_format(format_args!(
                    "matches!(&{binder}, SmeltUnknown::Object(smelt_map) if smelt_map.contains_key({key:?}))"
                )));
            }
            if literal_disjoint && let Some(test) = self.literal_field_test(key, literals, binder) {
                tests.push(test);
            }
        }
        (!tests.is_empty()).then(|| format!("({})", tests.join(" && ")))
    }

    /// Whether the object-shaped union arm `ty` declares field `name`.
    fn union_member_declares_field(&self, ty: TypeId, name: Symbol) -> bool {
        let Some(Type::Class { name: owner, .. }) = self.mir.types.get(ty) else {
            return false;
        };
        // The declared fields, not `effective_interface_fields`: that only
        // de-duplicates them by name, so the same names answer, without
        // building the list for every (arm, sibling, field) a union guard asks
        // about (#571).
        if let Some(interface) = self.mir.interface_named(*owner) {
            return interface.fields.iter().any(|field| field.name == name);
        }
        self.symbol_name(name)
            .is_ok_and(|field| self.union_member_has_field(ty, field))
    }

    /// The literal values an interface arm's field `name` admits when present
    /// (an optional `hasMany?: false` admits `false`, or is absent; neither
    /// passes a `hasMany === true` test); `None` when the arm is not an
    /// interface or the field is not literal-typed.
    fn union_member_field_literals(
        &self,
        ty: TypeId,
        name: Symbol,
    ) -> Option<&[smelt_hir::Literal]> {
        let Some(Type::Class { name: owner, .. }) = self.mir.types.get(ty) else {
            return None;
        };
        let interface = self.mir.interface_named(*owner)?;
        interface
            .decode_facts
            .iter()
            .find(|facts| facts.name == name && !facts.literals.is_empty())
            .map(|facts| facts.literals.as_slice())
    }

    /// `value.key` is one of `literals`, as a runtime test on an erased object;
    /// `None` when a literal has no erased spelling to compare against.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only boolean, string and finite numeric literals have an erased spelling to compare against"
    )]
    fn literal_field_test(
        &self,
        key: &str,
        literals: &[smelt_hir::Literal],
        binder: &str,
    ) -> Option<String> {
        // A stored getter answers with its value, as any read of it.
        let stores_getters = self.context.demand().has(Need::StoredGetters);
        let read = if stores_getters {
            format!("smelt_erased_member(smelt_map, {key:?})")
        } else {
            format!("smelt_map.get({key:?})")
        };
        let arms = literals
            .iter()
            .map(|literal| match literal {
                smelt_hir::Literal::Bool(value) => {
                    Some(format!("matches!({read}, Some(SmeltUnknown::Bool({value})))"))
                }
                smelt_hir::Literal::String(text) => Some(format!(
                    "matches!({read}, Some(SmeltUnknown::String(smelt_text)) if smelt_text.to_string() == {text:?})"
                )),
                smelt_hir::Literal::Float(number) if number.is_finite() => Some(format!(
                    "matches!({read}, Some(SmeltUnknown::Number(smelt_number)) if smelt_number == {number:?})"
                )),
                smelt_hir::Literal::Int(number) => Some(format!(
                    "matches!({read}, Some(SmeltUnknown::Number(smelt_number)) if smelt_number == {number}.0)"
                )),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        Some(format!(
            "matches!(&{binder}, SmeltUnknown::Object(smelt_map) if {})",
            arms.join(" || ")
        ))
    }

    /// Whether recovering into this arm leaves every leaf of the erased value
    /// exactly as it arrived.
    ///
    /// A container of `Unknown` stores the runtime values verbatim; a container
    /// of a concrete element type re-extracts every leaf into that type, which
    /// is where `36` became `"36"`.
    fn union_member_extraction_is_lossless(&self, member: TypeId) -> bool {
        match self.mir.types.get(member) {
            Some(Type::Unknown) => true,
            Some(Type::Dict(_, value) | Type::List(value) | Type::Set(value)) => {
                matches!(self.mir.types.get(*value), Some(Type::Unknown))
            }
            _ => false,
        }
    }

    /// Emit a structural `field in value` check over concrete union arms.
    ///
    /// A `"field" in value` guard on a concrete union does not need to erase the
    /// value and inspect a runtime object map: the set of arms that expose
    /// `field` is known statically, so the check compiles to a tagged-enum
    /// discriminant test. Returns `None` when the receiver is not a concrete
    /// union (the caller then falls back to the erased object lookup), keeping
    /// dynamic boundaries explicit. When no arm carries the field the check is a
    /// constant `false`; when every arm carries it, a constant `true`.
    pub(super) fn concrete_union_field_check(
        &self,
        value_text: &RustExpr,
        union_ty: TypeId,
        field: &str,
    ) -> Option<String> {
        let members = self.concrete_union_members(union_ty)?;
        let union_enum_name = self.union_name(union_ty);
        // An interface arm whose field is optional stores an absent property
        // as `None`: `'type' in {}` is false for `{ type?: 'one' }`, so that
        // arm answers by the field's presence, not by its tag.
        let presence = members
            .iter()
            .map(|member| self.union_arm_field_presence(*member, field))
            .collect::<Option<Vec<_>>>()?;
        if presence
            .iter()
            .any(|arm| matches!(arm, ArmFieldPresence::Optional(_)))
        {
            let arms = members
                .iter()
                .zip(&presence)
                .enumerate()
                .map(|(index, (member, arm))| match arm {
                    ArmFieldPresence::Optional(test) => {
                        format!("{union_enum_name}::M{index}(smelt_union_arm) => {test}")
                    }
                    ArmFieldPresence::ByTag => format!(
                        "{union_enum_name}::M{index}(_) => {}",
                        self.type_has_property_statically(*member, field)
                    ),
                })
                .collect::<Vec<_>>();
            return Some(format!(
                "match &{value_text} {{ {} }}",
                arms.join(", "),
                value_text = value_text.tight()
            ));
        }
        let patterns = members
            .iter()
            .enumerate()
            .filter(|(_, member)| self.type_has_property_statically(**member, field))
            .map(|(index, _)| format!("{union_enum_name}::M{index}(_)"))
            .collect::<Vec<_>>();
        Some(if patterns.is_empty() {
            "false".to_owned()
        } else if patterns.len() == members.len() {
            "true".to_owned()
        } else {
            format!(
                "matches!({value_text}, {})",
                patterns.join(" | "),
                value_text = value_text.delimited()
            )
        })
    }

    /// Emit a dotted property write dispatched through a generated union's arms.
    ///
    /// A value whose static type is a concrete union is a tagged `SmeltUnion…`
    /// enum, so the write is dispatched on the tag and each arm performs its own
    /// member's typed struct-field assignment — the value is rendered at that
    /// arm's declared field type, so nothing is erased on the way in.
    ///
    /// TypeScript accepts a write to a property only some arms declare after
    /// narrowing the receiver to those, so a value in one of them is written in
    /// place. The tag cannot reproduce a narrowing the MIR did not record: any
    /// other arm goes through the erased boundary adapter
    /// ([`Self::erased_union_field_write`]).
    ///
    /// Returns `None` when no arm declares the property.
    pub(super) fn concrete_union_field_assign_expr(
        &self,
        base: LocalId,
        field: Symbol,
        value: &Rvalue,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some(members) = self.concrete_union_members(base_ty) else {
            return Ok(None);
        };
        // Asked before anything renders: a value rendered for a statement that
        // is then given up would leave its erasures on record.
        let is_written = |member: &TypeId| {
            self.shared_dictionary_arm(*member).is_some()
                || self.descriptor_for_field(*member, field).map_or_else(
                    || self.class_named_field_ty(*member, field).is_some(),
                    |(_, descriptor)| descriptor.setter.is_some(),
                )
        };
        let written: Vec<TypeId> = members.iter().copied().filter(is_written).collect();
        if written.is_empty() {
            return Ok(None);
        }
        let union_enum_name = self.union_name(base_ty);
        let arm = RustExpr::path("smelt_union_arm");
        let mut arms = Vec::with_capacity(members.len());
        for (index, member) in members.iter().enumerate() {
            if !written.contains(member) {
                continue;
            }
            let write = if let Some((key_ty, item_ty)) = self.shared_dictionary_arm(*member) {
                let key_text = self.dict_field_key_expr(key_ty, field)?;
                let stored = self.rvalue_expr_for_dest(value, item_ty)?;
                let store = self.dict_store_text(&arm, *member, key_ty, &key_text, &stored);
                format!("{store};")
            } else if let Some(write) = self.descriptor_write(&arm, *member, field, value)? {
                write
            } else if let Some(field_ty) = self.union_arm_field_ty(*member, field) {
                format!(
                    "{} = {};",
                    self.union_arm_write_place(*member, field)?,
                    self.rvalue_expr_for_dest(value, field_ty)?.delimited()
                )
            } else {
                return Ok(None);
            };
            arms.push(format!(
                "{union_enum_name}::M{index}(smelt_union_arm) => {{ {write} }}"
            ));
        }
        if written.len() < members.len() {
            arms.push(format!(
                "_ => {}",
                self.erased_union_field_write(base, field, value)?
            ));
        }
        Ok(Some(RustExpr::atom(format!(
            "match {} {{ {} }}",
            self.union_written_receiver(base, &written)?,
            arms.join(", ")
        ))))
    }

    /// The block that writes `base.field = value` for a union `base` stored in an
    /// enum through its erased copy: erase, write, convert back and commit.
    pub(super) fn erased_union_field_write(
        &self,
        base: LocalId,
        field: Symbol,
        value: &Rvalue,
    ) -> Result<String, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let unknown_ty = self.type_id(Type::Unknown)?;
        let rendered_value = self.rvalue_expr_for_dest(value, unknown_ty)?;
        let field_name = self.symbol_source_name(field)?;
        let union_text = self.union_name(base_ty);
        let erased = self.erase_concrete_union_expr(&self.local_value(base)?, base_ty)?;
        Ok(format!(
            "{{ let smelt_value = {rendered_value}; let mut smelt_erased = {erased}; smelt_index_assign(&mut smelt_erased, {field_name:?}.to_owned(), smelt_value); {} = {union_text}::from_smelt_unknown(smelt_erased); }}",
            self.local_mut_value(base)?.delimited(),
            rendered_value = rendered_value.delimited(),
            erased = erased.delimited()
        ))
    }

    /// The key and value types of the union arm `member` when it is a
    /// dictionary with text keys behind a shared handle: a property written
    /// through the arm is an entry of the caller's dictionary.
    fn shared_dictionary_arm(&self, member: TypeId) -> Option<(TypeId, TypeId)> {
        match self.mir.types.get(member) {
            Some(Type::Dict(key, item))
                if self.mir.types.get(*key) == Some(&Type::String)
                    && self.map_op_uses_smelt_record(member, *key) =>
            {
                Some((*key, *item))
            }
            _ => None,
        }
    }

    /// The type of the property `field` of the union arm `member` at the arm's
    /// own type arguments: `f64` for the `v: T` of a `Box<number>`.
    fn union_arm_field_ty(&self, member: TypeId, field: Symbol) -> Option<TypeId> {
        self.structural_record_field(member, field)
            .map(|found| found.ty)
            .or_else(|| self.class_named_field_ty(member, field))
    }

    /// The property `field` of the arm bound as `smelt_union_arm`, an object of
    /// type `member`, for writing. A reference class keeps its fields in its
    /// shared cell.
    fn union_arm_write_place(&self, member: TypeId, field: Symbol) -> Result<String, EmitError> {
        if self.is_reference_class_type(member) {
            return self.reference_field_write_place("smelt_union_arm", member, field);
        }
        Ok(format!(
            "smelt_union_arm.{}",
            self.context.names().field_text(self.mir, field)
        ))
    }

    /// The union `base` as the scrutinee of a `match` whose arms write a
    /// property. Handles are written through a shared borrow, so the value
    /// written can read the same object (`s.size = s.width`).
    fn union_written_receiver(
        &self,
        base: LocalId,
        members: &[TypeId],
    ) -> Result<String, EmitError> {
        Ok(
            if members.iter().all(|member| {
                self.is_reference_class_type(*member)
                    || self.shared_dictionary_arm(*member).is_some()
            }) {
                format!("&{}", self.local_value(base)?.tight())
            } else {
                format!("&mut {}", self.local_mut_value(base)?.tight())
            },
        )
    }

    /// `value[key] = written` where every arm of the union `base` is a record
    /// with a property that can hold the value: each arm writes its own
    /// property the key names. `None` when an arm is not such a record.
    pub(super) fn concrete_union_keyed_assign_expr(
        &self,
        base: LocalId,
        key: &Operand,
        value: &Rvalue,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let (Some(members), Rvalue::Use(written)) = (self.concrete_union_members(base_ty), value)
        else {
            return Ok(None);
        };
        let union_enum_name = self.union_name(base_ty);
        let mut arms = Vec::with_capacity(members.len());
        for (index, member) in members.iter().enumerate() {
            if self.class_index_store_types(*member).is_some() {
                return Ok(None);
            }
            let keyed = if let Some((key_ty, item_ty)) = self.shared_dictionary_arm(*member) {
                self.keyed_entry_write(*member, (key_ty, item_ty), written)?
            } else {
                self.keyed_field_write_match(*member, written, |field| {
                    self.union_arm_write_place(*member, field)
                })?
            };
            let Some(write) = keyed else {
                return Ok(None);
            };
            arms.push(format!(
                "{union_enum_name}::M{index}(smelt_union_arm) => {write}"
            ));
        }
        Ok(Some(RustExpr::atom(format!(
            "{{ let smelt_keyed_value = {}; let smelt_key = {}; match {} {{ {} }} }}",
            self.operand_expr(written)?.delimited(),
            self.record_key_text(key)?,
            self.union_written_receiver(base, members)?,
            arms.join(", ")
        ))))
    }

    /// `delete value.key` where every arm of the union `base` is an object:
    /// each arm that declares the property as an optional one loses it, a
    /// dictionary loses the entry, and the others have none to lose. `None` when an arm is another kind of value.
    pub(super) fn concrete_union_delete_expr(
        &self,
        base: LocalId,
        key: &str,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some(members) = self.concrete_union_members(base_ty) else {
            return Ok(None);
        };
        let union_enum_name = self.union_name(base_ty);
        let mut arms = Vec::with_capacity(members.len());
        for (index, member) in members.iter().enumerate() {
            if let Some((key_ty, _)) = self.shared_dictionary_arm(*member) {
                let key_text = self.rendered_at_type(
                    &RustExpr::js_string_literal(key),
                    self.type_id(Type::String)?,
                    key_ty,
                    &self.render_scope(),
                )?;
                arms.push(format!(
                    "{union_enum_name}::M{index}(smelt_union_arm) => {{ smelt_union_arm.remove(&{}); }}",
                    key_text.tight()
                ));
                continue;
            }
            let Some(Type::Class { name, .. }) = self.mir.types.get(*member) else {
                return Ok(None);
            };
            if self.class_index_store_types(*member).is_some() {
                return Ok(None);
            }
            arms.push(match self.deletable_field(*name, key)? {
                Some(_) if !self.is_reference_class_type(*member) => return Ok(None),
                Some(field) => {
                    let removed =
                        self.record_property_removal("smelt_union_arm", None, *member, field)?;
                    format!("{union_enum_name}::M{index}(smelt_union_arm) => {{ {removed}; }}")
                }
                None => format!("{union_enum_name}::M{index}(_) => {{}}"),
            });
        }
        Ok(Some(RustExpr::atom(format!(
            "{{ match {} {{ {} }} true }}",
            self.union_written_receiver(base, members)?,
            arms.join(", ")
        ))))
    }

    /// Emit a dotted property read dispatched through a generated union's arms.
    ///
    /// The mirror of [`Self::concrete_union_field_assign_expr`] on the read
    /// side: each arm projects its own member's struct field, so the value keeps
    /// the type the source gave it instead of being erased and looked up by
    /// name at run time.
    ///
    /// Returns `None` unless every arm declares the property at ONE type, at
    /// `T` on some arms and one `Option<T>` on the others, or at types that
    /// are the members of a generated union the program declares
    /// ([`Self::concrete_union_field_read_ty`]); the caller keeps its existing
    /// path for any other arms.
    pub(super) fn concrete_union_field_read_expr(
        &self,
        base: LocalId,
        field: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some((read_ty, wrapped)) = self.concrete_union_field_read_ty(base_ty, field) else {
            return Ok(None);
        };
        let Some(members) = self.concrete_union_members(base_ty) else {
            return Ok(None);
        };
        let union_enum_name = self.union_name(base_ty);
        let arms = members
            .iter()
            .enumerate()
            .map(|(index, member)| {
                let read = self.union_arm_stored_read(*member, field)?;
                Ok(match wrapped.get(index).copied().unwrap_or(ArmReadWrap::Plain) {
                    ArmReadWrap::Plain => {
                        format!("{union_enum_name}::M{index}(smelt_union_arm) => {read}")
                    }
                    ArmReadWrap::Some => format!(
                        "{union_enum_name}::M{index}(smelt_union_arm) => Some({read})"
                    ),
                    ArmReadWrap::Absent => format!("{union_enum_name}::M{index}(_) => None"),
                    ArmReadWrap::Null => {
                        format!("{union_enum_name}::M{index}(_) => Some(None)")
                    }
                    ArmReadWrap::PresentInBoth => format!(
                        "{union_enum_name}::M{index}(smelt_union_arm) => Some(Some({read}.clone()))"
                    ),
                    ArmReadWrap::PresentUnderNull => format!(
                        "{union_enum_name}::M{index}(smelt_union_arm) => {read}.clone().map(Some)"
                    ),
                    ArmReadWrap::Variant(variant) => format!(
                        "{union_enum_name}::M{index}(smelt_union_arm) => {read_union}::M{variant}({read})",
                        read_union = self.union_name(read_ty)
                    ),
                })
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        Ok(Some(RustExpr::atom(format!(
            "match &{} {{ {arms} }}",
            self.local_value(base)?.tight()
        ))))
    }

    /// The value of the field `field` that the matched arm `smelt_union_arm`, of
    /// type `member`, stores.
    fn union_arm_stored_read(&self, member: TypeId, field: Symbol) -> Result<String, EmitError> {
        // A reference class keeps its fields in its shared cell.
        let place = RustExpr::chain(if self.is_reference_class_type(member) {
            self.reference_field_read_place("smelt_union_arm", member, field)?
        } else {
            let field_name = self.context.names().field_text(self.mir, field);
            let stored = RustExpr::path(format!("smelt_union_arm.{field_name}"));
            if crate::presence_storage::is_presence_field_of_type(self.mir, member, field) {
                crate::presence_storage::read_place(&stored)
                    .delimited()
                    .to_owned()
            } else {
                stored.into_string()
            }
        });
        // An accessor field runs its getter on every read.
        if self.reads_accessor(member, field) {
            return Ok(if self.is_reference_class_type(member) {
                crate::accessor_prelude::read_shared_expr(&place)
            } else {
                crate::accessor_prelude::read_expr(&place)
            }
            .into_string());
        }
        Ok(place.cloned_value().into_string())
    }

    /// An erased read of `value.field` on a concrete union whose every arm is
    /// a plain interface record, answered from the matched arm's own field.
    ///
    /// [`Self::concrete_union_field_read_expr`] declines when the arms
    /// declare the property at types no one Rust type spans; the read is then
    /// erased, and erasing the whole union to read one field built the arm's
    /// whole object (an owned key per field) only to look one key up and drop
    /// it. An interface record erases to exactly its field entries -- no
    /// class marker, prototype or own methods, host or statics marker, which
    /// are all a class's -- so the arm's entry for `field`, rendered by the
    /// same statement its erasure runs, is everything an erased read of it
    /// sees; `smelt_plain_object_field` answers what that read answers from
    /// it, and builds the whole arm only as an accessor's `this`. `None`
    /// (keep the erased read) when any arm is not such a record or erases
    /// `field` as no own entry.
    pub(super) fn concrete_union_plain_field_read_expr(
        &self,
        base: LocalId,
        field: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some(members) = self.concrete_union_members(base_ty) else {
            return Ok(None);
        };
        let field_name = self.symbol_source_name(field)?;
        let union_enum_name = self.union_name(base_ty);
        //~ The receiver an accessor sees is the union value itself, erased:
        //~ the same object the arm is, spelled without the union's type
        //~ arguments, which a generic union's arm constructor cannot infer.
        let base_value = self.local_value(base)?.tight().to_string();
        let mut arms = Vec::with_capacity(members.len());
        for (index, member) in members.iter().enumerate() {
            let Some(Type::Class { name, .. }) = self.mir.types.get(*member) else {
                return Ok(None);
            };
            let plain = self.is_interface_record_type(*member)
                && crate::classes::find_class(self.mir, *name).is_none()
                && !self.is_reference_class_type(*member)
                && !self.is_live_record_type(*member)
                && !self.is_view_target_type(*member)
                && !crate::json_extras::has_field(self.mir, self.context, *name)
                && !crate::accessor_prelude::is_accessor_field(self.mir, *name, field)
                && self.host_base_markers(*name)?.is_empty();
            if !plain {
                return Ok(None);
            }
            let conversion_entry =
                helper_reservation::push_entry(&self.conversions.record_conversion_stack, *member);
            let statements = self.record_view_field_statements(*member, *name);
            drop(conversion_entry);
            let Some((_, statement)) = statements?
                .into_iter()
                .find(|(key, _)| key.as_str() == field_name)
            else {
                return Ok(None);
            };
            arms.push(self.carrier_format(self.carrier()?, format_args!(
                "{union_enum_name}::M{index}(smelt_union_arm) => {{ let smelt_object_value = smelt_union_arm.clone(); let mut smelt_object_entries = Vec::<(String, SmeltUnknown)>::with_capacity(1); {statement} smelt_plain_object_field(smelt_object_entries.pop().map(|(_, smelt_value)| smelt_value), {field_name:?}, || {base_value}.clone().into_smelt_unknown()) }}"
            )));
        }
        Ok(Some(RustExpr::atom(format!(
            "match &{} {{ {} }}",
            self.local_value(base)?.tight(),
            arms.join(", ")
        ))))
    }

    /// `value.length` on a concrete union whose every arm has a length: each
    /// list arm answers its own `len()`, a tuple arm its fixed arity, a string
    /// arm its character count (the same count a `String` `.length` reads).
    /// `None` keeps the erased read for any other arm.
    pub(super) fn concrete_union_length_read_expr(
        &self,
        base: LocalId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some(members) = self.concrete_union_members(base_ty) else {
            return Ok(None);
        };
        let mut arms = Vec::with_capacity(members.len());
        for (position, member) in members.iter().enumerate() {
            let length = match self.mir.types.get(*member) {
                Some(Type::List(_)) => "(smelt_union_arm.len() as f64)".to_owned(),
                Some(Type::Tuple(items)) => format!("{}.0", items.len()),
                Some(Type::String | Type::PyStr) => {
                    format!("({} as f64)", self.string_len_text("smelt_union_arm"))
                }
                _ => return Ok(None),
            };
            arms.push(format!(
                "{}::M{position}(smelt_union_arm) => {length}",
                self.union_name(base_ty)
            ));
        }
        Ok(Some(RustExpr::atom(format!(
            "match &{} {{ {} }}",
            self.local_value(base)?.tight(),
            arms.join(", ")
        ))))
    }

    /// The static type and per-arm reads of `value[index]` on a concrete union.
    ///
    /// A union whose arms are tuples and lists (Hono's router answers
    /// `[[T, ParamIndexMap][], ParamStash] | [[T, Params][]]`) is typed all the
    /// way through HIR. A hand port matches on the enum and reads each arm at its
    /// own type, and so does this:
    ///
    /// * a tuple arm with a constant index reads that element, and reads
    ///   `undefined` past its end (`result[1]` on the one-element arm);
    /// * a list arm reads the element with the typed list read's semantics
    ///   (an out-of-range index answers the element type's missing value);
    /// * a dictionary arm reads the key as a typed dictionary read does.
    ///
    /// The read's type is the arms' common type, else the interned union of
    /// their types (the HIR types `result[0]` as that union, so it exists),
    /// made `Optional` when an arm reads `undefined`. `None` keeps the erased
    /// path: another arm shape, a non-constant tuple index, a negative tuple
    /// index, or a joined type that is not interned or not itself concrete.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only a whole, in-range numeric constant is a static tuple index"
    )]
    pub(super) fn concrete_union_index_reads(
        &self,
        union_ty: TypeId,
        index: &Operand,
        negative: NegativeIndex,
    ) -> Result<Option<(TypeId, Vec<UnionArmIndexRead>)>, EmitError> {
        let Some(members) = self.concrete_union_members(union_ty) else {
            return Ok(None);
        };
        let constant = match index {
            Operand::Const(Constant::Int(value)) => usize::try_from(*value).ok(),
            Operand::Const(Constant::Float(value))
                if value.fract() == 0.0_f64
                    && *value >= 0.0_f64
                    && *value < 4_294_967_296.0_f64 =>
            {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "the guard proves a whole number in 0..2^32, exact in usize"
                )]
                let index = *value as usize;
                Some(index)
            }
            _ => None,
        };
        let mut reads = Vec::with_capacity(members.len());
        for member in members {
            let read = match self.mir.types.get(*member) {
                Some(Type::Tuple(items)) => {
                    let Some(position) = constant else {
                        return Ok(None);
                    };
                    match items.get(position) {
                        Some(item) => UnionArmIndexRead::Element(
                            *item,
                            format!("smelt_union_arm.{position}.clone()"),
                        ),
                        None => UnionArmIndexRead::Absent,
                    }
                }
                Some(Type::List(item)) => {
                    let index_text = self.normalized_read_index_expr(
                        &RustExpr::chain("smelt_union_arm.len()"),
                        index,
                        negative,
                    )?;
                    let missing = self.element_missing_value(*item)?;
                    UnionArmIndexRead::Element(
                        *item,
                        format!(
                            "{}.get({index_text}).cloned().unwrap_or_else(|| {missing})",
                            list_read_expr(&RustExpr::opaque("smelt_union_arm")).tight(),
                            index_text = index_text.delimited(),
                            missing = missing.delimited()
                        ),
                    )
                }
                Some(Type::Dict(key, value)) => UnionArmIndexRead::Element(
                    *value,
                    self.dict_index_read_expr(
                        &RustExpr::path("smelt_union_arm"),
                        *key,
                        *value,
                        index,
                    )?
                    .into_string(),
                ),
                _ => return Ok(None),
            };
            reads.push(read);
        }
        let mut element_tys: Vec<TypeId> = Vec::new();
        for read in &reads {
            if let UnionArmIndexRead::Element(ty, _) = read
                && !element_tys.contains(ty)
            {
                element_tys.push(*ty);
            }
        }
        let joined = match element_tys.as_slice() {
            [] => return Ok(None),
            [single] => *single,
            many => {
                let Some(joined) = self.find_type_id(&Type::Union(many.to_vec())) else {
                    return Ok(None);
                };
                if self.concrete_union_members(joined).is_none() {
                    return Ok(None);
                }
                joined
            }
        };
        let read_ty = if reads
            .iter()
            .any(|read| matches!(read, UnionArmIndexRead::Absent))
        {
            if matches!(self.mir.types.get(joined), Some(Type::Optional(..))) {
                joined
            } else {
                let Some(optional) = self.find_type_id(&Type::Optional(joined, Absence::Undefined))
                else {
                    return Ok(None);
                };
                optional
            }
        } else {
            joined
        };
        Ok(Some((read_ty, reads)))
    }

    /// Render `value[index]` on a concrete union through its arms (see
    /// [`Self::concrete_union_index_reads`]), or `None` to keep the erased read.
    pub(super) fn concrete_union_index_read_expr(
        &self,
        base: LocalId,
        index: &Operand,
        negative: NegativeIndex,
    ) -> Result<Option<RustExpr>, EmitError> {
        let base_ty = self.local_decl(base)?.ty;
        let Some((read_ty, reads)) = self.concrete_union_index_reads(base_ty, index, negative)?
        else {
            return Ok(None);
        };
        let (optional, joined) = match self.mir.types.get(read_ty) {
            Some(Type::Optional(inner, _))
                if reads
                    .iter()
                    .any(|read| matches!(read, UnionArmIndexRead::Absent)) =>
            {
                (true, *inner)
            }
            _ => (false, read_ty),
        };
        let joined_members = self.concrete_union_members(joined).map(<[TypeId]>::to_vec);
        let base_enum = self.union_name(base_ty);
        let mut arms = Vec::with_capacity(reads.len());
        for (position, read) in reads.iter().enumerate() {
            let value = match read {
                UnionArmIndexRead::Absent => "None".to_owned(),
                UnionArmIndexRead::Element(ty, text) => {
                    let injected = match &joined_members {
                        Some(members) if *ty != joined => {
                            let Some(arm) = members.iter().position(|member| member == ty) else {
                                return Ok(None);
                            };
                            format!("{}::M{arm}({text})", self.union_name(joined))
                        }
                        _ => text.clone(),
                    };
                    if optional {
                        format!("Some({injected})")
                    } else {
                        injected
                    }
                }
            };
            arms.push(format!(
                "{base_enum}::M{position}(smelt_union_arm) => {value}"
            ));
        }
        Ok(Some(RustExpr::atom(format!(
            "match &{} {{ {} }}",
            self.local_value(base)?.tight(),
            arms.join(", ")
        ))))
    }

    /// `value?.[index]` (or an element read flowing into an optional slot) on
    /// a concrete union, answering `Option<inner>`: each arm reads its element
    /// as [`Self::concrete_union_index_reads`] does, an arm without the element
    /// answers `None`, and an arm whose element is already `Option<inner>`
    /// passes it through. `None` keeps the erased read.
    pub(super) fn concrete_union_optional_index_expr(
        &self,
        base_text: &RustExpr,
        base_ty: TypeId,
        index: &Operand,
        inner: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some((_, reads)) =
            self.concrete_union_index_reads(base_ty, index, NegativeIndex::OutOfRange)?
        else {
            return Ok(None);
        };
        let inner_members = self.concrete_union_members(inner).map(<[TypeId]>::to_vec);
        let mut arms = Vec::with_capacity(reads.len());
        for (position, read) in reads.iter().enumerate() {
            let value = match read {
                UnionArmIndexRead::Absent => "None".to_owned(),
                UnionArmIndexRead::Element(ty, text) if *ty == inner => format!("Some({text})"),
                UnionArmIndexRead::Element(ty, text)
                    if self.mir.types.get(*ty)
                        == Some(&Type::Optional(inner, Absence::Undefined)) =>
                {
                    text.clone()
                }
                UnionArmIndexRead::Element(ty, text) => {
                    let Some(arm) = inner_members
                        .as_ref()
                        .and_then(|members| members.iter().position(|member| member == ty))
                    else {
                        return Ok(None);
                    };
                    format!("Some({}::M{arm}({text}))", self.union_name(inner))
                }
            };
            arms.push(format!(
                "{}::M{position}(smelt_union_arm) => {value}",
                self.union_name(base_ty)
            ));
        }
        Ok(Some(RustExpr::atom(format!(
            "match &{base_text} {{ {} }}",
            arms.join(", "),
            base_text = base_text.tight()
        ))))
    }

    /// The static type and per-arm reads of `receiver.field` on a concrete
    /// union whose arms do NOT all declare the field at one type (the case
    /// [`Self::concrete_union_field_read_expr`] declines).
    ///
    /// Each arm answers on its own: a class arm runs its getter, a record arm
    /// reads its declared field, a
    /// modeled host class arm reads its data property (`Response.status`), and
    /// a `number`/`boolean` arm answers `undefined`, which is what JavaScript
    /// reads for a property neither primitive has (`(5).status`). The read's
    /// type is the arms' common base type, made `Optional` when any arm can
    /// answer `undefined`: `(number | { status?: number } | Response)?.status`
    /// reads `Option<f64>`, typed per arm, as a hand port would write the
    /// `match`.
    ///
    /// `None` (keep the erased path) when an arm is any other shape without the
    /// field, when the arms disagree on the base type, or when the joined
    /// type is not interned.
    pub(super) fn concrete_union_member_reads(
        &self,
        union_ty: TypeId,
        field: Symbol,
    ) -> Result<Option<(TypeId, Vec<UnionArmRead>)>, EmitError> {
        let Some(members) = self.concrete_union_members(union_ty) else {
            return Ok(None);
        };
        let mut reads = Vec::with_capacity(members.len());
        let mut base: Option<TypeId> = None;
        let mut optional = false;
        for member in members {
            let read = if let Some(getter_ty) = self.getter_read_ty(*member, field) {
                UnionArmRead::Getter(getter_ty)
            } else if let Some(field_ty) = self.class_named_field_ty(*member, field) {
                UnionArmRead::Field(field_ty)
            } else if let Some(property) = self.host_data_property(*member, field)? {
                let primitive = match property.ty {
                    smelt_stdlib::HostPrimitive::Number => Type::Float,
                    smelt_stdlib::HostPrimitive::Bool => Type::Bool,
                    smelt_stdlib::HostPrimitive::String => Type::String,
                    _ => return Ok(None),
                };
                let Some(ty) = self.find_type_id(&primitive) else {
                    return Ok(None);
                };
                UnionArmRead::Host(ty, property)
            } else if matches!(self.mir.types.get(*member), Some(Type::Float | Type::Bool)) {
                UnionArmRead::Absent
            } else {
                return Ok(None);
            };
            if let UnionArmRead::Field(ty) | UnionArmRead::Getter(ty) | UnionArmRead::Host(ty, _) =
                read
            {
                let arm_base = match self.mir.types.get(ty) {
                    Some(Type::Optional(inner, _)) => {
                        optional = true;
                        *inner
                    }
                    _ => ty,
                };
                match base {
                    Some(previous) if previous != arm_base => return Ok(None),
                    _ => base = Some(arm_base),
                }
            } else {
                optional = true;
            }
            reads.push(read);
        }
        let Some(base) = base else {
            return Ok(None);
        };
        let read_ty = if optional {
            match self.find_type_id(&Type::Optional(base, Absence::Undefined)) {
                Some(ty) => ty,
                None => return Ok(None),
            }
        } else {
            base
        };
        Ok(Some((read_ty, reads)))
    }

    /// Render `receiver.field` on a concrete union through
    /// [`Self::concrete_union_member_reads`]: one `match` arm per member, each
    /// converted to the joined read type.
    pub(super) fn concrete_union_member_read_expr(
        &self,
        receiver_text: &RustExpr,
        union_ty: TypeId,
        field: Symbol,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some((read_ty, reads)) = self.concrete_union_member_reads(union_ty, field)? else {
            return Ok(None);
        };
        let Some(members) = self.concrete_union_members(union_ty) else {
            return Ok(None);
        };
        let read_is_optional = matches!(self.mir.types.get(read_ty), Some(Type::Optional(..)));
        let union_enum_name = self.union_name(union_ty);
        let arms = reads
            .iter()
            .zip(members)
            .enumerate()
            .map(|(index, (read, member))| {
                let (value, ty) = match read {
                    UnionArmRead::Absent => {
                        return Ok(format!("{union_enum_name}::M{index}(_) => None"));
                    }
                    UnionArmRead::Field(ty) => (self.union_arm_stored_read(*member, field)?, *ty),
                    UnionArmRead::Getter(ty) => {
                        // The read can sit in a closure over the present value of
                        // an optional chain, which returns no `Result`.
                        let arm = RustExpr::path("smelt_union_arm");
                        let answer = self
                            .descriptor_getter_on(&arm, *member, field, false)?
                            .ok_or_else(|| EmitError::new("a union arm lost its getter"))?;
                        (answer.into_string(), *ty)
                    }
                    UnionArmRead::Host(ty, property) => (
                        field_access::host_data_property_read(
                            &RustExpr::path("smelt_union_arm"),
                            property,
                        )
                        .into_string(),
                        *ty,
                    ),
                };
                let value = if read_is_optional
                    && !matches!(self.mir.types.get(ty), Some(Type::Optional(..)))
                {
                    format!("Some({value})")
                } else {
                    value
                };
                Ok(format!(
                    "{union_enum_name}::M{index}(smelt_union_arm) => {value}"
                ))
            })
            .collect::<Result<Vec<_>, EmitError>>()?
            .join(", ");
        Ok(Some(RustExpr::atom(format!(
            "match &{receiver_text} {{ {arms} }}",
            receiver_text = receiver_text.tight()
        ))))
    }

    /// The type a READ of `field` through a generated union has, and how each
    /// arm's value reaches it ([`ArmReadWrap`]).
    ///
    /// [`Self::concrete_union_field_ty`] when every arm stores one type
    /// (nothing wraps). Otherwise, when the arms store one `T` and absent
    /// values, alone or around it (`{ mode?: "one" } | { mode: "two" }`,
    /// `{ v: number } | { v: null }`), the read is `T` with a layer for each
    /// absence an arm admits (`docs/null-and-undefined.md`), and each arm's
    /// value goes under the layers it lacks. Otherwise, when the arms store different types that are
    /// together the members of a generated union the program declares (`{
    /// value: number } | { value: string }` reads `number | string`, the type
    /// the frontend gives the read), the read is that union and each arm wraps
    /// its value in its member's variant. Writes keep the one-type rule
    /// (TypeScript writes such a property at the intersection of the arms'
    /// types).
    pub(super) fn concrete_union_field_read_ty(
        &self,
        union_ty: TypeId,
        field: Symbol,
    ) -> Option<(TypeId, Vec<ArmReadWrap>)> {
        if let Some(ty) = self.concrete_union_field_ty(union_ty, field) {
            return Some((ty, Vec::new()));
        }
        let members = self.concrete_union_members(union_ty)?;
        let field_tys = members
            .iter()
            .map(|member| self.class_named_field_ty(*member, field))
            .collect::<Option<Vec<_>>>()?;
        if let Some(read) = self.layered_field_read(&field_tys) {
            return Some(read);
        }
        let optional = |ty: &TypeId| matches!(self.mir.types.get(*ty), Some(Type::Optional(..)));
        if field_tys.iter().any(optional) {
            return None;
        }
        self.field_read_union(&field_tys)
    }

    /// The read of a field whose arms store `field_tys`, when those are one type
    /// and absent values: that type under a layer for each absence, `undefined`
    /// outside and `null` inside, and what puts each arm's value there.
    fn layered_field_read(&self, field_tys: &[TypeId]) -> Option<(TypeId, Vec<ArmReadWrap>)> {
        let types = &self.mir.types;
        let split = field_tys
            .iter()
            .map(|ty| {
                let (base, undefined, null) = peel_optional(types, *ty);
                match types.get(base) {
                    Some(Type::None(Absence::Undefined)) => (None, true, null),
                    Some(Type::None(Absence::Null)) => (None, undefined, true),
                    _ => (Some(base), undefined, null),
                }
            })
            .collect::<Vec<_>>();
        let undefined = split.iter().any(|(_, admits, _)| *admits);
        let null = split.iter().any(|(_, _, admits)| *admits);
        let mut stored = split.iter().filter_map(|(base, ..)| *base);
        let Some(base) = stored.next() else {
            // Nothing but absent values: `null | undefined` is `Option<JsNull>`.
            let null_ty = types.intern_late(Type::NULL);
            let read_ty = types.intern_late(Type::Optional(null_ty, Absence::Undefined));
            let wraps = field_tys.iter().zip(&split).map(|(ty, (_, absent, _))| {
                if *ty == read_ty {
                    ArmReadWrap::Plain
                } else if *absent {
                    ArmReadWrap::Absent
                } else {
                    ArmReadWrap::Some
                }
            });
            return Some((read_ty, wraps.collect()));
        };
        if !stored.all(|other| other == base) {
            return None;
        }
        let mut read_ty = base;
        for (admits, absence) in [(null, Absence::Null), (undefined, Absence::Undefined)] {
            if admits {
                read_ty = types.intern_late(Type::Optional(read_ty, absence));
            }
        }
        let wraps = split
            .iter()
            .map(|arm| Self::layer_wrap(*arm, undefined && null))
            .collect::<Option<Vec<_>>>()?;
        Some((read_ty, wraps))
    }

    /// What puts the value of an arm that stores `(base, admits undefined, admits
    /// null)` in a read with one absence layer, or with `both`. `None` for an arm
    /// that stores only absent values of both kinds.
    fn layer_wrap(
        (base, undefined, null): (Option<TypeId>, bool, bool),
        both: bool,
    ) -> Option<ArmReadWrap> {
        Some(match (base.is_some(), undefined, null) {
            (false, true, true) => return None,
            (false, false, true) if both => ArmReadWrap::Null,
            (false, ..) => ArmReadWrap::Absent,
            (true, true, true) => ArmReadWrap::Plain,
            (true, false, false) if both => ArmReadWrap::PresentInBoth,
            (true, true, false) if both => ArmReadWrap::PresentUnderNull,
            (true, false, false) => ArmReadWrap::Some,
            (true, false, true) if both => ArmReadWrap::Some,
            (true, ..) => ArmReadWrap::Plain,
        })
    }

    /// The generated union whose members are exactly the distinct
    /// `field_tys` (in any order), with the variant each field type takes in
    /// it; `None` when the program declares no such concrete union.
    fn field_read_union(&self, field_tys: &[TypeId]) -> Option<(TypeId, Vec<ArmReadWrap>)> {
        let mut distinct: Vec<TypeId> = Vec::new();
        for ty in field_tys {
            if !distinct.contains(ty) {
                distinct.push(*ty);
            }
        }
        let read_ty = self
            .mir
            .types
            .all()
            .iter()
            .enumerate()
            .filter_map(|(index, ty)| {
                let Type::Union(items) = ty else { return None };
                (items.len() == distinct.len() && distinct.iter().all(|item| items.contains(item)))
                    .then(|| u32::try_from(index).ok().map(TypeId))
                    .flatten()
            })
            .find(|candidate| self.concrete_union_members(*candidate).is_some())?;
        let members = self.concrete_union_members(read_ty)?;
        let wraps = field_tys
            .iter()
            .map(|ty| {
                members
                    .iter()
                    .position(|member| member == ty)
                    .map(ArmReadWrap::Variant)
            })
            .collect::<Option<Vec<_>>>()?;
        Some((read_ty, wraps))
    }

    /// Resolve the one type every arm of a concrete union gives a named field.
    ///
    /// `None` when the receiver is not a concrete union, when an arm does not
    /// declare the field, or when the arms disagree about its type — the three
    /// cases in which the tag alone cannot decide a single static read type.
    pub(super) fn concrete_union_field_ty(
        &self,
        union_ty: TypeId,
        field: Symbol,
    ) -> Option<TypeId> {
        let members = self.concrete_union_members(union_ty)?;
        let mut resolved: Option<TypeId> = None;
        for member in members {
            let field_ty = self.class_named_field_ty(*member, field)?;
            match resolved {
                Some(previous) if previous != field_ty => return None,
                _ => resolved = Some(field_ty),
            }
        }
        resolved
    }

    /// Resolve the declared type of one named struct field on a record type.
    ///
    /// A class and an interface (or a synthesized object-literal shape) are the
    /// same kind of record here — both emit a Rust struct with the same field
    /// spelling — so both field tables answer, exactly as
    /// [`Self::class_has_named_field`] consults both.
    ///
    /// Returns `None` when the type is not a materialized record or the field is
    /// not one of its declared members, which is how the union write dispatch
    /// above decides that an arm cannot take a typed write.
    pub(super) fn class_named_field_ty(&self, ty: TypeId, field: Symbol) -> Option<TypeId> {
        if !self.class_has_named_field(ty, field) {
            return None;
        }
        let Some(Type::Class { name, .. }) = self.mir.types.get(ty) else {
            return None;
        };
        let fields = crate::classes::find_class(self.mir, *name)
            .map(|class| self.class_fields(class))
            .or_else(|| {
                self.mir
                    .interfaces
                    .iter()
                    .find(|interface| interface.name == *name)
                    .map(|interface| {
                        crate::classes::effective_interface_fields(self.mir, interface)
                    })
            })?;
        fields
            .into_iter()
            .find(|candidate| candidate.name == field)
            .map(|candidate| candidate.ty)
    }

    /// Return whether a union member's erased runtime OBJECT carries `field` as
    /// a data key.
    ///
    /// The erased-arm recognizer tests `SmeltUnknown::Object` maps, which hold
    /// only data fields, so this is deliberately narrower than
    /// [`Self::type_has_property_statically`] (no methods, accessors or
    /// prototype members).
    fn union_member_has_field(&self, ty: TypeId, field: &str) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::String | Type::PyStr | Type::List(_) | Type::Tuple(_)) => field == "length",
            Some(Type::Dict(_, _)) => true,
            Some(Type::Class { name, .. }) => self.mir.classes.iter().any(|class| {
                class.name == *name
                    && class
                        .fields
                        .iter()
                        .any(|candidate| self.symbol_name(candidate.name) == Ok(field))
            }),
            _ => false,
        }
    }

    /// Return whether `'field' in value` holds for a concrete union member type
    /// (or a single concrete class instance).
    ///
    /// The emitted discriminant check keeps exactly the arms whose type answers
    /// `true`. JavaScript's `in` walks the prototype chain, so a class arm
    /// answers for its whole instance surface, not only its data fields:
    ///
    /// * a modeled HOST class (`Request`, `Response`, `Headers`, ...) answers
    ///   from the shared stdlib registry of its spec surface
    ///   (`stdlib_class_instance_has_property`) — it has no MIR class entry,
    ///   so before this every host arm answered `false` and Hono's
    ///   `'headers' in request` over `HonoRequest | Request` was constant
    ///   `false`;
    /// * a user class answers for its fields, methods and accessors,
    ///   including inherited ones ([`Self::mir_class_has_member`]), and an
    ///   interface-shaped arm for its declared fields;
    /// * every object arm also has the `Object.prototype` members.
    pub(super) fn type_has_property_statically(&self, ty: TypeId, field: &str) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::String | Type::PyStr | Type::List(_) | Type::Tuple(_)) => field == "length",
            Some(Type::Dict(_, _)) => true,
            Some(Type::Class { name, .. }) => {
                if let Ok(Some(host)) = self.stdlib_class_of_symbol(*name)
                    && let Some(answer) =
                        smelt_stdlib::stdlib_class_instance_has_property(host, field)
                {
                    return answer;
                }
                self.mir_class_has_member(*name, field, 0)
                    || self.mir_interface_has_field(*name, field)
                    || smelt_stdlib::is_object_prototype_member(field)
            }
            _ => false,
        }
    }

    /// Return whether a named MIR class declares `member` as an instance field,
    /// method or accessor, itself or through its base-class chain.
    ///
    /// `depth` bounds the base walk so a malformed (cyclic) chain terminates.
    fn mir_class_has_member(&self, name: Symbol, member: &str, depth: usize) -> bool {
        if depth > 64 {
            return false;
        }
        let Some(class) = crate::classes::find_class(self.mir, name) else {
            return false;
        };
        // Members are compared by their JavaScript spelling: the Rust name is
        // case-folded (`timestampIsSet` -> `timestamp_is_set`).
        let named = |symbol: Symbol| self.symbol_source_name(symbol) == Ok(member);
        let has_field = class.fields.iter().any(|candidate| named(candidate.name));
        let has_accessor = class
            .descriptors
            .iter()
            .any(|descriptor| !descriptor.is_static && named(descriptor.name));
        let has_method = class.methods.iter().any(|func| {
            usize::try_from(func.0)
                .ok()
                .and_then(|index| self.mir.functions.get(index))
                .is_some_and(|function| {
                    matches!(function.origin, HirOrigin::ClassMethod { method: method_name, .. } if named(method_name))
                })
        });
        has_field
            || has_accessor
            || has_method
            || class
                .program_bases()
                .into_iter()
                .any(|base| self.mir_class_has_member(base, member, depth.saturating_add(1)))
    }

    /// How an `in` test answers for union arm `member` and the property
    /// spelled `field` (source name): by the arm's tag, or, for an interface
    /// field stored as an `Option` (an optional property), by reading that
    /// field as `smelt_union_arm`. `None` when the read cannot be spelled,
    /// which declines the presence check.
    fn union_arm_field_presence(&self, member: TypeId, field: &str) -> Option<ArmFieldPresence> {
        let Some(Type::Class { name, .. }) = self.mir.types.get(member) else {
            return Some(ArmFieldPresence::ByTag);
        };
        let Some(interface) = self.mir.interface_named(*name) else {
            return Some(ArmFieldPresence::ByTag);
        };
        let Some(declared) = crate::classes::effective_interface_fields(self.mir, interface)
            .into_iter()
            .find(|candidate| self.symbol_source_name(candidate.name) == Ok(field))
        else {
            return Some(ArmFieldPresence::ByTag);
        };
        if !matches!(self.mir.types.get(declared.ty), Some(Type::Optional(..))) {
            return Some(ArmFieldPresence::ByTag);
        }
        // A field stored with its presence answers from its key.
        if crate::presence_storage::is_presence_field(self.mir, *name, declared.name) {
            let cell = if self.is_reference_class_type(member) {
                ".0.borrow()"
            } else {
                ""
            };
            return Some(ArmFieldPresence::Optional(format!(
                "smelt_union_arm{cell}.{}.is_present()",
                self.context.names().field_text(self.mir, declared.name)
            )));
        }
        let read = if self.is_reference_class_type(member) {
            self.reference_field_read_place("smelt_union_arm", member, declared.name)
                .ok()?
        } else {
            format!(
                "smelt_union_arm.{}",
                self.context.names().field_text(self.mir, declared.name)
            )
        };
        Some(ArmFieldPresence::Optional(format!("{read}.is_some()")))
    }

    /// Return whether a named MIR interface declares a field (own or inherited).
    fn mir_interface_has_field(&self, name: Symbol, field: &str) -> bool {
        self.mir
            .interfaces
            .iter()
            .find(|interface| interface.name == name)
            .is_some_and(|interface| {
                crate::classes::effective_interface_fields(self.mir, interface)
                    .iter()
                    .any(|candidate| self.symbol_source_name(candidate.name) == Ok(field))
            })
    }

    /// Whether a union arm of type `ty` can hold a value that passes a runtime
    /// kind test (`typeof`, `Array.isArray`) for `kind`.
    ///
    /// A `None` arm is `null`/`undefined` and an optional arm can be absent;
    /// every other arm answers through the shared concrete-type map
    /// (`Type::runtime_kind` / `UnknownKind::satisfies`), the same one
    /// `static_tag_check` uses for a value that is not a union.
    fn union_member_matches_kind(&self, ty: TypeId, kind: smelt_hir::UnknownKind) -> bool {
        use smelt_hir::UnknownKind as Kind;

        match self.mir.types.get(ty) {
            Some(Type::None(_)) => matches!(kind, Kind::Null | Kind::Undefined),
            Some(Type::Optional(..)) => kind == Kind::Undefined,
            Some(member) => member
                .runtime_kind()
                .is_some_and(|actual| actual.satisfies(kind)),
            None => false,
        }
    }
}

/// Whether `ty` holds a type parameter inside a generated nominal type (a
/// class or interface argument, or a nested union), where `inside_nominal`
/// says the walk is already under one. See `emit_union_definitions`.
fn member_nests_type_param_in_nominal(mir: &Mir, ty: TypeId, inside_nominal: bool) -> bool {
    match mir.types.get(ty) {
        Some(Type::TypeParam { .. }) => inside_nominal,
        Some(Type::Class { args, .. }) => args
            .iter()
            .any(|arg| member_nests_type_param_in_nominal(mir, *arg, true)),
        Some(Type::Union(items)) => items
            .iter()
            .any(|item| member_nests_type_param_in_nominal(mir, *item, true)),
        Some(other) => other
            .children()
            .any(|child| member_nests_type_param_in_nominal(mir, child, inside_nominal)),
        None => false,
    }
}

/// The `SmeltToPropKey` impl of the union enum `target`, whose arms all name a
/// property key: the key of the arm it holds.
///
/// A key-bounded parameter (`K extends PropertyKey`) bound to `string | number`
/// is instantiated at the enum, which therefore has to satisfy the bound. An
/// arm that is one of the enum's own parameters is a key only where that
/// parameter is, so the impl carries the bound for each of `params`.
fn prop_key_impl(
    emitter: &FunctionEmitter<'_>,
    params: &[Symbol],
    target: &str,
    arms: usize,
) -> Result<String, EmitError> {
    let bounded = params
        .iter()
        .map(|param| {
            Ok(format!(
                "{}: SmeltToPropKey + {}",
                emitter.union_type_param_name(*param)?,
                crate::classes::generated_type_param_bounds(emitter.context.demand())
            ))
        })
        .collect::<Result<Vec<_>, EmitError>>()?
        .join(", ");
    let generics = if bounded.is_empty() {
        String::new()
    } else {
        format!("<{bounded}>")
    };
    let matches = (0..arms)
        .map(|index| format!("Self::M{index}(value) => value.smelt_to_prop_key()"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "impl{generics} SmeltToPropKey for {target} {{\n    fn smelt_to_prop_key(&self) -> SmeltPropKey {{ match self {{ {matches} }} }}\n}}\n"
    ))
}

/// Emit every canonical concrete union enum used by the MIR type table.
pub(crate) fn emit_union_definitions(
    mir: &Mir,
    context: &EmitContext,
) -> Result<String, EmitError> {
    let Some(function) = mir.functions.first() else {
        return Ok(String::new());
    };
    // The enums are written against the erased carrier (see
    // `reachable_types`): a program without it can spell no union.
    if !context.demand().has(Need::Unknown) {
        return Ok(String::new());
    }
    let emitter = FunctionEmitter::new(mir, context, function)?;
    // The type parameters some function bounds by a key space: the ones a
    // union enum can be bound to, and the only ones an arm can be a key as.
    let key_params: HashSet<Symbol> = mir
        .functions
        .iter()
        .flat_map(|candidate| &candidate.type_params)
        .filter(|param| crate::bound_traits::constraint_is_property_key(mir, param.constraint))
        .map(|param| param.name)
        .collect();
    let mut output = String::new();
    for (index, _) in mir.types.all().iter().enumerate() {
        let type_id = TypeId(compact_index(index, "union type index does not fit u32")?);
        let Some(members) = emitter.concrete_union_members(type_id) else {
            continue;
        };
        if context.union_instance(mir, type_id).is_some() {
            continue;
        }
        let name = context.union_name(mir, type_id);
        let params = emitter.union_type_params(type_id)?;
        // Everything inside the enum and its impl blocks renders in the enum's
        // own scope: exactly the parameters its headers declare. The probing
        // emitter above renders in the first function's scope, which neither
        // declares the enum's parameters nor may leak its own into the enum.
        let scoped = FunctionEmitter::for_generated_item(
            mir,
            context,
            function,
            params.iter().copied().collect(),
        )?;
        let emitter = &scoped;
        let declaration_generics = if params.is_empty() {
            String::new()
        } else {
            format!("<{}>", emitter.union_listed_params(type_id)?.join(", "))
        };
        let impl_generics = emitter.union_impl_generics(type_id)?;
        // `Default`'s body constructs the FIRST member's default, and a member
        // is routinely another generated type whose own `Default` carries the
        // crate bound set (`classes::GENERATED_TYPE_PARAM_BOUNDS`) — a
        // `Result<T> = Ok<T> | Err<T>` union defaults to `Ok<T>::default()`.
        // `T: Default` alone cannot prove that, so this takes the same set every
        // other generic item the crate emits takes. `Debug` shares the binding
        // and is not weakened by it: it routes through the erased view, which
        // needs `IntoSmeltUnknown` anyway.
        let default_generics = impl_generics.clone();
        let target = emitter.union_declared_type(type_id)?;
        // Render the members in the enum's OWN type-parameter environment. The
        // default environment is the first function's lexical scope, which does
        // not declare the union's parameters, so a member mentioning one erased
        // it: `type ResponseOrInit<T> = ResponseInit<T> | Response` emitted
        // `enum SmeltUnion4<T> { M0(ResponseInit<SmeltUnknown>), M1(SmeltResponse) }`
        // -- `T` declared and used by nothing (E0392), the argument the MIR type
        // carried discarded, and `T` uninferable at any construction site
        // (E0282). `declaration_generics` is derived from exactly these
        // parameters, so spelling them here is what makes the declaration and its
        // members agree. Use sites pass one argument per parameter, resolved
        // in their own scope (`FunctionEmitter::union_type_text_in`).
        let member_scope: ::std::collections::HashSet<Symbol> = params.iter().copied().collect();
        let member_substitution = TypeSubstitution::callee_emission(&member_scope);
        // A member nesting one of the enum's parameters inside a generated
        // nominal type (`M1(Some<T>)`) is `Clone` only under the full
        // generated bound set, which `#[derive(Clone)]` (`T: Clone`) does not
        // supply (E0277); such an enum spells its `Clone` with `impl_generics`.
        // Every other enum keeps the derive, so its output is unchanged.
        let bounded_clone = !params.is_empty()
            && members
                .iter()
                .any(|member| member_nests_type_param_in_nominal(mir, *member, false));
        if !bounded_clone {
            output.push_str("#[derive(Clone)]\n");
        }
        output.push_str(&format!("pub enum {name}{declaration_generics} {{\n"));
        for (member_index, member) in members.iter().enumerate() {
            let member_text = emitter
                .rust_type(*member, false, &member_substitution)?
                .into_string();
            output.push_str(&format!("    M{member_index}({member_text}),\n"));
        }
        output.push_str("}\n");
        if bounded_clone {
            output.push_str(&format!("impl{impl_generics} Clone for {target} {{\n    fn clone(&self) -> Self {{\n        match self {{\n"));
            for member_index in 0..members.len() {
                output.push_str(&format!("            Self::M{member_index}(value) => Self::M{member_index}(value.clone()),\n"));
            }
            output.push_str("        }\n    }\n}\n");
        }
        if members
            .iter()
            .any(|member| matches!(mir.types.get(*member), Some(Type::Generator { .. })))
        {
            // Generator carriers deliberately cannot cross into
            // `SmeltUnknown`: doing so would erase suspension and the selected
            // sync/async resume protocol. Generator unions therefore remain a
            // typed tagged enum consumed by `yield*` arm dispatch and omit the
            // generic erased conversion/equality implementations below.
            output.push_str(&format!(
                "impl{default_generics} ::std::fmt::Debug for {target} {{\n"
            ));
            output.push_str(
                "    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { formatter.write_str(\"SmeltGeneratorUnion\") }\n",
            );
            output.push_str("}\n\n");
            continue;
        }
        output.push_str(&format!(
            "impl{impl_generics} IntoSmeltUnknown for {target} {{\n"
        ));
        output.push_str("    fn into_smelt_unknown(self) -> SmeltUnknown {\n");
        output.push_str("        match self {\n");
        // The adapter a generic bound asks for.
        let _python_crossing = emitter.python_adapter_crossing();
        for (member_index, member) in members.iter().enumerate() {
            let erased = emitter.erase_rendered(&RustExpr::path("value"), *member)?;
            output.push_str(&format!(
                "            Self::M{member_index}(value) => {erased},\n",
                erased = erased.delimited()
            ));
        }
        output.push_str("        }\n    }\n");
        if context.demand().has(Need::PyDictOrder) {
            output.push_str(&python_value::python_union_member_text(mir, members));
        }
        output.push_str(&emitter.union_absence_tests(members)?);
        output.push_str("}\n");
        output.push_str(&format!("impl{impl_generics} {target} {{\n"));
        // Genuine dynamic boundary: recovering a union from an erased value is
        // the adapter's whole job, and `smelt-unknown-report` counts it as one.
        output.push_str("    fn from_smelt_unknown(value: SmeltUnknown) -> Self {\n");
        output.push_str(python_value::union_takes_back_carried_text(
            context.demand(),
            !params.is_empty(),
        ));
        output.push_str(&emitter.union_from_smelt_unknown_body_in_scope(members, &member_scope)?);
        output.push_str("    }\n}\n");
        output.push_str(&format!("impl{impl_generics} PartialEq for {target} {{\n"));
        output.push_str("    fn eq(&self, other: &Self) -> bool {\n");
        output.push_str(
            "        self.clone().into_smelt_unknown() == other.clone().into_smelt_unknown()\n",
        );
        output.push_str("    }\n}\n");
        // A Python union of members with Python text writes its live member's
        // `str`/`repr` (`print(max(4, 2.5))` is `4`, `max(4.0, 2)` is `4.0`).
        if emitter.union_has_py_repr(type_id) {
            output.push_str(&format!(
                "impl{impl_generics} SmeltPyRepr for {target} {{\n"
            ));
            for method in ["py_repr", "py_str"] {
                output.push_str(&format!(
                    "    fn {method}(&self) -> String {{\n        match self {{\n"
                ));
                for member_index in 0..members.len() {
                    output.push_str(&format!(
                        "            Self::M{member_index}(value) => SmeltPyRepr::{method}(value),\n"
                    ));
                }
                output.push_str("        }\n    }\n");
            }
            output.push_str("}\n");
        }
        if context.demand().has(Need::PyValue) {
            let params_text = params
                .iter()
                .map(|param| emitter.union_type_param_name(*param))
                .collect::<Result<Vec<_>, _>>()?;
            output.push_str(&python_value::python_typed_union_impl_text(
                mir,
                members,
                &impl_generics,
                target.as_str(),
                &params_text,
            ));
        }
        // `SmeltFromUnknown` is the trait form of the inherent
        // `from_smelt_unknown` emitted just above. Without it a union cannot be
        // used as a generic argument, because every lifted type parameter is
        // bounded by it — es-toolkit's specs instantiate generic helpers at
        // union types and failed with "the trait bound `SmeltUnionN:
        // SmeltFromUnknown` is not satisfied".
        output.push_str(&format!(
            "impl{impl_generics} SmeltFromUnknown for {target} {{\n"
        ));
        output.push_str("    const HOLDS_RECORD: bool = true;\n");
        if context.demand().has(Need::ListLinks) {
            output.push_str(&format!(
                "    const LIST_ITEM_KIND: &'static str = {:?};\n",
                emitter.js_type_name(type_id)
            ));
        }
        output.push_str(
            "    fn smelt_from_unknown(value: SmeltUnknown) -> Self { Self::from_smelt_unknown(value) }\n",
        );
        output.push_str("}\n");
        // A union used as a map key needs JavaScript key equality. Both halves
        // route through the erased `SmeltUnknown` view, exactly like the
        // `PartialEq` impl above, so the union agrees with `SmeltUnknown` on key
        // identity — which matters because the same map is often compared
        // against an erased one.
        output.push_str(&format!(
            "impl{impl_generics} SmeltJsKeyEq for {target} {{\n"
        ));
        output.push_str(
            "    fn same_js_key(&self, other: &Self) -> bool { self.clone().into_smelt_unknown().same_js_key(&other.clone().into_smelt_unknown()) }\n",
        );
        output.push_str(
            "    fn js_key_hash(&self) -> Option<u64> { self.clone().into_smelt_unknown().js_key_hash() }\n",
        );
        output.push_str("}\n");
        if !key_params.is_empty()
            && members.iter().all(|member| match mir.types.get(*member) {
                Some(Type::TypeParam { name: param }) => key_params.contains(param),
                _ => emitter.converts_to_prop_key_directly(*member),
            })
        {
            output.push_str(&prop_key_impl(emitter, &params, &target, members.len())?);
        }
        // Concrete unions surface as fields of generated classes, which derive
        // `Debug` and `Default`. A data-carrying enum can derive neither, and a
        // `#[derive(Debug)]` would additionally demand that every member type be
        // `Debug` (excluding `SmeltJsMap`, function members, and other runtime
        // carriers). Emit both by hand: `Debug` reuses the erased `SmeltUnknown`
        // view (always present, since the union already emits `IntoSmeltUnknown`)
        // exactly like the `PartialEq` impl above, and `Default` selects the
        // first arm, matching how `default_value` builds a concrete-union default.
        output.push_str(&format!(
            "impl{impl_generics} ::std::fmt::Debug for {target} {{\n"
        ));
        output.push_str(
            "    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {\n",
        );
        output.push_str(
            "        ::std::fmt::Debug::fmt(&self.clone().into_smelt_unknown(), formatter)\n",
        );
        output.push_str("    }\n}\n");
        let first_member = *members
            .first()
            .ok_or_else(|| EmitError::new("concrete union has no members"))?;
        let first_default = emitter.default_value(first_member)?;
        output.push_str(&format!("impl{default_generics} Default for {target} {{\n"));
        output.push_str("    fn default() -> Self {\n");
        output.push_str(&format!(
            "        Self::M0({first_default})\n",
            first_default = first_default.delimited()
        ));
        output.push_str("    }\n}\n\n");
    }
    Ok(output)
}

/// How one arm of a concrete union answers an element read `value[index]`;
/// see [`FunctionEmitter::concrete_union_index_reads`].
pub(super) enum UnionArmIndexRead {
    /// The arm holds the element: its type and the read, spelled against the
    /// arm binding `smelt_union_arm`.
    Element(TypeId, String),
    /// The arm has no element there (a tuple read past its end): JavaScript
    /// reads `undefined`.
    Absent,
}

/// How one arm of a concrete union answers a named property read; see
/// [`FunctionEmitter::concrete_union_member_reads`].
#[derive(Clone, Copy)]
#[expect(
    variant_size_differences,
    reason = "a 24-byte `Copy` value; boxing `Host` would cost `Copy` and an allocation to save ~16 bytes"
)]
pub(super) enum UnionArmRead {
    /// A record arm's declared field, of this type.
    Field(TypeId),
    /// A class arm's getter, answering this type.
    Getter(TypeId),
    /// A modeled host class's data property: its type and how it is read.
    Host(TypeId, smelt_stdlib::HostDataProperty),
    /// A `number`/`boolean` arm: JavaScript reads `undefined`.
    Absent,
}

/// How one union arm answers a `'k' in v` test
/// (`FunctionEmitter::union_arm_field_presence`).
enum ArmFieldPresence {
    /// The arm's tag decides: the arm always has the property, or never does.
    ByTag,
    /// The arm stores the property as an optional field; this boolean test
    /// of `smelt_union_arm` decides (`is_some()` on an `Option`,
    /// `is_present()` on a field stored with its presence).
    Optional(String),
}

/// How one generated-union arm's field value reaches the type of a read of
/// that field through the union (`FunctionEmitter::concrete_union_field_read_ty`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ArmReadWrap {
    /// The arm stores the read's own type.
    Plain,
    /// The arm's value is present under the read's outer layer.
    Some,
    /// The arm stores only the absent value of the read's outer layer.
    Absent,
    /// The arm stores only `null`, which the read keeps under its `undefined`.
    Null,
    /// The arm stores `T` and the read is `Option<Option<T>>`.
    PresentInBoth,
    /// The arm stores `T | undefined` and the read is `Option<Option<T>>`.
    PresentUnderNull,
    /// The read is a generated union and the arm's value is its member at
    /// this variant index.
    Variant(usize),
}
