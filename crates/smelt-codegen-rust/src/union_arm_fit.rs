//! Which arm of a union a value of another type enters.
//!
//! TypeScript assigns `{ k: "s"; w: string }` to
//! `{ k: "n"; v: number } | { k: "s"; w: string; extra?: number }` because the
//! second arm accepts it. Generated Rust stores the two as different structs,
//! so the conversion has to name that arm.
//!
//! # Requirements
//!
//! - An arm fits a value when TypeScript assigns the value's type to it. For an
//!   object type: every property the arm requires is there, each at a type that
//!   fits, and a literal-typed property (`k: "s"`) admits the value's literals.
//! - Of several arms that fit, the one declaring most of the value's
//!   properties is taken, so the fewest are out of reach of a later
//!   `"name" in value`; then the first.
//! - A value whose literal-typed property spans several arms (`k: "a" | "b"`
//!   into `{ k: "a" } | { k: "b" }`) enters the one its run-time value names:
//!   the arm then carries [`LiteralTest`]s.
//! - An arm that does not fit is one the program narrowed away.
//!
//! `crate::structural_views` plans the shared objects by this answer, and the
//! emitter (`emitter::union`) converts by it where the value stays the object it
//! is. Where it could only enter as a copy, the emitted arm throws: a copy would
//! lose the writes made through it.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-internal module: `pub(crate)` states the visibility the items really have"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{FunctionType, Literal, Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField};

/// A run-time condition on an arm: the value's property `field`, stored at
/// `ty`, is one of `literals`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LiteralTest {
    /// The property of the value.
    pub(crate) field: Symbol,
    /// The type the value stores it at.
    pub(crate) ty: TypeId,
    /// The literals the arm admits.
    pub(crate) literals: Vec<Literal>,
}

/// An arm a value fits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ArmFit {
    /// The arm's index in the union.
    pub(crate) index: usize,
    /// The arm's type.
    pub(crate) arm: TypeId,
    /// What the value has to hold at run time; empty when its type settles it.
    pub(crate) tests: Vec<LiteralTest>,
}

/// The arms of `arms` a value of type `source` enters, in the order they are
/// tried: each has [`ArmFit::tests`], except the last where every value left
/// fits it. Empty when none fits.
pub(crate) fn fitting_arms(mir: &Mir, source: TypeId, arms: &[TypeId]) -> Vec<ArmFit> {
    let mut found: Vec<(usize, ArmFit)> = arms
        .iter()
        .enumerate()
        .filter_map(|(index, arm)| {
            let tests = Fitting::new(mir).arm(source, *arm)?;
            let fit = ArmFit {
                index,
                arm: *arm,
                tests,
            };
            Some((shared_properties(mir, source, *arm), fit))
        })
        .collect();
    found.sort_by_key(|(shared, fit)| (std::cmp::Reverse(*shared), fit.index));
    let settled = found.iter().position(|(_, fit)| fit.tests.is_empty());
    if let Some(last) = settled {
        found.truncate(last.saturating_add(1));
    }
    let mut fits: Vec<ArmFit> = found.into_iter().map(|(_, fit)| fit).collect();
    if covers_every_literal(mir, source, &fits)
        && let Some(last) = fits.last_mut()
    {
        last.tests.clear();
    }
    fits
}

/// Whether `fits` are told apart by one property of `source` and take each
/// literal it can hold between them: what the others leave is the last one's.
fn covers_every_literal(mir: &Mir, source: TypeId, fits: &[ArmFit]) -> bool {
    let Some([first]) = fits.first().map(|fit| fit.tests.as_slice()) else {
        return false;
    };
    let mut admitted = Vec::new();
    for fit in fits {
        match fit.tests.as_slice() {
            [test] if test.field == first.field => admitted.extend(&test.literals),
            _ => return false,
        }
    }
    held_literals(mir, source, first.field, first.ty)
        .is_some_and(|held| held.iter().all(|value| admitted.contains(&value)))
}

/// The literals the property `field` of `source`, stored at `ty`, can hold,
/// when they are finitely many.
fn held_literals(mir: &Mir, source: TypeId, field: Symbol, ty: TypeId) -> Option<Vec<Literal>> {
    if let Some(literals) = property_literals(mir, source, field) {
        return Some(literals.to_vec());
    }
    matches!(mir.types.get(ty), Some(Type::Bool))
        .then(|| vec![Literal::Bool(true), Literal::Bool(false)])
}

/// How many properties of `source` the arm `arm` declares.
fn shared_properties(mir: &Mir, source: TypeId, arm: TypeId) -> usize {
    let declared: HashSet<Symbol> = record_properties(mir, arm)
        .into_iter()
        .map(|field| field.name)
        .collect();
    record_properties(mir, source)
        .iter()
        .filter(|field| declared.contains(&field.name))
        .count()
}

/// The properties of the record type `ty`, at its type arguments; none for any
/// other type.
fn record_properties(mir: &Mir, ty: TypeId) -> Vec<MirField> {
    let Some(Type::Class { name, args }) = mir.types.get(ty) else {
        return Vec::new();
    };
    let fields = crate::classify::record_fields(mir, *name);
    let params = crate::classes::find_class(mir, *name).map_or_else(
        || {
            mir.interface_named(*name)
                .map_or(&[][..], |interface| interface.type_params.as_slice())
        },
        |class| class.type_params.as_slice(),
    );
    let bound: HashMap<Symbol, TypeId> = params
        .iter()
        .zip(args)
        .map(|(param, arg)| (param.name, *arg))
        .collect();
    fields
        .into_iter()
        .map(|mut field| {
            field.ty = crate::generic_bindings::substitute_existing_type(mir, field.ty, &bound);
            field
        })
        .collect()
}

/// The literals the property `field` of the object type `ty` admits, when its
/// type is a literal one.
fn property_literals(mir: &Mir, ty: TypeId, field: Symbol) -> Option<&[Literal]> {
    let Some(Type::Class { name, .. }) = mir.types.get(ty) else {
        return None;
    };
    mir.interface_named(*name)?
        .decode_facts
        .iter()
        .find(|facts| facts.name == field && !facts.literals.is_empty())
        .map(|facts| facts.literals.as_slice())
}

/// Whether instances of the class `name` answer `member` without storing it as
/// a field: a method or an accessor, its own or inherited.
fn class_answers(mir: &Mir, name: Symbol, member: Symbol) -> bool {
    mir.class_mro(name).into_iter().any(|level| {
        crate::classes::find_class(mir, level).is_some_and(|class| {
            class.own_methods.iter().any(|method| method.name == member)
                || class
                    .abstract_methods
                    .iter()
                    .any(|method| method.name == member)
                || class.descriptors.iter().any(|found| found.name == member)
        })
    })
}

/// How a literal-typed property of an arm meets the value's.
enum LiteralFit {
    /// Every value of the property is one the arm admits.
    Always,
    /// None is.
    Never,
    /// The run-time value decides.
    Sometimes,
}

/// One question whether a type fits another, with the pairs it answered:
/// object types refer to themselves, and to each other many times.
struct Fitting<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The pairs that fit, in the order asked. One asked again from inside
    /// itself fits as far as the rest does, so a pair that does not fit takes
    /// back what was answered inside it.
    held: Vec<(TypeId, TypeId)>,
    /// The members of `held`.
    accepted: HashSet<(TypeId, TypeId)>,
    /// The pairs that do not fit, whatever they were asked inside of.
    refused: HashSet<(TypeId, TypeId)>,
}

impl<'mir> Fitting<'mir> {
    /// A new question.
    fn new(mir: &'mir Mir) -> Self {
        Self {
            mir,
            held: Vec::new(),
            accepted: HashSet::new(),
            refused: HashSet::new(),
        }
    }

    /// Whether a value of `source` enters the arm `arm`, and what it has to
    /// hold for that.
    fn arm(&mut self, source: TypeId, arm: TypeId) -> Option<Vec<LiteralTest>> {
        if let (Some(Type::Class { name, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(source), self.mir.types.get(arm))
            && name != to
        {
            return self.record(source, arm);
        }
        self.fits(source, arm).then(Vec::new)
    }

    /// Whether every value of `source` can stand at `target`.
    fn fits(&mut self, source: TypeId, target: TypeId) -> bool {
        let pair = (source, target);
        if source == target || self.accepted.contains(&pair) {
            return true;
        }
        if self.refused.contains(&pair) {
            return false;
        }
        let before = self.held.len();
        self.held.push(pair);
        self.accepted.insert(pair);
        let answer = self.relates(source, target);
        if !answer {
            for assumed in self.held.drain(before..) {
                self.accepted.remove(&assumed);
            }
            self.refused.insert(pair);
        }
        answer
    }

    /// The rule of [`Self::fits`] for two different types.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a pair of different types no rule relates does not fit"
    )]
    fn relates(&mut self, source: TypeId, target: TypeId) -> bool {
        let mir = self.mir;
        let (Some(held_type), Some(wanted_type)) = (mir.types.get(source), mir.types.get(target))
        else {
            return false;
        };
        match (held_type, wanted_type) {
            // `any` is assigned to everything, and everything to `unknown`.
            (Type::Unknown | Type::Never, _) | (_, Type::Unknown) => true,
            (Type::Mapped(base), _) => self.fits(*base, target),
            (_, Type::Mapped(base)) => self.fits(source, *base),
            (Type::Union(arms), _) => arms.iter().all(|arm| self.fits(*arm, target)),
            (Type::Optional(held, _), Type::Optional(wanted, _)) => self.fits(*held, *wanted),
            (Type::None(_), Type::Optional(..)) => true,
            (_, Type::Optional(wanted, _)) => self.fits(source, *wanted),
            (_, Type::Union(arms)) => arms.iter().any(|arm| self.fits(source, *arm)),
            (Type::Int | Type::FixedInt(_), Type::Float) => true,
            (Type::List(held), Type::List(wanted))
            | (Type::Set(held), Type::Set(wanted))
            | (Type::Future(held), Type::Future(wanted)) => self.fits(*held, *wanted),
            (Type::Dict(key, value), Type::Dict(to_key, to_value))
            | (Type::JsMap(key, value), Type::JsMap(to_key, to_value)) => {
                self.fits(*key, *to_key) && self.fits(*value, *to_value)
            }
            (Type::Tuple(held), Type::Tuple(wanted)) => {
                held.len() == wanted.len()
                    && held
                        .iter()
                        .zip(wanted)
                        .all(|(held_item, wanted_item)| self.fits(*held_item, *wanted_item))
            }
            (Type::Function(held), Type::Function(wanted)) => self.function(held, wanted),
            (
                Type::Class { name, args },
                Type::Class {
                    name: to,
                    args: to_args,
                },
            ) if name == to => {
                args.len() == to_args.len()
                    && args
                        .iter()
                        .zip(to_args)
                        .all(|(held_item, wanted_item)| self.fits(*held_item, *wanted_item))
            }
            (Type::Class { .. }, Type::Class { .. }) => {
                self.record(source, target).is_some_and(|tests| {
                    // A nested object is converted without a choice: only a
                    // property whose literals are unknown stays open.
                    tests
                        .iter()
                        .all(|test| held_literals(mir, source, test.field, test.ty).is_none())
                })
            }
            _ => false,
        }
    }

    /// Whether a function of type `held` can be called as `wanted`: it takes no
    /// more than it is given, and answers what is expected.
    fn function(&mut self, held: &FunctionType, wanted: &FunctionType) -> bool {
        let required = held.required_params.unwrap_or(held.params.len());
        held.is_async == wanted.is_async
            && held.rest == wanted.rest
            && required <= wanted.params.len()
            && wanted
                .params
                .iter()
                .zip(&held.params)
                .all(|(given, taken)| self.fits(*given, *taken))
            && (matches!(self.mir.types.get(wanted.return_ty), Some(Type::None(_)))
                || self.fits(held.return_ty, wanted.return_ty))
    }

    /// Whether an object of type `source` has what the object type `target`
    /// asks of it; `None` when not. A class as the target is nominal: its
    /// instances are the ones it made, and its subclasses are found through
    /// `extends`.
    fn record(&mut self, source: TypeId, target: TypeId) -> Option<Vec<LiteralTest>> {
        let mir = self.mir;
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (mir.types.get(source), mir.types.get(target))
        else {
            return None;
        };
        if mir.has_class(*to) {
            return mir.class_derives_from(*from, *to).then(Vec::new);
        }
        mir.interface_named(*to)?;
        let held: HashMap<Symbol, TypeId> = record_properties(mir, source)
            .into_iter()
            .map(|field| (field.name, field.ty))
            .collect();
        if held.is_empty() && !mir.has_class(*from) {
            return None;
        }
        let mut tests = Vec::new();
        for wanted in record_properties(mir, target) {
            let optional = matches!(mir.types.get(wanted.ty), Some(Type::Optional(..)));
            let Some(ty) = held.get(&wanted.name).copied() else {
                if optional || class_answers(mir, *from, wanted.name) {
                    continue;
                }
                return None;
            };
            if !self.fits(ty, wanted.ty) {
                return None;
            }
            if let Some(admitted) = property_literals(mir, target, wanted.name) {
                let literals = held_literals(mir, source, wanted.name, ty);
                match literal_fit(literals.as_deref(), admitted) {
                    LiteralFit::Always => {}
                    LiteralFit::Never => return None,
                    LiteralFit::Sometimes => tests.push(LiteralTest {
                        field: wanted.name,
                        ty,
                        literals: admitted.to_vec(),
                    }),
                }
            }
        }
        Some(tests)
    }
}

/// How the literals `held` of a value's property (`None` when its type is not a
/// literal one) meet the ones an arm admits.
fn literal_fit(held: Option<&[Literal]>, admitted: &[Literal]) -> LiteralFit {
    let Some(held) = held else {
        return LiteralFit::Sometimes;
    };
    let shared = held.iter().filter(|value| admitted.contains(value)).count();
    match shared {
        0 => LiteralFit::Never,
        _ if shared == held.len() => LiteralFit::Always,
        _ => LiteralFit::Sometimes,
    }
}
