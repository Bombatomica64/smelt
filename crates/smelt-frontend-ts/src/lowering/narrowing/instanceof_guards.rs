//! Flow narrowing from `instanceof`: which union arms a class test keeps on each
//! branch of the guard.

use crate::context::DeclaredInterface;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::Expression;
use oxc::syntax::operator::BinaryOperator;
use smelt_hir::{Body, Type};
use smelt_ts_model::TsTypeKind;

impl ModuleBuilder<'_> {
    /// Recognize `value instanceof Class` and retain matching concrete class arms.
    pub(in crate::lowering) fn instanceof_local_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        if binary.operator != BinaryOperator::Instanceof {
            return None;
        }
        let (Expression::Identifier(identifier), Expression::Identifier(class)) =
            (&binary.left, &binary.right)
        else {
            return None;
        };
        let local_name = identifier.name.as_str();
        let local = self.scope.lookup(local_name)?;
        let ty = self
            .narrowed_type(local_name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let class_name = class.name.as_str();
        // `instanceof` PROVES the value is present: `null instanceof File` and
        // `undefined instanceof File` are both `false` in JavaScript, so no
        // absent value can reach the true branch. That is what lets an OPTIONAL
        // union narrow to the arm itself rather than to an optional of it —
        // `form.get(name) instanceof File` gives `File`, not
        // `File | undefined`.
        //
        // The unwrap is HERE and not in `filtered_union_members`, which several
        // guards share, because only this guard proves presence.
        // `typeof x !== "string"` does not: `typeof undefined` is
        // `"undefined"`, which is also not `"string"`, so that guard's filter
        // has to keep the optional it was given.
        let ty = match self.ctx.krate.types.get(ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => ty,
        };
        if let Some(retained) =
            self.filtered_union_members(ty, |member| self.is_instance_arm(member, class_name))
        {
            let narrowed = self.intern_filtered_union(retained)?;
            return Some((local_name.to_owned(), narrowed));
        }
        // The local is not a union, so there is nothing to filter — which used
        // to end the narrowing here and leave an ERASED local erased across the
        // guard. `if (x instanceof Headers)` then read `x.get(..)` through the
        // erased member path, which has no `get` on the header record and
        // answered `undefined`: a silently wrong value where the equivalent
        // user type predicate (`x is Headers`) narrowed correctly and emitted
        // the right checked cast (`standards-instanceof-narrowing.md`, in git history).
        //
        // An erased local narrows to the target class whenever that class can be
        // recovered from an erased value — `StdlibClass::narrows_from_erased`,
        // which is true exactly for the classes whose runtime type declares a
        // `SmeltFromUnknown` adapter next to its host marker. Asking the
        // registry that question is what keeps this a general rule: the
        // narrowing is emitted precisely where it can be materialized, and a
        // class with no adapter still keeps its erased type rather than being
        // given an invented conversion.
        //
        // Only an ERASED local narrows this way. A local already typed as some
        // concrete thing is not made into something else by an `instanceof`
        // test: that is either a tautology or dead code, and rewriting its type
        // would discard what the source said it was.
        // A local tested against a class below its type narrows to that class:
        // `s: Shape` with `s instanceof Rect` holds a `Rect` in the true branch,
        // the downcast TypeScript itself performs, whether `Shape` is a base
        // class or an interface `Rect` has the members of. (A test against the
        // class itself or an unrelated class still narrows nothing.)
        if let Some(narrowed) = self.narrowed_instance_type(ty, class_name) {
            return Some((local_name.to_owned(), narrowed));
        }
        if !matches!(self.ctx.krate.types.get(ty), Some(Type::Unknown)) {
            return None;
        }
        let target = Self::stdlib_class_for_name(class_name)?;
        if !target.narrows_from_erased() || self.source_shadows_global(class_name) {
            return None;
        }
        let narrowed = self.stdlib_class_type(class_name);
        Some((local_name.to_owned(), narrowed))
    }

    /// The instance type of the class named `class_name` when it is a
    /// non-generic class [below](Self::is_narrower_class) the type `held`.
    ///
    /// A generic class is left alone: its type arguments would have to be
    /// recovered from the held type's, which this guard does not attempt.
    fn narrowed_instance_type(
        &mut self,
        held: smelt_hir::TypeId,
        class_name: &str,
    ) -> Option<smelt_hir::TypeId> {
        let name = self.tested_class(class_name)?;
        let instance = self.ctx.krate.types.intern(Type::Class {
            name,
            args: Vec::new(),
        });
        self.is_narrower_class(held, instance).then_some(instance)
    }

    /// The non-generic class the name `class_name` stands for, whether it is
    /// lowered already or declared further down or in a module that lowers later.
    fn tested_class(&mut self, class_name: &str) -> Option<smelt_hir::Symbol> {
        if let Some(item) = self.classes.item(class_name) {
            let smelt_hir::Item::Class(target) =
                self.ctx.krate.items.get(usize::try_from(item.0).ok()?)?
            else {
                return None;
            };
            return target.type_params.is_empty().then_some(target.name);
        }
        if self.scope.lookup(class_name).is_some() {
            return None;
        }
        let name = self.resolve_type_reference_symbol(class_name);
        let generic = self
            .ctx
            .class_type_params
            .get(&name)
            .is_some_and(|params| !params.is_empty());
        (!generic && self.is_declared_class(name)).then_some(name)
    }

    /// Whether `name` is a class the program declares, lowered yet or not.
    fn is_declared_class(&self, name: smelt_hir::Symbol) -> bool {
        self.find_class(name).is_some() || self.ctx.declared_class_members.contains_key(&name)
    }

    /// Whether the class `class`, or one it extends, spells the instance member
    /// `member`, whose type may not be known yet.
    fn class_spells_member(&self, class: smelt_hir::Symbol, member: smelt_hir::Symbol) -> bool {
        let mut next = Some(class);
        // A chain is finite, but a malformed one must not loop.
        for _ in 0..64_u32 {
            let Some(name) = next else {
                return false;
            };
            let spelled = self.ctx.declared_class_members.get(&name);
            if spelled.is_some_and(|members| members.contains(&member)) {
                return true;
            }
            next = self.declared_base(name).map(|(base, _)| base);
        }
        false
    }

    /// Whether `instance` is a class whose instances a value of the record type
    /// `held` can be without `held` saying so: a strict subclass of the class
    /// `held`, or a class with the members the interface `held` requires.
    pub(in crate::lowering) fn is_narrower_class(
        &mut self,
        held: smelt_hir::TypeId,
        instance: smelt_hir::TypeId,
    ) -> bool {
        let types = &self.ctx.krate.types;
        let (Some(&Type::Class { name: wide, .. }), Some(&Type::Class { name: class, .. })) =
            (types.get(held), types.get(instance))
        else {
            return false;
        };
        if wide == class || !self.is_declared_class(class) {
            return false;
        }
        if self.is_declared_class(wide) {
            return self.is_class_below(instance, wide);
        }
        self.has_required_members(instance, wide)
    }

    /// Whether the class type `instance` has every member the interface
    /// `interface`, or one it extends, requires.
    fn has_required_members(
        &mut self,
        instance: smelt_hir::TypeId,
        interface: smelt_hir::Symbol,
    ) -> bool {
        let Some(&Type::Class { name: class, .. }) = self.ctx.krate.types.get(instance) else {
            return false;
        };
        let mut seen = std::collections::HashSet::new();
        let mut pending = vec![interface];
        let mut required = Vec::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            let Some(asked) = self.interface_asks(name) else {
                return false;
            };
            if asked.asks_more {
                return false;
            }
            required.extend(asked.required);
            pending.extend(asked.parents);
        }
        let records = self.ctx.krate.erasures.len();
        let has_all = required.into_iter().all(|member| {
            self.class_spells_member(class, member)
                || matches!(
                    self.declared_class_member_type(instance, class, &[], member),
                    Ok(Some(_))
                )
        });
        self.ctx.krate.erasures.truncate(records);
        has_all
    }

    /// What the interface `name` itself asks of a value, lowered or not. `None`
    /// when the program declares no such interface.
    fn interface_asks(&self, name: smelt_hir::Symbol) -> Option<DeclaredInterface> {
        let Some(lowered) = self.find_interface(name) else {
            return self.ctx.declared_interfaces.get(&name).cloned();
        };
        Some(DeclaredInterface {
            required: lowered
                .fields
                .iter()
                .filter(|field| !field.optional)
                .map(|field| field.name)
                .collect(),
            parents: self
                .interfaces
                .extends(name)
                .into_iter()
                .flatten()
                .map(|parent| parent.parent)
                .collect(),
            asks_more: self.interfaces.index_value(name).is_some(),
        })
    }

    /// Whether every value of the union arm `member` is an instance of `class_name`:
    /// an instance of the class itself, or a typed container of the builtin it
    /// names, unless the name is a source binding there.
    fn is_instance_arm(&self, member: &Type, class_name: &str) -> bool {
        if let Type::Class { name, .. } = member {
            return self.ctx.krate.symbols.get(*name) == Some(class_name);
        }
        let builtin = if matches!(member, Type::JsMap(..)) {
            "Map"
        } else if matches!(member, Type::Set(_)) {
            "Set"
        } else if matches!(member, Type::List(_) | Type::Tuple(_)) {
            "Array"
        } else {
            return false;
        };
        self.names_host(class_name, builtin)
    }

    /// Filter a union through a structural flow fact.
    pub(in crate::lowering) fn filtered_union_members(
        &self,
        ty: smelt_hir::TypeId,
        mut keep: impl FnMut(&Type) -> bool,
    ) -> Option<Vec<smelt_hir::TypeId>> {
        let Type::Union(items) = self.ctx.krate.types.get(ty)?.clone() else {
            return None;
        };
        let retained = items
            .into_iter()
            .filter(|item| self.ctx.krate.types.get(*item).is_some_and(&mut keep))
            .collect::<Vec<_>>();
        (!retained.is_empty()).then_some(retained)
    }

    /// Recognize the FALSE side of `local instanceof Class` on a union local.
    ///
    /// `tsc` removes the class's arm: after `if (input instanceof Request)
    /// return ..`, `input` is `string | URL`. Only the union's members are
    /// filtered, and an absent value stays possible (`undefined instanceof C`
    /// is `false`), so an optional union keeps its `Optional`. A local that is
    /// not a union, a union that would lose every arm, and a remainder with an
    /// erased arm are left alone.
    pub(in crate::lowering) fn instanceof_inverse_guard(
        &mut self,
        expression: &Expression<'_>,
        body: &Body,
    ) -> Option<(String, smelt_hir::TypeId)> {
        let Expression::BinaryExpression(binary) = expression else {
            return None;
        };
        if binary.operator != BinaryOperator::Instanceof {
            return None;
        }
        let (Expression::Identifier(identifier), Expression::Identifier(class)) =
            (&binary.left, &binary.right)
        else {
            return None;
        };
        let local_name = identifier.name.as_str();
        let local = self.scope.lookup(local_name)?;
        let ty = self
            .narrowed_type(local_name)
            .unwrap_or_else(|| Self::local_ty(body, local));
        let narrowed = self.without_instance_arms(ty, class.name.as_str(), identifier.span)?;
        Some((local_name.to_owned(), narrowed))
    }

    /// The container arms (`Map`, `Set`, `Array`) a failed test for `class_name`
    /// on the reference at `span` rules out, as `tsc` decides it.
    ///
    /// The test proves a mutable container. `ReadonlyMap`, `WeakMap`,
    /// `readonly T[]` and `ArrayLike<T>` have the same type here as the
    /// container they resemble, but `tsc` keeps them on the failed side. So an
    /// arm leaves only when every member of the checker's union that has its
    /// type is the mutable container.
    fn containers_ruled_out(
        &mut self,
        span: oxc::span::Span,
        class_name: &str,
    ) -> Vec<smelt_hir::TypeId> {
        let Some(facts) = self.ts_facts else {
            return Vec::new();
        };
        let tested = facts
            .type_id_at(&self.path, span.start, span.end)
            .and_then(|id| facts.types.get(id));
        let Some(TsTypeKind::Union { members, .. }) = tested.map(|held| &held.kind) else {
            return Vec::new();
        };
        let mut leaving = Vec::new();
        let mut staying = Vec::new();
        for member in members {
            let Some(held) = facts.types.get(*member) else {
                return Vec::new();
            };
            let mutable = match &held.kind {
                TsTypeKind::Array { readonly, .. } | TsTypeKind::Tuple { readonly, .. } => {
                    class_name == "Array" && !readonly
                }
                TsTypeKind::Named { symbol, .. } => symbol.name == class_name,
                _ => continue,
            };
            match self.checker_type_spelled(*member) {
                Some(ty) if mutable => leaving.push(ty),
                Some(ty) => staying.push(ty),
                None if mutable => {}
                None => return Vec::new(),
            }
        }
        leaving.retain(|ty| !staying.contains(ty));
        leaving
    }

    /// `ty`, a union or an optional one, without the arms a failed test for
    /// `class_name` on the reference at `span` rules out. `None` when that
    /// proves nothing a reader can use.
    ///
    /// An absent value fails the test too, so `ty` keeps the ones it admits. The
    /// checker's type at `span` cannot tell: it never lists the `undefined` of a
    /// record's missing key.
    pub(in crate::lowering) fn without_instance_arms(
        &mut self,
        ty: smelt_hir::TypeId,
        class_name: &str,
        span: oxc::span::Span,
    ) -> Option<smelt_hir::TypeId> {
        let (union_ty, undefined, null) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty);
        let Some(Type::Union(arms)) = self.ctx.krate.types.get(union_ty).cloned() else {
            return None;
        };
        let is_instance = arms
            .iter()
            .map(|arm| {
                let member = self.ctx.krate.types.get(*arm);
                (
                    member.is_some_and(|member| self.is_instance_arm(member, class_name)),
                    matches!(member, Some(Type::Class { .. })),
                )
            })
            .collect::<Vec<_>>();
        let ruled_out = if is_instance.contains(&(true, false)) {
            self.containers_ruled_out(span, class_name)
        } else {
            Vec::new()
        };
        let retained = arms
            .iter()
            .zip(&is_instance)
            .filter(|(arm, (instance, class))| !instance || (!class && !ruled_out.contains(arm)))
            .map(|(arm, _)| *arm)
            .collect::<Vec<_>>();
        if retained.is_empty() {
            return None;
        }
        // Narrowing to an erased remainder proves nothing a reader can use and
        // only copies the value into an erased local, so it declines.
        if retained.len() == arms.len()
            || retained
                .iter()
                .any(|arm| matches!(self.ctx.krate.types.get(*arm), Some(Type::Unknown)))
        {
            return None;
        }
        let narrowed = self.intern_filtered_union(retained)?;
        Some(smelt_hir::type_normalize::rebuild_optional(
            &mut self.ctx.krate.types,
            narrowed,
            undefined,
            null,
        ))
    }

    /// Intern the canonical type produced by a non-empty union filter.
    pub(in crate::lowering) fn intern_filtered_union(
        &mut self,
        retained: Vec<smelt_hir::TypeId>,
    ) -> Option<smelt_hir::TypeId> {
        match retained.as_slice() {
            [] => None,
            [single] => Some(*single),
            _ => Some(self.ctx.krate.types.intern(Type::Union(retained))),
        }
    }
}
