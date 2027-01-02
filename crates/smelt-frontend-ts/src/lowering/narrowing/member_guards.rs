//! Flow narrowing from the shape of a value: `Array.isArray`, the `in` operator and
//! discriminant-property comparisons, in `if` conditions and `switch` arms.

use crate::lowering::ModuleBuilder;
use crate::lowering::expr::object_literals::{LiteralValue, literal_values_equal};
use crate::lowering::js_text::{js_str_literal, js_str_text};
use oxc::ast::ast::{Argument, Expression, IdentifierReference, StaticMemberExpression};
use oxc::syntax::operator::BinaryOperator;
use smelt_hir::{Body, ErasureReason, Literal, Type};
use std::collections::HashSet;

impl ModuleBuilder<'_> {
    /// Whether `member` is the host's `Array.isArray`.
    pub(in crate::lowering) fn names_array_test(
        &self,
        member: &StaticMemberExpression<'_>,
    ) -> bool {
        matches!(&member.object, Expression::Identifier(object)
            if self.names_host(object.name.as_str(), "Array"))
            && member.property.name == "isArray"
    }

    /// Whether `callee` is `Array.isArray`, spelled so or through a constant
    /// that holds it.
    pub(in crate::lowering) fn is_array_test(&self, callee: &Expression<'_>) -> bool {
        match callee {
            Expression::StaticMemberExpression(member) => self.names_array_test(member),
            Expression::Identifier(callee) => {
                self.functions.is_array_test(callee.name.as_str())
                    && self.scope.lookup(callee.name.as_str()).is_none()
            }
            _ => false,
        }
    }

    /// The local `value` that `expression` tests as `Array.isArray(value)`,
    /// spelled so or through a constant that holds it.
    fn is_array_argument<'source, 'ast>(
        &self,
        expression: &'source Expression<'ast>,
    ) -> Option<&'source IdentifierReference<'ast>> {
        let Expression::CallExpression(call) = expression else {
            return None;
        };
        if !self.is_array_test(&call.callee) {
            return None;
        }
        let [Argument::Identifier(identifier)] = call.arguments.as_slice() else {
            return None;
        };
        Some(identifier)
    }

    /// The fact a failed `Array.isArray(value)` proves: `value` is none of the
    /// array and tuple arms of its union.
    pub(in crate::lowering) fn array_is_array_inverse_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let argument = self.is_array_argument(expression)?;
        let name = argument.name.as_str();
        let local = self.scope.lookup(name)?;
        let ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let narrowed = self.without_instance_arms(ty, "Array", argument.span)?;
        Some((name.to_owned(), narrowed))
    }

    /// Recognize `Array.isArray(value)` guard expressions.
    pub(in crate::lowering) fn array_is_array_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let name = self.is_array_argument(expression)?.name.as_str();
        let declared_ty = self
            .scope
            .lookup(name)
            .and_then(|local| Self::local_ty_checked(body, local));
        let local_ty = declared_ty.and_then(|ty| self.narrowed_type(name).or(Some(ty)));
        // An array is never absent, so what is left of a union loses its
        // absences (`typeof p === 'object'` keeps the `null`). A local declared
        // as an optional array keeps its type: each read of it asks whether it
        // is there.
        let peel = |ty| smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty).0;
        let from_union = declared_ty
            .is_some_and(|ty| matches!(self.ctx.krate.types.get(peel(ty)), Some(Type::Union(_))));
        let present_ty = if from_union {
            local_ty.map(peel)
        } else {
            local_ty
        };
        // A local already narrowed to one array or tuple type stays that type:
        // the guard proves nothing new about it, and widening it to an erased
        // list would throw away its element types (`typeof p === 'object'`
        // leaves only the `[keyof T, unknown]` arm, then `Array.isArray(p)`).
        if let Some(ty) = present_ty
            && matches!(
                self.ctx.krate.types.get(ty),
                Some(Type::List(_) | Type::Tuple(_))
            )
        {
            return Some((name.to_owned(), ty));
        }
        // The array arms of a union:
        // `Array.isArray(v)` on `number | string[] | undefined` leaves
        // `string[]`.
        if let Some(ty) = present_ty
            && let Some(members) = self.filtered_union_members(ty, |union_member| {
                matches!(union_member, Type::List(_) | Type::Tuple(_))
            })
        {
            let narrowed = self.intern_filtered_union(members)?;
            return Some((name.to_owned(), narrowed));
        }
        let unknown = self.erase_with(ErasureReason::RuntimeNarrowing, name);
        Some((
            name.to_owned(),
            self.ctx.krate.types.intern(Type::List(unknown)),
        ))
    }

    /// Recognize `'field' in value` and retain only union arms exposing that field.
    pub(in crate::lowering) fn in_operator_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        if binary.operator != BinaryOperator::In {
            return None;
        }
        let Expression::StringLiteral(field) = &binary.left else {
            return None;
        };
        let Expression::Identifier(identifier) = &binary.right else {
            return None;
        };
        let name = identifier.name.as_str();
        let local = self.scope.lookup(name)?;
        let ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let field_name = js_str_text(field.value);
        let retained = self
            .filtered_union_members(ty, |member| self.type_has_known_field(member, &field_name))?;
        let narrowed = self.intern_filtered_union(retained)?;
        Some((name.to_owned(), narrowed))
    }

    /// The fact a FAILED `'field' in value` proves: `value` is none of the
    /// union arms that always carry `field`.
    ///
    /// Only an interface arm whose field is required (its decode facts say it
    /// cannot be absent) is ruled out; an optional field may be missing, and a
    /// class arm or a dictionary may or may not hold the key, so they stay.
    pub(in crate::lowering) fn in_operator_inverse_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        if binary.operator != BinaryOperator::In {
            return None;
        }
        let Expression::StringLiteral(field) = &binary.left else {
            return None;
        };
        let Expression::Identifier(identifier) = &binary.right else {
            return None;
        };
        let name = identifier.name.as_str();
        let local = self.scope.lookup(name)?;
        let ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let field_name = js_str_text(field.value);
        let Type::Union(items) = self.ctx.krate.types.get(ty)?.clone() else {
            return None;
        };
        let retained = items
            .iter()
            .copied()
            .filter(|item| !self.arm_always_has_field(*item, &field_name))
            .collect::<Vec<_>>();
        if retained.len() == items.len() {
            return None;
        }
        let narrowed = self.intern_filtered_union(retained)?;
        Some((name.to_owned(), narrowed))
    }

    /// Whether every value of interface arm `member` carries property
    /// `field`: the interface declares it as a method, or as a field its
    /// decode facts say can never be absent.
    fn arm_always_has_field(&self, member: smelt_hir::TypeId, field: &str) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(member) else {
            return false;
        };
        let Some(interface) = self.find_interface(*name) else {
            return false;
        };
        // A declared method is always present (an optional method is a
        // function-typed field, judged below).
        if interface
            .methods
            .iter()
            .any(|method| self.ctx.krate.symbols.source(method.name) == Some(field))
        {
            return true;
        }
        interface.fields.iter().any(|candidate| {
            self.ctx.krate.symbols.source(candidate.name) == Some(field)
                && !candidate.optional
                && !matches!(
                    self.ctx.krate.types.get(candidate.ty),
                    Some(Type::Optional(..) | Type::Unknown)
                )
        }) && interface.decode_facts.iter().any(|facts| {
            self.ctx.krate.symbols.source(facts.name) == Some(field) && !facts.may_be_absent
        })
    }

    /// Recognize `value.field === literal` discriminant guards.
    ///
    /// TypeScript discriminated unions are narrowed by comparing a shared
    /// discriminant property against a literal. HIR stores a literal-typed
    /// field as its primitive, but each interface arm records the literals the
    /// field admits in its decode facts (`kind: "circle"` admits `"circle"`).
    /// The true branch keeps the arms that carry `field` and whose recorded
    /// literals admit the compared value; an arm whose field records no
    /// literal (a plain `string`) cannot be ruled out and stays. A `!==`/`!=`
    /// comparison proves what the failed `===` proves (see
    /// [`Self::discriminant_inverse_guard`]).
    ///
    /// Requirements: the narrowed type is exactly the set of arms the source
    /// value can still be at runtime under TypeScript's own narrowing (never
    /// fewer, so a read through the narrowed type never projects an absent
    /// arm), and a narrowed read is typed on the arm instead of erasing.
    ///
    /// The narrowing is intentionally conservative: it only fires when it
    /// excludes at least one union arm. When every arm survives the comparison
    /// proves nothing about the union shape and no fact is recorded.
    pub(in crate::lowering) fn property_equality_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        if let Some(matched) = Self::undefined_comparison_sense(binary.operator)
            && let Some((name, field_name)) = Self::member_undefined_comparison(binary)
        {
            return self.undefined_discriminant_narrowing(&name, &field_name, matched, body);
        }
        match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::Equality => {
                let (name, field_name, literal) = Self::member_literal_comparison(binary)?;
                self.discriminant_narrowing(&name, &field_name, literal.as_slice(), true, body)
            }
            BinaryOperator::StrictInequality | BinaryOperator::Inequality => {
                let (name, field_name, literal) = Self::member_literal_comparison(binary)?;
                // `!==` against `null` is a presence test, not a discriminant.
                literal.as_ref()?;
                self.discriminant_narrowing(&name, &field_name, literal.as_slice(), false, body)
            }
            _ => None,
        }
    }

    /// The fact a FAILED `value.field === literal` proves (the `else` branch,
    /// the code after `if (s.kind === "circle") return ...`), and what a
    /// passing `value.field !== literal` proves.
    ///
    /// An arm is ruled out only when every literal its field admits equals the
    /// compared value: `kind: "circle"` cannot be at `s` once `s.kind !==
    /// "circle"`. An arm without the field, or whose field records no literal,
    /// stays.
    pub(in crate::lowering) fn discriminant_inverse_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        let matched = match binary.operator {
            BinaryOperator::StrictEquality | BinaryOperator::Equality => false,
            BinaryOperator::StrictInequality | BinaryOperator::Inequality => true,
            _ => return None,
        };
        if let Some((name, field_name)) = Self::member_undefined_comparison(binary) {
            // `matched` is already the inverse's sense: the `else` of
            // `=== undefined` proves `!== undefined`.
            Self::undefined_comparison_sense(binary.operator)?;
            return self.undefined_discriminant_narrowing(&name, &field_name, matched, body);
        }
        let (name, field_name, literal) = Self::member_literal_comparison(binary)?;
        literal.as_ref()?;
        self.discriminant_narrowing(&name, &field_name, literal.as_slice(), matched, body)
    }

    /// Narrow local `name` by a test of its `field` against `literals`.
    ///
    /// `matched` true: the field equals one of `literals` (an empty slice is a
    /// comparison whose value is not a discriminant literal, `=== null`, which
    /// only proves the field is present). `matched` false: the field equals
    /// none of them. `None` when `name` is no union local or no arm is ruled out.
    pub(in crate::lowering) fn discriminant_narrowing(
        &mut self,
        name: &str,
        field_name: &str,
        literals: &[Literal],
        matched: bool,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        self.discriminant_narrowing_with(name, field_name, literals, matched, body, &mut None)
    }

    /// [`Self::discriminant_narrowing`] reading each arm's facts from `memo`
    /// when it holds those of this union and field, else deriving them into
    /// it: a `switch` over an n-arm union tests one field in each of its n
    /// cases, and deriving every arm's facts per case made it quadratic in
    /// name lookups (#571).
    fn discriminant_narrowing_with(
        &mut self,
        name: &str,
        field_name: &str,
        literals: &[Literal],
        matched: bool,
        body: &Body,
        memo: &mut Option<DiscriminantFacts>,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let local = self.scope.lookup(name)?;
        let ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        // `filtered_union_members` returns `None` for non-unions, so single
        // concrete types are untouched.
        let Type::Union(items) = self.ctx.krate.types.get(ty)?.clone() else {
            return None;
        };
        if memo
            .as_ref()
            .is_none_or(|facts| facts.union != ty || facts.field != field_name)
        {
            *memo = Some(self.discriminant_facts(ty, &items, field_name));
        }
        let retained = memo
            .as_ref()?
            .arms
            .iter()
            .filter(|arm| arm.keeps(literals, matched))
            .map(|arm| arm.member)
            .collect::<Vec<_>>();
        if retained.len() == items.len() {
            return None;
        }
        let narrowed = self.intern_filtered_union(retained)?;
        Some((name.to_owned(), narrowed))
    }

    /// Narrow local `name` by the bare test of its discriminant in `if (s.ok)`
    /// (`holds`), or by that test failing (`!holds`).
    ///
    /// An arm is ruled out when every literal its field admits answers the test
    /// the other way: `{ ok: true; value: T } | { ok: false; value: undefined }`
    /// is its first arm under `if (s.ok)` and its second after it. An arm whose
    /// field records no literal stays. `None` for any other expression, when the
    /// local is no union, and when no arm is ruled out.
    pub(in crate::lowering) fn bare_discriminant_guard(
        &mut self,
        expression: &Expression<'_>,
        holds: bool,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let (name, field_name) = Self::static_member_of_local(expression)?;
        let local = self.scope.lookup(&name)?;
        let ty = self
            .narrowed_type(&name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let Type::Union(items) = self.ctx.krate.types.get(ty)?.clone() else {
            return None;
        };
        let retained = self
            .discriminant_facts(ty, &items, &field_name)
            .arms
            .iter()
            .filter(|arm| arm.may_test_as(holds))
            .map(|arm| arm.member)
            .collect::<Vec<_>>();
        if retained.len() == items.len() {
            return None;
        }
        let narrowed = self.intern_filtered_union(retained)?;
        Some((name, narrowed))
    }

    /// What a test of `field_name` can tell about each of `items`, the arms
    /// of the union `union`.
    fn discriminant_facts(
        &self,
        union: smelt_hir::TypeId,
        items: &[smelt_hir::TypeId],
        field_name: &str,
    ) -> DiscriminantFacts {
        let arms = items
            .iter()
            .map(|&member| {
                self.ctx.krate.types.get(member).map_or(
                    ArmDiscriminant {
                        member,
                        known: false,
                        declares: false,
                        admitted: None,
                        may_be_undefined: false,
                    },
                    |member_ty| ArmDiscriminant {
                        member,
                        known: true,
                        declares: self.type_has_known_field(member_ty, field_name),
                        admitted: self
                            .arm_field_literals(member_ty, field_name)
                            .map(<[Literal]>::to_vec),
                        may_be_undefined: self.arm_field_may_be_undefined(member, field_name),
                    },
                )
            })
            .collect();
        DiscriminantFacts {
            union,
            field: field_name.to_owned(),
            arms,
        }
    }

    /// Narrow local `name` by `value.field === undefined` (`matched`) or
    /// `value.field !== undefined` (`!matched`).
    ///
    /// A field reads `undefined` when its arm does not declare it, or when it
    /// is optional (`{ type?: "one" }`, absent or present `undefined`) or
    /// admits `undefined`. `=== undefined` keeps exactly those arms; `!==
    /// undefined` keeps the arms that declare the field (an optional field may
    /// hold a value). `None` when `name` is no union local or no arm is ruled
    /// out.
    ///
    /// Requirement: the narrowed type keeps every arm the value can still be
    /// at run time (never fewer), as for literal discriminants.
    fn undefined_discriminant_narrowing(
        &mut self,
        name: &str,
        field_name: &str,
        matched: bool,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let local = self.scope.lookup(name)?;
        let ty = self
            .narrowed_type(name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let Type::Union(items) = self.ctx.krate.types.get(ty)?.clone() else {
            return None;
        };
        let keeps = |this: &Self, member: smelt_hir::TypeId| {
            if matched {
                this.arm_field_may_be_undefined(member, field_name)
            } else {
                this.arm_may_declare_field(member, field_name)
            }
        };
        if items.iter().all(|item| keeps(self, *item)) {
            return None;
        }
        let retained = items
            .iter()
            .copied()
            .filter(|item| keeps(self, *item))
            .collect::<Vec<_>>();
        let narrowed = self.intern_filtered_union(retained)?;
        Some((name.to_owned(), narrowed))
    }

    /// Whether a read of `field` off union arm `member` may answer
    /// `undefined`: the arm is no interface record (nothing pins it), does not
    /// declare the field, or declares it optional or admitting `undefined`.
    fn arm_field_may_be_undefined(&self, member: smelt_hir::TypeId, field: &str) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(member) else {
            return true;
        };
        let Some(interface) = self.find_interface(*name) else {
            return true;
        };
        let Some(declared) = interface
            .fields
            .iter()
            .find(|candidate| self.ctx.krate.symbols.source(candidate.name) == Some(field))
        else {
            return true;
        };
        declared.optional
            || matches!(
                self.ctx.krate.types.get(declared.ty),
                Some(Type::Optional(_, smelt_hir::Absence::Undefined) | Type::Unknown)
            )
            || interface.decode_facts.iter().any(|facts| {
                facts.may_be_absent && self.ctx.krate.symbols.source(facts.name) == Some(field)
            })
    }

    /// Whether union arm `member` may carry `field`: it is no interface
    /// record (nothing pins it), or its interface declares the field.
    fn arm_may_declare_field(&self, member: smelt_hir::TypeId, field: &str) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(member) else {
            return true;
        };
        self.find_interface(*name).is_none_or(|interface| {
            interface
                .fields
                .iter()
                .any(|candidate| self.ctx.krate.symbols.source(candidate.name) == Some(field))
        })
    }

    /// Whether `operator` compares strictly for equality (`Some(true)`) or
    /// inequality (`Some(false)`). A loose comparison with `undefined` also
    /// matches `null`, which this narrowing does not model.
    const fn undefined_comparison_sense(operator: BinaryOperator) -> Option<bool> {
        match operator {
            BinaryOperator::StrictEquality => Some(true),
            BinaryOperator::StrictInequality => Some(false),
            _ => None,
        }
    }

    /// Return the local and the property of a `value.field <op> undefined`
    /// test, in either operand order (`undefined` or `void 0`).
    fn member_undefined_comparison(
        binary: &oxc::ast::ast::BinaryExpression<'_>,
    ) -> Option<(String, String)> {
        let is_undefined = |expression: &Expression<'_>| match expression {
            Expression::Identifier(identifier) => identifier.name == "undefined",
            Expression::UnaryExpression(unary) => {
                unary.operator == oxc::syntax::operator::UnaryOperator::Void
            }
            _ => false,
        };
        if is_undefined(&binary.right) {
            return Self::static_member_of_local(&binary.left);
        }
        if is_undefined(&binary.left) {
            return Self::static_member_of_local(&binary.right);
        }
        None
    }

    /// The literals union arm `member` records for its `field` (`kind:
    /// "circle"` gives `["circle"]`), or `None` when nothing pins the field's
    /// value: no interface arm, no such field, or a field of a non-literal type.
    pub(in crate::lowering) fn arm_field_literals(
        &self,
        member: &Type,
        field: &str,
    ) -> Option<&[Literal]> {
        let Type::Class { name, .. } = member else {
            return None;
        };
        let interface = self.find_interface(*name)?;
        interface
            .decode_facts
            .iter()
            .find(|facts| {
                !facts.literals.is_empty()
                    && self.ctx.krate.symbols.source(facts.name) == Some(field)
            })
            .map(|facts| facts.literals.as_slice())
    }

    /// Whether `ty` is a union whose arms are told apart by one literal field:
    /// every arm has it, and no two admit the same literal.
    ///
    /// Which arm such a value is of shows in the value itself, so an arm the type
    /// checker names can be asked for. Of another union it can be wrong: an
    /// assertion, a type predicate or an array written as another type leaves a
    /// value that its type does not describe, and JavaScript goes on with it.
    pub(in crate::lowering) fn arms_told_apart(&self, ty: smelt_hir::TypeId) -> bool {
        let arms = self.arms_of(ty);
        let [first, _, ..] = arms.as_slice() else {
            return false;
        };
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(*first) else {
            return false;
        };
        let Some(interface) = self.find_interface(*name) else {
            return false;
        };
        let fields = interface.decode_facts.iter();
        fields
            .filter_map(|facts| self.ctx.krate.symbols.source(facts.name))
            .any(|field| self.is_discriminant(&arms, field))
    }

    /// Whether each of `arms` admits literals of its own for `field`.
    fn is_discriminant(&self, arms: &[smelt_hir::TypeId], field: &str) -> bool {
        let mut seen = HashSet::new();
        arms.iter().all(|arm| {
            let types = &self.ctx.krate.types;
            let literals = types
                .get(*arm)
                .and_then(|arm| self.arm_field_literals(arm, field));
            literals.is_some_and(|literals| {
                let own = || literals.iter().map(LiteralValue::of);
                let is_new = own().all(|value| !seen.contains(&value));
                seen.extend(own());
                is_new
            })
        })
    }

    /// Return the local, the property and the compared literal of a
    /// `value.field <op> literal` test.
    ///
    /// Recognizes both operand orders (`value.field === "x"` and
    /// `"x" === value.field`). Only static member access on a plain identifier
    /// compared against a literal counts; anything else yields `None`. The
    /// literal is `None` for `null`, which is no discriminant value.
    fn member_literal_comparison(
        binary: &oxc::ast::ast::BinaryExpression<'_>,
    ) -> Option<(String, String, Option<Literal>)> {
        if let Some((name, field)) = Self::static_member_of_local(&binary.left)
            && Self::is_comparison_literal(&binary.right)
        {
            return Some((name, field, Self::comparison_literal(&binary.right)));
        }
        let (name, field) = Self::static_member_of_local(&binary.right)?;
        Self::is_comparison_literal(&binary.left)
            .then(|| (name, field, Self::comparison_literal(&binary.left)))
    }

    /// The HIR literal of a discriminant comparison operand; `None` for `null`.
    fn comparison_literal(expression: &Expression<'_>) -> Option<Literal> {
        match expression {
            Expression::StringLiteral(literal) => Some(js_str_literal(literal.value)),
            Expression::NumericLiteral(literal) => Some(Literal::Float(literal.value)),
            Expression::BooleanLiteral(literal) => Some(Literal::Bool(literal.value)),
            _ => None,
        }
    }

    /// Return `(local, property)` when an expression is `local.property`.
    fn static_member_of_local(expression: &Expression<'_>) -> Option<(String, String)> {
        let Expression::StaticMemberExpression(member) = expression else {
            return None;
        };
        let Expression::Identifier(object) = &member.object else {
            return None;
        };
        Some((object.name.to_string(), member.property.name.to_string()))
    }

    /// Return whether an expression is a literal usable as a discriminant value.
    fn is_comparison_literal(expression: &Expression<'_>) -> bool {
        matches!(
            expression,
            Expression::StringLiteral(_)
                | Expression::NumericLiteral(_)
                | Expression::BooleanLiteral(_)
                | Expression::NullLiteral(_)
        )
    }

    /// Compute the fact one arm of a `switch (value.field)` proves.
    ///
    /// `labels` are the arm's case labels (its own and those of the empty
    /// cases grouped onto it): inside the arm `value.field` equals one of
    /// them, so the union keeps the arms carrying `field` whose recorded
    /// literals admit a label, as [`Self::property_equality_guard`] does for
    /// one comparison. `default` arms pass `matched = false` with every label
    /// of the switch: the field equals none of them. `memo` carries the arms'
    /// facts from one case of the switch to the next (see
    /// [`Self::discriminant_narrowing_with`]). Returns `None` for
    /// non-union locals, discriminants that are not a plain `local.field`
    /// access, and facts that exclude no arm.
    pub(in crate::lowering) fn switch_discriminant_narrowing(
        &mut self,
        discriminant: &Expression<'_>,
        labels: &[Literal],
        matched: bool,
        body: &Body,
        memo: &mut Option<DiscriminantFacts>,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let (name, field_name) = Self::static_member_of_local(discriminant)?;
        if !matched && labels.is_empty() {
            return None;
        }
        self.discriminant_narrowing_with(&name, &field_name, labels, matched, body, memo)
    }

    /// Return whether a concrete type has a statically modeled property.
    ///
    /// `field` is the SOURCE spelling (`type`), compared with each field's
    /// source name, not its Rust rendering (`type_`).
    fn type_has_known_field(&self, ty: &Type, field: &str) -> bool {
        match ty {
            Type::String | Type::List(_) | Type::Tuple(_) if field == "length" => true,
            Type::Function(_) if matches!(field, "length" | "name" | "prototype") => true,
            Type::Dict(_, _) => true,
            Type::Class { name, .. } => {
                self.ctx
                    .records_named(*name)
                    .into_iter()
                    .any(|item| match item {
                        smelt_hir::Item::Class(class) if class.name == *name => {
                            class.fields.iter().any(|candidate| {
                                self.ctx.krate.symbols.source(candidate.name) == Some(field)
                            })
                        }
                        smelt_hir::Item::Interface(interface) if interface.name == *name => {
                            interface.fields.iter().any(|candidate| {
                                self.ctx.krate.symbols.source(candidate.name) == Some(field)
                            })
                        }
                        _ => false,
                    })
            }
            _ => false,
        }
    }
}

/// What a test of one discriminant field tells about each arm of a union, read
/// from the arms' declarations once for all the tests of a `switch`.
pub(in crate::lowering) struct DiscriminantFacts {
    /// The union whose arms these are.
    union: smelt_hir::TypeId,
    /// The tested field's source name.
    field: String,
    /// One entry per union arm, in the union's order.
    arms: Vec<ArmDiscriminant>,
}

/// One union arm's answers to a discriminant test (see
/// `ModuleBuilder::discriminant_narrowing`).
struct ArmDiscriminant {
    /// The arm.
    member: smelt_hir::TypeId,
    /// Whether the arm's type is known; an unknown arm is never ruled out.
    known: bool,
    /// Whether the arm declares the field (`type_has_known_field`).
    declares: bool,
    /// The literals the arm records for the field (`arm_field_literals`).
    admitted: Option<Vec<Literal>>,
    /// Whether a read of the field off the arm may be `undefined`
    /// (`arm_field_may_be_undefined`).
    may_be_undefined: bool,
}

/// Whether JavaScript converts `literal` to `true`.
fn literal_is_truthy(literal: &Literal) -> bool {
    match literal {
        Literal::Bool(value) => *value,
        Literal::Int(value) => *value != 0,
        Literal::Float(value) => *value != 0.0_f64 && !value.is_nan(),
        Literal::BigInt(digits) => digits != "0",
        Literal::String(text) => !text.is_empty(),
        Literal::StringUnits(units) => !units.is_empty(),
        Literal::Symbol(_) => true,
        Literal::Undefined | Literal::None | Literal::Declined => false,
    }
}

impl ArmDiscriminant {
    /// Whether the field's value off this arm may be truthy (`holds`), or falsy.
    fn may_test_as(&self, holds: bool) -> bool {
        let Some(admitted) = self.admitted.as_ref() else {
            return true;
        };
        (!holds && self.may_be_undefined)
            || admitted
                .iter()
                .any(|value| literal_is_truthy(value) == holds)
    }

    /// Whether the arm stays possible when the field equals one of `literals`
    /// (`matched`; an empty slice only proves the field present) or none of
    /// them (`!matched`).
    fn keeps(&self, literals: &[Literal], matched: bool) -> bool {
        if !self.known {
            return true;
        }
        let admits = |value: &Literal| {
            literals
                .iter()
                .any(|literal| literal_values_equal(value, literal))
        };
        if matched {
            self.declares
                && (literals.is_empty()
                    || self
                        .admitted
                        .as_ref()
                        .is_none_or(|admitted| admitted.iter().any(admits)))
        } else {
            // An optional discriminant (`{ type?: "one" }`) may be absent,
            // and an absent field equals no literal, so its arm stays.
            !self
                .admitted
                .as_ref()
                .is_some_and(|admitted| admitted.iter().all(admits))
                || self.may_be_undefined
        }
    }
}
