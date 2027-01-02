//! Annotation types the TypeScript 7 checker evaluates for Smelt.
//!
//! Smelt lowers TypeScript annotations itself (`ty/annotations.rs`), and
//! whatever that lowering cannot evaluate erases to `Unknown`. Examples are a
//! conditional type whose arms differ, `ReturnType<H>` of a union of handler
//! types, `Router['match']`, or a mapped type. The TypeScript 7 checker
//! evaluates exactly those operators. When the transpiler embeds it,
//! [`crate::FrontendOptions::ts_facts`] carries `getTypeFromTypeNode` for
//! every annotation node, keyed by source span.
//!
//! # The rule
//!
//! When an annotation's own lowering yields `Unknown`, ask the checker what
//! the annotation evaluates to, **re-spell that type as TypeScript type syntax
//! that resolves in this module**, and lower the re-spelled annotation through
//! the ordinary [`ModuleBuilder::ts_type_to_hir`] path. Re-spelling instead of
//! mapping the checker's type straight to HIR keeps one source of truth for
//! every lowering convention: a checker-evaluated `Response | undefined`
//! lowers exactly as if the source had written `Response | undefined`
//! (nullish flattening, callable-union arity, host classes, literal unions).
//! Types are spelled structurally where they can be, and by alias name only
//! where they cannot (alias-backed object shapes).
//! The behaviour requirement is unchanged from writing the evaluated type by
//! hand. The type-preservation requirement is that the value keeps the type
//! TypeScript proved instead of `Unknown`.
//!
//! The re-spelling is conservative and declines (keeping the erasure) unless
//! every part can be named faithfully:
//!
//! - a type the checker could not evaluate (still generic, depth-truncated) or
//!   that is itself dynamic at the top (`any`, `unknown`, `object`, `symbol`);
//! - a named class, interface, enum or alias that is not visible here under
//!   its own name: lib types must not be shadowed by a module type or import,
//!   and user types must be declared in this file or imported from the file
//!   that declares them;
//! - a free type parameter that is not in scope at the annotation, and the
//!   polymorphic `this` (Smelt's own rule maps it to the enclosing class);
//! - a structural object type other than a single call signature (Smelt names
//!   anonymous object shapes after their source site, which a re-spelling
//!   cannot reproduce), except a plain-data record for an unannotated literal
//!   binding, spelled as its type literal (structural records are named by
//!   structure, so it lowers to the struct the same literal written in source
//!   lowers to).

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;

use oxc::allocator::Allocator;
use oxc::ast::ast::{
    ComputedMemberExpression, Expression, Function, MemberExpression, Statement,
    StaticMemberExpression,
};
use oxc::parser::Parser;
use oxc::span::{GetSpan, SourceType};
use smelt_hir::{ErasureReason, Relation, Type, TypeId};
use smelt_ts_model::model::{
    TsDeferredKind, TsObjectType, TsProperty, TsSignature, TsSymbolRef, TsTupleElement,
    TsTupleElementKind, TsType,
};
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind, TupleRead};

use super::body_arena::BodyArena;
use super::js_text::js_str_text;
use super::support::source_spelling;
use super::{ModuleBuilder, SHARED_TUPLE, TypeOrigin};
use crate::context::{ModuleKey, ObjectUse, QualifiedExport};
use crate::declared_types::{is_lib_file, same_file};

pub(in crate::lowering) mod iterator_shape;
use super::literal_record_uses::{ArgumentUse, Disqualifier, LiteralDecision, SlotFile, SlotUse};

/// Nesting depth beyond which a re-spelling gives up.
const MAX_DEPTH: usize = 12;

/// TypeScript's apparent-type root interfaces; see [`Respeller::spelled_name`].
const APPARENT_TYPE_ROOTS: [&str; 4] =
    ["Object", "Function", "CallableFunction", "NewableFunction"];

/// The member an access names: `receiver.name`, or `receiver[key]`.
pub(in crate::lowering) struct MemberRead<'name> {
    /// Where the receiver is spelled.
    receiver: oxc::span::Span,
    /// The member's name, unless it is a number, computed at run time or private.
    ///
    /// A position of a tuple has none: a test of one element narrows the others
    /// (`if (m[0] === "count")` of `["count", number] | ["text", string]`), so what
    /// the receiver declares there is what the test left of it.
    name: Option<Cow<'name, str>>,
}

impl<'name> MemberRead<'name> {
    /// That of `receiver.name`.
    pub(in crate::lowering) fn of_static(member: &'name StaticMemberExpression<'_>) -> Self {
        Self {
            receiver: member.object.span(),
            name: Some(Cow::Borrowed(member.property.name.as_str())),
        }
    }

    /// That of `receiver[key]`.
    pub(in crate::lowering) fn of_computed(member: &'name ComputedMemberExpression<'_>) -> Self {
        Self {
            receiver: member.object.span(),
            name: member
                .static_property_info()
                .map(|(_, name)| js_str_text(name)),
        }
    }

    /// That of `receiver.#name`.
    pub(in crate::lowering) const fn of_private(receiver: oxc::span::Span) -> Self {
        Self {
            receiver,
            name: None,
        }
    }

    /// That of the assigned `member`.
    pub(in crate::lowering) fn of_target(member: &'name MemberExpression<'_>) -> Self {
        match member {
            MemberExpression::StaticMemberExpression(own) => Self::of_static(own),
            MemberExpression::ComputedMemberExpression(own) => Self::of_computed(own),
            MemberExpression::PrivateFieldExpression(own) => Self::of_private(own.object.span()),
        }
    }
}

impl ModuleBuilder<'_> {
    /// The checker-evaluated type of the annotation at `start..end`, lowered
    /// through Smelt's annotation path; `None` when the checker has no
    /// faithful answer (see the module docs).
    pub(in crate::lowering) fn checker_annotation_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = facts.type_node_id_at(&self.path, start, end)?;
        self.respell_and_lower(facts, id, start, end)
    }

    /// [`Self::checker_binding_type`] of a declaration that has no type written,
    /// and the erased type where the checker gives it `any`, as it does what
    /// nothing says the type of when the project has `noImplicitAny` off.
    pub(in crate::lowering) fn unwritten_binding_type(
        &mut self,
        binding: oxc::span::Span,
    ) -> Option<TypeId> {
        if let Some(ty) = self.checker_binding_type(binding.start, binding.end) {
            return Some(ty);
        }
        self.checker_types_as_erased(binding.start, binding.end)
            .then(|| self.erase(ErasureReason::MissingAnnotation))
    }

    /// The checker's type for the value binding at `start..end` (an
    /// unannotated, contextually typed parameter), lowered.
    ///
    /// A test file's `(c) => c.text('x')` handler never imports `Context`, yet
    /// TypeScript knows `c` is one ([`Respeller::spelled_name`]).
    pub(in crate::lowering) fn checker_binding_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = facts.type_id_at(&self.path, start, end)?;
        self.respell_and_lower(facts, id, start, end)
    }

    /// `read`, the value of the variable or member spelled at `span` whose
    /// declared type is a union, asserted to the arms the checker's flow
    /// analysis leaves at that position. `member` says which member it is, for one.
    ///
    /// TypeScript narrows an access path as it narrows a variable: inside
    /// `if (typeof l.n === "number")`, `l.n` is a `number`. Smelt's own flow
    /// narrowing follows locals only, so the read kept the union and `l.n + 1`
    /// concatenated text. The checker's type at the read is the narrowed one;
    /// when it lowers to an arm of the declared union (or a union of some of its
    /// arms), the read is that type through the same checked assertion `l.n as
    /// number` lowers to, marked as a flow narrowing: the place may hold another
    /// arm by now, and a use that takes any of them reads it
    /// (`smelt_mir`'s `passes::wide_reads`). Any other answer (no narrowing, a type that does not
    /// lower, a type outside the union) leaves the read as it was.
    ///
    /// The absence of an optional declared type is the read's own: it is dropped
    /// with the arms a test excluded, and kept when the checker leaves every arm.
    /// A missing key TypeScript does not type is kept beside any arm, as it is for
    /// a record of one type: `typeof d.k === "number"` says nothing about it on
    /// the other branch.
    ///
    /// Only flow analysis narrows: a type at the read that is the member's own
    /// declared type on its receiver is no narrowing, even where Smelt's field is
    /// wider than that declaration. A record a callee merges other types into
    /// (`Object.assign(t, { label: 5 })`) holds `string | number` where
    /// TypeScript still declares `label: string`; asserting the read to `string`
    /// would reject the number the field holds.
    pub(in crate::lowering) fn checker_narrowed_read(
        &mut self,
        span: oxc::span::Span,
        member: Option<MemberRead<'_>>,
        read: smelt_hir::ExprId,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let (declared, ..) = smelt_hir::type_normalize::peel_optional(
            &self.ctx.krate.types,
            Self::expr_ty(body, read),
        );
        if matches!(self.ctx.krate.types.get(declared), Some(Type::Class { .. })) {
            return self.checker_instance_read(span, read, body);
        }
        self.checker_narrowed_arms(span, member, read, body)
            .map_or(read, |ty| {
                body.push_flow_narrowing(read, ty, self.span(span.start, span.end))
            })
    }

    /// The read of `local`, spelled at `start..end`, asserted to the one arm of
    /// its union that the checker's flow analysis leaves there. Smelt's own tests
    /// say less after a test kept in a `const` (`const isB = e.kind === "b"; if
    /// (isB) ...`), after an `if` one of whose two branches always leaves, and
    /// where one test follows another (`a || c`, then not `c`).
    ///
    /// Only for a union whose arms a literal field tells apart
    /// ([`Self::arms_told_apart`]).
    ///
    /// Where several arms are left there is no answer, and the variable is read as
    /// it was. That read gives the same values, and the smaller union would be made
    /// from a copy.
    pub(in crate::lowering) fn checker_narrowed_local(
        &mut self,
        local: smelt_hir::LocalId,
        start: u32,
        end: u32,
        body: &mut smelt_hir::Body,
    ) -> Option<smelt_hir::ExprId> {
        let declared = Self::local_ty(body, local);
        if !self.arms_told_apart(declared) {
            return None;
        }
        let span = self.span(start, end);
        let read = body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::Local(local),
            ty: declared,
            span,
        });
        let ty = self.checker_narrowed_arms(oxc::span::Span::new(start, end), None, read, body)?;
        (self.arms_of(ty).len() == 1).then(|| body.push_flow_narrowing(read, ty, span))
    }

    /// `receiver`, the variable spelled at `span`, asserted to the arms the checker
    /// leaves there where another arm of its union has no `property`: the read of it
    /// is then of those arms and of no other
    /// ([`Self::checker_narrowed_local`] leaves several arms as they are).
    pub(in crate::lowering) fn arms_with_member(
        &mut self,
        span: oxc::span::Span,
        receiver: smelt_hir::ExprId,
        property: &str,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let is_variable = body
            .expr_at(receiver)
            .is_some_and(|expr| matches!(expr.kind, smelt_hir::ExprKind::Local(_)));
        if !is_variable {
            return receiver;
        }
        let field = self.intern_source_name(property);
        let declared = Self::expr_ty(body, receiver);
        let lacks_it = self.arms_told_apart(declared)
            && self
                .arms_of(declared)
                .into_iter()
                .any(|arm| self.interface_arm_lacks_member(arm, field));
        if !lacks_it {
            return receiver;
        }
        self.checker_narrowed_arms(span, None, receiver, body)
            .map_or(receiver, |ty| {
                body.push_flow_narrowing(receiver, ty, self.span(span.start, span.end))
            })
    }

    /// The type [`Self::checker_narrowed_read`] asserts a read of a union to.
    fn checker_narrowed_arms(
        &mut self,
        span: oxc::span::Span,
        member: Option<MemberRead<'_>>,
        read: smelt_hir::ExprId,
        body: &smelt_hir::Body,
    ) -> Option<TypeId> {
        let declared = Self::expr_ty(body, read);
        let (present, ..) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, declared);
        if !matches!(self.ctx.krate.types.get(present), Some(Type::Union(_))) {
            return None;
        }
        let facts = self.ts_facts?;
        // A tuple changed as an array can hold another arm there, which this use takes.
        if facts.tuple_read(&self.path, span.end) == Some(TupleRead::Anything) {
            return None;
        }
        let id = facts.type_id_at(&self.path, span.start, span.end)?;
        let own_type = member.and_then(|own| self.checker_declared_member_type(&own));
        if own_type.as_ref().is_some_and(|own| own.is(facts, id)) {
            return None;
        }
        // No test of a record entry rules out a key that is missing, unless
        // TypeScript types the absence too.
        let may_miss = declared != present
            && self.record_read_may_miss(body, read)
            && own_type.is_none_or(|own| !own.undefined);
        if self.unnarrowed_reads.contains(&(id, declared)) {
            return None;
        }
        let narrowed = self.fewer_arms(facts, id, span, declared, present)?;
        Some(if may_miss {
            smelt_hir::type_normalize::admit_undefined(&mut self.ctx.krate.types, narrowed)
        } else {
            narrowed
        })
    }

    /// The arms of `declared` that the checker type `id` of the read at `span`
    /// leaves, where they are fewer. `present` is `declared` without its absence.
    ///
    /// That `id` is the whole of `declared` is a fact of the two types, so it is
    /// kept for the next read (`unnarrowed_reads`), but only once `id`
    /// lowered to exactly that. An `id` that does not lower here says nothing: it
    /// may at a later read, in another scope or after another declaration.
    fn fewer_arms(
        &mut self,
        facts: &TsTypeFacts,
        id: TsTypeId,
        span: oxc::span::Span,
        declared: TypeId,
        present: TypeId,
    ) -> Option<TypeId> {
        let arms = self.arms_of(present);
        let records_before = self.ctx.krate.erasures.len();
        let lowered = self.respell_and_lower(facts, id, span.start, span.end);
        let is_clean = self.ctx.krate.erasures.len() == records_before;
        self.ctx.krate.erasures.truncate(records_before);
        let within = lowered.filter(|narrowed| {
            is_clean
                && *narrowed != declared
                && *narrowed != present
                && match self.ctx.krate.types.get(*narrowed) {
                    Some(Type::Union(kept)) => {
                        kept.len() < arms.len() && kept.iter().all(|arm| arms.contains(arm))
                    }
                    Some(_) => arms.contains(narrowed),
                    None => false,
                }
        });
        let is_whole = is_clean && lowered.is_some_and(|ty| ty == declared || ty == present);
        let narrowed = within.or_else(|| self.object_arms_left(facts, id, &arms));
        // An absence can be an arm of the union as well, and leaving it out alone
        // is no narrowing there either.
        let present_arms = |ty| {
            self.arms_of(ty)
                .into_iter()
                .filter(|arm| !matches!(self.ctx.krate.types.get(*arm), Some(Type::None(_))))
                .count()
        };
        let fewer = narrowed.filter(|ty| present_arms(*ty) != present_arms(present));
        if fewer.is_none() && is_whole && !self.types.has_param() {
            self.unnarrowed_reads.insert((id, declared));
        }
        fewer
    }

    /// The read of a place declared as a class or an interface, at the class a
    /// test left there: `pets[1].lives` after `pets[1] instanceof Cat`. The read
    /// is the object the place holds, asked for as that class.
    pub(in crate::lowering) fn checker_instance_read(
        &mut self,
        span: oxc::span::Span,
        read: smelt_hir::ExprId,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let Some(facts) = self.ts_facts else {
            return read;
        };
        let Some(id) = facts.type_id_at(&self.path, span.start, span.end) else {
            return read;
        };
        let is_instance = facts
            .types
            .get(id)
            .is_some_and(|ty| matches!(ty.kind, TsTypeKind::Named { .. }));
        if !is_instance {
            return read;
        }
        let declared = Self::expr_ty(body, read);
        let (present, ..) =
            smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, declared);
        let records = self.ctx.krate.erasures.len();
        let lowered = self.respell_and_lower(facts, id, span.start, span.end);
        let is_clean = self.ctx.krate.erasures.len() == records;
        self.ctx.krate.erasures.truncate(records);
        match lowered {
            Some(narrowed) if is_clean && self.is_narrower_class(present, narrowed) => {
                body.push_flow_narrowing(read, narrowed, self.span(span.start, span.end))
            }
            _ => read,
        }
    }

    /// Whether the type written at `span` is a tuple type, however it is stored.
    pub(in crate::lowering) fn annotates_tuple(&self, span: oxc::span::Span) -> bool {
        self.ts_facts.is_some_and(|facts| {
            facts
                .type_node_id_at(&self.path, span.start, span.end)
                .and_then(|id| facts.types.get(id))
                .is_some_and(|ty| is_tuple_type(facts, ty))
        })
    }

    /// Whether the checker types the expression or pattern at `span` as a tuple,
    /// however it is stored.
    pub(in crate::lowering) fn checker_types_as_tuple(&self, span: oxc::span::Span) -> bool {
        self.ts_facts.is_some_and(|facts| {
            facts
                .type_at(&self.path, span.start, span.end)
                .is_some_and(|ty| is_tuple_type(facts, ty))
        })
    }

    /// The type of the element at the static `position` of a tuple stored as a
    /// list, which types its elements as one union: `p[1]` of a shared
    /// `[string, number]` is a `number`.
    ///
    /// The element is checked where it is read, as `p[1] as number` is: a
    /// tuple can hold something else there once it was changed as an array.
    pub(in crate::lowering) fn checker_tuple_element_read(
        &mut self,
        span: oxc::span::Span,
        receiver_span: oxc::span::Span,
        read: smelt_hir::ExprId,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let Some(facts) = self.ts_facts else {
            return read;
        };
        let item = Self::expr_ty(body, read);
        let used = facts.tuple_read(&self.path, span.end);
        // A missing number is `NaN` to arithmetic, and says itself that it is
        // missing where any value goes.
        if used != Some(TupleRead::Member)
            && matches!(self.ctx.krate.types.get(item), Some(Type::Float))
        {
            return read;
        }
        if used == Some(TupleRead::Anything) {
            self.admit_missing(read, item, body);
            return read;
        }
        if !facts
            .type_at(&self.path, receiver_span.start, receiver_span.end)
            .is_some_and(|receiver| is_tuple_type(facts, receiver))
        {
            return read;
        }
        let position = facts
            .type_id_at(&self.path, span.start, span.end)
            .and_then(|id| self.tuple_position(facts, id, span, item));
        let may_miss = self.reads_open_tuple_part(facts, span, receiver_span);
        self.tuple_element_at(read, item, position, may_miss, body)
    }

    /// Whether the element read at `span` may be one of the `...T` of the tuple at
    /// `receiver_span`: how many those are is what `T` says, so one past the last
    /// is `undefined` as in a list. A type written out before it has an element.
    fn reads_open_tuple_part(
        &self,
        facts: &TsTypeFacts,
        span: oxc::span::Span,
        receiver_span: oxc::span::Span,
    ) -> bool {
        let read = facts.type_id_at(&self.path, span.start, span.end);
        facts
            .type_at(&self.path, receiver_span.start, receiver_span.end)
            .into_iter()
            .flat_map(|receiver| match &receiver.kind {
                TsTypeKind::Tuple { elements, .. } => elements.as_slice(),
                _ => &[],
            })
            .take_while(|element| Some(element.ty) != read)
            .any(|element| element.kind == TsTupleElementKind::Variadic)
    }

    /// `element`, what the array pattern at `pattern` reads at `position` of a
    /// tuple stored as a list, with the type that position has: the `v` of
    /// `const [k, v] = pair` is a `number`. A position with a default
    /// (`has_default`) or an optional one may be missing, as in a list; one that
    /// is missing although its type requires it throws, unless every use of the
    /// name takes any value (`name_end` is where the name ends).
    pub(in crate::lowering) fn checker_tuple_pattern_element(
        &mut self,
        pattern: oxc::span::Span,
        position: usize,
        has_default: bool,
        name_end: u32,
        element: smelt_hir::ExprId,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let (Some(Type::Optional(item, _)), Some(facts)) = (
            self.ctx
                .krate
                .types
                .get(Self::expr_ty(body, element))
                .cloned(),
            self.ts_facts,
        ) else {
            return element;
        };
        let Some(TsTypeKind::Tuple { elements, .. }) = facts
            .type_at(&self.path, pattern.start, pattern.end)
            .map(|tuple| &tuple.kind)
        else {
            return element;
        };
        let Some(own) = elements.get(position) else {
            return element;
        };
        if facts.tuple_read(&self.path, name_end) == Some(TupleRead::Anything) {
            self.admit_missing(element, item, body);
            return element;
        }
        // After elements of any number, a position says nothing of the element.
        let fixed = elements
            .iter()
            .take(position.saturating_add(1))
            .all(|fixed_element| {
                matches!(
                    fixed_element.kind,
                    TsTupleElementKind::Required | TsTupleElementKind::Optional
                )
            });
        let may_miss = has_default || own.kind != TsTupleElementKind::Required;
        let own = fixed
            .then(|| self.tuple_position(facts, own.ty, pattern, item))
            .flatten();
        self.tuple_element_at(element, item, own, may_miss, body)
    }

    /// The checker type `id` of a position of a tuple whose elements are stored
    /// as `item`, when it is one or some of its arms.
    fn tuple_position(
        &mut self,
        facts: &TsTypeFacts,
        id: TsTypeId,
        span: oxc::span::Span,
        item: TypeId,
    ) -> Option<TypeId> {
        let records_before = self.ctx.krate.erasures.len();
        let position = self.respell_and_lower(facts, id, span.start, span.end);
        self.ctx.krate.erasures.truncate(records_before);
        let types = &self.ctx.krate.types;
        let [whole, own] =
            [item, position?].map(|ty| smelt_hir::type_normalize::peel_optional(types, ty).0);
        let arms = |ty| match types.get(ty) {
            Some(Type::Union(arms)) => arms.clone(),
            _ => vec![ty],
        };
        let stored = arms(whole);
        arms(own)
            .iter()
            .all(|arm| stored.contains(arm))
            .then_some(position?)
    }

    /// `read`, an element of a tuple whose elements are stored as `item`, at the
    /// type `position` of its place in the tuple.
    ///
    /// The element is checked where it is read: a tuple changed as an array can
    /// hold a value of another place there, or nothing. With `may_miss`, nothing
    /// is `undefined`; otherwise it throws a `TypeError`, as a value of another
    /// type does.
    fn tuple_element_at(
        &mut self,
        read: smelt_hir::ExprId,
        item: TypeId,
        position: Option<TypeId>,
        may_miss: bool,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let types = &mut self.ctx.krate.types;
        let (whole, undefined, null) = smelt_hir::type_normalize::peel_optional(types, item);
        let erased = matches!(types.get(whole), Some(Type::Unknown));
        let (own, own_undefined, own_null) = match position {
            Some(position) if !erased => smelt_hir::type_normalize::peel_optional(types, position),
            _ => (whole, undefined, null),
        };
        // A position that takes any value takes `undefined`, so a missing one is
        // no error: `args[0]` of `...args: [key?: unknown | string]`.
        let takes_any = !erased
            && match types.get(own) {
                Some(Type::Union(arms)) => arms
                    .iter()
                    .any(|arm| matches!(types.get(*arm), Some(Type::Unknown))),
                own => matches!(own, Some(Type::Unknown)),
            };
        let own_undefined = own_undefined || may_miss || takes_any;
        let wanted =
            smelt_hir::type_normalize::rebuild_optional(types, own, own_undefined, own_null);
        // An erased element says itself that it is missing.
        if wanted == item && (erased || own_undefined || own_null) {
            if let Some(expr) = body.expr_at_mut(read) {
                expr.ty = item;
            }
            return read;
        }
        self.admit_missing(read, item, body);
        let from = if own_undefined || own_null {
            read
        } else {
            self.present_tuple_element(read, body)
        };
        if Self::expr_ty(body, from) == wanted {
            return from;
        }
        let span = Self::body_expr_span(body, read);
        body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::TypeAssert { value: from },
            ty: wanted,
            span,
        })
    }

    /// Lets `read`, an element stored as `item`, answer `undefined` where the
    /// tuple is too short. An erased element does already.
    fn admit_missing(&mut self, read: smelt_hir::ExprId, item: TypeId, body: &mut smelt_hir::Body) {
        let types = &mut self.ctx.krate.types;
        let ty = if matches!(types.get(item), Some(Type::Unknown)) {
            item
        } else {
            smelt_hir::type_normalize::admit_undefined(types, item)
        };
        if let Some(expr) = body.expr_at_mut(read) {
            expr.ty = ty;
        }
    }

    /// `read`, an optional element of a shared tuple, without its absent case: a
    /// tuple that got too short for it throws a `TypeError`.
    fn present_tuple_element(
        &self,
        read: smelt_hir::ExprId,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let object_use = self
            .object_position(Self::body_expr_span(body, read))
            .cloned()
            .unwrap_or_else(|| {
                ObjectUse::Other("expected an element of a tuple, got undefined".to_owned())
            });
        self.checked_present(read, &object_use, body)
    }

    /// [`Self::checker_tuple_pattern_element`] for the list `rest` of what the
    /// pattern leaves from `position` on.
    pub(in crate::lowering) fn checker_tuple_pattern_rest(
        &mut self,
        pattern: oxc::span::Span,
        position: usize,
        rest: smelt_hir::ExprId,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let Some(Type::List(whole)) = self.ctx.krate.types.get(Self::expr_ty(body, rest)).cloned()
        else {
            return rest;
        };
        let Some(own) = self.tuple_positions_from(pattern, position, whole) else {
            return rest;
        };
        let ty = self.ctx.krate.types.intern(Type::List(own));
        let span = Self::body_expr_span(body, rest);
        body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::TypeAssert { value: rest },
            ty,
            span,
        })
    }

    /// The type of the positions from `from` on of the tuple the array pattern at
    /// `pattern` takes apart, when it is some of the arms of the union `whole` of
    /// all its positions.
    fn tuple_positions_from(
        &mut self,
        pattern: oxc::span::Span,
        from: usize,
        whole: TypeId,
    ) -> Option<TypeId> {
        let Some(Type::Union(arms)) = self.ctx.krate.types.get(whole).cloned() else {
            return None;
        };
        let facts = self.ts_facts?;
        let tuple = facts.type_at(&self.path, pattern.start, pattern.end)?;
        let TsTypeKind::Tuple { elements, .. } = &tuple.kind else {
            return None;
        };
        // After elements of any number, a position says nothing of the element.
        if elements.iter().take(from).any(|element| {
            matches!(
                element.kind,
                TsTupleElementKind::Rest | TsTupleElementKind::Variadic
            )
        }) {
            return None;
        }
        let positions = elements
            .iter()
            .skip(from)
            .map(|element| element.ty)
            .collect::<Vec<_>>();
        let records_before = self.ctx.krate.erasures.len();
        let mut own = Vec::new();
        for id in positions {
            let ty = self.respell_and_lower(facts, id, pattern.start, pattern.end);
            self.ctx.krate.erasures.truncate(records_before);
            let ty = match self.ctx.krate.types.get(ty?) {
                Some(Type::Optional(present, _)) => *present,
                _ => ty?,
            };
            match self.ctx.krate.types.get(ty) {
                Some(Type::Union(kept)) => own.extend(kept.iter().copied()),
                _ => own.push(ty),
            }
        }
        let mut seen = HashSet::new();
        own.retain(|ty| seen.insert(*ty));
        if own.is_empty() || own.len() >= arms.len() || !own.iter().all(|ty| arms.contains(ty)) {
            return None;
        }
        Some(match own.as_slice() {
            [only] => *only,
            _ => self.ctx.krate.types.intern(Type::Union(own)),
        })
    }

    /// `value`, a tuple stored as a list because the program shares it, as the
    /// plain tuple of its elements, for a use that only reads them. Every other
    /// value is answered as it is.
    pub(in crate::lowering) fn shared_tuple_elements(
        &mut self,
        value: smelt_hir::ExprId,
        span: oxc::span::Span,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        match self.ctx.krate.types.get(Self::expr_ty(body, value)) {
            // Erased elements say nothing about their positions.
            Some(Type::List(element))
                if !matches!(self.ctx.krate.types.get(*element), Some(Type::Unknown)) => {}
            _ => return value,
        }
        let Some(facts) = self.ts_facts else {
            return value;
        };
        let Some(id) = facts.type_id_at(&self.path, span.start, span.end) else {
            return value;
        };
        let Some(ty) = self.plain_tuple_type(facts, id, span) else {
            return value;
        };
        self.asserted_copy(value, ty, span, body)
    }

    /// [`Self::shared_tuple_elements`] for each element of the list `entries`,
    /// drained from the iterable written at `span`.
    pub(in crate::lowering) fn shared_entries_elements(
        &mut self,
        entries: smelt_hir::ExprId,
        span: oxc::span::Span,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        let Some(Type::List(entry_ty)) = self.ctx.krate.types.get(Self::expr_ty(body, entries))
        else {
            return entries;
        };
        if !self.is_list(*entry_ty) {
            return entries;
        }
        let Some(facts) = self.ts_facts else {
            return entries;
        };
        let entry = facts
            .type_at(&self.path, span.start, span.end)
            .and_then(|iterable| match &iterable.kind {
                TsTypeKind::Array { element, .. } => Some(*element),
                TsTypeKind::Named { type_arguments, .. } => type_arguments.first().copied(),
                _ => None,
            });
        let Some(plain) = entry.and_then(|entry| self.plain_tuple_type(facts, entry, span)) else {
            return entries;
        };
        let ty = self.ctx.krate.types.intern(Type::List(plain));
        self.asserted_copy(entries, ty, span, body)
    }

    /// Whether `ty` is a list.
    fn is_list(&self, ty: TypeId) -> bool {
        matches!(self.ctx.krate.types.get(ty), Some(Type::List(_)))
    }

    /// The tuple type of the elements of the shared tuple type `id`.
    fn plain_tuple_type(
        &mut self,
        facts: &TsTypeFacts,
        id: TsTypeId,
        span: oxc::span::Span,
    ) -> Option<TypeId> {
        let TsTypeKind::Tuple {
            elements,
            readonly,
            shared: true,
        } = &facts.types.get(id)?.kind
        else {
            return None;
        };
        self.lower_spelled(facts, (span.start, span.end), false, |respeller| {
            respeller.tuple(elements, *readonly, false, 0)
        })
    }

    /// `value` converted to `ty`.
    fn asserted_copy(
        &self,
        value: smelt_hir::ExprId,
        ty: TypeId,
        span: oxc::span::Span,
        body: &mut smelt_hir::Body,
    ) -> smelt_hir::ExprId {
        body.push_expr(smelt_hir::Expr {
            kind: smelt_hir::ExprKind::TypeAssert { value },
            ty,
            span: self.span(span.start, span.end),
        })
    }

    /// Whether `expression` is a member the checker gives another type where it is
    /// read than its receiver declares it with.
    pub(in crate::lowering) fn checker_narrows_member(&self, expression: &Expression<'_>) -> bool {
        let Some(member) = expression.without_parentheses().as_member_expression() else {
            return false;
        };
        let span = member.span();
        let Some(facts) = self.ts_facts else {
            return false;
        };
        facts
            .type_id_at(&self.path, span.start, span.end)
            .is_some_and(|id| {
                self.checker_declared_member_type(&MemberRead::of_target(member))
                    .is_none_or(|own| !own.is(facts, id))
            })
    }

    /// The type `member` is declared with on the checker's type of its receiver.
    fn checker_declared_member_type(&self, member: &MemberRead<'_>) -> Option<DeclaredMember> {
        let facts = self.ts_facts?;
        let receiver = facts.type_id_at(&self.path, member.receiver.start, member.receiver.end)?;
        let mut declared = DeclaredMember::default();
        declared
            .collect(facts, receiver, member)
            .then_some(declared)
    }

    /// The arms of a union that checker type `id` leaves, when it is an object
    /// type or a union of them, or `None` when it leaves every arm or one of its
    /// object types is not told apart from the others.
    ///
    /// An arm written in place (`{ k: "g"; o: E<T> }`) has no name the checker
    /// could give back, and inside a generic alias its fields are spelled in the
    /// alias's parameters. `id` is known to be some of the arms, so the
    /// properties an arm declares and the literals they admit say which one.
    fn object_arms_left(
        &mut self,
        facts: &TsTypeFacts,
        id: TsTypeId,
        arms: &[TypeId],
    ) -> Option<TypeId> {
        let left = match &facts.types.get(id)?.kind {
            TsTypeKind::Union { members, .. } => members.clone(),
            _ => vec![id],
        };
        let kept = left
            .into_iter()
            .map(|member| {
                let TsTypeKind::Object(object) = &facts.types.get(member)?.kind else {
                    return None;
                };
                let mut found = arms
                    .iter()
                    .filter(|arm| self.record_declares(**arm, facts, object));
                found.next().filter(|_| found.next().is_none()).copied()
            })
            .collect::<Option<Vec<_>>>()?;
        let retained: Vec<TypeId> = arms
            .iter()
            .filter(|arm| kept.contains(arm))
            .copied()
            .collect();
        if retained.len() == arms.len() {
            return None;
        }
        self.intern_filtered_union(retained)
    }

    /// Whether the record type `record` declares exactly the properties of
    /// `object`, each admitting the literals it has there.
    fn record_declares(&self, record: TypeId, facts: &TsTypeFacts, object: &TsObjectType) -> bool {
        let (Some(fields), Some(ty)) = (
            self.contextual_record_literal_fields(record),
            self.ctx.krate.types.get(record),
        ) else {
            return false;
        };
        object.call_signatures.is_empty()
            && object.construct_signatures.is_empty()
            && object.index_signatures.is_empty()
            && fields.len() == object.properties.len()
            && object.properties.iter().all(|property| {
                fields.iter().any(|field| {
                    self.ctx.krate.symbols.source(field.name) == Some(property.name.as_str())
                }) && self
                    .arm_field_literals(ty, &property.name)
                    .is_none_or(|admitted| {
                        checker_literals(facts, property.ty).is_some_and(|literals| {
                            literals.iter().all(|literal| admitted.contains(literal))
                        })
                    })
            })
    }

    /// The checker's type of the value spelled at `span` when it has no
    /// `undefined` or `null` in it and lowers without erasure.
    ///
    /// A value lowered against an optional slot carries the slot's
    /// `Optional` type (`list = [1, 2]` into a `number[] | undefined` local
    /// is an `Option` literal), which hides that the value itself is always
    /// present. TypeScript narrows the variable to the value's own type after
    /// such an assignment; this is that type. `None` when the checker has no
    /// type there, the type may be absent, or it does not lower cleanly.
    pub(in crate::lowering) fn checker_present_value_type(
        &mut self,
        span: oxc::span::Span,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = facts.type_id_at(&self.path, span.start, span.end)?;
        let records_before = self.ctx.krate.erasures.len();
        let lowered = self.respell_and_lower(facts, id, span.start, span.end);
        if self.ctx.krate.erasures.len() != records_before {
            self.ctx.krate.erasures.truncate(records_before);
            return None;
        }
        lowered.filter(|ty| {
            !matches!(
                self.ctx.krate.types.get(*ty),
                Some(Type::Optional(..) | Type::None(_) | Type::Unknown)
            )
        })
    }

    /// Whether TypeScript evolves the type of the variable whose declaration name spans
    /// `start..end`.
    pub(in crate::lowering) fn evolves(&self, start: u32, end: u32) -> bool {
        self.ts_facts
            .is_some_and(|facts| facts.evolved_type_id_at(&self.path, start, end).is_some())
    }

    /// Whether the value spelled at `span` can be a generator or an instance of
    /// a class the program declares. `false` without facts.
    pub(in crate::lowering) fn checker_gives_generator_or_instance(
        &mut self,
        span: oxc::span::Span,
    ) -> bool {
        let lowered = self
            .ts_facts
            .and_then(|facts| facts.type_id_at(&self.path, span.start, span.end))
            .and_then(|id| self.checker_type_spelled(id));
        lowered.is_some_and(|ty| {
            self.flatten_union_member_types(ty).into_iter().any(|arm| {
                matches!(self.ctx.krate.types.get(arm), Some(Type::Generator { .. }))
                    || self.declared_class_type(arm)
            })
        })
    }

    /// The type TypeScript evolved for an unannotated `= []` or `= null` variable whose
    /// declaration name spans `start..end`, lowered as if the source had
    /// written it as the annotation.
    ///
    /// `const removed = []; .. removed.push(v); return removed;` is `T[]` in
    /// TypeScript. A hand port declares `let mut removed: Vec<T>`. Without
    /// the checker the empty literal has no element evidence and erases. See
    /// `TsTypeFacts::evolved_type_id_at` for which type is taken. The
    /// re-spelling declines like an annotation does, keeping the erasure.
    pub(in crate::lowering) fn checker_evolved_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = facts.evolved_type_id_at(&self.path, start, end)?;
        self.respell_and_lower(facts, id, start, end)
    }

    /// The checker's type id for the call at `start..end`: the instance its
    /// value is consumed at when the call answers a GENERIC function
    /// (`take(2)` in `apply(xs, take(2))` is `(items: number[]) => number[]`,
    /// see `TsTypeFacts::consumed_instance_type_id_at`), else the call's own
    /// type. A generic function value has no Rust type; the instance it is
    /// used at is the only type its emitted value can carry.
    pub(in crate::lowering) fn checker_call_type_id(
        &self,
        start: u32,
        end: u32,
    ) -> Option<TsTypeId> {
        let facts = self.ts_facts?;
        facts
            .consumed_instance_type_id_at(&self.path, start, end)
            .or_else(|| facts.type_id_at(&self.path, start, end))
    }

    /// The type the checker resolved the call at `start..end` to, lowered.
    ///
    /// The checker saw every candidate position of the call, including ones the
    /// lowered arguments no longer show. Its `unknown` is the source-level
    /// dynamic boundary and is answered as such. `any` makes no such claim (an
    /// unresolved import answers `any` too), so it is `None`, like a type that
    /// cannot be spelled here.
    pub(in crate::lowering) fn checker_call_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = self.checker_call_type_id(start, end)?;
        if matches!(
            facts.types.get(id).map(|ty| &ty.kind),
            Some(TsTypeKind::Unknown)
        ) {
            return Some(self.erase(ErasureReason::SourceUnknown));
        }
        self.respell_and_lower(facts, id, start, end)
    }

    /// Whether the checker says that the call at `start..end` never answers
    /// `undefined`.
    pub(in crate::lowering) fn checker_says_present(&self, start: u32, end: u32) -> bool {
        self.ts_facts
            .zip(self.checker_call_type_id(start, end))
            .is_some_and(|(facts, id)| !checker_type_admits_undefined(facts, id))
    }

    /// [`Self::checker_call_type`] of a call that answers a primitive, or an
    /// absence; `None` for any other call.
    pub(in crate::lowering) fn checker_primitive_call_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = self.checker_call_type_id(start, end)?;
        let present = |own| checker_type_is_primitive(facts, own, 0);
        let answers = match &facts.types.get(id)?.kind {
            TsTypeKind::Union { members, .. } => {
                members.iter().any(|own| present(*own))
                    && members.iter().all(|own| {
                        present(*own)
                            || matches!(
                                facts.types.get(*own).map(|ty| &ty.kind),
                                Some(TsTypeKind::Undefined | TsTypeKind::Null)
                            )
                    })
            }
            _ => present(id),
        };
        answers
            .then(|| self.respell_and_lower(facts, id, start, end))
            .flatten()
    }

    /// Whether the checker types the expression at `start..end` as the
    /// source's `unknown` (a dynamic boundary, see [`Self::checker_call_type`]).
    pub(in crate::lowering) fn checker_types_as_unknown(&self, start: u32, end: u32) -> bool {
        self.ts_facts
            .and_then(|facts| {
                let id = facts.type_id_at(&self.path, start, end)?;
                facts
                    .types
                    .get(id)
                    .map(|ty| matches!(ty.kind, TsTypeKind::Unknown))
            })
            .unwrap_or(false)
    }

    /// Whether the checker types the expression at `start..end` as `any` or
    /// `unknown`: the source knows nothing of the value. `false` without facts.
    pub(in crate::lowering) fn checker_types_as_erased(&self, start: u32, end: u32) -> bool {
        self.ts_facts
            .and_then(|facts| facts.type_at(&self.path, start, end))
            .is_some_and(|ty| matches!(ty.kind, TsTypeKind::Any | TsTypeKind::Unknown))
    }

    /// The return type of the function the checker types the expression at
    /// `start..end` as (an unannotated arrow or function expression), lowered.
    ///
    /// A closure with no return annotation and no contextual return is lowered
    /// with the "no hint" sentinel, so its body has to infer the return, and an
    /// `async` body returning a local Smelt could not follow erased it
    /// (`async (acc: Record<string, number>, ..) => { ..; return acc; }`). The
    /// checker inferred that return; it is the closure's return type exactly
    /// as an annotation spelling it would be. Only a single, non-generic call
    /// signature whose return re-spells here is taken (a generic closure's
    /// return names its own parameters); the checker's `unknown`/`any` return,
    /// a return mentioning `never`, and one joining `null` with `undefined`
    /// (see [`checker_type_joins_null_and_undefined`]) are no answer.
    pub(in crate::lowering) fn checker_function_return_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        self.checker_return_spelled(start, end, false, |_, _| true)
    }

    /// The one return the checker gives the function at `start..end`, if it is
    /// `wanted`, its plain records spelled as type literals when `records` is
    /// set.
    fn checker_return_spelled(
        &mut self,
        start: u32,
        end: u32,
        records: bool,
        wanted: impl FnOnce(&TsTypeFacts, TsTypeId) -> bool,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = facts.type_id_at(&self.path, start, end)?;
        let Some(TsTypeKind::Object(object)) = facts.types.get(id).map(|ty| &ty.kind) else {
            return None;
        };
        let [signature] = object.call_signatures.as_slice() else {
            return None;
        };
        if !signature.type_parameters.is_empty() {
            return None;
        }
        let return_type = signature.return_type;
        if !wanted(facts, return_type)
            || checker_type_joins_null_and_undefined(facts, return_type, 0)
        {
            return None;
        }
        // `() => h()` answers what `h` does.
        if facts.reads_void_results()
            && matches!(facts.types.get(return_type)?.kind, TsTypeKind::Void)
        {
            return Some(self.erase(ErasureReason::SourceUnknown));
        }
        let records_before = self.ctx.krate.erasures.len();
        let lowered = self
            .respell_and_lower_spelling(facts, return_type, start, end, records)
            .filter(|ty| !self.type_mentions_never(*ty));
        if lowered.is_none() {
            self.ctx.krate.erasures.truncate(records_before);
        }
        lowered
    }

    /// [`Self::checker_function_return_type`] where it is a tuple: itself,
    /// awaited or in a container, or as one arm of a union. A record in it is
    /// spelled as its literal: the callback's own elements may have no other
    /// name for their type (`cells.map((c) => [c.id, c])` over object literals).
    pub(in crate::lowering) fn checker_function_tuple_return(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        self.checker_return_spelled(start, end, true, |facts, returned| {
            checker_type_holds_tuple(facts, returned, 0)
        })
    }

    /// Whether the checker types the function expression at `start..end` as
    /// a single call signature returning `any`.
    ///
    /// [`Self::checker_function_return_type`] declines `any`, so such a
    /// closure keeps an erased return. The return is not *missing*, though:
    /// TypeScript inferred `any` because the body returns a value the author
    /// typed `any` (`function (...args: any[]) { return func.apply(this,
    /// args); }`). The erasure sites use this to name the real reason,
    /// `explicit-any`, instead of `missing-annotation`. Both reasons are
    /// avoidable, so the reclassification moves a record between pools and
    /// never hides one.
    pub(in crate::lowering) fn checker_function_returns_any(&self, start: u32, end: u32) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let Some(id) = facts.type_id_at(&self.path, start, end) else {
            return false;
        };
        let Some(TsTypeKind::Object(object)) = facts.types.get(id).map(|ty| &ty.kind) else {
            return false;
        };
        let [signature] = object.call_signatures.as_slice() else {
            return false;
        };
        matches!(
            facts.types.get(signature.return_type).map(|ty| &ty.kind),
            Some(TsTypeKind::Any)
        )
    }

    /// Whether the checker types the binding at `start..end` `any` or
    /// `unknown`: the source makes its value dynamic, as opposed to a type
    /// Smelt's own inference could not see.
    pub(in crate::lowering) fn checker_binding_is_dynamic(&self, start: u32, end: u32) -> bool {
        self.ts_facts
            .and_then(|facts| {
                let id = facts.type_id_at(&self.path, start, end)?;
                facts.types.get(id)
            })
            .is_some_and(|ty| matches!(ty.kind, TsTypeKind::Any | TsTypeKind::Unknown))
    }

    /// The return the checker inferred for an unannotated function
    /// DECLARATION or METHOD, the counterpart of
    /// [`Self::checker_function_return_type`] for function expressions.
    ///
    /// `class Base { who() { return "base"; } }` declares no return, and
    /// lowering it at the erased `missing-annotation` type made every caller
    /// read `who()` through `SmeltUnknown`. TypeScript inferred the return
    /// from the body; that type is what an annotation spelling it would give,
    /// so it stands in for the annotation. The checker types the function
    /// node itself or its name (`name` is the declaration's identifier or
    /// the method's key), tried in that order.
    ///
    /// Generators keep their own carrier inference (`inferred_generator_type`)
    /// and get `None`, as does any answer `checker_function_return_type`
    /// declines: the checker's `any` (a recursive function is `any` until
    /// annotated, and `tsc` itself rejects that under `noImplicitAny`),
    /// `unknown`, a generic signature, or a type that does not re-spell here.
    /// A return naming a type parameter of the class or the function is taken
    /// like any other: each call substitutes it, as it does an annotated one.
    pub(in crate::lowering) fn checker_declaration_return_type(
        &mut self,
        function: &Function<'_>,
        name: Option<oxc::span::Span>,
    ) -> Option<TypeId> {
        if function.generator {
            return None;
        }
        let spans = [
            Some((function.span.start, function.span.end)),
            name.map(|span| (span.start, span.end)),
        ];
        spans
            .into_iter()
            .flatten()
            .find_map(|(start, end)| self.checker_function_return_type(start, end))
    }

    /// The return an unannotated class METHOD takes from the checker: the
    /// single inferred-return rule every method site asks (class methods,
    /// abstract and reassigned-method signatures, accessors).
    ///
    /// [`Self::checker_declaration_return_type`] for a method, getter
    /// included: what `class C { get n() { return 1; } }` reads is the type
    /// the checker gives the accessor's key (`number`), as it is for any
    /// property, while a method's key is typed as the method. A getter under a
    /// computed key takes the type of the one value it returns. A setter
    /// returns nothing and gets `None`.
    pub(in crate::lowering) fn checker_method_return_type(
        &mut self,
        method: &oxc::ast::ast::MethodDefinition<'_>,
    ) -> Option<TypeId> {
        use oxc::span::GetSpan;
        let key = method.key.span();
        match method.kind {
            oxc::ast::ast::MethodDefinitionKind::Set => None,
            oxc::ast::ast::MethodDefinitionKind::Get => {
                if method.value.generator || method.value.r#async {
                    return None;
                }
                let records_before = self.ctx.krate.erasures.len();
                // The checker types a computed key as the key's own value (the
                // symbol), so that getter is read where it answers.
                let typed = if method.computed {
                    sole_answer(&method.value).map(GetSpan::span)
                } else {
                    Some(key)
                };
                let lowered = typed
                    .and_then(|span| self.checker_binding_type(span.start, span.end))
                    .filter(|ty| !self.type_mentions_never(*ty));
                if lowered.is_none() {
                    self.ctx.krate.erasures.truncate(records_before);
                }
                lowered
            }
            // One rule, read three ways off the checker's inferred result: a
            // generator's `Generator<Y, R, N>` (`checker_method_generator_type`),
            // an iterator-protocol method's structural result read as the
            // `Iterator<T, R>`/`IteratorResult<T, R>` it implements
            // (`checker_method_protocol_type`), else the inferred return.
            oxc::ast::ast::MethodDefinitionKind::Method
            | oxc::ast::ast::MethodDefinitionKind::Constructor => {
                if method.value.generator {
                    return self.checker_method_generator_type(method);
                }
                self.checker_method_protocol_type(method)
                    .or_else(|| self.checker_declaration_return_type(&method.value, Some(key)))
            }
        }
    }

    /// Whether `ty` mentions a union anywhere (an optional is not one).
    fn type_mentions_union(&self, ty: TypeId) -> bool {
        match self.ctx.krate.types.get(ty) {
            Some(Type::Union(_)) => true,
            Some(other) => other
                .children()
                .any(|child| self.type_mentions_union(child)),
            None => false,
        }
    }

    /// Whether `ty` mentions `never` anywhere.
    ///
    /// A checker return such as `never[][]` (`flatMapDeep([], n => [[n]])`,
    /// where `n` is the element of an empty array) describes a branch no value
    /// reaches; as a closure's return it would ask the body to build a `never`.
    pub(in crate::lowering) fn type_mentions_never(&self, ty: TypeId) -> bool {
        self.ctx
            .krate
            .types
            .holds(ty, |kind| matches!(kind, Type::Never))
    }

    /// The type TypeScript inferred for an unannotated variable whose
    /// initializer is the object or array literal `init`, declared by the
    /// binding at `start..end`, lowered as if the source had written it as
    /// the annotation.
    ///
    /// Without an annotation the literal has no contextual type: a `Dict`
    /// needs one value type for every key, so `{ id: 1, enabled: false }`
    /// became `Dict<String, SmeltUnknown>` and every property read lost its
    /// type, and a list of such records lost its elements'. The checker types
    /// the binding `{ id: number; enabled: boolean }[]`; a hand port declares
    /// exactly that, and the re-spelled annotation lowers to the struct the
    /// same written annotation gives (`decls::anonymous_record`, named by
    /// structure). Only the binding's own declaration takes it: a literal in
    /// any other position flows into a slot whose type is the authority, and
    /// the checker's view of the bare expression may be narrower than it.
    ///
    /// Only a fully representable answer is taken: its lowering records no
    /// erasure (an `any` element, an open layout), and it holds no union
    /// (`[true, null, 1, 'a']` is a list of a union codegen would erase, where
    /// the mixed literal already erases once) and no `never`.
    ///
    /// And only when the binding's uses allow it: a literal whose key set or
    /// key order is observed, or that lands in a slot whose conversion would
    /// copy it, keeps the map lowering (`literal_record_uses`, which also
    /// leaves alone every literal that holds no object literal, a spread, or
    /// a value produced elsewhere). A literal that lands in slots of one
    /// record type declaring exactly its properties is declared at that type
    /// ([`Self::common_literal_target`]).
    ///
    /// Requirements: behavior — the program prints what Node prints, the
    /// literal being one object at every slot (identity, writes both ways,
    /// optional properties added and deleted, key order); type preservation
    /// — the binding's type is a concrete record (the slot's or its own),
    /// never an erased one.
    pub(in crate::lowering) fn checker_literal_binding_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        // The struct is taken only when every use of the binding keeps the
        // value typed (`literal_record_uses`): a literal whose identity, key
        // set or key order is observed, or that is passed, returned or stored
        // somewhere a struct would be copied into, stays the map it was.
        let decision = self.literal_record_uses.decision(start)?;
        let trace = std::env::var_os("SMELT_LITERAL_RECORD_TRACE").is_some();
        // Every declared slot the binding lands in is judged on the record
        // type it lowers to (`literal_slot_targets`); the binding takes its
        // own record, or the slot record that declares exactly its
        // properties (`common_literal_target`), and every other slot must
        // share with that type: the generated Rust then converts in place
        // (`smelt-codegen-rust/src/structural_views.rs`).
        // A part computed elsewhere (`n: from`) is a field only when the
        // checker's type for it is how it is held (`literal_record_uses`,
        // rule 1).
        let computed = self.literal_record_uses.computed_values(start).to_vec();
        let decision = match decision {
            LiteralDecision::Struct(_) if !self.checker_types_held(&computed) => {
                LiteralDecision::Map(Disqualifier::Shape)
            }
            other => other,
        };
        let decision = match decision {
            LiteralDecision::Struct(slots) => match self.literal_slot_targets(&slots, start, end) {
                Ok(targets) => {
                    let merged = self.checker_widening_members(&slots);
                    let own = if merged.is_empty() {
                        let own = self.checker_record_type(start, end);
                        own.and_then(|own| self.as_written_list(own, (start, end)))
                    } else {
                        let own = self.ts_facts?.type_id_at(&self.path, start, end)?;
                        self.merged_record_type((own, &merged), start, end)
                    };
                    let Some(own) = own else {
                        #[expect(
                            clippy::print_stderr,
                            reason = "SMELT_LITERAL_RECORD_TRACE is an opt-in developer trace"
                        )]
                        if trace {
                            eprintln!(
                                "literal-record {}:{start} struct checker=declined",
                                self.path
                            );
                        }
                        return None;
                    };
                    let mut chosen = self.common_literal_target(own, &targets, start, end);
                    // A literal whose values share one type lowers on its
                    // own to a dictionary, which no record slot can view.
                    // When its slots are record types it does not match
                    // exactly, it is built as its own record struct instead:
                    // every slot it shares with then holds a view of that one
                    // object (`smelt-codegen-rust/src/structural_views.rs`),
                    // where the dictionary was adopted by the first record
                    // and copied for the next.
                    //
                    // So is one a callee grows (`Object.assign(target, ..)`,
                    // `merge<T, S>(target: T, source: S): T & S`) with values
                    // of another type, which the dictionary's one value type
                    // cannot hold, where a record is an open object whose
                    // open shape holds them (`SmeltOpenShape::extras`).
                    if chosen == own
                        && matches!(self.ctx.krate.types.get(own), Some(Type::Dict(..)))
                        && (!targets.is_empty() || self.literal_slots_grown(&slots))
                        && let Some(record) = self.checker_own_record_type(start, end)
                    {
                        chosen = record;
                    }
                    // One whose values share a type and that is handed to a
                    // dictionary (`Record<K, V>`, `T extends Record<K, V>`)
                    // is declared at that dictionary, as one handed to a
                    // record is declared at the record; so is one a callee
                    // takes as an object of any keys and answers one of its
                    // type (`literal_answered_alone`). One a callee grows
                    // or widens with values of another type is the record
                    // that is typed for them, above.
                    if chosen == own
                        && merged.is_empty()
                        && !self.literal_slots_grown(&slots)
                        && targets.is_empty()
                        && (self.literal_fills_dictionary(&slots)
                            || self.literal_answered_alone(&slots))
                        && let Some(dictionary) = self.uniform_dictionary(own)
                    {
                        chosen = dictionary;
                    }
                    let unshared = targets.iter().find(|(target, _)| {
                        *target != chosen && !self.record_types_share(chosen, *target)
                    });
                    if let Some((_, disqualifier)) = unshared {
                        LiteralDecision::Map(*disqualifier)
                    } else {
                        #[expect(
                            clippy::print_stderr,
                            reason = "SMELT_LITERAL_RECORD_TRACE is an opt-in developer trace"
                        )]
                        if trace {
                            eprintln!(
                                "literal-record {}:{start} struct checker=taken{}",
                                self.path,
                                if chosen == own { "" } else { " slot-type" }
                            );
                        }
                        return Some(chosen);
                    }
                }
                Err((disqualifier, _declined)) => LiteralDecision::Map(disqualifier),
            },
            map @ LiteralDecision::Map(_) => map,
        };
        if decision == LiteralDecision::Map(Disqualifier::Keys) {
            self.kept_map_literal_record(start, end);
        }
        if let LiteralDecision::Map(disqualifier) = decision {
            #[expect(
                clippy::print_stderr,
                reason = "SMELT_LITERAL_RECORD_TRACE is an opt-in developer trace"
            )]
            if trace {
                // Measurement only: whether the checker's type would have been
                // taken, so each disqualifier's cost can be counted.
                // The trial may declare a record struct nothing uses, so a
                // traced build is for counting, not for shipping.
                let taken = self.checker_record_type(start, end).is_some();
                eprintln!(
                    "literal-record {}:{start} map {} checker={}",
                    self.path,
                    disqualifier.name(),
                    if taken { "taken" } else { "declined" },
                );
            }
        }
        None
    }

    /// The record of the plain-data literal spelled in place as the argument
    /// at `start..end`, when the parameter there is a type parameter `T` (or
    /// an array of one): the type `T` is inferred as.
    ///
    /// Such a literal states its own type, as an unannotated binding does
    /// ([`Self::checker_literal_binding_type`]), and the checker types the
    /// callbacks and results beside it with that record: `x` in
    /// `sumBy([{ a: 1 }], x => x.a)` is `{ a: number }`. Building the literal
    /// as a dictionary gave `T` two representations. A literal whose values
    /// share a type keeps the dictionary where `T` extends one.
    pub(in crate::lowering) fn inline_literal_record(&mut self, start: u32) -> Option<TypeId> {
        let inline = self.literal_record_uses.inline_argument(start)?.clone();
        let argument = inline.argument;
        if !self.checker_types_held(&inline.values) || self.has_unchecked_params(&argument) {
            return None;
        }
        let facts = self.ts_facts?;
        let callee = facts.type_id_at(
            self.slot_path(argument.file),
            argument.callee_start,
            argument.callee_end,
        )?;
        let signatures = callee_signatures(facts, callee, argument.construct, 0)?;
        let parameters = signatures
            .iter()
            .filter_map(|signature| {
                let slot = signature_parameter(facts, signature, argument.index)?;
                checker_slot_parameter(facts, slot, 0)
            })
            .collect::<Vec<_>>();
        if parameters.is_empty() {
            return None;
        }
        if let Some(bound) = self.literal_bound(&argument, &signatures) {
            return Some(bound);
        }
        if self.literal_value_stands_alone(&argument, &signatures) {
            return None;
        }
        // Another argument may have fixed `T` at a dictionary, which this
        // literal then is too.
        let fixed_at_dictionary = facts
            .instantiation(
                self.slot_path(argument.file),
                argument.call_start,
                argument.call_end,
            )
            .is_some_and(|call| {
                call.arguments.iter().any(|(name, ty)| {
                    parameters.contains(&name.as_str()) && checker_slot_is_dictionary(facts, *ty, 0)
                })
            });
        if fixed_at_dictionary {
            return None;
        }
        let record = self.checker_record_type(argument.value_start, argument.value_end)?;
        // `T extends readonly unknown[] | []` reads the array literal as a
        // tuple; an array literal of one record type is a list of it.
        let record = match self.ctx.krate.types.get(record) {
            Some(Type::Tuple(items)) => {
                let item = *items.first()?;
                if items.iter().any(|other| *other != item) {
                    return None;
                }
                self.ctx.krate.types.intern(Type::List(item))
            }
            _ => record,
        };
        if self.literal_fills_dictionary(&[SlotUse::Argument(argument)])
            && self.uniform_dictionary(record).is_some()
        {
            return None;
        }
        Some(record)
    }

    /// Whether the literal at `argument` holds a function whose parameters the
    /// source leaves unchecked (`super::unchecked_params`): the literal is
    /// reached only through `any`, and the checker's type for it promises
    /// parameter types no caller is held to.
    fn has_unchecked_params(&self, argument: &ArgumentUse) -> bool {
        let span = argument.value_start..argument.value_end;
        self.unchecked_params
            .iter()
            .any(|start| span.contains(start))
    }

    /// The declared object type the type parameter at `argument` extends, when
    /// the literal there spells exactly its properties: it is then a value of
    /// that type (`longest<L extends HasLen>({ len: 1 }, { len: 2 })`), which
    /// already names a struct, and needs none of its own. An array of such
    /// literals at an array of the parameter is a list of that type.
    fn literal_bound(
        &mut self,
        argument: &ArgumentUse,
        signatures: &[&TsSignature],
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let kind = |id: TsTypeId| facts.types.get(id).map(|ty| &ty.kind);
        let value = facts.type_id_at(
            self.slot_path(argument.file),
            argument.value_start,
            argument.value_end,
        )?;
        signatures.iter().find_map(|signature| {
            let mut lists = 0_usize;
            let mut slot = signature_parameter(facts, signature, argument.index);
            let mut literals = vec![value];
            while let Some(TsTypeKind::Array { element, .. }) = slot.and_then(kind) {
                slot = Some(*element);
                lists = lists.saturating_add(1);
                literals = literals
                    .into_iter()
                    .flat_map(|literal| match kind(literal) {
                        Some(TsTypeKind::Array { element: item, .. }) => vec![*item],
                        Some(TsTypeKind::Tuple { elements, .. }) => {
                            elements.iter().map(|item| item.ty).collect()
                        }
                        _ => Vec::new(),
                    })
                    .collect();
            }
            let Some(TsTypeKind::TypeParameter {
                constraint: Some(bound),
                ..
            }) = slot.and_then(kind)
            else {
                return None;
            };
            let bound = self.checker_type_spelled(*bound)?;
            if !matches!(self.ctx.krate.types.get(bound), Some(Type::Class { .. })) {
                return None;
            }
            let fields = self.contextual_record_literal_fields(bound)?;
            let spells_it = !literals.is_empty()
                && literals.into_iter().all(|literal| {
                    let Some(TsTypeKind::Object(literal)) = kind(literal) else {
                        return false;
                    };
                    fields.len() == literal.properties.len()
                        && fields.iter().all(|field| {
                            let name = source_spelling(&self.ctx.krate, field.name);
                            literal
                                .properties
                                .iter()
                                .any(|property| Some(property.name.as_str()) == name)
                        })
                });
            spells_it.then(|| {
                (0..lists).fold(bound, |item, _| {
                    self.ctx.krate.types.intern(Type::List(item))
                })
            })
        })
    }

    /// Whether the literal at `argument` is an object of one value type handed
    /// itself to a type parameter `T` that no function type of the signature
    /// names.
    ///
    /// Only code spelled beside the literal reads it by its properties: a
    /// callback the signature types with `T`. Where there is none, the callee
    /// treats the literal as an object of any keys (`pick`, `clone`, `blank`),
    /// and may answer one that lacks some, which a dictionary holds and a
    /// struct of required fields does not.
    ///
    /// An array of such objects at a `T[]` is of the same kind when the
    /// signature takes a `T` itself as well (`put<T>(items: T[], x: T)`): the
    /// call has one `T`, so its literals have one representation. An array
    /// handed whole to a `T` is not: `first<T extends readonly unknown[]>` is
    /// given the array, and answers its objects as they are.
    fn literal_value_stands_alone(
        &mut self,
        argument: &ArgumentUse,
        signatures: &[&TsSignature],
    ) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let Some(held) = self.checker_record_type(argument.value_start, argument.value_end) else {
            return false;
        };
        let item = match self.ctx.krate.types.get(held) {
            Some(Type::List(item)) => Some(*item),
            Some(Type::Tuple(items)) => items
                .split_first()
                .filter(|(first, rest)| rest.iter().all(|item| item == *first))
                .map(|(first, _)| *first),
            _ => None,
        };
        let record = item.unwrap_or(held);
        let one_value_type = self
            .contextual_record_literal_fields(record)
            .is_some_and(|fields| fields.is_empty())
            || self.uniform_dictionary(record).is_some();
        one_value_type
            && signatures.iter().all(|signature| {
                let kind_at = |index| {
                    signature_parameter(facts, signature, index)
                        .and_then(|slot| facts.types.get(slot))
                        .map(|ty| &ty.kind)
                };
                let name = match kind_at(argument.index) {
                    Some(TsTypeKind::TypeParameter { name, .. }) if item.is_none() => name,
                    Some(TsTypeKind::Array { element, .. }) => {
                        let Some(TsTypeKind::TypeParameter { name, .. }) =
                            facts.types.get(*element).map(|ty| &ty.kind)
                        else {
                            return false;
                        };
                        let taken_itself = (0..signature.parameters.len()).any(|index| {
                            matches!(
                                kind_at(index),
                                Some(TsTypeKind::TypeParameter { name: other, .. }) if other == name
                            )
                        });
                        if !taken_itself {
                            return false;
                        }
                        name
                    }
                    _ => return false,
                };
                let mut walked = HashSet::new();
                !signature
                    .parameters
                    .iter()
                    .any(|parameter| function_type_names(facts, parameter.ty, name, &mut walked))
            })
    }

    /// Whether some argument in `slots` hands the literal to a callee that
    /// takes it as an object of any keys
    /// ([`Self::literal_value_stands_alone`]) and answers a `T` as it does:
    /// `make<T>(value: T): T` may answer an object that lacks a property,
    /// where the `Omit<T, K>` of another callee is a record of its own.
    fn literal_answered_alone(&mut self, slots: &[SlotUse]) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        slots.iter().any(|slot| {
            let SlotUse::Argument(argument) = slot else {
                return false;
            };
            let callee = facts.type_id_at(
                self.slot_path(argument.file),
                argument.callee_start,
                argument.callee_end,
            );
            callee
                .and_then(|callee| callee_signatures(facts, callee, argument.construct, 0))
                .is_some_and(|signatures| {
                    signatures.iter().any(|signature| {
                        signature_parameter(facts, signature, argument.index)
                            .is_some_and(|slot| slot == signature.return_type)
                    }) && self.literal_value_stands_alone(argument, &signatures)
                })
        })
    }

    /// Whether some declared slot in `slots` is a dictionary parameter
    /// ([`checker_slot_is_dictionary`]).
    fn literal_fills_dictionary(&self, slots: &[SlotUse]) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        slots.iter().any(|slot| {
            let SlotUse::Argument(argument) = slot else {
                return false;
            };
            facts
                .type_id_at(
                    self.slot_path(argument.file),
                    argument.callee_start,
                    argument.callee_end,
                )
                .and_then(|callee| callee_signatures(facts, callee, argument.construct, 0))
                .is_some_and(|signatures| {
                    signatures.iter().any(|signature| {
                        signature_parameter(facts, signature, argument.index).is_some_and(
                            |parameter| checker_slot_is_dictionary(facts, parameter, 0),
                        )
                    })
                })
        })
    }

    /// The dictionary holding the properties of `record` when they are all
    /// required and share one type.
    pub(in crate::lowering) fn uniform_dictionary(&mut self, record: TypeId) -> Option<TypeId> {
        let fields = self.contextual_record_literal_fields(record)?;
        let value = fields.first()?.ty;
        if fields
            .iter()
            .any(|field| field.optional || field.ty != value)
        {
            return None;
        }
        let key = self.ctx.krate.types.intern(Type::String);
        Some(self.ctx.krate.types.intern(Type::Dict(key, value)))
    }

    /// The path of the module that spells a slot of `file`.
    fn slot_path(&self, file: SlotFile) -> &str {
        match file {
            SlotFile::Own => &self.path,
            // Numbered by the pass that wrote the slot, so always there.
            SlotFile::Module(index) => self.ctx.exported_literals.path(index).unwrap_or(&self.path),
        }
    }

    /// The record types of the declared slots a literal binding lands in
    /// (see [`SlotUse`]), each with the disqualifier that keeps the map when
    /// the binding's type does not share with it; none for a slot that holds
    /// a view of the record or that the record already shares with as the
    /// literal's own type (`checker_slot_fits`). `Err` names the
    /// disqualifier and the slot when a slot is neither, which keeps the map.
    ///
    /// # Why a slot of another record type no longer keeps the map
    ///
    /// A record converted to another plain object type it shares with is
    /// that object there (`smelt-codegen-rust/src/structural_views.rs`), and
    /// a literal whose slot record declares exactly its properties takes that
    /// type and is not converted at all (`common_literal_target`). The
    /// callee's write, a write through an annotated alias, through the array
    /// element or through the returned value all reach the binding, and its
    /// writes reach them.
    ///
    /// A class, a generic record or a callable shape is neither, and neither
    /// is a slot whose type the checker does not give: those keep the map,
    /// which the record built there adopts. An annotated alias, element or
    /// return slot that only holds a view of the record (`unknown`,
    /// `Record<string, unknown>[]`) keeps the map as it always did.
    fn literal_slot_targets(
        &mut self,
        slots: &[SlotUse],
        start: u32,
        end: u32,
    ) -> Result<Vec<(TypeId, Disqualifier)>, (Disqualifier, SlotUse)> {
        let Some(facts) = self.ts_facts else {
            return slots
                .first()
                .map_or_else(|| Ok(Vec::new()), |slot| Err((Disqualifier::Call, *slot)));
        };
        let mut targets = Vec::new();
        for slot in slots {
            let declined = |disqualifier| (disqualifier, *slot);
            match *slot {
                SlotUse::Argument(argument) => {
                    // A callee that returns its argument merged with more
                    // (`assign<T, U>(target: T, source: U): T & U`) writes
                    // the keys it adds into the caller's object. A record
                    // holds a new key in its open shape, whatever its value,
                    // and a declared key written at another type
                    // (`merge({ a: null }, { a: [1] })`) is typed for both
                    // (`merged_record_type`). Keys the checker does
                    // not list (an index signature, an unresolved type) keep
                    // the dictionary.
                    if self.checker_callee_extends_argument(&argument)
                        && self.checker_merged_keys(&argument) == MergedKeys::Unlisted
                    {
                        return Err(declined(Disqualifier::Keys));
                    }
                    if self.checker_argument_shares(&argument) {
                        continue;
                    }
                    let callee = facts
                        .type_id_at(
                            self.slot_path(argument.file),
                            argument.callee_start,
                            argument.callee_end,
                        )
                        .ok_or_else(|| declined(Disqualifier::Call))?;
                    let value = facts
                        .type_id_at(
                            self.slot_path(argument.file),
                            argument.value_start,
                            argument.value_end,
                        )
                        .ok_or_else(|| declined(Disqualifier::Call))?;
                    let signatures = callee_signatures(facts, callee, argument.construct, 0)
                        .ok_or_else(|| declined(Disqualifier::Call))?;
                    let span = (argument.value_start, argument.value_end);
                    for signature in signatures {
                        let Some(parameter) = signature_parameter(facts, signature, argument.index)
                        else {
                            continue;
                        };
                        if checker_slot_shares(facts, parameter, 0)
                            || self.checker_slot_is_iterator(facts, parameter, start, end)
                        {
                            continue;
                        }
                        // A plain record parameter is a slot the binding may
                        // take the type of; any other one (an optional
                        // record, an array of records) must hold the
                        // literal's own record as it is (`checker_slot_fits`).
                        match self.checker_linked_slot_type(facts, parameter, start, end) {
                            Some(LinkedSlot::Record(target)) => {
                                targets.push((target, Disqualifier::Call));
                            }
                            Some(LinkedSlot::View) => {}
                            None if self.checker_slot_fits(facts, value, parameter, span, 0) => {}
                            None => return Err(declined(Disqualifier::Call)),
                        }
                    }
                }
                SlotUse::Annotated {
                    file,
                    start: slot_start,
                    end: slot_end,
                    element,
                } => {
                    let disqualifier = if element {
                        Disqualifier::Escape
                    } else {
                        Disqualifier::Other
                    };
                    let mut ty = facts
                        .type_id_at(self.slot_path(file), slot_start, slot_end)
                        .ok_or_else(|| declined(disqualifier))?;
                    if element {
                        ty = match facts.types.get(ty).map(|found| &found.kind) {
                            Some(TsTypeKind::Array {
                                element: element_ty,
                                ..
                            }) => *element_ty,
                            _ => return Err(declined(disqualifier)),
                        };
                    }
                    if !element && self.checker_slot_is_iterator(facts, ty, start, end) {
                        continue;
                    }
                    match self.checker_linked_slot_type(facts, ty, start, end) {
                        Some(LinkedSlot::Record(target)) => targets.push((target, disqualifier)),
                        Some(LinkedSlot::View) | None => return Err(declined(disqualifier)),
                    }
                }
                SlotUse::Asserted {
                    file,
                    start: slot_start,
                    end: slot_end,
                } => {
                    let ty = facts
                        .type_id_at(self.slot_path(file), slot_start, slot_end)
                        .ok_or_else(|| declined(Disqualifier::Other))?;
                    if checker_slot_shares(facts, ty, 0) {
                        continue;
                    }
                    match self.checker_linked_slot_type(facts, ty, start, end) {
                        Some(LinkedSlot::Record(target)) => {
                            targets.push((target, Disqualifier::Other));
                        }
                        Some(LinkedSlot::View) => {}
                        None => return Err(declined(Disqualifier::Other)),
                    }
                }
                SlotUse::Returned {
                    file,
                    start: slot_start,
                    end: slot_end,
                } => {
                    let function = facts
                        .type_id_at(self.slot_path(file), slot_start, slot_end)
                        .ok_or_else(|| declined(Disqualifier::Escape))?;
                    let signatures = callee_signatures(facts, function, false, 0)
                        .filter(|signatures| !signatures.is_empty())
                        .ok_or_else(|| declined(Disqualifier::Escape))?;
                    for signature in signatures {
                        if self.checker_slot_is_iterator(facts, signature.return_type, start, end) {
                            continue;
                        }
                        match self.checker_linked_slot_type(
                            facts,
                            signature.return_type,
                            start,
                            end,
                        ) {
                            Some(LinkedSlot::Record(target)) => {
                                targets.push((target, Disqualifier::Escape));
                            }
                            Some(LinkedSlot::View) | None => {
                                return Err(declined(Disqualifier::Escape));
                            }
                        }
                    }
                }
            }
        }
        Ok(targets)
    }

    /// Whether a slot of checker type `id` is a synchronous iterator
    /// (`Iterator<T>`, `IterableIterator<T>`, lowered to the generator
    /// carrier): a record crosses it through the protocol adapter, which
    /// drives the record's own `next`/`return` and keeps the record as the
    /// carrier's identity (`stmt::iterator_protocol`), so the slot shares the
    /// object. A record the adapter cannot drive is refused there.
    fn checker_slot_is_iterator(
        &mut self,
        facts: &TsTypeFacts,
        id: TsTypeId,
        start: u32,
        end: u32,
    ) -> bool {
        if !matches!(
            facts.types.get(id).map(|ty| &ty.kind),
            Some(TsTypeKind::Named { call_signatures, .. }) if call_signatures.is_empty()
        ) {
            return false;
        }
        // The lib leaves `TReturn`/`TNext` at `any`, which the spelling
        // carries; the slot is judged on its yield type, as the annotation
        // path lowers it.
        let records_before = self.ctx.krate.erasures.len();
        let lowered = self.respell_and_lower_spelling(facts, id, start, end, false);
        self.ctx.krate.erasures.truncate(records_before);
        lowered.is_some_and(|ty| {
            matches!(
                self.ctx.krate.types.get(ty).cloned(),
                Some(Type::Generator { is_async: false, yield_ty, .. })
                    if !self.type_mentions_unknown(yield_ty)
            )
        })
    }

    /// How a value crosses into a slot of checker type `id`, judged on the
    /// type that slot lowers to (spelled in the scope of the binding at
    /// `start..end`): a plain record type (whether the binding's type
    /// shares with it is decided by the caller), a dictionary (a record
    /// crosses it as a live typed view), or `None` for anything else.
    fn checker_linked_slot_type(
        &mut self,
        facts: &TsTypeFacts,
        id: TsTypeId,
        start: u32,
        end: u32,
    ) -> Option<LinkedSlot> {
        let plain = match &facts.types.get(id)?.kind {
            TsTypeKind::Named {
                type_arguments,
                call_signatures,
                ..
            } => type_arguments.is_empty() && call_signatures.is_empty(),
            TsTypeKind::Object(object) => {
                !object.properties.is_empty()
                    && object.call_signatures.is_empty()
                    && object.construct_signatures.is_empty()
                    && object.index_signatures.is_empty()
            }
            _ => false,
        };
        if !plain {
            return None;
        }
        let records_before = self.ctx.krate.erasures.len();
        let lowered = self.respell_and_lower_spelling(facts, id, start, end, false);
        if self.ctx.krate.erasures.len() != records_before {
            self.ctx.krate.erasures.truncate(records_before);
            return None;
        }
        let lowered = lowered?;
        match self.ctx.krate.types.get(lowered) {
            Some(Type::Dict(_, _)) => Some(LinkedSlot::View),
            Some(Type::Class { name, args }) if args.is_empty() => {
                let record = *name;
                let accessors = self
                    .ctx
                    .krate
                    .accessor_fields
                    .iter()
                    .any(|(owner, _)| *owner == record);
                (!accessors && self.contextual_record_literal_fields(lowered).is_some())
                    .then_some(LinkedSlot::Record(lowered))
            }
            _ => None,
        }
    }

    /// The type a literal binding whose own record is `own` is declared at:
    /// the first record type among the declared slots it lands in that
    /// declares exactly the literal's properties, in the literal's order and
    /// at the same types; else `own`. Every other slot's record is linked to
    /// it where the value is converted.
    ///
    /// A hand port declares `const flags: Flags = { touched: false }` when
    /// every use of `flags` is a `Flags`: the value is then a `Flags` from the
    /// literal on, and no conversion (and no link) happens anywhere. Same
    /// order, because a record's own-key order is its declaration's, and the
    /// literal's is the object's (`Object.keys`, `JSON.stringify`).
    ///
    /// A literal whose values all have one type lowers, on its own, to a
    /// dictionary of that type (`{ touched: false }` is
    /// `SmeltRecord<JsString, bool>`): there the properties are the checker's
    /// for the binding at `start..end`, each at the dictionary's value type.
    fn common_literal_target(
        &self,
        own: TypeId,
        targets: &[(TypeId, Disqualifier)],
        start: u32,
        end: u32,
    ) -> TypeId {
        if targets.iter().any(|(target, _)| *target == own) {
            return own;
        }
        targets
            .iter()
            .map(|(target, _)| *target)
            .find(|target| self.literal_matches_record(own, *target, start, end))
            .unwrap_or(own)
    }

    /// Whether the record type `target` declares exactly the properties of a
    /// literal binding whose own lowering is `own` (see
    /// [`Self::common_literal_target`]), the checker's type of the binding at
    /// `start..end` naming them.
    fn literal_matches_record(&self, own: TypeId, target: TypeId, start: u32, end: u32) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        facts
            .type_id_at(&self.path, start, end)
            .is_some_and(|checker| self.literal_part_matches(facts, checker, own, target, 0))
    }

    /// Whether a part of a literal, of checker type `checker` and lowered on
    /// its own to `own`, can be built as the record type `target` instead:
    /// `target` declares the literal's properties first, in the literal's
    /// order and each at the type the literal's value has (or, for a nested
    /// object literal, at a record it matches the same way), and after them
    /// only optional properties, which are absent until written (and then
    /// enumerate after the literal's, as they would on the object).
    ///
    /// The literal's property types come from `own`: its fields when it
    /// lowered to a record, its value type when it lowered to a dictionary
    /// (a literal whose values share one type).
    fn literal_part_matches(
        &self,
        facts: &TsTypeFacts,
        checker: TsTypeId,
        own: TypeId,
        target: TypeId,
        depth: usize,
    ) -> bool {
        if own == target {
            return true;
        }
        if depth > MAX_DEPTH {
            return false;
        }
        let Some(TsTypeKind::Object(object)) = facts.types.get(checker).map(|ty| &ty.kind) else {
            return false;
        };
        let Some(target_fields) = self.contextual_record_literal_fields(target) else {
            return false;
        };
        let own_fields = self.contextual_record_literal_fields(own);
        let own_value = match self.ctx.krate.types.get(own) {
            Some(Type::Dict(_, value)) => Some(*value),
            _ => None,
        };
        if own_fields.is_none() && own_value.is_none() {
            return false;
        }
        let properties = &object.properties;
        if !target_fields
            .get(properties.len()..)
            .is_some_and(|rest| rest.iter().all(|field| field.optional))
        {
            return false;
        }
        properties
            .iter()
            .zip(&target_fields)
            .all(|(property, field)| {
                if property.can_be_absent()
                    || field.optional
                    || self.ctx.krate.symbols.source(field.name) != Some(property.name.as_str())
                {
                    return false;
                }
                let part = match (&own_fields, own_value) {
                    (Some(fields), _) => fields
                        .iter()
                        .find(|candidate| {
                            self.ctx.krate.symbols.source(candidate.name)
                                == Some(property.name.as_str())
                        })
                        .map(|candidate| candidate.ty),
                    (None, value) => value,
                };
                part.is_some_and(|part| {
                    part == field.ty
                        || self.literal_part_matches(facts, property.ty, part, field.ty, depth + 1)
                })
            })
    }

    /// Whether some parameter of the signatures the checker gives `call`'s
    /// callee names a type parameter, by its source name: `None` without
    /// facts or a signature to read. A parameter whose type the facts do not
    /// spell out (deferred, truncated) is taken to name every one.
    pub(in crate::lowering) fn checker_callee_parameters_name(
        &self,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> Option<impl Fn(&str) -> bool + use<>> {
        use oxc::span::GetSpan as _;
        let facts = self.ts_facts?;
        let callee = call.callee.span();
        let callee = facts.type_id_at(&self.path, callee.start, callee.end)?;
        let signatures = callee_signatures(facts, callee, false, 0)?;
        let mut names = TypeParameterNames::default();
        for signature in signatures {
            for parameter in &signature.parameters {
                collect_type_parameter_names(facts, parameter.ty, &mut names, 0);
            }
        }
        Some(move |name: &str| names.opaque || names.found.contains(name))
    }

    /// Whether `call` only claims what a type parameter of its callee is, by its source
    /// name: `None` without facts or a signature to read. Nothing the call is given says
    /// it: no parameter of the callee names it, and none of a function it answers
    /// (`<T>() => (value: T) => T[]`). The callee answers some value all the same:
    /// `emptyOf<T>(): T[]` that returns `[]` answers none.
    pub(in crate::lowering) fn checker_callee_claims(
        &self,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> Option<impl Fn(&str) -> bool + use<>> {
        use oxc::span::GetSpan as _;
        let names = self.checker_callee_parameters_name(call)?;
        let facts = self.ts_facts?;
        let callee = call.callee.span();
        let callee = facts.type_id_at(&self.path, callee.start, callee.end)?;
        let mut taken = TypeParameterNames::default();
        for signature in callee_signatures(facts, callee, false, 0)? {
            let answered = callee_signatures(facts, signature.return_type, false, 0);
            for parameter in answered.iter().flatten().flat_map(|own| &own.parameters) {
                collect_type_parameter_names(facts, parameter.ty, &mut taken, 0);
            }
        }
        let answers_nothing = facts
            .instantiation(&self.path, call.span.start, call.span.end)
            .is_some_and(|instance| instance.answers_nothing);
        Some(move |name: &str| !answers_nothing && !names(name) && !taken.found.contains(name))
    }

    /// Whether the checker leaves part of the type written at `start..end` open
    /// until its type parameters are known.
    pub(in crate::lowering) fn type_node_is_deferred(&self, start: u32, end: u32) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let Some(id) = facts.type_node_id_at(&self.path, start, end) else {
            return false;
        };
        let mut names = TypeParameterNames::default();
        collect_type_parameter_names(facts, id, &mut names, 0);
        names.opaque
    }

    /// The type parameters the return types of `call`'s callee name, by their
    /// source names: `None` without facts or a signature to read.
    fn checker_callee_return_names(
        &self,
        call: &oxc::ast::ast::CallExpression<'_>,
    ) -> Option<TypeParameterNames> {
        use oxc::span::GetSpan as _;
        let facts = self.ts_facts?;
        let callee = call.callee.span();
        let callee = facts.type_id_at(&self.path, callee.start, callee.end)?;
        let mut names = TypeParameterNames::default();
        for signature in callee_signatures(facts, callee, false, 0)? {
            collect_type_parameter_names(facts, signature.return_type, &mut names, 0);
        }
        Some(names)
    }

    /// The property names `call`'s own arguments left to run time, of those the
    /// checker inferred a type parameter of the callee's result as.
    ///
    /// `pick<T, K extends keyof T>(obj: T, keys: K[]): Pick<T, K>` handed
    /// `keys: ("a" | "b")[]` is typed `Pick<T, "a" | "b">`, but the array says
    /// which of the two the object holds, and `["c"] as any` says neither.
    /// Only a list the source fixes (`named`: an array literal of names, a
    /// tuple of them, one literal name) settles `K`.
    pub(in crate::lowering) fn keys_left_to_run_time(
        &self,
        call: &oxc::ast::ast::CallExpression<'_>,
        named: &[Vec<String>],
    ) -> Vec<String> {
        let open = || {
            let facts = self.ts_facts?;
            let instance = facts.instantiation(&self.path, call.span.start, call.span.end)?;
            let left = instance
                .arguments
                .iter()
                .filter_map(|(name, ty)| {
                    let mut keys = Vec::new();
                    self.collect_literal_keys(*ty, &mut keys)
                        .then_some((name, keys))
                })
                .filter(|(_, keys)| {
                    !keys.is_empty()
                        && !named.iter().any(|list| {
                            list.iter().all(|key| keys.contains(key))
                                && keys.iter().all(|key| list.contains(key))
                        })
                })
                .collect::<Vec<_>>();
            if left.is_empty() {
                return None;
            }
            let returned = self.checker_callee_return_names(call)?;
            let keys = left
                .into_iter()
                .filter(|(name, _)| returned.opaque || returned.found.contains(*name))
                .flat_map(|(_, keys)| keys)
                .collect();
            Some(keys)
        };
        open().unwrap_or_default()
    }

    /// Whether each property of `result`, the checker's type of `call`, is one
    /// of an object the call was given: `pick(obj, keys)` answers a part of
    /// `obj`. The keys of `groupBy(items, keyOf)` are the callee's own, and its
    /// result is a dictionary in the source too.
    ///
    /// The object counts only where the callee's return type names the type
    /// parameter it was given for. `mapValues<T, K extends keyof T, V>(obj: T,
    /// f: (value: T[K]) => V): Record<K, V>` answers new values under the same
    /// keys, also where `V` happens to be the type `obj` holds.
    pub(in crate::lowering) fn call_keeps_properties_given(
        &self,
        call: &oxc::ast::ast::CallExpression<'_>,
        result: TsTypeId,
    ) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let object = |id: TsTypeId| match facts.types.get(id).map(|ty| &ty.kind) {
            Some(TsTypeKind::Object(object)) => Some(object),
            _ => None,
        };
        let (Some(result), Some(instance)) = (
            object(result),
            facts.instantiation(&self.path, call.span.start, call.span.end),
        ) else {
            return false;
        };
        let answered = self.checker_callee_return_names(call);
        instance
            .arguments
            .iter()
            .filter(|(name, _)| {
                answered
                    .as_ref()
                    .is_some_and(|names| names.opaque || names.found.contains(name))
            })
            .filter_map(|(_, given)| object(*given))
            .any(|given| {
                result.properties.iter().all(|kept| {
                    let named = given.properties.iter().find(|own| own.name == kept.name);
                    named.map_or_else(
                        || {
                            given
                                .index_signatures
                                .iter()
                                .any(|signature| signature.value == kept.ty)
                        },
                        |own| own.ty == kept.ty,
                    )
                })
            })
    }

    /// Whether a callee adds keys of another value type to the literal at
    /// one of `slots`, which its dictionary's one value type cannot hold:
    /// [`Self::checker_merged_keys`] answers [`MergedKeys::AddOther`]
    /// (`Object.assign(counts, { label: "two" })` onto `{ k: 1 }`).
    fn literal_slots_grown(&self, slots: &[SlotUse]) -> bool {
        slots.iter().any(|slot| {
            matches!(slot, SlotUse::Argument(argument)
                if self.checker_callee_extends_argument(argument)
                    && self.checker_merged_keys(argument) == MergedKeys::AddOther)
        })
    }

    /// The checker types at the call at `argument` (whose callee returns
    /// that argument intersected with more,
    /// [`Self::checker_callee_extends_argument`]): the argument's own type
    /// and the other members of the intersection the checker types the
    /// call (`T & S` instantiated: `merge(target, source)` writes `source`'s
    /// keys into `target`). `None` when the checker types neither.
    fn checker_merged_members(&self, argument: &ArgumentUse) -> Option<(TsTypeId, Vec<TsTypeId>)> {
        let facts = self.ts_facts?;
        let call = facts.type_id_at(
            self.slot_path(argument.file),
            argument.call_start,
            argument.call_end,
        )?;
        let own = facts.type_id_at(
            self.slot_path(argument.file),
            argument.value_start,
            argument.value_end,
        )?;
        let members = match facts.types.get(call).map(|ty| &ty.kind) {
            Some(TsTypeKind::Intersection(members)) => members.clone(),
            _ => vec![call],
        };
        Some((
            own,
            members
                .into_iter()
                .filter(|member| *member != own)
                .collect(),
        ))
    }

    /// What the call at `argument` may write into it: the properties of
    /// each merged member ([`Self::checker_merged_members`]) compared with
    /// the argument's own properties by checker type.
    fn checker_merged_keys(&self, argument: &ArgumentUse) -> MergedKeys {
        let (Some(facts), Some((own, members))) =
            (self.ts_facts, self.checker_merged_members(argument))
        else {
            return MergedKeys::Unlisted;
        };
        let Some(TsTypeKind::Object(own_object)) = facts.types.get(own).map(|ty| &ty.kind) else {
            return MergedKeys::Unlisted;
        };
        let mut merged = MergedKeys::Fit;
        for member in members {
            let Some(TsTypeKind::Object(object)) = facts.types.get(member).map(|ty| &ty.kind)
            else {
                return MergedKeys::Unlisted;
            };
            if !object.index_signatures.is_empty() {
                return MergedKeys::Unlisted;
            }
            for property in &object.properties {
                let written = match own_object
                    .properties
                    .iter()
                    .find(|declared| declared.name == property.name)
                {
                    Some(declared) if declared.ty != property.ty => MergedKeys::Widen,
                    Some(_) => MergedKeys::Fit,
                    None if own_object
                        .properties
                        .iter()
                        .all(|declared| declared.ty != property.ty) =>
                    {
                        MergedKeys::AddOther
                    }
                    None => MergedKeys::Fit,
                };
                merged = merged.max(written);
            }
        }
        merged
    }

    /// The intersection members the callee merges into the literal, for
    /// every argument slot whose merged members write declared keys of other
    /// types into it ([`MergedKeys::Widen`]); empty when no slot widens.
    fn checker_widening_members(&self, slots: &[SlotUse]) -> Vec<TsTypeId> {
        let mut merged = Vec::new();
        for slot in slots {
            if let SlotUse::Argument(argument) = slot
                && self.checker_callee_extends_argument(argument)
                && self.checker_merged_keys(argument) == MergedKeys::Widen
                && let Some((_, members)) = self.checker_merged_members(argument)
            {
                merged.extend(members);
            }
        }
        merged
    }

    /// The record type `own` of the literal binding at `start..end` that callees
    /// merging it write declared keys of other types into
    /// ([`MergedKeys::Widen`] at one of `slots`): the literal's own
    /// properties, each typed as what it is declared with and what every
    /// merged member writes to it together (`{ a: null }` merged with
    /// `{ a: number[] }` is `{ a: null | number[] }`), a plain object
    /// property merged with plain objects being such a record in turn
    /// (`merge` merges into the nested object). Keys only the merged members
    /// declare are none of its fields: the record's open shape holds them
    /// (`SmeltOpenShape::extras`). Lowered as the literal's own record struct,
    /// whatever its field types share. `None` when that record cannot be
    /// spelled or lowered typed (a field that would be erased, or a union of object
    /// types no value tells apart), where the literal keeps its dictionary.
    fn merged_record_type(
        &mut self,
        (own, merged): (TsTypeId, &[TsTypeId]),
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let Some(TsTypeKind::Object(own_object)) = facts.types.get(own).map(|ty| &ty.kind) else {
            return None;
        };
        let objects = merged
            .iter()
            .map(|member| match facts.types.get(*member).map(|ty| &ty.kind) {
                Some(TsTypeKind::Object(object)) => Some(object),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let records_before = self.ctx.krate.erasures.len();
        let previous_empty = std::mem::replace(
            &mut self.empty_literal_lowering,
            super::EmptyLiteralLowering::NoFieldRecord,
        );
        let lowered = self.lower_spelled(facts, (start, end), true, |respeller| {
            respeller.merged_record(own_object, &objects, 0)
        });
        self.empty_literal_lowering = previous_empty;
        let lowered = lowered.filter(|ty| {
            self.ctx.krate.erasures.len() == records_before
                && !self.type_mentions_never(*ty)
                && !self.type_mentions_union(*ty)
                && matches!(self.ctx.krate.types.get(*ty), Some(Type::Class { .. }))
        });
        if lowered.is_none() {
            self.ctx.krate.erasures.truncate(records_before);
        }
        lowered
    }

    /// Whether some signature of the callee at `argument` returns that
    /// argument's own type intersected with another
    /// ([`signature_extends_parameter`]).
    fn checker_callee_extends_argument(&self, argument: &ArgumentUse) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let Some(callee) = facts.type_id_at(
            self.slot_path(argument.file),
            argument.callee_start,
            argument.callee_end,
        ) else {
            return false;
        };
        callee_signatures(facts, callee, argument.construct, 0).is_some_and(|signatures| {
            signatures.iter().any(|signature| {
                signature_parameter(facts, signature, argument.index).is_some_and(|parameter| {
                    signature_extends_parameter(facts, signature, parameter)
                })
            })
        })
    }

    /// Whether the callee of `argument` shares the caller's object at that
    /// argument position: every signature the checker resolved for it takes,
    /// there, a slot a record crosses into without being converted to
    /// another record (see [`checker_slot_shares`]).
    ///
    /// # Why this is a general rule and not a list of callees
    ///
    /// A record that crosses into `unknown`, `any`, a type parameter or
    /// `Record<K, V>` is seen there through a live view of itself
    /// (`smelt-codegen-rust/src/emitter/live_view.rs`): whatever the callee
    /// does (write, add or delete a property, keep the value, compare it,
    /// return it) happens to the caller's object, as in JavaScript. So no
    /// callee has to be known by name: `console.log`, `JSON.stringify`,
    /// `Object.keys` and the test framework's matchers pass because their
    /// parameters are `any` or generic, like any user function's.
    ///
    /// A parameter of a DIFFERENT record type (an interface, a named or
    /// inline object type with properties) is answered `false` here and
    /// judged by [`Self::literal_slot_targets`]. `false` too when the checker has no
    /// type for the callee.
    fn checker_argument_shares(&self, argument: &ArgumentUse) -> bool {
        let Some(facts) = self.ts_facts else {
            return false;
        };
        let Some(callee) = facts.type_id_at(
            self.slot_path(argument.file),
            argument.callee_start,
            argument.callee_end,
        ) else {
            return false;
        };
        callee_signatures(facts, callee, argument.construct, 0).is_some_and(|signatures| {
            signatures.iter().all(|signature| {
                // An argument past the declared parameters is evaluated
                // and dropped.
                signature_parameter(facts, signature, argument.index)
                    .is_none_or(|parameter| checker_slot_shares(facts, parameter, 0))
            })
        })
    }

    /// Whether a value the checker types `value`, handed to a slot it types
    /// `slot` (spelled at `span`), is the caller's object there: the slot
    /// holds a view of it, or lowers to the value's own record type or one
    /// it shares with ([`Self::record_types_share`]), or holds one where the
    /// value holds the other (array elements, tuple members,
    /// `T | null | undefined`).
    ///
    /// # Why the lowered types decide
    ///
    /// Whether two record types share is a fact about the two structs the
    /// generated Rust declares, and a conversion the backend does not make in
    /// place is a copy. So the question is asked of the types as LOWERED, by
    /// the predicate the backend plans its views with
    /// (`smelt-codegen-rust/src/structural_views.rs`, `shares`), not of the
    /// checker's: both types are lowered through the same annotation path
    /// ([`Self::respell_and_lower_spelling`]) and compared field by field.
    /// A pair this cannot prove keeps the map.
    fn checker_slot_fits(
        &mut self,
        facts: &TsTypeFacts,
        value: TsTypeId,
        slot: TsTypeId,
        span: (u32, u32),
        depth: usize,
    ) -> bool {
        if depth > 8 {
            return false;
        }
        if checker_slot_shares(facts, slot, depth) {
            return true;
        }
        let (Some(value_ty), Some(slot_ty)) = (facts.types.get(value), facts.types.get(slot))
        else {
            return false;
        };
        match (&value_ty.kind, &slot_ty.kind) {
            // `T | null | undefined`: the one member a record is assigned to.
            (_, TsTypeKind::Union { members, .. }) => {
                let mut holders = members
                    .iter()
                    .filter(|member| !checker_slot_shares(facts, **member, depth + 1));
                match (holders.next(), holders.next()) {
                    (Some(holder), None) => {
                        self.checker_slot_fits(facts, value, *holder, span, depth + 1)
                    }
                    _ => false,
                }
            }
            (TsTypeKind::Array { element: from, .. }, TsTypeKind::Array { element: to, .. }) => {
                self.checker_slot_fits(facts, *from, *to, span, depth + 1)
            }
            (TsTypeKind::Tuple { elements: from, .. }, TsTypeKind::Tuple { elements: to, .. }) => {
                from.len() == to.len()
                    && from.iter().zip(to).all(|(from_element, to_element)| {
                        self.checker_slot_fits(
                            facts,
                            from_element.ty,
                            to_element.ty,
                            span,
                            depth + 1,
                        )
                    })
            }
            (
                TsTypeKind::Object(_) | TsTypeKind::Named { .. },
                TsTypeKind::Object(_) | TsTypeKind::Named { .. },
            ) => {
                // A trial lowering must leave no erasure record behind.
                let records_before = self.ctx.krate.erasures.len();
                let lowered = self
                    .respell_and_lower_spelling(facts, value, span.0, span.1, true)
                    .zip(self.respell_and_lower_spelling(facts, slot, span.0, span.1, true))
                    .filter(|_| self.ctx.krate.erasures.len() == records_before);
                self.ctx.krate.erasures.truncate(records_before);
                // One lowered type on both sides is no conversion at all (two
                // spellings of `{ id: string }` are one typed dictionary, two
                // of a mixed record one struct): the slot holds the handle.
                lowered.is_some_and(|(from, to)| from == to || self.record_types_share(from, to))
            }
            _ => false,
        }
    }

    /// The object shape named `name`, when a view can stand for or over it:
    /// a non-generic interface or object type literal that extends nothing,
    /// declares no method, call signature, accessor or index signature, and
    /// is not also a class.
    ///
    /// At least as strict as the backend's `structural_views::is_viewable_shape`
    /// (which reads the MIR, where heritage and methods are already folded
    /// into the fields): a shape this refuses keeps the map.
    fn viewable_shape(&self, name: smelt_hir::Symbol) -> Option<&smelt_hir::Interface> {
        let krate = &self.ctx.krate;
        if self.ctx.latest_class(name).is_some() {
            return None;
        }
        let shape = self.ctx.latest_interface(name)?;
        let spelled = |symbol: smelt_hir::Symbol| {
            krate
                .names
                .get(symbol)
                .or_else(|| krate.symbols.source(symbol))
        };
        (shape.type_params.is_empty()
            && shape.extends.is_empty()
            && shape.methods.is_empty()
            && !krate
                .accessor_fields
                .iter()
                .any(|(owner, _)| *owner == name)
            && shape.fields.iter().all(|field| {
                !matches!(
                    spelled(field.name),
                    Some(
                        smelt_stdlib::runtime_symbols::markers::SMELT_CALL
                            | smelt_hir::CLASS_INDEX_STORE_FIELD
                    )
                )
            }))
        .then_some(shape)
    }

    /// Whether a value of the lowered record type `value` is the same object
    /// in a slot of the lowered record type `slot`: they are one type, or two
    /// object shapes ([`Self::viewable_shape`]) and every property `slot`
    /// declares is declared by `value` at the same type.
    ///
    /// Behavior: holds exactly for the pairs the generated Rust converts in
    /// place (`smelt-codegen-rust/src/structural_views.rs`), so admitting the
    /// argument cannot introduce a copy. Type preservation: nothing is
    /// lowered differently by asking.
    fn record_types_share(&self, value: TypeId, slot: TypeId) -> bool {
        let types = &self.ctx.krate.types;
        let (
            Some(Type::Class {
                name: from,
                args: from_args,
            }),
            Some(Type::Class {
                name: to,
                args: to_args,
            }),
        ) = (types.get(value), types.get(slot))
        else {
            return false;
        };
        if !from_args.is_empty() || !to_args.is_empty() {
            return false;
        }
        if from == to {
            return true;
        }
        let (Some(from_shape), Some(to_shape)) =
            (self.viewable_shape(*from), self.viewable_shape(*to))
        else {
            return false;
        };
        !to_shape.fields.is_empty()
            && to_shape.fields.iter().all(|wanted| {
                from_shape
                    .fields
                    .iter()
                    .any(|held| held.name == wanted.name && held.ty == wanted.ty)
            })
    }

    /// Route the record-slot uses of a literal binding that keeps its
    /// dictionary for a key-set use (`for..in`, `in`, `delete`) through the
    /// binding's own record type (`literal_adoptions`).
    ///
    /// The dictionary converted to a record type is adopted by the record it
    /// builds, and stays that record's live view
    /// (`SmeltRecord::smelt_adopt_typed`): one object for one record type. A
    /// second record type was a copy, because the dictionary already belonged
    /// to the first. Converted first to its OWN record (the checker's type of
    /// the literal, which declares every property it holds), the dictionary
    /// is adopted once, by that record, and each record slot it lands in
    /// shares with that record and holds a view of it
    /// (`smelt-codegen-rust/src/structural_views.rs`). Done only when every
    /// record slot shares with the literal's record; otherwise the uses are
    /// left as they were.
    fn kept_map_literal_record(&mut self, start: u32, end: u32) {
        let slots = self.literal_record_uses.kept_map_slots(start).to_vec();
        if slots.is_empty() {
            return;
        }
        let mut record_slots = Vec::new();
        for (slot, value) in &slots {
            match self.literal_slot_targets(std::slice::from_ref(slot), start, end) {
                Ok(targets) if !targets.is_empty() => record_slots.push((*value, targets)),
                Ok(_) => {}
                Err(_) => return,
            }
        }
        if record_slots.is_empty() {
            return;
        }
        let Some(record) = self.checker_own_record_type(start, end) else {
            return;
        };
        let shares = record_slots.iter().all(|(_, targets)| {
            targets
                .iter()
                .all(|(target, _)| *target == record || self.record_types_share(record, *target))
        });
        if shares {
            for (value, _) in record_slots {
                self.literal_adoptions.insert(value, record);
            }
        }
    }

    /// Whether each expression in `spans` is held as the checker types it: a
    /// primitive ([`checker_type_is_primitive`]), or an instance of a class
    /// the program declares, which is one struct wherever it is. `false`
    /// without checker facts.
    fn checker_types_held(&mut self, spans: &[(u32, u32)]) -> bool {
        spans.iter().all(|&(start, end)| {
            let Some(facts) = self.ts_facts else {
                return false;
            };
            let Some(id) = facts.type_id_at(&self.path, start, end) else {
                return false;
            };
            checker_type_is_primitive(facts, id, 0) || self.checker_type_is_own_class(facts, id)
        })
    }

    /// Whether the checker type `id` is a class the program declares.
    fn checker_type_is_own_class(&mut self, facts: &TsTypeFacts, id: TsTypeId) -> bool {
        let Some(TsTypeKind::Named { symbol, .. }) = facts.types.get(id).map(|ty| &ty.kind) else {
            return false;
        };
        let is_declared = symbol
            .declaration
            .as_ref()
            .is_some_and(|declaration| !is_lib_file(&declaration.file));
        is_declared
            && self.checker_type_spelled(id).is_some_and(|ty| {
                matches!(self.ctx.krate.types.get(ty), Some(Type::Class { name, .. })
                    if self.class_by_symbol(*name).is_some())
            })
    }

    /// [`Self::checker_record_type`] when it is a record struct; `None` when
    /// the checker's type lowers to something else.
    pub(in crate::lowering) fn checker_own_record_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        self.checker_record_type(start, end)
            .filter(|ty| matches!(self.ctx.krate.types.get(*ty), Some(Type::Class { .. })))
    }

    /// `literal`, the checker's type of the literal bound at `start..end`: an array under
    /// `as const` is a tuple to it, and here a list where its positions have one type, or are
    /// records of the same properties. `None` where they have several.
    fn as_written_list(&mut self, literal: TypeId, (start, end): (u32, u32)) -> Option<TypeId> {
        let Some(Type::Tuple(items)) = self.ctx.krate.types.get(literal) else {
            return Some(literal);
        };
        let (first, rest) = items.split_first()?;
        let item = if rest.iter().all(|other| other == first) {
            *first
        } else {
            self.one_record_of_positions(start, end)?
        };
        Some(self.ctx.krate.types.intern(Type::List(item)))
    }

    /// The record that holds each position of the tuple at `start..end`: `{ kind: "a" }` and
    /// `{ kind: "b" }` are two types to the checker. `None` unless all have the same properties.
    fn one_record_of_positions(&mut self, start: u32, end: u32) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let kind_of = |id| facts.types.get(id).map(|ty| &ty.kind);
        let tuple = facts.type_id_at(&self.path, start, end)?;
        let Some(TsTypeKind::Tuple { elements, .. }) = kind_of(tuple) else {
            return None;
        };
        let keys_of = |id| match kind_of(id) {
            Some(TsTypeKind::Object(object)) => {
                let names = object.properties.iter().map(|property| &property.name);
                Some(names.collect::<BTreeSet<_>>())
            }
            _ => None,
        };
        let positions: Vec<TsTypeId> = elements.iter().map(|element| element.ty).collect();
        let (first, rest) = positions.split_first()?;
        let keys = keys_of(*first)?;
        if rest
            .iter()
            .any(|other| keys_of(*other).as_ref() != Some(&keys))
        {
            return None;
        }
        self.merged_record_type((*first, rest), start, end)
    }

    /// The checker's type for the binding at `start..end`, lowered with
    /// plain-data object types as records, when it is fully representable
    /// (see [`Self::checker_literal_binding_type`]).
    pub(in crate::lowering) fn checker_record_type(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        let id = facts.type_id_at(&self.path, start, end)?;
        if checker_type_joins_null_and_undefined(facts, id, 0)
            || checker_type_has_present_undefined_property(facts, id, 0)
        {
            return None;
        }
        let records_before = self.ctx.krate.erasures.len();
        let previous = std::mem::replace(
            &mut self.empty_literal_lowering,
            super::EmptyLiteralLowering::NoFieldRecord,
        );
        let lowered = self.respell_and_lower_spelling(facts, id, start, end, true);
        self.empty_literal_lowering = previous;
        let lowered = lowered.filter(|ty| {
            self.ctx.krate.erasures.len() == records_before
                && !self.type_mentions_never(*ty)
                && !self.type_mentions_union(*ty)
        });
        if lowered.is_none() {
            self.ctx.krate.erasures.truncate(records_before);
        }
        lowered
    }

    /// `resolved` where it widens `inferred`, else `inferred`.
    ///
    /// `inferred` must not promise more than the checker does. Only a widening
    /// is taken: `inferred` is what the emitted definition answers at this site,
    /// and a claim narrower than it would describe a value the definition never
    /// returns. `fork([], f)` is `never[]` to the checker, and `reduceAsync`
    /// with an unbound `U` hands back `undefined` where an overload promises
    /// `number`.
    pub(in crate::lowering) fn widened_call_type(
        &self,
        resolved: Option<TypeId>,
        inferred: TypeId,
    ) -> TypeId {
        resolved
            .filter(|resolved| self.type_accepts_all_of(*resolved, inferred))
            .unwrap_or(inferred)
    }

    /// Whether every value of `narrow` is a value of `wide`, position by position.
    pub(in crate::lowering) fn type_accepts_all_of(&self, wide: TypeId, narrow: TypeId) -> bool {
        self.accepts_all_within(wide, narrow, &mut Relation::default())
    }

    /// [`Self::type_accepts_all_of`] inside the question `asked`.
    fn accepts_all_within(&self, wide: TypeId, narrow: TypeId, asked: &mut Relation) -> bool {
        wide == narrow
            || asked.ask(&self.ctx.krate.types, (wide, narrow), |asked| {
                self.accepts_by_shape(wide, narrow, asked)
            })
    }

    /// The rule of [`Self::type_accepts_all_of`] for two different types.
    fn accepts_by_shape(&self, wide: TypeId, narrow: TypeId, asked: &mut Relation) -> bool {
        let (Some(wide_ty), Some(narrow_ty)) = (
            self.ctx.krate.types.get(wide),
            self.ctx.krate.types.get(narrow),
        ) else {
            return false;
        };
        match (wide_ty, narrow_ty) {
            (_, Type::Unknown) => false,
            (Type::Unknown, _) => true,
            (Type::Optional(..), Type::None(_)) => true,
            (Type::Optional(wide_item, _), Type::Optional(narrow_item, _)) => {
                self.accepts_all_within(*wide_item, *narrow_item, asked)
            }
            (Type::Optional(wide_item, _), _) => self.accepts_all_within(*wide_item, narrow, asked),
            (_, Type::Union(members)) => members
                .iter()
                .all(|member| self.accepts_all_within(wide, *member, asked)),
            (Type::Union(members), _) => members
                .iter()
                .any(|member| self.accepts_all_within(*member, narrow, asked)),
            (Type::List(wide_item), Type::List(narrow_item))
            | (Type::Set(wide_item), Type::Set(narrow_item))
            | (Type::Future(wide_item), Type::Future(narrow_item)) => {
                self.accepts_all_within(*wide_item, *narrow_item, asked)
            }
            (Type::Dict(wide_key, wide_value), Type::Dict(narrow_key, narrow_value))
            | (Type::JsMap(wide_key, wide_value), Type::JsMap(narrow_key, narrow_value)) => {
                self.accepts_all_within(*wide_key, *narrow_key, asked)
                    && self.accepts_all_within(*wide_value, *narrow_value, asked)
            }
            (Type::Function(wide_fn), Type::Function(narrow_fn)) => {
                wide_fn.params == narrow_fn.params
                    && wide_fn.rest == narrow_fn.rest
                    && wide_fn.is_async == narrow_fn.is_async
                    && self.accepts_all_within(wide_fn.return_ty, narrow_fn.return_ty, asked)
            }
            (Type::Tuple(wide_items), Type::Tuple(narrow_items)) => {
                wide_items.len() == narrow_items.len()
                    && wide_items
                        .iter()
                        .zip(narrow_items)
                        .all(|(own, other)| self.accepts_all_within(*own, *other, asked))
            }
            (
                Type::Class {
                    name: wide_name,
                    args: wide_args,
                },
                Type::Class {
                    name: narrow_name,
                    args: narrow_args,
                },
            ) => {
                wide_name == narrow_name
                    && wide_args.len() == narrow_args.len()
                    && wide_args
                        .iter()
                        .zip(narrow_args)
                        .all(|(own, other)| self.accepts_all_within(*own, *other, asked))
            }
            _ => false,
        }
    }

    /// Checker type `id`, plain-data object types included, in this module's
    /// terms; `None` when it is dynamic, cannot be spelled here or is a union
    /// of object literals no value tells apart. Leaves no erasure record.
    pub(in crate::lowering) fn checker_type_spelled(&mut self, id: TsTypeId) -> Option<TypeId> {
        let facts = self.ts_facts?;
        if checker_type_has_placeholder_property(facts, id, 0) {
            return None;
        }
        if matches!(
            facts.types.get(id)?.kind,
            TsTypeKind::Void | TsTypeKind::Undefined
        ) {
            return Some(self.ctx.krate.types.intern(Type::UNDEFINED));
        }
        let records = self.ctx.krate.erasures.len();
        // No place of the source, so no declaration holds it.
        let lowered = self.respell_and_lower_spelling(facts, id, u32::MAX, u32::MAX, true);
        self.ctx.krate.erasures.truncate(records);
        lowered
    }

    /// Re-spells checker type `id` in this scope and lowers it; `None` for a
    /// type that is dynamic or unevaluated at the top or cannot be spelled.
    fn respell_and_lower(
        &mut self,
        facts: &TsTypeFacts,
        id: TsTypeId,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        self.respell_and_lower_spelling(facts, id, start, end, false)
    }

    /// [`Self::respell_and_lower`], spelling plain-data object types as type
    /// literals when `records` is set (see [`Respeller::plain_record`]).
    fn respell_and_lower_spelling(
        &mut self,
        facts: &TsTypeFacts,
        id: TsTypeId,
        start: u32,
        end: u32,
        records: bool,
    ) -> Option<TypeId> {
        let top = facts.types.get(id)?;
        if matches!(
            top.kind,
            TsTypeKind::Any
                | TsTypeKind::Unknown
                | TsTypeKind::NonPrimitive
                | TsTypeKind::Symbol
                | TsTypeKind::UniqueSymbol
                | TsTypeKind::Truncated
        ) || (matches!(top.kind, TsTypeKind::Deferred(_)) && string_valued(&top.kind).is_none())
        {
            return None;
        }
        self.lower_spelled(facts, (start, end), records, |respeller| {
            respeller.respell(id, 0)
        })
    }

    /// The type `spell` spells for the annotation at `annotation`, lowered;
    /// `records` as [`Respeller::records`].
    fn lower_spelled(
        &mut self,
        facts: &TsTypeFacts,
        annotation: (u32, u32),
        records: bool,
        spell: impl FnOnce(&Respeller<'_, '_>) -> Option<String>,
    ) -> Option<TypeId> {
        let respeller = Respeller {
            builder: self,
            facts,
            annotation,
            records: Cell::new(records),
            declared: RefCell::default(),
        };
        let text = spell(&respeller)?;
        let declared = respeller.declared.into_inner();
        let enclosing = std::mem::replace(&mut self.spelled_declarations, declared);
        let lowered = self.lower_respelled_annotation(&text, annotation.0, annotation.1);
        self.spelled_declarations = enclosing;
        lowered
    }

    /// Parses `text` as a type annotation and lowers it in this module's scope.
    ///
    /// Checker facts are switched off for the nested lowering (its synthetic
    /// spans would address unrelated nodes of this file), and erasure records
    /// it makes are re-anchored to the original annotation's span.
    fn lower_respelled_annotation(&mut self, text: &str, start: u32, end: u32) -> Option<TypeId> {
        let allocator = Allocator::default();
        let source = format!("type __SmeltCheckerType = {text};");
        let parsed = Parser::new(&allocator, &source, SourceType::ts()).parse();
        if !parsed.diagnostics.is_empty() {
            return None;
        }
        let Some(Statement::TSTypeAliasDeclaration(alias)) = parsed.program.body.first() else {
            return None;
        };
        let saved_facts = self.ts_facts.take();
        let nested = std::mem::replace(&mut self.type_origin, TypeOrigin::Respelled);
        let records_before = self.ctx.krate.erasures.len();
        let lowered = self.ts_type_to_hir(&alias.type_annotation).ok();
        self.type_origin = nested;
        self.ts_facts = saved_facts;
        let anchor = self.span(start, end);
        for record in self.ctx.krate.erasures.iter_mut().skip(records_before) {
            record.span = anchor;
        }
        lowered.filter(|ty| !matches!(self.ctx.krate.types.get(*ty), Some(Type::Unknown)))
    }

    /// The interface or class that values of the type `declared` are stored as,
    /// once it is lowered: the declaration itself, or what an alias of one names.
    fn declared_record(&self, declared: &QualifiedExport) -> bool {
        self.declared_type_symbol(declared).is_some_and(|symbol| {
            self.find_interface(symbol).is_some()
                || self.find_type_alias(symbol).is_some_and(|alias| {
                    matches!(self.ctx.krate.types.get(alias.ty), Some(Type::Class { .. }))
                })
        })
    }
}

/// The types of the crate a text spelling a checker type names, each by the name
/// the text gives it.
#[derive(Debug, Default)]
pub(in crate::lowering) struct SpelledDeclarations(Vec<QualifiedExport>);

impl SpelledDeclarations {
    /// What the name of each starts with; its place in the list follows.
    const PREFIX: &str = "__SmeltDeclared";

    /// The name of `declared`: the one it has, or a new one.
    fn name(&mut self, declared: QualifiedExport) -> String {
        let place = self.0.iter().position(|known| *known == declared);
        let place = place.unwrap_or_else(|| {
            self.0.push(declared);
            self.0.len().saturating_sub(1)
        });
        format!("{}{place}", Self::PREFIX)
    }

    /// The declaration `name` stands for, if it is one of these names.
    pub(in crate::lowering) fn declaration(&self, name: &str) -> Option<&QualifiedExport> {
        let place = name.strip_prefix(Self::PREFIX)?.parse::<usize>().ok()?;
        self.0.get(place)
    }
}

/// Renders checker types as TypeScript type syntax resolvable in one module.
struct Respeller<'builder, 'ctx> {
    /// The module the annotation lives in (scope for names and type parameters).
    builder: &'builder ModuleBuilder<'ctx>,
    /// The checker facts holding the types.
    facts: &'builder TsTypeFacts,
    /// Byte span of the annotation being re-spelled, in the builder's file.
    annotation: (u32, u32),
    /// Whether plain-data object types are spelled as type literals. Only an
    /// unannotated literal binding asks for it
    /// ([`ModuleBuilder::checker_literal_binding_type`]): there the object
    /// type IS the literal's shape, while an object type the checker computes
    /// for an annotation (`ReturnType<..>` of a branded function) is the
    /// result of type-level operations Smelt's other lowering owns. A type
    /// argument of a type the program declares is spelled so as well, as it does
    /// not change that type's layout. Those of a type of the lib
    /// (`new Set([{ a: 1 }, { b: 2 }])`) are the elements of a value, whose own
    /// lowering says what holds them.
    records: Cell<bool>,
    /// The types of the crate named so far, each by the name the text gives it
    /// ([`Respeller::spelled_name`]).
    declared: RefCell<SpelledDeclarations>,
}

impl Respeller<'_, '_> {
    /// Spells type `id`, or `None` when it cannot be spelled faithfully here.
    fn respell(&self, id: TsTypeId, depth: usize) -> Option<String> {
        if depth > MAX_DEPTH {
            return None;
        }
        let ty = self.facts.types.get(id)?;
        let next = depth.saturating_add(1);
        // Structure first: an alias name re-enters the very lowering that
        // erased (Smelt resolves some aliases only in their declaring context,
        // and a bare reference then falls back to a nominal class). The alias
        // is spelled only when the structure cannot be, such as an alias-backed
        // object shape.
        // The lib's `IteratorResult<T, R>` is an alias of a union
        // (`IteratorYieldResult<T> | IteratorReturnResult<R>`) whose own
        // spelling Smelt lowers to the step type; its expanded union does not
        // lower (`ty/annotations/type_references.rs`).
        if let Some(alias) = ty
            .alias
            .as_ref()
            .filter(|alias| alias.symbol.name == "IteratorResult" && is_of_lib(&alias.symbol))
        {
            let arguments =
                lib_iterator_arguments(&alias.symbol, &alias.type_arguments, self.facts);
            if let Some(text) = self.named(&alias.symbol, arguments, next) {
                return Some(text);
            }
        }
        // A recursive alias has no finite structure to spell: its name is the
        // reference back to it.
        if let Some(alias) = ty
            .alias
            .as_ref()
            .filter(|alias| self.is_recursive(&alias.symbol) && !self.declares(&alias.symbol))
            && let Some(text) = self.named(&alias.symbol, &alias.type_arguments, next)
        {
            return Some(text);
        }
        keyword(&ty.kind)
            .map(str::to_owned)
            .or_else(|| self.declared_object(ty, next))
            .or_else(|| self.structure(&ty.kind, next))
            .or_else(|| {
                let alias = ty.alias.as_ref()?;
                if self.declares(&alias.symbol) {
                    return None;
                }
                self.named(&alias.symbol, &alias.type_arguments, next)
            })
    }

    /// The name this module's text gives the type `symbol`, meaning the
    /// declaration the checker resolved.
    ///
    /// A type the crate declares goes by a name of its own, bound to its
    /// declaration while the text is lowered as an import would bind it
    /// ([`ModuleBuilder::imported_declaration`]): whether the module imports it,
    /// under which name and through which files changes nothing. One declared in
    /// a function goes by its name, which its scope knows, and so does one of
    /// the lib that no declaration of the module hides.
    fn spelled_name(&self, symbol: &TsSymbolRef) -> Option<String> {
        let place = symbol.declaration.as_ref()?;
        let name = symbol.name.as_str();
        let builder = self.builder;
        if is_lib_file(&place.file) {
            return (is_identifier(name)
                && !APPARENT_TYPE_ROOTS.contains(&name)
                && !builder.types.module_declares_type_name(name)
                && builder.imports.import_source(name).is_none())
            .then(|| name.to_owned());
        }
        if let Some(declared) = builder.ctx.module_graph.declared_type(place) {
            return Some(self.declared.borrow_mut().name(declared));
        }
        (is_identifier(name)
            && same_file(&place.file, &builder.module_key)
            && builder.source_declares_type(name))
        .then(|| name.to_owned())
    }

    /// Whether `symbol` is an alias that refers to itself
    /// (`crate::recursive_aliases`).
    fn is_recursive(&self, symbol: &TsSymbolRef) -> bool {
        symbol.declaration.as_ref().is_some_and(|declaration| {
            !is_lib_file(&declaration.file)
                && self.builder.ctx.module_graph.recursive_aliases().declares(
                    &ModuleKey::of_path(&declaration.file),
                    declaration.start..declaration.end,
                )
        })
    }

    /// The name of the object type `ty` was declared under (`type Point = {
    /// x: number }`), which is the struct that alias lowers to. Spelled by its
    /// properties it would be a second struct of the same shape.
    fn declared_object(&self, ty: &TsType, depth: usize) -> Option<String> {
        let alias = ty.alias.as_ref()?;
        if !self.records.get()
            || !matches!(ty.kind, TsTypeKind::Object(_))
            || self.declares(&alias.symbol)
        {
            return None;
        }
        let place = alias.symbol.declaration.as_ref()?;
        let declared = self.builder.ctx.module_graph.declared_type(place);
        let is_record = declared.map_or_else(
            || {
                let name = self.builder.types.qualify(&alias.symbol.name);
                self.builder.interfaces.contains(&name)
            },
            |found| self.builder.declared_record(&found),
        );
        is_record.then(|| self.named(&alias.symbol, &alias.type_arguments, depth))?
    }

    /// Whether `symbol`'s declaration encloses the annotation being re-spelled.
    ///
    /// An alias's own body evaluates to a type carrying that alias, so naming
    /// the alias there would define it as itself: the re-spelled reference
    /// resolves to whatever the alias was predeclared as, bypassing the body.
    fn declares(&self, symbol: &TsSymbolRef) -> bool {
        let (start, end) = self.annotation;
        symbol.declaration.as_ref().is_some_and(|declaration| {
            same_file(&declaration.file, &self.builder.module_key)
                && declaration.start <= start
                && end <= declaration.end
        })
    }

    /// Spells literal and composite kinds.
    fn structure(&self, kind: &TsTypeKind, depth: usize) -> Option<String> {
        if let Some(module) = self.builder.ctx.loaded_modules.namespace_typed(kind) {
            return Some(crate::loaded_modules::stand_in_name(module));
        }
        match kind {
            TsTypeKind::StringLiteral(text) => Some(string_literal(text)),
            TsTypeKind::NumberLiteral(value) => number_literal(*value),
            TsTypeKind::BooleanLiteral(value) => Some(value.to_string()),
            TsTypeKind::BigIntLiteral(value) => Some(format!("{value}n")),
            TsTypeKind::EnumMember { enum_symbol, .. }
            | TsTypeKind::Union {
                enum_symbol: Some(enum_symbol),
                ..
            } => self.spelled_name(enum_symbol),
            TsTypeKind::Union {
                members,
                enum_symbol: None,
            } => self.union(members, depth),
            TsTypeKind::Intersection(members) => self
                .builder
                .checker_brand_class(self.facts, members)
                .map_or_else(
                    || self.joined(members, " & ", depth),
                    |class| self.respell(class, depth),
                ),
            TsTypeKind::TypeParameter { name, is_this, .. } => self.type_parameter(name, *is_this),
            TsTypeKind::Array { element, readonly } => {
                let element = self.element(*element, depth)?;
                Some(format!(
                    "{}({element})[]",
                    if *readonly { "readonly " } else { "" }
                ))
            }
            TsTypeKind::Tuple {
                elements,
                readonly,
                shared,
            } => self.tuple(elements, *readonly, *shared, depth),
            TsTypeKind::Named {
                symbol,
                type_arguments,
                ..
            } => {
                if is_node_timer_handle(symbol) {
                    return Some("number".to_owned());
                }
                let arguments = lib_iterator_arguments(symbol, type_arguments, self.facts);
                self.named(symbol, arguments, depth)
            }
            // The literal binding itself is an empty object literal (`const
            // seen = {}`): its own, empty, record. `respell` hands its
            // structure `depth + 1`, so the binding's own type arrives at 1.
            TsTypeKind::Object(object)
                if self.records.get() && depth == 1 && is_empty_object(object) =>
            {
                Some("{}".to_owned())
            }
            TsTypeKind::Object(object) => self.callable(object, depth).or_else(|| {
                self.records
                    .get()
                    .then(|| self.plain_record(object, depth))
                    .flatten()
            }),
            TsTypeKind::Any
            | TsTypeKind::Unknown
            | TsTypeKind::Never
            | TsTypeKind::Void
            | TsTypeKind::Undefined
            | TsTypeKind::Null
            | TsTypeKind::String
            | TsTypeKind::Number
            | TsTypeKind::Boolean
            | TsTypeKind::BigInt
            | TsTypeKind::Symbol
            | TsTypeKind::NonPrimitive
            | TsTypeKind::UniqueSymbol
            | TsTypeKind::Truncated => None,
            TsTypeKind::Deferred(_) => string_valued(kind).map(str::to_owned),
        }
    }

    /// A union, its arms of one shape spelled once where an object literal is
    /// among them.
    ///
    /// `[{ a: 1, b: 1 }, { a: 1, b: 2 }] as const` holds `{ a: 1; b: 1 } |
    /// { a: 1; b: 2 }` to the checker: one record of two numbers, whose
    /// values it knows. Spelled as written, each arm would be a struct of its
    /// own. Arms that declare other members than each other stay apart, and
    /// so does a declared union (`{ kind: "a" } | { kind: "b" }`), whose arms
    /// are the types the program names.
    fn union(&self, members: &[TsTypeId], depth: usize) -> Option<String> {
        let shapes = members
            .iter()
            .map(|&member| {
                self.plain_object(member)
                    .filter(|_| self.records.get())
                    .and_then(|object| self.widened_record(object, depth))
            })
            .collect::<Vec<_>>();
        let is_literal = |member: &TsTypeId| {
            self.plain_object(*member).is_some_and(|object| {
                object
                    .symbol
                    .as_ref()
                    .is_some_and(TsSymbolRef::is_object_literal)
            })
        };
        let mut arms = Vec::<String>::new();
        for (&member, shape) in members.iter().zip(&shapes) {
            let same_shape = || {
                members
                    .iter()
                    .zip(&shapes)
                    .filter(|(_, other)| *other == shape)
                    .map(|(other, _)| other)
            };
            let text = match shape {
                Some(widened) if same_shape().count() > 1 && same_shape().any(is_literal) => {
                    widened.clone()
                }
                _ => self.respell(member, depth)?,
            };
            if !arms.contains(&text) {
                arms.push(text);
            }
        }
        if let [only] = arms.as_slice() {
            return Some(only.clone());
        }
        Some(
            arms.iter()
                .map(|arm| format!("({arm})"))
                .collect::<Vec<_>>()
                .join(" | "),
        )
    }

    /// [`Self::plain_record`] with each literal property type widened to its
    /// primitive.
    fn widened_record(&self, object: &TsObjectType, depth: usize) -> Option<String> {
        let members = object
            .properties
            .iter()
            .map(|property| {
                let key = Self::property_key(property)?;
                let ty = match self.widened_primitive(property.ty) {
                    Some(primitive) => primitive.to_owned(),
                    None => self.property_type(property, &key, depth)?,
                };
                let optional = if property.can_be_absent() { "?" } else { "" };
                Some(format!("{key}{optional}: {ty};"))
            })
            .collect::<Option<Vec<_>>>()?;
        (!members.is_empty()).then(|| format!("{{ {} }}", members.join(" ")))
    }

    /// The primitive that literal type `id`, or each arm of a union of them,
    /// belongs to.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "single-shape recogniser: only a literal type widens to a primitive"
    )]
    fn widened_primitive(&self, id: TsTypeId) -> Option<&'static str> {
        match &self.facts.types.get(id)?.kind {
            TsTypeKind::StringLiteral(_) => Some("string"),
            TsTypeKind::NumberLiteral(_) => Some("number"),
            TsTypeKind::BooleanLiteral(_) => Some("boolean"),
            TsTypeKind::BigIntLiteral(_) => Some("bigint"),
            TsTypeKind::Union {
                members,
                enum_symbol: None,
            } => {
                let (first, rest) = members.split_first()?;
                let primitive = self.widened_primitive(*first)?;
                rest.iter()
                    .all(|member| self.widened_primitive(*member) == Some(primitive))
                    .then_some(primitive)
            }
            _ => None,
        }
    }

    /// Members joined by `separator`, each parenthesised so precedence survives.
    fn joined(&self, members: &[TsTypeId], separator: &str, depth: usize) -> Option<String> {
        let parts = members
            .iter()
            .map(|&member| self.respell(member, depth).map(|text| format!("({text})")))
            .collect::<Option<Vec<_>>>()?;
        Some(parts.join(separator))
    }

    /// `Name` or `Name<A, B>`, for the type `symbol`.
    ///
    /// TypeScript's apparent-type roots are declined
    /// ([`Self::spelled_name`]): `Object`, `Function`,
    /// `CallableFunction` and `NewableFunction` are the lib interfaces every
    /// object or function is assignable to, so they promise no layout at all
    /// (the open-layout boundary Smelt erases), and naming one would turn
    /// "any object" into a nominal class nothing constructs.
    fn named(&self, symbol: &TsSymbolRef, arguments: &[TsTypeId], depth: usize) -> Option<String> {
        let name = self.spelled_name(symbol)?;
        if arguments.is_empty() {
            return Some(name);
        }
        let enclosing = self.records.get();
        self.records.set(enclosing || !is_of_lib(symbol));
        let parts = arguments
            .iter()
            .map(|&argument| self.respell(argument, depth))
            .collect::<Option<Vec<_>>>();
        self.records.set(enclosing);
        Some(format!("{name}<{}>", parts?.join(", ")))
    }

    /// A type parameter in scope.
    ///
    /// The polymorphic `this` is spelled as itself inside a class, where its
    /// annotation lowers (`lowering/this_types.rs`), and declined elsewhere:
    /// the checker's class name is not guaranteed to resolve to the same
    /// declaration in this scope.
    fn type_parameter(&self, name: &str, is_this: bool) -> Option<String> {
        if is_this {
            return self.builder.this_type.as_ref().map(|_| "this".to_owned());
        }
        self.builder.types.param_type(name).map(|_| name.to_owned())
    }

    /// The type of the elements of an array. One of `void` holds what functions
    /// of the type `() => void` answered, which may be anything:
    /// `[1, 2].map(log)` keeps the values `log` returned.
    fn element(&self, element: TsTypeId, depth: usize) -> Option<String> {
        if matches!(self.facts.types.get(element)?.kind, TsTypeKind::Void) {
            return Some("unknown".to_owned());
        }
        self.respell(element, depth)
    }

    /// `[A, B?, ...C[]]`, optionally `readonly`; [`SHARED_TUPLE`] of it when the
    /// program shares it (`TsTypeKind::Tuple`).
    fn tuple(
        &self,
        elements: &[TsTupleElement],
        readonly: bool,
        shared: bool,
        depth: usize,
    ) -> Option<String> {
        let parts = elements
            .iter()
            .map(|element| {
                let text = self.respell(element.ty, depth)?;
                Some(match element.kind {
                    TsTupleElementKind::Required => text,
                    TsTupleElementKind::Optional => format!("({text})?"),
                    TsTupleElementKind::Rest => format!("...({text})[]"),
                    TsTupleElementKind::Variadic => format!("...{text}"),
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let tuple = format!("[{}]", parts.join(", "));
        Some(if shared {
            format!("{SHARED_TUPLE}<{tuple}>")
        } else if readonly {
            format!("readonly {tuple}")
        } else {
            tuple
        })
    }

    /// A plain-data structural type (named properties only), as a type literal.
    ///
    /// `{ id: number; enabled: boolean }` is spelled as written, so it lowers
    /// exactly as the same type literal written in source does: a shared
    /// value type keeps the `Dict` lowering, differing ones the synthesized
    /// struct `decls::anonymous_record` names by structure, the same struct
    /// for the same shape wherever it is spelled. A type with call, construct
    /// or index signatures, with no property, or with a property name that
    /// cannot be written as a key is declined.
    fn plain_record(&self, object: &TsObjectType, depth: usize) -> Option<String> {
        if object.properties.is_empty()
            || !object.call_signatures.is_empty()
            || !object.construct_signatures.is_empty()
            || !object.index_signatures.is_empty()
        {
            return None;
        }
        let members = object
            .properties
            .iter()
            .map(|property| {
                let key = Self::property_key(property)?;
                let ty = self.property_type(property, &key, depth)?;
                let optional = if property.can_be_absent() { "?" } else { "" };
                Some(format!("{key}{optional}: {ty};"))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(format!("{{ {} }}", members.join(" ")))
    }

    /// The key of `property` as a type literal member spells it, or `None`
    /// for a symbol that has no spelling.
    fn property_key(property: &TsProperty) -> Option<String> {
        Some(if is_identifier(&property.name) {
            property.name.clone()
        } else if let Some(symbol) = property.name.strip_prefix("__@") {
            // A symbol-keyed property (`__@iterator@54`). A well-known
            // symbol is a constant of the language, spelled as the
            // computed key source writes (`[Symbol.iterator]`) and
            // folded to the same member a declaration names
            // (`ty::computed_key_symbols`); any other symbol has no
            // spelling.
            let name = symbol.split('@').next()?;
            if !smelt_stdlib::well_known_symbols::WELL_KNOWN_SYMBOL_NAMES.contains(&name) {
                return None;
            }
            format!("[Symbol.{name}]")
        } else {
            string_literal(&property.name)
        })
    }

    /// The type of `property` (keyed `key`) as a type literal member spells
    /// it.
    fn property_type(&self, property: &TsProperty, key: &str, depth: usize) -> Option<String> {
        Some(
            if key == "[Symbol.iterator]"
                && let Some(member) = self.symbol_iterator_member(property.ty)
            {
                member
            } else if let Some(TsTypeKind::Object(value)) =
                self.facts.types.get(property.ty).map(|ty| &ty.kind)
                && is_empty_object(value)
            {
                // A property holding an empty object literal (`{ inner:
                // {} }`): rule 1 of `literal_record_uses` admits only
                // literals spelled in place here, so the empty object type
                // is that literal's, and it is its own empty record.
                "{}".to_owned()
            } else {
                self.respell(property.ty, depth)?
            },
        )
    }

    /// The type literal of the record `own` is once callees merge `merged`
    /// into it ([`ModuleBuilder::merged_record_type`]): each of
    /// `own`'s properties typed as what it declares and what the merged
    /// objects write to it together, a plain object property merged with
    /// plain objects merged in turn. The merged objects' other keys are none
    /// of its members. `None` for a type [`Self::plain_record`] declines.
    fn merged_record(
        &self,
        own: &TsObjectType,
        merged: &[&TsObjectType],
        depth: usize,
    ) -> Option<String> {
        if depth > MAX_DEPTH
            || !own.call_signatures.is_empty()
            || !own.construct_signatures.is_empty()
            || !own.index_signatures.is_empty()
        {
            return None;
        }
        let members = own
            .properties
            .iter()
            .map(|property| {
                let key = Self::property_key(property)?;
                let mut written = Vec::new();
                for object in merged {
                    if let Some(member) = object
                        .properties
                        .iter()
                        .find(|member| member.name == property.name)
                        && member.ty != property.ty
                        && !written.contains(&member.ty)
                    {
                        written.push(member.ty);
                    }
                }
                let ty = if written.is_empty() {
                    self.property_type(property, &key, depth)?
                } else if let Some(nested) = self.plain_object(property.ty)
                    && let Some(merged_nested) = written
                        .iter()
                        .map(|ty| self.plain_object(*ty))
                        .collect::<Option<Vec<_>>>()
                {
                    self.merged_record(nested, &merged_nested, depth.saturating_add(1))?
                } else {
                    let mut arms = vec![self.property_type(property, &key, depth)?];
                    for ty in written {
                        arms.push(self.respell(ty, depth)?);
                    }
                    arms.iter()
                        .map(|arm| format!("({arm})"))
                        .collect::<Vec<_>>()
                        .join(" | ")
                };
                let optional = if property.can_be_absent() { "?" } else { "" };
                Some(format!("{key}{optional}: {ty};"))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(format!("{{ {} }}", members.join(" ")))
    }

    /// Checker type `id` when it is a plain object type: properties only.
    fn plain_object(&self, id: TsTypeId) -> Option<&TsObjectType> {
        match self.facts.types.get(id).map(|ty| &ty.kind) {
            Some(TsTypeKind::Object(object))
                if object.call_signatures.is_empty()
                    && object.construct_signatures.is_empty()
                    && object.index_signatures.is_empty() =>
            {
                Some(object)
            }
            _ => None,
        }
    }

    /// A structural type that is exactly one call or construct signature, as a
    /// function or constructor type.
    fn callable(&self, object: &TsObjectType, depth: usize) -> Option<String> {
        let (called, made) = (&object.call_signatures, &object.construct_signatures);
        let (prefix, signature) = match (called.as_slice(), made.as_slice()) {
            ([signature], []) => ("", signature),
            ([], [signature]) => ("new ", signature),
            _ => return None,
        };
        if !object.properties.is_empty()
            || !object.index_signatures.is_empty()
            || !signature.type_parameters.is_empty()
        {
            return None;
        }
        let last = signature.parameters.len().checked_sub(1);
        let parameters = signature
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                let text = self.respell(parameter.ty, depth)?;
                let rest = signature.has_rest && Some(index) == last;
                // A choice of argument lists (`...args: [] | [A, B]`) is no
                // single parameter list.
                if rest
                    && matches!(
                        self.facts.types.get(parameter.ty)?.kind,
                        TsTypeKind::Union { .. }
                    )
                {
                    return None;
                }
                Some(if rest {
                    format!("...p{index}: {text}")
                } else if index >= signature.min_argument_count {
                    format!("p{index}?: {text}")
                } else {
                    format!("p{index}: {text}")
                })
            })
            .collect::<Option<Vec<_>>>()?;
        // As the annotation is lowered (`ModuleBuilder::answered_type`).
        let is_void = matches!(
            self.facts.types.get(signature.return_type)?.kind,
            TsTypeKind::Void
        );
        let result = if is_void && self.facts.reads_void_results() {
            "unknown".to_owned()
        } else {
            self.respell(signature.return_type, depth)?
        };
        Some(format!("({prefix}({}) => {result})", parameters.join(", ")))
    }
}

/// The checker types a value or slot holds, one level down: union members,
/// array and tuple elements, object properties, type arguments.
pub(in crate::lowering) fn checker_type_children(
    facts: &TsTypeFacts,
    id: TsTypeId,
) -> Vec<TsTypeId> {
    match facts.types.get(id).map(|ty| &ty.kind) {
        Some(TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members)) => {
            members.clone()
        }
        Some(TsTypeKind::Array { element, .. }) => vec![*element],
        Some(TsTypeKind::Tuple { elements, .. }) => {
            elements.iter().map(|element| element.ty).collect()
        }
        Some(TsTypeKind::Object(object)) => object
            .properties
            .iter()
            .map(|property| property.ty)
            .collect(),
        Some(TsTypeKind::Named { type_arguments, .. }) => type_arguments.clone(),
        _ => Vec::new(),
    }
}

/// The signatures a call (or, with `construct`, a `new`) of a value of type
/// `callee` resolves among; `None` when the checker's type says nothing a
/// call can be judged by.
///
/// - `any` (an unresolved import, an untyped value): no signature, every
///   argument is taken as `any`, so the empty list (which admits anything);
/// - an object type or a callable interface: its call or construct signatures;
/// - an intersection (`F & { mock: .. }`): the signatures of the members that
///   have any, since the call resolves among all of them;
/// - a value that may be absent (`store?.read` of an optional `store`): the
///   signatures of the one member that is there, which alone is called;
/// - anything else, or a callable type with no signature of the asked kind:
///   `None`.
fn callee_signatures(
    facts: &TsTypeFacts,
    callee: TsTypeId,
    construct: bool,
    depth: usize,
) -> Option<Vec<&TsSignature>> {
    if depth > 4 {
        return None;
    }
    let signatures: Vec<_> = match &facts.types.get(callee)?.kind {
        TsTypeKind::Any => return Some(Vec::new()),
        TsTypeKind::Object(object) if construct => object.construct_signatures.iter().collect(),
        TsTypeKind::Object(object) => object.call_signatures.iter().collect(),
        TsTypeKind::Named {
            call_signatures, ..
        } if !construct => call_signatures.iter().collect(),
        TsTypeKind::Intersection(members) => members
            .iter()
            .filter_map(|member| callee_signatures(facts, *member, construct, depth + 1))
            .flatten()
            .collect(),
        TsTypeKind::Union { members, .. } => {
            let mut present = members.iter().filter(|member| {
                !matches!(
                    facts.types.get(**member).map(|ty| &ty.kind),
                    Some(TsTypeKind::Undefined | TsTypeKind::Null)
                )
            });
            let (Some(only), None) = (present.next(), present.next()) else {
                return None;
            };
            return callee_signatures(facts, *only, construct, depth + 1);
        }
        _ => return None,
    };
    (!signatures.is_empty()).then_some(signatures)
}

/// The type parameters a checker type names, by source name.
#[derive(Default)]
struct TypeParameterNames {
    /// Source names of the free type parameters found.
    found: HashSet<String>,
    /// Whether some part is a type the facts do not spell out, which may name
    /// any of them.
    opaque: bool,
    /// The types walked already: a library's types share most of their parts.
    walked: HashSet<TsTypeId>,
}

/// Whether the slot the checker types `id` holds a function whose signature
/// names the type parameter `name`, or one the facts do not spell out.
/// `walked` are the types looked into already.
fn function_type_names(
    facts: &TsTypeFacts,
    id: TsTypeId,
    name: &str,
    walked: &mut HashSet<TsTypeId>,
) -> bool {
    if !walked.insert(id) {
        return false;
    }
    let names = |signature: &TsSignature| {
        let mut found = TypeParameterNames::default();
        for parameter in &signature.parameters {
            collect_type_parameter_names(facts, parameter.ty, &mut found, 0);
        }
        collect_type_parameter_names(facts, signature.return_type, &mut found, 0);
        found.opaque || found.found.contains(name)
    };
    match facts.types.get(id).map(|ty| &ty.kind) {
        Some(TsTypeKind::Object(object)) => {
            object
                .call_signatures
                .iter()
                .chain(&object.construct_signatures)
                .any(names)
                || object
                    .properties
                    .iter()
                    .any(|property| function_type_names(facts, property.ty, name, walked))
        }
        Some(TsTypeKind::Named {
            call_signatures, ..
        }) => call_signatures.iter().any(names),
        Some(TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members)) => members
            .iter()
            .any(|member| function_type_names(facts, *member, name, walked)),
        Some(TsTypeKind::Array { element, .. }) => {
            function_type_names(facts, *element, name, walked)
        }
        _ => false,
    }
}

/// Collect into `names` the type parameters `id` names, structurally.
fn collect_type_parameter_names(
    facts: &TsTypeFacts,
    id: TsTypeId,
    names: &mut TypeParameterNames,
    depth: usize,
) {
    if names.opaque {
        return;
    }
    let Some(ty) = facts.types.get(id).filter(|_| depth <= 16) else {
        names.opaque = true;
        return;
    };
    if !names.walked.insert(id) {
        return;
    }
    // An alias names its arguments whether or not the expansion still does:
    // `Record<K, V>` over a free `K` expands to an object with no member.
    let alias_arguments = ty
        .alias
        .as_ref()
        .map_or(&[][..], |alias| &alias.type_arguments[..]);
    for argument in alias_arguments {
        collect_type_parameter_names(facts, *argument, names, depth + 1);
    }
    let signature = |signature: &TsSignature, into: &mut TypeParameterNames| {
        for parameter in &signature.parameters {
            collect_type_parameter_names(facts, parameter.ty, into, depth + 1);
        }
        collect_type_parameter_names(facts, signature.return_type, into, depth + 1);
    };
    match &ty.kind {
        TsTypeKind::TypeParameter { name, is_this, .. } => {
            if !is_this {
                names.found.insert(name.clone());
            }
        }
        TsTypeKind::Deferred(_) | TsTypeKind::Truncated => names.opaque = true,
        TsTypeKind::Union { members, .. } | TsTypeKind::Intersection(members) => {
            for member in members {
                collect_type_parameter_names(facts, *member, names, depth + 1);
            }
        }
        TsTypeKind::Array { element, .. } => {
            collect_type_parameter_names(facts, *element, names, depth + 1);
        }
        TsTypeKind::Tuple { elements, .. } => {
            for element in elements {
                collect_type_parameter_names(facts, element.ty, names, depth + 1);
            }
        }
        TsTypeKind::Named {
            type_arguments,
            call_signatures,
            ..
        } => {
            for argument in type_arguments {
                collect_type_parameter_names(facts, *argument, names, depth + 1);
            }
            for call in call_signatures {
                signature(call, names);
            }
        }
        // A mapped type over a free parameter, written without an alias,
        // expands to the same empty object: which parameters it maps over is
        // not spelled.
        TsTypeKind::Object(object)
            if alias_arguments.is_empty()
                && object.properties.is_empty()
                && object.call_signatures.is_empty()
                && object.construct_signatures.is_empty()
                && object.index_signatures.is_empty() =>
        {
            names.opaque = true;
        }
        TsTypeKind::Object(object) => {
            for property in &object.properties {
                collect_type_parameter_names(facts, property.ty, names, depth + 1);
            }
            for index in &object.index_signatures {
                collect_type_parameter_names(facts, index.key, names, depth + 1);
                collect_type_parameter_names(facts, index.value, names, depth + 1);
            }
            for call in object
                .call_signatures
                .iter()
                .chain(&object.construct_signatures)
            {
                signature(call, names);
            }
        }
        _ => {}
    }
}

/// The type `signature` gives the argument at `index`: the parameter there,
/// or the element type of a rest parameter that collects it; `None` when the
/// signature declares no parameter for it.
fn signature_parameter(
    facts: &TsTypeFacts,
    signature: &TsSignature,
    index: usize,
) -> Option<TsTypeId> {
    let last = signature.parameters.len().checked_sub(1)?;
    if signature.has_rest && index >= last {
        let rest = signature.parameters.get(last)?.ty;
        return Some(match facts.types.get(rest).map(|ty| &ty.kind) {
            Some(TsTypeKind::Array { element, .. }) => *element,
            // A rest parameter of any other type (a tuple, a type parameter)
            // is judged whole.
            _ => rest,
        });
    }
    signature
        .parameters
        .get(index)
        .map(|parameter| parameter.ty)
}

/// The type the argument at `index` is passed to `signature` at: its
/// parameter's, or what the rest parameter is a list of. None for an argument
/// the signature does not take, and for a rest whose type does not say what it
/// collects (`...args: A`).
pub(in crate::lowering) fn argument_type(
    facts: &TsTypeFacts,
    signature: &TsSignature,
    index: usize,
) -> Option<TsTypeId> {
    let fixed = signature.parameters.len() - usize::from(signature.has_rest);
    if index < fixed {
        return signature.parameters.get(index).map(|param| param.ty);
    }
    let collected = signature.parameters.get(fixed)?.ty;
    match &facts.types.get(collected)?.kind {
        TsTypeKind::Array { element, .. } => Some(*element),
        TsTypeKind::Tuple { elements, .. } => elements.get(index - fixed).map(|element| element.ty),
        TsTypeKind::Any => Some(collected),
        _ => None,
    }
}

/// Whether `ty` is a tuple type, or a union of tuple types.
fn is_tuple_type(facts: &TsTypeFacts, ty: &TsType) -> bool {
    match &ty.kind {
        TsTypeKind::Tuple { .. } => true,
        TsTypeKind::Union { members, .. } => members.iter().all(|member| {
            matches!(
                facts.types.get(*member).map(|member| &member.kind),
                Some(TsTypeKind::Tuple { .. })
            )
        }),
        _ => false,
    }
}

/// Whether a record value handed to a slot the checker types `ty` is the
/// caller's object there.
///
/// True for the slots that hold a VIEW of the record (`any`, `unknown`,
/// `object`, `{}`, an index-signature dictionary, a type the checker left
/// unevaluated, a type parameter, which is either a real Rust generic holding
/// the record itself or erased) and for the types a record is never assigned
/// to (primitives, `null`, `undefined`, a function type: the other members of
/// a union, or the parameter of an overload the call did not resolve to).
/// False for a type with declared properties or a class or interface name,
/// which is another record type (`ModuleBuilder::checker_slot_fits` then asks
/// whether the two share), and for anything not judged here (an
/// intersection, a truncated type). An array or a tuple is judged by its
/// elements.
fn checker_slot_shares(facts: &TsTypeFacts, ty: TsTypeId, depth: usize) -> bool {
    if depth > 8 {
        return false;
    }
    let Some(ty) = facts.types.get(ty) else {
        return false;
    };
    match &ty.kind {
        TsTypeKind::Any
        | TsTypeKind::Unknown
        | TsTypeKind::NonPrimitive
        | TsTypeKind::TypeParameter { .. }
        | TsTypeKind::Deferred(_)
        | TsTypeKind::Never
        | TsTypeKind::Void
        | TsTypeKind::Undefined
        | TsTypeKind::Null
        | TsTypeKind::String
        | TsTypeKind::Number
        | TsTypeKind::Boolean
        | TsTypeKind::BigInt
        | TsTypeKind::Symbol
        | TsTypeKind::StringLiteral(_)
        | TsTypeKind::NumberLiteral(_)
        | TsTypeKind::BooleanLiteral(_)
        | TsTypeKind::BigIntLiteral(_)
        | TsTypeKind::UniqueSymbol
        | TsTypeKind::EnumMember { .. } => true,
        TsTypeKind::Union { members, .. } => members
            .iter()
            .all(|member| checker_slot_shares(facts, *member, depth + 1)),
        // An array of records crosses element by element.
        TsTypeKind::Array { element, .. } => checker_slot_shares(facts, *element, depth + 1),
        // An object type with no declared property: an index-signature
        // dictionary or `{}` holds a view; a function type (call or construct
        // signatures only) is a slot a record is never assigned to, like the
        // primitives above, so an overload that takes a callback at this
        // position says nothing about a record passed there.
        TsTypeKind::Object(object) => object.properties.is_empty(),
        // A tuple of records crosses element by element, like an array.
        TsTypeKind::Tuple { elements, .. } => elements
            .iter()
            .all(|element| checker_slot_shares(facts, element.ty, depth + 1)),
        TsTypeKind::Named { .. } | TsTypeKind::Intersection(_) | TsTypeKind::Truncated => false,
    }
}

/// The type parameter the slot the checker types `id` is, or holds as an array
/// or union member: the value handed to the slot decides it.
fn checker_slot_parameter(facts: &TsTypeFacts, id: TsTypeId, depth: usize) -> Option<&str> {
    if depth > MAX_DEPTH {
        return None;
    }
    match &facts.types.get(id)?.kind {
        TsTypeKind::TypeParameter { name, .. } => Some(name),
        TsTypeKind::Array { element, .. } => checker_slot_parameter(facts, *element, depth + 1),
        TsTypeKind::Union { members, .. } => members
            .iter()
            .find_map(|member| checker_slot_parameter(facts, *member, depth + 1)),
        _ => None,
    }
}

/// Whether a slot the checker types `id` is a dictionary: an object type of
/// index signatures only (`Record<string, V>`), a type parameter extending
/// one, or an optional one.
fn checker_slot_is_dictionary(facts: &TsTypeFacts, id: TsTypeId, depth: usize) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    match facts.types.get(id).map(|ty| &ty.kind) {
        Some(TsTypeKind::Object(object)) => {
            object.properties.is_empty() && !object.index_signatures.is_empty()
        }
        Some(TsTypeKind::TypeParameter {
            constraint: Some(constraint),
            ..
        }) => checker_slot_is_dictionary(facts, *constraint, depth + 1),
        Some(TsTypeKind::Union { members, .. }) => members
            .iter()
            .any(|member| checker_slot_is_dictionary(facts, *member, depth + 1)),
        _ => false,
    }
}

/// How a record crosses into a declared slot it is converted at
/// (`ModuleBuilder::checker_linked_slot_type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkedSlot {
    /// A plain object type (a non-generic interface or object type with no
    /// call signature and no accessor): the binding takes it, or shares with
    /// it, or keeps the map.
    Record(TypeId),
    /// A dictionary the record crosses as a live typed view of itself.
    View,
}

/// Whether checker type `id` holds a union of both `null` and `undefined`.
///
/// Smelt carries `T | null | undefined` as one `Option<T>`, which is the
/// chosen ABI for a slot, but a value the source distinguishes by which
/// nullish it is (`[1, null, undefined].filter(isNull)`, a customizer that
/// returns `null` to mean something else than returning nothing) would lose
/// the difference if a checker answer were adopted for it. Such answers are
/// declined and the value keeps its own lowering.
fn checker_type_joins_null_and_undefined(facts: &TsTypeFacts, id: TsTypeId, depth: usize) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    if let Some(TsTypeKind::Union { members, .. }) = facts.types.get(id).map(|ty| &ty.kind) {
        let has = |wanted: fn(&TsTypeKind) -> bool| {
            members
                .iter()
                .any(|member| facts.types.get(*member).is_some_and(|ty| wanted(&ty.kind)))
        };
        if has(|kind| matches!(kind, TsTypeKind::Null))
            && has(|kind| matches!(kind, TsTypeKind::Undefined | TsTypeKind::Void))
        {
            return true;
        }
    }
    checker_type_children(facts, id)
        .into_iter()
        .any(|child| checker_type_joins_null_and_undefined(facts, child, depth + 1))
}

/// Whether checker type `id` is a tuple, a promise or a lib container of them
/// (`Promise`, `Set`), an array of them, or a union with one of these as an arm.
fn checker_type_holds_tuple(facts: &TsTypeFacts, id: TsTypeId, depth: usize) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let held = |part: TsTypeId| checker_type_holds_tuple(facts, part, depth + 1);
    match facts.types.get(id).map(|ty| &ty.kind) {
        Some(TsTypeKind::Tuple { .. }) => true,
        Some(TsTypeKind::Array { element, .. }) => held(*element),
        Some(TsTypeKind::Union { members, .. }) => members.iter().copied().any(held),
        Some(TsTypeKind::Named {
            symbol,
            type_arguments,
            ..
        }) if symbol
            .declaration
            .as_ref()
            .is_some_and(|declaration| is_lib_file(&declaration.file)) =>
        {
            type_arguments.iter().copied().any(held)
        }
        _ => false,
    }
}

/// Whether checker type `id` holds an object with a REQUIRED property whose
/// type admits `undefined` (`{ b: undefined, c: 3 }`).
///
/// Such a property is present even when its value is `undefined` (`'b' in
/// source` holds), while a struct field holding `Option<T>` erases an empty
/// value by omitting the key, so a literal of that shape is declined. An
/// optional property (`b?: T`) is absent-or-valued and representable.
fn checker_type_has_present_undefined_property(
    facts: &TsTypeFacts,
    id: TsTypeId,
    depth: usize,
) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    if let Some(TsTypeKind::Object(object)) = facts.types.get(id).map(|ty| &ty.kind)
        && object
            .properties
            .iter()
            .any(|property| !property.optional && checker_type_admits_undefined(facts, property.ty))
    {
        return true;
    }
    checker_type_children(facts, id)
        .into_iter()
        .any(|child| checker_type_has_present_undefined_property(facts, child, depth + 1))
}

/// Whether checker type `id` holds an object with an optional property that is
/// never anything but `undefined` (`b?: undefined`).
///
/// TypeScript adds those to the arms of a union of object literals (`[{ a: 1 },
/// { b: 2 }]`) so either name may be read. They describe no property of the
/// value, and records holding them all convert from the same erased value.
fn checker_type_has_placeholder_property(facts: &TsTypeFacts, id: TsTypeId, depth: usize) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let placeholder = |member| {
        matches!(
            facts.types.get(member).map(|ty| &ty.kind),
            Some(TsTypeKind::Never | TsTypeKind::Undefined)
        )
    };
    if let Some(TsTypeKind::Object(object)) = facts.types.get(id).map(|ty| &ty.kind)
        && object
            .properties
            .iter()
            .any(|property| property.optional && placeholder(property.ty))
    {
        return true;
    }
    checker_type_children(facts, id)
        .into_iter()
        .any(|child| checker_type_has_placeholder_property(facts, child, depth + 1))
}

/// The type the checker's type of a receiver declares a member with: a
/// property's, an array element's, or a tuple's at a written index; on a union,
/// what any of its members declares.
#[derive(Default)]
struct DeclaredMember {
    /// Its union members, or its one type, without the absences.
    present: BTreeSet<TsTypeId>,
    /// Whether it says the member can be `undefined`.
    undefined: bool,
}

impl DeclaredMember {
    /// Whether the type `id` has every present value of the declared type. A
    /// test that rules out an absence alone leaves the member as it is declared.
    fn is(&self, facts: &TsTypeFacts, id: TsTypeId) -> bool {
        let mut read = Self::default();
        read.admit(facts, id);
        read.present == self.present
    }

    /// Adds the values of the type `id`.
    fn admit(&mut self, facts: &TsTypeFacts, id: TsTypeId) {
        match facts.types.get(id).map(|ty| &ty.kind) {
            Some(TsTypeKind::Union { members, .. }) => {
                for member in members {
                    self.admit(facts, *member);
                }
            }
            Some(TsTypeKind::Undefined | TsTypeKind::Void) => self.undefined = true,
            Some(TsTypeKind::Null) => {}
            _ => {
                self.present.insert(id);
            }
        }
    }

    /// Adds what `receiver` declares `member` with; `false` when it does not say.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "objects and arrays declare members; every other kind does not say"
    )]
    fn collect(
        &mut self,
        facts: &TsTypeFacts,
        receiver: TsTypeId,
        member: &MemberRead<'_>,
    ) -> bool {
        let Some(kind) = facts.types.get(receiver).map(|ty| &ty.kind) else {
            return false;
        };
        let declared = match kind {
            TsTypeKind::Union { members, .. } => {
                return members.iter().all(|own| self.collect(facts, *own, member));
            }
            // An optional chain reads nothing there.
            TsTypeKind::Undefined | TsTypeKind::Null => return true,
            TsTypeKind::Object(object) => {
                let own = member.name.as_deref().and_then(|name| {
                    object
                        .properties
                        .iter()
                        .find(|candidate| candidate.name == name)
                });
                match (own, object.index_signatures.as_slice()) {
                    (Some(property), _) => {
                        self.undefined |= property.optional;
                        Some(property.ty)
                    }
                    (None, [signature]) => Some(signature.value),
                    (None, _) => None,
                }
            }
            TsTypeKind::Array { element, .. } => Some(*element),
            _ => None,
        };
        if let Some(ty) = declared {
            self.admit(facts, ty);
        }
        declared.is_some()
    }
}

/// Whether checker type `id` is `undefined`/`void` or a union with such a member.
pub(super) fn checker_type_admits_undefined(facts: &TsTypeFacts, id: TsTypeId) -> bool {
    match facts.types.get(id).map(|ty| &ty.kind) {
        Some(TsTypeKind::Undefined | TsTypeKind::Void) => true,
        Some(TsTypeKind::Union { members, .. }) => members.iter().any(|member| {
            matches!(
                facts.types.get(*member).map(|ty| &ty.kind),
                Some(TsTypeKind::Undefined | TsTypeKind::Void)
            )
        }),
        _ => false,
    }
}

/// `string`, for the unevaluated operators whose every value is a string.
///
/// A template literal type (`` `item_${number}` ``) and an intrinsic string
/// mapping (`Uppercase<S>`, `Capitalize<string>`) both denote a subset of
/// the strings: TypeScript narrows which ones, Rust has no type for that
/// subset, and a hand port holds them as the string type, as Smelt lowers
/// the same operators written in source (`Uppercase<S>` in
/// `ty/annotations/type_references.rs`, template literal types in
/// `ty/annotations.rs`). The other deferred operators (conditional types,
/// indexed accesses, `keyof`) denote no fixed kind and are not spelled.
const fn string_valued(kind: &TsTypeKind) -> Option<&'static str> {
    match kind {
        TsTypeKind::Deferred(TsDeferredKind::TemplateLiteral | TsDeferredKind::StringMapping) => {
            Some("string")
        }
        _ => None,
    }
}

/// The keyword spelling of an intrinsic kind.
const fn keyword(kind: &TsTypeKind) -> Option<&'static str> {
    Some(match kind {
        TsTypeKind::Any => "any",
        TsTypeKind::Unknown => "unknown",
        TsTypeKind::Never => "never",
        TsTypeKind::Void => "void",
        TsTypeKind::Undefined => "undefined",
        TsTypeKind::Null => "null",
        TsTypeKind::String => "string",
        TsTypeKind::Number => "number",
        TsTypeKind::Boolean => "boolean",
        TsTypeKind::BigInt => "bigint",
        TsTypeKind::Symbol | TsTypeKind::UniqueSymbol => "symbol",
        TsTypeKind::NonPrimitive => "object",
        TsTypeKind::StringLiteral(_)
        | TsTypeKind::NumberLiteral(_)
        | TsTypeKind::BooleanLiteral(_)
        | TsTypeKind::BigIntLiteral(_)
        | TsTypeKind::EnumMember { .. }
        | TsTypeKind::Union { .. }
        | TsTypeKind::Intersection(_)
        | TsTypeKind::TypeParameter { .. }
        | TsTypeKind::Array { .. }
        | TsTypeKind::Tuple { .. }
        | TsTypeKind::Named { .. }
        | TsTypeKind::Object(_)
        | TsTypeKind::Deferred(_)
        | TsTypeKind::Truncated => return None,
    })
}

/// The literals checker type `id` is, or `None` when it admits anything else.
/// The absence an optional property adds is no value of it.
fn checker_literals(facts: &TsTypeFacts, id: TsTypeId) -> Option<Vec<smelt_hir::Literal>> {
    match &facts.types.get(id)?.kind {
        TsTypeKind::StringLiteral(text) => Some(vec![smelt_hir::Literal::String(text.clone())]),
        TsTypeKind::NumberLiteral(value) => Some(vec![smelt_hir::Literal::Float(*value)]),
        TsTypeKind::BooleanLiteral(value) => Some(vec![smelt_hir::Literal::Bool(*value)]),
        TsTypeKind::Undefined | TsTypeKind::Null => Some(Vec::new()),
        TsTypeKind::Union { members, .. } => members
            .iter()
            .map(|member| checker_literals(facts, *member))
            .collect::<Option<Vec<_>>>()
            .map(|literals| literals.concat()),
        _ => None,
    }
}

/// Whether `name` is a plain identifier (checker-internal names like `__type` are not spelled).
fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_' || first == '$')
        && chars.all(|rest| rest.is_alphanumeric() || rest == '_' || rest == '$')
        && !name.starts_with("__")
}

/// Node's timer handle interfaces, by their qualified names in `@types/node`
/// (declared inside `declare global { namespace NodeJS { .. } }`).
const NODE_TIMER_HANDLES: [&str; 3] = [
    "global.NodeJS.Timeout",
    "global.NodeJS.Timer",
    "global.NodeJS.Immediate",
];

/// Whether `symbol` is one of Node's timer handles (`NodeJS.Timeout`, the
/// type `setTimeout` returns under `@types/node`), declared in the vendored
/// `@types/node`.
///
/// Smelt's runtime hands out a timer handle as a JavaScript number (the id
/// `clearTimeout` takes back), which is also what the DOM lib's `setTimeout`
/// returns. So the handle's type is `number`: `let t: ReturnType<typeof
/// setTimeout> | null` is an `Option<f64>`, not an erased value. The
/// handle's methods (`ref`, `unref`, `refresh`) are not modeled, and a call
/// to one is refused by lowering.
fn is_node_timer_handle(symbol: &TsSymbolRef) -> bool {
    NODE_TIMER_HANDLES.contains(&symbol.qualified_name.as_str())
        && symbol
            .declaration
            .as_ref()
            .is_some_and(|declaration| declaration.file.contains("/node_modules/@types/node/"))
}

/// Whether `symbol` is a type of the TypeScript lib.
fn is_of_lib(symbol: &TsSymbolRef) -> bool {
    symbol
        .declaration
        .as_ref()
        .is_some_and(|declaration| is_lib_file(&declaration.file))
}

/// The type arguments a re-spelling of the lib iterator type `symbol` states:
/// `type_arguments` without the trailing `any`s.
///
/// The lib declares `TReturn` and `TNext` of `Iterator`, `IterableIterator`,
/// `IteratorObject` and `IteratorResult` with the default `any`, so the
/// checker's `IteratorResult<number, any>` is the source's
/// `IteratorResult<number>`. Spelled with its `any`, the annotation would
/// erase where the source's spelling reads the open default as `undefined`
/// (`ty/annotations/type_references.rs`, `docs/design/iterator-protocol.md`).
fn lib_iterator_arguments<'a>(
    symbol: &TsSymbolRef,
    type_arguments: &'a [TsTypeId],
    facts: &TsTypeFacts,
) -> &'a [TsTypeId] {
    let lib_iterator = matches!(
        symbol.name.as_str(),
        "Iterator" | "IterableIterator" | "IteratorObject" | "IteratorResult"
    ) && is_of_lib(symbol);
    if !lib_iterator {
        return type_arguments;
    }
    let mut kept = type_arguments.len();
    while kept > 1
        && matches!(
            type_arguments
                .get(kept - 1)
                .and_then(|id| facts.types.get(*id))
                .map(|ty| &ty.kind),
            Some(TsTypeKind::Any)
        )
    {
        kept -= 1;
    }
    type_arguments.get(..kept).unwrap_or(type_arguments)
}

/// A TypeScript string literal type spelling `text`.
fn string_literal(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if other.is_control() => {
                let _ = write!(out, "\\u{{{:x}}}", u32::from(other));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// A number literal type spelling `value`; non-finite numbers have none.
fn number_literal(value: f64) -> Option<String> {
    value.is_finite().then(|| {
        if value < 0.0_f64 {
            format!("({value})")
        } else {
            value.to_string()
        }
    })
}

/// Whether the checker type `id` is a primitive: a string, number, boolean or
/// bigint, a literal of one, a string-valued operator ([`string_valued`]), or
/// a union of those (`depth` bounds the walk).
fn checker_type_is_primitive(facts: &TsTypeFacts, id: TsTypeId, depth: usize) -> bool {
    match facts.types.get(id).map(|ty| &ty.kind) {
        Some(
            TsTypeKind::String
            | TsTypeKind::Number
            | TsTypeKind::Boolean
            | TsTypeKind::BigInt
            | TsTypeKind::StringLiteral(_)
            | TsTypeKind::NumberLiteral(_)
            | TsTypeKind::BooleanLiteral(_)
            | TsTypeKind::BigIntLiteral(_),
        ) => true,
        Some(kind @ TsTypeKind::Deferred(_)) => string_valued(kind).is_some(),
        Some(TsTypeKind::Union { members, .. }) if depth < 4 => members
            .iter()
            .all(|member| checker_type_is_primitive(facts, *member, depth + 1)),
        _ => false,
    }
}

/// Whether `object` is the empty object type: no property and no call,
/// construct or index signature (what the checker gives an empty object
/// literal, and what a source `{}` type annotation spells).
fn is_empty_object(object: &TsObjectType) -> bool {
    object.properties.is_empty()
        && object.call_signatures.is_empty()
        && object.construct_signatures.is_empty()
        && object.index_signatures.is_empty()
}

/// Whether `signature` returns its parameter typed `parameter` merged with
/// more: an intersection one of whose members is that very type
/// (`assign<T, U>(target: T, source: U): T & U`, `defaults(obj: T, ..): T &
/// D`). Such a callee adds keys to the object it is handed.
fn signature_extends_parameter(
    facts: &TsTypeFacts,
    signature: &TsSignature,
    parameter: TsTypeId,
) -> bool {
    matches!(
        facts.types.get(signature.return_type).map(|ty| &ty.kind),
        Some(TsTypeKind::Intersection(members)) if members.len() > 1 && members.contains(&parameter)
    )
}

/// What a callee returning its argument merged with more may write into it
/// ([`ModuleBuilder::checker_merged_keys`]), from the least to the most it
/// asks of the literal's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum MergedKeys {
    /// Only keys the argument declares, at their declared types, and new keys
    /// whose values are of a type some declared key holds.
    Fit,
    /// Also new keys whose values are of a type no declared key holds.
    AddOther,
    /// A declared key at another type.
    Widen,
    /// Keys the checker does not list.
    Unlisted,
}

/// The value `function` answers, when its body is one `return`.
fn sole_answer<'ast>(function: &'ast Function<'ast>) -> Option<&'ast Expression<'ast>> {
    let [Statement::ReturnStatement(only)] = function.body.as_deref()?.statements.as_slice() else {
        return None;
    };
    only.argument.as_ref()
}
