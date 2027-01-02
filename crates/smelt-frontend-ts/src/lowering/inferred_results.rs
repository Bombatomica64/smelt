//! What a function answers whose result type is not written.
//!
//! `people.map((p) => { const n = ..; return { p, n }; })` says nowhere what its
//! rows are. The checker knows: `{ p: Person; n: number }`. A written result type
//! makes the rows that struct, and so does the inferred one.
//!
//! # The rule
//!
//! Where a function has neither a written result type nor one its place gives it (the
//! signature of a parameter, the annotation of a constant), and the checker infers one
//! that holds a plain record (an object type with named properties only), that type is
//! the function's, exactly as if it were written there. The place comes first, also
//! where the function goes there by its name (`TsTypeFacts::placed_result`): a literal
//! built as another record than the place's is converted on the way, and one object
//! becomes two.
//!
//! The type is declined, and the function keeps the result its body gives it, where a
//! written one could not be read back from the checker's answer
//! ([`records_are_known`]):
//!
//! - two returns differ in their keys. TypeScript spells `{ a: number } | { a: number;
//!   b: string }` as `{ a: number; b?: undefined } | { a: number; b: string }`: no one
//!   return has that type, and a struct cannot tell the `b` a return left out from one
//!   that is `undefined`;
//! - an object it answers has its keys in another order than the type (`{ a, b }` in one
//!   return and `{ b, a }` in the other are one type), or in an order only the run
//!   knows ([`answers`]): a struct lists its keys in one order;
//! - it is a member of a class, and one of that name in a class with a base answers other
//!   keys: a call through the base takes either, and one struct cannot hold both;
//! - a record stands beside a value of a declared type with its properties: to hold both,
//!   one of the two would be copied;
//! - a part names a type parameter, of a class or of a function around this one: a record
//!   with type arguments is copied into a slot of type `unknown`
//!   (`smelt-codegen-rust/src/emitter/live_view.rs`), and a write to either is lost;
//! - a part has no name here (see `checker_types`), or the checker cut it off.
//!
//! What is done to the object afterwards does not matter to the rule: a key that the
//! type does not declare, written through `any`, `Object.assign` or a second name, goes
//! into the same object whether its type was written or inferred.

mod answers;

use oxc::ast::ast::Function;
use smelt_hir::{Type, TypeId};
use smelt_ts_model::model::TsSymbolRef;
use smelt_ts_model::{TsTypeFacts, TsTypeId, TsTypeKind};

use super::ModuleBuilder;
use super::checker_types::checker_type_children;
use crate::declared_types::is_lib_file;

#[expect(
    clippy::redundant_pub_crate,
    reason = "the crate's context holds it; `pub` here would be an unreachable_pub"
)]
pub(crate) use self::answers::InferredAnswers;

/// How deep the walks over a checker type go.
const MAX_DEPTH: usize = 12;

impl ModuleBuilder<'_> {
    /// The inferred result of the function the checker types at `start..end`, where it
    /// holds a plain record (see the module docs). An `async` function's is the promise.
    /// A getter is typed at its name, as what reading it gives.
    pub(in crate::lowering) fn inferred_record_result(
        &mut self,
        start: u32,
        end: u32,
    ) -> Option<TypeId> {
        let facts = self.ts_facts?;
        if let Some(placed) = facts.placed_result(&self.path, start, end)
            && let Some(result) = self.checker_type_spelled(placed)
        {
            return Some(result);
        }
        let returned = if self
            .ctx
            .inferred_answers
            .is_getter(&self.module_key, (start, end))
        {
            facts.type_id_at(&self.path, start, end)?
        } else {
            self.checker_single_return(start, end)?
        };
        let taken = holds_record(facts, returned, 0)
            && records_are_known(facts, returned, 0)
            && self.ctx.inferred_answers.keep_order(
                facts,
                (&self.module_key, &self.path),
                (start, end),
                returned,
            );
        taken
            .then(|| self.checker_answer_spelled(returned, start, end, true))
            .flatten()
            .filter(|result| !self.type_mentions_type_param(*result))
    }

    /// The record in `result`, a result type: itself, or what a promise of it gives or
    /// what is there when it is not absent.
    pub(in crate::lowering) fn answered_record(&self, result: TypeId) -> Option<TypeId> {
        match self.ctx.krate.types.get(result)? {
            Type::Future(inner) | Type::Optional(inner, _) => self.answered_record(*inner),
            Type::Class { .. } => Some(result),
            _ => None,
        }
    }

    /// [`Self::inferred_record_result`] of the declaration `function`, which the checker
    /// types at itself or at its name. A generator's own rule types what it yields
    /// (`inferred_generator_type`).
    pub(in crate::lowering) fn declared_record_result(
        &mut self,
        function: &Function<'_>,
    ) -> Option<TypeId> {
        if function.generator {
            return None;
        }
        self.inferred_record_result(function.span.start, function.span.end)
            .or_else(|| {
                let name = function.id.as_ref()?.span;
                self.inferred_record_result(name.start, name.end)
            })
    }
}

/// Whether the checker type `id` is an object type no declaration names, or holds one
/// as what a promise or a container of the library has, as an item or as an arm.
fn holds_record(facts: &TsTypeFacts, id: TsTypeId, depth: usize) -> bool {
    let Some(ty) = facts.types.get(id).filter(|_| depth <= MAX_DEPTH) else {
        return false;
    };
    let holds = match &ty.kind {
        TsTypeKind::Object(object) => {
            return ty.alias.is_none()
                && !object.properties.is_empty()
                && object.call_signatures.is_empty()
                && object.construct_signatures.is_empty()
                && object.index_signatures.is_empty();
        }
        TsTypeKind::Named { symbol, .. } => is_of_library(symbol),
        TsTypeKind::Union { .. } | TsTypeKind::Array { .. } | TsTypeKind::Tuple { .. } => true,
        _ => false,
    };
    holds
        && checker_type_children(facts, id)
            .into_iter()
            .any(|part| holds_record(facts, part, depth + 1))
}

/// Whether the library declares `symbol`.
fn is_of_library(symbol: &TsSymbolRef) -> bool {
    symbol
        .declaration
        .as_ref()
        .is_some_and(|declaration| is_lib_file(&declaration.file))
}

/// Whether every record in the checker type `id` has one set of keys, in one order.
fn records_are_known(facts: &TsTypeFacts, id: TsTypeId, depth: usize) -> bool {
    let Some(ty) = facts.types.get(id).filter(|_| depth <= MAX_DEPTH) else {
        return false;
    };
    let known = match &ty.kind {
        // The object type of a declaration is what it says.
        TsTypeKind::Object(_) if ty.alias.is_some() => return true,
        TsTypeKind::Object(object) => {
            !object.keys_vary
                && object.properties.iter().all(|property| {
                    let held = facts.types.get(property.ty).map(|held| &held.kind);
                    let never = matches!(held, Some(TsTypeKind::Undefined | TsTypeKind::Never));
                    !property.optional || !never
                })
        }
        TsTypeKind::Union { members, .. } => {
            let records = members.iter().filter(|member| {
                facts.types.get(**member).is_some_and(|arm| {
                    arm.alias.is_none() && matches!(arm.kind, TsTypeKind::Object(_))
                })
            });
            records.count() < 2
        }
        _ => true,
    };
    known
        && checker_type_children(facts, id)
            .into_iter()
            .all(|part| records_are_known(facts, part, depth + 1))
}
