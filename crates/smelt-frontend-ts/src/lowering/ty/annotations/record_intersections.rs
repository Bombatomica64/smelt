//! An intersection of records is the record that extends them all.
//!
//! `type Both = Left & Right` describes an object with the properties of both,
//! which is what `interface Both extends Left, Right {}` describes, so both go
//! through one combination of parents ([`ModuleBuilder::inherit_members`]) and
//! become a struct. A value of it is then seen as a `Left` or as a `Right`
//! through a view of the same object, and a write through the view reaches it.
//! Any other representation is built by copying the object, and loses the write.
//!
//! The rules, on lowered types:
//!
//! * The struct has the properties of the members in the order they are written,
//!   and is named by its structure (`decls::anonymous_record`), so every spelling
//!   of one intersection, the checker's included, is one Rust type. When one of
//!   the members declares exactly those properties the intersection is that
//!   member: `Animal & Dog`, with `Dog extends Animal`, is `Dog`.
//! * A property of several members has the intersection of its types. It may be
//!   absent only when it may be in all of them.
//! * When a literal type makes a property `never`, no value has the type and the
//!   whole intersection is `never`, as TypeScript has it: `{ k: "a" } & { k:
//!   "b" }`. Without a literal (`{ v: string } & { v: number }`) only the
//!   property is.
//! * A union distributes: `(A | B) & C` is `A & C | B & C`, without the arms
//!   that are `never`, so `Shape & { kind: "circle" }` is the circle.
//!
//! A record is a type lowered to an interface of properties and methods. A class,
//! a type parameter, a dictionary, or a callable object is none, and an
//! intersection with one keeps its other lowerings.
//!
//! An intersection of two recursive records holds itself: with `interface A {
//! next: A }` and `interface B { next: B }`, the `next` of `A & B` is an
//! `A & B`. The struct of the outer one is then named by its members, which are
//! known before its properties are. One written inside a recursive alias is
//! named by its declaration (`crate::recursive_aliases`).

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use oxc::ast::ast::{TSIntersectionType, TSType};
use oxc::span::Span as SourceSpan;
use smelt_hir::type_normalize::{peel_optional, rebuild_optional};
use smelt_hir::{
    Absence, ErasureReason, Field, FieldDecodeFacts, Literal, Span, Symbol, SynthesizedName, Type,
    TypeId,
};

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::decls::anonymous_record::RecursiveRecord;
use crate::lowering::decls::types_iface::StructuralMembers;

/// An intersection of records whose properties are being combined.
#[derive(Debug)]
pub(in crate::lowering) struct OpenIntersection {
    /// The records, in order.
    records: Vec<TypeId>,
    /// The struct a property that is this same intersection refers to.
    ty: TypeId,
    /// Whether one did.
    is_recursive: bool,
}

/// What a property that several records declare comes to.
struct SharedProperty {
    /// Its type, the absent values it admits included.
    ty: TypeId,
    /// The literals it admits; empty when its type is not a union of them.
    literals: Vec<Literal>,
    /// Whether it leaves no value to the whole object.
    is_impossible: bool,
}

impl ModuleBuilder<'_> {
    /// The record an intersection written in the source is; `None` when one of
    /// its members is no record, nor a union of records.
    pub(super) fn record_intersection(
        &mut self,
        intersection: &TSIntersectionType<'_>,
    ) -> Result<Option<TypeId>, SmeltError> {
        let erasures_before = self.ctx.krate.erasures.len();
        let mut members = Vec::new();
        for member in &intersection.types {
            // Every object is a `{}`.
            if matches!(member.without_parenthesized(), TSType::TSTypeLiteral(literal) if literal.members.is_empty())
            {
                continue;
            }
            let ty = self.ts_type_to_hir(member)?;
            if !self.is_record_or_union(ty) {
                // The caller lowers the members itself, and records what is
                // erased in them.
                self.ctx.krate.erasures.truncate(erasures_before);
                return Ok(None);
            }
            members.push(ty);
        }
        if members.len() < 2 {
            self.ctx.krate.erasures.truncate(erasures_before);
            return Ok(None);
        }
        self.intersection_of_records(&members, Some(intersection.span))
            .map(Some)
    }

    /// The intersection of `members`, each a record or a union of records and
    /// absent values. `written` is where the source writes it.
    fn intersection_of_records(
        &mut self,
        members: &[TypeId],
        written: Option<SourceSpan>,
    ) -> Result<TypeId, SmeltError> {
        let mut choices: Vec<Vec<TypeId>> = vec![Vec::new()];
        for member in members {
            let arms = self.flatten_union_member_types(*member);
            choices = choices
                .iter()
                .flat_map(|chosen| {
                    arms.iter().map(move |arm| {
                        let mut chosen = chosen.clone();
                        if !chosen.contains(arm) {
                            chosen.push(*arm);
                        }
                        chosen
                    })
                })
                .collect();
        }
        let mut arms = Vec::new();
        for chosen in choices {
            let arm = match chosen.as_slice() {
                [single] => *single,
                // An absent value is no object, and no other absent value.
                several if several.iter().any(|ty| self.absence_of(*ty).is_some()) => continue,
                several => {
                    let declared =
                        written.and_then(|span| self.recursive_record_at(span, arms.len()));
                    self.combined_record(several, declared.as_ref())?
                }
            };
            if !matches!(self.ctx.krate.types.get(arm), Some(Type::Never)) && !arms.contains(&arm) {
                arms.push(arm);
            }
        }
        Ok(match arms.as_slice() {
            [] => self.ctx.krate.types.intern(Type::Never),
            [single] => *single,
            _ => self.union_of_member_types(&arms),
        })
    }

    /// The record with the properties of all of `records`, two or more.
    /// `declared` names it when it lies on the cycle of a recursive alias.
    fn combined_record(
        &mut self,
        records: &[TypeId],
        declared: Option<&RecursiveRecord>,
    ) -> Result<TypeId, SmeltError> {
        if let Some(open) = self
            .open_intersections
            .iter_mut()
            .find(|open| open.records == records)
        {
            open.is_recursive = true;
            return Ok(open.ty);
        }
        // The same records with other type arguments: a recursion through a
        // growing type argument describes endlessly many types.
        let names = self.class_names(records);
        if self
            .open_intersections
            .iter()
            .any(|open| self.class_names(&open.records) == names)
        {
            return Ok(self.erase(ErasureReason::TypeLevel));
        }
        let by_members = self.record_named_by_members(records);
        let name = self.intern_synthesized_type_name(&by_members.name);
        let args = self
            .type_params_of(records)
            .into_iter()
            .map(|param| self.ctx.krate.types.intern(Type::TypeParam { name: param }))
            .collect();
        let ty = self.ctx.krate.types.intern(Type::Class { name, args });
        self.open_intersections.push(OpenIntersection {
            records: records.to_vec(),
            ty,
            is_recursive: false,
        });
        let combined = self.combined_members(records);
        let is_recursive = self
            .open_intersections
            .pop()
            .is_some_and(|open| open.is_recursive);
        let Some(members) = combined? else {
            return Ok(self.ctx.krate.types.intern(Type::Never));
        };
        if is_recursive {
            return Ok(self.declare_recursive_record(&by_members, members));
        }
        if let Some(whole) = self.record_with_members(records, &members)? {
            return Ok(whole);
        }
        Ok(match declared {
            Some(declared) => self.declare_recursive_record(declared, members),
            None => self.mint_structural_record(members),
        })
    }

    /// The name of the intersection of `records` made of theirs, and the type
    /// parameters they mention.
    fn record_named_by_members(&self, records: &[TypeId]) -> RecursiveRecord {
        // As the records are spelled: a `TypeId` counts the types lowered before,
        // so an edit elsewhere would rename the struct.
        let mut hasher = DefaultHasher::new();
        "&".hash(&mut hasher);
        for record in records {
            self.hash_spelling(*record, &mut hasher);
        }
        RecursiveRecord {
            name: SynthesizedName::new(format!("SmeltRecord{:016x}", hasher.finish())),
            params: self
                .type_params_of(records)
                .into_iter()
                .filter_map(|name| {
                    crate::lowering::support::source_spelling(&self.ctx.krate, name)
                        .map(str::to_owned)
                })
                .collect(),
        }
    }

    /// Add `ty` to `hasher` without any id: what each of its types says of
    /// itself, a name as its text, then the types it is made of. Two types
    /// differ here whenever they are two (`Box<null>` and `Box<undefined>`, which
    /// the text of a type does not tell apart).
    ///
    /// A union that is part of itself is walked once, so what holds it says its
    /// name too.
    pub(in crate::lowering) fn hash_spelling(&self, ty: TypeId, hasher: &mut DefaultHasher) {
        let types = &self.ctx.krate.types;
        let text = |name: Symbol| self.ctx.krate.symbols.get(name);
        types.for_each_part(ty, |_, shape| {
            match shape {
                Type::Class { name, .. } | Type::TypeParam { name } => {
                    std::mem::discriminant(shape).hash(hasher);
                    text(*name).hash(hasher);
                }
                Type::Function(function) if !function.type_params.is_empty() => {
                    for name in &function.type_params {
                        text(*name).hash(hasher);
                    }
                    let mut unnamed = function.clone();
                    unnamed.type_params.clear();
                    Type::Function(unnamed)
                        .try_map_children(&mut |_| Some(TypeId(0)))
                        .hash(hasher);
                }
                other => other
                    .try_map_children(&mut |_| Some(TypeId(0)))
                    .hash(hasher),
            }
            shape.children().count().hash(hasher);
            for name in shape
                .children()
                .filter_map(|part| types.recursion_name(part))
            {
                text(name).hash(hasher);
            }
        });
    }

    /// The type parameters `records` mention, in the order they do.
    fn type_params_of(&self, records: &[TypeId]) -> Vec<Symbol> {
        let mut mentioned = Vec::new();
        for record in records {
            self.collect_type_params(*record, &mut mentioned);
        }
        mentioned
    }

    /// The members of an interface that extends `records` and declares nothing
    /// itself; `None` when no value has them.
    fn combined_members(
        &mut self,
        records: &[TypeId],
    ) -> Result<Option<StructuralMembers>, SmeltError> {
        let span = self.span(0, 0);
        let mut members = StructuralMembers::default();
        let mut slots = HashMap::new();
        for record in records {
            let Some(Type::Class { name, args }) = self.ctx.krate.types.get(*record).cloned()
            else {
                continue;
            };
            if !self.inherit_members((&mut members, &mut slots), name, &args, span)? {
                return Ok(None);
            }
        }
        Ok(Some(members))
    }

    /// Add to `members` those of the interface `parent`, with its type
    /// parameters bound to `args`: what `extends` does, and an intersection.
    ///
    /// A member there already keeps its place and takes the intersection of both
    /// types. `slots` has the place of each: a search per member makes a long
    /// `extends` chain cubic. `false` when that leaves the whole object no value.
    pub(in crate::lowering) fn inherit_members(
        &mut self,
        (members, slots): (&mut StructuralMembers, &mut HashMap<Symbol, usize>),
        parent: Symbol,
        args: &[TypeId],
        span: Span,
    ) -> Result<bool, SmeltError> {
        let Some(interface) = self.find_interface(parent).cloned() else {
            return Ok(true);
        };
        let substitutions = self.type_argument_substitution(&interface.type_params, args, span)?;
        let mut is_possible = true;
        // The members that are in the result as this parent declares them.
        let mut kept = HashSet::new();
        for field in self.substituted_fields(&interface.fields, &substitutions) {
            let facts = decode_facts_of(&interface.decode_facts, field.name);
            let Some(known) = slots.get(&field.name).copied() else {
                kept.insert(field.name);
                slots.insert(field.name, members.fields.len());
                members.decode_facts.extend(facts.cloned());
                members.fields.push(field);
                continue;
            };
            let Some(before) = members.fields.get(known).cloned() else {
                continue;
            };
            let facts_before = decode_facts_of(&members.decode_facts, field.name).cloned();
            let shared = self.shared_property((&before, facts_before.as_ref()), (&field, facts))?;
            is_possible &= !shared.is_impossible;
            if shared.ty == field.ty {
                kept.insert(field.name);
            }
            if shared.ty != before.ty {
                members.methods.retain(|method| method.name != field.name);
            }
            if facts_before.is_some() || facts.is_some() {
                let (_, may_be_absent, admits_null) = self.absences(shared.ty);
                members
                    .decode_facts
                    .retain(|known_facts| known_facts.name != field.name);
                members.decode_facts.push(FieldDecodeFacts {
                    name: field.name,
                    may_be_absent,
                    admits_null,
                    literals: shared.literals,
                });
            }
            if let Some(slot) = members.fields.get_mut(known) {
                slot.ty = shared.ty;
                slot.optional &= field.optional;
            }
        }
        if let Some(index) = interface.index {
            members.index = Some(self.substitute_type_params(index, &substitutions));
        }
        for method in self.substituted_methods(&interface.methods, &substitutions) {
            if kept.contains(&method.name)
                && !members
                    .methods
                    .iter()
                    .any(|known| known.name == method.name)
            {
                members.methods.push(method);
            }
        }
        Ok(is_possible)
    }

    /// The interface an `extends` clause at `span` names, when `name` is an alias
    /// of a record (`type Both = Left & Right`); `name` and `args` otherwise.
    pub(in crate::lowering) fn record_named_by_alias(
        &mut self,
        name: Symbol,
        args: Vec<TypeId>,
        span: SourceSpan,
    ) -> Result<(Symbol, Vec<TypeId>), SmeltError> {
        if self.find_interface(name).is_some() {
            return Ok((name, args));
        }
        let Some(alias) = self.find_type_alias(name).cloned() else {
            return Ok((name, args));
        };
        let place = self.span(span.start, span.end);
        let substitutions = self.type_argument_substitution(&alias.type_params, &args, place)?;
        let named = self.substitute_type_params(alias.ty, &substitutions);
        Ok(match self.ctx.krate.types.get(named).cloned() {
            Some(Type::Class {
                name: record,
                args: record_args,
            }) if self.is_record(named) => (record, record_args),
            _ => (name, args),
        })
    }

    /// What a property comes to that is declared twice, each time with what its
    /// declaration says beyond its storage.
    fn shared_property(
        &mut self,
        (left, left_facts): (&Field, Option<&FieldDecodeFacts>),
        (right, right_facts): (&Field, Option<&FieldDecodeFacts>),
    ) -> Result<SharedProperty, SmeltError> {
        let (left_ty, left_undefined, left_null) = self.absences(left.ty);
        let (right_ty, right_undefined, right_null) = self.absences(right.ty);
        let undefined = left_undefined && right_undefined;
        let null = left_null && right_null;
        let left_literals = left_facts.map_or(&[][..], |facts| &facts.literals);
        let right_literals = right_facts.map_or(&[][..], |facts| &facts.literals);
        let mut value = match (left_ty, right_ty) {
            (Some(left_ty), Some(right_ty)) => Some(self.shared_type(left_ty, right_ty)?),
            // One of them has no other value than the absent ones.
            _ => None,
        };
        let has_literals = !left_literals.is_empty() || !right_literals.is_empty();
        let literals: Vec<Literal> = match (left_literals, right_literals) {
            ([], one) | (one, []) => one.to_vec(),
            (some, others) => some
                .iter()
                .filter(|literal| others.contains(literal))
                .cloned()
                .collect(),
        }
        .into_iter()
        .filter(|literal| value.is_some_and(|held| self.type_holds_literal(held, literal)))
        .collect();
        if has_literals && literals.is_empty() {
            value = None;
        }
        if value.is_some_and(|ty| matches!(self.ctx.krate.types.get(ty), Some(Type::Never))) {
            value = None;
        }
        let types = &mut self.ctx.krate.types;
        let ty = match (value, undefined, null) {
            (Some(ty), ..) => rebuild_optional(types, ty, undefined, null),
            (None, true, false) => types.intern(Type::UNDEFINED),
            (None, _, true) => {
                let base = types.intern(Type::NULL);
                rebuild_optional(types, base, undefined, true)
            }
            (None, false, false) => types.intern(Type::Never),
        };
        // `null`, `undefined` and `boolean` are unions of literals too.
        let is_literal = |side: Option<TypeId>| {
            side.is_none_or(|held| matches!(self.ctx.krate.types.get(held), Some(Type::Bool)))
        };
        let is_never = |held: TypeId| matches!(self.ctx.krate.types.get(held), Some(Type::Never));
        Ok(SharedProperty {
            ty,
            is_impossible: is_never(ty)
                && !is_never(left.ty)
                && !is_never(right.ty)
                && (has_literals || is_literal(left_ty) || is_literal(right_ty)),
            literals,
        })
    }

    /// `ty` without the absent values it admits, `None` when it has no other,
    /// and whether it admits `undefined` and `null`.
    fn absences(&self, ty: TypeId) -> (Option<TypeId>, bool, bool) {
        let (base, undefined, null) = peel_optional(&self.ctx.krate.types, ty);
        match self.absence_of(base) {
            Some(Absence::Undefined) => (None, true, null),
            Some(Absence::Null | Absence::Declined) => (None, undefined, true),
            None => (Some(base), undefined, null),
        }
    }

    /// Which absent value `ty` is, when it is one.
    fn absence_of(&self, ty: TypeId) -> Option<Absence> {
        match self.ctx.krate.types.get(ty) {
            Some(Type::None(absence)) => Some(*absence),
            _ => None,
        }
    }

    /// Whether `literal` is a value of `ty`, one of the types literals have or a
    /// union of them.
    fn type_holds_literal(&self, ty: TypeId, literal: &Literal) -> bool {
        match (self.ctx.krate.types.get(ty), literal) {
            (Some(Type::Union(arms)), _) => arms
                .iter()
                .any(|arm| self.type_holds_literal(*arm, literal)),
            (Some(Type::String), Literal::String(_) | Literal::StringUnits(_))
            | (Some(Type::Float | Type::Int), Literal::Float(_) | Literal::Int(_))
            | (Some(Type::Bool), Literal::Bool(_))
            | (Some(Type::BigInt), Literal::BigInt(_)) => true,
            _ => false,
        }
    }

    /// The intersection of the types of one property, neither of which admits
    /// an absent value.
    fn shared_type(&mut self, left: TypeId, right: TypeId) -> Result<TypeId, SmeltError> {
        if left == right {
            return Ok(left);
        }
        if self.is_record_or_union(left) && self.is_record_or_union(right) {
            return self.intersection_of_records(&[left, right], None);
        }
        let types = &self.ctx.krate.types;
        let (Some(left_kind), Some(right_kind)) = (types.get(left), types.get(right)) else {
            return Ok(self.erase(ErasureReason::TypeLevel));
        };
        match (left_kind, right_kind) {
            (Type::Never, _) | (Type::Int, Type::Float) => Ok(left),
            (_, Type::Never) | (Type::Float, Type::Int) => Ok(right),
            (Type::Union(_), _) | (_, Type::Union(_)) => {
                let left_arms = self.flatten_union_member_types(left);
                let right_arms = self.flatten_union_member_types(right);
                let mut shared = Vec::new();
                for left_arm in left_arms {
                    for right_arm in &right_arms {
                        let arm = self.shared_type(left_arm, *right_arm)?;
                        if !matches!(self.ctx.krate.types.get(arm), Some(Type::Never))
                            && !shared.contains(&arm)
                        {
                            shared.push(arm);
                        }
                    }
                }
                Ok(match shared.as_slice() {
                    [] => self.ctx.krate.types.intern(Type::Never),
                    _ => self.union_of_member_types(&shared),
                })
            }
            (Type::Function(left_signature), Type::Function(right_signature)) => {
                // A function of both types is one with both signatures.
                let signatures = [left_signature.clone(), right_signature.clone()];
                Ok(self
                    .overloaded_call_signature_slot_type(&signatures)
                    .unwrap_or(left))
            }
            (left_kind, right_kind) if is_primitive(left_kind) && is_primitive(right_kind) => {
                Ok(self.ctx.krate.types.intern(Type::Never))
            }
            _ => Ok(self.erase(ErasureReason::TypeLevel)),
        }
    }

    /// The one of `records` that declares exactly `members`.
    fn record_with_members(
        &mut self,
        records: &[TypeId],
        members: &StructuralMembers,
    ) -> Result<Option<TypeId>, SmeltError> {
        for record in records {
            let Some(own) = self.combined_members(&[*record])? else {
                continue;
            };
            let is_same = own.fields.len() == members.fields.len()
                && own
                    .fields
                    .iter()
                    .zip(&members.fields)
                    .all(|(own_field, field)| {
                        own_field.name == field.name
                            && own_field.ty == field.ty
                            && own_field.optional == field.optional
                            && literals_of(&own.decode_facts, field.name)
                                == literals_of(&members.decode_facts, field.name)
                    });
            if is_same {
                return Ok(Some(*record));
            }
        }
        Ok(None)
    }

    /// Whether `ty` is a record, or a union with a record of records and absent
    /// values.
    pub(in crate::lowering) fn is_record_or_union(&mut self, ty: TypeId) -> bool {
        let arms = self.flatten_union_member_types(ty);
        arms.iter().any(|arm| self.is_record(*arm))
            && arms
                .iter()
                .all(|arm| self.is_record(*arm) || self.absence_of(*arm).is_some())
    }

    /// Whether `ty` is an interface of properties and methods, its parents
    /// included.
    pub(in crate::lowering) fn is_record(&self, ty: TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        self.stdlib_class_of_type(ty).is_none() && self.is_record_interface(*name)
    }

    /// Whether `name` is an interface of properties and methods, its parents
    /// included.
    fn is_record_interface(&self, name: Symbol) -> bool {
        // An intersection being combined is one before it is declared.
        if self.open_intersections.iter().any(|open| {
            matches!(self.ctx.krate.types.get(open.ty), Some(Type::Class { name: known, .. }) if *known == name)
        }) {
            return true;
        }
        if self.is_program_class(name) {
            return false;
        }
        let Some(interface) = self.find_interface(name) else {
            return false;
        };
        let has_signatures = |signatures: Option<&Vec<smelt_hir::FunctionType>>| {
            signatures.is_some_and(|all| !all.is_empty())
        };
        self.interfaces.index_value(name).is_none()
            && !self.classes.is_array_like(name)
            && !has_signatures(self.interfaces.call_signatures(name))
            && !has_signatures(self.interfaces.construct_signatures(name))
            && interface
                .extends
                .iter()
                .all(|heritage| self.is_record_interface(heritage.parent))
    }

    /// The names of `records`.
    fn class_names(&self, records: &[TypeId]) -> Vec<Symbol> {
        records
            .iter()
            .filter_map(|record| match self.ctx.krate.types.get(*record) {
                Some(Type::Class { name, .. }) => Some(*name),
                _ => None,
            })
            .collect()
    }
}

/// What `facts` says of the property `name`.
fn decode_facts_of(facts: &[FieldDecodeFacts], name: Symbol) -> Option<&FieldDecodeFacts> {
    facts.iter().find(|facts| facts.name == name)
}

/// The literals `facts` lists for the property `name`.
fn literals_of(facts: &[FieldDecodeFacts], name: Symbol) -> &[Literal] {
    decode_facts_of(facts, name).map_or(&[], |facts| &facts.literals)
}

/// Whether the values of `ty` are of one primitive type, so that no value is of
/// two different ones.
const fn is_primitive(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Bool
            | Type::Int
            | Type::Float
            | Type::String
            | Type::BigInt
            | Type::Symbol
            | Type::None(_)
    )
}
