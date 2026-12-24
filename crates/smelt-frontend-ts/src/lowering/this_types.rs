//! The polymorphic `this` type (`put(item: T): this`, `next: this | null`).
//!
//! Inside a class, `this` is the class at its own type parameters. A member read
//! through a subclass has the type its declaration gives it with the receiver's
//! type in place of `this`: `new Named<string>().put("x")` is a `Named<string>`
//! although `Shelf<T>` declares `put`. The value is the same instance either way,
//! so the read is a downcast, which keeps its identity.
//!
//! Each class's own members are recorded crate-wide with `this` as a type
//! parameter ([`crate::context::HirCtx::this_members`]), so a caller in any module
//! substitutes its receiver.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use oxc::ast::ast::{ClassElement, Expression, TSType, TSTypePredicateName};
use smelt_hir::{
    Body, Expr, ExprId, ExprKind, FunctionType, MethodSig, Symbol, Type, TypeId, TypeParamDef,
};
use std::collections::HashMap;
use std::rc::Rc;

/// What `this` names in the type annotations being lowered.
///
/// The type is interned where an annotation names it, not when a class is
/// entered: a class without a `this` type interns nothing for one.
#[derive(Debug, Clone)]
pub(in crate::lowering) struct ThisType {
    /// The class whose members are being lowered.
    class: Symbol,
    /// The class's own type parameters.
    params: Rc<[Symbol]>,
    /// Whether `this` is left open as a type parameter, for a member being
    /// recorded, instead of being the class at its own type parameters.
    open: bool,
    /// Whether a `this` annotation has been lowered since this was last cleared.
    read: bool,
}

impl ModuleBuilder<'_> {
    /// Makes `this` name `class`, whose own type parameters are `params`.
    /// Returns what it named before, for the caller to put back.
    pub(in crate::lowering) fn enter_this_type(
        &mut self,
        class: Symbol,
        params: &[TypeParamDef],
    ) -> Option<ThisType> {
        self.this_type.replace(ThisType {
            class,
            params: params.iter().map(|param| param.name).collect(),
            open: false,
            read: false,
        })
    }

    /// The type of a `this` annotation, `None` outside a class.
    pub(in crate::lowering) fn this_annotation_type(&mut self) -> Option<TypeId> {
        let this = self.this_type.as_mut()?;
        this.read = true;
        let this = this.clone();
        if this.open {
            let name = self.this_parameter();
            return Some(self.ctx.krate.types.intern(Type::TypeParam { name }));
        }
        let args = this
            .params
            .iter()
            .map(|&name| self.ctx.krate.types.intern(Type::TypeParam { name }))
            .collect();
        let name = this.class;
        Some(self.ctx.krate.types.intern(Type::Class { name, args }))
    }

    /// Whether `ty` is what a `this` annotation names here.
    fn is_this_type(&self, ty: TypeId) -> bool {
        let Some(this) = &self.this_type else {
            return false;
        };
        let types = &self.ctx.krate.types;
        match types.get(ty) {
            Some(Type::TypeParam { name }) => {
                this.open && self.ctx.krate.symbols.source(*name) == Some("this")
            }
            Some(Type::Class { name, args }) => {
                !this.open
                    && *name == this.class
                    && args.len() == this.params.len()
                    && args.iter().zip(this.params.iter()).all(|(arg, param)| {
                        matches!(types.get(*arg), Some(Type::TypeParam { name: own }) if own == param)
                    })
            }
            _ => false,
        }
    }

    /// The type `lower` gives the property `name` of the class being lowered,
    /// recorded as a receiver of a subclass reads it.
    pub(in crate::lowering) fn property_type_in_class<E>(
        &mut self,
        name: Symbol,
        lower: impl FnMut(&mut Self) -> Result<TypeId, E>,
    ) -> Result<TypeId, E> {
        let (ty, open) = self.lowered_with_open_this(lower)?;
        self.record_this_member(name, open);
        Ok(ty)
    }

    /// The signature `lower` gives a method of the class being lowered,
    /// recorded as a receiver of a subclass calls it.
    pub(in crate::lowering) fn method_signature_in_class<E>(
        &mut self,
        lower: impl FnMut(&mut Self) -> Result<MethodSig, E>,
    ) -> Result<MethodSig, E> {
        let (signature, open) = self.lowered_with_open_this(lower)?;
        let open = open.map(|method| self.signature_function_type(&method));
        self.record_this_member(signature.name, open);
        Ok(signature)
    }

    /// The function type of a method signature.
    pub(in crate::lowering) fn signature_function_type(&mut self, method: &MethodSig) -> TypeId {
        self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: method.params.iter().map(|param| param.ty).collect(),
            rest: method.rest,
            required_params: method.required_params,
            mutable_params: Vec::new(),
            return_ty: method.return_ty,
            is_async: method.is_async,
            may_throw: false,
        }))
    }

    /// Whether a `this` annotation of the class being lowered has been read, which
    /// is `read` from here on.
    fn this_type_read(&mut self, read: bool) -> bool {
        self.this_type
            .as_mut()
            .is_some_and(|this| std::mem::replace(&mut this.read, read))
    }

    /// What `lower` answers, and what it answers with `this` left open as a type
    /// parameter, when it lowers a `this` annotation in a class at all.
    fn lowered_with_open_this<T, E>(
        &mut self,
        mut lower: impl FnMut(&mut Self) -> Result<T, E>,
    ) -> Result<(T, Option<T>), E> {
        let read_before = self.this_type_read(false);
        let lowered = lower(self);
        let mentions_this = self.this_type_read(read_before);
        let lowered = lowered?;
        let Some(own) = self.this_type.clone().filter(|_| mentions_this) else {
            return Ok((lowered, None));
        };
        let records = self.ctx.krate.erasures.len();
        self.this_type = Some(ThisType {
            open: true,
            ..own.clone()
        });
        let open = lower(self).ok();
        self.this_type = Some(own);
        self.ctx.krate.erasures.truncate(records);
        Ok((lowered, open))
    }

    /// Records the member `name` of the class being lowered. Two members of one
    /// name are overloads or an accessor pair; one that mentions `this` stays.
    fn record_this_member(&mut self, name: Symbol, open: Option<TypeId>) {
        if let Some(own) = &self.this_type {
            let recorded = self
                .ctx
                .this_members
                .entry((own.class, name))
                .or_insert(open);
            *recorded = open.or(*recorded);
        }
    }

    /// The type of the member `member` as `receiver_ty` sees it: with the
    /// receiver's type in place of `this`, else as its class declares it.
    pub(in crate::lowering) fn member_type_at_receiver(
        &mut self,
        receiver_ty: TypeId,
        member: Symbol,
    ) -> Result<TypeId, SmeltError> {
        if let Some(ty) = self.this_member_type(receiver_ty, member) {
            return Ok(ty);
        }
        self.class_field_type(receiver_ty, member)
    }

    /// `value`, a member read or call just lowered, at the type its receiver
    /// gives it: `value` itself unless the declaration mentions `this` and the
    /// receiver is an instance of a subclass.
    pub(in crate::lowering) fn at_the_receivers_this_type(
        &mut self,
        value: ExprId,
        body: &mut Body,
    ) -> ExprId {
        let Some(expr) = body.expr_at(value) else {
            return value;
        };
        let (receiver, member, is_call) = match &expr.kind {
            ExprKind::Field { receiver, field } | ExprKind::OptionalField { receiver, field } => {
                (*receiver, *field, false)
            }
            ExprKind::Method {
                receiver, method, ..
            }
            | ExprKind::OptionalMethod {
                receiver, method, ..
            } => (*receiver, *method, true),
            // A method that is a virtual slot is called through its field.
            ExprKind::ClosureCall { callee, .. } => {
                let callee = body.expr_at(*callee).map(|callee| &callee.kind);
                let Some(ExprKind::Field { receiver, field }) = callee else {
                    return value;
                };
                (*receiver, *field, true)
            }
            _ => return value,
        };
        let optional = matches!(
            expr.kind,
            ExprKind::OptionalField { .. } | ExprKind::OptionalMethod { .. }
        );
        let receiver_ty = self.optional_receiver_inner_type(Self::expr_ty(body, receiver));
        let Some(member_ty) = self.this_member_type(receiver_ty, member) else {
            return value;
        };
        let at_receiver = if is_call {
            let Some(Type::Function(function)) = self.ctx.krate.types.get(member_ty) else {
                return value;
            };
            function.return_ty
        } else {
            member_ty
        };
        let ty = if optional {
            self.optional_chain_result_type(at_receiver)
        } else {
            at_receiver
        };
        Self::downcast(value, ty, body)
    }

    /// `value`, what the base class of `own` answers for `super.member` in a
    /// method of `own`, at the type `this` has in that method.
    pub(in crate::lowering) fn super_at_this_type(
        &mut self,
        value: ExprId,
        own: TypeId,
        member: Symbol,
        body: &mut Body,
    ) -> ExprId {
        let Some(&Type::Class { name, .. }) = self.ctx.krate.types.get(own) else {
            return value;
        };
        let base = self.base_at(name, &HashMap::new());
        let Some((base, args)) = base else {
            return value;
        };
        let member_ty = self.this_member_of(base, args, own, member);
        // A `super` read is a getter's; a `super` call answers the return.
        let answered = member_ty.map(|ty| match self.ctx.krate.types.get(ty) {
            Some(Type::Function(function)) => function.return_ty,
            _ => ty,
        });
        answered.map_or(value, |ty| Self::downcast(value, ty, body))
    }

    /// `value` asserted to `ty`, or `value` itself where it has that type.
    fn downcast(value: ExprId, ty: TypeId, body: &mut Body) -> ExprId {
        let Some(span) = body
            .expr_at(value)
            .filter(|expr| expr.ty != ty)
            .map(|expr| expr.span)
        else {
            return value;
        };
        body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value },
            ty,
            span,
        })
    }

    /// The type of `member` on `receiver_ty` when the nearest class that
    /// declares it spells it with `this`.
    fn this_member_type(&mut self, receiver_ty: TypeId, member: Symbol) -> Option<TypeId> {
        let bound = self
            .type_param_member_bound(receiver_ty)
            .unwrap_or(receiver_ty);
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(bound).cloned() else {
            return None;
        };
        self.this_member_of(name, args, receiver_ty, member)
    }

    /// [`Self::this_member_type`], from the class `name` at `args` up.
    fn this_member_of(
        &mut self,
        name: Symbol,
        args: Vec<TypeId>,
        receiver_ty: TypeId,
        member: Symbol,
    ) -> Option<TypeId> {
        let mut next = Some((name, args));
        // A chain is finite, but a malformed one must not loop.
        for _ in 0..64_u32 {
            let (class, class_args) = next?;
            let mut at_args = self.class_parameters_at(class, &class_args)?;
            if let Some(open) = self.ctx.this_members.get(&(class, member)).copied() {
                at_args.insert(self.this_parameter(), receiver_ty);
                return Some(self.substitute_type_params(open?, &at_args));
            }
            next = self.base_at(class, &at_args);
        }
        None
    }

    /// The type parameters of `class` at the arguments `args`.
    pub(in crate::lowering) fn class_parameters_at(
        &mut self,
        class: Symbol,
        args: &[TypeId],
    ) -> Option<HashMap<Symbol, TypeId>> {
        let params = match self.class_by_symbol(class) {
            Some(item) => item.type_params.clone(),
            None => self
                .ctx
                .class_type_params
                .get(&class)
                .cloned()
                .unwrap_or_default(),
        };
        self.type_argument_substitution(&params, args, self.span(0, 0))
            .ok()
    }

    /// The class `class` extends and the arguments its `extends` clause gives it,
    /// in the type parameters of `class`. Known before `class` lowers.
    pub(in crate::lowering) fn declared_base(
        &self,
        class: Symbol,
    ) -> Option<(Symbol, Vec<TypeId>)> {
        match self.class_by_symbol(class) {
            Some(item) => Some((item.base?, item.base_args.clone())),
            None => self
                .classes
                .base_of_symbol(class)
                .or_else(|| self.types.class_base_ahead(class))
                .or_else(|| self.ctx.class_bases.get(&class))
                .cloned(),
        }
    }

    /// The class `class` extends and the arguments it gives it, `at_args` being
    /// what the type parameters of `class` are. Known before `class` lowers.
    fn base_at(
        &mut self,
        class: Symbol,
        at_args: &HashMap<Symbol, TypeId>,
    ) -> Option<(Symbol, Vec<TypeId>)> {
        let (base, args) = self.declared_base(class)?;
        let args = args
            .into_iter()
            .map(|arg| self.substitute_type_params(arg, at_args))
            .collect();
        Some((base, args))
    }

    /// The return type of `method` on `class` at `args` as the crate-wide pass
    /// over the declarations recorded it, for a class not lowered yet: the
    /// class's own method, or the one it inherits.
    pub(in crate::lowering) fn predeclared_method_return(
        &mut self,
        class: Symbol,
        args: &[TypeId],
        method: Symbol,
    ) -> Option<TypeId> {
        let mut next = Some((class, args.to_vec()));
        // A chain is finite, but a malformed one must not loop.
        for _ in 0..64_u32 {
            let (name, class_args) = next?;
            let at_args = self.class_parameters_at(name, &class_args)?;
            // A class declared in a body is known to this module alone.
            let predeclared = [
                self.types.alias_fields(name),
                self.ctx.type_alias_fields.get(&name),
            ]
            .into_iter()
            .flatten()
            .flatten()
            .filter(|field| field.name == method)
            .find_map(|field| match self.ctx.krate.types.get(field.ty) {
                Some(Type::Function(function)) => Some(function.return_ty),
                _ => None,
            });
            if let Some(return_ty) = predeclared {
                return Some(self.substitute_type_params(return_ty, &at_args));
            }
            next = self.base_at(name, &at_args);
        }
        None
    }

    /// Records the base class of `class`, by the name its `extends` clause gives.
    pub(in crate::lowering) fn predeclare_class_base(
        &mut self,
        name: Symbol,
        class: &oxc::ast::ast::Class<'_>,
    ) {
        let Some(heritage) = &class.heritage else {
            return;
        };
        let Expression::Identifier(base) = &heritage.expression else {
            return;
        };
        let base = match self.container_base(&base.name) {
            Some(container) => container,
            None => self.resolve_type_reference_symbol(base.name.as_str()),
        };
        let args = heritage
            .type_arguments
            .iter()
            .flat_map(|given| &given.params)
            .map(|arg| self.ts_type_to_hir(arg))
            .collect::<Result<Vec<_>, _>>();
        if let Ok(args) = args
            && base != name
        {
            self.ctx.class_bases.insert(name, (base, args));
        }
    }

    /// Records what the methods of the class being lowered prove of their
    /// receiver (`isLeaf(): this is Leaf`).
    pub(in crate::lowering) fn record_receiver_predicates(
        &mut self,
        elements: &[ClassElement<'_>],
    ) {
        let Some(class) = self.this_type.as_ref().map(|own| own.class) else {
            return;
        };
        for element in elements {
            let ClassElement::MethodDefinition(method) = element else {
                continue;
            };
            let annotation = method.value.return_type.as_ref();
            let Some(TSType::TSTypePredicate(predicate)) =
                annotation.map(|annotation| &annotation.type_annotation)
            else {
                continue;
            };
            let (TSTypePredicateName::This(_), Some(target)) =
                (&predicate.parameter_name, &predicate.type_annotation)
            else {
                continue;
            };
            let Ok(name) = self.property_key_symbol(&method.key) else {
                continue;
            };
            if let Ok(target) = self.ts_type_to_hir(&target.type_annotation) {
                self.ctx
                    .receiver_predicates
                    .insert((class, name, predicate.asserts), target);
            }
        }
    }

    /// What `method`, called on `receiver_ty`, proves of its receiver: a class
    /// below the receiver's. `None` when it proves nothing new.
    pub(in crate::lowering) fn receiver_predicate(
        &mut self,
        receiver_ty: TypeId,
        method: Symbol,
        asserts: bool,
    ) -> Option<TypeId> {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(receiver_ty).cloned()
        else {
            return None;
        };
        let mut next = Some((name, args));
        // A chain is finite, but a malformed one must not loop.
        for _ in 0..64_u32 {
            let (class, class_args) = next?;
            let at_args = self.class_parameters_at(class, &class_args)?;
            let proven = self.ctx.receiver_predicates.get(&(class, method, asserts));
            if let Some(&target) = proven {
                let target = self.substitute_type_params(target, &at_args);
                return self.is_class_below(target, name).then_some(target);
            }
            next = self.base_at(class, &at_args);
        }
        None
    }

    /// Whether `ty` is a class that extends `ancestor`, directly or not.
    fn is_class_below(&mut self, ty: TypeId, ancestor: Symbol) -> bool {
        let Some(Type::Class { name, args }) = self.ctx.krate.types.get(ty).cloned() else {
            return false;
        };
        let mut next = Some((name, args));
        // A chain is finite, but a malformed one must not loop.
        for _ in 0..64_u32 {
            let Some((class, class_args)) = next else {
                return false;
            };
            if class == ancestor && class != name {
                return true;
            }
            next = self
                .class_parameters_at(class, &class_args)
                .and_then(|at_args| self.base_at(class, &at_args));
        }
        false
    }

    /// Whether `ty` mentions a type parameter anywhere but in what `this` names.
    pub(in crate::lowering) fn mentions_type_param_beside_this(&self, ty: TypeId) -> bool {
        if self.is_this_type(ty) {
            return false;
        }
        match self.ctx.krate.types.get(ty) {
            Some(Type::TypeParam { .. }) => true,
            Some(other) => other
                .children()
                .any(|child| self.mentions_type_param_beside_this(child)),
            None => false,
        }
    }

    /// The type parameter that stands for `this` in a recorded member. `this` is
    /// a reserved word, so no declared parameter has its name.
    fn this_parameter(&mut self) -> Symbol {
        self.intern_source_name("this")
    }
}
