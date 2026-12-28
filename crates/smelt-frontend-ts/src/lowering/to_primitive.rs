//! `ToPrimitive` of an object that converts itself.
//!
//! JavaScript turns an object into a primitive by calling the object's own
//! members, in an order the place that converts picks with a *hint*:
//!
//! - hint `string` (`` `${x}` ``, `String(x)`, a computed key, an array element
//!   being joined): `[Symbol.toPrimitive]("string")`, else `toString()`, else
//!   `valueOf()`;
//! - hint `default` (`"" + x`): `[Symbol.toPrimitive]("default")`, else
//!   `valueOf()`, else `toString()`;
//! - hint `number` (`Number(x)`, `+x`, `x < y`): the same order with
//!   `"number"`.
//!
//! `toString` or `valueOf` answering an object is skipped. Every object
//! inherits a `toString` and a `valueOf` (the object itself, so always skipped)
//! it did not declare. The inherited `toString` answers `[object Object]`, or
//! what `[Symbol.toStringTag]` holds in the place of `Object`.
//!
//! Where the type of the object declares the member that answers, and says the
//! answer is a primitive, the conversion is that member's typed call. Where the
//! type cannot say which member answers (an erased value, a record whose
//! members may be functions, an optional member, a member typed `any`), the
//! object decides at run time: the `string` hint through the runtime's string
//! conversion (`smelt_erased_object_to_string`), the other two through
//! [`PrimitiveCastOp::ToPrimitive`].

use crate::lowering::body_arena::BodyArena;
use smelt_hir::{
    Body, ErasureReason, Expr, ExprId, ExprKind, FunctionType, Literal, PrimitiveCastOp, Symbol,
    Type, TypeId,
};

use super::ModuleBuilder;
use super::erasure::NotNewErasure;

/// Which kind of primitive the converting place prefers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::lowering) enum PrimitiveHint {
    /// A string conversion.
    String,
    /// A `+` whose other operand decides between text and number.
    Default,
    /// A numeric conversion.
    Number,
}

impl PrimitiveHint {
    /// The text `[Symbol.toPrimitive]` receives.
    const fn text(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Default => "default",
            Self::Number => "number",
        }
    }

    /// The members tried after `[Symbol.toPrimitive]`, in order. The `string`
    /// hint stops at `toString`, which every object has.
    const fn members(self) -> &'static [&'static str] {
        match self {
            Self::String => &["toString"],
            Self::Default | Self::Number => &["valueOf", "toString"],
        }
    }
}

/// How an object's type says it converts itself.
#[derive(Debug, Clone)]
pub(in crate::lowering) enum OwnConversion {
    /// A class method.
    Method {
        /// The method called.
        name: Symbol,
        /// What it answers.
        return_ty: TypeId,
        /// Whether it takes the hint.
        takes_hint: bool,
    },
    /// A function held in a property (an interface member, an arrow field).
    Property {
        /// The property read.
        name: Symbol,
        /// The function it holds.
        function: FunctionType,
        /// Whether it takes the hint.
        takes_hint: bool,
    },
    /// The inherited `toString`, naming the object by its
    /// `[Symbol.toStringTag]`, a string property.
    Tag {
        /// The property read.
        name: Symbol,
    },
    /// The type declares a converting member without saying what calling it
    /// answers: the object decides at run time.
    Dynamic,
}

/// A converting member as its class or interface declares it.
enum DeclaredMember {
    /// A method with these parameters.
    Method(Vec<TypeId>),
    /// A property of this type.
    Property(TypeId),
}

impl ModuleBuilder<'_> {
    /// How an object of type `ty` converts itself under `hint`; `None` when its
    /// type declares no member JavaScript would call, so the conversion is the
    /// inherited one.
    pub(in crate::lowering) fn own_conversion(
        &mut self,
        ty: TypeId,
        hint: PrimitiveHint,
    ) -> Option<OwnConversion> {
        let Some(&Type::Class { name: class, .. }) = self.ctx.krate.types.get(ty) else {
            return None;
        };
        if self.stdlib_class_of_type(ty).is_some() {
            return None;
        }
        let to_primitive = smelt_stdlib::runtime_symbols::markers::SMELT_SYMBOL_TO_PRIMITIVE;
        let candidates = std::iter::once(to_primitive).chain(hint.members().iter().copied());
        for source_name in candidates {
            let name = self.intern_source_name(source_name);
            let Some(member) = self.declared_member(class, ty, name) else {
                continue;
            };
            return Some(self.member_conversion(ty, name, member, source_name == to_primitive));
        }
        // No number is written `[object ...]`, whatever the tag.
        if hint == PrimitiveHint::Number {
            return None;
        }
        self.tag_conversion(class, ty)
    }

    /// The conversion of an object of the class or interface `class`, whose
    /// instance type is `ty`, by its `[Symbol.toStringTag]`, if it declares one.
    fn tag_conversion(&mut self, class: Symbol, ty: TypeId) -> Option<OwnConversion> {
        let tag = smelt_stdlib::runtime_symbols::markers::SMELT_SYMBOL_TO_STRING_TAG;
        let name = self.intern_source_name(tag);
        let member = self.declared_member(class, ty, name)?;
        let is_text = matches!(member, DeclaredMember::Property(tag_ty)
            if self.ctx.krate.types.get(tag_ty) == Some(&Type::String));
        Some(if is_text {
            OwnConversion::Tag { name }
        } else {
            OwnConversion::Dynamic
        })
    }

    /// The conversion that calls `member`, the member `name` of `ty`.
    fn member_conversion(
        &mut self,
        ty: TypeId,
        name: Symbol,
        member: DeclaredMember,
        is_to_primitive: bool,
    ) -> OwnConversion {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        // `[Symbol.toPrimitive]` receives the hint, `toString` and `valueOf`
        // nothing; any other parameter list is left to the erased call.
        let hint_arguments = |params: &[TypeId]| match params {
            [] => Some(false),
            [hint] if is_to_primitive && *hint == string_ty => Some(true),
            _ => None,
        };
        // An abstract or overridden method is called through the slot the class
        // keeps for it, as `object.toString()` is: only the slot knows which
        // class the object really is.
        let member = match member {
            DeclaredMember::Method(params)
                if self.receiver_has_callable_storage_field(ty, name) =>
            {
                self.declared_property(ty, name)
                    .unwrap_or(DeclaredMember::Method(params))
            }
            declared => declared,
        };
        match member {
            DeclaredMember::Method(params) => {
                let Some(takes_hint) = hint_arguments(&params) else {
                    return OwnConversion::Dynamic;
                };
                let records = self.ctx.krate.erasures.len();
                let resolved = self.resolve_method(ty, name, oxc::span::Span::new(0, 0));
                self.ctx.krate.erasures.truncate(records);
                match resolved {
                    Ok((return_ty, _)) if self.is_primitive_answer(return_ty) => {
                        OwnConversion::Method {
                            name,
                            return_ty,
                            takes_hint,
                        }
                    }
                    _ => OwnConversion::Dynamic,
                }
            }
            DeclaredMember::Property(field_ty) => {
                let Some(Type::Function(function)) = self.ctx.krate.types.get(field_ty).cloned()
                else {
                    return OwnConversion::Dynamic;
                };
                match hint_arguments(&function.params) {
                    Some(takes_hint)
                        if function.rest.is_none()
                            && !function.is_async
                            && self.is_primitive_answer(function.return_ty) =>
                    {
                        OwnConversion::Property {
                            name,
                            function,
                            takes_hint,
                        }
                    }
                    _ => OwnConversion::Dynamic,
                }
            }
        }
    }

    /// The member `name` of the class or interface `class`, whose instance type
    /// is `ty`: its own, or inherited from a source class.
    fn declared_member(
        &mut self,
        class: Symbol,
        ty: TypeId,
        name: Symbol,
    ) -> Option<DeclaredMember> {
        let mut link = Some(class);
        for _ in 0_u32..64 {
            let Some(symbol) = link else { break };
            if let Some(params) = self.class_method_params(symbol, name) {
                return Some(DeclaredMember::Method(params));
            }
            if self.class_by_symbol(symbol).is_some_and(|item| {
                item.fields.iter().any(|field| field.name == name)
                    || item
                        .descriptors
                        .iter()
                        .any(|descriptor| descriptor.name == name && !descriptor.is_static)
            }) {
                return self.declared_property(ty, name);
            }
            link = self.class_symbol_base(symbol);
        }
        let declared = self.find_interface(class).is_some_and(|interface| {
            interface.fields.iter().any(|field| field.name == name)
                || interface.methods.iter().any(|method| method.name == name)
        });
        if declared {
            return self.declared_property(ty, name);
        }
        // The class being lowered records its fields nowhere above: ask for the
        // member's type, which is a function only where the class declares it.
        let is_class = self.classes.base_of_symbol(class).is_some()
            || self
                .ctx
                .krate
                .symbols
                .source(class)
                .is_some_and(|spelling| self.classes.methods(spelling).is_some());
        if !is_class {
            return None;
        }
        match self.declared_property(ty, name) {
            Some(DeclaredMember::Property(field_ty))
                if matches!(self.ctx.krate.types.get(field_ty), Some(Type::Function(_))) =>
            {
                Some(DeclaredMember::Property(field_ty))
            }
            _ => None,
        }
    }

    /// The property `name` of `ty`, at the type a read of it has.
    fn declared_property(&mut self, ty: TypeId, name: Symbol) -> Option<DeclaredMember> {
        let records = self.ctx.krate.erasures.len();
        let field_ty = self.class_field_type(ty, name);
        self.ctx.krate.erasures.truncate(records);
        field_ty.ok().map(DeclaredMember::Property)
    }

    /// The parameter types of the instance method `name` the class `symbol`
    /// itself declares, abstract ones included.
    fn class_method_params(&self, symbol: Symbol, name: Symbol) -> Option<Vec<TypeId>> {
        let signature_params = |signature: &smelt_hir::MethodSig| {
            signature.params.iter().map(|param| param.ty).collect()
        };
        if let Some(spelling) = self.ctx.krate.symbols.source(symbol)
            && let Some(method) = self
                .classes
                .methods(spelling)
                .and_then(|methods| methods.iter().find(|method| method.name == name))
        {
            return Some(signature_params(method));
        }
        let class = self.class_by_symbol(symbol)?;
        let declared = class.methods.iter().find_map(|method| {
            match self.ctx.krate.items.get(usize::try_from(method.0).ok()?) {
                Some(smelt_hir::Item::Function(function)) if function.name == name => {
                    Some(function.params.iter().map(|param| param.ty).collect())
                }
                _ => None,
            }
        });
        declared.or_else(|| {
            class
                .abstract_methods
                .iter()
                .find(|method| method.name == name)
                .map(signature_params)
        })
    }

    /// Whether every value of `ty` is a primitive, which `ToPrimitive` takes as
    /// the answer; a symbol is one too, but converting it on throws, so it is
    /// left to the run-time rule.
    fn is_primitive_answer(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(
                Type::String | Type::Bool | Type::Int | Type::Float | Type::BigInt | Type::None(_),
            ) => true,
            Some(Type::Optional(inner, _)) => self.is_primitive_answer(*inner),
            Some(Type::Union(arms)) => arms.iter().all(|arm| self.is_primitive_answer(*arm)),
            _ => false,
        }
    }

    /// The primitive the object `object` (of type `ty`) answers through
    /// `conversion`. A [`OwnConversion::Dynamic`] object under the `string` hint
    /// is the object itself, erased: the string conversion that follows calls
    /// its members.
    pub(in crate::lowering) fn call_own_conversion(
        &mut self,
        object: ExprId,
        conversion: OwnConversion,
        hint: PrimitiveHint,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> ExprId {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let arguments = |takes_hint: bool, arena: &mut Body| {
            if !takes_hint {
                return Vec::new();
            }
            vec![arena.push_expr(Expr {
                kind: ExprKind::Literal(Literal::String(hint.text().to_owned())),
                ty: string_ty,
                span,
            })]
        };
        match conversion {
            OwnConversion::Method {
                name,
                return_ty,
                takes_hint,
            } => {
                let args = arguments(takes_hint, body);
                body.push_expr(Expr {
                    kind: ExprKind::Method {
                        receiver: object,
                        method: name,
                        args,
                        type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
                    },
                    ty: return_ty,
                    span,
                })
            }
            OwnConversion::Property {
                name,
                function,
                takes_hint,
            } => {
                let args = arguments(takes_hint, body);
                let return_ty = function.return_ty;
                let function_ty = self.ctx.krate.types.intern(Type::Function(function));
                let callee = body.push_expr(Expr {
                    kind: ExprKind::Field {
                        receiver: object,
                        field: name,
                    },
                    ty: function_ty,
                    span,
                });
                body.push_expr(Expr {
                    kind: ExprKind::ClosureCall { callee, args },
                    ty: return_ty,
                    span,
                })
            }
            OwnConversion::Tag { name } => {
                let join = |lhs, rhs, arena: &mut Body| {
                    let kind = ExprKind::BinOp {
                        op: smelt_hir::BinOp::Add,
                        lhs,
                        rhs,
                    };
                    let ty = string_ty;
                    arena.push_expr(Expr { kind, ty, span })
                };
                let [open, close] = ["[object ", "]"].map(|text| {
                    body.push_expr(Expr {
                        kind: ExprKind::Literal(Literal::String(text.to_owned())),
                        ty: string_ty,
                        span,
                    })
                });
                let tag = body.push_expr(Expr {
                    kind: ExprKind::Field {
                        receiver: object,
                        field: name,
                    },
                    ty: string_ty,
                    span,
                });
                let opened = join(open, tag, body);
                join(opened, close, body)
            }
            OwnConversion::Dynamic => {
                let erased_ty = self.erase(ErasureReason::ByName);
                let erased = body.push_expr(Expr {
                    kind: ExprKind::TypeAssert { value: object },
                    ty: erased_ty,
                    span,
                });
                self.dynamic_primitive(erased, hint, span, body)
            }
        }
    }

    /// `value`, whose type cannot say whether it is an object that converts
    /// itself, as the primitive it answers under `hint`.
    ///
    /// The string conversion codegen spells already applies the `string` hint
    /// to such a value, so that hint returns it unchanged.
    pub(in crate::lowering) fn dynamic_primitive(
        &mut self,
        value: ExprId,
        hint: PrimitiveHint,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> ExprId {
        let op = match hint {
            PrimitiveHint::String => return value,
            PrimitiveHint::Default => PrimitiveCastOp::ToPrimitive,
            PrimitiveHint::Number => PrimitiveCastOp::ToNumericPrimitive,
        };
        // not a new erasure: the operator reads one primitive off the value,
        // and the node is dropped where no object of the program converts
        // itself this way.
        let ty = self.unknown_type(NotNewErasure::ErasedUpstream);
        body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast { op, operand: value },
            ty,
            span,
        })
    }

    /// Make `converted`, when it is a [`Self::dynamic_primitive`], answer the
    /// text of the primitive: the only thing a concatenation reads of it.
    pub(in crate::lowering) fn read_primitive_as_text(
        &mut self,
        converted: ExprId,
        body: &mut Body,
    ) {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        if let Some(node) = body.expr_at_mut(converted)
            && matches!(node.kind, ExprKind::PrimitiveCast { op, .. } if op.converts_objects())
        {
            node.ty = string_ty;
        }
    }

    /// Whether a value of `ty` may be an object only the running program can
    /// convert: an erased value, a type parameter, a record, or a union or
    /// optional holding one.
    pub(in crate::lowering) fn may_convert_dynamically(&self, ty: TypeId) -> bool {
        let bound = self.type_param_constraint_or_self(ty);
        match self.ctx.krate.types.get(bound) {
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Mapped(_)) => true,
            // A parameter bounded by a class holds an instance of it.
            Some(Type::Class { .. }) => bound != ty,
            Some(Type::Dict(_, value)) => self.may_hold_function(*value),
            Some(Type::Optional(inner, _)) => self.may_convert_dynamically(*inner),
            Some(Type::Union(arms)) => arms.iter().any(|arm| {
                matches!(self.ctx.krate.types.get(*arm), Some(Type::Class { .. }))
                    || self.may_convert_dynamically(*arm)
            }),
            _ => false,
        }
    }

    /// Whether a value of `ty` may be an object.
    pub(in crate::lowering) fn may_be_object(&self, ty: TypeId) -> bool {
        self.may_convert_dynamically(ty)
            || match self.ctx.krate.types.get(ty) {
                Some(Type::Class { .. } | Type::List(_) | Type::Tuple(_)) => true,
                Some(Type::Optional(inner, _)) => self.may_be_object(*inner),
                _ => false,
            }
    }

    /// The operands of `target += right`: an object beside a string converts as
    /// it does for `target + right`.
    pub(in crate::lowering) fn compound_addition_operands(
        &mut self,
        target: ExprId,
        right: ExprId,
        right_span: oxc::span::Span,
        body: &mut Body,
    ) -> (ExprId, ExprId) {
        let hint = PrimitiveHint::Default;
        let [target_ty, right_ty] = [target, right].map(|operand| Self::expr_ty(body, operand));
        let concatenates = self.ctx.krate.types.get(target_ty) == Some(&Type::String);
        if (concatenates || self.addition_is_dynamic(target_ty, right_ty))
            && self.may_be_object(right_ty)
        {
            let converted =
                self.primitive_operand(right, hint, right_span.start, right_span.end, body);
            if concatenates {
                self.read_primitive_as_text(converted, body);
            }
            return (target, converted);
        }
        (target, right)
    }

    /// Whether an object of type `ty`, or of the type an optional `ty` holds,
    /// converts itself through a member its type declares.
    fn declares_conversion(&mut self, ty: TypeId, hint: PrimitiveHint) -> bool {
        let (present, ..) = smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        self.own_conversion(present, hint).is_some()
    }

    /// The operands of a binary operator that converts an object to a
    /// primitive, each through [`Self::primitive_operand`] under its hint
    /// (`None`: the operand converts no object).
    ///
    /// JavaScript evaluates both operands before it converts either. When the
    /// left one converts by a call, both are therefore bound first, unless the
    /// right one is a literal, which has nothing to run or to observe.
    pub(in crate::lowering) fn primitive_operands(
        &mut self,
        operands: [(ExprId, Option<PrimitiveHint>, oxc::span::Span); 2],
        body: &mut Body,
    ) -> (ExprId, ExprId) {
        let [(mut lhs, lhs_hint, lhs_span), (mut rhs, rhs_hint, rhs_span)] = operands;
        let lhs_ty = Self::expr_ty(body, lhs);
        let rhs_is_literal = matches!(
            body.expr_at(rhs).map(|expr| &expr.kind),
            Some(ExprKind::Literal(_))
        );
        let bound =
            !rhs_is_literal && lhs_hint.is_some_and(|hint| self.declares_conversion(lhs_ty, hint));
        let span = self.span(lhs_span.start, lhs_span.end);
        let block = bound.then(|| {
            let (opened, reads) = Self::bound_pair(lhs, rhs, span, body);
            [lhs, rhs] = reads;
            opened
        });
        if let Some(hint) = lhs_hint {
            lhs = self.primitive_operand(lhs, hint, lhs_span.start, lhs_span.end, body);
        }
        if let Some(opened) = block {
            let ty = Self::expr_ty(body, lhs);
            lhs = Self::finish_block(opened, lhs, ty, span, body);
        }
        if let Some(hint) = rhs_hint {
            rhs = self.primitive_operand(rhs, hint, rhs_span.start, rhs_span.end, body);
        }
        (lhs, rhs)
    }

    /// The operand of a numeric conversion (`Number(x)`, `+x`, `x < y`): an
    /// object is the primitive it converts itself to under the `number` hint,
    /// and any other operand is unchanged.
    pub(in crate::lowering) fn numeric_primitive_operand(
        &mut self,
        operand: ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> ExprId {
        let hint = PrimitiveHint::Number;
        let ty = Self::expr_ty(body, operand);
        if let Some(conversion) = self.own_conversion(ty, hint) {
            // A numeric operator reads these answers at their own type; the
            // rest (a bigint, an optional) it reads off the erased primitive.
            let numeric = match &conversion {
                OwnConversion::Method { return_ty, .. } => self.is_numeric_answer(*return_ty),
                OwnConversion::Property { function, .. } => {
                    self.is_numeric_answer(function.return_ty)
                }
                OwnConversion::Tag { .. } | OwnConversion::Dynamic => false,
            };
            let conversion = if numeric {
                conversion
            } else {
                OwnConversion::Dynamic
            };
            return self.call_own_conversion(operand, conversion, hint, span, body);
        }
        match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::List(item_ty)) if self.element_converts_itself(item_ty) => {
                let source_span = oxc::span::Span::new(span.start, span.end);
                self.list_items_to_string(operand, item_ty, source_span, body)
            }
            Some(Type::Optional(..)) if self.declares_conversion(ty, hint) => {
                self.call_own_conversion(operand, OwnConversion::Dynamic, hint, span, body)
            }
            // A record is no operand of a numeric operator, so it is read as
            // the erased object it may convert as.
            Some(Type::Dict(..)) if self.may_convert_dynamically(ty) => {
                self.call_own_conversion(operand, OwnConversion::Dynamic, hint, span, body)
            }
            _ if self.may_convert_dynamically(ty) => {
                self.dynamic_primitive(operand, hint, span, body)
            }
            _ => operand,
        }
    }

    /// Whether a numeric operator reads a value of `ty` at that type.
    fn is_numeric_answer(&self, ty: TypeId) -> bool {
        matches!(
            self.ctx.krate.types.get(ty),
            Some(Type::Int | Type::Float | Type::String | Type::Bool)
        )
    }

    /// The span of the expression `operand`.
    pub(in crate::lowering) fn operand_span(
        &self,
        operand: ExprId,
        body: &Body,
    ) -> smelt_hir::Span {
        body.expr_at(operand)
            .map_or_else(|| self.span(0, 0), |expr| expr.span)
    }

    /// `operand` of an operator that reads one number (`x * y`, `-x`): an object
    /// is the number of the primitive it converts itself to, and any other
    /// operand is unchanged.
    pub(in crate::lowering) fn number_of_object(
        &mut self,
        operand: ExprId,
        body: &mut Body,
    ) -> ExprId {
        let float_ty = self.ctx.krate.types.intern(Type::Float);
        let span = self.operand_span(operand, body);
        let primitive = self.numeric_primitive_operand(operand, span, body);
        let primitive_ty = Self::expr_ty(body, primitive);
        if primitive == operand || !self.is_numeric_answer(primitive_ty) || primitive_ty == float_ty
        {
            return primitive;
        }
        body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToJsNumber,
                operand: primitive,
            },
            ty: float_ty,
            span,
        })
    }

    /// The operand of `-x` or `~x`: a primitive or a date at the type the operator
    /// answers ([`Self::numeric_operand`]), and an object whose type says how it
    /// converts itself as the number it answers. The operator asks an erased
    /// operand itself.
    pub(in crate::lowering) fn negated_operand(
        &mut self,
        operand: ExprId,
        body: &mut Body,
    ) -> ExprId {
        if self.declares_conversion(Self::expr_ty(body, operand), PrimitiveHint::Number) {
            return self.number_of_object(operand, body);
        }
        let value = self.numeric_operand(operand, body);
        if self.may_convert_dynamically(Self::expr_ty(body, value)) {
            return value;
        }
        self.number_of_object(value, body)
    }

    /// The operands of the numeric operator `op` (not `+`), an object on either
    /// side converted by [`Self::numeric_primitive_operand`]. An operator other
    /// than a comparison then takes the primitive's number; a comparison of
    /// two strings compares them as text.
    pub(in crate::lowering) fn numeric_primitive_operands(
        &mut self,
        op: smelt_hir::BinOp,
        lhs: ExprId,
        rhs: ExprId,
        body: &mut Body,
    ) -> (ExprId, ExprId) {
        let convert = |builder: &mut Self, operand: ExprId, arena: &mut Body| {
            if !op.is_comparison() {
                return builder.number_of_object(operand, arena);
            }
            let span = builder.operand_span(operand, arena);
            builder.numeric_primitive_operand(operand, span, arena)
        };
        let hint = PrimitiveHint::Number;
        let lhs_ty = Self::expr_ty(body, lhs);
        let rhs_is_literal = matches!(
            body.expr_at(rhs).map(|expr| &expr.kind),
            Some(ExprKind::Literal(_))
        );
        if rhs_is_literal || !self.declares_conversion(lhs_ty, hint) {
            let left = convert(self, lhs, body);
            return (left, convert(self, rhs, body));
        }
        let span = body
            .expr_at(lhs)
            .map_or_else(|| self.span(0, 0), |expr| expr.span);
        let (block, [held_lhs, held_rhs]) = Self::bound_pair(lhs, rhs, span, body);
        let left = convert(self, held_lhs, body);
        let left_ty = Self::expr_ty(body, left);
        let left = Self::finish_block(block, left, left_ty, span, body);
        (left, convert(self, held_rhs, body))
    }

    /// A block that binds `lhs` and then `rhs`, and a read of each.
    fn bound_pair(
        lhs: ExprId,
        rhs: ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> (smelt_hir::BlockId, [ExprId; 2]) {
        let block = body.push_block(span);
        let reads = [lhs, rhs].map(|operand| {
            let ty = Self::expr_ty(body, operand);
            let local = Self::bind_in_block(block, operand, ty, span, body);
            body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty,
                span,
            })
        });
        (block, reads)
    }

    /// Whether a value of `ty` may be a function.
    fn may_hold_function(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Unknown | Type::Function(_)) => true,
            Some(Type::Optional(inner, _)) => self.may_hold_function(*inner),
            Some(Type::Union(arms)) => arms.iter().any(|arm| self.may_hold_function(*arm)),
            _ => false,
        }
    }

    /// Whether an array element of type `ty` needs its own conversion before
    /// `join` (or an array's string) joins it: an object that converts itself,
    /// or an optional, array or tuple of such.
    pub(in crate::lowering) fn element_converts_itself(&mut self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty).cloned() {
            Some(Type::Class { .. }) => self.own_conversion(ty, PrimitiveHint::String).is_some(),
            Some(Type::Optional(inner, _) | Type::List(inner)) => {
                self.element_converts_itself(inner)
            }
            Some(Type::Tuple(items)) => {
                let mut any = false;
                for item in items {
                    any |= self.element_converts_itself(item);
                }
                any
            }
            _ => false,
        }
    }

    /// The elements of the array `items` as strings, each converted as `join`
    /// converts it: `items.map(item => String(item))`, where an absent item
    /// is the empty string.
    pub(in crate::lowering) fn list_items_to_string(
        &mut self,
        items: ExprId,
        item_ty: TypeId,
        source_span: oxc::span::Span,
        body: &mut Body,
    ) -> ExprId {
        let span = self.span(source_span.start, source_span.end);
        let item_name = self.intern_synthesized_name("__smelt_item");
        let mut closure_body = Body::new(None, span);
        let item_local = closure_body.push_local(smelt_hir::LocalDecl {
            name: Some(item_name),
            ty: item_ty,
            mutable: false,
            span,
        });
        closure_body.params.push(item_local);
        let item = closure_body.push_expr(Expr {
            kind: ExprKind::Local(item_local),
            ty: item_ty,
            span,
        });
        let text = self.array_element_text(item, item_ty, source_span, &mut closure_body);
        let return_ty = Self::expr_ty(&closure_body, text);
        closure_body.push_stmt(smelt_hir::Stmt::Return(Some(text)));
        let body_id = self.ctx.krate.push_body(closure_body);
        let closure_ty = self.ctx.krate.types.intern(Type::Function(FunctionType {
            params: vec![item_ty],
            rest: None,
            required_params: None,
            mutable_params: Vec::new(),
            return_ty,
            is_async: false,
            // MIR marks a closure whose body can throw (a throwing
            // `toString`), as it does for every lowered arrow.
            may_throw: false,
        }));
        let callback = body.push_expr(Expr {
            kind: ExprKind::Closure(smelt_hir::ClosureExpr {
                params: vec![smelt_hir::Param {
                    name: item_name,
                    local: item_local,
                    ty: item_ty,
                    span,
                }],
                rest: None,
                required_params: None,
                return_ty,
                captures: Vec::new(),
                body: body_id,
                name: None,
                length: None,
                function_item: None,
                this_binding: smelt_hir::ClosureThis::Own,
                span,
            }),
            ty: closure_ty,
            span,
        });
        let ty = self.ctx.krate.types.intern(Type::List(return_ty));
        body.push_expr(Expr {
            kind: ExprKind::ListCallback {
                op: smelt_hir::ListCallbackOp::Map,
                walk: smelt_hir::ListWalk::Method,
                list: items,
                callback,
            },
            ty,
            span,
        })
    }

    /// The text one array element joins as: its string, empty for an absent
    /// element. A nested array is the list of its own elements' texts, which
    /// joins as its string.
    fn array_element_text(
        &mut self,
        item: ExprId,
        item_ty: TypeId,
        source_span: oxc::span::Span,
        body: &mut Body,
    ) -> ExprId {
        let span = self.span(source_span.start, source_span.end);
        if let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(item_ty).cloned() {
            return self.text_of_optional(item, inner, "", span, body, |this, present, arena| {
                this.array_element_text(present, inner, source_span, arena)
            });
        }
        let converted =
            self.string_conversion_operand(item, source_span.start, source_span.end, body);
        // An array of converted strings is still an array, which `join` joins.
        if matches!(
            self.ctx.krate.types.get(Self::expr_ty(body, converted)),
            Some(Type::List(_))
        ) {
            return converted;
        }
        self.text_of(converted, span, body)
    }

    /// The tuple `tuple` as the list of its elements' texts, for `join` and an
    /// array's string.
    pub(in crate::lowering) fn tuple_items_to_string(
        &mut self,
        tuple: ExprId,
        elements: &[TypeId],
        source_span: oxc::span::Span,
        body: &mut Body,
    ) -> ExprId {
        let span = self.span(source_span.start, source_span.end);
        let tuple_ty = Self::expr_ty(body, tuple);
        let int_ty = self.ctx.krate.types.intern(Type::Int);
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let (block, local) = Self::bound_block(tuple, tuple_ty, span, body);
        let mut texts = Vec::with_capacity(elements.len());
        for (index, element) in elements.iter().enumerate() {
            let receiver = body.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: tuple_ty,
                span,
            });
            let index = body.push_expr(Expr {
                kind: ExprKind::Literal(Literal::Int(i64::try_from(index).unwrap_or(i64::MAX))),
                ty: int_ty,
                span,
            });
            let read = body.push_expr(Expr {
                kind: ExprKind::Index { receiver, index },
                ty: *element,
                span,
            });
            let element_text = self.array_element_text(read, *element, source_span, body);
            texts.push(self.text_of(element_text, span, body));
        }
        let list_ty = self.ctx.krate.types.intern(Type::List(string_ty));
        let list = body.push_expr(Expr {
            kind: ExprKind::ListLit(texts),
            ty: list_ty,
            span,
        });
        Self::finish_block(block, list, list_ty, span, body)
    }

    /// Whether the optional `value` is present: `value !== undefined`, or
    /// `value !== null` for an optional whose absent value is `null`.
    fn is_present_test(&mut self, value: ExprId, span: smelt_hir::Span, body: &mut Body) -> ExprId {
        let bool_ty = self.ctx.krate.types.intern(Type::Bool);
        let (literal, absent_type) = match self.ctx.krate.types.get(Self::expr_ty(body, value)) {
            Some(Type::Optional(_, smelt_hir::Absence::Null)) => (Literal::None, Type::NULL),
            _ => (Literal::Undefined, Type::UNDEFINED),
        };
        let absent_ty = self.ctx.krate.types.intern(absent_type);
        let absent = body.push_expr(Expr {
            kind: ExprKind::Literal(literal),
            ty: absent_ty,
            span,
        });
        body.push_expr(Expr {
            kind: ExprKind::BinOp {
                op: smelt_hir::BinOp::JsStrictNotEq,
                lhs: value,
                rhs: absent,
            },
            ty: bool_ty,
            span,
        })
    }

    /// The optional `optional`, evaluated once: `then(present)` where it is
    /// present and `absent` where it is not. `then` receives the value one
    /// level in, so of a value that may be `null` or `undefined` it receives
    /// the other optional.
    pub(in crate::lowering) fn text_of_optional(
        &mut self,
        optional: ExprId,
        inner: TypeId,
        absent: &str,
        span: smelt_hir::Span,
        body: &mut Body,
        then: impl FnOnce(&mut Self, ExprId, &mut Body) -> ExprId,
    ) -> ExprId {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        let optional_ty = Self::expr_ty(body, optional);
        let (block, local) = Self::bound_block(optional, optional_ty, span, body);
        let read = |arena: &mut Body| {
            arena.push_expr(Expr {
                kind: ExprKind::Local(local),
                ty: optional_ty,
                span,
            })
        };
        let tested = read(body);
        let cond = self.is_present_test(tested, span, body);
        let held = read(body);
        // This assertion is not one the source wrote at `span`: looked behind
        // like that one (`Self::absence_kept`), it would be optional again.
        let present = body.push_expr(Expr {
            kind: ExprKind::TypeAssert { value: held },
            ty: inner,
            span: smelt_hir::Span::new(span.file, span.start, span.start),
        });
        let converted = then(self, present, body);
        let then_expr = self.text_of(converted, span, body);
        let else_expr = body.push_expr(Expr {
            kind: ExprKind::Literal(Literal::String(absent.to_owned())),
            ty: string_ty,
            span,
        });
        let text = body.push_expr(Expr {
            kind: ExprKind::Conditional {
                cond,
                then_expr,
                else_expr,
            },
            ty: string_ty,
            span,
        });
        Self::finish_block(block, text, string_ty, span, body)
    }

    /// `value` as a string: itself when it is one, else `String(value)`.
    pub(in crate::lowering) fn text_of(
        &mut self,
        value: ExprId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> ExprId {
        let string_ty = self.ctx.krate.types.intern(Type::String);
        if Self::expr_ty(body, value) == string_ty {
            return value;
        }
        body.push_expr(Expr {
            kind: ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToString,
                operand: value,
            },
            ty: string_ty,
            span,
        })
    }

    /// A block that binds `value` to a local before anything else runs in it.
    pub(in crate::lowering) fn bound_block(
        value: ExprId,
        ty: TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> (smelt_hir::BlockId, smelt_hir::LocalId) {
        let block = body.push_block(span);
        let local = Self::bind_in_block(block, value, ty, span, body);
        (block, local)
    }

    /// Bind `value` to a fresh local at the end of `block`.
    pub(in crate::lowering) fn bind_in_block(
        block: smelt_hir::BlockId,
        value: ExprId,
        ty: TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> smelt_hir::LocalId {
        let local = body.push_local(smelt_hir::LocalDecl {
            name: None,
            ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(smelt_hir::Pattern::Binding(local));
        body.push_stmt_to_block(
            block,
            smelt_hir::Stmt::Let {
                pat,
                ty,
                value: Some(value),
            },
        );
        local
    }

    /// `block` as an expression whose value is `tail`.
    pub(in crate::lowering) fn finish_block(
        block: smelt_hir::BlockId,
        tail: ExprId,
        ty: TypeId,
        span: smelt_hir::Span,
        body: &mut Body,
    ) -> ExprId {
        if let Some(slot) = usize::try_from(block.0)
            .ok()
            .and_then(|index| body.blocks.get_mut(index))
        {
            slot.tail = Some(tail);
        }
        body.push_expr(Expr {
            kind: ExprKind::Block(block),
            ty,
            span,
        })
    }
}
